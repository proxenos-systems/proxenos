# owed/release-readiness/t13/139 — The Firecracker live tests self-skip to a pass with no require switch consulted

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-09 — a side-agent note relayed by the s8-exec lane, routed by the arbiter
> (rr-fc-selfskip-1); number assigned by the orchestrator

## The gap

`crates/proxenos-sandbox/tests/integration/firecracker.rs` never reads `PROXENOS_REQUIRE_LIVE_SANDBOX`.
`build_live_fixture_with` (:465-489) returns `None` when `PROXENOS_LIVE_FIRECRACKER_TESTS` is unset (the
opt-in, :466-472, with a `skipping` line), when a VMM, kernel or rootdisk path does not
exist, after a `skipping firecracker live test` line, and when one of those variables is unset,
with no line at all; each caller then returns, and nextest counts a pass. The egress git-clone arms
(:3176-3179) skip the same way without `PROXENOS_LIVE_INTERNET_TESTS`. Wherever the tests run
without the guest CI lane's step (a local run), a missing VMM, kernel or rootdisk reads green; only
the `skipping` lines and the tests' names show it.

## Bounds

- Test code only; no product path.
- docs/future/0299 covers the same shape in `native_linux.rs` only.
- ci.yml's Firecracker live-tier step (:589-611) sets `PROXENOS_LIVE_FIRECRACKER_TESTS`, fails on
  a missing archive or VMM, and extracts and exports the kernel and rootdisk, so the fixture's
  give-ups cannot fire there. What reads green on that lane instead: the step's no-guest arm
  (:595-598) and its `/dev/kvm` arm (:599-602) each exit 0 with a `::notice::` and run no test, and the egress git-clone arms skip
  unless the runner's env file sets `PROXENOS_LIVE_INTERNET_TESTS`, since the step does not set it
  (a recorded skip: `docs/build/self-hosted-ci-runner.md` :255-257).

## Candidate fix

In 0299's shape: under the switch each give-up fails, the opt-in arm included; without it, a `DEFERRED[live-sandbox]` line.
ci.yml's Firecracker live-tier step sets the switch.
