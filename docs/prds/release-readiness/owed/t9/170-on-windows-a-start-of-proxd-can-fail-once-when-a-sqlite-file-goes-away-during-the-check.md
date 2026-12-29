# owed/release-readiness/t9/170 — On Windows, a start of proxd can fail once when one of SQLite's files goes away during the check of the state folder

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22): the start refuses, and a later one works.
> **Filed:** 2026-12-22 — found in the first try of a Windows CI test that passed on its retry; number assigned by the orchestrator
> **Fixed:** PR #1032 (2026-12-22) — shipped crates/proxenos-store/src/lib.rs::unless_gone; deviation only state.db-wal and state.db-shm may be found gone, and only when the read and a second look both give Windows' error 2, so a start still fails when another trusted file goes away during the check; pin proxenos-store::a_trusted_file_that_goes_away_during_the_check_table; run 20261223-065305Z-19976-000000 MET 0/1; applies when proxd opens its store on Windows

## The gap

Before proxd opens its store on Windows, it checks who can write the files in the state folder that it trusts: `state.db`, its `-wal`, `-shm` and `-journal`, and `config.toml` (`windows_custody::prepare_state_dir`, `crates/proxenos-store/src/lib.rs`). For each one it first looks whether the file is there, and skips it if not. Then it reads the file's owner and access list by name (`read_object_security`). If the file goes away between the two steps, the second one fails with "file not found", and the start ends with that error. An absent file has nothing to check, so it should be skipped there too.

SQLite removes `state.db-wal` and `state.db-shm` when the last connection to the database closes. `owed/release-readiness/t9/46` records that on Windows the files can still be open after `Store::close` has returned. So a start right after a close can meet them on their way out.

**Seen once,** in `ci.yml` run 51243375484 (#1028, which changes neither the daemon nor the store). The test `host_door_pipe_e2e::the_pipe_door_binds_as_the_daemon_pipes_twin_and_refuses_unarmed` closes a store in its own process and then starts proxd on the same folder. On the first try proxd exited before it was ready: "open store at …", "i/o error: The system cannot find the file specified. (os error 2)". The retry passed.

**The cause is shown as a way to this error.** On a Windows machine, with a test hook that removes the file between the two steps, the open failed with this same text for each of the five files (2026-12-22). That the CI failure was this very case is an inference: its error names neither the file nor the step.

## Bounds

- Windows only. The check does not exist on the other platforms.
- It fails closed: proxd does not start, and nothing is trusted unchecked. A later start goes on once the file is gone.
- On a real seat it needs a start in the moment in which another process lets go of the same store, such as a restart straight after a stop. No such case has been reported.
- How often it happens is not known: one first try is on record. Windows lanes from before #981 kept no text of a failed first try.
- A link in a file's place: a junction that points to nothing is read as itself (measured, 2026-12-22). Symbolic links were not measured, since making one needs admin rights there. The fix does not rest on the answer: only the two files may go, and the second look follows no link.
- A path of 260 characters or more: Windows gives error 123 for a file that is there (measured on a machine with long paths off, 2026-12-22). Such a file is refused, before the fix and with it, and never skipped.
- `owed/release-readiness/t9/46`: the store's files can stay open after a close.
- `owed/release-readiness/t9/150`: another store test that failed only its first try on Windows. Its cause is not known, and nothing links it to this one.

## Candidate fix

Show the cause first (done, above). Then: only `state.db-wal` and `state.db-shm` may be found absent after the first look, and only when the read says Windows' error 2, "file not found", and a second look at the name, which follows no link, says error 2 too. In every other case the read's own error refuses the start (rr-t9-170-absent-2).

The cost, accepted with it: a start still fails once when one of the two goes away and comes back between the looks, when `state.db-journal` goes away during the check, and when Windows answers "access denied" for a file that is being deleted while someone still holds it open.

**Update, 2026-12-22: fixed by #1032.** `unless_gone` in `crates/proxenos-store/src/lib.rs` holds the rule, and a table tests it on every platform. A Windows test removes each of the five files between the two steps; two must open and three must refuse with error 2.

**Update, 2026-12-29: a sixth file, by #1172.** The check now also covers `join.toml`, the settings file that `proxd join` writes. If it goes away between the two steps, the start is refused, as for `config.toml`. The Windows test has a row for it: two of the six must open and four must refuse.

**The proof,** on a Windows machine without admin rights, at `e13fb1c5276ae605b9dad24ff30ea45994a7e9cd`, suite `discriminate-package` on that one test. The predictions were written before the run, and nothing differed from them. All 43 tests of the crate passed there first.

- Control, the code as it is: `20261223-065304Z-25480-000000`, VIOLATED, 1 run, 1 passed.
- The fix taken out: `20261223-065305Z-19976-000000`, MET, 1 run, 1 failed. It names `state.db-wal` and `state.db-shm`, each with the error of the CI failure, and no other file.
- Every file may go: `20261223-065310Z-12248-000000`, MET, 1 run, 1 failed. It names `state.db`, `state.db-journal` and `config.toml` as opened, and neither of the two.

No test holds these, and `owed/release-readiness/t9/171` tracks them: off Windows, that the check calls the function, and for which files; and on any platform, that the second look it passes is a real look at the name, one that follows no link (the Windows test removes the file, so there the answer is error 2 either way).
