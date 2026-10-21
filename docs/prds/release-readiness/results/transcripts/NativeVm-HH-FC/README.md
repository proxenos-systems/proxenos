# NativeVm harness home — Firecracker half (2026-10-18, odin)

The measurement `future/0141` §Deferred NativeVm measurement asks for, Linux
Firecracker only. The Windows HCS half is still owed. Measurement only: no
product code change and no policy change.

- `summary.txt`: per-workload distributions (median, min-max, IQR at n ≥ 8)
  for the share, guest-tmpfs and host arms, with ratios. Rounds 2-6 are the
  counted n = 5; the pilot round 1 is listed separately.
- `hh.log`: every sample line, in run order, with home paths and the user
  name scrubbed. Prefixes:
  - `HH` a sample (`w=` workload, `ms=`, `rc=`);
  - `HH_FS` the mount the step saw;
  - `LAUNCH`/`STEPRC` per-launch outcomes;
  - `HOSTMANIFEST`/`HOSTCOLD` host-side persistence and page-cache steps;
  - `X1` the cross-client lock probes;
  - `W7GROW` disk growth;
  - `W8*` failure/recovery;
  - `WALL3` the exec-wall check.
- `method/`: the exact scripts. `runner.sh` drives a scratch release `proxd`
  through `proxenos-test-client recipe launch --exec`. The stage scripts are
  `prelude.sh` plus `w*.sh`. On the box, `w4.sh`'s `__W4JS__` line was
  replaced by `w4.js`. `phase-*.sh` are the phases as run, `build.sh` the
  guest + release build, and `analyze.py` produced `summary.txt`.

Instrument: main `78ea6c3e`; Firecracker v1.16.1; guest archive sha256
`3ca7a595a18f5dbdfec60b35a74c790138a4f7d70c1f4e2611cfe6bf5bd67093`
(kernel 6.6.87, node v24.16.0, npm 11.13.0); Claude Code 2.1.303 and pi
0.80.2 pinned; the host arm uses the official node v24.16.0 linux-x64 build
(SHASUMS256-verified) pinned to 2 CPUs. Every heavy step ran under
`tools/fleet/fleet-lock.sh`.

Known instrument events, all named in the report:
- Round 1 ran before two fixes, so it is the excluded pilot:
  - W2 now deletes the old prefix, so a 1 GiB tmpfs home doesn't fill;
  - the host root is canonicalized, because odin's `/home` is a symlink.
- The first W8c killed the launcher's wrapper pid, not proxd, so it was
  re-run as `W8c2` with proxd's own pid.
- W8b is void: the exec wall it relied on is not enforced. `WALL3` shows
  it on Firecracker, and a container-tier repro showed the same. The
  coordinator routes it to `owed/release-readiness/t7/05`.
- `w3p_claude_p_refused` always ends at its 30 s `timeout`. Claude Code
  retries a refused endpoint, so the step records which files a start
  writes (`HH_NEWFILE`), not an exit latency.
