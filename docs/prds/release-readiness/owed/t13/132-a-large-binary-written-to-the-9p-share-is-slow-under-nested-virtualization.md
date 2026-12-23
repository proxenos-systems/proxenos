# owed/release-readiness/t13/132 — A large binary written to the 9p share is slow under nested virtualization

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from frigg-upgrade's diagnosis of 2026-12-08; number assigned by the orchestrator

## The gap

Writing a large binary onto a writable 9p share, then running it from there, is slow when the
Firecracker host is itself a nested VM. Until the PR that files this item, S8 of
`live_fc_writable_bind_roundtrip` copied the whole `node` binary (about 110 MB, estimated from the
upstream image, not measured) onto the share and ran it.

Diagnosis on 2026-12-08, hypothesis-grade:

- On the nested hlin guest, S8 alone took a median of 25.8 s (20.0–29.7 s, n=5).
- On bare-metal odin, the WHOLE test passed in about 3.5 s, so S8 there took at most that. S8
  alone was not timed on odin, so the two figures are not like for like.

Most hosts will not run proxd under nested virtualization at first. A workload that writes large
binaries to the share there will be slow.

## Bounds

- S8 no longer exercises this case: the same PR has it copy two small files (owed/release-readiness/t13/129).
- One contributor is a separate defect with its own fix: the unbuffered 9p transport
  (owed/release-readiness/t13/133).
- The 9p server's 64 KiB message ceiling sets the RPC count per byte.
- The nested stall's cause is open in owed/release-readiness/t13/129.

## Candidate fix

- A live test of large-file throughput on the share with a bound derived from the run itself: a
  limit based on progress rather than one wall clock, or a 9p throughput calibration measured
  earlier in the same run.
- Measure and state the nested-host throughput as a documented limit once the cause is known.
