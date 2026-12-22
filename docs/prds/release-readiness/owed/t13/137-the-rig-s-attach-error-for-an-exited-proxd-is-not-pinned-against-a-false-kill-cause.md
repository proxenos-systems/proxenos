# owed/release-readiness/t13/137 — The rig's attach error for an exited proxd is not pinned against a false kill cause

> **Status:** Fixed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** cost
> **Filed:** 2026-12-09 — #910's delta review (finding 2), on code merged from main by #908; routed by the
> arbiter's triage (rr-910-delta-triage-1), filed in this form by rr-owed-910-delta-1; number assigned by the
> orchestrator
> **Fixed:** PR #994 (2026-12-21) — shipped crates/proxenos-daemon/tests/integration/common/mod.rs::attach_spawned; deviation the error now says that killing or reaping proxd failed, on the arm where try_wait itself fails too, and no pin drives that arm; pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_child_that_exits_fails_the_attach_at_once; run 20261222-025105Z-5224-000000 MET 0/1; applies when always

## The gap

On a failed attach, `attach_spawned` (`crates/proxenos-daemon/tests/integration/common/mod.rs`
:726-767) runs `child.kill()` and adds `and killing proxd failed: <err>` (:762) when it errs. The
review says that after the poll's `try_wait` has seen proxd exit, `kill()` errs, so that attach
error always gains a kill failure that never happened. `a_child_that_exits_fails_the_attach_at_once`
checks two substrings only, so it would not catch an extra cause.

## Bounds

- Test rig only; no product path.
- A source read, not a run: tokio 1.53.3 (the lockfile's) returns `Ok` from `start_kill` on a
  child already reaped, and `wait` then returns its stored status (`src/process/mod.rs`
  :1247-1252, :1326-1330, :1379-1390), so by that reading the exited arm adds no cause.
- The arm where `try_wait` itself returns `Err` (`poll proxd`) also reaches `kill()`; what that adds
  is not read.

## Candidate fix

Have the exited-child pin also assert that the error holds no `killing proxd failed`, and on the
`try_wait` error arm name the reap rather than the kill (or skip it).
