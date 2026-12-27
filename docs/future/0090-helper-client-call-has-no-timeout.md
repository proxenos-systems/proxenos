# future/0090 — `HelperClient::call` has no timeout, and one call site awaits it under the exit gate

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** **Track windows-parity (T6), the successor phase after
> gortyn/phase-8** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). No blocking observed. Windows only, and it requires a helper
> service that takes a connection and does not answer: one that is wedged, or,
> since 2026-12-23, one that cannot make its next pipe instance. A stop gives up
> after 120 s; a create and a start still wait.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20), while bounding the Windows startup reconcile.
> **Owner:** founder

## Update, 2026-12-23 (#1051): a stop has a deadline, and there is a new trigger

- **The new trigger.** The helper's pipe listener now keeps a connected client
  waiting while it cannot make the next pipe instance (`future/0262`); before, it
  dropped the client, and the call ended as an error. So a helper that
  has run out of resources is enough; it need not be wedged.
- **`shutdown_uvm` gives up after 90 s**, the connect included, by the operator's
  ruling (rr-helper-stop-deadline-1). That is longer than the helper's own two HCS
  waits of 30 s each, so it cuts no stop short that the helper takes up within the
  30 s left over. It is an unconfirmed stop like any other: `destroy()` returns an
  error, the supervisor asks again, the row stays ACTIVE. Both calls under the gate,
  named below, are bounded by it, each on its own: a stop that waits for the gate
  first takes that much longer. A failed create has no row, so after three such
  stops a task goes on asking until the helper confirms or proxd ends
  (rr-failed-create-stop-1).
  **Since 2026-12-26 it is 120 s** (`owed/release-readiness/t6/08`): the helper's own waits
  can now add up to 100 s, and 20 s are left over.
- **What stays open:** `create_uvm` and `start_uvm` have no deadline. A create that
  timed out could leave a VM nobody tracks (below, "What to do").

**Update, 2026-12-25 (owed release-readiness/t6/03): a second place without a deadline.**
The helper now opens each shared folder as the connecting user before it starts a VM, and
that open has no deadline either: a folder on a network share that does not answer holds
the start until Windows gives up. The helper's other requests go on meanwhile
(`an_open_that_does_not_answer_holds_no_other_request`). If proxd ends during that wait,
the helper does not notice: it starts the VM when the folder answers, or keeps it
unstarted when the open fails, and holds it until the helper itself stops. No proxd
answers that guest, so it mounts none of its folders.

The rest of this note is as it was filed.

## What is unbounded

`proxenos-hcs-helper`'s `HelperClient::call` connects a fresh named-pipe client
per call, writes the request and awaits the response. There is no connect
timeout, no read timeout and no retry. A helper that accepts the connection and
then stops answering — wedged in an HCS call, or mid-crash — parks the caller
forever.

Startup reconcile is now bounded independently: the whole shutdown pass runs
under `RECONCILE_SHUTDOWN_DEADLINE` and degrades to a warned start. That was
deliberate and local, because startup is where an unbounded await costs the
operator their control plane entirely.

The other call sites are not bounded. The one that matters is `destroy()`, which
awaits the helper's `ShutdownUvm` **while holding `gate.cleanup_in_progress`** —
the same gate the supervisor takes. A wedged helper there parks `destroy`, and
with it the sandbox's supervisor arm, indefinitely. (The Firecracker backend had
the structurally identical problem with `child.wait()` under the gate and it was
moved out in the same review round; the Windows shape cannot be moved out, since
the helper call IS the stop.)

Since future/0118's Windows arm (2026-10-21) the supervisor's wall-clock attempt is
a second such site: it awaits `shutdown_uvm` under the same gate and retries an
unconfirmed stop on the shared backoff, so a wedged helper parks it there too, and
every `destroy()` behind it. 0118's "transport/timeout failure" acceptance was
descoped to this item by the operator's ruling of 2026-10-21; the transport errors
and a helper refusal are pinned there.

## What to do

Put the timeout in `HelperClient::call` rather than at each call site — every
caller wants one and the per-call connect makes a per-call deadline natural.
Then decide per site what a timeout MEANS:

- `destroy`: a timed-out shutdown has not confirmed the UVM is down. The row
  should probably not be marked terminated on an unconfirmed stop — the same
  question `future/0088` raises for the Linux `Killed { signal: 9 }` record,
  and the same answer should apply to both. Ruled in `future/0088` (PR #331):
  the destroy arm returns `Err` and leaves the row ACTIVE on any `shutdown_uvm`
  failure, so a `HelperClient::call` timeout inherits that posture at `destroy`.
- reconcile: already handled (degraded start, rows stay active).
- create: a timed-out create must not leave an untracked UVM; this needs the
  same insert-before-start treatment the AVF path wants.

The timeout value wants a real number, not a guess: HCS create/shutdown on
Mjolnir are measurable, and the deadline should be a multiple of the observed
worst case rather than a round figure.
