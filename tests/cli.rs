use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;
use tempfile::TempDir;

/// A repo called "app" on branch fix/tabs, with a list and a home of its own.
struct Sandbox {
    dir: TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let sandbox = Self {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir_all(sandbox.repo()).unwrap();
        git(&sandbox.repo(), &["init", "-q", "-b", "fix/tabs"]);
        sandbox.gh("exit 1");
        sandbox
    }

    fn repo(&self) -> PathBuf {
        self.dir.path().join("app")
    }

    fn store(&self) -> PathBuf {
        self.dir.path().join("state/snag")
    }

    fn snag(&self, args: &[&str]) -> Command {
        self.snag_in(&self.repo(), args)
    }

    fn snag_in(&self, dir: &Path, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.dir.path().join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let mut command = Command::cargo_bin("snag").unwrap();
        command
            .current_dir(dir)
            .env("HOME", self.dir.path())
            .env("XDG_STATE_HOME", self.dir.path().join("state"))
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env_remove("GIT_CONFIG_GLOBAL")
            .env("PATH", path)
            .env_remove("SNAG_DIR")
            .args(args);
        command
    }

    /// Runs snag, expects it to work, and returns what it printed.
    fn run(&self, args: &[&str]) -> String {
        let output = self.snag(args).assert().success().get_output().clone();
        String::from_utf8(output.stdout).unwrap()
    }

    /// Replaces the GitHub CLI with a script.
    fn gh(&self, script: &str) {
        let bin = self.dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("gh"), format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// GitHub has this one PR, for any number or branch asked for.
    fn github_has(&self, pull_request: &str) {
        self.gh(&format!(
            "if [ \"$2\" = list ]; then echo '[{pull_request}]'; else echo '{pull_request}'; fi"
        ));
    }

    fn list_after_sync_with(&self, pull_request: &str) -> String {
        self.github_has(pull_request);
        self.run(&["sync"]);
        self.run(&["list"])
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Process::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn an_added_snag_is_on_the_list_under_its_topic() {
    let sandbox = Sandbox::new();

    sandbox
        .snag(&["add", "Tabs forget their order", "--topic", "tab bar"])
        .assert()
        .success()
        .stdout(contains("1"));

    sandbox
        .snag(&["list"])
        .assert()
        .success()
        .stdout(contains("tab bar").and(contains("Tabs forget their order")));
}

#[test]
fn listing_one_snag_shows_everything_known_about_it() {
    let sandbox = Sandbox::new();
    sandbox
        .snag(&[
            "add",
            "Tabs forget their order",
            "--topic=tab bar",
            "--file=src/tabs.ts",
            "--file=src/order.ts",
            "--found=the review of #12",
            "--body=-",
        ])
        .write_stdin("Reload after dragging a tab.\n\nHunch: the write is dropped.\n")
        .assert()
        .success();

    let shown = sandbox.run(&["list", "1"]);

    for part in [
        "Tabs forget their order",
        "tab bar",
        "src/tabs.ts",
        "src/order.ts",
        "the review of #12",
        "Reload after dragging a tab.\n\nHunch: the write is dropped.",
        "state/snag/app/1.md",
    ] {
        assert!(shown.contains(part), "{part:?} is missing from:\n{shown}");
    }
}

#[test]
fn a_done_snag_leaves_the_list_and_its_number_is_not_used_again() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "First", "--topic=a"]);
    sandbox.run(&["add", "Second", "--topic=a"]);

    sandbox.run(&["done", "2"]);
    let next = sandbox.run(&["add", "Third", "--topic=a"]);

    assert_eq!(next, "3\n");
    let list = sandbox.run(&["list"]);
    assert!(list.contains("First") && list.contains("Third"), "{list}");
    assert!(!list.contains("Second"), "{list}");
}

#[test]
fn the_list_says_what_holds_a_snag_up_and_only_counts_the_rejected_ones() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Ready", "--topic=a"]);
    sandbox.run(&["add", "Later", "--topic=a", "--waiting-for=#12"]);
    sandbox.run(&["add", "Not now", "--topic=b", "--parked=needs a decision"]);
    sandbox.run(&["add", "Never", "--topic=b", "--rejected=too rare"]);

    let list = sandbox.run(&["list"]);
    let all = sandbox.run(&["list", "--all"]);

    assert!(list.contains("Later  (waiting for #12)"), "{list}");
    assert!(
        list.contains("Not now  (parked: needs a decision)"),
        "{list}"
    );
    assert!(!list.contains("Never"), "{list}");
    assert!(list.contains("1 rejected"), "{list}");
    assert!(all.contains("Never  (rejected: too rare)"), "{all}");
}

