# owed/release-readiness/t13/139 — The Firecracker live tests self-skip to a pass with no require switch consulted

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-09 — a side-agent note relayed by the s8-exec lane, routed by the arbiter
> (rr-fc-selfskip-1); number assigned by the orchestrator
> **Fixed:** PR #920 (2026-12-09) — shipped crates/proxenos-sandbox/tests/integration/firecracker.rs::defer_live_firecracker; deviation the live-tier step's `/dev/kvm` arm fails the step by reading only, never by a run, and both opt-ins stay plain skips (Bounds); pin crates/proxenos-sandbox/tests/integration/firecracker.rs::live_boot_handshake_exec_and_mac_stack; run 20261210-022146Z-2445331-000000 MET 0/1; record T13zb; applies when PROXENOS_REQUIRE_LIVE_SANDBOX is set, as in ci.yml's Firecracker live-tier step

## The gap

`crates/proxenos-sandbox/tests/integration/firecracker.rs` never reads `PROXENOS_REQUIRE_LIVE_SANDBOX`.
`build_live_fixture_with` (:465-489) returns `None` when `PROXENOS_LIVE_FIRECRACKER_TESTS` is unset (the
opt-in, :466-472, with a `skipping` line), when a VMM, kernel or rootdisk path does not
exist, after a `skipping firecracker live test` line, and when one of those variables is unset,
with no line at all; each caller then returns, and nextest counts a pass. The egress git-clone arms
(:3176-3179) skip the same way without `PROXENOS_LIVE_INTERNET_TESTS`. Wherever the tests run
without the guest CI lane's step (a local run, or ci.yml's workspace nextest step: Bounds), an
unset opt-in or a missing VMM, kernel or rootdisk reads green; only the `skipping` lines and the
tests' names show it.

## Bounds

- Test code only; no product path. docs/future/0299 covers the same shape in `native_linux.rs` only.
- ci.yml's live-tier step (:571-621) sets `PROXENOS_LIVE_FIRECRACKER_TESTS` and the switch
  (:598-599), fails on a missing archive or VMM, and exports the kernel and rootdisk, so the
  fixture's give-ups cannot fire there. Its no-guest arm (:603-606) exits 0 with a `::notice::`, and
  the next step (:622-633) fails the lane. Its `/dev/kvm` arm (:607-610) fails the step
  (`::error::`, `exit 1`), though the embed step's `PROXENOS_REQUIRE_FIRECRACKER_TIER=1` (:446)
  should fail the workspace nextest step (:486) first, and the step's `if:` (:596) holds no
  `always()`. The gate table's `linux-fc-live-step-exact` row pins the step whole. What reads green
  there: the egress git-clone arms, unless the runner's env file sets `PROXENOS_LIVE_INTERNET_TESTS`
  (a recorded skip: `docs/build/self-hosted-ci-runner.md` :255-257).
- The workspace nextest step sets the switch (:518) on every Linux runner, hosted included, without
  the opt-in (only :598 sets it), so the opt-in's `skipping` give-up skips these tests there.

## Candidate fix

In 0299's shape: under the switch an unset or missing VMM, kernel or rootdisk fails the test;
without it, a `DEFERRED[live-sandbox]` line. ci.yml's Firecracker live-tier step sets the switch.
Both opt-ins (`PROXENOS_LIVE_FIRECRACKER_TESTS`, and the egress arms' `PROXENOS_LIVE_INTERNET_TESTS`)
stay `skipping` lines, as 0299 keeps an opt-in, so the workspace step (Bounds) still skips these
tests. Whether the Firecracker opt-in should fail under a switch only the live-tier step sets is
the fix's plan question.
