# owed/release-readiness/t9/111 — The Windows key-file check does not judge the key file's owner

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** The first public production release; its first step is the run that confirms it (the operator's pick, rr-867-secreview-d1-1);
> and **the first signed Windows binary** (rr-src2-list2-picks-1): fixed before it ships; accepted at the
> source gate (PRD SRC-2) and named in `docs/security-posture.md`.
> **Filed:** 2026-11-30 — join-r2b, from #867's second security review (rr-867-secreview-d1-1); number assigned by the orchestrator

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
