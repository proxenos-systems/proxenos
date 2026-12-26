# proxenos-hcs

Windows Host Compute Service (HCS) + HvSocket binding for the native-Windows
sandbox backend — the Windows twin of `proxenos-avf`, the macOS AVF binding
(v1.0/phase-12 M12.2).

> Defining property: **this crate is the only place HCS / WinSock `AF_HYPERV`
> `unsafe` FFI lives** — the 4th allowed-`unsafe` crate, ratified in ADR 0013.
> Confining the FFI here keeps the Windows sandbox backend (M12.3) and the IPC
> layer `unsafe`-free; every `unsafe` block carries a `// SAFETY:` comment.

The Windows backend is a VMM-binding swap behind the frozen `SandboxRegistry`,
structurally mirroring the macOS AVF backend with HvSocket replacing vsock. This
crate delivers the safe surface that backend wraps.

## What lives here

Pure modules (compile on **every** platform, so their unit tests run in the
normal macOS/Linux gate):

- `error.rs` — `HcsError` (HRESULT + HCS result document).
- `service.rs` — `service_guid_for_port` (the Hyper-V VSOCK service-GUID template,
  `52000 -> 0000cb20-facb-11e6-bd58-64006a7986d3`) + the canonical-`Guid` <->
  Windows-`GUID`-fields byte-order conversion (the one endianness hazard,
  localized here per the `proxenos-types::Guid` doc).
- `document.rs` — `ComputeSystemDocument`, a typed SchemaVersion-2.1
  compute-system-document builder (HCS field names can't drift; `serde_json`
  auto-escapes the Windows backslash paths) + `scoped_dacl` for the **scoped**
  (never World) HvSocket service security descriptors.
- `token_rule.rs` — what a user's token has to look like, without admin rights,
  before it is used.

FFI modules (`cfg(target_os = "windows")`; compile to nothing off Windows):

- `compute_system.rs` — `ComputeSystem`: the HCS lifecycle (`create` / `start` /
  `shutdown` / `close`) with ported async-operation handling, and adding a shared
  folder to a running VM with a user's token. The `id` GUID passed
  to `create` is the HvSocket `VmId`.
- `hvsocket.rs` — `HvSocketListener` / `OwnedHvSocket`: host accept over
  `socket(AF_HYPERV, SOCK_STREAM, HV_PROTOCOL_RAW)` bound to `SOCKADDR_HV`.
  `accept()` yields an `OwnedSocket` + the connecting UVM's hypervisor-stamped
  `VmId` (read via `getpeername`), handed cleanly to
  `proxenos_ipc::Connection::from_owned_hvsocket`.
- `user_token.rs` — `UserToken`: the token of a connected process, without admin
  rights and at medium level at most, and opening a folder or a file with it.

The crate does **not** depend on `proxenos-ipc` (no cycle);
`std::os::windows::io::OwnedSocket` is the shared currency.

## Testing

The pure unit/property tests run in the normal gate on any platform. The live
binding smoke test (boot a UVM, accept an HvSocket connection, shut down) is
`cfg(windows)`, opt-in (`PROXENOS_RUN_WINDOWS_HCS_TESTS=1`), needs an elevated
token + staged kernel/initramfs, and is serialized in the `serial-sandboxes`
nextest group. See `tests/` and `tools/fleet/README.md` (the Mjolnir loop).
