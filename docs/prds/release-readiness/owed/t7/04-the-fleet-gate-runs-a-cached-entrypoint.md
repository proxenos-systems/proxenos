# owed/release-readiness/t7/04 — the fleet gate's live suites run a cached image's entrypoint
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-10-18 — release-readiness T7e (the verifier's finding)

## The gap

`tools/fleet/remote-gate` exports `PROXENOS_PREBUILT_BASE_IMAGE` from
`fleet.env`'s `FLEET_BASE_IMAGE` (odin: `~/.cache/proxenos-base-image-real.tar.zst`,
built 2026-10-14). The native-Linux and daemon live suites then run the
`proxenos-agent-entrypoint` baked into that tarball, not the tree's. A change to
the entrypoint passes the fleet gate's live suites without being run: T7e's
`PROXENOS_LANDLOCK_REQUIRED` refusal did (its verifier ran the new entrypoint
live only in a hand-repacked image).

## Bounds

- Fleet gate only. CI's `linux` job sets no `PROXENOS_PREBUILT_BASE_IMAGE`, so
  `build.rs` builds the real base image, the current entrypoint included
  (`.github/workflows/ci.yml`, the `linux` job).
- Daemon-side changes (the OCI spec, the posture) are exercised either way.

## Candidate fixes (unverified)

- Have the fleet gate rebuild the cached image when the entrypoint's sources
  changed (a hash of `crates/proxenos-agent-entrypoint/` beside the tarball).
- Splice the tree's freshly built entrypoint into a copy of the cached image
  before the live suites (what the T7e verifier did by hand), or print a loud
  line naming the cached image's age and entrypoint hash.
