# owed/release-readiness/t7/04 — the fleet gate's live suites run a cached image's entrypoint
> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: Nothing goes wrong for a user or tester: it is the fleet gate's instrument.
> A developer's fleet gate can pass an entrypoint change it never ran, or go red on a test that
> needs a newer entrypoint, while `FLEET_BASE_IMAGE` names an old image. The in-tree half of the
> same risk is t7/17 (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — release-readiness T7e (the verifier's finding)
> **Fixed:** PR #1151 (2026-12-28) — shipped tools/fleet/remote-gate::require_env; deviation by
> removal, not by a fix: the gate hands on no prebuilt image any more, since the base image, its
> two variables and the container tests that ran its entrypoint are gone (ADR 0039); pin none the
> code that had the fault is gone, so nothing is left that a test could reach; run none; applies
> when always

## The gap

`tools/fleet/remote-gate` exports `PROXENOS_PREBUILT_BASE_IMAGE` from
`fleet.env`'s `FLEET_BASE_IMAGE` (odin: `~/.cache/proxenos-base-image-real.tar.zst`,
built 2026-10-14). The native-Linux and daemon live suites then run the
`proxenos-agent-entrypoint` baked into that tarball, not the tree's. A change to
the entrypoint passes the fleet gate's live suites without being run: T7e's
`PROXENOS_LANDLOCK_REQUIRED` refusal did (its verifier ran the new entrypoint
live only in a hand-repacked image).

The same pin also turns the gate RED on a test that needs a newer entrypoint
than the cached one (measured 2026-10-21, below).

## Measured (2026-10-21, release-readiness odin-gate-cache)

On odin, `native_linux::exec_caller_stop` (#699) and
`native_linux::exec_per_exec_wall_clock` (#690) failed deterministically in
the fleet gate's tree (through `remote-gate`, the variable set: this item)
and in a copy of that tree run with the variable unset (the directory scan,
`t7/17`), with a 10.0 s stop (two 5 s stop
graces: neither stop signal was confirmed within its grace), and passed in a
fresh export of the same commit. The cause is the image, not the build:
each tree's test binary was run directly against each tarball, two runs per
arm, and the image alone decided the outcome.

| test binary | base image (how the fixture got it) | `exec_caller_stop` |
|---|---|---|
| stale tree | the 2026-10-14 cached image (`7c9d5b5c…`; the directory scan, `t7/17`) | FAIL, stop → return 10.003 s |
| stale tree | the tree's image (`f4a607b9…`; the variable) | PASS, 0.36–0.55 ms |
| fresh tree | the tree's image (the directory scan, one candidate) | PASS, 0.29–0.30 ms |
| fresh tree | a copy of the cached image (the variable) | FAIL, 10.002 s |

`exec_per_exec_wall_clock` on the fresh binary, one run each: the tree's image
PASS (the exit observed 1.7 ms after the 3 s wall), the cached image FAIL
(10.003 s after it). The cached image predates #690's entrypoint changes (from
`f65f72ef`, 2026-10-19, which signals each pipe-mode exec's own process
group), and both tests exercise them; the decisive commit was not isolated.
The last row is this item's mechanism (the variable naming the cached image);
the first came through `t7/17`'s directory scan. The as-configured gate was
not re-run (below), so the odin red that T7f's record attributed, unproven,
to this item (`results/T7f.jsonl`, its notes) is reproduced by its mechanism,
not by a re-run of that gate.

With `FLEET_BASE_IMAGE` emptied in one checkout's `fleet.env` (so `build.rs`
built the image from the tree), the fleet gate on main `13436cb0` passed cold
and warm (`remote-gate fast`, 2026-10-21). A follow-up workspace run in the
gate's tree with visible success output passed all 3424 tests that ran (16
skipped; 13 `DEFERRED` lines: 6 `firecracker-tier`, 7 `opt-in`). Run alone,
`exec_caller_stop` returned 326 µs after the stop, and
`exec_per_exec_wall_clock` observed the exit 1.4 ms after the deadline.
The gate's `target/` had been emptied by `cargo clean` on 2026-10-20 (the
operator) before these runs; the copy measured in `t7/17` was taken earlier
and held three such dirs. After the cold run, the two `proxenos-sandbox`
build-script dirs holding a tarball in the gate's `target/debug/`
(`5615fe50…`, `9cbbb509…`) held the tree's image (`f4a607b9…`), and
`target/release/` held none.
That includes `5615fe50…`, which an aborted run minutes earlier had filled
with the cached image: cargo re-ran its build script in place when the
variable changed, so the fixture's scan had only the tree's image to find.
This deviates from the run's kickoff, which said to leave `FLEET_BASE_IMAGE`
as configured: the coordinator changed the step once the trace had shown the
as-configured gate red on both tests by construction. The as-configured gate
was therefore not re-run cold or warm, and stays predicted red on those two
tests. The shared cached image is as it was; it was not refreshed.

## Bounds

- Fleet gate, and any run that sets `PROXENOS_PREBUILT_BASE_IMAGE` to an image
  older than the tree's entrypoint. Both directions: a false green (an
  entrypoint change never run) and a false red (a test that needs a newer
  entrypoint).
- CI's `linux` job sets no `PROXENOS_PREBUILT_BASE_IMAGE`, so `build.rs` builds
  the real base image from the tree (`.github/workflows/ci.yml`, the `linux`
  job). That alone does not make CI's live suites run it: the native-Linux
  fixture resolves its tarball from `target/` without the variable, and a warm
  `target/` can hand it a stale one (`owed/release-readiness/t7/17`).
- Daemon-side changes (the OCI spec, the posture) are exercised either way.

## Note: prose that says an unset image skips the container tests (2026-10-21)

On Linux `build.rs` builds the real base image when
`PROXENOS_PREBUILT_BASE_IMAGE` is unset, or fails the build. The
native-Linux fixture then finds the image in `target/`, and `proxd` embeds
it. So an unset variable does not make the container tests self-skip, as the
run above shows. Four comments say it does: `tools/fleet/README.md` (the
"Privileged container tests need a rootfs" bullet) and
`tools/fleet/fleet.env.example` (the `FLEET_BASE_IMAGE` entry), about the
native-Linux fixture; and `tools/m85/run-odin.sh` (its usage header and the
unset warning), about the daemon's coexistence arm, which runs `proxd`'s
embedded image. They are filed here, not corrected, because they recommend setting
`FLEET_BASE_IMAGE`, which the candidate fixes below may drop.

## Note: stopping a fleet gate from the Mac (2026-10-21)

Killing the local `remote-gate` (TERM to it and to its `ssh -tt`) did not
stop the gate on odin: `fleet-lock.sh` was reparented to pid 1 and kept the
lock and the running `cargo clippy` until its process group was killed on
odin. A gate stopped from the Mac keeps building and holding the lock.

## Candidate fixes (unverified)

- Have the fleet gate rebuild the cached image when the entrypoint's sources
  changed (a hash of `crates/proxenos-agent-entrypoint/` beside the tarball).
- Splice the tree's freshly built entrypoint into a copy of the cached image
  before the live suites (what the T7e verifier did by hand), or print a loud
  line naming the cached image's age and entrypoint hash.
- Drop `FLEET_BASE_IMAGE` from the fleet gate and let `build.rs` build the
  image from the tree, as CI does (costs the podman build on a cold target).
