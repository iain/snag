# Bets

What we believe about this tool, and how we'd find out we're wrong. The name comes from Shape Up's [Bets, Not Backlogs](https://basecamp.com/shapeup/2.1-chapter-07): this isn't a list of features to work through. An idea only gets built when using `snag` shows it's needed.

## What we bet on

1. **Small, local and low-stakes beats a shared tracker.** Big, confirmed work that everybody should see belongs in the project's issues. Small problems rot there, or never get written down. *Wrong if* the list becomes a pile nobody works through.
2. **The list should know when something can be done.** Trackers manage tasks; this one follows pull requests, so nobody has to remember that #12 is merged. *Wrong if* we still correct statuses by hand after a `sync`.
3. **The tool does the bookkeeping, people and agents do the judging.** What fits together, what's harmful and what to reject isn't decided here. *Wrong if* every session needs the same long instructions to use it. *Tested* in December 2026, with six sessions of one model in a tiny project: the three lines in the README were enough. What went wrong before that, such as skipping `sync`, was solved in the help of the commands. It doesn't show yet if topics stay useful in a big project.
4. **Plain files outlive the tool.** Markdown you can open in any editor, and a git log of every change. Walking away costs nothing. *Wrong if* reading files gets slow, or edits by hand keep breaking them.
5. **Several sessions will work at once.** Claiming is one step, so two can't start on the same snag. *Wrong if* it still happens.
6. **A command line is enough for agents.** They run commands well, and people, scripts and tests use the same interface. *Wrong if* we want the list somewhere without a shell.

## Not now

Each of these waits for the reason next to it.

| Idea | Build it when |
| --- | --- |
| `snag stale`: open snags to check again after about 60 days, and rejected ones whose files changed | Old entries turn out to be wrong when we get to them |
| `snag doctor`: check `gh`, the files and the history | Something breaks and it takes a while to see why |
| Commands for parking, opening again and changing a topic | Editing the file gets in the way |
| `snag list` for all repos at once | We wonder what's open everywhere, and go through the repos one by one |
| An MCP server | Bet 6 is lost. Then a thin layer over the same code |
| Snags waiting for other snags | Topics and PRs don't say enough about the order |
| Releases, so mise can install it without Rust | It's used on a second machine |

## Not ever

- A web app, accounts, or sync between people: that's an issue tracker.
- Mentioning the list in PRs, commits or anything else colleagues see.
- Priorities, estimates and due dates.
