use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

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

    /// Makes a repo next to "app", called "infra" and on branch fix/dns.
    fn other_repo(&self) -> PathBuf {
        let repo = self.dir.path().join("infra");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "fix/dns"]);
        repo
    }

    /// Makes a submodule, with its git directory where git would put it.
    fn submodule(&self, git_dir: &str, checkout: &str) {
        let root = self.dir.path();
        fs::create_dir_all(root.join(git_dir).parent().unwrap()).unwrap();
        let separate = format!("--separate-git-dir={git_dir}");
        git(root, &["init", "-q", &separate, checkout]);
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
        for name in git_variables() {
            command.env_remove(name);
        }
        command
            .current_dir(dir)
            .env("HOME", self.dir.path())
            .env("XDG_STATE_HOME", self.dir.path().join("state"))
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("PATH", path)
            .env_remove("SNAG_DIR")
            .env_remove("VISUAL")
            .env_remove("EDITOR")
            .env_remove("GH_REPO")
            .env_remove("CLICOLOR_FORCE")
            .env_remove("RUST_BACKTRACE")
            .env_remove("RUST_LIB_BACKTRACE")
            .env_remove("LANGUAGE")
            .env("LC_ALL", "C")
            .args(args);
        command
    }

    /// Runs snag, expects it to work, and returns what it printed.
    fn run(&self, args: &[&str]) -> String {
        let output = self.snag(args).assert().success().get_output().clone();
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        serde_json::from_str(&self.run(args)).unwrap()
    }

    /// Edits snag 1 with a script as the editor, which gets the file as $1.
    fn edit_with(&self, script: &str) -> assert_cmd::assert::Assert {
        let editor = self.dir.path().join("bin/editor");
        fs::write(&editor, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();
        self.snag(&["show", "1", "--edit"])
            .env("EDITOR", "editor")
            .env("TMPDIR", self.dir.path())
            .assert()
    }

    /// Replaces the GitHub CLI with a script.
    fn gh(&self, script: &str) {
        let bin = self.dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("gh"), format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// GitHub has this one PR, for any number or branch asked for, and we're
    /// logged in as "me". It's on a host of its own, which `gh api` ignores.
    fn github_has(&self, pull_request: &str) {
        let mine = if pull_request.contains("\"me\"") {
            pull_request
        } else {
            ""
        };
        self.gh(&format!(
            "case \"$*\" in
                api*) echo 'asked github.com' >&2; exit 1 ;;
                'pr list'*'--author @me'*) echo '[{mine}]' ;;
                'pr list'*) echo '[{pull_request}]' ;;
                *) echo '{pull_request}' ;;
            esac"
        ));
    }

    fn list_after_sync_with(&self, pull_request: &str) -> String {
        self.github_has(pull_request);
        self.run(&["sync"]);
        self.run(&["list"])
    }
}

/// Puts a link to itself there, which nobody can read, not even root.
fn unreadable(path: &Path) {
    symlink(path, path).unwrap();
}

/// Set when the tests run from a git hook, and they'd lead to the real repo.
fn git_variables() -> impl Iterator<Item = String> {
    std::env::vars()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with("GIT_"))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Process::new("git");
    for name in git_variables() {
        command.env_remove(name);
    }
    let output = command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Turns <36> into the escape code for color 36.
fn with_escape_codes(text: &str) -> String {
    text.replace('<', "\u{1b}[").replace('>', "m")
}

fn add_worktree(repo: &Path, checkout: &str) {
    git(repo, &["worktree", "add", "-q", "--orphan", checkout]);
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
fn the_list_is_easy_to_scan() {
    let sandbox = Sandbox::new();
    for number in 1..=9 {
        sandbox.run(&["add", "Old", "--topic=a"]);
        sandbox.run(&["done", &number.to_string()]);
    }
    sandbox.run(&["add", "Tabs", "--topic=tab bar"]);
    sandbox.run(&["add", "Retry", "--topic=sync", "--waiting-for=#12"]);
    sandbox.run(&["add", "Rare", "--topic=sync", "--rejected=too rare"]);
    let file = sandbox.store().join("app/10.md");
    fs::rename(file, sandbox.store().join("app/9.md")).unwrap();

    let list = sandbox.run(&["list"]);

    assert_eq!(
        list,
        "\
sync
  11  Retry
      waiting for #12

tab bar
   9  Tabs

1 rejected, see --all
"
    );
}

#[test]
fn colors_help_reading_but_only_when_asked_for_outside_a_terminal() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    sandbox.run(&["add", "Rare", "--topic=a", "--parked=later"]);
    let plain = "a\n  1  Tabs\n     waiting for #12\n  2  Rare\n     parked: later\n";

    let colored = sandbox.run(&["list", "--color=always"]);

    let expected = "\
<1>a<0>
  <36>1<0>  Tabs
     <33>waiting for #12<0>
  <2>2<0>  <2>Rare<0>
     <2>parked: later<0>
";
    assert_eq!(colored, with_escape_codes(expected));
    assert_eq!(sandbox.run(&["list"]), plain);
    assert_eq!(sandbox.run(&["list", "--color=never"]), plain);
}

