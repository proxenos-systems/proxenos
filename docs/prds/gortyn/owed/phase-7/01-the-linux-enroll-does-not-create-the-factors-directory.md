# owed/gortyn/phase-7/01 — the Linux `enroll` does not create the factors directory

> **Status:** Follow-up
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-21 — gortyn/7.4 builder, the local read-only pre-check of the 7.4 docs PR
> **Follow-up:** the next gortyn phase close (operator ruling, 2026-10-22): candidate 1, `enroll` creates the directory 0700 + a test row, in a later sub-PR

## The gap

`proxenos-factor enroll <dir> --serial <n>` refuses a factors directory that does not exist
(`check_dir`, `crates/proxenos-factor/src/enroll.rs`: "cannot be read (missing?)"), and nothing on
Linux creates `<state_dir>/approval/factors`: proxd only reads it
(`proxenos-daemon/src/approval/enrollment.rs`), selfhost's `ensure_dirs` makes `bin`, `state`
and `logs` only, and the Linux app makes none. The Mac helper creates it (`createDirectory` in
`macos/proxenos-approval/main.swift`, both enroll modes). So the first Linux enroll on a fresh
seat refuses, before any token or PIN step (nothing spent, nothing written).

## Bounds

A usability defect, not a security one: the refusal is typed and early, and the check that the
directory is this euid's and writable by no one else stays the guard either way.
`docs/user/yubikey-approval.md` tells the operator to `mkdir -p -m 700` it first (gortyn/7.4).

## Candidate fixes

1. `enroll` creates the directory (mode 0700, this euid) when it is absent, as the Mac helper
   does, then applies `check_dir` unchanged; a test row for the absent case.
2. selfhost's `ensure_dirs` and the Linux app's install create it; the runbook's `mkdir` line
   goes away with either.
