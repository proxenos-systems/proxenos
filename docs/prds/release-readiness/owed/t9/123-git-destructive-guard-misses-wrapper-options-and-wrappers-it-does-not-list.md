# owed/release-readiness/t9/123 — git-destructive-guard misses wrapper options and wrappers it does not list

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** No: agent tooling, not shipped in the product, and the guard catches a session's own typed
> command, not a hostile one.
> **Filed:** 2026-12-06 — the headless-fixer PR's local round 1 (#902, closed unmerged); number assigned
> by the orchestrator

## The gap

`.claude/hooks/git-destructive-guard.py` finds `git` at the command's head after environment assignments,
the bare words in its `WRAPPERS` set, and `timeout` followed by dash tokens and whole-number values (`5`,
`5s`), stopping at an option's word value (`-s KILL`) or a fraction (`1.5`); it skips no other wrapper's
options and compares a token's whole spelling, not its basename. Measured on origin/main
8cdbb51927bb9e35f40cec9b9f6e8918e9e676c5 (a copy of the guard against a dirty fixture repository,
2026-12-06), it allows `git reset --hard` behind each of these:
- a wrapper option: `env -u X`, `env -i`, `sudo -u u`, `sudo --user root`, `sudo -iu root`, `sudo -R /`,
  `nice -n 5`, `nice --adjustment 5`, `timeout -s KILL 5`, `timeout --signal KILL 5`, `timeout 1.5`,
  `caffeinate -i`, `caffeinate -t 5`, `time -p`, `command -p`, `exec -a n`, `nohup --`;
- a wrapper by its path (`/usr/bin/env`), or one it does not list: `noglob`, `stdbuf -oL`, `arch -arm64`,
  `elif`, a leading redirection (`</dev/null git reset --hard`);
- `env -C <dir>`, whose directory's tree it would also need to read, and `env -S 'git reset --hard'`.

## Bounds

The shapes above are unusual ways to type the command. The guard's heredoc stripping lets a reset
through too, measured on the same copy: a `git reset --hard` line after a `<<` that sits inside double
or single quotes, after a `$'..'` holding `\'`, inside `${..}` or `$((..))`, or in a comment (after
whitespace or after `(`), and after a `<<<` here-string. In each the guard queues a heredoc the shell
never opens, and drops the lines up to a matching one unread. An unterminated heredoc's body also goes
unread, which matches the shell: it reads that body as text, not as commands.

## Candidate fix

- Add option tables (`sudo` long options, `-R`/`-T`; `nice --adjustment`; `timeout -s`/`--signal`,
  `-k`/`--kill-after`, decimal durations; `caffeinate -t`/`-w`; `exec -a`; `time`/`command`/`nohup` flags),
  wrappers `noglob`/`stdbuf`/`arch`/`elif`, skip leading redirections, a row per shape; or take any unknown
  token before `git` as a wrapper, silent rows for `git` as an argument (`echo git reset --hard`, `man git`).
  Either way, an option check stops at `--` (#902's /review: `git log ... -- --oneline` passed its fixer form)
  and allow-lists beat ban lists (its local round 3, 9f16f9d7: a format-placeholder ban leaked `%-%GG`).
- Salvage, with rows, from #902's head: 38186c9acbc123db27ce8b70b1135bc7d930c3e0 (move into `shellsplit.py`),
  f49066f21c40b0a68bfc2c7e585ea7c47877fa0d + 51aade9c62db38b03b5038175055bdaa81856559 (no heredoc delimiter in
  quotes, arithmetic, `${..}`, `$'..'`, comments) and b2c13e140c7792073db4bf1f048c39df04632efe (option tables,
  basename read). Alone, b2c13e14 false-denies behind `env -C`; f49066f2 passes a reset after a quoted line in
  a heredoc in `"$(..)"` (bisected on copies of #902's commits, not measured on main): add #902's two review
  fixes, in 7729bace6281c5676f39ed2e2646252b26123ac8 on branch chore/headless-fixer, described in its message.