#[test]
fn one_snag_has_colors_too_but_not_in_its_text() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--body=# Why"]);

    let colored = sandbox.run(&["show", "1", "--color=always"]);

    let expected = "<36>1<0>  <1>Tabs<0>\n<2>topic:<0> a\n<2>status:<0> open\n";
    assert!(
        colored.starts_with(&with_escape_codes(expected)),
        "{colored:?}"
    );
    assert!(colored.ends_with("\n\n# Why\n"), "{colored:?}");
}

#[test]
fn an_empty_list_says_so() {
    let sandbox = Sandbox::new();

    assert_eq!(sandbox.run(&["list"]), "Nothing on the list\n");
    assert_eq!(sandbox.run(&["list", "--json"]), "[]\n");
}

#[test]
fn one_snag_can_be_shown_with_everything_known_about_it() {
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

    let shown = sandbox.run(&["show", "1"]);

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
fn the_json_of_one_snag_is_the_same_as_in_the_list() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--body=Why"]);

    let shown = sandbox.json(&["show", "1", "--json"]);

    assert_eq!(shown, sandbox.json(&["list", "--json"])[0]);
}

#[test]
fn one_field_can_be_shown_without_anything_around_it() {
    let sandbox = Sandbox::new();
    sandbox.run(&[
        "add",
        "Tabs",
        "--topic=tab bar",
        "--waiting-for=#12",
        "--file=a.ts",
        "--file=b.ts",
        "--body=One\n\nTwo",
    ]);

    let field = |name: &str| sandbox.run(&["show", "1", "--field", name]);

    assert_eq!(field("topic"), "tab bar\n");
    assert_eq!(field("status"), "waiting\n");
    assert_eq!(field("waiting-for"), "#12\n");
    assert_eq!(field("id"), "1\n");
    assert_eq!(field("files"), "a.ts\nb.ts\n");
    assert_eq!(field("body"), "One\n\nTwo\n");
}

#[test]
fn a_field_that_a_snag_does_not_have_is_empty_but_it_has_to_exist() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    for field in ["pr", "files", "body"] {
        assert_eq!(sandbox.run(&["show", "1", "--field", field]), "", "{field}");
    }
    sandbox
        .snag(&["show", "1", "--field=tpoic"])
        .assert()
        .failure()
        .stderr(contains("topic"));
}

#[test]
fn a_snag_can_be_edited_in_the_users_editor() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .snag(&["show", "1", "--edit"])
        .env("EDITOR", "sed -i.old 's/Tabs/Tab order/'")
        .assert()
        .success()
        .stdout("");
    sandbox
        .snag(&["show", "1", "--edit"])
        .env("VISUAL", "sed -i.old 's/order/bar/'")
        .env("EDITOR", "false")
        .assert()
        .success();

    assert_eq!(sandbox.run(&["list"]), "a\n  1  Tab bar\n");
}

#[test]
fn a_mistake_made_in_the_editor_can_be_fixed_there() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let edit = |script: &str| {
        sandbox
            .snag(&["show", "1", "--edit"])
            .env("EDITOR", format!("sed -i.old '{script}'"))
            .assert()
    };

    edit("s/open/opne/")
        .failure()
        .stderr(contains("app/1.md").and(contains("opne")));
    edit("s/opne/open/").success();

    assert_eq!(sandbox.run(&["list"]), "a\n  1  Tabs\n");
}

#[test]
fn editing_does_not_undo_what_another_session_did_meanwhile() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let snag = assert_cmd::cargo::cargo_bin("snag");

    let edit = sandbox.edit_with(&format!(
        "'{}' take 1 >/dev/null; echo 'My notes' >> \"$1\"",
        snag.display()
    ));

    let error = String::from_utf8(edit.failure().get_output().stderr.clone()).unwrap();
    assert!(error.contains("changed while you were editing"), "{error}");
    let shown = sandbox.run(&["show", "1"]);
    assert!(shown.contains("in progress on fix/tabs"), "{shown}");
    assert!(!shown.contains("My notes"), "{shown}");
    let kept = error
        .split_whitespace()
        .find(|word| word.contains("1.md"))
        .unwrap()
        .trim_end_matches(':');
    assert!(fs::read_to_string(kept).unwrap().contains("My notes"));
}

