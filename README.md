# snag

A small, local list of problems you find while working on something else.

In British building work, a snag list holds the small defects found in a nearly finished house, to be fixed before handover. `snag` keeps one for each of your repos: outside the repo, shared by its worktrees, and safe to use from several terminals and coding agents at once. It knows about pull requests, so the list keeps itself up to date.

Why it works this way, and what it leaves out on purpose, is in [BETS.md](BETS.md).

## Install

```bash
mise install
mise run install   # cargo install
```

`snag sync` needs [`gh`](https://cli.github.com), logged in.

## Use

```bash
snag add "Tabs forget their order" --topic "tab bar" \
  --file src/tabs.ts --found "the review of #12" --body - <<'EOT'
Reload after dragging a tab: the old order is back.
Hunch: the write is dropped when the page unloads.
EOT

snag list                 # by topic, with what holds each one up
snag list 1               # everything about one
snag list --all --json    # with the rejected ones, for scripts

snag take 1 3             # claim them for the current branch: all or none
snag sync                 # catch up with GitHub; -n only says what would change
snag done 3               # off the list
snag done 4 --rejected "too rare, and it fails closed"
```

A new snag can also start out as `--waiting-for`, `--parked` or `--rejected`.

| Status | Meaning | What `snag sync` does |
| --- | --- | --- |
| `open` | Can be taken | |
| `waiting` | For a PR (`#12`), a date (`2027-01-31`) or something else | Opens it when the PR is merged or closed, or the date is there |
| `in-progress` | Taken, on a branch | Moves it to `pr` when the branch has one, or removes it when that's merged already |
| `pr` | In review | Removes it when the PR is merged, opens it again when the PR is closed |
| `parked` | Not now | |
| `rejected` | Not ever, with the reason, so it isn't argued again | |

`snag take` only takes open ones.

## The files

Each snag is a Markdown file, `~/.local/state/snag/<repo>/<number>.md` (`$XDG_STATE_HOME` and `$SNAG_DIR` change where), with its fields as TOML at the top:

```markdown
+++
title = "Tabs forget their order"
topic = "tab bar"
status = "waiting"
waiting-for = "#12"
files = ["src/tabs.ts"]
found = "the review of #12"
+++

Reload after dragging a tab: the old order is back.
```

Edit them however you like: that's also how you park a snag, open it again or change its topic. `parked` and `rejected` need a `reason`.

The directory is a git repo of its own, with a commit for every change. Edits by hand are committed at the next change. To get a snag back that was removed:

```bash
cd ~/.local/state/snag
git log --oneline -- app/3.md
git checkout <commit before it was removed> -- app/3.md
```

`<repo>` is the name of the main checkout's directory, so two repos with the same directory name share a list.

## Develop

```bash
mise run test
mise run lint
```

The tests run the real binary in a sandbox with a fake `gh`, so they never touch your list or GitHub.
