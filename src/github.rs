use std::collections::HashMap;
use std::process::Command;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::Deserialize;

use crate::process::run;

const FIELDS: &str = "number,state,mergedAt,isCrossRepository";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub state: State,
    merged_at: Option<Timestamp>,
    is_cross_repository: bool,
}

impl PullRequest {
    pub fn merged_after(&self, moment: Timestamp) -> bool {
        self.merged_at.is_some_and(|merged_at| merged_at > moment)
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

    /// Every PR from this branch, also those merged or closed. Not those from
    /// a fork, whose branch only has the same name.
    pub fn pull_requests_of(&mut self, branch: &str) -> Result<Vec<PullRequest>> {
        let answer = self
            .ask(&[
                "pr", "list", "--head", branch, "--state", "all", "--json", FIELDS,
            ])
            .with_context(|| format!("could not look up the PR of {branch}"))?;
        let mut pull_requests: Vec<PullRequest> = serde_json::from_str(&answer)?;
        pull_requests.retain(|pull_request| !pull_request.is_cross_repository);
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
