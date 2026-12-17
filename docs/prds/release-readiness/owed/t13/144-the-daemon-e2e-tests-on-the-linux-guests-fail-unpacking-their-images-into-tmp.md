# owed/release-readiness/t13/144 — The daemon e2e tests on the Linux guests fail unpacking their images into /tmp

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-09 — a guest CI failure on #916, diagnosed by the verifier from local reads and the provisioning record,
> filed by the arbiter's ruling (rr-guest-fail-2); number assigned by the orchestrator
> **Fixed:** PR #921 (2026-12-09) — shipped crates/proxenos-daemon/tests/integration/common/mod.rs::link_shared_base_image; deviation the shared copy keeps youki's mount points until the image hash changes, runs with different images must not share one directory, and the measure is the guest job's /tmp peak (0.82 GiB against 3.73 and 4.32 GiB before), the runs before the fix having passed; pin crates/proxenos-daemon/tests/integration/shared_base_image.rs::a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart; run 20261210-032057Z-2710770-000000 MET 0/1; record T13zc; applies when the embedded base image is non-empty, on Linux, for test daemons whose spawn calls the fixture

## The gap

On the self-hosted Linux guests, the `linux` job's daemon e2e tests intermittently fail in proxd
startup: proxd unpacks the bundled base image, or the Firecracker guest image (`rootdisk.ext4`),
into a temporary directory under `/tmp`, and the unpack aborts with no errno in the error chain.
The same signature shows on 5 red runs across 4 guests (eir-1, gna-1, hlin-1, syn-1), against 4
green guest runs; the latest red is run 48272796498 (#916, job 148197326091, syn-1, 20
`proxenos-daemon::integration` failures inside about 48 s, none after). Each red is a red
required `linux` check that a re-run may turn green; merge-queue `linux` runs go to the guests
by the same lever as pull requests (#919), so a red there ejects the queue entry.

## Bounds

- Test infrastructure; no product path. Only guest runs were read: hosted, macOS and Windows not.
- The cause, measured at provisioning (outside this repo): a guest has 12 vCPUs and a `/tmp`
  tmpfs of half its RAM (prejob `/tmp: 0 5.9G 0%`) with `usrquota`, of which the runner's user
  may fill about 4.67 GiB; the December 2026 canary's parallel base-image unpacks hit it with
  `Disk quota exceeded` on two of four guests, and the embed's first run (37910947678, syn-1)
  failed 11 daemon tests the same way (`docs/build/self-hosted-ci-runner.md` :388-394).
- Not measured: the doc image sizes (about 0.9 GB base, 0.54 GB Firecracker) put about five
  concurrent base-image unpacks at the share; without the cap, concurrency is the CPU count, 12
  (the `ci` profile sets no `test-threads`); why 4 runs passed and 5 failed is open.
- Tried and backed out: `/tmp` on a per-guest disk failed a daemon test's 30 s startup budget,
  which includes the unpack, twice in a row while the tmpfs guests passed; all are back on tmpfs.
- It held the merge clear for #919 (rr-guest-fail-1, rr-guest-fail-2) until the cap shows working.

## Candidate fix

The operator's pick: unpack the bundled base image once per hash onto the runner's disk and share it
into each test daemon's `${state_dir}/base-image`, as the Firecracker guest image is shared; the
state dirs stay on `/tmp`. Until the fix's change, the self-hosted `linux` job capped its tests at 8
threads (`NEXTEST_TEST_THREADS`, #919), an interim relief that comes out with the fix: the fix's
first commit removes the cap from the nextest step in `ci.yml` and its key from
`scripts/ci-gate-table.py`'s `linux-nextest-require-env` row, both in one change, ahead of the
unpack on the fix's branch, so the run before the unpack is at the guests' full concurrency; on
`main` the cap leaves only with the unpack (rr-sbi-cap-order-1). The close names a guest run
at the gate's concurrency, with the cap removed, that the fix keeps green.
