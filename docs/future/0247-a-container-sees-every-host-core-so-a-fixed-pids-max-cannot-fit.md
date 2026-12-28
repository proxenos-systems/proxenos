# future/0247 — A container sandbox sees every host core, so a fixed `pids_max` cannot fit both small and large hosts

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)). A VM sees its own
> CPUs, so its peak follows the recipe's `cpu_millicores`, as measured below. The text below is as
> it was filed.
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Nothing gates on it. Filed from release-readiness T7b on the
> operator's ruling of 2026-10-13 ("new future 0247"), with the seeded
> `pids_max` raised to 4,096. A container sandbox's CPU limit caps CPU time,
> not the CPUs it sees, so its build tools size their parallelism to the whole
> host: on odin's 32 cores a tokio build in a seeded container (2,000
> millicores) peaked at 1,242 tasks, and under the old seeded 512 cargo died
> with EAGAIN. Released 0.29.0 container-tier recipes carry 512 and keep it.
> **Trigger:** a container-tier recipe failing with EAGAIN or "failed to spawn
> thread" on a many-core host, a host with more than about 100 cores (where
> 4,096 stops covering a build), or the next change to `oci_spec::build_resources`.
> **Owner:** founder

## What was measured (2026-10-13)

`pids.max` counts tasks, threads included, and build and test tools start
about one worker per core they see. Kernel `pids.peak` of a tokio 1.53.2
workspace build + nextest, networking on:

| Shape | Cores seen | Peak |
|---|---|---|
| Firecracker guest, 2 vCPU, 4 GiB | 2 | 64 |
| AVF guest, 2 vCPU, 4 GiB | 2 | 111 |
| Firecracker and AVF guests, 16 vCPU, 16 GiB | 16 | 580 |
| Container, seeded limits (2,000 millicores), uncapped pids | 32 | 1,242 |
| odin bare (tokio / the proxenos workspace) | 32 | 1,248 / 729 |
| Container, seeded limits, `pids_max` 512 | 32 | hit 512; cargo panicked with EAGAIN |

A VM guest sees its vCPUs, so its peak follows the recipe's `cpu_millicores`.
A container sees every host core, so its peak follows the host.

## Two directions, neither chosen

1. **A container sees only its quota's cores:** a cpuset (or an
   `nproc`-visible CPU count) matching `cpu_millicores`, so its tools size
   themselves as a VM guest's do. This is the root of the EAGAIN.
2. **A limit relative to cores:** the effective limit as the larger of the
   recipe's value and k × the cores the sandbox sees, computed at create.
   This reinterprets a spec field, so it is a design ruling, not a quiet add.

The seeded 4,096 covers the measured peaks with room (3.3× odin's 32 cores)
until a host has about 100 cores. Keeping a small VM guest answerable under a
runaway is the exec cgroup's memory ceiling's job (future/0195), not this
number's.
