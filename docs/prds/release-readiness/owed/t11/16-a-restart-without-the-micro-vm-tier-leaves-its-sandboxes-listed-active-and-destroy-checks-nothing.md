# owed/release-readiness/t11/16 — A restart without the micro-VM tier leaves its sandboxes listed active, and destroy reports success without checking

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-24).
> **Filed:** 2026-12-24 — a reading of the Firecracker backend, corrected by the arbiter
> **Fixed:** PR #1076 (2026-12-24) — shipped crates/proxenos-daemon/src/main.rs::reconcile_at_startup; deviation a start that fails before the pass, for example while it unpacks a guest image, ends no micro-VM (since 2026-12-26 the micro-VMs' own image is unpacked after the pass); pin proxenos-daemon::a_start_without_the_vm_tier_ends_the_vms_of_the_run_before; run 20261225-070426Z-4097002-000000 MET 0/1; applies when proxd runs on Linux

## The gap

Read from the code: on Linux, proxd ends no micro-VM when it stops. The next start's
`FirecrackerBackend::reconcile_at_startup` kills a survivor and closes its row, but
`crates/proxenos-daemon/src/main.rs` runs that pass only when the tier is offered. When one of the five startup checks
fails (`tier_decision`), proxd logs a warning and goes on. Then no survivor is looked for, the rows stay ACTIVE with
no supervisor and so no time limit, and `destroy` of such a row returns `Ok(())` and does nothing
(`registry_impl.rs`).

`invariants.md` says "The VMM is reaped, never leaked", on every exit path, a daemon restart included. An ordinary VM
keeps to it only because its guest ends itself (Bounds).

Texts that say the opposite, corrected by the fix's PR and not before it (why they are wrong: Bounds):
- Normative or closed, so in the operator's words: `invariants.md` (its bullets on reconcile and on "never leaked"),
  `CLAUDE.md`'s line on `reconcile_at_startup`, ADR 0023, and two byzantion PRDs: phase-8 (decision 8, rule 7,
  deviation 3 and arm (d) of 8.5) and phase-9 (its note on aborted runs).

## Bounds

- Measured 2026-12-24 at main `e23d3aac`, Firecracker 1.19.0: an idle guest's VM ended itself about a second after
  proxd, after a kill and after a clean stop (6 of 6), and its row stayed open. A VM whose guest was stuck in a write
  to a terminal did not: it still ran after 60 s (3 of 3). The comment on `control_loop` in the guest's entrypoint
  names that wait: the loop stalls when a program stops reading a full terminal.
- Only read, not run: a restart without the tier, `destroy`'s `Ok` there, a busy guest, a hang in a guest's last sync.
- A survivor has lost the sockets that the old proxd served: network, inference, SSH agent, shared folders, control.
  It keeps its own harness image. The next start that offers the tier kills it and closes the row.
- Only a writable bind over proxd's state folder or a folder of its programs lets a sandbox make a startup check fail;
  create warns if it knows the folder. Any sandboxed program can help to cause the stuck guest by not reading its terminal.
- Cited as proof that a VM survives, wrongly: in spike S5 no guest was running, and the reason `daemon_restart`, on
  which `live_fc_daemon_restart_reconciles_orphan` rests, is written for every row. What D9 in the release-readiness
  PRD left unmeasured is now measured for an idle guest.

## Candidate fix

- Run the reconcile before the tier decision. It reads the rows and `/proc`, signals the group, removes the folder and
  asks systemd to stop slices; it runs no Firecracker binary and needs neither `/dev/kvm` nor a pidfd.
- Let `destroy` without the tier return an error while the row is ACTIVE. Built so in `registry_impl.rs`:
  `a_destroy_without_the_vm_tier_errs_on_an_active_row_only`, run 20261225-070104Z-4062711-000000 MET 0/1.
- Pins: a start with an ACTIVE `native_linux_vm` row and no tier kills a live process and closes the row; a `destroy`
  without the tier does not return `Ok` on an ACTIVE row. The live test shows survival by the VMM's identity, not by
  the reason.
- Correct the texts named in The gap, and the comments and guides that say the same: `firecracker.rs`,
  `fc_supervisor_task.rs` and `control_host.rs`, the live tests (above all the one that takes the reason as proof),
  `self-hosted-ci-runner.md`, the run script in `tools/m96`. Records stay: `M8.5.jsonl`, transcripts, ADR 0023's evidence.

Related: `owed/release-readiness/t11/02`, `owed/release-readiness/t11/08` (the same end on the container tier),
`future/0238`.
