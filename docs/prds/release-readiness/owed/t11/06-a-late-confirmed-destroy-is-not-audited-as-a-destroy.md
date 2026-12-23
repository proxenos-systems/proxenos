# owed/release-readiness/t11/06 — a destroy whose kill lands after its bound is not audited as a destroy
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13, the audit-attribution class): A destroy whose stop lands after
> its bound (Firecracker 5 s, AVF 12 s) is audited as an unexpected termination: the log keeps the
> owner but loses the destroy's capability id and reason. The item says its AVF half would
> otherwise have been filed under t13 (rr-owed-gates-1117-1).
> **Filed:** 2026-10-26 — PR #762's delta review (run 40390160077, finding 1) and its pre-check; operator ruling rr-t11-01-10 (2026-10-26); number claimed by proxenos-cf
> **Fixed:** PR #1028 (2026-12-22) — shipped: a destroy whose kill is delivered leaves its
> capability id and reason beside the kill hint on the `ExitGate` (`destroy_record`,
> `crates/proxenos-sandbox/src/backend/gate.rs`), and the one function that picks a supervisor's
> terminal event (`supervisor_terminal_event`, `backend/mod.rs`) writes `sandbox.destroyed` with the
> record of the first delivered kill when the hint alone decides the reason, on Firecracker, AVF and
> native Linux, which had the gap too (33e4683e, 50ae4541, rr-late-destroy-plan-1); `invariants.md`
> states the rule; deviation: an exit stays `sandbox.unexpected_termination` when the first
> delivered kill was a create rollback's, when proxd's wait for every stop that was sent ended in
> AVF's own error, or when the recorded reason is not the hint's; a destroy that finds the guest
> already stopped, with no earlier kill delivered, still leaves no record of its own on Firecracker
> and AVF, so the no-claim arm below is unchanged (the trade-off accepted in `future/0087`); a
> sandbox that ends by itself just as a destroy arrives can still be recorded as killed by it on AVF
> and native Linux (`owed/release-readiness/t11/15`); on AVF a late record that waits behind the
> supervisor's close is lost, a stop whose late error nobody hears counts as delivered, and of two
> stops the one that takes the cleanup lock first is named; proxd's own stop can drop a destroy that
> is still waiting (read from the code); not shown by a run: no test makes a process outlive SIGKILL
> for the whole bound, so Firecracker's two halves are tested apart, and no test forces a real AVF
> stop to time out, so the hand-over inside `destroy()` is by reading
> (`owed/release-readiness/t13/43`); the 8 `base_image` tests that this change's own Linux run could
> not do passed in CI at 45d1eb32; pins, one cited batch at 884b74aa on macOS and native Linux with
> its predictions frozen first, each a `discriminate-package` run read MET with 1 run, 1 failed:
> `the_first_delivered_destroys_record_stands`, the last record wins (`86dc5a80cc2ff123`):
> `20261223-055051Z-82750-000000` on macOS, `20261223-055046Z-2627609-000000` on Linux, and a
> rollback's kill does not hold the place (`4e81d1b315fe9aa5`): `20261223-055044Z-82111-000000` on
> macOS, `20261223-055042Z-2626290-000000` on Linux; `supervisor_terminal_event_table`, the reason
> is not read (`0b9a320b5e7ff1ea`): `20261223-055102Z-83312-000000` on macOS,
> `20261223-055056Z-2629936-000000` on Linux, and the record is not read (`87b0479c254086b3`):
> `20261223-055112Z-83968-000000` on macOS, `20261223-055106Z-2631262-000000` on Linux; on macOS,
> `record_destroy_stop_table`, a sent stop leaves no record (`8e391eb77db76e13`):
> `20261223-055119Z-84652-000000`, and an answered error keeps its record (`f597f73bc525b68c`):
> `20261223-055154Z-90463-000000`; `a_late_destroy_dispatch_leaves_the_destroys_record`, a late
> dispatch leaves no record (`8da725208446bc52`): `20261223-055125Z-85137-000000`;
> `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed`, the supervisor does not read the gate
> (`c81f5a84db470aa7`): `20261223-055134Z-86289-000000`;
> `a_reread_after_a_polled_pause_closes_the_row_by_the_order`, the reason is not read
> (`0b9a320b5e7ff1ea`): `20261223-055143Z-87128-000000`;
> `a_stop_answered_with_an_error_names_no_destroy_and_leaves_the_next_one_named`, an answered error
> takes the one place (`0adcd96a9f0f310d`): `20261223-055202Z-95796-000000`;
> `classify_stop_error_table`, an answered error is not told apart (`2ad4d96a9d9e6eb8`):
> `20261223-055210Z-983-000000`; on Linux, `supervisor_records_killed_after_an_unconfirmed_destroy`,
> the close leaves no record (`07a7c0cf52df57dd`): `20261223-055111Z-2633585-000000`;
> `an_attempt_that_signalled_nothing_leaves_the_exit_to_the_destroy_hint`, the supervisor does not
> read the gate (`864067e42350b10c`): `20261223-055117Z-2634910-000000`;
> `destroy_unconfirmed_keeps_the_sandbox_active_and_a_retry_succeeds`, a destroy that sees the exit
> audits the first one's record (`ee8a337fa235c860`): `20261223-055123Z-2636841-000000`;
> `a_delivered_signal_sets_the_hint_and_records_one_destroy`, the signal leaves no record
> (`59c6e9f9d0bf975b`): `20261223-055131Z-2638560-000000`;
> `a_kill_that_lands_after_destroy_gave_up_is_audited_as_that_destroy`, the supervisor does not read
> the gate (`7ab5be03def35f62`): `20261223-055138Z-2640585-000000`; controls VIOLATED, every test
> passed: `20261223-055025Z-78755-000000` (8, macOS), `20261223-055027Z-2622685-000000` (7, Linux)