#[test]
fn an_edit_is_kept_when_the_editor_fails_after_saving_it() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .edit_with("echo 'My notes' >> \"$1\"; exit 1")
        .failure()
        .stderr(contains("your edit is kept in").and(contains("\"editor\" failed")));

    assert!(!sandbox.run(&["show", "1"]).contains("My notes"));
}

#[test]
fn what_a_crashed_editor_leaves_to_recover_is_kept() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .edit_with("touch \"$(dirname \"$1\")/.1.md.swp\"; exit 1")
        .failure()
        .stderr(contains("your edit is kept in"));
}

#[test]
fn nobody_else_can_read_a_snag_while_it_is_edited() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .edit_with("ls -ld \"$(dirname \"$1\")\"")
        .success()
        .stdout(contains("drwx------"));
}

#[test]
fn editing_does_not_bring_back_a_snag_that_was_done_meanwhile() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let snag = assert_cmd::cargo::cargo_bin("snag");

    sandbox
        .edit_with(&format!(
            "'{}' done 1 >/dev/null; echo 'My notes' >> \"$1\"",
            snag.display()
        ))
        .failure()
        .stderr(contains("there is no snag 1"));

    assert_eq!(sandbox.run(&["list"]), "Nothing on the list\n");
}

#[test]
fn an_edit_is_in_the_history_without_other_files_of_the_editor() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .edit_with("cp \"$1\" \"$1~\"; echo 'My notes' >> \"$1\"")
        .success();

    let store = sandbox.store();
    assert_eq!(
        git(&store, &["log", "-1", "--format=%s"]).trim(),
        "app: edit 1, Tabs"
    );
    assert!(git(&store, &["show", "HEAD:app/1.md"]).contains("My notes"));
    assert!(!store.join("app/1.md~").exists());
}

#[test]
fn editing_says_when_nothing_changed() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox
        .edit_with("true")
        .success()
        .stdout(contains("Nothing changed").and(contains("code --wait")))
        .stderr(contains("/1.md"));
}

#[test]
fn editing_says_why_it_cannot_start() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    let edit = |id: &str, editor: &str| {
        sandbox
            .snag(&["show", id, "--edit"])
            .env("EDITOR", editor)
            .assert()
            .failure()
    };

    edit("1", "").stderr(contains("EDITOR"));
    edit("1", "false").stderr(contains("false"));
    edit("2", "touch").stderr(contains("there is no snag 2"));
    assert!(!sandbox.store().join("app/2.md").exists());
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
fn the_rejected_snags_can_be_listed_without_the_others() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["add", "Colors", "--topic=a", "--rejected=ugly"]);

    assert_eq!(
        sandbox.run(&["list", "--rejected"]),
        "a\n  2  Colors\n     rejected: ugly\n"
    );
}

#[test]
fn without_rejected_snags_it_does_not_say_that_the_whole_list_is_empty() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    assert_eq!(sandbox.run(&["list", "--rejected"]), "Nothing rejected\n");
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

    assert!(list.contains("Later\n     waiting for #12"), "{list}");
    assert!(
        list.contains("Not now\n     parked: needs a decision"),
        "{list}"
    );
    assert!(!list.contains("Never"), "{list}");
    assert!(list.contains("1 rejected"), "{list}");
    assert!(all.contains("Never\n     rejected: too rare"), "{all}");
}

#[test]
fn a_snag_can_be_done_by_rejecting_it_which_keeps_the_reason() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Rare race", "--topic=a"]);

    sandbox.run(&["done", "1", "--rejected=it fails closed"]);

    let all = sandbox.run(&["list", "--all"]);
    assert!(
        all.contains("Rare race\n     rejected: it fails closed"),
        "{all}"
    );
}

#[test]
fn taking_a_snag_puts_it_in_progress_on_the_current_branch() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    sandbox.run(&["take", "1"]);

    let list = sandbox.run(&["list"]);
    assert!(
        list.contains("Tabs\n     in progress on fix/tabs"),
        "{list}"
    );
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
    assert!(list.contains("1  Free\n  2"), "{list}");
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
fn a_list_with_only_a_broken_file_does_not_look_empty() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    fs::write(sandbox.store().join("app/1.md"), "oops").unwrap();

    sandbox
        .snag(&["list"])
        .assert()
        .success()
        .stdout("")
        .stderr(contains("1.md"));
}

