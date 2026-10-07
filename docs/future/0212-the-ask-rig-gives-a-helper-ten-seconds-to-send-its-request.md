# future/0212 — The ask rig gives a helper ten seconds to send its request

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. `a_lapse_during_the_sheet_refuses_the_approval_marked_approved`
> (`crates/proxenos-daemon/src/grants/signing/ask_tests.rs`) failed its first try on the
> self-hosted macOS runner (2026-10-07, run 37606287098, job 112742526647): `timed out waiting
> for a request` at the rig's `until` after 21.887 s, then passed its retry in 7.498 s. The rig
> polls 1000 times at 10 ms, so it gives the fake helper (a `/bin/sh` puppet) about 10 s to write
> its request file; the test runs eight cases in sequence, each spawning a helper. It passed in
> the local full gate at the same head. The ci profile's one retry hides a single miss; a second
> fails the lane.
> **Trigger:** the next miss on any lane, or the next change to `ask_tests.rs`'s `Rig`.
> **Related:** every `ask_tests.rs` test that waits through the rig's `until`.

## The fix, roughly

- Measure the helper's start-to-request time on the self-hosted runner under the gate's load,
  then replace the iteration count with a deadline sized from that measurement.
- Name the wait that ran out and the elapsed time in the panic, so the next miss says which
  step was slow.
