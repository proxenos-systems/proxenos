# future/0195 — a recipe's `pids_max` is enforced only on the container tier; one fork bomb kills a VM guest

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The VM is still
> the containment boundary: a fork bomb in the guest stays in the guest. But
> every seeded and registered recipe declares `pids_max: 512`, and on the AVF
> and Firecracker tiers nothing applies it, so a declared limit is silently
> absent. With PID 1 not reaping (future/0192), one runaway process tree leaves
> the guest unable to fork until it is destroyed.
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