#[test]
fn scripts_can_tell_that_the_json_list_is_not_complete() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Broken", "--topic=a"]);
    sandbox.run(&["add", "Fine", "--topic=a"]);
    fs::write(sandbox.store().join("app/1.md"), "oops").unwrap();

    sandbox
        .snag(&["list", "--json"])
        .assert()
        .failure()
        .stdout(contains("Fine"))
        .stderr(contains("1 could not be read"));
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

    let list = sandbox.json(&["list", "--json"]);

    assert_eq!(
        list,
        serde_json::json!([{
            "repo": "app",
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

const OPEN: &str = r#"{"number":12,"state":"OPEN","mergedAt":null,"closedAt":null,"isCrossRepository":false,"headRefName":"fix/tabs","author":{"login":"me"}}"#;
const MERGED: &str = r#"{"number":12,"state":"MERGED","mergedAt":"2999-01-01T00:00:00Z","closedAt":"2999-01-01T00:00:00Z","isCrossRepository":false,"headRefName":"fix/tabs","author":{"login":"me"}}"#;
const CLOSED: &str = r#"{"number":12,"state":"CLOSED","mergedAt":null,"closedAt":"2999-01-01T00:00:00Z","isCrossRepository":false,"headRefName":"fix/tabs","author":{"login":"me"}}"#;

#[test]
fn sync_opens_a_snag_once_the_pr_it_waits_for_is_no_longer_open() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);

    let before = sandbox.list_after_sync_with(OPEN);
    let after = sandbox.list_after_sync_with(MERGED);

    assert!(before.contains("Tabs\n     waiting for #12"), "{before}");
    assert_eq!(after, "a\n  1  Tabs\n");
}

#[test]
fn sync_opens_a_snag_on_the_date_it_waits_for() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Due", "--topic=a", "--waiting-for=2020-01-31"]);
    sandbox.run(&["add", "Early", "--topic=a", "--waiting-for=2999-01-31"]);
    sandbox.run(&["add", "Vague", "--topic=a", "--waiting-for=the release"]);

    sandbox.run(&["sync"]);

    let list = sandbox.run(&["list"]);
    assert!(list.contains("Due\n  2  Early"), "{list}");
    assert!(
        list.contains("Early\n     waiting for 2999-01-31"),
        "{list}"
    );
    assert!(
        list.contains("Vague\n     waiting for the release"),
        "{list}"
    );
}

#[test]
fn sync_follows_a_taken_snag_from_its_branch_to_its_merged_pr() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);

    let in_review = sandbox.list_after_sync_with(OPEN);
    let merged = sandbox.list_after_sync_with(MERGED);

    assert!(in_review.contains("Tabs\n     PR #12"), "{in_review}");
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

    assert_eq!(list, "a\n  1  Tabs\n");
}

#[test]
fn sync_ignores_prs_that_cannot_hold_the_fix() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);
    let before_it_was_taken = MERGED.replace("2999", "2020");
    let from_a_fork = MERGED
        .replace("Repository\":false", "Repository\":true")
        .replace("\"me\"", "\"somebody else\"");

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
    assert!(list.contains("Stuck\n     waiting for #12"), "{list}");
    assert!(list.ends_with("  2  Due\n"), "{list}");
}

#[test]
fn sync_says_when_the_github_cli_is_not_installed() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    let only_git = sandbox.dir.path().join("only-git");
    fs::create_dir(&only_git).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.exists())
        .unwrap();
    std::os::unix::fs::symlink(git, only_git.join("git")).unwrap();

    sandbox
        .snag(&["sync"])
        .env("PATH", only_git)
        .assert()
        .failure()
        .stderr(contains("gh isn't installed"));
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
    assert!(all.contains("Tabs\n     rejected: too rare"), "{all}");
}

#[test]
fn a_dry_run_of_sync_only_says_what_would_change() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    sandbox.github_has(MERGED);

    let output = sandbox.run(&["sync", "--dry-run"]);

    assert_eq!(output, "1  open: Tabs\n");
    let list = sandbox.run(&["list"]);
    assert!(list.contains("Tabs\n     waiting for #12"), "{list}");
}

#[test]
fn all_worktrees_of_a_repo_share_its_list() {
    let sandbox = Sandbox::new();
    add_worktree(&sandbox.repo(), "../elsewhere");
    let worktree = sandbox.dir.path().join("elsewhere");

    sandbox
        .snag_in(&worktree, &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    assert!(sandbox.run(&["list"]).contains("Tabs"));
}

#[test]
fn every_command_can_be_run_for_another_repo() {
    let sandbox = Sandbox::new();
    let other = sandbox.other_repo();

    sandbox.run(&["-C", "../infra", "add", "Slow DNS", "--topic=dns"]);
    sandbox.run(&["take", "1", "-C", "../infra"]);

    assert_eq!(sandbox.run(&["list"]), "Nothing on the list\n");
    sandbox
        .snag_in(&other, &["list"])
        .assert()
        .success()
        .stdout(contains("Slow DNS").and(contains("fix/dns")));
}

#[test]
fn the_lists_of_all_repos_can_be_shown_from_anywhere() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();
    sandbox.run(&["add", "Tabs", "--topic=tab bar"]);
    sandbox.run(&["-C", "../infra", "add", "Slow DNS", "--topic=dns"]);

    sandbox
        .snag_in(sandbox.dir.path(), &["list", "--all-repos"])
        .assert()
        .success()
        .stdout(
            "\
app
  tab bar
    1  Tabs

infra
  dns
    1  Slow DNS
",
        );
}

