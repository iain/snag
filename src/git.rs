use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// What git prints, run in the current directory.
pub fn git(args: &[&str]) -> Result<String> {
    run(Command::new("git").args(args))
}

/// The git repo that keeps every version of the lists. It ignores the user's
/// git config, so commits aren't signed and run no hooks, and the variables
/// git sets when snag itself is run from a hook.
pub struct History<'a> {
    pub root: &'a Path,
}

impl History<'_> {
    pub fn start(&self) -> Result<()> {
        if !self.root.join(".git").exists() {
            self.git(&["init", "--quiet", "--initial-branch=main"])?;
        }
        Ok(())
    }

    /// Commits what changed in the directory, if anything did.
    pub fn save(&self, dir: &str, message: &str) -> Result<()> {
        self.git(&["add", "--all", "--", dir])?;
        if !self.git(&["status", "--porcelain", "--", dir])?.is_empty() {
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
            .arg(self.root)
            .args(["-c", "user.name=snag", "-c", "user.email=snag@localhost"])
            .args(args);
        run(&mut command).context("could not save the history")
    }
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output().context("could not run git")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim_end());
    }
    Ok(String::from_utf8(output.stdout)?.trim_end().to_string())
}

pub fn current_branch() -> Result<String> {
    git(&["symbolic-ref", "--short", "HEAD"]).context("not on a branch, so give one with --branch")
}
