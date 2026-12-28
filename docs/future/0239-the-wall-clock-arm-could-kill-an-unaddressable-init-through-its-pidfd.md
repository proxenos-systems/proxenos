# future/0239 — The wall-clock arm could kill an unaddressable init through its held pidfd

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), and with it its
> wall-clock arm and the case that no cgroup proves the process. The text below is as it was
> filed.
> **Kind:** deferred-refinement
> **Blocking:** Nothing. It was filed from PR #607 (release-readiness T7a) on the operator's
> ruling of 2026-10-12, "Use a) for the orphan case": the native-Linux wall-clock arm keeps
> recording nothing on an Unaddressable target and retries with a WARN, and the pidfd kill is
> deferred here. The coordinator schedules it. Arm 2, `destroy()`'s own Unaddressable case,
> is pre-existing on main.
> **Owner:** founder

## The case

A native-Linux wall-clock attempt is **Unaddressable** when `stop_container`
can signal nothing. `Container::load` fails because the libcontainer state is
gone, and `reconcile_kill_target` refuses the pid's cgroup because it is not
provably this sandbox's, so the pid "may be recycled"
(`crates/proxenos-sandbox/src/backend/native_linux.rs`, `stop_container`'s
`KillTarget::Unprovable` arm). As built at #607, the arm records nothing,
keeps the pidfd watch and retries after the backoff with a WARN
(future/0118's as-built). A sandbox past its wall clock in this shape stays
running until something else stops it.

## Arm 1: kill through the supervisor's pidfd

The supervisor holds positive identity that `destroy()` lacks:

- **(c) The pidfd is held and valid.** `supervisor_task::run` owns the
  `AsyncFd` wrapping the init's pidfd (`supervisor_task.rs`,
  `AsyncFd::register(pidfd)`; `AsyncFd::new` until #807 moved to tokio
  1.53.3's unsafe constructor, 2026-11-04, ownership unchanged) for the whole
  loop, and drops it only when the task
  returns. An Unaddressable attempt is Unconfirmed, so the loop continues
  and the pidfd stays held. A pidfd names the process itself, not a reusable
  pid number. Until it reads ready the init has not exited, so its pid cannot
  have been recycled. In the supervisor's context the Unprovable refusal is
  therefore a false refusal.
- **(b) The call is already reachable.** The workspace pins `rustix = "1"`
  with `process` (root `Cargo.toml`), resolved to rustix 1.1.6. That version
  exports `pidfd_send_signal<Fd: AsFd>(pidfd, sig)` (`src/process/pidfd.rs`,
  under `#[cfg(target_os = "linux")]`), and the crate already imports
  `rustix::process::{Pid, PidfdFlags, pidfd_open}`. No new dependency is
  needed, and no `unsafe`.
- **(a) Killing the init kills the sandbox.** The container gets its own PID
  namespace (`oci_spec.rs`, `build_linux`'s namespace list: `Pid`, `Mount`,
  `Uts`, `Ipc`, `Cgroup`, `User`, plus `Network` when isolated).
  pid_namespaces(7): "If the "init" process of a PID namespace terminates,
  the kernel terminates all of the processes in the namespace via a SIGKILL
  signal"; SIGKILL "[is] forcibly delivered when sent from an ancestor PID
  namespace".

The shape: on an Unaddressable attempt, `pidfd_send_signal(async_fd.get_ref(),
SIGKILL)`, then observe the death through the same pidfd. The exit then
records `WallClockExceeded` on the ordinary path, since the attempt issued a
signal.

**Measure first (ASSUMED today):** that the rootless daemon may signal the
container's init from the parent user namespace. The daemon owns that user
namespace, and libcontainer's own `kill(.., all)` already signals from the
same place, but the pidfd path itself has not been run. Measure it on odin
(rootless) before any code.

**The normative question (the operator's call):** CLAUDE.md and
invariants.md say kills are "ALWAYS cgroup-scoped AND the cgroup is
identity-checked — never a raw `kill(pid)`". A pidfd SIGKILL is
exact-identity (the pidfd is the identity check, and stronger than a cgroup
path match), and it is namespace-wide through the init's death. But it is
not cgroup-scoped. Either the rule is read as satisfied, which needs a ruling
recorded beside it, or the rule is amended to admit "or through a held pidfd
of the namespace init".

## Arm 2: `destroy()`'s own Unaddressable case (pre-existing on main)

`destroy()` reads the same Unprovable evidence and records `Orphaned`
(`classify_destroy` → `DestroyOutcome::Unaddressable`). It releases the host
state, and the supervisor's later observation is silent because destroy owns
the row. But nothing killed the init, so a live init in this shape is left
running. Teardown does not abort the supervisor, so it keeps holding the
pidfd, but every observation it can make is now silent: its pidfd arm runs
only once the init exits, and then finds `destroy_owns_cleanup` set. The
watch ends when its next wall-clock deadline (the original or a retry) finds
`destroy_owns_cleanup` set, and the task returns and drops the pidfd. From
then on the init is unwatched. That is unchanged from main `70f60f97`.
`destroy()` holds no pidfd. A fix would either hand the stop to the
supervisor (which holds one), or keep a pidfd in `ActiveSandbox` for
`destroy()` to use, under the same normative question as Arm 1.
