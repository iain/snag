use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::process::run;

/// The name of the main checkout's directory, also from another worktree.
pub fn repo_name() -> Result<String> {
    let git_dir = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .context("not in a git repo")?;
    let name = Path::new(&git_dir)
        .parent()
        .and_then(Path::file_name)
        .context("could not find the repo's directory")?;
    Ok(name.to_string_lossy().into_owned())
}

pub fn current_branch() -> Result<String> {
    git(&["symbolic-ref", "--short", "HEAD"]).context("not on a branch, so give one with --branch")
}

fn git(args: &[&str]) -> Result<String> {
    run(Command::new("git").args(args))
}

/// The git repo that keeps every version of the lists. It ignores the user's
/// git config, so commits aren't signed and run no hooks, and the variables
/// git sets when snag itself is run from a hook.
pub struct History {
    pub root: PathBuf,
}

impl History {
    /// Commits what changed in the directory, if anything did.
    pub fn save(&self, dir: &str, message: &str) -> Result<()> {
        if !self.root.join(".git").exists() {
            self.git(&["init", "--quiet", "--initial-branch=main"])?;
        }
        if !self.git(&["status", "--porcelain", "--", dir])?.is_empty() {
            self.git(&["add", "--all", "--", dir])?;
            self.git(&["commit", "--quiet", "--message", message, "--", dir])?;
        }
        Ok(())
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        let mut command = Command::new("git");
        for (name, _) in env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("-C")
            .arg(&self.root)
            .args(["-c", "user.name=snag", "-c", "user.email=snag@localhost"])
            .args(args);
        run(&mut command).context("could not save the history")
    }
}
