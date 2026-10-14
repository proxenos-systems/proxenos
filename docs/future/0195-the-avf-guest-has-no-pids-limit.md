# future/0195 — a recipe's `pids_max` is enforced only on the container tier; one fork bomb kills a VM guest

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** The Windows-parity follow-up to gortyn/phase-8 (operator,
> 2026-10-13). Since release-readiness T7b the Firecracker and macOS guests
> apply a recipe's `pids_max` (a `pids` cgroup around every exec, with a
> memory ceiling) and PID 1 reaps (future/0192); the HCS guest is the one tier
> that still runs with the declared limit silently absent. That arm needs the
> HCS command-line shape to carry the token, the HCS guest kernel's pids and
> memory controllers confirmed, and a live run on a Windows seat.
> **Trigger:** the next change to the guest init path (future/0192's trigger), or the next unattended
> run that executes untrusted test code.
> **Related:** [future/0192](0192-sandbox-pid-1-never-reaps-adopted-orphans.md) (fix together);
> `docs/prds/gortyn/results/hermes-daily.md` §S4 "The fork exhaustion".

## What was observed

hermes-daily S4, 2026-10-04, AVF tier on mac-dev (0.28.2), a recipe on the brokered builder
(`pids_max: Some(512)`). A cargo-mutants run on `sigoden/argc` wedged the guest at 08:37:37Z: load 20 →
174 in 10 s, then nothing could fork, not even the attach shell ("Cannot fork"). The VM process sat at
1,200–1,475% CPU for 6 minutes until the operator Destroyed it from the app.

The attended repro (`hermes-daily-s4-argc-repro.txt`) pinned it: the mutant `src/bin/argc/main.rs:321:26`
(`==` → `!=`) makes a test re-invoke argc without end; the process count went from about 190 to 5,475 in
6 s. A guest watchdog (`tools/hermes-daily/s4-watchdog.py`) SIGKILLed everything at 5,804, and the next
step still counted 5,838 processes: every killed process was a zombie under a PID 1 that never reaps.

## Why

- `pids_max` reaches the kernel only through the OCI spec (`crates/proxenos-sandbox/src/backend/oci_spec.rs:666-671`);
  the spec field's own doc says "Native-only" (`crates/proxenos-sandbox/src/spec.rs:58-60`).
- The recipe builders set it while requesting the VM floor (`crates/proxenos-recipes/src/defaults.rs:143`,
  `:581`). Neither the AVF backend nor the Firecracker VMM cgroup reads it, and the guest entrypoint sets
  no `RLIMIT_NPROC` and no cgroup.

## Options, none chosen

1. **The entrypoint applies it in the guest:** a cgroup with `pids.max` (or `RLIMIT_NPROC` as the
   floor) around every exec, from the spec's `pids_max` passed in the handshake. Pairs with
   future/0192's reaper, which is what makes a killed tree's slots come back.
2. **Refuse or warn at create** when a VM-tier spec carries a `pids_max` the backend won't apply, so
   the absence is visible. Honest, but leaves the guest unprotected.
3. **Document the tier difference** in `harness-recipes.md` and the limits editor. Cheapest.

Pinning test: a guest exec that forks past the limit gets `EAGAIN`, and the sandbox still runs an exec
afterwards.

## As built (release-readiness T7b, 2026-10-13): option 1 on Firecracker and macOS

The backend passes the spec's `pids_max` as a `proxenos.pids_max=<n>` token in
the guest command line's identity prefix (Firecracker and macOS shapes only).
It is an internal carrier between one proxd and the guest image built into it:
an older guest ignores the key and a guest without it applies no limit, so it
is no cross-release promise (the operator's condition for guest-side
enforcement). On both guests PID 1 mounts cgroup2 and creates `proxenos-exec`
with `memory.max` = guest RAM less a reserve (256 MiB, or an eighth under
2 GiB), plus `pids.max = n` when the token is present, and every exec child
joins it in `pre_exec`. The ceiling does not wait for the token (operator,
2026-10-13): a recipe without `pids_max` still cannot freeze its guest. PID 1
stays outside, so a new exec still starts while a runaway holds the limit.

Per tier: on Firecracker the limits are enforced, since an exec holds no
capability (future/0182) and the in-guest landlock leaves `/sys` read-only, so
it can neither raise them nor leave the cgroup (the live arm checks both). On
macOS they are ADVISORY: an exec is guest root with every capability and no
landlock or seccomp, so it can rewrite `pids.max` or `memory.max` or leave the
cgroup. That is future/0011's deferred in-guest posture, which covers it; a
runaway that does not go looking for the cgroup is still stopped, which is
the case measured below.

Measured before enforcing (operator, 2026-10-13). Peak tasks of a tokio
1.53.2 build + nextest: 64 (FC, 2 vCPU), 111 (AVF, 2 vCPU), 580 (16 vCPU,
both), 1,242 (a container, which sees every host core) and 1,248 on odin's 32
cores; under the old 512 a container build there failed with EAGAIN. The
seeded default became 4,096. A task limit alone does not keep a small guest
alive: a runaway of ~2 MB processes at 4,096 froze a seeded 4 GiB AVF guest
(an exec took 597 s); with the memory ceiling the same runaway was OOM-killed
inside the cgroup, the slowest exec took 21 s, and the guest was back to one
task 1.1 s after a kill. The core-relative limit and the container's view of
the host's cores are future/0247.

Pinned by the live arms on both tiers (the cgroup, the limit, a refused fork,
an exec while the limit is held, recovery after a kill, the memory ceiling);
proved to discriminate by splicing out the join and the ceiling on each tier.

