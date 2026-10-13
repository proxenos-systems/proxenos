# future/0086 — a supervisor-owned native-Linux exit leaks the container state dir and its cgroup

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The cost is disk
> and an empty cgroup directory, per supervisor-observed exit, on the container
> tier only. Nothing incorrect is recorded and no sandbox stays reachable.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20), while checking the `ExitGate` invariant text against the code.
> **Owner:** founder
> **Resolved:** release-readiness/T7a (2026-10-12) — option 1: `handle_exited` deletes the
> libcontainer state and `container_root` under the gate once the init is observed dead; no
> reconcile sweep (option 2 not taken), so directories already on disk stay until removed by
> hand. See the close at the end.

## What happens

`supervisor_task::handle_exited` — the pidfd arm, i.e. an ORDINARY container
exit — runs `finalize_termination` and nothing else. It never calls
`Container::delete(true)` and never removes `container_root`.

Both siblings do:

- `handle_wall_clock` (same file) deletes the container and removes
  `container_root` before finalizing.
- `NativeLinuxBackend::destroy` deletes the container and removes both
  `bundle_path` and `container_root`.

So the ordinary exit path — by far the most common one — is the only one that
leaves libcontainer state on disk and the cgroup directory behind. Rootless
transient scopes self-GC; the libcontainer state dir does not, and in root mode
neither does the cgroupfs directory.

`reconcile_at_startup` orphans the ROWS at the next boot, but it does not sweep
`container_root` for rows already marked terminated, so the leak accumulates
across the daemon's lifetime and survives restarts.

## Why it was not fixed in the review round

The round's scope was making `invariants.md` describe the code, and the
invariant text said "the winner owns stop + host-state teardown". That sentence
was corrected to say what is actually true (the winner owns the ROW; the stop is
per-arm, with this arm and Firecracker's reap documented as the two
divergences). Making the supervisor DELETE state it did not create is a
behaviour change on the container teardown path with its own race surface
against `destroy()` — a separate, testable change, not a doc correction.

## What to decide

1. Whether `handle_exited` should delete the container + `container_root`,
   matching its two siblings. The `Container::load` failure mode is already
   handled non-fatally in `destroy`, so the shape exists to copy.
2. Or whether reconcile should grow a sweep for orphaned `container_root`
   directories whose rows are already terminated — which also cleans up state
   left by a crash between exit and delete, and is the only option that fixes
   the historical accumulation.

(2) subsumes (1) for durability; (1) is the cheaper stop-the-bleeding half.
Doing (1) alone leaves every directory already on disk.

## Close (release-readiness T7a, 2026-10-12)

Shipped option 1. `supervisor_task::handle_exited`, after the `ExitGate`
recheck, runs `remove_container_state_once_dead`: `Container::load` +
`delete(true)` + `remove_dir_all(container_root)` ONLY when
`pid_alive(init_pid) == Ok(false)` (ENOENT or a zombie). A live or unreadable
observation (the `AsyncFd::readable` error arm, a recycled pid) keeps the state
with one WARN, and a failed delete is a WARN; the row closes either way, so the
arm never stops what it did not see die.

Deviation: option 2 (a reconcile sweep of terminated rows' `container_root`)
was not taken (the kickoff's Warrant: a startup repair of stored shapes needs
the operator; the arbiter ruled option 1, listed for the operator's veto).
Directories left by earlier versions under `<state_dir>/sandbox-state/` stay
until removed by hand; the changelog fragment says so.

Pinned by `an_ordinary_exit_removes_container_state_once_the_init_is_dead`
(hermetic, both arms) and `an_ordinary_exit_leaves_no_container_state` (live
container on odin). Proved to discriminate on odin by hand splice: the removal
call dropped ⇒ both red; the liveness guard dropped ⇒ the live-init arm red.
