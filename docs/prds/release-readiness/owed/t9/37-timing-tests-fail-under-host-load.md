# owed/release-readiness/t9/37 — eight timing-bound tests fail on a busy host, three of them with no cause established

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): it
> does not block Gate BETA. The arbiter reads the three factor failures (a reading of the code,
> not proved by a run under load) as the helper call outrunning the product's own 2 s timeout
> under heavy load, which then asks for the PIN (fail-closed; nothing unlocks); the other two
> failures are load-only on the evidence so far. Three more tests failed on 2026-12-15 at a load
> where a re-run passed; their cause is not established. Not yet put to the operator:
> rr-heavy-lock-2 puts this line to them; owed t8/08's, which was to go with it, they decided on
> 2026-12-30 (rr-operator-3649).
> **Filed:** 2026-11-16 — rr-docs-lane-f, from the relay-door builder's gate runs of 2026-11-15
> and the arbiter's rulings rr-heavy-lock-1 and rr-heavy-lock-2; number assigned by proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `79b62f7e`; for the three tests of 2026-12-15, `2dd5edf9` (PR #943's head).

## The gap

On 2026-11-15, two full gate runs on mac-dev, made while the machine's load average stood between
82 and 88, failed five tests that pass when the machine is quiet:

- `proxenos-factor`, `session::tests` (`crates/proxenos-factor/src/session_tests.rs`):
  `a_locked_session_is_session_locked_even_with_an_ssh_session` (:229, an `assert_eq!` that got
  `Err(PinRequired)` where `Err(SessionLocked)` was expected),
  `closing_remote_seatless_and_other_users_sessions_do_not_count` (:272) and
  `an_x11_session_resolves_its_display_at_each_step_and_never_a_wayland_socket` (:479), these two
  unwrapping a `PinRequired` error; each failed after about 2.0 s.
- proxd, `grants::signing::ask::two_factor::tests::the_answer_line_is_the_point_of_no_return`
  (`crates/proxenos-daemon/src/grants/signing/ask_tests.rs`; the wait helper's panic at :729):
  timed out after 15 s waiting for the first approval helper.
- `proxenos-mesh`, the proptest
  `supervisor::tests::inference_lifecycle::any_mix_of_exits_releases_every_connection`
  (`crates/proxenos-mesh/src/supervisor.rs`; the tap-event wait's panic at :5566): "timeout waiting
  for tap event: an inference conn_closed", after 24.7 s, at load 88.

Each failing test passed when re-run alone at the same load, and all five passed five times out of
five in a later re-run at load 3 to 9. A failure of this shape had been waved off as a flake, and
the proptest's saved failing case was reverted with it; it was recovered, and this item's commit
restores it to `crates/proxenos-mesh/proptest-regressions/supervisor.txt`.

**What the factor failures mean for the product (the arbiter's reading of the code, not proved by a
run under load):** the factor check's helper call has a 2 s budget
(`crates/proxenos-factor/src/session.rs:94`, `CALL_TIMEOUT`), and a missing answer becomes
`PinRequired` (`:111`, `:117`). Under heavy load the helper's answer arrives late and the check
asks for the PIN. That is fail-closed: nothing unlocks. **Product fact:** a factor check on a
heavily loaded machine can ask for the PIN again.

## Seen again at a far lower load (2026-12-15)

A full gate run on mac-dev, at the tip of PR #943 (a Markdown-only change), failed three more
proxd tests in `grants::signing::ask::tests`
(`crates/proxenos-daemon/src/grants/signing/ask_tests.rs`):

- `a_sandbox_holding_32_asks_yields_the_next_sheet_to_another_sandbox` (:989) got
  `ApprovalTimeout` where `Sign` was expected, after 6.5 s;
- `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval` (:2729) timed out
  after 15 s waiting for an approval helper's request, the wait helper's panic at :729 again;
- `a_deadline_during_a_successful_spend_is_a_counted_timeout` (:2244) was killed at 360 s.

The load average at the end of the run read 11.67, 14.72 and 15.85, against 82 to 88 for the five
tests above. nextest stopped at the first failures, with 1256 of 4138 tests run. One re-run of the
full gate on the same tree, with no other heavy run beside it, passed; its one-minute load read
11.91 at the start and 11.81 at the end, so the load average alone does not tell the two runs apart.

The cause is not established. A reading of the code, not proved by a run: the third test waits on
`entered` with no time limit, and an ask whose own 3 s deadline passes before the spend starts
never reaches it, so a stall there shows as a hang. These three are owed the same answer as the
five.

## What is owed

For each of the five tests, and of the three seen on 2026-12-15: whether its deadline measures the
product's behaviour or only the rig's patience, and a fix for each that is the rig's (a deadline
that holds under load, or a wait on an event instead of a clock), proved not to weaken what the test
pins. Whether the product's own 2 s factor budget should change under load is a separate question
for the operator.

## Related

- Arbiter rulings rr-heavy-lock-1 and rr-heavy-lock-2 (the rulings ledger): heavy local commands
  on mac-dev run inside one lock, a timing failure is reported with its seed kept, and no proptest
  regression file is reverted or deleted again without the coordinator's word.