#[test]
fn repos_with_nothing_to_show_are_left_out() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["add", "Colors", "--topic=a", "--rejected=ugly"]);
    sandbox.run(&[
        "-C",
        "../infra",
        "add",
        "DNS",
        "--topic=b",
        "--rejected=rare",
    ]);

    assert_eq!(
        sandbox.run(&["list", "--all-repos"]),
        "app\n  a\n    1  Tabs\n\n2 rejected, see --all\n"
    );
    assert!(
        sandbox
            .run(&["list", "--all-repos", "--all"])
            .contains("DNS")
    );
}

#[test]
fn without_any_list_there_is_nothing_in_all_repos() {
    let sandbox = Sandbox::new();

    assert_eq!(
        sandbox.run(&["list", "--all-repos"]),
        "Nothing on the list\n"
    );
}

#[test]
fn the_json_list_says_which_repo_a_snag_is_from() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["-C", "../infra", "add", "DNS", "--topic=b"]);

    let list = sandbox.json(&["list", "--all-repos", "--json"]);

    assert_eq!(list[0]["repo"], "app");
    assert_eq!(list[0]["title"], "Tabs");
    assert_eq!(list[1]["repo"], "infra");
    assert_eq!(list[1]["title"], "DNS");
}

#[test]
fn a_list_that_cannot_be_read_does_not_hide_the_other_repos() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();
    sandbox.run(&["-C", "../infra", "add", "DNS", "--topic=b"]);
    unreadable(&sandbox.store().join("app"));

    sandbox
        .snag(&["list", "--all-repos"])
        .assert()
        .success()
        .stdout("infra\n  b\n    1  DNS\n")
        .stderr(contains("state/snag/app"));
    sandbox
        .snag(&["list", "--all-repos", "--json"])
        .assert()
        .failure()
        .stdout(contains("DNS"))
        .stderr(contains("1 could not be read"));
}

#[test]
fn files_next_to_the_lists_are_not_lists() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let notes = sandbox.repo().join("notes.txt");
    fs::write(&notes, "").unwrap();
    symlink(&notes, sandbox.store().join("notes.txt")).unwrap();

    sandbox
        .snag(&["list", "--all-repos"])
        .assert()
        .success()
        .stderr("");
}

#[test]
fn a_snag_that_cannot_be_reached_is_not_taken_for_a_finished_one() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    unreadable(&sandbox.store().join("app/2.md"));

    sandbox
        .snag(&["list"])
        .assert()
        .success()
        .stdout(contains("Tabs"))
        .stderr(contains("app/2.md"));
    sandbox
        .snag(&["show", "2"])
        .assert()
        .failure()
        .stderr(contains("app/2.md"));
}

#[test]
fn a_directory_with_lists_that_cannot_be_read_is_named() {
    let sandbox = Sandbox::new();
    let file = sandbox.repo().join("notes.txt");
    fs::write(&file, "").unwrap();

    sandbox
        .snag(&["list", "--all-repos"])
        .env("SNAG_DIR", &file)
        .assert()
        .failure()
        .stderr(contains("notes.txt"));
}

#[test]
fn another_repo_can_be_given_in_a_git_hook() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();

    sandbox
        .snag(&["-C", "../infra", "add", "Slow DNS", "--topic=dns"])
        .env("GIT_DIR", sandbox.repo().join(".git"))
        .assert()
        .success();

    assert!(sandbox.store().join("infra/1.md").exists());
    assert!(!sandbox.store().join("app").exists());
}

#[test]
fn sync_asks_github_about_the_other_repo_whatever_the_environment_says() {
    let sandbox = Sandbox::new();
    let hooked = sandbox.other_repo();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#12"]);
    sandbox.gh(r#"test -z "$GIT_DIR$GIT_CONFIG$GH_REPO" && echo '{"state":"CLOSED"}'"#);

    sandbox
        .snag_in(sandbox.dir.path(), &["-C", "app", "sync"])
        .env("GIT_DIR", hooked.join(".git"))
        .env("GIT_CONFIG", hooked.join(".git/config"))
        .env("GH_REPO", "me/infra")
        .assert()
        .success();

    assert!(!sandbox.run(&["list"]).contains("waiting"));
}

#[test]
fn git_config_from_the_environment_counts_for_another_repo_too() {
    let sandbox = Sandbox::new();
    sandbox.other_repo();

    sandbox
        .snag(&["-C", "../infra", "list"])
        // Git only trusts a repo of another user when the config says so.
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "safe.directory")
        .env("GIT_CONFIG_VALUE_0", "*")
        .assert()
        .success();
}

