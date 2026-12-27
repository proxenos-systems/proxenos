# owed/release-readiness/t6/08 — After Windows' VM service restarts, a running VM cannot be stopped, and a restarted helper reports it gone
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE**: before 1.0 (operator ruling rr-operator-vm-stop-by-id-1; before it, rr-t6-08-gate-1 asked for the measurement only).
> **Filed:** 2026-12-21 — the review of PR #989, finding 4; number assigned by the orchestrator

## The gap

Measured on a Windows box on 2026-12-23, with test VMs. When the Host Compute Service (`vmcompute`) restarts,
a running VM keeps running, but the handle from before is dead: both stop calls fail, each time. Closing the
last handle did not end the VM either, although its document asks for that. Ending it by its id did.

1. The helper rightly reported no stop (`crates/proxenos-hcs-helper/src/stop_policy.rs`), but every retry failed
   the same way: the row stayed ACTIVE and proxd's starts were degraded (`owed/release-readiness/t6/07`).
2. If the helper restarted then, it held no VM of that id and answered `Ok`, "already gone". proxd took that
   for the stop: it closed the row and released the harness image, while the VM still ran. Read from the code,
   not reproduced.

## Bounds

- A helper that restarted after `vmcompute` did refuses a VM without an owner, with an error that names
  `hcsdiag kill`. That VM runs until it ends or an administrator ends it.
- Not measured: a `vmcompute` that crashes, several VMs at once, and the installed helper: in the live runs the
  test's own process plays it.
- Whether the list can lack a running VM for a moment is not known. In two live runs, 331 lists each across an orderly
  restart with one VM all had it. A VM that the helper holds is gone only when two lists, 3 s apart, lack it; the 3 s
  are chosen, not measured. A helper that holds no handle believes one list.
- Between the last check and the open by the id, a create could take the same id. proxd draws a random one for each VM.
- A VM whose worker process was ended answers `0x80370110`, which counts as a stop (measured on 2026-12-23).

## Candidate fix

Built; the close line follows with its proof runs. When shutdown and terminate on the held handle both fail, or the
helper holds none, Windows' own list decides (rr-operator-vm-stop-by-id-1, rr-operator-vm-stop-by-id-2): our VM
is opened by its id and ended, another owner's is left alone with an error, "gone" is said only of one not listed.

Measured on the same box on 2026-12-26, after restarts by an administrator. The list kept the running VM, but without
its owner. The dead handle answers no fixed code: `0x800706b5` after one restart, `0x800706bf` after others. At
`8831ea75` (run `20261227-063509Z-23148-000000`, one test, passed; the record's own verdict is "violated", because its
suite waits for a red test): one `Restart-Service`, whose own answer was "stop failed", and a new `vmcompute` process
0.7 s later. The service's own log of that minute says "shut down successfully", then "started successfully".
A second helper refused the VM. The one that made it logged a failed shutdown, a failed terminate (both `0x800706bf`)
with "stopping the VM by its id", and 30 ms later its stop. That the terminate by the id ended the VM is an inference,
not a line of the log: right before that stop the VM had its worker process, right after it neither a worker process
nor an entry in the list.
