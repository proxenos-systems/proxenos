# owed/release-readiness/t6/08 — After Windows' VM service restarts, a running VM cannot be stopped, and a restarted helper reports it gone
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE**: before 1.0 (operator ruling rr-operator-vm-stop-by-id-1; before it, rr-t6-08-gate-1 asked for the measurement only).
> **Filed:** 2026-12-21 — the review of PR #989, finding 4; number assigned by the orchestrator
> **Fixed:** PR #1117 (2026-12-27) — shipped crates/proxenos-hcs-helper/src/stop_policy.rs::stop_uvm; deviation a helper that restarted after Windows' VM service leaves our VM alone with an error that names `hcsdiag kill`, a helper that holds no handle says gone after one list without the VM, the 3 s before the second list are chosen and that wait was not run live, and not measured are a crash of the service, several VMs at once and the installed helper; pin proxenos-hcs-helper::a_vm_without_a_handle_that_answers_is_stopped_by_its_id; run 20261227-195859Z-53588-000000 MET 0/1; applies when a VM of a sandbox is stopped on Windows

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
  `hcsdiag kill`. That VM runs until it ends or an administrator ends it. If an active row names it, proxd's starts
  stay degraded until then (`owed/release-readiness/t6/07`). A VM without a row is `owed/release-readiness/t6/06`, open.
- Not measured: a `vmcompute` that crashes, several VMs at once, and the installed helper: in the live runs the
  test's own process plays it.
- Whether the list can lack a running VM for a moment is not known. In two live runs, 331 lists each across an orderly
  restart with one VM all had it. A VM that the helper holds is gone only when two lists, 3 s apart, lack it; the 3 s
  are chosen, not measured. A helper that holds no handle believes one list.
- Between the last check and the open by the id, a create could take the same id. proxd draws a random one for each VM.
- The operator accepted these limits with the closing (rr-operator-t6-08-close-1), except two that the question did not
  name: the degraded starts and the same id.
- A VM whose worker process was ended answers `0x80370110`, which counts as a stop (measured on 2026-12-23).

## Candidate fix

Built in #1117. When shutdown and terminate on the held handle both fail, or the helper holds none, Windows' own list decides (rr-operator-vm-stop-by-id-1, rr-operator-vm-stop-by-id-2, rr-operator-vm-stop-two-lists-1): our VM is opened by its id and ended, and so is one listed without an owner if this helper holds it. One without an owner that it does not hold, and another owner's, are left alone with an error. When another stop ended the held VM first and its id is still listed, nothing is opened, with an error too: it may be a new VM. "Gone" is said only of a VM that is not listed; of one that the helper holds, only when two lists 3 s apart lack it.

**Live with real VMs,** on the same box on 2026-12-26, by an administrator, the helper in the test's own process. The first three runs had one restart of `vmcompute` each. Each run selected one test. The suite waits for a red one, so a pass reads VIOLATED 1/0 and a failure MET 0/1. The second list for a held VM came after these runs; none of them took that way.
- `20261227-050147Z-3028-000000` at `509723b9`, MET 0/1, failed as an instrument: the file that tells the test of the restart never came. The list kept the running VM, but without its owner. So the rule took in a held VM without one.
- `20261227-055054Z-25140-000000` at `1be39773`, MET 0/1, failed: the dead handle answered `0x800706bf`; after the restart measured on 2026-12-23 it was `0x800706b5`. So the codes decide nothing any more.
- `20261227-063509Z-23148-000000` at `8831ea75`, VIOLATED 1/0, passed. A second helper refused the VM. The one that made it logged that both calls failed, "stopping the VM by its id", and 30 ms later its stop. That the terminate by the id ended the VM is an inference: right before that stop the VM had its worker process, right after it neither that nor an entry in the list. `Restart-Service` itself had answered "stop failed"; the service's own log says "shut down successfully", then "started successfully".
- Without a restart, at `1be39773`: a new helper stops our VM and no other, passed, `20261227-055020Z-26676-000000` VIOLATED 1/0. With "gone" said without the list it failed and the VM ran on, `20261227-055028Z-18988-000000` MET 0/1; with other owners' VMs ended it failed, `20261227-055046Z-23320-000000` MET 0/1.

**The rule, taken out piece by piece,** on 2026-12-27 on a Mac at main `5b6182a46a17d639a8d34e0d330df78ce967035e`, suite `discriminate-package`: each splice MET 0/1 with the panic predicted before the first run, each test's control passed, VIOLATED 1/0. An uncited trial at `27c7373f` came first, all as predicted; after it only the check of the last splice's panic was made stricter.
- `a_vm_without_a_handle_that_answers_is_stopped_by_its_id` (control `20261227-195842Z-39488-000000`): a dead handle ends the stop with an error, as before #1117 `20261227-195859Z-53588-000000`; only the two codes seen after a restart lead to the list `20261227-195901Z-54519-000000`; without a handle "gone" is said unasked, as before #1117 `20261227-195902Z-55439-000000`; a list that fails counts as "not listed" `20261227-195903Z-56334-000000`; a held VM without an owner is refused `20261227-195905Z-57244-000000`; one that is not held is ended `20261227-195906Z-57960-000000`; another owner's VM is ended `20261227-195908Z-58597-000000`.
- `a_late_stop_by_id_opens_no_new_vm_of_the_same_id` (control `20261227-195851Z-47554-000000`): a late stop ends the new VM `20261227-195909Z-59254-000000`.
- `a_held_vm_that_only_one_list_lacks_is_not_gone` (control `20261227-195852Z-48761-000000`): one list is enough `20261227-195910Z-59901-000000`; a second list that fails counts as "not listed" `20261227-195912Z-60495-000000`.
- `an_id_is_ours_only_with_our_whole_owner` (control `20261227-195853Z-49733-000000`): an owner that begins with ours is ours `20261227-195913Z-61137-000000`; no owner is ours `20261227-195914Z-61776-000000`; of an id listed twice our entry wins when it comes last `20261227-195916Z-62585-000000`.
- `a_list_that_cannot_be_read_is_an_error` (control `20261227-195859Z-53052-000000`): such a list counts as empty `20261227-195917Z-63251-000000`.
