# owed/release-readiness/t11/12 — the pending-handshake map list and the future/0155 rollback order are repeated per tier
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0: no copy is wrong today; a pending map added later and missed in one copy
> would bring back t11/09's shape on that tier (rr-889-review1-1).
> **Filed:** 2026-11-29 — PR #889's first review (run 46231038010, findings at firecracker.rs:1539, fc_supervisor_task.rs:339 and firecracker.rs:1489); ruling rr-889-review1-1; number reserved by the orchestrator

## The gap

The control host keeps five pending-handshake maps per sandbox: the nonce
(`pending_nonces`), the credentials (`pending_credentials`), the SSH client
files (`pending_client_files`), and the agent and egress refusal-notice slots
(`pending_notices`, `pending_egress_notices`). Each backend's `create` arms
the maps its tier uses: firecracker.rs:975-1023 and native_macos_vm.rs:1042-1094
all five, native_linux.rs:690-712 and native_windows_vm.rs:880-891 the first
two. So the insert side repeats per tier too, and each remover lists the maps
it drops on its own:

- `FirecrackerBackend::forfeit_pending_handshake` (firecracker.rs:1542), five
  maps;
- `NativeMacOsVmBackend::forfeit_pending_handshake` (native_macos_vm.rs:1717),
  five maps;
- the Firecracker supervisor's walk-back (fc_supervisor_task.rs:339-357), five
  maps;
- the AVF supervisor's walk-back (vm_supervisor_task.rs:540-560), five maps;
- `NativeMacOsVmBackend::rollback_pre_start_registrations` (native_macos_vm.rs:696),
  five maps;
- `NativeLinuxBackend::forfeit_pending_handshake` (native_linux.rs:1177), two
  maps (the nonce and the credentials);
- `HostState::teardown` (native_linux.rs:198-199), two maps;
- `NativeWindowsVmBackend::forfeit_pending_handshake` (native_windows_vm.rs:1281),
  two maps;
- `NativeWindowsVmBackend::create`'s failure arms after `start_uvm`
  (native_windows_vm.rs:914-923) and after `insert_sandbox` (:974-983), two maps
  each;
- the HCS supervisor's walk-back (windows_uvm_supervisor_task.rs:224 and
  :240-243), two maps.

The two-map tiers are complete today: native Linux and HCS never fill the
other three maps, and name them only in `teardown_snapshot`.

The macOS helper's own doc (native_macos_vm.rs:1712-1716) still says four maps; it drops five, and the live pin's assert message at native_macos_vm.rs:5434 names four maps while it asserts all five.

The future/0155 rollback order (unregister egress, forfeit the handshake, then
the tier's close, then the caller's suffix while the entry survives) is
written out once per tier, in each `roll_back_failed_append`: firecracker.rs:1498,
native_macos_vm.rs:1767, native_linux.rs:1039 and native_windows_vm.rs:1244.
The closes and the suffix's last words differ per tier.

## What a missed copy brings back

A sixth pending map armed in a tier's `create` but missed in one of that
tier's removers would leave it armed there: a sandbox whose create
was reported failed could still be sent that delivery in its close's
observation window, which is t11/09's shape. A tier whose rollback drifted
from the order (the forfeit, or the egress unregister, after the close) would
reopen the same window. Firecracker's helper doc names the other five-map copies,
but nothing checks the copies against each other.

## Candidate fixes

- One list on the control host (a `ControlHost::forfeit_pending_handshake`,
  and a free function over the cloned maps for the supervisors, as
  `flush_harness_image_on` does), called by every remover, beside the
  per-tier inserts in `create`.
- A shared rollback order, or one pinned per tier against the same list. A
  change across tiers needs each tier's proof, HCS's on the Windows seat.
