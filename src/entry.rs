use std::fmt;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

const FENCE: &str = "+++\n";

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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Status {
    Open,
    /// For a PR such as `#12`, a date such as `2027-01-31`, or anything else.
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
        let (fields, body) = text
            .strip_prefix(FENCE)
            .and_then(|rest| rest.split_once(FENCE))
            .context("it doesn't start with fields between two +++ lines")?;
        let entry: Self = toml::from_str(fields)?;
        Ok(Self {
            id,
            body: body.trim().to_string(),
            ..entry
        })
    }

    /// Says what happened to it.
    pub fn report(&self, what: impl fmt::Display) {
        println!("{}  {what}: {}", self.id, self.title);
    }

    pub fn is_rejected(&self) -> bool {
        matches!(self.status, Status::Rejected { .. })
    }

    pub fn render(&self) -> Result<String> {
        let fields = toml::to_string(self)?;
        Ok(format!("{FENCE}{fields}{FENCE}\n{}\n", self.body))
    }
}
