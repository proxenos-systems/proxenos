# owed/release-readiness/t9/111 — The Windows key-file check does not judge the key file's owner

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** The first public production release; its first step is the run that confirms it (the operator's pick, rr-867-secreview-d1-1);
> and **the first signed Windows binary** (rr-src2-list2-picks-1): fixed before it ships; accepted at the
> source gate (PRD SRC-2) and named in `docs/security-posture.md` until its fix.
> **Filed:** 2026-11-30 — join-r2b, from #867's second security review (rr-867-secreview-d1-1); number assigned by the orchestrator
> **Fixed:** PR #1036 (2026-12-23) — shipped crates/proxenos-ipc/src/dir_custody.rs::file_owner_admitted; deviation the check itself shipped in PR #948 and this PR brings the suite and the proof, the owners of the key files on both installed Windows seats were read on 2026-12-16 and are the daemon's account, and no proxd was run, neither unelevated nor elevated nor as SYSTEM, the tests call the key loaders; pin crates/proxenos-mesh/src/keyfile.rs::a_key_file_owned_outside_the_trusted_set_is_refused; run 20261223-092957Z-2276-000000 MET 0/1; applies when proxd runs on Windows

## Shipped (2026-12-15, proved 2026-12-23)

Step 2, the code and the invariant's text, in PR #948:

- On Windows the mesh key loaders refuse a key file owned by anyone but the daemon's account,
  SYSTEM or Administrators, before they judge its access entries. The set is
  `file_owner_admitted` (`crates/proxenos-ipc/src/dir_custody.rs`), shared with the state files.
  The sections below describe the check as it was when this was filed.
- The rule itself is pinned on every platform.

Steps 1 and 3, on a Windows seat under an elevated token, at 15f96b23 (PR #1036's suite
`discriminate-ignored-package`):

- `a_key_file_owned_outside_the_trusted_set_is_refused`: a key file owned by NETWORK SERVICE or by
  Users is refused by all four loaders. Control `20261223-092954Z-27328-000000` VIOLATED, 1 run /
  1 passed. With the refusal of a foreign owner taken out of `check_permissions`
  (`crates/proxenos-mesh/src/keyfile.rs`, patch `f8ef08cc15036b73`):
  `20261223-092957Z-2276-000000` MET, 1 run / 1 failed, on the missing refusal.
- `a_key_file_owned_by_administrators_loads`: control `20261223-092955Z-11488-000000` VIOLATED, 1
  run / 1 passed. With Administrators taken out of `file_owner_admitted`
  (`crates/proxenos-ipc/src/dir_custody.rs`, patch `d3144da75dc540b2`):
  `20261223-093010Z-18936-000000` MET, 1 run / 1 failed, on the foreign owner.
- Both tests are `#[ignore]`d, because they need an elevated token, so CI does not run them.

The owners of the key files on both installed Windows seats were read on 2026-12-16: each is the
account that runs proxd, an owner this check admits.

Since `future/0179` the refusal stands in `check_owner_only` (`crates/proxenos-ipc/src/owner_only.rs`), and no
longer in `check_permissions`.

Not run: proxd itself, neither unelevated nor elevated nor as SYSTEM. The tests call the key
loaders.

## The gap

On Windows the mesh key-file check (`crates/proxenos-mesh/src/keyfile.rs`, through
`crates/proxenos-ipc/src/file_acl.rs`) judges a key file's access entries, but not its owner. The
rule for the daemon's other trusted files (`crates/proxenos-ipc/src/dir_custody.rs`) does judge the
owner. So a key file owned by another account passes the check, and an owner can change a file's
access. An owner that is a group passes too.

The review read that a daemon running unelevated, as the shipped seats do, fails closed on such a
file, and that an elevated or SYSTEM daemon would load it. Pre-existing: #867 changed only the Unix
arm, by ruling (rr-867-t9-103-plan-1).

This item is a reading of the code. Nothing in it was run.

## What closing it takes

1. The run that confirms it, on a Windows seat under an elevated token: a key file owned by another
   account; what the loader does.
2. The Windows arm requires the owner set of the trusted files' rule. The invariant's custody text
   follows it (normative: the operator's words).
3. A pin each way, on a Windows host.
