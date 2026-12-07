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

- Add the option tables (`sudo` long options and `-R`/`-T`, `nice --adjustment`, `timeout -s`/`--signal`/
  `-k`/`--kill-after` and decimal durations, `caffeinate -t`/`-w`, `exec -a`, the flags of `time`,
  `command` and `nohup`) and the wrappers (`noglob`, `stdbuf`, `arch`, `elif`), skip leading
  redirections, and add a row per shape; or treat any unknown token before `git` as a wrapper, with rows
  for commands that take `git` as an argument and must stay silent (`echo git reset --hard`, `man git`).
- Salvage from #902's head: 38186c9acbc123db27ce8b70b1135bc7d930c3e0 (the move into `shellsplit.py`),
  b2c13e140c7792073db4bf1f048c39df04632efe (wrapper option tables, basename read), and
  f49066f21c40b0a68bfc2c7e585ea7c47877fa0d with 51aade9c62db38b03b5038175055bdaa81856559 (no heredoc
  delimiter inside quotes, arithmetic, `${..}`, `$'..'` or a comment), each with rows.
- Alone, b2c13e14 false-denies behind `env -C` and f49066f2 passes a reset after a quoted line in a heredoc
  in `"$(..)"` (bisected on copies of #902's commits, not measured on main): take #902's two review
  fixes too. The guard checks the tree of the directory that `env -C`/`--chdir` or `sudo -D`/`--chdir=`
  names, not the cwd; and `strip_heredocs` reads a `$(` inside a double quote as opening an unquoted
  context until its `)`, so a heredoc body there drops as a unit. Both are in
  7729bace6281c5676f39ed2e2646252b26123ac8, a local commit never pushed, which may not exist outside the
  machine that made it.
- Either way, an option check stops at `--` (#902's fixer form let `git log ... -- --oneline` through;
  #902's /review), and a closed list of allowed forms beats a ban list (banned format placeholders leaked
  `%-%GG`; #902's local round 3, 9f16f9d7).
