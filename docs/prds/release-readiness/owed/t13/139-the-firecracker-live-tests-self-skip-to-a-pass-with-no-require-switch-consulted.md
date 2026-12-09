# owed/release-readiness/t13/139 — The Firecracker live tests self-skip to a pass with no require switch consulted

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-09 — a side-agent note relayed by the s8-exec lane, routed by the arbiter
> (rr-fc-selfskip-1); number assigned by the orchestrator

## The gap

`crates/proxenos-sandbox/tests/integration/firecracker.rs` never reads `PROXENOS_REQUIRE_LIVE_SANDBOX`.
`build_live_fixture_with` (:465-489) returns `None` when a VMM, kernel or rootdisk path does not
exist, after a `skipping firecracker live test` line, and when one of those variables is unset,
with no line at all; each caller then returns, and nextest counts a pass. The egress git-clone arms
(:3176-3179) skip the same way without `PROXENOS_LIVE_INTERNET_TESTS`. So on the guest CI lane a
misprovisioned runner reads green: only the log's `skipping` lines and the tests' names show it.

## Bounds

- Test code only; no product path.
- docs/future/0299 covers the same shape in `native_linux.rs` only.
- ci.yml's Firecracker live-tier step checks the archive and the VMM before it runs the tests;
  inside the tests nothing fails.

## Candidate fix

In 0299's shape: under the switch each give-up fails; without it, a `DEFERRED[live-sandbox]` line.
ci.yml's Firecracker live-tier step sets the switch.
