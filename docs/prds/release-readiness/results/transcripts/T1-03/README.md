# T1-03 — the loopback rehearsal after R4b (owed t1/03)

Measured 2026-11-06 (PST) on mac-dev, in a release-readiness builder session,
with `tools/reroot/rehearse-loopback.sh` as committed at the head named below
(clean worktree; `git rev-parse HEAD^{tree}` recorded before the run), under
`tools/fleet/fleet-lock.sh`. The rig runs on 127.0.0.1 only, with its own
temp dirs and processes; no selfhost seat was touched. The binaries were
built from `be3c0604` (the branch changes no Rust).

## The record

`rehearsal-e8a70a23.txt` is the current record: head
`e8a70a2307959a4dc963f19c7a6cf233d82fc681`, tree
`c79b24a49fd45acff576ee32648f9ea4ca4a4fb7`, 16:37:01–16:37:33 PST, inside
the coordinator's mac-dev lock grant for it (16:22–17:30 PST, recorded in
the coordinator's session ledger, not in the repository), exit 0, **PASS,
steps 1–11, 39 OK lines**.
It adds 8b's cache check (#820's review delta): after the slot-B admission,
the re-planted A voucher left seat2's cache (removed or replaced). The same
two edits and the same wrapper frame lines as the earlier record below.

The earlier record, kept: `rehearsal-ce6a9e34.txt`: head
`ce6a9e34df6c4bac653bdb1ee68a284be1f23ea4`, tree
`35791c089af53593e291af1c3c9e377c35c756b2`, 15:59:29–16:00:02 PST, exit 0,
**PASS, steps 1–11, 38 OK lines**. It started 11 minutes before the
coordinator's lock grant for it opened (16:10–16:40 PST, the same ledger;
mac-dev had no other holder; `fleet-lock` was held), recorded as a deviation.
Two edits, on the two lines that name the rig's scratch dir: its path (a
macOS per-user temp dir) is replaced by `<scratch>`, and mktemp's random
suffix by `XXXXXX`. The frame lines are not the rig's: the first two (`head …
tree …`, `start …`) and the last two (`exit …`, `end …`) were written by the
session's wrapper around the rig, from `git rev-parse HEAD`, `git rev-parse
HEAD^{tree}`, `date` and the rig's exit status.

- **8a** (seat2 switched to root B, A's voucher put back, entitlement
  service unreachable): the seat withheld the A voucher at its first bind
  (the WARN `the cached relay voucher is not presented at the first bind`,
  `"it names another mesh root"`), agora denied it `missing voucher`, the
  cached voucher was removed, and it was admitted in neither slot.
- **8b** (A's voucher put back again, B comp'd, the service reachable): it
  withheld the voucher again and was admitted in slot B, not slot A; in
  the current record, the A voucher also left its cache.
- **9–11**: the kit's rollback and forward again; agora's swap to B's root
  and boot snapshot seats both seats in the boot slot B; after `comp remove`
  A, A's voucher request answers 404 and B's 200.

The pre-R4b result of the same step (admission in the old root's slot with
the service unreachable) is `docs/future/0215-voucher.md`'s; it was not
re-measured here.
