# owed/gortyn/phase-7/01 — the Linux `enroll` does not create the factors directory

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-21 — gortyn/7.4 builder, the local read-only pre-check of the 7.4 docs PR
> **Fixed:** 1d7271c6 (2026-10-22) — candidate 1 (operator ruling, 2026-10-22): `enroll` makes the directory's parent and then the directory, each by one non-recursive `mkdir` at 0700, just before `check_dir`, which is unchanged; the parent's `mkdir` fails without the state directory, so at most two levels are created and a wrong path still refuses; an existing directory, parent, link or file is untouched; deviation: the bound is by construction rather than the ruled explicit grandparent check, which a splice showed redundant (arbiter ruling, 2026-10-22), and unlike the Mac helper (at write time, every intermediate) the directory is made before the token step, so a failed enroll leaves an empty 0700 directory the next one proceeds over; the runbook's `mkdir`/`chmod` step is gone; pinned by `an_absent_factors_directory_is_created_owner_only` and the three-levels row of `a_directory_proxd_would_not_read_is_refused_first`, red under each splice (no call, `recursive(true)`, mode 0755, no parent `mkdir`).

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
