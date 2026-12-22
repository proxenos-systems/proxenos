# owed/release-readiness/t9/83 — ci.yml's comments name frigg as the self-hosted app runner, while ci-runners.md names the guest pool

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-20 — docs-lane-g, from PR #870's delta review (the workflow comment owed t9/76 named); number assigned by the orchestrator
> **Fixed:** PR #1002 (2026-12-21) — merged 4aab038d; both comments name the self-hosted guest pool; pin none the change is to comments only; run none. The text is under "Shipped" below.

## The gap

At `f2fc6022`, two comments in `.github/workflows/ci.yml` read "On the self-hosted runner (frigg,
FCOS — modern glibc)": the one in the `linux-app-check` job (:1245-1246) and the one in the
`linux-app-build` job (:1427-1428). `docs/build/ci-runners.md:49` says `linux-app-check` and
`linux-app-build` run on the hlin / syn guests, which that row names as VM guests on frigg, when
`vars.LINUX_APP_RUNNER` points there. In the `linux-app-check` job's comment block,
`ci.yml:1236-1237` names the self-hosted guest pool through `vars.LINUX_APP_RUNNER`.

The comments at :1245-1246 and :1427-1428 name the self-hosted runner differently from
`ci-runners.md:49`: frigg, FCOS in the comments, the hlin / syn guests on frigg at
`ci-runners.md:49`.

## Not read

The comments at `ci.yml` :1281, :1306, :1463 and :1488 and the guests' operating system.
This item does not say which file is right.

## Shipped (#1002)

**What shipped.** The two comments in `ci.yml` name the self-hosted guest pool and point at `docs/build/ci-runners.md`; "frigg, FCOS" is gone from both. The guests' operating system was not read, so they claim only a newer glibc.

**What is left.** Two other comments in `ci.yml`, on the Rust toolchain steps of the same two jobs, still say "the FCOS host has no rustup". The item lists comments it did not read, and this PR did not change them.

**Pin.** None: comments.
