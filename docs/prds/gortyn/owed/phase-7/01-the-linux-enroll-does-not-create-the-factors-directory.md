# owed/gortyn/phase-7/01 — the Linux `enroll` does not create the factors directory

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-21 — gortyn/7.4 builder, the local read-only pre-check of the 7.4 docs PR
> **Fixed:** #735 — a2639a49 and its review round (2026-10-22) — proxd on Linux makes `<state_dir>/approval/factors` at startup (the Mac helper makes it itself, unchanged), just after `Store::open` (which makes the state directory) and before the approval startup line, as its own euid at the one path it reads: `approval/` then `factors/`, each by one non-recursive `mkdir` at 0700, anything already there left as it is, any other failure a WARN with the path as a field and never a refusal, and the state directory never made there; `enroll` is unchanged and creates nothing; the runbook keeps a `mkdir` of both levels only for a seat where the directory is still missing after proxd has started; deviation: candidate 1 (`enroll` creates the directory) withdrawn after #734's review, which found it created mistyped paths, left root-owned directories after `sudo`, and broke P7-8's "nothing on disk while the PIN is asked" (operator ruling, 2026-10-22: candidate (B), creation where the path is derived); pinned by `startup_makes_the_factors_directory_owner_only_and_warns_when_it_cannot`, red under each splice (no `approval/` `mkdir`, mode 0600, the error swallowed, `recursive(true)`; mode 0777 too, under a umask that lets group or other bits through, 022 included), and by `main_makes_the_factors_directory_after_the_store_opens` (the call `cfg(target_os = "linux")`, after `Store::open`, before the startup line), red with the call deleted or moved above `Store::open`.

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

*History (2026-10-22):* the close triage ruled this a Follow-up for candidate 1, `enroll`
creating the directory 0700 with a test row. That ruling was superseded the same day by
the operator's ruling of (B), after #734's review.
