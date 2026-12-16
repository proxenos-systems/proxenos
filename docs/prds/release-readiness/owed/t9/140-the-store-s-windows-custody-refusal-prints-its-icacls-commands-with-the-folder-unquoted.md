# owed/release-readiness/t9/140 — The store's Windows custody refusal prints its icacls commands with the folder unquoted

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None. The refusal itself holds; only the commands it prints fail on a folder
> whose path holds a space.
> **Filed:** 2026-12-16 — rr-batch, from PR #948's local round 2 (an aside the arbiter kept out of that PR); number assigned by the orchestrator

## The gap

When a Windows state directory fails the custody check, `StoreError::Custody`
(`crates/proxenos-store/src/lib.rs`) tells the operator to run two commands:
`icacls <dir> /setowner *{account}` and `icacls <dir> /inheritance:r /grant:r …`. `<dir>`
stands unquoted in both. A profile or a chosen folder can hold a space, and pasted with such a
folder in place of `<dir>`, each command splits at the space and fails.

PR #948 fixed the same fault in the mesh key-file refusals (the macOS `chmod -N` fixes and the
Windows `icacls` fixes now quote the path). The store's message predates it and was outside that
PR's diff.

## Candidate fix

- Quote `<dir>` in both commands: `icacls "<dir>" /setowner *{account}` and
  `icacls "<dir>" /inheritance:r /grant:r …`.
- A pin with a space in the path, asserting both commands as printed, in the shape of
  `the_foreign_owner_refusal_prints_a_pasteable_fix` (`crates/proxenos-mesh/src/keyfile.rs`):
  a plain `cfg(windows)` test, not ignored, so CI's Windows lane runs it.
