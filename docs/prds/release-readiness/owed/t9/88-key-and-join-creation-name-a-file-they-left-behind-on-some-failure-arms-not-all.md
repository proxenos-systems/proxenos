# owed/release-readiness/t9/88 — Key and join creation name a file they left behind on some failure arms, not all, in two copies of the approved clause

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's ruling rr-856-last-triage-1; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-25 — join-j2, from #856's last scoped review (run 45751142889: its findings 2, 3, 4 and 5, and the summary-only `crates/proxenos-ipc/src/file_acl.rs:530`), on the arbiter's ruling rr-856-last-triage-1 under the operator's last-round rule (rr-856-scoped-answers-1); number assigned by proxenos-cf

## The gap

#856 makes the mesh key's creation and the join name a file they could
not remove after a failed step: the error says "<path> was left, since
removing it failed (<OS error>); delete it by hand", with the step's cause
after it (the clause the operator approved, rr-856-f1-sentence-1 and
rr-856-key-sentence-1). The rule is not carried everywhere a creation
removes a file, and the clause has two homes:

- **After a successful link** (crates/proxenos-ipc/src/owner_only.rs:357-360;
  the creation moved there from crates/proxenos-mesh/src/keyfile.rs with
  `future/0179`, whose key file goes through it too):
  when the temp's removal fails, the creation fails with the removal's bare
  error ("mesh key io at <key>.key.tmp: <OS error>"), without the clause,
  although the key is now at its name. The next start loads the key; the
  temp, a second hard link to the same key file, is left with nothing
  saying to delete it. By reading, the case needs the directory or the file
  to change between the link and the removal (the race class of owed
  t9/61); on `main` the key was renamed into place, which leaves no temp to
  remove. Not measured.
- **The shared Windows primitive** (crates/proxenos-ipc/src/file_acl.rs:555-578,
  `create_protected_file`, unchanged from `main`): after a failed DACL set
  it drops a failed removal (`let _ =`, :574). Both the mesh key's temp
  (`create_owner_only_file`) and the join's custody temps
  (`create_custody_file`) go through it. A temp left there is named on the
  next try, where create-new fails AlreadyExists at its path, but not as a
  file to delete.
- **The step's error is rebuilt** (owner_only.rs:369, `left_behind`): when the
  removal fails too, the step's error becomes `io::Error::new(kind,
  message)`, which keeps the kind and the OS text but not `raw_os_error()`
  or the source. No caller reads either today; before #856's scoped-review
  round the double failure returned the removal's error instead.
- **One clause, two literals** (owner_only.rs:376 and
  crates/proxenos-daemon/src/join/install.rs:581, `remove_after_failure`),
  in two crates, with two copies of the write-and-sync and of the tests'
  mode-restoring guard. The text is the same today; an edit to one would
  split the join's sentence from the key's, and no shared test would see it.
- **A second order in one arm** (owner_only.rs:353-356): the
  `Err(other)` arm returns the removal's error first, the order the round
  removed elsewhere. When this was filed it could not run. Since #948 it is
  for `InheritedAllowEntry` on macOS, by reading: only from the write in place,
  after the temp in the same directory passed the same check.

## Bounds

The race class itself stays owed t9/61's; the macOS exFAT custody question
stays owed t9/54's. Nothing here changes what a creation places or
refuses: each case is about what the error says, or where the text lives.

## What closing it would take

Candidates, not a design:

- (a) one home for the clause and the cleanup: `create_protected_file`
  names a failed removal, and owner_only.rs and join/install.rs share one
  helper and one write-and-sync;
- (b) the arm after a successful link names a temp it could not remove with
  the clause, and a decision on whether a key that was placed still fails
  the start (a behaviour choice, so the operator's);
- (c) `left_behind` keeps the step's error as the payload, so its raw code
  and source survive;
- (d) one exhaustive match, with no second order.

## Related

- #856's last scoped review: run 45751142889, review 6068315211 (findings 2,
  3, 4, 5) and status comment 7182096951 (the summary-only finding at
  file_acl.rs:530).
- owed/release-readiness/t9/61 (the race class) and t9/54 (exFAT custody).
- byzantion/phase-7's close item (b), "`create`'s failure paths now remove
  the tmp on BOTH platforms" (docs/prds/byzantion/phase-7-windows-seat.md:660-662),
  which still holds.
