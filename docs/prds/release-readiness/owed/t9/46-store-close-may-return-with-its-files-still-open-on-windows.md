# owed/release-readiness/t9/46 — `Store::close` can return on Windows with its SQLite files still open

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** Undetermined (the arbiter's default; not an operator ruling, and the operator may
> set it) until it is established whether `Store::close`'s documented promise holds on Windows.
> **Filed:** 2026-11-16 — rr-docs-lane-f, on the arbiter's reading of the t9/38 investigator
> session's report; number assigned by proxenos-cf

*Kind limitation is the filer's pick until the promise is tested; the classification is not
settled.*

Anchors: origin/main `79b62f7e`.

## The gap

`Store::close` (`crates/proxenos-store/src/lib.rs:314-323`) is documented to drain in-flight
queries and close the pool "so the WAL is flushed and the next process to call `Store::open` on
the same directory is guaranteed to see no in-flight writes".

On 2026-11-16, in one run on a Windows test machine (the run behind
`owed/release-readiness/t9/38`), a store was closed with `Store::close` and its temp folder was
then dropped, 20 times: all 20 folders were left behind, each holding `state.db`, which could still
not be deleted; in the twentieth repetition, `state.db` and its `-shm` and `-wal` files were still
held open when checked (the run records that state for that repetition only). So on Windows the
SQLite files can still be open when `close` returns.

Why is not established. One candidate, read in the code and not run: a connection still being
returned to the pool by another task when the pool sees all its permits back.

**Not established:** whether this breaks the documented promise: a reopen of the same directory
by the same or another process, or a WAL not yet checkpointed, when `close` has returned. The run
measured only that the files could not be deleted.

## The product question (moved here from t9/38; its content per rr-store-close-item-1)

**The consequence, if it happens on a real seat:** if a Windows seat's store files stay locked for
a moment after `close` returns, anything that moves or deletes the state folder straight after
proxd shuts down, such as an upgrade or an uninstall, could fail.

**Unproven.** No proxd ran in the test. The measurement is of a test process closing a store
(20 of 20, in one run; the cause not established). Read in the code, not run: proxd writes nothing
to the temp folder, and its store lives in its persistent state dir. Whether a real proxd on
Windows leaves anything behind, in the temp folder, the state dir or named pipes after it is
killed, is not established either.

**No run to settle it is scheduled.** The run that would: on a Windows session that is not
elevated, start a fresh proxd on a state folder inside one new folder; stop it three ways (a clean
shutdown, a forced kill and a crash); and after each, list the folder, its temp folder and the
daemon's pipe names against a listing taken before the start.

**A second unscheduled run: the measurement t9/38's fix waits on.** How long the SQLite files stay
held after `close` returns on Windows, which sets the retry length of the test-rig fix proposed in
`owed/release-readiness/t9/38`. It also needs a Windows session that is not elevated, and it is not
scheduled.

A run on a Windows machine is ordered by the operator. On 2026-11-16 the operator chose to leave
these runs unscheduled for now, because the leak is slow, provided the items carry the whole
picture (rr-t9-46-run-1). Until a run, the runner's disk keeps refilling as
`owed/release-readiness/t9/38` describes, and a hand cleanup recovers it.

## What is owed

Establish whether `close`'s promise holds on Windows (a reopen straight after `close`, in the same
process and in another), and then either make `close` keep it (wait until the files are released)
or correct its doc; and the product run above, with its result recorded here.

A closed record leans on the same behaviour: the gortyn/phase-1 G4 close
(`docs/prds/gortyn/phase-1-capability-grant-model.md`, G4; its record
`docs/prds/gortyn/results/M1.1-d.jsonl`) counts `Store::close` and a reopen of the same state dir
as its stand-in for a daemon restart. That close ran on macOS and Linux only, so its stand-in is
untested on Windows, not shown wrong. When this item closes, its answer is read against that
stand-in, and the close triage re-reads G4 if the answer is that a reopen right after `close` can
differ on Windows.

## Related

- `owed/release-readiness/t9/38`: the test rigs' leftover temp folders, which this behaviour makes
  worse (closing first does not prevent them).
- The gortyn/phase-1 G4 close and its record `docs/prds/gortyn/results/M1.1-d.jsonl`.
- `owed/release-readiness/t9/170`: a start of proxd that failed once. It may have met the store's
  files while a close was still removing them; that is an inference, since the error named no file.
- Operator rulings rr-store-close-item-1 and rr-t9-46-run-1 (the rulings ledger).
