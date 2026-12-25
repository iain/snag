mod entry;
mod git;
mod github;
mod output;
mod process;
mod show;
mod store;
mod sync;

use std::env;
use std::io;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Args, ColorChoice, Parser, Subcommand};
use jiff::Timestamp;
use serde::Serialize;

use entry::{Entry, Status, trim_blank_lines};
use output::{say, terminal_width};
use store::Store;

/// A small, local list of problems found while working on something else.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Run as if started in this directory, for the list of another repo, whatever GIT_DIR and GH_REPO say
    #[arg(short = 'C', global = true, value_name = "PATH")]
    directory: Option<PathBuf>,
    /// Use colors; auto does in a terminal, unless NO_COLOR is set
    #[arg(long, global = true, value_name = "WHEN", default_value_t = ColorChoice::Auto)]
    color: ColorChoice,
}

#[derive(Subcommand)]
enum Command {
    /// Put a problem on the list; see list --all first, as it can be known or rejected
    Add(AddArgs),
    /// Show the list by topic, or everything about one snag
    List(ListArgs),
    /// Claim snags for the branch you're on, before working on them
    Take(TakeArgs),
    /// Take snags off the list that need no fix; sync removes taken ones when their PR is merged
    Done(DoneArgs),
    /// Update the list with what happened on GitHub; run it before choosing what to work on
    Sync {
        /// Only say what would change
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
}

#[derive(Args)]
struct AddArgs {
    #[arg(value_parser = one_line)]
    title: String,
    /// The part of the project it's about, such as "tab bar"; snags that fit together share one
    #[arg(short, long, value_parser = one_line)]
    topic: String,
    /// A file involved; can be given more than once
    #[arg(short, long = "file", value_name = "PATH", value_parser = one_line)]
    files: Vec<String>,
    /// Where it was found, such as a PR
    #[arg(long, value_name = "WHERE", allow_hyphen_values = true, value_parser = one_line)]
    found: Option<String>,
    /// How it goes wrong and what is known, as Markdown; - reads it from stdin
    #[arg(
        short,
        long,
        value_name = "TEXT",
        default_value = "",
        allow_hyphen_values = true
    )]
    body: String,
    #[command(flatten)]
    status: StatusArgs,
}

#[derive(Args)]
#[group(multiple = false)]
struct StatusArgs {
    /// It can't be done before this: a PR or issue (#12), a date (2027-01-31) or something else
    #[arg(long, value_name = "WHAT", value_parser = one_line)]
    waiting_for: Option<String>,
    /// Don't do it now
    #[arg(long, value_name = "REASON", allow_hyphen_values = true, value_parser = one_line)]
    parked: Option<String>,
    /// Don't do it at all, but remember why
    #[arg(long, value_name = "REASON", allow_hyphen_values = true, value_parser = one_line)]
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
    #[arg(short, long, value_parser = one_line)]
    branch: Option<String>,
}

#[derive(Args)]
struct DoneArgs {
    #[arg(required = true)]
    ids: Vec<u32>,
    /// Keep them as rejected, so they aren't argued again
    #[arg(long, value_name = "REASON", allow_hyphen_values = true, value_parser = one_line)]
    rejected: Option<String>,
}

fn one_line(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        Err("it can't be empty".to_string())
    } else if text.contains(['\n', '\r']) {
        Err("it has to be one line".to_string())
    } else {
        Ok(text.to_string())
    }
}

fn main() -> Result<()> {
    let Cli {
        command,
        directory,
        color,
    } = Cli::parse();
    use_colors(color);
    if let Some(directory) = directory {
        env::set_current_dir(&directory)
            .with_context(|| format!("could not go to {}", directory.display()))?;
        git::forget_current_repo()?;
    }
    let store = Store::open()?;
    match command {
        Command::Add(args) => add(&store, args),
        Command::List(args) => list(&store, args),
        Command::Take(args) => take(&store, args),
        Command::Done(args) => done(&store, args),
        Command::Sync { dry_run } => sync::sync(&store, dry_run),
    }
}

fn use_colors(when: ColorChoice) {
    let choice = match when {
        ColorChoice::Auto => anstream::ColorChoice::Auto,
        ColorChoice::Always => anstream::ColorChoice::Always,
        ColorChoice::Never => anstream::ColorChoice::Never,
    };
    choice.write_global();
}

fn add(store: &Store, args: AddArgs) -> Result<()> {
    let body = if args.body == "-" {
        io::read_to_string(io::stdin())?
    } else {
        args.body
    };
    if let Some(waiting_for) = &args.status.waiting_for
        && !sync::can_follow(waiting_for)
    {
        eprintln!(
            "snag: sync can't tell when \"{waiting_for}\" is over, only for a PR or issue like #12 or a date like 2027-01-31"
        );
    }
    let change = store.change()?;
    let entry = Entry {
        id: change.new_id()?,
        title: args.title,
        topic: args.topic,
        status: args.status.status(),
        files: args.files,
        found: args.found,
        body: trim_blank_lines(&body).to_string(),
        extra: toml::Table::new(),
    };
    change.write(&entry)?;
    let id = entry.id;
    change.commit("add", &[entry]);
    say(id);
    Ok(())
}

fn list(store: &Store, args: ListArgs) -> Result<()> {
    if let Some(id) = args.id {
        let entry = store.entry(id)?;
        if args.json {
            print_json(store, &[entry])
        } else {
            say(show::details(&entry, &store.path_of(id)));
            Ok(())
        }
    } else {
        list_all(store, args)
    }
}

fn list_all(store: &Store, args: ListArgs) -> Result<()> {
    let listing = store.read_all()?;
    let (rejected, mut entries): (Vec<Entry>, Vec<Entry>) =
        listing.entries.into_iter().partition(Entry::is_rejected);
    let mut hidden = 0;
    if args.all {
        entries.extend(rejected);
        entries.sort_by_key(|entry| entry.id);
    } else {
        hidden = rejected.len();
    }

    if args.json {
        print_json(store, &entries)?;
        if listing.unreadable > 0 {
            bail!("{} could not be read", listing.unreadable);
        }
    } else {
        let mut parts = Vec::new();
        if !entries.is_empty() {
            parts.push(show::topics(&entries, terminal_width()));
        }
        if hidden > 0 {
            parts.push(format!("{hidden} rejected, see --all"));
        }
        if !parts.is_empty() {
            say(parts.join("\n\n"));
        } else if listing.unreadable == 0 {
            say("Nothing on the list");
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
    say(serde_json::to_string_pretty(&entries)?);
    Ok(())
}

fn take(store: &Store, args: TakeArgs) -> Result<()> {
    let branch = match args.branch {
        Some(branch) => branch,
        None => git::current_branch()?,
    };
    let change = store.change()?;
    let mut entries = change.entries_with(&args.ids)?;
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
    change.commit("take", &entries);
    for entry in entries {
        entry.report(&entry.status);
    }
    Ok(())
}

fn done(store: &Store, args: DoneArgs) -> Result<()> {
    let change = store.change()?;
    let mut entries = change.entries_with(&args.ids)?;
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
    change.commit(action, &entries);
    for entry in entries {
        entry.report(action);
    }
    Ok(())
}
