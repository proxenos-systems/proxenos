# future/0311 — selfhost: a failed install can't resume at the same build, and dirty trees share one stamp

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not a release gate. To be fixed in one follow-up PR off
> `main` after gortyn/phase-7 merges there: A2's guard exists only on that
> branch. The guard (`stamp()` in `tools/selfhost/selfhost` refuses a build
> stamp that `current` or `lkg` already names, before any byte changes) has
> two costs. (1) When `selfhost install` starts a build whose daemon then
> fails its health check, `current` and `lkg` both name that build, and no
> selfhost command runs the skipped steps (the bundle's updater,
> `register_backend`, `assert_seeded_recipe`) without deleting state or
> moving `current` and `lkg` twice. (2) Every dirty tree at one commit
> stamps `<sha>-dirty`, so a second `selfhost update` from an edited dirty
> tree is refused until the developer commits or installs another build.
> **Trigger:** (1) gortyn/phase-7 on `main` (the follow-up PR, by the
> operator's ruling of 2026-10-16); (2) a reported install stuck after a
> health failure; (3) the next change to `git_stamp` or `stamp()`.
> **Related:** `tools/selfhost/selfhost` (`git_stamp`, `stamp()`, the
> downgrade check's `*-dirty` case, `prune`, install's health-failure
> message); `tools/selfhost/test-selfhost-layout.sh` (the same-stamp rows);
> `docs/prds/gortyn/phase-7-code-security-review.md` (§Addendum: A2,
> #675's round-1 table, §Residuals); #675's round-1 threads
> `selfhost:1101` and `selfhost:1559`.

## What is known

- A2's guard (GPT-6 Astra, `3a27db37`) keeps the running build and the
  rollback target untouched by construction. Before it, a dirty rebuild
  replaced the running build's helper before the smoke test and could
  destroy the rollback set even when the update failed. The operator
  accepted its refusals (2026-10-16).
- #675 shipped the health-failure message (`73ba6540`, `139a6a4a`). It
  names the next step that works (`selfhost stop`, `start`, `status`), the
  steps that did not run, both routes that run them and their costs, and
  the hand steps. The message stays.
- `git_stamp` appends `-dirty` when `git status --porcelain` prints
  anything. A bundle's stamp never carries it: the packaging script
  refuses to build a bundle from a dirty tree.
- A build directory is 184 MB on mac-dev (two builds, measured
  2026-10-16). `prune` keeps `SELFHOST_KEEP` builds (default 5) plus
  `current` and `lkg`.
- The downgrade check skips its compare for a running stamp of `(none)` or
  `*-dirty` (`selfhost:832`). A new stamp form must still match there.

## Candidate fixes

1. **A resume path for install (`selfhost:1559`, option (b)).** When
   `current`, `lkg` and the candidate's stamp are one build and the
   installed bytes match the candidate's, skip the copy and run only the
   steps after the health check. It is a scoped loosening of A2's guard,
   approved in principle by the operator for the follow-up. Open: which
   files "match" covers (proxd, the helpers, the VMM, the client) and how
   they are compared.
2. **Per-build dirty stamps (`selfhost:1101`).** A dirty stamp such as
   `<sha>-dirty-<short hash of the diff>`, so two different dirty trees no
   longer collide, while an identical rebuild still meets A2's guard.
   `prune` bounds the disk. Open: what the hash covers (`git diff HEAD`
   misses untracked files), and every reader of the stamp, the `*-dirty`
   case first.

Either fix is pinned in `test-selfhost-layout.sh` beside the same-stamp
rows.
