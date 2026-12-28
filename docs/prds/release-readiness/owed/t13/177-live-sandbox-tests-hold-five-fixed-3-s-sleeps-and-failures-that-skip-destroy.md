# owed/release-readiness/t13/177 — live Firecracker tests: a failure that skips destroy, and a failed destroy that hides the failed check

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None (operator, 2026-12-21): Test code only.
> **Filed:** 2026-12-21 — PR #997, review 1's finding 1 (comment 7935840769), on the arbiter's triage rr-997-review1-triage-1; widened by three findings of its delta (comment 7937142385), rr-997-delta1-triage-1
> **Note:** 2026-12-27, ADR 0039 — the container's test file `native_linux.rs` is gone, and with it the five fixed sleeps, the container tests that skipped their destroy and the stale comment. The two Firecracker points stay.

## The gap

Both are in `crates/proxenos-sandbox/tests/integration/firecracker.rs`:

- **A failed assertion skips destroy.** `live_fc_share_link_semantics_and_installers` asserts before its destroy. Seen there: after a red of it, in run 20261222-045408Z-679155-000000, its micro-VM's systemd scope was still active on the devbox when the run had ended. Ten minutes later the scope was gone and its empty slice was left; what ended the VM, and when, was not looked into. The other tests of the file were not checked for it.
- **A failed destroy hides the failed check.** `live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest` calls `.expect("destroy")` before it reports what its probe found.

## Bounds

- No product code, and neither lets a wrong result pass.

## Candidate fix

Collect each test's result as a value, destroy (the shape
`live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest` has now), then report, with
both texts when destroy fails too. Some of these tests are named by evidence records, so the change needs
their `Re-verified` lines.
