# owed/release-readiness/t13/129 — S8 of the writable-bind live test fails on the nested frigg guests

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from frigg-upgrade's diagnosis of 2026-12-08; number assigned by the orchestrator

## The gap

Step S8 of `live_fc_writable_bind_roundtrip` (`crates/proxenos-sandbox/tests/integration/firecracker.rs`)
failed in 7 of 8 CI runs on the rebuilt frigg guests, and 15 of 15 in a bounded loop on hlin, with
inputs sha-identical to the last pass on the old guests. S8 then copied the whole `node` binary onto
the 9p share and ran it under a 15 s wall. Diagnosis of 2026-12-08, hypothesis-grade:
- S8 is slow, not hung: with its wall at 60 s every run passed (n=5 per arm), S8 taking 20.0–29.7 s
  (median 25.8 s) as shipped and 19.6–26.7 s (median 23.5 s) with the 9p transport buffered.
- While it stalls, frigg's L0 KVM fixes about 37–62k nested page faults a second, each with a remote
  TLB flush across hlin's vCPUs; the volume tracks S8's duration, not its 9p syscall count.
- On bare-metal odin, with the same VMM, kernel and rootdisk, the whole test passed in about 3.5 s.
- Leads tried: guest age (weakened by the 4 KiB arm); 2 MiB host pages (refuted: hlin on 4 KiB pages, freshly booted, still failed 4 of 5); overcommit (the old 2-guest layout failed too, 0 of 5); the
  host OS (the previous Fedora failed alike); 8 vCPUs (1 of 5); memory pressure (not it); the unbuffered transport (about 8%, owed/release-readiness/t13/133). The cause is not established.

## Bounds

- This item's PR has S8 copy two small files instead (a 47.6 KB `cat` and a 26.5 KB `libattr.so.1`,
  measured in a container of the pinned userland, not in the guest). That removes S8's exposure to
  the stall, not its cause. The large-binary case is owed/release-readiness/t13/132.
- frigg-upgrade ran that PR's test file on hlin as a patch (sha256
  `80ea547630b3c06b674e8b8969c08468653509b5c0b5c9b11764950ba5c10f28`, on main at 3ee931d6;
  diagnosis): patched, 5 of 5, S8 18–26 ms, the whole test 1–2 s; unpatched, 0 of 5, each run failing
  S8 at the 15 s wall. The patched file differs from the PR's only in comments.
- That is a hand run, not CI, and it is diagnosis. This item's close condition is CI on these guests
  (Candidate fix).

## Candidate fix

- Confirm the redesigned S8 in CI on the frigg guests; green makes this item a close-triage candidate.
  A hlin failure of it sends S8's wall to 60 s, on S8 only (the lane's defined fallback), while the
  cause is sought.
- Find the stall's cause, starting from the leads above.
