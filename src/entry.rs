use std::fmt;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use toml::Table;

use crate::output::say;

const FENCE: &str = "+++";

/// Every field an entry can have, in any status.
pub const FIELDS: [&str; 10] = [
    "title",
    "topic",
    "files",
    "found",
    "status",
    "waiting-for",
    "reason",
    "branch",
    "since",
    "pr",
];

/// One problem on the list. It's stored as a Markdown file: these fields as
/// TOML between two `+++` lines, then the body.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub id: u32,
    pub title: String,
    pub topic: String,
    #[serde(flatten)]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    #[serde(skip)]
    pub body: String,
    /// Fields added by hand, which are kept in the file.
    #[serde(skip)]
    pub extra: Table,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Status {
    Open,
    /// For a PR or issue such as `#12`, a date such as `2027-01-31`, or anything else.
    #[serde(rename_all = "kebab-case")]
    Waiting {
        waiting_for: String,
    },
    Parked {
        reason: String,
    },
    InProgress {
        branch: String,
        since: Timestamp,
    },
    #[serde(rename = "pr")]
    InReview {
        pr: u64,
    },
    Rejected {
        reason: String,
    },
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Open => write!(f, "open"),
            Self::Waiting { waiting_for } => write!(f, "waiting for {waiting_for}"),
            Self::Parked { reason } => write!(f, "parked: {reason}"),
            Self::InProgress { branch, .. } => write!(f, "in progress on {branch}"),
            Self::InReview { pr } => write!(f, "PR #{pr}"),
            Self::Rejected { reason } => write!(f, "rejected: {reason}"),
        }
    }
}

impl Entry {
    pub fn parse(id: u32, text: &str) -> Result<Self> {
        let lines: Vec<&str> = text.lines().collect();
        let (fields, body) = lines
            .strip_prefix(&[FENCE])
            .and_then(|rest| {
                let end = rest.iter().position(|line| *line == FENCE)?;
                Some((rest[..end].join("\n"), rest[end + 1..].join("\n")))
            })
            .context("it doesn't start with fields between two +++ lines")?;
        let entry: Self = toml::from_str(&fields)?;
        let mut extra: Table = toml::from_str(&fields)?;
        extra.retain(|name, _| !FIELDS.contains(&name));
        Ok(Self {
            id,
            body: trim_blank_lines(&body).to_string(),
            extra,
            ..entry
        })
    }

    /// Says what happened to it.
    pub fn report(&self, what: impl fmt::Display) {
        say(format!("{}  {what}: {}", self.id, self.title));
    }

    pub fn is_rejected(&self) -> bool {
        matches!(self.status, Status::Rejected { .. })
    }

    pub fn render(&self) -> Result<String> {
        let fields = toml::to_string(self)? + &toml::to_string(&self.extra)?;
        Ok(format!("{FENCE}\n{fields}{FENCE}\n\n{}\n", self.body))
    }
}

/// Keeps the indentation of the first line, which means code in Markdown.
pub fn trim_blank_lines(text: &str) -> &str {
    let mut text = text.trim_end();
    while let Some((first, rest)) = text.split_once('\n')
        && first.trim().is_empty()
    {
        text = rest;
    }
    text
}