#[test]
fn a_git_hook_uses_the_list_of_its_own_repo() {
    let sandbox = Sandbox::new();

    sandbox
        .snag_in(sandbox.dir.path(), &["add", "Tabs", "--topic=a"])
        .env("GIT_DIR", sandbox.repo().join(".git"))
        .assert()
        .success();

    assert!(sandbox.run(&["list"]).contains("Tabs"));
}

#[test]
fn a_directory_that_does_not_exist_is_named() {
    let sandbox = Sandbox::new();

    sandbox
        .snag(&["-C", "../infar", "list"])
        .assert()
        .failure()
        .stderr(contains("could not go to ../infar"));
}

#[test]
fn outside_a_repo_there_is_no_list() {
    let sandbox = Sandbox::new();

    sandbox
        .snag_in(sandbox.dir.path(), &["list"])
        .assert()
        .failure()
        .stderr(contains("not a git repository"));
}

#[test]
fn without_git_it_only_says_that() {
    let sandbox = Sandbox::new();

    sandbox
        .snag(&["list"])
        .env("PATH", sandbox.dir.path().join("bin"))
        .assert()
        .failure()
        .stderr("Error: git isn't installed\n");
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

#[test]
fn a_field_has_to_be_one_line_with_something_on_it() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);

    for args in [
        ["add", "", "--topic=a"],
        ["add", "Title", "--topic="],
        ["add", "--topic=a", "Two\nlines"],
        ["done", "1", "--rejected= "],
        ["take", "1", "--branch="],
    ] {
        sandbox.snag(&args).assert().failure();
    }
    assert_eq!(sandbox.run(&["list"]), "a\n  1  Tabs\n");
}

#[test]
fn a_file_can_have_windows_line_endings_and_no_body() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let text = "+++\r\ntitle = \"Windows\"\r\ntopic = \"a\"\r\nstatus = \"open\"\r\n+++";
    fs::write(sandbox.store().join("app/1.md"), text).unwrap();

    assert_eq!(sandbox.run(&["list"]), "a\n  1  Windows\n");
}

#[test]
fn a_body_that_starts_with_code_keeps_its_indentation() {
    let sandbox = Sandbox::new();

    sandbox.run(&["add", "Tabs", "--topic=a", "--body=\n\n    one\n    two\n"]);

    let shown = sandbox.run(&["show", "1"]);
    assert!(shown.ends_with("\n\n    one\n    two\n"), "{shown}");
}

#[test]
fn a_body_can_start_with_a_dash() {
    let sandbox = Sandbox::new();

    sandbox.run(&["add", "Tabs", "--topic=a", "--body", "- a bullet"]);

    let shown = sandbox.run(&["show", "1"]);
    assert!(shown.contains("- a bullet"), "{shown}");
}

#[test]
fn a_field_added_by_hand_is_kept() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let file = sandbox.store().join("app/1.md");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        text.replacen("+++\n", "+++\nnote = \"keep me\"\n", 1),
    )
    .unwrap();

    sandbox.run(&["take", "1"]);

    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("note = \"keep me\""), "{text}");
}

#[test]
fn adding_never_overwrites_a_snag() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "First", "--topic=a"]);
    fs::remove_file(sandbox.store().join("app/next-id")).unwrap();

    sandbox.run(&["add", "Second", "--topic=a"]);

    assert_eq!(sandbox.run(&["list"]), "a\n  1  First\n  2  Second\n");
}

#[test]
fn a_file_with_another_kind_of_name_is_not_a_snag() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "First", "--topic=a"]);
    let dir = sandbox.store().join("app");
    fs::copy(dir.join("1.md"), dir.join("007.md")).unwrap();

    sandbox
        .snag(&["list"])
        .assert()
        .success()
        .stdout("a\n  1  First\n")
        .stderr("");
}

#[test]
fn bare_repos_and_submodules_have_a_list_of_their_own() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    git(root, &["init", "-q", "--bare", "server.git"]);
    git(root, &["init", "-q", "--bare", "project/.bare"]);
    sandbox.submodule("app/.git/modules/lib", "app/lib");

    for dir in [
        root.join("server.git"),
        root.join("project/.bare"),
        root.join("app/lib"),
    ] {
        sandbox
            .snag_in(&dir, &["add", "Tabs", "--topic=a"])
            .assert()
            .success();
    }

    for list in ["server", "project", "lib"] {
        assert!(sandbox.store().join(list).join("1.md").exists(), "{list}");
    }
}

#[test]
fn a_hidden_git_directory_can_have_any_name() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    git(root, &["init", "-q", "--bare", "project/.repo"]);

    sandbox
        .snag_in(&root.join("project/.repo"), &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    assert!(sandbox.store().join("project/1.md").exists());
}

