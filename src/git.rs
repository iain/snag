use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::process::run;

/// In a hook, git can set variables that point to the hook's repo, and they win
/// from the directory we're in. So does GH_REPO, for gh. Without them, git and
/// gh use the directory. Only call this while there is one thread.
pub fn forget_current_repo() -> Result<()> {
    let git_variables = git(&["rev-parse", "--local-env-vars"])?;
    let point_to_a_repo = git_variables
        .lines()
        // The user's own settings, such as which directories are safe.
        .filter(|name| !name.starts_with("GIT_CONFIG_"))
        .chain(["GH_REPO"]);
    for name in point_to_a_repo {
        // SAFETY: no other thread can be reading the environment.
        unsafe { env::remove_var(name) };
    }
    Ok(())
}

/// The repo's own git directory, which all its worktrees share.
pub fn git_dir() -> Result<PathBuf> {
    let path = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .context("not in a git repo")?;
    Ok(shared_by_worktrees(Path::new(&path)))
}

/// Git gives a submodule another directory in each worktree of its project:
/// .git/worktrees/<name>/modules/lib instead of .git/modules/lib.
fn shared_by_worktrees(git_dir: &Path) -> PathBuf {
    for (parent, submodule) in parents_of_submodule(git_dir) {
        if is_worktree(parent)
            && let Some(project) = parent.ancestors().nth(2)
        {
            return project.join(submodule);
        }
    }
    git_dir.to_path_buf()
}

/// The git directories that a submodule's own is in, nearest first, each with
/// the path from there. More than one when it's a submodule of a submodule, and
/// none when it isn't a submodule.
fn parents_of_submodule(git_dir: &Path) -> Vec<(&Path, &Path)> {
    let mut parents = Vec::new();
    for parent in git_dir.ancestors().skip(1) {
        if let Ok(submodule) = git_dir.strip_prefix(parent)
            && submodule.starts_with("modules")
            && (is_repo(parent) || is_worktree(parent))
        {
            parents.push((parent, submodule));
        }
    }
    parents
}

fn is_repo(git_dir: &Path) -> bool {
    git_dir.join("HEAD").is_file() && git_dir.join("objects").is_dir()
}

fn is_worktree(git_dir: &Path) -> bool {
    git_dir.join("HEAD").is_file() && git_dir.join("commondir").is_file()
}

/// Whether the repo is still where it was. The shared directory of a submodule
/// may not exist, as it can be checked out in just a worktree, so that goes by
/// its project.
pub fn repo_exists(git_dir: &Path) -> bool {
    git_dir.exists() || is_submodule(git_dir)
}

fn is_submodule(git_dir: &Path) -> bool {
    !parents_of_submodule(git_dir).is_empty()
}

/// The name of the directory that holds .git, or another hidden name such as
/// .bare. Submodules and bare repos have a git directory with a name of its own.
pub fn repo_name(git_dir: &Path) -> Result<String> {
    let own_name = file_name(git_dir)?;
    if own_name.starts_with('.') && !is_submodule(git_dir) {
        let parent = git_dir.parent().context("the repo has no directory")?;
        file_name(parent)
    } else {
        Ok(own_name.trim_end_matches(".git").to_string())
    }
}

fn file_name(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .context("the repo's directory has no name")?;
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
            // Without these, git still reads its default files for them.
            .args(["-c", "core.excludesFile=/dev/null"])
            .args(["-c", "core.attributesFile=/dev/null"])
            .arg("--literal-pathspecs")
            .args(args);
        run(&mut command).context("could not save the history")
    }
}
