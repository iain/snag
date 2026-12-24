use std::fmt;

use anyhow::{Result, bail};
use jiff::ZonedDateTime;
use jiff::civil::Date;

use crate::entry::{Entry, Status};
use crate::github::{GitHub, State};
use crate::store::Store;

/// What GitHub or the calendar says should happen to a snag.
enum Step {
    Set(Status),
    Remove,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Set(status) => write!(f, "{status}"),
            Self::Remove => write!(f, "done"),
        }
    }
}

pub fn sync(store: &Store, dry_run: bool) -> Result<()> {
    let mut github = GitHub::default();
    let mut steps = Vec::new();
    let mut failed = 0;
    for entry in store.entries()? {
        match next_step(&entry, &mut github) {
            Ok(Some(step)) => steps.push((entry, step)),
            Ok(None) => {}
            Err(error) => {
                eprintln!("snag: {}  {error:#}", entry.id);
                failed += 1;
            }
        }
    }

    if dry_run {
        steps.iter().for_each(|(entry, step)| report(entry, step));
    } else {
        apply(store, steps)?;
    }

    if failed > 0 {
        bail!("{failed} could not be checked and are unchanged");
    }
    Ok(())
}

fn apply(store: &Store, mut steps: Vec<(Entry, Step)>) -> Result<()> {
    let change = store.change()?;
    // Asking GitHub takes a while, and another session may have been faster.
    steps.retain(|(entry, _)| store.entry(entry.id).is_ok_and(|now| now == *entry));
    for (entry, step) in &steps {
        match step {
            Step::Set(status) => change.write(&Entry {
                status: status.clone(),
                ..entry.clone()
            })?,
            Step::Remove => change.remove(entry.id)?,
        }
        report(entry, step);
    }
    change.commit("sync")
}

fn report(entry: &Entry, step: &Step) {
    println!("{}  {step}: {}", entry.id, entry.title);
}

fn next_step(entry: &Entry, github: &mut GitHub) -> Result<Option<Step>> {
    match &entry.status {
        Status::Waiting { waiting_for } => {
            if let Some(number) = pull_request_number(waiting_for) {
                match github.pull_request(number)?.state {
                    State::Open => Ok(None),
                    State::Merged | State::Closed => Ok(Some(Step::Set(Status::Open))),
                }
            } else if let Ok(date) = waiting_for.parse::<Date>()
                && date <= today()
            {
                Ok(Some(Step::Set(Status::Open)))
            } else {
                Ok(None)
            }
        }
        Status::InProgress { branch, since } => {
            let pull_requests = github.pull_requests_of(branch)?;
            if let Some(open) = pull_requests.iter().find(|pr| pr.state == State::Open) {
                Ok(Some(Step::Set(Status::InReview { pr: open.number })))
            } else if pull_requests.iter().any(|pr| pr.merged_after(*since)) {
                // An older one is from an earlier use of the branch name.
                Ok(Some(Step::Remove))
            } else {
                Ok(None)
            }
        }
        Status::InReview { pr } => match github.pull_request(*pr)?.state {
            State::Open => Ok(None),
            State::Merged => Ok(Some(Step::Remove)),
            State::Closed => Ok(Some(Step::Set(Status::Open))),
        },
        Status::Open | Status::Parked { .. } | Status::Rejected { .. } => Ok(None),
    }
}

fn pull_request_number(text: &str) -> Option<u64> {
    text.strip_prefix('#')?.parse().ok()
}

fn today() -> Date {
    ZonedDateTime::now().date()
}