#[test]
fn a_list_belongs_to_one_repo_which_can_be_moved() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let other = sandbox.dir.path().join("elsewhere/app");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);

    sandbox
        .snag_in(&other, &["list"])
        .assert()
        .failure()
        .stderr(contains("belongs to").and(contains("SNAG_DIR")));

    fs::remove_dir_all(&other).unwrap();
    fs::rename(sandbox.repo(), &other).unwrap();
    sandbox
        .snag_in(&other, &["list"])
        .assert()
        .success()
        .stdout(contains("Tabs"));
}

#[test]
fn the_history_is_kept_when_the_user_ignores_files_of_that_name() {
    let sandbox = Sandbox::new();
    let config = sandbox.dir.path().join("config/git");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("ignore"), "app\n*.md\n").unwrap();

    sandbox.run(&["add", "Tabs", "--topic=a"]);

    let files = git(&sandbox.store(), &["ls-files"]);
    assert!(files.contains("app/1.md"), "{files}");
}

#[test]
fn a_change_counts_when_only_its_history_could_not_be_saved() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "First", "--topic=a"]);
    let lock = sandbox.store().join(".git/index.lock");
    fs::write(&lock, "").unwrap();

    sandbox
        .snag(&["add", "Second", "--topic=a"])
        .assert()
        .success()
        .stdout("2\n")
        .stderr(contains("could not save the history"));

    fs::remove_file(lock).unwrap();
    sandbox.run(&["add", "Third", "--topic=a"]);
    let files = git(&sandbox.store(), &["ls-files"]);
    assert!(files.contains("app/2.md"), "{files}");
}

#[test]
fn a_broken_file_says_how_to_get_rid_of_it() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Broken", "--topic=a"]);
    fs::write(sandbox.store().join("app/1.md"), "oops").unwrap();

    sandbox
        .snag(&["done", "1"])
        .assert()
        .failure()
        .stderr(contains("app/1.md, so fix or delete it"));
}

#[test]
fn sync_fails_when_it_could_not_read_a_snag() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Broken", "--topic=a"]);
    fs::write(sandbox.store().join("app/1.md"), "oops").unwrap();

    sandbox
        .snag(&["sync"])
        .assert()
        .failure()
        .stderr(contains("1 could not be checked"));
}

#[test]
fn sync_opens_a_taken_snag_whose_pr_was_closed_before_it_was_seen() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);

    let list = sandbox.list_after_sync_with(CLOSED);

    assert_eq!(list, "a\n  1  Tabs\n");
}

#[test]
fn sync_follows_your_own_pr_from_a_fork() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);

    let from_my_fork = OPEN.replace("Repository\":false", "Repository\":true");
    let list = sandbox.list_after_sync_with(&from_my_fork);

    assert!(list.contains("Tabs\n     PR #12"), "{list}");
}

/// With an author, `gh` matches every branch that starts with the name.
#[test]
fn sync_ignores_your_pr_from_a_branch_whose_name_only_starts_the_same() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    sandbox.run(&["take", "1"]);
    let from_my_fork = MERGED
        .replace("Repository\":false", "Repository\":true")
        .replace("fix/tabs", "fix/tabs-on-mobile");

    let list = sandbox.list_after_sync_with(&from_my_fork);

    assert!(list.contains("in progress on fix/tabs"), "{list}");
}

#[test]
fn adding_says_when_sync_cannot_follow_what_a_snag_waits_for() {
    let sandbox = Sandbox::new();

    for (waiting_for, warning) in [("#12", ""), ("2027-01-31", ""), ("12", "can't tell when")] {
        sandbox
            .snag(&["add", "Tabs", "--topic=a", "--waiting-for", waiting_for])
            .assert()
            .success()
            .stderr(contains(warning));
    }
}

#[test]
fn a_command_finishes_its_work_when_nobody_reads_its_output() {
    let sandbox = Sandbox::new();
    for title in ["First", "Second"] {
        sandbox.run(&["add", title, "--topic=a", "--waiting-for=2020-01-31"]);
    }

    let mut command = Process::new("sh");
    command.args(["-c", "sleep 0.2; exec \"$0\" sync"]);
    command.arg(assert_cmd::cargo::cargo_bin("snag"));
    let mut child = command
        .current_dir(sandbox.repo())
        .env("SNAG_DIR", sandbox.store())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();

    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(sandbox.run(&["list"]), "a\n  1  First\n  2  Second\n");
}

#[test]
fn a_snag_that_is_not_in_the_history_yet_is_not_removed() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "First", "--topic=a"]);
    fs::write(sandbox.store().join(".git/index.lock"), "").unwrap();
    sandbox.run(&["add", "Second", "--topic=a"]);

    sandbox
        .snag(&["done", "2"])
        .assert()
        .failure()
        .stderr(contains("could not save the history"));

    assert!(sandbox.run(&["list"]).contains("Second"));
}

