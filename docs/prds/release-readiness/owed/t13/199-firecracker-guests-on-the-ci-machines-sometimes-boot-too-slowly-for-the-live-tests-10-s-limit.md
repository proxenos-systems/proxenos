# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Before 1.0, for the cause (operator, 2026-12-23). The gate of its fix is set when the cause is known.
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

2026-12-23, a second count: 9 of the 170 `linux` jobs started from 2026-12-22 to 2026-12-23 09:02 UTC have it, 5.3 %.
The two counts share jobs of 2026-12-22. The last three of the nine missed twice each. In one, job 158368845087 (#1029),
one test missed on both tries: the first red job.

## Bounds

- The cause is not known. For the first count one boot was read, and in it the time went before init started; the
  other seven failed boots were not read then. The boots read since are under "Candidate fix".
- The count says nothing about older runs: 212 more jobs since 2026-12-08 have no readable log, among them all 26
  on GitHub's own runners. It was not compared with the load on the machines.
- Seen in CI only. On 2026-12-23 one of these tests booted 1100 guests, one after another, on a Linux machine that is
  not nested: each was there after 0.86 to 0.92 s. That fits CI's nested machines as the cause and does not prove it.
  The 10 s is the tests' own limit: a recipe's setup step waits up to 30 s for the guest (`SETUP_READY_WAIT`).
- `retries = 1` in `.config/nextest.toml` hides it: a second slow boot in a row would fail the job.
- Not the failure of t13/129 (step S8 of one of these tests, after the handshake): a stall on the same machines (nested
  page faults fixed by the outer host), its cause not established. Whether it slows these boots was not tested.
- Being the first test after the guest's disk image is unpacked does not explain it: that test missed in 2 of the 9
  jobs. In the first red job the machine showed almost no CPU, memory or IO pressure while both guests were waited for.

## Candidate fix

Find the cause first; until then the limit and the retry count stay as they are. The first missed boot with figures (job
158874471968, hlin-1, 2026-12-23) was slow all along. In the 10 s wait the guest's first CPU ran all the time, 6.5 s of
it as system time of the CI machine's kernel, with 10 ms of steal time on the whole machine. That fits a cost of nested
virtualisation (t13/129) and does not show it.

Two shapes so far. That boot and the one in "The gap" are slow all along. Two, jobs 157622461305 and 158347152524, stop
at "x86/fpu: Enabled xstate features", at 0.29 s of the guest's clock: one goes on after 8.6 s, the other had not when
the test gave up. Since #1037 each job prints a normal boot: three of them reach init at 1.3 to 1.9 s.

A test in the daemon's own suite, `notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured`, failed its
first try in four jobs of 2026-12-22 and 23 (157550681060, 157961236288, 158475232987, 159012342897) with "sandbox not
found" after about 17 s, where it waits 15 s for the guest. By reading this is the same slow start; no boot line there.

2026-12-23, three more red jobs: 158863220130 (eir-1, #1037's queue run) and 158979820728 (hlin-1, #1045), that test on
both tries (since #1047 its failure prints the boot); 158887481843 (gna-1, #1042), t13/201's test, its second try.
