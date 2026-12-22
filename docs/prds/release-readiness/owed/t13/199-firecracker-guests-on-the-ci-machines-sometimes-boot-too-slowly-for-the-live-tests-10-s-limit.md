# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1014's `linux` job; counted from the job logs, not reproduced

## The gap

The live Firecracker tests in `crates/proxenos-sandbox/tests/integration/firecracker.rs` wait 10 s for a new
guest's vsock handshake. On the four nested CI machines a guest sometimes misses it, and the test fails with
"guest did not complete the vsock handshake within 10s".

In the readable `linux` job logs from 2026-12-18 to 2026-12-22 (UTC), 7 of 148 jobs have it, with 8 failed tests. All
8 passed on their second try, so no job went red for it. All four machines have at least one: hlin-1 3 of 40 jobs,
gna-1 2 of 33, eir-1 1 of 36, syn-1 1 of 39. Four different tests failed; 5 of the 7 jobs ran on
2026-12-22, and how many jobs were read per day was not counted.

One guest's boot was read line by line (job 157570606438, hlin-1). Its own kernel clock reaches init at 9.24 s, with
one gap of 3.0 s (0.078 to 3.069), one of 1.2 s and four of 0.6 to 0.9 s. The second try took 1.8 s in all.

## Bounds

- The cause is not known. In the one boot that was read, the time went before init started; the other seven failed
  boots were not read.
- The count says nothing about older runs: 212 more jobs since 2026-12-08 have no readable log, among them all 26
  on GitHub's own runners. It was not compared with the load on the machines.
- Seen in CI only. Whether a real host can boot a guest this slowly was not looked at. The 10 s is the tests' own
  limit: a recipe's setup step waits up to 30 s for the guest (`SETUP_READY_WAIT`).
- `retries = 1` in `.config/nextest.toml` hides it: a second slow boot in a row would fail the job.
- Not the failure of owed/release-readiness/t13/129, which is step S8 of one of these tests, after the handshake.
  That item measured a stall on the same machines (nested page faults fixed by the outer host) whose cause is also
  not established. Whether it slows these boots too was not tested.

## Candidate fix

Find the cause first: for a slow boot, set the guest's kernel clock beside the host's load and steal time in the same
seconds, and look for t13/129's page-fault stall in them. Until then the limit and the retry count stay as they are.
