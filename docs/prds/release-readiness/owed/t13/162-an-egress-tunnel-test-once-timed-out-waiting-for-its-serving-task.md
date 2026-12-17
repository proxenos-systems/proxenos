# owed/release-readiness/t13/162 — An egress tunnel test once timed out waiting for its serving task

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** None: a sighting, seen once, its cause not shown.
> **Filed:** 2026-12-16 — a full local gate of #954, and the comparison runs made after it; number assigned by the orchestrator

## The gap

`egress::mesh_tests::a_revoke_elsewhere_leaves_a_live_tunnel_up` (proxenos-sandbox,
`crates/proxenos-sandbox/src/egress/mesh_tests.rs`) failed once, on 2026-12-16 on the development
Mac, in a full gate of #954's staged change: `the serving task ends: Elapsed(())`. That is the
test's last step. It drops the client end, then waits 5 s (`PATIENCE`) for the task that serves the
tunnel to finish. Its earlier checks had passed: the re-check was recorded, the tunnel still
echoed, and nothing was denied.

The cause is not shown: it could be the test, the machine's load or the proxy. The proxy's case
matters most, because a serving task that never ends keeps its connection's permit, one of
`MAX_INFLIGHT_EGRESS`.

## Bounds

- Not reproduced under CPU load. Two lock files were compared the same day: main's before #954, and
  #954's. With each, the test ran 600 times alone and all 55 egress tests ran 30 times, with no added
  load; then the same again beside 72 CPU workers on 18 cores. Nothing failed.
- What that comparison does not cover: the load slowed the single test by under a tenth, and there was
  no disk, memory or full-suite load. The failure came in a full-suite run.
- In those runs nextest marked three other tests leaky, once each. All three passed, and no link to the
  timeout is known. Under load, with #954's lock: `egress::connect_parser::tests::rejects_truncated_request_line`
  and `egress::mesh_tests::a_declared_seat_splices_through_the_seam`. With no added load, with main's
  lock: `egress::connect_parser::tests::rejects_missing_port`.

## Candidate fix

- Find the cause first: repeat the test inside full-suite load, the run not yet made, and on a failure
  record where the serving task waits.
- If the proxy can outlive its client, fix it there, with a pin that releases the permit. If only the
  machine was slow, lengthen the test's wait and say why.
