# owed/release-readiness/t9/123 — git-destructive-guard misses wrapper options and wrappers it does not list

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** No: agent tooling, not shipped in the product; every shape below passed the guard before
> the headless-fixer PR too, and the guard catches a session's own typed command, not a hostile one.
> **Filed:** 2026-12-06 — headless-fixer, local round 1 (rr-hf-r1-triage-1); number assigned by the
> orchestrator

## The gap

`.claude/hooks/git-destructive-guard.py` finds `git` at the command's head after environment assignments
and the wrappers in `shellsplit.WRAPPERS`, skipping the options of `env`, `sudo` and `nice` that
`shellsplit.WRAPPER_VALUE_OPTS` lists, and `timeout`'s options and duration by its own rule. The
headless-fixer PR's local rounds measured 19 shapes in front of `git reset --hard` in a dirty tree that it
allows, each allowed before that PR too:

- wrapper options it does not skip: `sudo --user root`, `sudo -iu root`, `sudo -R /`, `nice --adjustment
  5`, `timeout -s KILL 5`, `timeout --signal KILL 5`, `timeout 1.5`, `caffeinate -i`, `caffeinate -t 5`,
  `time -p`, `command -p`, `exec -a n`, `nohup --`;
- wrappers it does not list: `noglob`, `stdbuf -oL`, `arch -arm64`, `elif`, and a leading redirection
  (`</dev/null git reset --hard`);
- a quoted command run by `env -S` (`env -S 'git reset --hard'`): `command_head` skips the value as an
  option argument.

The headless-fixer guard reads the head with the same `command_head` and names the same shapes in front
of claude as residuals of its own (rr-hf-review1-triage-1).

## Bounds

The shapes are unusual ways to type the command. The heredoc-stripping shapes the same rounds found (a
`<<` inside quotes, `$'..'`, `${..}`, arithmetic, or a comment after whitespace, `;&|(<>` or a plain
subshell's `)`) are fixed in that PR, in the shared `shellsplit.strip_heredocs`. A quote inside a heredoc
body in `"$(..)"` is fixed there too (rr-hf-review1-triage-1). Not fixed, and passing the git guard
before that PR too: a `<<` after a quote nested inside `"${..}"` or a backtick within double quotes, and a
`<<` in a comment after a case pattern's `)` or an arithmetic command's `))`.

## Candidate fixes

- Add the option tables (`sudo` long options and `-R`/`-T`, `nice --adjustment`, `timeout -s`/`--signal`/
  `-k`/`--kill-after` and decimal durations, `caffeinate -t`/`-w`, `exec -a`, the flags of `time`,
  `command` and `nohup`) and the wrappers (`noglob`, `stdbuf`, `arch`, `elif`), skip leading
  redirections, and add a row per shape; the class stays open.
- Treat any unknown token before `git` in a segment as a wrapper (find `git` as the first word that is
  a command name after the segment's start), with rows for the commands that take `git` as an argument
  and must stay silent (`echo git reset --hard`, `man git`).
