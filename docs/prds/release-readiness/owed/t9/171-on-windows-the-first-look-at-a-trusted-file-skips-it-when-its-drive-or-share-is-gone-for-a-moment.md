# owed/release-readiness/t9/171 — On Windows, the first look at a trusted file skips it when its drive or share is gone for a moment

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22): it needs a drive or share that fails and comes back within one check of a start.
> **Filed:** 2026-12-22 — the review of #1032 (findings 1 and 3); number assigned by the orchestrator

## The gap

Before proxd opens its store on Windows, it checks who can write the five files in the state folder that it trusts (`windows_custody::prepare_state_dir`, `crates/proxenos-store/src/lib.rs`). It first looks whether each file is there, and skips a file that is not. That look takes every "not found" of the standard library as absent: "file not found" (Windows' error 2), but also a path, a drive or a share that was not found. Those do not say that the file is gone.

The folder itself is checked just before, in the same function. So if its drive or share drops out after that, and comes back before SQLite opens the store, a file can be used whose owner and access list were not checked. This is read from the code, not tried. It is older than #1032, which changes only the step after the look (`owed/release-readiness/t9/170`).

**A test gap beside it.** Off Windows, no test sees that the walk uses `unless_gone` for its second skip, or for which files. `the_trusted_file_walk_skips_only_an_absent_file` reads the source text of the walk, and it holds the first skip only. On Windows, `a_trusted_file_that_goes_away_during_the_check_table` holds the second one for each of the five files. No test on any platform holds that the second look is a real look at the name, one that follows no link: the Windows test removes the file, so there the answer is error 2 either way.

## Bounds

- Windows only. The check does not exist on the other platforms.
- It needs that fault within one check of a start, and a file that another account can write in a folder that has just passed its own check.
- `config.toml` is also judged where proxd reads it, on the handle it reads through, so this gap does not reach the settings that proxd takes from it.

## Candidate fix

One function for the whole walk, the same on every platform: the list of files, both looks and the rule. Only the read of the owner and access list is handed in, because it exists on Windows only. Only error 2 at the first look then means absent, and every other error refuses the start.

A table over that function runs on every platform, on real files, and removes each of the five between the steps. Off Windows, where making a symbolic link needs no admin rights, it also puts a link to nothing in the place of `state.db-wal`, which both looks must find. Only when that table holds these can the test that reads the source text go. That a start on Windows calls the function with the real read stays with the Windows test.
