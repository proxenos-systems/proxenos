# owed/release-readiness/t13/52 — the HCS guest cannot hold the egress refusal notice

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: On a Windows (HCS) seat, an agent refused egress gets no reason file;
> it learns the reason only from a client that prints the CONNECT status phrase. Legibility only,
> on a tier that is source-only today (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), local review round 1's MAJOR; filed owed by the operator's ruling rr-refusal-legibility-12 ((B): no file on HCS in this PR, an owed item for parity); number claimed from proxenos-cf

## The gap

future/0214's egress refusal notice, `/run/proxenos/egress-refusal`, reaches a sandboxed agent on
the container tier (the read-only control-directory bind) and on AVF and Firecracker (control frame
tag 21, written by the entrypoint onto the guest's run-dir tmpfs). The HCS guest has nowhere to put
it:

- its rootdisk is mounted `ro` and bakes no `/run/proxenos` (`assets/windows-guest/Containerfile`
  makes only `/workspace /scratch /harness /proc /dev /sys` — the in-guest mount code never mkdirs);
- its kernel command line carries no run-dir tmpfs (`crates/proxenos-sandbox/src/backend/cmdline.rs`,
  the `WindowsVm` shape; the cmdline table asserts `!win.contains("/run/proxenos")`). HCS has no SSH
  agent door either, so it never needed the run dir.

So on HCS the backend registers an UNDELIVERABLE notice (`EgressNotice::undeliverable`): no tag-21
slot, nothing recorded, and every refusal's status line names its reason with no `why:` pointer
(`EgressNotice::delivers`). An agent on HCS learns the reason only from a client that prints the
phrase (npm, go, pip, `curl -v`); curl, git over HTTPS and cargo show it nothing.

## Bounds

- Legibility only: every refusal is decided exactly as on the other tiers.
- No false pointer: the status line never names a file the guest cannot hold.
- The HCS tier is mjolnir-only today. The HCS backend's choice of `undeliverable` has no
  CI-reachable create harness; the live mjolnir run proved "phrase present, no pointer" there: the
  test `live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file`
  (`crates/proxenos-sandbox/tests/integration/native_windows_vm.rs`, `bd26c9a6`), whose splice run
  `docs/prds/release-readiness/README.md` cites. (Corrected 2026-11-17 by the owed triage: this
  bullet said the run was still owed. The gap itself stands: `native_windows_vm.rs:900` still
  registers an undeliverable notice, and the Containerfile bakes no `/run/proxenos`.)

## The fix (the ruling's option A)

1. Bake an empty `/run/proxenos` into the Windows rootdisk (`assets/windows-guest/Containerfile`,
   beside the other mountpoints).
2. Emit the run-dir `proxenos.tmpfs.<i>=/run/proxenos:<GUEST_RUN_DIR_TMPFS_BYTES>` token on the
   `WindowsVm` command-line shape (about 37 of its 2047 characters), and update the cmdline table.
3. Rebuild the Windows guest image on mjolnir.
4. Wire the tag-21 slot on HCS as AVF and Firecracker do (insert pre-start, clear on every rollback
   and handshake forfeit, the supervisor context, the teardown snapshot) and register a slot notice
   instead of `undeliverable`.
5. A live mjolnir run: a refused CONNECT writes the file in the guest, and the pointer returns.
6. The invariants.md lines that name the tiers getting tag 21 and the HCS command line.
