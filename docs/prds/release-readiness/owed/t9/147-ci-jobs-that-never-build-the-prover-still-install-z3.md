# owed/release-readiness/t9/147 — CI jobs that never build the prover still install z3

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-21 — z3-optional, on the arbiter's ruling on its plan; number assigned by the orchestrator

## The gap

Since `proxenos-prover`'s z3 dependency went behind its `smt` feature, off by
default, only the lanes that turn `smt` on need a system libz3: `scripts/gate.sh`,
ci.yml's `linux`, `macos`, `windows` and `msrv` jobs, the cache warmers that
mirror them (`linux-hosted-cache.yml`, `nightly-cache-refresh.yml`) and
`toolchain-canary.yml`'s `beta-linux`. These jobs install z3 but build only named
packages, none of which depends on the prover. They needed no z3 before that
change either:

- ci.yml: `linux-app-check`, `linux-app-build`, `proxd-artifact-linux`,
  `proxd-artifact-macos`;
- release.yml: `build-app-macos`, `appimage-linux`;
- branch-bundles.yml: `proxd-artifact-linux`, `proxd-artifact-macos`;
- `scripts/ci-app-image/Containerfile` (the app lanes' container): `libz3-dev`.

## Bounds

The installs cost install time and image size. They cause no failure and do not
affect coverage. The lanes that run the SMT tests keep their installs.

## Candidate fix

- Drop `z3` / `libz3-dev` from each listed install step. Before dropping each one,
  read the job's cargo invocations, so that a job that later gains a workspace build
  with `smt` does not lose it.
- For the Containerfile, drop `libz3-dev` in the next image bump that has another
  reason to happen. A bump changes the image digest and rebuilds the image.
