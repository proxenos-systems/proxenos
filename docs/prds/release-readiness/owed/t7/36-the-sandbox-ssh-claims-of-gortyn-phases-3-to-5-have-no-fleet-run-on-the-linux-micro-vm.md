# owed/release-readiness/t7/36 — The sandbox SSH claims of gortyn phases 3 to 5 have no fleet run on the Linux micro-VM

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-12-27 — the review of PR #1128: the closed fleet legs ran their Linux half in the container tier, which ADR 0039 ends

## The gap

On the real fleet, the Linux half of three closed phases ran in a container: agent brokering
(gortyn/phase-3, G1), agent forwarding (gortyn/phase-4) and SSH from a sandbox to a mesh seat
(gortyn/phase-5, leg B). Every Linux sandbox is a Firecracker micro-VM now, and none of the three
has run on the fleet in one.

The bound on what brokering adds to a signature (gortyn/phase-3, G3: under 5 ms at p95) was
measured in a container too. Its test is gone, and no test compares a brokered with a direct
signature from inside a micro-VM.

## Bounds

- Agent brokering has run in a real micro-VM on a test rig: gortyn's `results/M3.3.jsonl`, and
  `g1_firecracker_clone_push_refusal_and_revocation`, which also passed on Linux for PR #1128.
- The macOS half of all three phases ran on the fleet in a virtual machine.
- The recorded container figures stand for that tier: 650 and 712 µs added at p95.

## Candidate fix

Repeat the three Linux fleet legs with a micro-VM. For the bound, add a direct leg beside the
samples that the in-guest holder already takes, and record both.
