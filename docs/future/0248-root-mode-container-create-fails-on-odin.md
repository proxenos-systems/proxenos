# future/0248 — Root-mode container create fails on odin at youki's exec stage (unverified beyond a sudo-run test)

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing today: no known seat runs proxd as root (odin's dogfood
> proxd and CI's self-hosted lane are rootless). It matters for ADR 0008's
> root fallback and its pre-release degraded-host warn/ack step. Filed from
> release-readiness T7b on the operator's ruling of 2026-10-13 ("let's do the
> future"); whether a real root-run proxd hits it, and whether `main` does, is
> not known.
> **Trigger:** the pre-release degraded-host step (ADR 0008), the first seat
> that runs proxd as root, or the next attended root-mode run.
> **Owner:** founder

## What was seen

On odin (Bazzite, kernel 7.2.8), the operator ran the container live test
`native_linux::the_container_init_reaps_orphans_and_has_no_swap` as root
(`sudo`, this branch's test binary, the branch base image pinned). Container
create failed:

    libcontainer create: failed to create container: exec process failed
    with error error in executing process : failed syscall

A build of the same branch with future/0181's swap line spliced out failed
identically, so that change is not the cause. The same test passes rootless
on the same host, and the Firecracker live arm passed as root in the same run.

## Not known

- Whether a real root-run proxd fails the same way, or this is an artifact
  of running the test binary under `sudo` (root's environment, SELinux labels
  on a root-created container under `/tmp`).
- Whether `main` fails the same way.
- Which syscall fails: the test does not capture youki's debug output.

## The smallest next step

One attended run of the same test against a `main` build with youki's
logging captured (a tracing subscriber in the test, or a real root proxd's
log). If `main` fails too, it predates T7b; then a real root proxd's
container create decides whether the fallback is broken or the test harness is.