#[test]
fn a_command_that_fails_does_not_claim_the_list() {
    let sandbox = Sandbox::new();
    let other = sandbox.dir.path().join("elsewhere/app");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);

    sandbox.snag_in(&other, &["done", "1"]).assert().failure();

    sandbox.run(&["add", "Tabs", "--topic=a"]);
}

#[test]
fn a_submodule_has_one_list_in_all_worktrees_of_its_project() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    add_worktree(&sandbox.repo(), "../other");
    sandbox.submodule("app/.git/modules/lib", "app/lib");
    sandbox.submodule("app/.git/worktrees/other/modules/lib", "other/lib");
    sandbox
        .snag_in(&root.join("app/lib"), &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    sandbox
        .snag_in(&root.join("other/lib"), &["list"])
        .assert()
        .success()
        .stdout(contains("Tabs"));
}

#[test]
fn worktrees_share_the_list_of_a_submodule_whatever_the_git_directory_is_called() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    git(root, &["init", "-q", "--bare", "project/.bare"]);
    for worktree in ["one", "two"] {
        add_worktree(&root.join("project/.bare"), &format!("../{worktree}"));
        // Like git does with core.preferSymlinkRefs.
        let head = root.join(format!("project/.bare/worktrees/{worktree}/HEAD"));
        fs::remove_file(&head).unwrap();
        symlink(format!("refs/heads/{worktree}"), head).unwrap();
        sandbox.submodule(
            &format!("project/.bare/worktrees/{worktree}/modules/.vim"),
            &format!("project/{worktree}/vim"),
        );
    }
    sandbox
        .snag_in(&root.join("project/one/vim"), &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    sandbox
        .snag_in(&root.join("project/two/vim"), &["list"])
        .assert()
        .success()
        .stdout(contains("Tabs"));
    assert!(sandbox.store().join(".vim/1.md").exists());

    // Older versions stored the directory of the worktree.
    let owner = root.join("project/.bare/worktrees/one/modules/.vim");
    let owner = owner.canonicalize().unwrap();
    fs::write(sandbox.store().join(".vim/repo"), owner.to_str().unwrap()).unwrap();
    sandbox
        .snag_in(&root.join("project/one/vim"), &["list"])
        .assert()
        .success();
}

#[test]
fn a_submodule_that_is_only_in_a_worktree_keeps_its_list_to_itself() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    add_worktree(&sandbox.repo(), "../other");
    sandbox.submodule("app/.git/worktrees/other/modules/lib", "other/lib");
    git(root, &["init", "-q", "elsewhere/lib"]);
    sandbox
        .snag_in(&root.join("other/lib"), &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    sandbox
        .snag_in(&root.join("elsewhere/lib"), &["list"])
        .assert()
        .failure()
        .stderr(contains("belongs to"));
}

#[test]
fn a_repo_in_a_directory_called_modules_is_not_a_submodule() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    git(root, &["init", "-q", "--bare", "project"]);
    git(root, &["init", "-q", "project/modules/tabs"]);

    sandbox
        .snag_in(
            &root.join("project/modules/tabs"),
            &["add", "Tabs", "--topic=a"],
        )
        .assert()
        .success();

    assert!(sandbox.store().join("tabs/1.md").exists());
}

#[test]
fn a_submodule_can_have_a_name_that_starts_with_a_dot() {
    let sandbox = Sandbox::new();
    let root = sandbox.dir.path();
    sandbox.submodule("app/.git/modules/.vim", "app/vim");

    sandbox
        .snag_in(&root.join("app/vim"), &["add", "Tabs", "--topic=a"])
        .assert()
        .success();

    assert!(sandbox.store().join(".vim/1.md").exists());
}

#[test]
fn a_field_added_by_hand_does_not_change_the_json() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a"]);
    let before = sandbox.run(&["list", "--json"]);
    let file = sandbox.store().join("app/1.md");
    let text = fs::read_to_string(&file).unwrap();
    let fields = "+++\nid = \"LIN-12\"\nchecked = 2026-12-25\n";
    fs::write(&file, text.replacen("+++\n", fields, 1)).unwrap();

    assert_eq!(sandbox.run(&["list", "--json"]), before);
}

#[test]
fn sync_opens_a_snag_when_the_issue_it_waits_for_is_closed() {
    let sandbox = Sandbox::new();
    sandbox.run(&["add", "Tabs", "--topic=a", "--waiting-for=#40"]);
    sandbox.gh("if [ \"$1\" = issue ]; then echo '{\"state\":\"CLOSED\"}'; else echo 'not a PR' >&2; exit 1; fi");

    sandbox.run(&["sync"]);

    assert_eq!(sandbox.run(&["list"]), "a\n  1  Tabs\n");
}