#[test]
fn a_snag_can_be_done_by_rejecting_it_which_keeps_the_reason() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Rare race", "--topic=a"]);

    sandbox.run(&["done", "1", "--rejected=it fails closed"]);

    let all = sandbox.run(&["list", "--all"]);
    assert!(
        all.contains("Rare race  (rejected: it fails closed)"),
        "{all}"
    );
}

#[test]
fn taking_a_snag_puts_it_in_progress_on_the_current_branch() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox.run(&["take", "1"]);

    let list = sandbox.run(&["list"]);
    assert!(list.contains("Tabs  (in progress on fix/tabs)"), "{list}");
}

#[test]
fn take_claims_all_the_given_snags_or_none() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Free", "--topic=a"]);
    sandbox.run(&["add", "Taken", "--topic=a"]);
    sandbox.run(&["take", "2", "--branch=fix/other"]);

    sandbox
        .snag(&["take", "1", "2"])
        .assert()
        .failure()
        .stderr(contains("2 is in progress on fix/other"));

    let list = sandbox.run(&["list"]);
    assert!(list.contains("1  Free\n"), "{list}");
    assert!(list.contains("in progress on fix/other"), "{list}");
}

#[test]
fn sessions_adding_at_the_same_time_do_not_lose_each_others_snags() {
    let sandbox = Sandbox::new();

    std::thread::scope(|scope| {
        for number in 0..12 {
            let title = format!("Snag {number}");
            let mut command = sandbox.snag(&["add", &title, "--topic=a"]);
            scope.spawn(move || command.assert().success());
        }
    });

    let list = sandbox.run(&["list"]);
    assert_eq!(list.matches("Snag ").count(), 12, "{list}");
}

#[test]
fn every_change_is_kept_in_the_history_whatever_the_users_git_config() {
    let sandbox = Sandbox::new();
    fs::write(
        sandbox.dir.path().join(".gitconfig"),
        "[commit]\ngpgsign = true\n[gpg]\nprogram = false\n",
    )
    .unwrap();

    sandbox.run(&["add", "Tabs", "--topic=a", "--body=What we know"]);
    sandbox.run(&["take", "1"]);
    sandbox.run(&["done", "1"]);

    assert_eq!(
        git(&sandbox.store(), &["log", "--format=%s"]),
        "app: done 1, Tabs\napp: take 1, Tabs\napp: add 1, Tabs\n"
    );
    let removed = git(&sandbox.store(), &["show", "HEAD~:app/1.md"]);
    assert!(removed.contains("What we know"), "{removed}");
}

#[test]
fn an_edit_by_hand_is_saved_as_its_own_change() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let file = sandbox.store().join("app/1.md");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("Tabs", "Windows")).unwrap();

    sandbox.run(&["take", "1"]);

    assert_eq!(
        git(&sandbox.store(), &["log", "--format=%s"]),
        "app: take 1, Windows\napp: edit by hand\napp: add 1, Tabs\n"
    );
}

#[test]
fn a_file_broken_by_hand_does_not_hide_the_other_snags() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Broken", "--topic=a"]);
    sandbox.run(&["add", "Fine", "--topic=a"]);
    fs::write(sandbox.store().join("app/1.md"), "oops").unwrap();

    sandbox
        .snag(&["list"])
        .assert()
        .success()
        .stdout(contains("Fine"))
        .stderr(contains("app/1.md"));
}

#[test]
fn a_snag_given_twice_is_handled_once() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    let output = sandbox.run(&["done", "1", "1"]);

    assert_eq!(output, "1  done: Tabs\n");
}

#[test]
fn the_json_list_has_every_field_for_scripts_and_agents() {
    let sandbox = Sandbox::new();
    sandbox.run(&[
        "add",
        "Tabs",
        "--topic=a",
        "--waiting-for=#12",
        "--body=Why",
    ]);

    let list: serde_json::Value = serde_json::from_str(&sandbox.run(&["list", "--json"])).unwrap();

    assert_eq!(
        list,
        serde_json::json!([{
            "id": 1,
            "title": "Tabs",
            "topic": "a",
            "status": "waiting",
            "waiting-for": "#12",
            "path": sandbox.store().join("app/1.md"),
            "body": "Why",
        }])
    );
}

const OPEN: &str = r#"{"number":12,"state":"OPEN","mergedAt":null,"isCrossRepository":false}"#;
const MERGED: &str =
    r#"{"number":12,"state":"MERGED","mergedAt":"2999-01-01T00:00:00Z","isCrossRepository":false}"#;
const CLOSED: &str = r#"{"number":12,"state":"CLOSED","mergedAt":null,"isCrossRepository":false}"#;

#[test]
fn sync_opens_a_snag_once_the_pr_it_waits_for_is_no_longer_open() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);

    let before = sandbox.list_after_sync_with(OPEN);
    let after = sandbox.list_after_sync_with(MERGED);

    assert!(before.contains("Tabs  (waiting for #12)"), "{before}");
    assert!(after.contains("Tabs\n"), "{after}");
}

