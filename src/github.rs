use std::collections::HashMap;
use std::process::Command;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use serde::Deserialize;

const FIELDS: &str = "number,state,mergedAt,isCrossRepository";

#[derive(Clone, Debug, Deserialize)]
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
/// answers, as snags of one topic often share a PR.
#[derive(Default)]
pub struct GitHub {
    pull_requests: HashMap<u64, PullRequest>,
}

impl GitHub {
    pub fn pull_request(&mut self, number: u64) -> Result<PullRequest> {
        if let Some(known) = self.pull_requests.get(&number) {
            return Ok(known.clone());
        }
        let answer = gh(&["pr", "view", &number.to_string(), "--json", FIELDS])
            .with_context(|| format!("could not look up #{number}"))?;
        let pull_request: PullRequest = serde_json::from_str(&answer)?;
        self.pull_requests.insert(number, pull_request.clone());
        Ok(pull_request)
    }

    /// Every PR from this branch, also those merged or closed. Not those from
    /// a fork, whose branch only has the same name.
    pub fn pull_requests_of(&self, branch: &str) -> Result<Vec<PullRequest>> {
        let answer = gh(&[
            "pr", "list", "--head", branch, "--state", "all", "--json", FIELDS,
        ])
        .with_context(|| format!("could not look up the PR of {branch}"))?;
        let mut pull_requests: Vec<PullRequest> = serde_json::from_str(&answer)?;
        pull_requests.retain(|pull_request| !pull_request.is_cross_repository);
        Ok(pull_requests)
    }
}

fn gh(args: &[&str]) -> Result<String> {
    let output = Command::new("gh")
        .args(args)
        .output()
        .context("could not run gh")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim_end());
    }
    Ok(String::from_utf8(output.stdout)?)
}
