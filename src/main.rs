mod entry;
mod git;
mod github;
mod store;
mod sync;

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::slice;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};
use jiff::Timestamp;
use serde::Serialize;

use entry::{Entry, Status};
use store::Store;

/// A small, local list of problems found while working on something else.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Put a problem on the list
    Add(AddArgs),
    /// Show the list by topic, or everything about one snag
    List(ListArgs),
    /// Claim snags before working on them
    Take(TakeArgs),
    /// Take snags off the list
    Done(DoneArgs),
    /// Update the list with what happened on GitHub
    Sync {
        /// Only say what would change
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
}

#[derive(Args)]
struct AddArgs {
    title: String,
    /// Snags that fit together share a topic
    #[arg(short, long)]
    topic: String,
    /// A file involved; can be given more than once
    #[arg(short, long = "file", value_name = "PATH")]
    files: Vec<String>,
    /// Where it was found, such as a PR
    #[arg(long, value_name = "WHERE")]
    found: Option<String>,
    /// How it goes wrong and what is known, as Markdown; - reads it from stdin
    #[arg(short, long, value_name = "TEXT", default_value = "")]
    body: String,
    #[command(flatten)]
    status: StatusArgs,
}

#[derive(Args)]
#[group(multiple = false)]
struct StatusArgs {
    /// It can't be done before this: a PR (#12), a date (2027-01-31) or something else
    #[arg(long, value_name = "WHAT")]
    waiting_for: Option<String>,
    /// Don't do it now
    #[arg(long, value_name = "REASON")]
    parked: Option<String>,
    /// Don't do it at all, but remember why
    #[arg(long, value_name = "REASON")]
    rejected: Option<String>,
}

impl StatusArgs {
    fn status(self) -> Status {
        if let Some(waiting_for) = self.waiting_for {
            Status::Waiting { waiting_for }
        } else if let Some(reason) = self.parked {
            Status::Parked { reason }
        } else if let Some(reason) = self.rejected {
            Status::Rejected { reason }
        } else {
            Status::Open
        }
    }
}

#[derive(Args)]
struct ListArgs {
    /// Show everything about this one
    id: Option<u32>,
    /// Include the rejected ones
    #[arg(short, long)]
    all: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Serialize)]
struct JsonEntry<'a> {
    id: u32,
    path: PathBuf,
    body: &'a str,
    #[serde(flatten)]
    entry: &'a Entry,
}

#[derive(Args)]
struct TakeArgs {
    #[arg(required = true)]
    ids: Vec<u32>,
    /// The branch they're fixed on; the current one when left out
    #[arg(short, long)]
    branch: Option<String>,
}

#[derive(Args)]
struct DoneArgs {
    #[arg(required = true)]
    ids: Vec<u32>,
    /// Keep them as rejected, so they aren't argued again
    #[arg(long, value_name = "REASON")]
    rejected: Option<String>,
}

fn main() -> Result<()> {
    let command = Cli::parse().command;
    let store = Store::open()?;
    match command {
        Command::Add(args) => add(&store, args),
        Command::List(args) => list(&store, args),
        Command::Take(args) => take(&store, args),
        Command::Done(args) => done(&store, args),
        Command::Sync { dry_run } => sync::sync(&store, dry_run),
    }
}

fn add(store: &Store, args: AddArgs) -> Result<()> {
    let body = if args.body == "-" {
        io::read_to_string(io::stdin())?
    } else {
        args.body
    };
    let change = store.change()?;
    let entry = change.add(Entry {
        id: 0,
        title: args.title,
        topic: args.topic,
        status: args.status.status(),
        files: args.files,
        found: args.found,
        body: body.trim().to_string(),
    })?;
    change.commit(&format!("add {}", names(slice::from_ref(&entry))))?;
    println!("{}", entry.id);
    Ok(())
}

fn list(store: &Store, args: ListArgs) -> Result<()> {
    let mut entries = match args.id {
        Some(id) => vec![store.entry(id)?],
        None => store.entries()?,
    };
    let mut hidden = 0;
    if args.id.is_none() && !args.all {
        let total = entries.len();
        entries.retain(|entry| !entry.is_rejected());
        hidden = total - entries.len();
    }

    if args.json {
        print_json(store, &entries)?;
    } else if args.id.is_some() {
        entries.iter().for_each(|entry| show(store, entry));
    } else {
        show_topics(entries);
        if hidden > 0 {
            println!("{hidden} rejected, see --all");
        }
    }
    Ok(())
}

fn print_json(store: &Store, entries: &[Entry]) -> Result<()> {
    let entries: Vec<JsonEntry> = entries
        .iter()
        .map(|entry| JsonEntry {
            id: entry.id,
            path: store.path_of(entry.id),
            body: &entry.body,
            entry,
        })
        .collect();
    println!("{}", serde_json::to_string_pretty(&entries)?);
    Ok(())
}

fn take(store: &Store, args: TakeArgs) -> Result<()> {
    let branch = match args.branch {
        Some(branch) => branch,
        None => git::current_branch()?,
    };
    let change = store.change()?;
    let mut entries = store.entries_with(&args.ids)?;
    for entry in &entries {
        if entry.status != Status::Open {
            bail!("{} is {}", entry.id, entry.status);
        }
    }
    for entry in &mut entries {
        entry.status = Status::InProgress {
            branch: branch.clone(),
            since: Timestamp::now(),
        };
        change.write(entry)?;
    }
    change.commit(&format!("take {}", names(&entries)))?;
    for entry in entries {
        println!("{}  {}: {}", entry.id, entry.status, entry.title);
    }
    Ok(())
}

fn done(store: &Store, args: DoneArgs) -> Result<()> {
    let change = store.change()?;
    let mut entries = store.entries_with(&args.ids)?;
    let action = if let Some(reason) = args.rejected {
        for entry in &mut entries {
            entry.status = Status::Rejected {
                reason: reason.clone(),
            };
            change.write(entry)?;
        }
        "reject"
    } else {
        for entry in &entries {
            change.remove(entry.id)?;
        }
        "done"
    };
    change.commit(&format!("{action} {}", names(&entries)))?;
    for entry in entries {
        println!("{}  {action}: {}", entry.id, entry.title);
    }
    Ok(())
}

/// For the history: "1, Tabs forget their order; 2, Another".
fn names(entries: &[Entry]) -> String {
    let names: Vec<String> = entries
        .iter()
        .map(|entry| format!("{}, {}", entry.id, entry.title))
        .collect();
    names.join("; ")
}

fn show(store: &Store, entry: &Entry) {
    println!("{}  {}", entry.id, entry.title);
    println!("topic: {}", entry.topic);
    println!("status: {}", entry.status);
    if !entry.files.is_empty() {
        println!("files: {}", entry.files.join(", "));
    }
    if let Some(found) = &entry.found {
        println!("found: {found}");
    }
    println!("path: {}", store.path_of(entry.id).display());
    if !entry.body.is_empty() {
        println!("\n{}", entry.body);
    }
}

fn show_topics(entries: Vec<Entry>) {
    let mut topics: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    for entry in entries {
        topics.entry(entry.topic.clone()).or_default().push(entry);
    }
    for (topic, entries) in topics {
        println!("{topic}");
        for entry in entries {
            if entry.status == Status::Open {
                println!("  {}  {}", entry.id, entry.title);
            } else {
                println!("  {}  {}  ({})", entry.id, entry.title, entry.status);
            }
        }
    }
}