#[test]
fn sync_opens_a_snag_on_the_date_it_waits_for() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Due", "--topic=a", "--waiting-for=2020-01-31"]);
    sandbox.run(&["add", "Early", "--topic=a", "--waiting-for=2999-01-31"]);
    sandbox.run(&["add", "Vague", "--topic=a", "--waiting-for=the release"]);

    sandbox.run(&["sync"]);

    let list = sandbox.run(&["list"]);
    assert!(list.contains("Due\n"), "{list}");
    assert!(list.contains("Early  (waiting for 2999-01-31)"), "{list}");
    assert!(list.contains("Vague  (waiting for the release)"), "{list}");
}

#[test]
fn sync_follows_a_taken_snag_from_its_branch_to_its_merged_pr() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);

    let in_review = sandbox.list_after_sync_with(OPEN);
    let merged = sandbox.list_after_sync_with(MERGED);

    assert!(in_review.contains("Tabs  (PR #12)"), "{in_review}");
    assert!(!merged.contains("Tabs"), "{merged}");
}

#[test]
fn sync_opens_a_snag_again_when_its_pr_is_closed_without_merging() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);
    sandbox.github_has(OPEN);
    sandbox.run(&["sync"]);

    let list = sandbox.list_after_sync_with(CLOSED);

    assert!(list.contains("Tabs\n"), "{list}");
}

#[test]
fn sync_ignores_prs_that_cannot_hold_the_fix() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);
    let before_it_was_taken = MERGED.replace("2999", "2020");
    let from_a_fork = MERGED.replace("Repository\":false", "Repository\":true");

    for pull_request in [before_it_was_taken, from_a_fork] {
        let list = sandbox.list_after_sync_with(&pull_request);

        assert!(list.contains("in progress on fix/tabs"), "{pull_request}");
    }
}

#[test]
fn sync_does_what_it_can_when_github_does_not_answer() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Stuck", "--topic=a", "--waiting-for=#12"]);
    sandbox.run(&["add", "Due", "--topic=a", "--waiting-for=2020-01-31"]);
    sandbox.gh("echo 'no network' >&2; exit 1");

    sandbox
        .snag(&["sync"])
        .assert()
        .failure()
        .stderr(contains("#12").and(contains("no network")));

    let list = sandbox.run(&["list"]);
    assert!(list.contains("Stuck  (waiting for #12)"), "{list}");
    assert!(list.contains("Due\n"), "{list}");
}

#[test]
fn sync_leaves_a_snag_alone_that_another_session_changed_meanwhile() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    let snag = assert_cmd::cargo::cargo_bin("snag");
    sandbox.gh(&format!(
        "'{}' done 1 --rejected='too rare' >/dev/null; echo '{MERGED}'",
        snag.display()
    ));

    sandbox.run(&["sync"]);

    let all = sandbox.run(&["list", "--all"]);
    assert!(all.contains("Tabs  (rejected: too rare)"), "{all}");
}

#[test]
fn a_dry_run_of_sync_only_says_what_would_change() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    sandbox.github_has(MERGED);

    let output = sandbox.run(&["sync", "--dry-run"]);

    assert_eq!(output, "1  open: Tabs\n");
    let list = sandbox.run(&["list"]);
    assert!(list.contains("Tabs  (waiting for #12)"), "{list}");
}

#[test]
fn all_worktrees_of_a_repo_share_its_list() {
    let sandbox = Sandbox::new();
    git(
        &sandbox.repo(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Start",
        ],
    );
    let worktree = sandbox.dir.path().join("elsewhere");
    git(
        &sandbox.repo(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            worktree.to_str().unwrap(),
        ],
    );

    sandbox
        .snag_in(&worktree, &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    assert!(sandbox.run(&["list"]).contains("Tabs"));
}

#[test]
fn outside_a_repo_there_is_no_list() {
    let sandbox = Sandbox::new();

    sandbox
        .snag_in(sandbox.dir.path(), &["list"])
        .assert()
        .failure()
        .stderr(contains("not in a git repo"));
}

#[test]
fn sync_asks_github_once_about_snags_that_share_a_branch() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["add", "Windows", "--topic=a"]);
    sandbox.run(&["take", "1", "2"]);
    let calls = sandbox.dir.path().join("calls");
    sandbox.gh(&format!("echo call >>'{}'; echo '[]'", calls.display()));

    sandbox.run(&["sync"]);

    assert_eq!(fs::read_to_string(calls).unwrap(), "call\n");
}

#[test]
fn the_history_says_which_snags_a_sync_changed() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    sandbox.github_has(MERGED);

    sandbox.run(&["sync"]);

    let last = git(&sandbox.store(), &["log", "-1", "--format=%s"]);
    assert_eq!(last, "app: sync 1, Tabs\n");
}
