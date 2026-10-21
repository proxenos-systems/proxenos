# future/0299 — The sandbox crate's live-suite self-skips ignore PROXENOS_REQUIRE_LIVE_SANDBOX

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Nothing; not release-gating. It is a fail-open instrument on a
> misprovisioned lane: `crates/proxenos-sandbox/tests/integration/native_linux.rs`
> gives up on several live tests with a plain `eprintln!("skipping …")` and a
> return, and none of those paths consults `PROXENOS_REQUIRE_LIVE_SANDBOX`, so
> a CI host that cannot build or start a container passes those tests by
> skipping. Filed from release-readiness T7d (number assigned by the
> coordinator, 2026-10-15).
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
