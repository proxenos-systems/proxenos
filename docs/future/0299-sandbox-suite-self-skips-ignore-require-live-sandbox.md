# future/0299 — The sandbox crate's live-suite self-skips ignore PROXENOS_REQUIRE_LIVE_SANDBOX

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** release-readiness owed wave, PR #997 (2026-12-21) — every give-up of
> `native_linux.rs` that this item lists, and a failed `signal`, goes through
> `defer_live_sandbox`: a failure under `PROXENOS_REQUIRE_LIVE_SANDBOX`, else a
> `skipping <test>: DEFERRED[live-sandbox]: <why>` line. Pinned by
> `a_required_live_give_up_is_a_failure`: with the switch ignored it fails (run
> 20261222-050742Z-734165-000000, MET 0/1; control 20261222-050741Z-733993-000000).
> Two paths keep their own form: the probe tests go through `defer_probe` and its own
> switch, and `create_destroy_round_trip` keeps its `PARITY-SKIP` line. Under their
> switches both fail.
> **Blocking:** Nothing: resolved.
> **Trigger:** the next change to that suite, or a lane that should require it.
> **Owner:** founder

## What is gated and what is not

T7d made the suite's host-posture skip, `should_skip`, fail the test under
`PROXENOS_REQUIRE_LIVE_SANDBOX`, as the daemon suites'
`common::kernel_skip_reason` already did. The suite's other give-ups are
unchanged, and each still skips silently on any lane:

- no prebuilt rootfs (`build_harness` returns `None`);
- `backend.create` failing;
- a control-channel handshake timeout;
- an `exec_in` failure attributed to a stale rootfs entrypoint.

The daemon suites route the same give-ups through `defer_live_sandbox` /
`require_live_sandbox` (`crates/proxenos-daemon/tests/integration/common/mod.rs`).

## The fix

Route each give-up through one helper with the daemon's shape: a failure
under the switch, else a `skipping <test>: DEFERRED[live-sandbox]: <why>`
line, so the deferral counts are visible too
(`nextest --success-output immediate`).
