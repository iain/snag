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
        for (entry, step) in &steps {
            entry.report(step);
        }
    } else if !steps.is_empty() {
        apply(store, steps)?;
    }

    if failed > 0 {
        bail!("{failed} could not be checked and are unchanged");
    }
    Ok(())
}

fn apply(store: &Store, steps: Vec<(Entry, Step)>) -> Result<()> {
    let change = store.change()?;
    let mut changed = Vec::new();
    for (mut entry, step) in steps {
        // Asking GitHub takes a while, and another session may have been faster.
        let is_unchanged = change.entry(entry.id).is_ok_and(|now| now == entry);
        if is_unchanged {
            entry.report(&step);
            match step {
                Step::Set(status) => {
                    entry.status = status;
                    change.write(&entry)?;
                }
                Step::Remove => change.remove(entry.id)?,
            }
            changed.push(entry);
        }
    }
    change.commit("sync", &changed)
}

fn next_step(entry: &Entry, github: &mut GitHub) -> Result<Option<Step>> {
    let step = match &entry.status {
        Status::Waiting { waiting_for } => {
            if is_over(waiting_for, github)? {
                Some(Step::Set(Status::Open))
            } else {
                None
            }
        }
        Status::InProgress { branch, since } => {
            let pull_requests = github.pull_requests_of(branch)?;
            if let Some(open) = pull_requests.iter().find(|pr| pr.state == State::Open) {
                Some(Step::Set(Status::InReview { pr: open.number }))
            } else if pull_requests.iter().any(|pr| pr.merged_after(*since)) {
                // An older one is from an earlier use of the branch name.
                Some(Step::Remove)
            } else {
                None
            }
        }
        Status::InReview { pr } => match github.pull_request(*pr)?.state {
            State::Open => None,
            State::Merged => Some(Step::Remove),
            State::Closed => Some(Step::Set(Status::Open)),
        },
        Status::Open | Status::Parked { .. } | Status::Rejected { .. } => None,
    };
    Ok(step)
}

fn is_over(waiting_for: &str, github: &mut GitHub) -> Result<bool> {
    if let Some(number) = pull_request_number(waiting_for) {
        Ok(github.pull_request(number)?.state != State::Open)
    } else if let Ok(date) = waiting_for.parse::<Date>() {
        Ok(date <= today())
    } else {
        Ok(false)
    }
}

fn pull_request_number(text: &str) -> Option<u64> {
    text.strip_prefix('#')?.parse().ok()
}

fn today() -> Date {
    ZonedDateTime::now().date()
}
