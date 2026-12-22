# owed/release-readiness/t13/177 — live sandbox tests: five fixed 3 s sleeps, failures that skip destroy, and two small faults beside them

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None (operator, 2026-12-21): Test code only. On a slow runner one of
> these can go red, or give up, with words that do not name the handshake.
> **Filed:** 2026-12-21 — PR #997, review 1's finding 1 (comment 7935840769), on the arbiter's triage rr-997-review1-triage-1; widened by three findings of its delta (comment 7937142385), rr-997-delta1-triage-1

## The gap

In `crates/proxenos-sandbox/tests/integration/native_linux.rs`, `await_handshake_then` polls for the guest's control channel since PR #997, and five tests use it. Five other places sleep a fixed 3 s and then use the guest (lines at d5c6f5ed):

- `exec_probe` (1712), the shared body of the seccomp and Landlock probe tests;
- `an_ordinary_exit_leaves_no_container_state` (2125);
- `the_container_notice_is_per_sandbox_readable_and_guest_unwritable` (2554);
- `the_container_init_reaps_orphans_and_has_no_swap` (2652);
- `a_sandbox_cannot_change_the_shared_rootfs` (2783).

When a guest needs longer than 3 s for its handshake, the next call answers `NotFound`. The test then fails, or `exec_probe` gives up, with words that do not say why. When the guest is quick, each still waits the full 3 s.

Three more faults, for the same change:

- **A give-up or a failed assertion skips destroy.** `a_refused_connect_writes_the_egress_refusal_file_in_the_container` returns or panics before its destroy; `exec_in_echo_hello` and `signal_sent_audited` never destroy, on a pass either. On the micro-VM tier, `live_fc_share_link_semantics_and_installers` in `firecracker.rs` asserts (3832) before its destroy (3837). Seen there: after a red of it, in run 20261222-045408Z-679155-000000, its micro-VM's systemd scope was still active on the devbox when the run had ended. Ten minutes later the scope was gone and its empty slice was left; what ended the VM, and when, was not looked into. The other tests of the two files were not checked for it.
- **A failed destroy hides the failed check.** In `firecracker.rs`, `live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest` calls `.expect("destroy")` (4332) before it reports what its probe found.
- **A stale comment.** `exec_in_echo_hello`'s doc (813) names a `NotFound` give-up. Since PR #997 a missing handshake gives up as "handshake timeout".

## Bounds

- No product code, and none of these lets a wrong result pass.
- Four of the five sleeps fail on a late handshake. `exec_probe` gives up through `defer_probe`, a failure
  only under its own switch, which CI's `linux` job sets.
- The sleeps were not seen to fail on a runner: from reading the code.
- The one leftover seen was a micro-VM. No container was seen left over: on the same devbox the user's
  `proxenos-*` systemd units were the same before and after each of eight runs, three of them with the
  timeout path taken. That compares the ends of a run, not the time between two tests; what ends the
  container was not looked into.

## Candidate fix

Use `await_handshake_then` in each place, once per sandbox. Collect each test's result as a value, destroy
(the shape `live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest` has now),
then report, with both texts when destroy fails too. Correct the comment. Some of these tests are named by
evidence records, so the change needs their `Re-verified` lines.
