# owed/release-readiness/t11/02 — Firecracker's reconcile checks a survivor's identity, then signals its group, in two steps
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** after 1.0: At a daemon start on Linux, a PID that wraps inside a few synchronous
> instructions could get an unrelated process group killed; the item's own trigger is a jailer or
> density work (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-25 — the rr-t11-01 builder (owed/release-readiness/t11/01's fix), operator design ruling `owed-t11-01-1` (2026-10-25: reconcile's window stays its own item)

## The gap

This is the half of
[`owed/release-readiness/t11/01`](01-firecracker-destroy-check-then-kill.md)
that its pidfd fix cannot close. `destroy` now signals and observes the VMM
through a pidfd taken at spawn. `reconcile_at_startup` has no such
descriptor: no child handle or pidfd survives a daemon restart.

For each surviving `native_linux_vm` row, reconcile parses the persisted
`fc_<pid>_<starttime>` handle and calls `killpg_if_identity_matches`
(`crates/proxenos-sandbox/src/backend/firecracker.rs`). That makes two
separate calls:
- it checks the identity: `/proc/<pid>/stat` field 22 equals the recorded
  start time;
- it signals the process group with `killpg_sigkill`.

A survivor that exits between the two, and is reaped by its new parent
(init, or a subreaper, since proxd is gone), frees its PID. A process that
then reuses that PID as a process-group leader would receive the SIGKILL,
along with its whole group.

The window is a few synchronous instructions with no `await` between the
calls, and it needs the PID space to wrap inside it, so the severity is
low. It is the same window `destroy` had before t11/01.

A restart of the machine needs no such race. The start time counts from the
machine's boot, and neither a row nor a record says which boot that was. One left
from before the restart could match another process that leads a group and has the
same PID and the same start time, to a hundredth of a second. That whole group
would get the SIGKILL. Read from the code, not seen.

## Bounds

- The identity check runs only once per surviving row, at daemon start.
- A mismatch, a dead PID or an unparseable handle goes straight to orphan,
  with no signal.
- An unreadable `/proc/<pid>/stat` also gets no signal, and the row is
  orphaned while the VMM may still be running. This is the fail-safe direction
  for the signal, since no process is wrongly killed, but not for the VMM.
  Until #1076 (2026-12-24) reconcile folded the read error into "no match" and
  forgot the VMM (found by #762's review). Since then the VMM's folder and its
  record stay, with a warning, and the next start looks again.
- byzantion/phase-8 ledger 8 and `invariants.md` §Sandboxing ("The
  Firecracker backend's reconcile is identity-checked scoped kill, then
  orphan") describe the check and the signal as one guarantee. They are two
  steps.

## Candidate fixes

- **`cgroup.kill` on the per-VM scope.** This is option (B) of the
  `owed-t11-01-1` ruling, recorded there as the follow-on. Where the
  survivor's per-VM cgroup still exists, write its `cgroup.kill`. This is
  identity-safe when the cgroup path is checked the way the native-Linux
  reconcile checks it (`reconcile_kill_target`: a path component equals
  the sandbox id).
  - Placement degrades before systemd is asked on hosts with no session
    bus, so this cannot be the only path. Without the cgroup, today's
    check-then-signal stays, and its residual window is stated.
  - Trigger (ledger 8: "revisit at density alongside the jailer trigger"):
    take this together with a jailer, or whenever this window is judged
    worth closing.
- **The boot's id with the handle.** Keep `/proc/sys/kernel/random/boot_id`
  beside the PID and the start time, in the row and in the record, and signal
  nothing that another boot left. This is for the restarted machine, which
  `cgroup.kill` does not cover: the VM's cgroup is gone then, and the fallback
  still checks and signals. The handle's form stands in `invariants.md`, so a
  change to it needs the operator's words.
- **A jailer** (ledger 9's density or security-review trigger) changes the
  VMM into more than one process. `destroy`'s pidfd signals one process,
  not the group, so a jailer is also the trigger to revisit `destroy`'s
  kill. The live `live_boot_handshake_exec_and_mac_stack` asserts that the
  VMM's process group is the VMM alone, and fails first.