## The gap

A consequential event loses its payload. CLAUDE.md §Audit & identity's
requestor rule is NOT violated: `sandbox.destroyed` and
`sandbox.unexpected_termination` both take the sandbox owner as `actor_user`
(`firecracker.rs`, `destroy`; `fc_supervisor_task.rs`, the terminal write).
What is lost is the destroy's own record.

Firecracker `destroy` (`close_vm` in
`crates/proxenos-sandbox/src/backend/firecracker.rs`) sends SIGKILL through
the VMM's pidfd, sets `ExitGate.destroy_signalled` (the reason hint), and
waits up to `DESTROY_KILL_BOUND` for the pidfd to turn readable. If the VMM
outlives the bound, destroy returns the unconfirmed `Err` and claims nothing.
When that SIGKILL later kills the VMM, the supervisor reaps it ungated
within milliseconds, writes the row from `classify_exit`, which records
`Killed { 9 }` from the hint, and audits `sandbox.unexpected_termination`
(`fc_supervisor_task.rs`, the terminal write). That happens with or without
a retry: a retried destroy finds the VMM exited or reaped (the non-reaping
`waitid` peek's zombie or `ECHILD`, or no entry) and returns `Ok` without
claiming.

So the destroy that killed the VMM is never audited as `sandbox.destroyed`:
that event carries the destroy's authorizing capability id and its reason
string (`destroyed_payload`), and `sandbox.unexpected_termination` carries
neither. The row's reason is right; the record of the destroy that caused
it (its capability and reason) is lost.

## Bounds

- It needs a VMM that outlives `DESTROY_KILL_BOUND` (5 s) after SIGKILL,
  e.g. one in uninterruptible sleep behind a hung in-daemon 9p backend.
- The row is correct (`Killed { 9 }`), and no state leaks.
- Before #762 the reaped case was the same (the identity check's reaped arm
  returned `Ok` without claiming). #762's peek extends it to the
  milliseconds in which the VMM is an unreaped zombie. A guard that let the
  hint decide ownership in that window was built and dropped by the
  operator's ruling: it broke the "the hint changes only the REASON, never
  who records it" invariant, and it missed the common reaped retry.

## Candidate fixes

- Stash the destroy's record with the hint: when its signal is delivered,
  store its capability id and reason under the gate beside
  `destroy_signalled`; when the supervisor's exit is explained by the hint
  (`classify_exit` returns `Killed { 9 }` because of it), it emits
  `sandbox.destroyed` with that capability and reason in place of
  `sandbox.unexpected_termination`. That covers the zombie and the reaped
  retry alike and leaves row ownership unchanged.
- The same shape applies to native Linux's unconfirmed destroy
  (future/0088's hint); check whether it has the gap too.

## The AVF tier (2026-11-01, #796's third-delta fix `80699efa`, named by its fourth delta)

The same gap, on two macOS paths the option-D port's fix round added, by the same rule (the
Firecracker peek: a destroy never records its own kill over a real exit):

- **The no-claim arm.** `destroy()`'s stop finds the VM already `Stopped` in the guard's own queue
  block (`AvfError::Refused { state: Stopped }`); `close_vm_with` answers `Closed::ObservedStopped`,
  claims nothing and destroy returns `Ok` while the row is still ACTIVE for at most one poll (a
  `get_sandbox` in that window reads ACTIVE); the supervisor then records the exit through
  `exit_reason` and audits `sandbox.unexpected_termination`. Live pin:
  `a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor`.
- **A sent-but-unconfirmed destroy.** The stop was dispatched but its handler did not confirm within
  the 12 s budget (`HandlerTimedOut`, or a dispatch that timed out and returned `Ok` later);
  `stop_vm_async` leaves `ExitGate::destroy_signalled` (under the cleanup mutex: the sent failure inside the
  close's guard, the late store via `store_under_gate`),
  destroy returns the unconfirmed `Err`, and when the stop lands the supervisor records `Killed { 9 }`
  from the hint with `sandbox.unexpected_termination`. Pins: `record_destroy_stop_table`,
  `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed`.

On both, `actor_user` is the sandbox owner, as on Firecracker: the requestor rule holds; the destroy's
capability id and reason string are what is lost. The candidate fixes above apply unchanged — the hint
carrying the capability and reason is the AVF shape too (`destroy` has both; `stop_vm_async` would take them
with the gate). Filed here rather than under t13 because it is one gap with one fix.
