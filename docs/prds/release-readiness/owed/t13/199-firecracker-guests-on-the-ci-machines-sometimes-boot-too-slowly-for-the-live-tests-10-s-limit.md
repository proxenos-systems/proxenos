# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Before 1.0, for the cause (operator, 2026-12-23). The gate of its fix is set when the cause is known.
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1014's `linux` job; counted from the job logs, not reproduced

## The gap

The live Firecracker tests in `crates/proxenos-sandbox/tests/integration/firecracker.rs` wait 10 s for a new guest's
vsock handshake, and `notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured` in the daemon's suite waits
15 s for its guest. On the four nested CI machines a guest sometimes takes longer. The test then fails with "guest did
not complete the vsock handshake within 10s", or with "sandbox not found".

Third count, 286 `linux` jobs of 2026-12-18 to 2026-12-24 02:49 UTC, without #1055's: 31 have a slow boot, 39 failed
tries. In five jobs the second try failed too, and the job was red. 16 of the tries, in 13 jobs, are the daemon's notice
test, whose guest has 4096 MiB; the live tests' guests that were looked at have 512 MiB. By machine: eir-1 13 of 70
jobs, hlin-1 11 of 77, gna-1 5 of 70, syn-1 2 of 69. In 25 of the 39 tries (64 %) no other `linux` job was running,
against 32 % of the passes of the same tests. The first two counts (7 of 148 jobs, 9 of 170) saw only the first message.

## Bounds

- The cause is not known. All of this is read from job logs; nothing was reproduced.
- A slow boot is counted by the length of the failed test (10.0 to 10.6 s, or 15.5 to 17.6 s in the daemon's suite). A
  longer test that also missed a handshake is not in the count, nor is a job whose log cannot be read.
- Seen in CI only. On 2026-12-23 one of these tests booted 1100 guests, one after another, on a Linux machine that is
  not nested: each was there after 0.86 to 0.92 s. That fits CI's nested machines as the cause and does not prove it.
- The limits are the tests' own: a recipe's setup step waits up to 30 s for the guest (`SETUP_READY_WAIT`).
- `retries = 1` in `.config/nextest.toml` hides most of it.
- Not the failure of t13/129, which comes after the handshake: a stall on the same machines (nested page faults fixed by
  the outer host), its cause not established.
- The guest's own clock stands still from "Calibrating delay loop" to "Performance Events". A wait there shows only in
  the time stamps of the machine that runs the guest.

## Candidate fix

Find the cause first; until then the limits, the retry count and the guests stay as they are. What the logs show:

- 12 slow boots have a log, and they do not share one place. Four stand right after "x86/fpu: Enabled xstate features"
  (8.6 s in job 157622461305). Four stand before the console is on: two of them where the kernel sets up its page
  structures (13.4 s in 159094069883), two without one line from the kernel. Four lose the time later, or in many steps.
- A slow boot does no more work than a good one. Six slow boots with figures have 3747 to 6585 page faults in 10 s, 22
  good ones 6933 to 8822 in all. The slow ones take 1.7 to 3.8 ms of CPU time for each fault, the good ones 0.2 to 1.2.
- They do not wait for a CPU: the guest's CPUs ran 10 to 17 s in those 10 s, and the machine's steal time is 0 or 10 ms.

Inferred, not shown: nested virtualisation makes each piece of the guest's work dearer, wherever the boot is. Next: why
eir-1 and hlin-1 have it more often than gna-1 and syn-1.
