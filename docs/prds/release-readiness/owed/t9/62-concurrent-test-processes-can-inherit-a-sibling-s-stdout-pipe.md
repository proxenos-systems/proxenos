# owed/release-readiness/t9/62 — Concurrent test processes can inherit a sibling's stdout pipe end, so nextest flags LEAK on tests that hold nothing

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set one)
> **Filed:** 2026-11-17 — rr-coordinator-roles-build, from #864's gate and fixture runs; the arbiter accepted the reading as pre-existing; number assigned by proxenos-cf

## The gap

nextest marks a test LEAK when the test process has exited but its stdout or
stderr pipe is still open after the leak timeout. In `proxenos-daemon`'s
`mesh_agent` g5/g6 tests, run together with `a2a_two_seat_end_to_end`, it does
so on tests that hold nothing: `explore_g5_upstream_delay_response` returns at
its environment check, `measure_the_g5_forwarding_baseline` returns unless
opted in, and `g6_partial_or_malformed_frames_are_not_clean_eof` uses an
in-memory `tokio::io::duplex`. The tests still pass.

Measured on mac-dev on 2026-11-17, quiet class, the same 18-test set ten
times per tree: at `origin/main` `024850cb`, 2 runs with a LEAK (3 flags); at
#864's `b4ce569b`, 3 runs (4 flags). Run alone, the first two tests never
leaked (3 runs per tree).

What holds the pipe was observed. One `lsof -nP -p <pids>` per sample over
every running test process and ssh tool, while the set ran, found a test
process holding, at a high-numbered descriptor, the pipe end that is a later
sibling test process's fd 1 (stdout):

- `024850cb`: pids 49140 and 49141 at fds 45 and 46 held the stdout of 49143
  and 49144;
- `b4ce569b`: pid 32340 at fd 25 held 32341's, and 32352 at fd 69 held
  32353's.

No ssh tool held a pipe: the g5 rig's `ssh-agent` has stdout and stderr set to
null (`g5.rs`, `spawn_real_upstream`). The pipe end is released when the
holding sibling exits. A short test that ends while a longer sibling still
holds its stdout shows no EOF within the leak timeout, and is flagged.

A second observation, of a different crate's tests (observed once, not
measured): on 2026-11-17, under shared load, rr-join-r2b's branch, which
touches none of this code, saw nextest flag `proxenos-mesh`
`agent::tests::unknown_frames_do_not_keep_an_idle_stream_alive` as LEAK
(0.209 s, passed).

How the sibling comes to hold the descriptor is not established. Test
processes pass no descriptors to each other; what was observed is consistent
with inheritance when the runner spawns test processes concurrently.

The cost: a LEAK flag in this set does not identify a leak in the flagged
test, so a real one there is harder to see.

## What is owed

- Establish how the descriptor reaches the sibling (the runner's spawn path,
  or something in the test binary), with an instrument that shows it.
- Then either a fix where it arises, or a stated reading of LEAK flags for
  these suites, recorded beside the nextest configuration.

## Related

- The data: the raw samples and counts are kept in the coordinator's local
  records, not in the repository; the counts above are from them.
- PR #864 (coordinator-roles part 1), where it was found when keyed fixtures
  let the g5 rigs connect.
- owed t9/37: timing tests that fail under host load.

**Added 2026-12-21 (Pacific), from the proxd-stop fix's branch.** The same marks
show in `proxenos-sandbox` and in more of `proxenos-daemon`'s integration tests.
Full runs of the two crates on mac-dev: 10 of 13 on the branch and 4 of 9 on its
base commit had at least one mark, on tests that changed from run to run, some
of them plain string checks. No test failed.

The nine tests marked on the branch and every egress test of `proxenos-sandbox`
(105 tests) were then run ten times each way at `26f3f8d7`: one test at a time
(`--test-threads 1`), no run had a mark; in parallel, 3 of 10 runs had one (4
marks). That fits a sibling process holding the pipe. It does not show the
descriptor itself, and one at a time also removes load.
