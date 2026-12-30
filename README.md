# snag

A small, local list of problems you find while working on something else.

> [!NOTE]
> This repository is a mirror. Development happens on a private server, so pull requests here can't be merged.

You're fixing one thing and notice three others. They don't belong in this pull request, they're too small for the issue tracker, and by tomorrow you've forgotten them. Put them on the list and carry on:

```console
$ snag add "Error names the wrong file" --topic sync
4

$ snag list
settings
  5  Rename the old config key
     waiting for 2027-01-31

sync
  3  Retry gives up after one timeout
     waiting for #12
  4  Error names the wrong file

tab bar
  1  Tabs forget their order
     in progress on fix/tab-order
  2  Closing the last tab leaves an empty window
     in progress on fix/tab-order
```

- **It keeps itself up to date.** `snag sync` looks at your pull requests on GitHub: a merged fix leaves the list, and what waited for #12 opens when that's merged.
- **Several sessions can share it.** All worktrees of a repo have one list, and two terminals or coding agents can't claim the same snag.
- **It stays out of the way.** The list is on your computer and not in the repo, as Markdown files with a git history of their own.

In British building work, a snag list holds the small defects found in a nearly finished house, to be fixed before handover.

## Install

With Rust 1.89 or newer:

```bash
cargo install --locked --git https://github.com/iain/snag
```

It runs on macOS and Linux. `snag sync` needs [`gh`](https://cli.github.com), logged in.

## Use

```bash
snag add "Tabs forget their order" --topic "tab bar" \
  --file src/tabs.ts --found "the review of #12" --body - <<'EOT'
Reload after dragging a tab: the old order is back.
Hunch: the write is dropped when the page unloads.
EOT

snag list                 # by topic, with what holds each one up
snag list --all --json    # with the rejected ones, for scripts
snag list --rejected      # only the rejected ones, with the reason

snag show 1               # everything about one; --json for scripts
snag show 1 --field path  # only the value of one field
snag show 1 --edit        # open its file in $VISUAL or $EDITOR

snag take 1 3             # claim them for the current branch: all or none
snag sync                 # catch up with GitHub; -n only says what would change
snag done 3               # off the list
snag done 4 --rejected "too rare, and it fails closed"

snag -C ~/code/api list   # any command, for another repo
snag list --all-repos     # the lists of all repos, from any directory
```

In a git hook, use `-C` for another repo and not `cd`: git can point every command there to the hook's repo, whatever directory it runs in. A `SNAG_DIR` that is only meant for the current repo also counts for the other one, so leave it out: `env -u SNAG_DIR snag -C ~/code/api list`.

A new snag can also start out as `--waiting-for`, `--parked` or `--rejected`.

| Status | Meaning | What `snag sync` does |
| --- | --- | --- |
| `open` | Can be taken | |
| `waiting` | For a PR or issue (`#12`), a date (`2027-01-31`) or something else | Opens it when the PR or issue is closed or merged, or the date is there. It can't follow anything else |
| `in-progress` | Taken, on a branch | Moves it to `pr` when the branch has one. When that's merged already it removes the snag, and when it's closed it opens it again |
| `pr` | In review | Removes it when the PR is merged, opens it again when the PR is closed |
| `parked` | Not now | |
| `rejected` | Not ever, with the reason, so it isn't argued again | |

`snag take` only takes open ones.

In a terminal, the list has colors and wraps long lines. `--color always` or `--color never` changes the colors, and so does setting `NO_COLOR`.

## With coding agents

Agents find a lot of small problems along the way, and then either fix them in the wrong pull request or only mention them. To have them use the list, put something like this in your own `~/.claude/CLAUDE.md`, or the `AGENTS.md` your agent reads:

```markdown
Problems you find that don't belong in the current change go on a list, with
the command `snag`. See `snag --help`. The list is private, so don't mention it
in commits, pull requests or issues.
```

Then ask for what you want done, such as "work on the tab bar snags".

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

Edit them however you like, for example with `snag show 1 --edit`. That checks the file when you close it, and doesn't overwrite what another session changed meanwhile. The editor has to wait until you close the file, so use `code --wait` and not `code`. That's how you park a snag, open it again or change its topic. `parked` and `rejected` need a `reason`. Fields of your own are kept, though `--json` leaves them out, but comments between the `+++` lines aren't.

The directory is a git repo of its own, with a commit for every change. Edits by hand are committed at the next change. To get a snag back that was removed:

```bash
cd ~/.local/state/snag
git log --oneline -- app/3.md
git checkout <commit before it was removed> -- app/3.md
```

Then set its `status` to `open`, or the next `snag sync` sees the merged PR and removes it again.

`<repo>` is the name of the main checkout's directory. The list belongs to the first repo that uses the name, also after you move it. For another repo with the same name, set `SNAG_DIR` to keep its list elsewhere. `snag list --all-repos` only shows the lists in one place, so not that one.

## Develop

With [mise](https://mise.jdx.dev):

```bash
mise install
mise run test
mise run lint
mise run install   # build this version and install it in ~/.local/bin
```

The tests run the real binary in a sandbox with a fake `gh`, so they never touch your list or GitHub.

`hk install` checks every commit in this repo. Messages follow [Conventional Commits](https://www.conventionalcommits.org), such as `feat: add colors to the list` or `fix(sync): follow the right branch`.

Changes reach `main` through a pull request, which is squashed: its title becomes the commit message, so CI checks that too. The tests run on macOS after the merge, as GitHub has few machines for it. Run them yourself first if you have a Mac, or start the CI workflow by hand for your branch.

Before you build a feature, read [BETS.md](BETS.md): it says what `snag` leaves out on purpose, and what would change that.

## License

[MIT](LICENSE)
