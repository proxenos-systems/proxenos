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
`owed/release-readiness/t9/38`), a store was closed with `Store::close` and its temp folder was then
dropped, 20 times: all 20 folders were left behind, because `state.db` could still not be deleted;
in the last case `state.db` and its `-shm` and `-wal` files were still held open. So on Windows the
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

## What is owed

Establish whether `close`'s promise holds on Windows (a reopen straight after `close`, in the same
process and in another), and then either make `close` keep it (wait until the files are released)
or correct its doc; and the product run above, with its result recorded here.

## Related

- `owed/release-readiness/t9/38`: the test rigs' leftover temp folders, which this behaviour makes
  worse (closing first does not prevent them).
- Operator ruling rr-store-close-item-1 (the rulings ledger).
