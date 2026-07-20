# future/0047 — Sandbox backend twin de-duplication (or a checked parity tripwire)

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Severity:** low
> **Resolved:** byzantion/7.1 (2026-07-13) — remedy 1, the transport-agnostic
> `control_host.rs` extraction behind the one `PeerAttribution` hook
> (≈ −670 LOC).
> **Blocking:** Not blocking; the 0.18.1 adversarial review's F3 — the three
> cfg-gated sandbox backends are 65–72% identical with only manual "verbatim
> twin" discipline. Two recorded remedies: extract the transport-agnostic
> control-channel host (phase-sized), or the text-level parity-tripwire test
> (patch-sized interim; design sketched in the note). Trigger: the next
> backend, or the next shared control-channel bug fix.
> **Note:** EXECUTED — remedy 1, at byzantion/7.1 (2026-07-13). The
> transport-agnostic control-channel host now lives in the always-compiled
> `crates/proxenos-sandbox/src/backend/control_host.rs`, parameterized over
> exactly ONE hook (`PeerAttribution` — the peer-kind word + the
> `PeerInfo → Option<SandboxId>` lookup, implemented by the three backends
> themselves). The VM-lifecycle axis needed NO parameterization — lifecycle
> never entered the catalogued functions. Remedy 2 (the text-level parity
> tripwire) is SUPERSEDED: with the twins' shared bodies single-sourced,
> there is nothing left for a text comparison to guard; the standing
> compile tripwire for the now-always-compiled shared code is the
> byzantion/7.3 hosted `windows` CI lane. Still per-backend by design:
> listener bind/accept loops + `Connection` construction (three genuinely
> different transports), `create`/`destroy`, the supervisor tasks, and
> Linux `reconcile_at_startup` (procfs + cgroup-scoped kills); the
> macOS/Windows reconcile bodies collapsed into the shared
> `orphan_active_rows`. Close detail in the phase-7 PRD's 7.1 close text.
> (Original Severity:) — (discharged).
> **Date:** 2026-07-12; executed 2026-07-13.
> **Related:** `invariants.md` "Windows native sandbox — HCS Linux-UVM
> backend" (the AVF-twin structure is normative there), ADR 0013 (the HCS
> backend as the structural twin of AVF), `docs/architecture/sandboxing.md`,
> `docs/prds/byzantion/phase-7-windows-seat.md` (7.1).

## The measurement

The three platform backends —
`crates/proxenos-sandbox/src/backend/native_linux.rs` (~2.0k lines),
`native_macos_vm.rs` (~2.1k), `native_windows_vm.rs` (~2.0k) — are 65–72%
identical by non-comment lines (linux↔macos 65%, linux↔windows 67%,
macos↔windows 72%, of the smaller file per pair). Eight functions exist in
all three (`accept_control_handshake`, `send_handshake_error`,
`send_credential_env`, `cleanup_active_exec`, `audit_exec_failed`,
`exec_in`, `attach_in`, `reconcile_at_startup`); several are byte-identical
and annotated "Verbatim from the AVF twin". The genuine platform delta in
the handshake is exactly one thing: peer attribution (SO_PEERCRED PID on
Linux vs CID on AVF vs hypervisor-stamped `VmId` GUID on HCS) plus the VM
lifecycle calls.

The liability: every fix to the shared control-channel logic is a
three-file synchronized edit with nothing catching a miss. The files are
cfg-gated per-OS (`backend/mod.rs`), so **no two backends ever compile
together** — an AST/compile-level parity check cannot see two twins on one
host; only a text-level check can.

## The two remedies (pick one when triggered)

1. **Extract the transport-agnostic control-channel host** parameterized
   over peer attribution + VM lifecycle (the function-level diff evidence
   says the seam is clean). The real fix, but a wide three-platform
   refactor needing devbox + Mjolnir validation — phase-sized.
2. **The parity tripwire** (patch-sized interim): an always-compiled test
   in `proxenos-sandbox` (e.g. `#[cfg(test)] mod twin_parity;` under
   `backend/`) that `include_str!`s the three sources, extracts designated
   functions by name (rustfmt guarantees the fn line and its closing brace
   share indentation — extraction is ~15 lines, not a parser), normalizes
   (drop full-line `//` comments, trim trailing whitespace, no intra-line
   collapsing), and asserts the designated-verbatim set is identical across
   the twins. Initial set: `cleanup_active_exec`, `audit_exec_failed`,
   `send_credential_env`, `send_handshake_error` (verified identical
   modulo one full-line comment as of 0.18.1). Panic loudly (file + fn) on
   zero or duplicate name matches so a rename can't silently drop
   coverage. Intentional divergence = remove the name from the const list
   with a comment saying why. Mirrors the repo's existing source-reading
   tripwires (`proto_audited_markers_match_registered_kinds`,
   `docs_cite_current_workspace_version`).

## Trigger

Before the next sandbox backend lands, or at the next bug fixed in the
shared control-channel/exec logic of any twin — whichever comes first.
