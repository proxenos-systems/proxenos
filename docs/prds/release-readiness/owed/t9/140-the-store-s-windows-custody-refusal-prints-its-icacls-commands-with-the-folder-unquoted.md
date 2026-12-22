# owed/release-readiness/t9/140 — The store's Windows custody refusal prints its icacls commands with the folder unquoted

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None. The refusal itself holds; only the commands it prints fail on a folder
> whose path holds a space.
> **Filed:** 2026-12-16 — rr-batch, from PR #948's local round 2 (an aside the arbiter kept out of that PR); number assigned by the orchestrator
> **Fixed:** PR #996 (2026-12-21) — shipped crates/proxenos-store/src/lib.rs::Custody; deviation the commands still print the placeholder `<dir>` and not the real folder, so the pin holds no real path with a space, a `$` in the folder's path is expanded by PowerShell inside the quotes (from its quoting rules, not run, and the changelog says to put a backtick before it), each grant is quoted too because PowerShell runs a bare `(OI)` as a command, and the pin runs on every OS, not only on Windows; pin proxenos-store::the_custody_refusal_prints_commands_that_paste_whole; run 20261222-033604Z-95334-000000 MET 0/1; applies when proxd refuses a Windows state directory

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

**Proof (2026-12-21, PR #996's cited batch).** macOS, suite `discriminate`, at `8ac9246858584c6308a7def176792fb909a88e2a`, predictions frozen before the run. Control, unspliced: `20261222-033602Z-93629-000000`, VIOLATED, 1 run, 1 passed. Each splice takes the quotes off one part; each is MET, 1 run, 1 failed, at `crates/proxenos-store/src/lib.rs:878:13`:

- the first folder: `20261222-033604Z-95334-000000`;
- the second folder: `20261222-033630Z-26036-000000`;
- the account's grant: `20261222-033645Z-43614-000000`;
- SYSTEM's grant: `20261222-033700Z-60605-000000`.

How the two shells read the commands was measured once on a Windows 11 box, with a stand-in for `icacls` that prints its arguments: in PowerShell 5.1 and 7.7.1 the bare grants fail and the quoted ones arrive whole; in `cmd` both do. `icacls` itself was not run.
