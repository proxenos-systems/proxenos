# future/0320 — the exposure gate's on-node leg read `error` once each on two seats

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. The gate fails closed on an inconclusive leg, so each reading cost a re-run, not a wrong verdict.
> **Origin:** owed/gortyn/phase-8/06

## The gap

L3's arm (4) ran `tools/fleet/scan-ssh-exposure.sh --expect-loopback` five times
(`docs/prds/gortyn/results/transcripts/M8.5/l3-05-arm4.txt`). Runs 1–3 exited 1 on thor's external probe: thor's
DNS record named a stale address, which the operator corrected. Two other legs also failed, once
each, and nothing explains them:

- run 1: saga's on-node leg classified `error` ("seat saga (expect=open) on-node leg was
  inconclusive ('error')"); run 2 read it as `wildcard`;
- run 2: odin's on-node leg classified `error` ("seat odin classifies 'error', expected
  loopback"); runs 1 and 3–5 read `loopback`.

Neither was traced. Because the gate fails closed on an inconclusive leg, each cost a re-run, not
a wrong verdict. Who is in the state: every session that runs the gate. An intermittent leg
makes a red gate ambiguous between a real exposure and a probe fault until it is re-run.

## Candidate fixes (unverified)

- Capture the on-node probe's own stderr and exit status in the scan's JSON when it classifies
  `error`, so the next occurrence carries its cause.
- Retry an `error` leg once inside the scan before gating on it, and record that it retried.
