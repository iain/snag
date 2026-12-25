use std::collections::HashMap;
use std::process::Command;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use serde::Deserialize;

use crate::process::run;

const FIELDS: &str = "number,state,mergedAt,closedAt,isCrossRepository,headRefName";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub state: State,
    merged_at: Option<Timestamp>,
    closed_at: Option<Timestamp>,
    is_cross_repository: bool,
    head_ref_name: String,
}

#[derive(Debug, Deserialize)]
struct Issue {
    state: State,
}

impl PullRequest {
    pub fn merged_after(&self, moment: Timestamp) -> bool {
        self.merged_at.is_some_and(|merged_at| merged_at > moment)
    }

    pub fn closed_after(&self, moment: Timestamp) -> bool {
        self.closed_at.is_some_and(|closed_at| closed_at > moment)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum State {
    Open,
    Merged,
    Closed,
}

/// Asks GitHub through `gh`, which is logged in already. Remembers the
/// answers, as snags of one topic often share a branch or a PR.
#[derive(Default)]
pub struct GitHub {
    answers: HashMap<String, String>,
}

impl GitHub {
    pub fn pull_request(&mut self, number: u64) -> Result<PullRequest> {
        let answer = self
            .ask(&["pr", "view", &number.to_string(), "--json", FIELDS])
            .with_context(|| format!("could not look up #{number}"))?;
        Ok(serde_json::from_str(&answer)?)
    }

    /// Whether an issue or a PR is still open. To GitHub, a PR is an issue too.
    pub fn is_open(&mut self, number: u64) -> Result<bool> {
        let answer = self
            .ask(&["issue", "view", &number.to_string(), "--json", "state"])
            .with_context(|| format!("could not look up #{number}"))?;
        let issue: Issue = serde_json::from_str(&answer)?;
        Ok(issue.state == State::Open)
    }

    /// Every PR from this branch, also those merged or closed. Not somebody
    /// else's from a fork, whose branch only has the same name.
    pub fn pull_requests_of(&mut self, branch: &str) -> Result<Vec<PullRequest>> {
        if branch.is_empty() {
            // gh would answer with the PRs of every branch.
            bail!("it has no branch");
        }
        let mut pull_requests = self.list(branch, &[])?;
        if pull_requests.iter().any(|pr| pr.is_cross_repository) {
            pull_requests.retain(|pr| !pr.is_cross_repository);
            let mut from_my_fork = self.list(branch, &["--author", "@me"])?;
            from_my_fork.retain(|pr| pr.is_cross_repository);
            pull_requests.extend(from_my_fork);
        }
        Ok(pull_requests)
    }

    fn list(&mut self, branch: &str, filter: &[&str]) -> Result<Vec<PullRequest>> {
        let mut args = vec!["pr", "list", "--head", branch, "--state=all", "--limit=100"];
        args.extend(["--json", FIELDS]);
        args.extend(filter);
        let answer = self
            .ask(&args)
            .with_context(|| format!("could not look up the PR of {branch}"))?;
        let mut pull_requests: Vec<PullRequest> = serde_json::from_str(&answer)?;
        // With an author, gh also finds branches that only start with the name.
        pull_requests.retain(|pr| pr.head_ref_name == branch);
        Ok(pull_requests)
    }

    fn ask(&mut self, args: &[&str]) -> Result<String> {
        let question = args.join(" ");
        if let Some(answer) = self.answers.get(&question) {
            Ok(answer.clone())
        } else {
            let answer = run(Command::new("gh").args(args))?;
            self.answers.insert(question, answer.clone());
            Ok(answer)
        }
    }
}
