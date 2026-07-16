# PRD: byzantion/phase-7 — The Windows seat (Windows parity: the 0047 extraction, DPAPI custody, mesh on Windows, the live fleet seat)

> **Status: CLOSED** at `0.19.0` (2026-07-16) — all four milestones landed on
> `feat/byzantion-7-windows-seat`; the m74 capstone `results/M7.4.jsonl` is
> PASS on every gating criterion, zero deferrals (Mjolnir a permanent fleet
> member, epoch 14, both inference directions). Scope operator-ratified
> 2026-07-13 (the parallel-kickoff planning session on main @ `0.18.1`:
> phase-7 = the Windows seat, billing shifts to phase-8, the `future/0047`
> extraction is milestone 1). Close texts in each milestone section.
> Four milestones on `feat/byzantion-7-windows-seat`, the executable-spec
> pattern (each milestone section IS the spec the implementation session
> executes; the phase-4/5/6 precedent).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> `future/0036` (the DPAPI custody deferral this phase discharges — BOTH
> halves: the keyring feature AND the mesh-keyfile ACL arm its keyfile.rs
> comment rides on), `future/0047` (the backend-twin catalogue + the
> extraction seam 7.1 executes; remedy 2's tripwire is superseded),
> `future/0048` (does NOT ride — refuted below, ledger entry 7),
> [ADR 0013](../../decisions/0013-windows-native-hcs-uvm-backend.md) (the HCS
> Linux-UVM backend — the substrate this phase completes the seat story for),
> the v1.0/phase-12 PRD's M12.5b as-built (the privilege split whose
> credential half this phase lands), `invariants.md` "Windows native sandbox"
> + "Credentials" + "Mesh coordinator & device identity" (the rules every
> milestone must leave intact), `crates/proxenos-mesh/src/keyfile.rs` (the
> custody surface — the `cfg(not(unix))` silent `Ok(())`),
> `crates/proxenos-sandbox/src/backend/` (`native_{linux,macos_vm,windows_vm}.rs`
> + the already-extracted `control_channel.rs`/`gate.rs` — the 7.1 precedent),
> `tools/fleet/win-pwsh` + its README (the Mjolnir orchestration idioms; the
> runbook section below carries the load-bearing traps).
> **Sequencing:** byzantion/7.1 (the extraction) leads — ratified as milestone
> 1; it rewrites the backend files every later Windows validation exercises,
> so it pays the three-platform validation cost exactly once. 7.2 and 7.3 are
> mutually independent and follow (Mjolnir is ONE box — they serialize
> operationally); 7.4 is the capstone (depends on all) and its close IS the
> phase close.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.19.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds **STAY
> 51** — this phase adds ZERO kinds, ZERO IPC tags, ZERO proto/migration
> change, ZERO new grants, and ZERO new deps (one cargo feature flips on an
> existing dep; `windows-sys` is already in-tree). `cargo clean` before the
> bump rebuild.

## Phase summary

Standing commitments this phase inherits:

1. **The fleet is macOS/Linux-only and every byzantion phase said so
   honestly** — phases 1–6 each carried "Windows seats (`future/0036`)" as a
   named non-goal. This phase is that trigger firing: the deferral is
   discharged, not re-deferred.
2. **The Windows daemon substrate already exists** (v1.0/phase-12, `0.12.0`):
   proxd runs per-user on Windows, drives HCS Linux-UVMs behind the frozen
   `SandboxRegistry`, holds the M12.5b privilege split (the narrow
   LocalSystem `proxenos-hcs-helper`; the daemon NEVER elevated for HCS), and
   recorded the brokered LM Studio flagship on Mjolnir. What phase-12
   deliberately did NOT land: credential custody (the daemon boots under
   `PROXENOS_SKIP_BACKEND_DOCTOR`) and any mesh work.
3. **The mesh is feature-gated, NOT platform-gated.** There is no
   `cfg(windows)` wall in the mesh crates and no Windows-specific iroh code;
   iroh 1.0.1 is cross-platform. Exploration confirms nothing in
   `proxenos-mesh`/`proxenos-agora`/`proxenos-ipc[mesh]` production code fails
   to *compile* on Windows — the real gaps are two behavioral no-ops (the
   keyfile permission check, agora's SIGHUP reload) plus
   never-compiled-there risk.
4. **Mjolnir is the Windows source of truth** (the native-Windows fleet box;
   re-keyed and reachable again 2026-07-13). One box: Windows validation is a
   serial bottleneck by construction.

The phase brings Windows to seat parity in four moves: **(7.1)** extract the
transport-agnostic control-channel host from the three sandbox-backend twins
(`future/0047` remedy 1 — the refactor needs Mjolnir validation anyway, so it
rides the phase that pays three-platform validation once); **(7.2)** land the
credential half of `future/0036` (keyring `windows-native`, the backend
doctor real on Windows, per-user custody verified); **(7.3)** compile, fix,
and gate the mesh on Windows — including the mesh-keyfile custody arm (the
other 0036 half) and a minimal hosted Windows CI lane; **(7.4)** Mjolnir
joins the real fleet by phone ceremony and the flagship records mesh
inference in BOTH directions involving the Windows seat.

## Goals

1. **The control-channel host extraction** (byzantion/7.1, executes
   `future/0047` remedy 1): the 8 catalogued twin functions single-sourced in
   an always-compiled `backend/control_host.rs`, parameterized over exactly
   ONE hook (peer attribution — PID / CID / VmId GUID); behavior-preserving,
   no wire change, net ≈ −850 LOC; validated on all three platforms.
2. **Credential custody on Windows** (byzantion/7.2, `future/0036` half a):
   keyring's `windows-native` feature on; the startup backend doctor passes
   against the real Credential Manager on Mjolnir; the Windows daemon e2e
   drops `PROXENOS_SKIP_BACKEND_DOCTOR`; per-user scope verified (another
   user AND SYSTEM cannot read an enrolled credential) and recorded.
3. **Mesh on Windows** (byzantion/7.3): `--features mesh` check/clippy/test
   green on Mjolnir for the four mesh-lane crates; the mesh-keyfile custody
   Windows arm (`future/0036` half b — the `keyfile.rs:176` silent `Ok(())`
   becomes an owner-scoped-ACL refusal, creation sets an owner-only DACL);
   a minimal hosted `windows` CI job (check/clippy — the standing cfg
   tripwire for the now-always-compiled shared code).
4. **The live seat** (byzantion/7.4, the m74 capstone): Mjolnir enters the
   fleet by a phone-signed ceremony (epoch +1 against the post-m65 baseline)
   under `Production` + the durable M1.5 SE root; presence + a2a validated
   both directions; mesh inference over `proxenos/inference/1` recorded BOTH
   directions (Windows consuming AND Windows serving); evidence
   `results/M7.4.jsonl`.

## Non-goals (each with its recorded trigger)

- **Lemonade adapter (`future/0031`)** — LM Studio is the proven Windows
  backend (the M12.6b flagship); Lemonade stays stopgap-and-wait. Trigger:
  upstream's reasoning-preservation resolution (issue #1370 / PR #1423) plus
  a consumer.
- **M12.7 Lemonade/LM-Studio Windows hardening** (phase-12 criterion 8) —
  not this phase unless a 7.4 finding makes a fix trivially small. Trigger:
  the production-Windows release-checklist pass.
- **A Windows control-plane app** — the standing non-goal (the phase-6 PRD
  recorded it: the Windows seat story is the daemon's). Trigger: post-1.0
  Windows operator demand.
- **VHDX rootdisk + host-visible shares (`future/0037`)** — the fat
  initramfs stands. Trigger: production fleet density / a read-only-root
  posture (unchanged).
- **The `future/0032` spectrum** (silos, the named-pipe attribution build,
  token/Entra identity, VBS/VSM trustlet custody) — demand-driven,
  unchanged. Note 0032's VBS custody is the recorded tier ABOVE this phase's
  custody work, not an alternative to it.
- **Windows release artifact/signing** — the release-engineering checklist
  owns it (this phase produces no shipped Windows artifact).
- **Standalone agora coordinator on Windows** — its SIGHUP snapshot-reload
  is a no-op on Windows (`proxenos-agora/src/lib.rs:185–195`); the Windows
  seat CONSUMES coordinators, and the embedded coordinator
  (`serve_coordinator`) is config-driven and unaffected. Trigger: a fleet
  topology requiring a Windows standing coordinator.
- **`future/0048` (daemon main.rs / supervisor.rs decomposition)** — does
  not ride (ledger entry 7): 7.1 changes no backend constructor/deps
  signatures and no public API, so main.rs's registry blocks are untouched.
  Trigger: 0048's own ("the first commit of whatever phase next grows either
  file") — if a 7.3 fix materially grows `supervisor.rs`, the test-module
  split applies then as a mechanical prep commit.
- **A hosted Windows TEST-execution CI lane** — the 7.3 lane is
  check/clippy only; Mjolnir stays the execution truth (live HCS is
  impossible in hosted CI). Trigger: the Windows seat becoming a supported
  public posture (release checklist).

## The resolved decisions ledger (operator sign-off at the PRD greenlight; scope ratified 2026-07-13)

The phase scope (Windows seat; billing → phase-8; extraction = milestone 1)
was operator-ratified at the 2026-07-13 kickoff. The entries below resolve
the remaining forks; the PRD greenlight is their sign-off. Recorded with
rationale so the implementation sessions never re-derive them.

**1 — Milestone recast: the 0036 keyfile half rides 7.3, not 7.2.** The
kickoff sketched "custody, both halves" as one milestone, but the keyfile
arm's only verification vehicle is a mesh-featured build on Mjolnir — which
is 7.3's opening act. 7.2 stays the keyring/doctor half alone (independently
verifiable on the default build). Alternative recorded: keeping both halves
in 7.2 would either block it on the mesh compile or ship the keyfile arm
unverified — both worse.

**2 — Keyfile Windows custody = an ACL posture check, NOT a DPAPI-wrap.**
The Windows arm of `check_permissions` refuses a key file whose DACL grants
any principal beyond owner/SYSTEM/Administrators (the Win32-OpenSSH user-key
posture — the direct analogue of the unix `mode & 0o077 != 0` refusal), and
`create` sets an explicit owner-only DACL on the tmp file (today it relies
on profile-dir inheritance). DPAPI-wrapping the file contents is DECLINED,
with trigger: it forks the on-disk format for zero cross-seat benefit (seat
keys never leave the box), diverges from the recorded no-at-rest-wrap
posture (the 2026-07-03 keyfile decision — parity beats asymmetric
strength), and the stronger custody tier is already recorded as
`future/0032` VBS/VSM. Trigger to revisit: a cross-platform at-rest-wrap
decision, or 0032 going live.

**3 — The Win32 ACL code lives in `proxenos-ipc` as a small safe-API
helper.** proxenos-mesh must stay `unsafe`-free; the ACL read/set calls are
unsafe Win32 FFI. `proxenos-ipc` is already an allowed-`unsafe` crate,
already home to the project's Windows security-descriptor code (the
`bind_pipe_scoped` named-pipe SDDL, M12.5b), and already a proxenos-mesh
dependency under the mesh feature — no fifth allowed-`unsafe` crate, no new
dep. Alternatives recorded: a safe-wrapper crates.io dep (a new dep for two
functions; provenance review for security-critical code); shelling to
`icacls` (locale-fragile parsing — the doctor's `sc query` precedent doesn't
extend to parsing ACL grants).

**4 — The hosted CI lane is check/clippy only.** A new sibling `windows` job
(`windows-latest`): `cargo clippy --workspace --exclude proxenos-prover
--all-targets -- -D warnings` (no system libz3 — the same exclusion Mjolnir
uses) plus the per-crate `--features mesh` clippy block mirroring the linux
job's. `--all-targets` compiles every test without running one; execution
truth stays Mjolnir. This is also the standing tripwire 7.1 needs: the
extracted `control_host.rs` becomes always-compiled on an OS the default
gate never sees.

**5 — The flagship gates BOTH directions.** "A seat" both consumes and
serves; recording only the consuming direction would leave the serving gate
(the five-clause envelope check, the ONE rewrite, the LM Studio adapter on
Windows) unproven and the parity claim dishonest. Both arms are gating
criteria in `results/M7.4.jsonl`; if one fails on an out-of-scope cause, the
close text names the descope discretely (never "both").

**6 — The ceremony is one member-add epoch (+1), phone-gated,
operator-driven.** The PRD stages the request (composer unchanged —
ceiling-only compose stays the app's; member churn stays the CLI/spike
composer per the phase-6 ledger); the implementation session STOPS and waits
for the operator at the ceremony step. Fleet membership is never touched
autonomously.

**7 — `future/0048` refuted as a rider** (see non-goals). 7.1's delegates
preserve every public signature; nothing in this phase needs main.rs or
supervisor.rs decomposed.

**Rider — kinds/tags/wire:** audit kinds STAY **51**; no new IPC oneof tag;
no `SandboxControlFrame` tag; no proto field; no migration; no new grant
kind. The extraction is wire-invisible (two parameterized strings — the
handshake error's peer-kind word and the hello-parse listener label — keep
their existing per-backend wire text byte-identical).

**Rider — deps:** ZERO new crates. keyring gains the `windows-native`
feature on the existing workspace declaration (`Cargo.toml`, keyring 3,
`default-features = false`); the transitive Windows tree lands in
`Cargo.lock` for the Windows target only. `windows-sys` is already in-tree
(proxenos-ipc/hcs).

**Rider — the sibling session:** a docs-only spike-PRD branch runs in
parallel (no `crates/` overlap; only this phase edits CLAUDE.md or bumps the
version; Mjolnir and Odin-burst scheduling per the kickoff coordination
rules).

## Architecture

```
                 Proxenos Root (phone, SE — the M1.5 root, Production)
                      │  ceremony v3: member-add mjolnir (epoch +1)
                      ▼
   fsn1 relay ─── signed snapshot (members ∪ {mjolnir}, fsn1-only ceiling)
        │                    distribution: fsn1 agora + embedded coordinators
        │
  ┌─────┴──────────────────────── the mesh (iroh, Production) ───────────────┐
  │                                                                          │
  │  mac (macOS seat)      odin (Linux seat)          MJOLNIR (Windows seat) │
  │  AVF sandboxes         youki sandboxes            HCS UVM sandboxes      │
  │  oMLX pools            LM Studio pools            LM Studio pools        │
  │       ▲                     ▲                          ▲                 │
  │       └── proxenos/inference/1 (envelope-gated, MeshInference) ──────────┤
  │            7.4 arm (a): mjolnir sandbox ──consumes──▶ unix seat pool     │
  │            7.4 arm (b): unix sandbox ──consumes──▶ mjolnir LM Studio     │
  └──────────────────────────────────────────────────────────────────────────┘

  On the Windows seat (unchanged phase-12 substrate + the mesh feature):
    proxd (per-user, --features mesh) ── named pipe ── proxenos-hcs-helper
      │ custody: Credential Manager (keyring windows-native)     (LocalSystem)
      │          <state_dir>/mesh/{transport,capability}.key (owner-only DACL)
      └── HvSocket 52000/52001/52002 per UVM (control/egress/inference)
```

## The Windows-parity contract (normative for the parity claim)

**Parity means the SAME posture, not a parallel one.** The Windows seat
gains no Windows-specific authority, no new audit kinds, no listener the
Unix seats don't have. The seat boundary stays the mesh ingress
(`Requestor::FleetPeer`, the five-clause serving gate); the host listener
gains nothing.

**The per-user thesis completes.** M12.5b landed the privilege half (the
daemon never SYSTEM/elevated; the narrow helper owns HCS). This phase lands
the credential half the thesis rests on: user-scoped custody — the
Credential Manager vault for broker secrets, owner-scoped-ACL key files for
mesh identity. SYSTEM custody or machine-scope secrets would re-open the
IMDSv1 trap the split exists to close.

**Custody equivalence, stated once:** unix `0600` + refuse-group/world ↔
Windows owner-only DACL + refuse any grant beyond owner/SYSTEM/
Administrators. Same functions, same refusal error (`InsecurePermissions`),
same never-logged/`Zeroizing` handling, same no-at-rest-wrap posture. The
Windows check cannot exclude SYSTEM/Administrators (they can take ownership
regardless — a file ACL is not a boundary against the OS TCB); the check's
job is the same as unix's: no OTHER USER can read the key.

**Honest evidence.** Every platform claim in this phase is recorded on
Mjolnir or named-deferred in the close text (the standing platform-milestone
rule). A green macOS gate proves nothing about Windows; the 7.3 CI lane
proves compile, Mjolnir proves behavior, m74 proves the fleet.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/7.1 — the control-channel host extraction (executes
`future/0047` remedy 1; behavior-preserving, wire-invisible).**

*What lands where:* `proxenos-sandbox` — new always-compiled
`backend/control_host.rs` (beside the extracted-precedent
`control_channel.rs`/`gate.rs`); `native_linux.rs` / `native_macos_vm.rs` /
`native_windows_vm.rs` shrink to transport + lifecycle + one-line delegates
(~2000 → ~1450 lines each; net ≈ −850 LOC); `backend/mod.rs` — the three
cfg'd `ReconcileReport` re-exports collapse to one. NO other crate changes;
registry/kernel API unchanged. `docs/future/0047` status updated at close
(extraction supersedes the tripwire).

*Resolved shapes (the executor refines into a step plan; shapes indicative,
semantics normative):*

- **The headline refinement over 0047's own text: the VM-lifecycle axis
  needs NO parameterization.** Lifecycle (youki / arcbox_vz /
  `HelperClient::shutdown_uvm`) lives entirely in
  `create()`/`destroy()`/the supervisor tasks — none of the 8 functions
  touch it. The seam needs exactly ONE hook: peer attribution.
- **Verdicts across the catalogued 8** (verified byte-identical-modulo-
  comments ×3 in planning): `send_handshake_error`, `send_credential_env`,
  `cleanup_active_exec`, `audit_exec_failed`, `exec_in`, `attach_in` — fully
  shared. `accept_control_handshake` — shared with the one hook (step 2 +
  the peer-kind word in the wire error string, parameterized to stay
  byte-identical on the wire). `reconcile_at_startup` — Linux STAYS (probes
  `/proc`, cgroup-scoped kills — genuinely platform logic); the
  macOS/Windows bodies collapse into a shared `orphan_active_rows` helper
  (two callers — the house threshold). Also moves (triplicated beyond the
  catalogued 8): `signal`, `has_live_control_channel`, the hello-parse
  middle (`read_bound_control_hello`, preserving the "this listener['s
  VM/UVM]" wire strings via a label parameter), and the
  `PendingCredentials`/`PendingCredentialEntry`/`ReconcileReport` types.
- **Stays per-backend:** listener bind + accept loops and `Connection`
  construction (`from_uds_server` / `from_owned_vsock_fd` /
  `from_owned_hvsocket` — three genuinely different transports and adoption
  idioms), `create`/`destroy`, the supervisor tasks, all lifecycle.
- **The shape:** a `ControlHost` struct-of-fields (audit, broker, the
  `pending_nonces` / `pending_credentials` / `live_control_channels` maps
  with their inner `Arc`s kept exactly as today — the supervisor tasks and
  `destroy()` hold clones; `next_exec_id`; a `backend_name` tracing label)
  plus ONE small hook trait:

  ```rust
  #[async_trait]
  pub(crate) trait PeerAttribution: Send + Sync {
      /// "pid" | "cid" | "vm_id" — interpolated into the existing
      /// handshake-error wire string, byte-identical per backend.
      fn peer_kind(&self) -> &'static str;
      async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId>;
  }
  ```

  async because the Windows impl reads an async `RwLock`
  (`vm_attribution`); three implementers exist, so the trait passes the
  no-premature-abstraction rule. Backends hold `control: ControlHost` and
  keep their public fns as delegates.
- **Normative guards carried verbatim:** deliver-then-expose (spawn →
  `CredentialEnv` → only then insert into `live_control_channels`) with its
  block comments; the nonce POP (a consuming side effect) BEFORE the
  attribution lookup — the trait keeps the lookup inside the shared fn so
  the order cannot drift; the parse → binding → length order in the hello
  read; `SandboxControlHello.nonce` never persisted.
- **Commit sequence** (each commit green on the macOS gate; commits 4–6
  additionally Odin-checked + Mjolnir-checked before the milestone closes):
  (1) test-first — the macOS non-live loopback handshake trio
  (accept / reject-nonce / reject-attribution; synthetic vehicle:
  `UnixStream::pair()` adopted via `from_owned_vsock_fd` to stamp a CID —
  proxenos-sandbox is an allowed-`unsafe` crate; mirrors the Windows
  TCP-loopback trick), closing the known macOS pin gap BEFORE anything
  moves; (2) the shared free fns (`send_handshake_error`,
  `read_bound_control_hello`); (3) the shared types; (4) the `ControlHost`
  state swap (mechanical, no logic moves); (5) the exec cluster
  (`exec_in`/`attach_in`/`signal`/`audit_exec_failed`/
  `cleanup_active_exec`/`has_live_control_channel`); (6) the handshake +
  `PeerAttribution` + the three impls + `send_credential_env`, plus shared
  transport-neutral tests pinning the Ready→CredentialEnv frame order;
  (7) `orphan_active_rows`.
- **Deferred cleanup, out of behavior-preserving scope:** the Windows
  backend's dead `attribution` field (held for deps symmetry) — touches
  `NativeWindowsVmBackendDeps` + daemon main.rs; record, don't ride.

*Test matrix:* the existing pins stay in place and unmodified — the Windows
loopback trio (now pinning the delegate + the real `vm_attribution` +
`PeerInfo.vm_id` stamping), Linux
`per_sandbox_listener_is_control_channel_only` (the full accept-loop +
SO_PEERCRED path), `tests/integration/attach_channel.rs`; NEW — the commit-1
macOS trio (runs on the everyday default gate) and the commit-6 shared
stub-attributor tests. Live proof before close: the opt-in e2e
create→handshake→exec suites on all three platforms (AVF recipe / Odin
devbox gate / Mjolnir HCS + daemon e2e), exercising deliver-then-expose
under a real guest.

*Milestone non-goals:* no listener/accept-loop unification (three
transports stay three); no attribution-type unification (the Windows
GUID map stays); no daemon wiring change; no 0048.

*Exit:* the default gate green on macOS every commit; Odin remote-gate +
Mjolnir `cargo check`/`clippy`/`test` green at close; all three live suites
recorded; kinds 51; the LOC delta recorded in the close text;
`docs/future/0047` updated.

*Close (recorded 2026-07-13; the seven extraction commits `0c5edab..93c9c6a`
plus three discovered-fix commits, on `feat/byzantion-7-windows-seat`):*
the catalogued functions (plus `signal`, `has_live_control_channel`, the
hello-parse middle, and the shared types) are single-sourced in the
always-compiled `backend/control_host.rs`; `PeerAttribution` is the one
hook, implemented by the three backends THEMSELVES (no newtypes — the
`SandboxSupervisor` delegates pass `self` as the attributor); the wire is
byte-identical (grep-verified: the five shared refusal strings
single-sourced; the peer-kind word and listener label parameterized).
As-builts beyond the resolved shapes: (a) `ControlHost` carries a
`backend_name` tracing label — the per-backend log prefixes became this
structured field, and two INTERNAL (never-wire) error strings unified;
(b) `has_live_control_channel` carries
`cfg_attr(target_os = "linux", allow(dead_code))` (Linux exposes no public
accessor) and `orphan_active_rows` is cfg'd to its two VM-backend callers —
both shapes exist because always-compiled shared code is dead-code-checked
per-OS; (c) the shared test suite pins pop-before-attribution, the exact
refusal wire string, and the Ready→CredentialEnv order against a REAL
broker — writing it surfaced that audit rows carrying `actor_sandbox`
FK-reference `sandboxes` (the fixture seeds a row). LOC actuals: the twins
1994/2084/2009 → 1459/1798/1540 (−1290 including +187 of new in-file macOS
trio); `control_host.rs` = 1228 (800 production + 428 shared tests);
`backend/` net −54 total lines while adding ≈ +615 lines of NEW test
coverage — the duplicated production logic shrank ≈ −670 (0047's ≈ −850
estimate assumed no hook/doc overhead). Validation: the macOS full gate per
commit; Odin fast at commits 4–6 + the FULL host-native gate at close
including the real-rootfs youki live suite (17/17 — `exec_in_echo_hello`,
`credential_injection_writes_env`; run at `530d5f1`, plus a fast re-gate
on the final tree — the two commits between are Windows-only-conditional
test shaping, unix-identical); Mjolnir per-crate check/clippy/test at
commits 4–6 + workspace-minus-prover green at close; live on all three
platforms — the macOS AVF round-trip (the real guest handshake logging
`control_host: control channel established backend="native_macos_vm"`) and
the macOS daemon live e2e 20/20; the Mjolnir HCS UVM round-trips 2/2
(create→handshake→exec on real Hyper-V UVMs); the Windows daemon e2e 3/3
with the real fat-initramfs embed — create/exec/destroy with data-planes,
the seeded recipe launch, AND the M12.6b brokered LM Studio flagship
re-run through the extracted host (a real `claude -p` in an HCS UVM →
daemon → `qwen/qwen3.5-9b`, 108 s). The remote checkpoints caught exactly the
macOS-invisible drift class they exist for (two Linux clippy items, fixed
in commits 5–6), and the first-ever Windows compile+run of two test
binaries unmasked three PRE-EXISTING platform gaps, each fixed in its own
named commit (kernel `handshake.rs` gains `#![cfg(unix)]`; the kernel
`recipe_launch` and recipes `launch`/`defaults` fixtures gain
platform-absolute host paths) — reinforcing the 7.3 CI-lane rationale.
Deferred as recorded: the Windows dead `attribution` field (its own
post-7.1 commit). Kinds stay 51; no IPC tag; no proto/migration; no new
dep; no version bump.

**byzantion/7.2 — credential custody on Windows (`future/0036` half a: the
keyring feature + the doctor + the per-user proof).**

*What lands where:* the workspace `Cargo.toml` — `"windows-native"` joins
the keyring feature list (the single declaration; `Cargo.lock` gains the
Windows transitive tree); `crates/proxenos-daemon/tests/integration/windows_daemon_e2e.rs`
— the spawn drops `PROXENOS_SKIP_BACKEND_DOCTOR`; a small per-user custody
probe script under `tools/fleet/` (PowerShell, ASCII-only per the win-pwsh
rule). NO change in `crates/proxenos-credentials` (`keyring::Entry` is
backend-agnostic; `map_keyring_err`'s `Other` arm already absorbs the
non-exhaustive error enum); the cross-platform hermetic spawn helpers
(`common/mod.rs`) KEEP the skip — they are deliberately store-independent.

*Resolved shapes:*

- **The DPAPI session-type constraint is load-bearing and must be settled
  first.** Key-based SSH logons cannot unlock the user's DPAPI master key
  (the recorded gh-CLI trap on Mjolnir) — Credential Manager reads/writes
  may fail in exactly the session type the dev loop uses. Step 1 is an
  empirical probe: run the doctor's put→get→delete in (a) the win-pwsh SSH
  session and (b) the interactive console session, and record which session
  types are DPAPI-capable. Every later 7.2/7.4 step names its required
  session type from that result. If SSH sessions cannot reach the vault,
  the e2e's doctor-enabled run + the 7.4 seat run execute from an
  interactive/console-launched daemon (the schtasks logon-task posture from
  M12.5b is exactly this) and the SSH limitation is recorded — a dev-loop
  constraint, not a custody defect.
- The backend doctor (`run_backend_doctor` — the startup put→get→delete
  probe) passes against the real Credential Manager on Mjolnir; the service
  segregation stands (prod `"proxenos"`, tests `"proxenos-test"`).
- **The per-user proof (0036 item 3):** enroll a probe credential as
  dustin; attempt reads as (i) a second local user and (ii) SYSTEM (a
  LocalSystem scheduled task or the SCM service context — the M12.5b
  E1-spike idiom); both must fail; recorded in the close text with the
  probe transcript. Scope note: this proves the VAULT boundary (per-user
  DPAPI), the strongest claim a file-less store makes.
- keyring persistence semantics (the wincred persist flag / vault scope)
  are verified empirically, not assumed; if `windows-native` turns out not
  to give per-user custody cleanly, the recorded 0036 fallback (a small
  `wincred` StorageBackend) fires — that outcome would grow this milestone,
  named honestly, not silently absorbed.

*Test matrix:* the default gate everywhere (the feature is
Windows-target-only — no macOS/Linux behavior change, lockfile diff
reviewed); Mjolnir — `cargo test -p proxenos-credentials` (the keyring
tests against the real vault under `proxenos-test`), the doctor-enabled
daemon boot, the opt-in `windows_daemon_e2e` doctor-enabled, the per-user
probe script.

*Milestone non-goals:* no `StorageBackend` code change (unless the
fallback fires — see above); no VBS/VSM custody (0032); no keyfile work
(7.3's); no WSL/secret-service change.

*Exit:* Mjolnir boots proxd with NO `PROXENOS_SKIP_BACKEND_DOCTOR` in a
DPAPI-capable session; the e2e is doctor-enabled; the per-user proof
recorded; `docs/future/0036` half-a text updated (full discharge recorded
at 7.3 when the keyfile half lands).

*Close (recorded 2026-07-13/14; the three code commits `324e22f..06131fd`
plus this close on `feat/byzantion-7-windows-seat`):* the credential-vault half of
`future/0036` is discharged. `keyring`'s `windows-native` feature is on the
single workspace declaration (the `Cargo.lock` delta was exactly two new
dependency EDGES on the keyring package — `byteorder`, `windows-sys 0.60.2`
— and ZERO new package entries; both were already locked in-tree); NO
`proxenos-credentials` code change was needed (keyring's non-exhaustive
error enum maps through the existing `map_keyring_err` arms — not even the
`Other` catch-all fired; the Windows vault failure surfaced as the already-
handled `NoStorageAccess`). The one daemon rider is the doctor's
failure-context string gaining the third store name (ASCII-only). The
`windows_daemon_e2e` spawn dropped `PROXENOS_SKIP_BACKEND_DOCTOR`; the
cross-platform hermetic `common/mod.rs` helpers KEPT theirs (store-
independent, `--backend memory`). A `tools/fleet/win-custody-probe.ps1`
probe (Add-Type P/Invoke over advapi32, the keyring wincred shape) is the
session-matrix + per-user-proof vehicle.

**The DPAPI session-type matrix (Mjolnir, 2026-07-13; every later 7.x
DPAPI step names its session type from this):**

| Session type | Vault op result |
|---|---|
| win-pwsh **SSH** (`session_id=0`, key logon) | **FAIL** — `CredWrite`/`CredRead` → Win32 1312 `ERROR_NO_SUCH_LOGON_SESSION` (the whole vault, reads included; keyring surfaces it as `NoStorageAccess`/`PermissionDenied`) |
| **interactive console** (`session_id=1`, via an interactive-token scheduled task) | **PASS** — write/read/delete OK, `persist=ENTERPRISE(3)`, round-trip true |

Consequence (a dev-loop constraint, NOT a custody defect): every
DPAPI-requiring 7.2/7.4 step runs via the interactive-token schtasks
vehicle while the console session is active; the batch-logon-with-password
vehicle is the recorded fallback. A same-session key-rotation trap also
surfaced: the Bitwarden agent had lost the fleet key, so the `win-pwsh`
wrapper needed an explicit `-i ~/.ssh/proxenos-hetzner -o IdentityAgent=none`
pin for the run (a Mac-side agent state, not a Mjolnir change).

**Evidence (all in the DPAPI-capable console session unless noted):**
- `cargo test -p proxenos-credentials` 64/0/4-ignored + doctests 4/4.
- The keyring smokes (`--ignored`, service `proxenos-test`) against the REAL
  vault: **console 4/4 PASS, SSH 4/4 FAIL** through the same binary — the
  anti-mock proof (keyring's silent Windows mock store would have passed in
  both, so the PASS/FAIL split is the evidence the real vault is engaged).
- Doctor-enabled proxd boot: console logs `backend doctor probe ok
  backend_kind="keyring"` and reaches ready; the SSH session REFUSES to
  start (`backend doctor put failed (backend kind: keyring)`) — the
  refuse-to-start contract live on Windows.
- The opt-in `windows_daemon_e2e` doctor-enabled: **3/3** in 121 s
  (create/exec/destroy + data-planes, the seeded recipe launch, and the
  M12.6b brokered LM Studio flagship `qwen/qwen3.5-9b @ ctx 40960`), each
  test's proxd logging the doctor-ok line; no leaked proxd/helper/vmwp.
- **The per-user proof (`future/0036` item 3):** a credential enrolled as
  dustin by the per-user daemon (wincred target `cred-<uuid>.proxenos`,
  `persist=ENTERPRISE(3)`) read back for its **owner** (blob-sha256 match)
  but returned `ERROR_NOT_FOUND` (1168) for both **(i) a second local user**
  (throwaway `proxprobe`, run via a batch-logon scheduled task) and **(ii)
  SYSTEM** (a `ServiceAccount` scheduled task) — the vault is the per-user
  DPAPI store. (Vehicle as-built: a self-contained `CredReadW` probe exe
  compiled once as dustin then run as the other principals — runtime
  `Add-Type` needs a writable profile `%TEMP%` the fresh/runas principals
  lack, and `runas` needs an interactive desktop a TTY-less SSH session has
  not; the pre-compiled exe + a scheduled task sidesteps both. The
  credential was then revoked through the real daemon door and the vault
  confirmed clean; the throwaway user, its granted `SeBatchLogonRight`, and
  all scratch were removed.)

Which custody shipped: **keyring `windows-native`** — the recorded `wincred`
`StorageBackend` fallback did NOT fire. Kinds stay 51; no IPC tag; no
proto/migration; no new crate; no version bump. Deferred to 7.3: the
mesh-keyfile custody half (`future/0036` half b) — full 0036 discharge lands
there. (No CLAUDE.md status/version edit at 7.2 — that rides the 7.4 phase
close per the staged-annotations plan; the invariants.md "Credentials" line
and the `release-engineering-followups.md` 0036 line landed here.)

**byzantion/7.3 — mesh on Windows (the compile debt + `future/0036` half b
+ the CI lane).**

*What lands where:* `crates/proxenos-mesh/src/keyfile.rs` — the
`cfg(not(unix))` arms become real `cfg(windows)` enforcement (check +
create); `crates/proxenos-ipc` — the small safe-API Win32 ACL helper
(cfg(windows), `// SAFETY:` comments, beside the `bind_pipe_scoped` SDDL
code); whatever fallout the first-ever Windows mesh compile surfaces (fixed
minimally, each fix named in the commit body); `.github/workflows/ci.yml` —
the new `windows` job; keyfile in-file `#[cfg(windows)]` tests twinning the
existing `#[cfg(unix)]` loose-permission refusal tests.

*Resolved shapes:*

- **The compile debt:** `cargo check` / `clippy --all-targets -D warnings`
  / `cargo test` on Mjolnir for the four mesh-lane crates
  (`proxenos-ipc --features mesh`, `proxenos-mesh --features mesh`,
  `proxenos-daemon --features mesh`, `proxenos-agora --features mesh`) —
  mirroring the linux CI mesh lane. Expected small (exploration found no
  production-code unix dependency; the mesh test binaries are
  feature-gated, and the unix-only bits are cfg-gated test fixtures) — but
  Mjolnir decides, and the milestone budgets the unknown.
- **The keyfile Windows arm** (ledger entries 2–3): `check_permissions`
  refuses when the DACL grants any principal beyond
  owner/SYSTEM/Administrators (`InsecurePermissions`, same error, mode
  field carrying a rendered-ACL summary or a sentinel — executor's
  discretion, error TEXT names the offending principal); `create` writes
  the tmp file with an explicit owner-only DACL before the atomic rename;
  both `transport.key` and `capability.key` ride the same functions
  (unchanged structure). The helper API in proxenos-ipc is two safe
  functions (indicative): `set_owner_only_acl(path)` +
  `acl_grants_beyond_owner(path) -> Result<Option<String>>`.
- **Hermetic-first testing** (a deliberate refinement of the kickoff's
  "opt-in windows_seam-pattern tests"): the ACL refusal tests are hermetic
  (create file → grant Everyone → expect refusal) and land as in-file
  `#[cfg(windows)]` twins of the unix tests — they run under plain
  `cargo test` on Mjolnir with no env gate and keep the test-binary count
  flat (the matklad consolidation direction). The windows_seam-pattern
  opt-in gate is reserved for anything needing live resources (none
  identified yet; the supervisor's hermetic suites already run under the
  Mjolnir mesh lane above).
- **The CI lane** (ledger entry 4): sibling job `windows` on
  `windows-latest`, `needs: preflight` + the standing `if:` guard;
  checkout → stable toolchain (clippy component) → rust-cache → protoc →
  `cargo clippy --workspace --exclude proxenos-prover --all-targets -- -D
  warnings` → the per-crate mesh clippy block (the four crates, mirroring
  the linux job). No test execution; no nextest; no guest-image work (the
  `PROXENOS_PREBUILT_*` hatches are not needed — clippy doesn't run
  build.rs image packing... verify: build.rs DOES run under clippy; the
  Windows guest-image build.rs path needs the empty-file hatch the macOS
  CI job already uses — the executor mirrors that step if the runner
  trips it; recorded here so it isn't a surprise).
- agora's SIGHUP no-op stays (non-goal; the `not(unix)` pending-future arm
  is correct for a crate whose Windows posture is client-only).

*Test matrix:* Mjolnir — the four-crate mesh lane (check/clippy/test) +
the keyfile cfg(windows) refusal tests + the ACL helper's own unit tests;
hosted CI — the new `windows` job green on the PR; macOS/Linux — the
default gate + mesh lanes unchanged (the keyfile unix arm untouched).

*Milestone non-goals:* no mesh behavior change on unix; no supervisor
feature work; no relay/coordinator work; no Windows service-mode mesh
integration beyond compiling (the seat runs 7.4's posture); no
`windows-latest` test execution.

*Exit:* the four mesh-lane crates green on Mjolnir; the silent `Ok(())` is
gone (grep-provable); loose-ACL refusal recorded on Mjolnir; the `windows`
CI job green; `docs/future/0036` discharged in full (both halves), status
updated.

*Close (recorded 2026-07-15; commits `a29513c..f9759e0` + this docs close,
on `feat/byzantion-7-windows-seat`):* **The compile debt was ZERO** — the
first-ever Windows mesh compile (check + clippy `--all-targets -D warnings`
+ test, all four crates at `13ff1a5`) came back clean on Mjolnir; the 7.1
platform-gap fixes and the cfg-gated fixture discipline held. The
measurement's one find was OUTSIDE the formal lane: a Windows-TARGET doc
build (a lane nothing runs — the hosted lane is clippy-only by ledger 4)
broke on `connection.rs`' `[Self::connect]` doc link into `cfg(unix)`;
de-linked (`a29513c`). The custody arm landed per ledger 2/3 with one
operator-ratified upgrade: `create` is HANDLE-based
(`proxenos_ipc::create_owner_only_file` — `create_new` + `share_mode(0)` +
`access_mode(FILE_GENERIC_WRITE|WRITE_DAC)`, the protected owner+SYSTEM
DACL set via `SetSecurityInfo` on the open handle), closing the
inherited-ACL window UNCONDITIONALLY rather than under the profile-dir
premise — the PRD's path-based sketch was "(indicative)"; the by-name
`set_owner_only_acl` remains for provisioning/fixtures. "Owner-only" on
create was ratified as explicit-and-protected, NOT literally-one-ACE: the
SDDL grants owner + SYSTEM (unix 0600 cannot exclude root either — the
DACL writes the implicit "+TCB" down; excluding SYSTEM buys zero against
SeBackupPrivilege and costs AV/VSS noise; Administrators is tolerated on
read, never granted on create). The ACE walk is fail-closed (deny types
skip; allow types 0/9 walk; object/unknown types + NULL DACL refuse;
mask-blind like `mode & 0o077`); `InsecurePermissions` stays ONE variant
with per-platform cfg'd fields (unix `mode: u32` / windows
`principal: String` rendered `NAME (SID)`) and `cfg_attr`'d `#[error]`
texts — the unix message character-identical AT the attribute. As-builts
beyond the resolved shapes: (a) the silent arm's replacement includes a
`cfg(not(any(unix, windows)))` `compile_error!`; (b) `create`'s failure
paths now remove the tmp on BOTH platforms (an exFAT DACL-set failure +
`create_new` would otherwise brick creation permanently; checked
after-drop — the share-nothing handle blocks even our own by-name remove);
(c) FIVE fixtures (supervisor ×2, daemon a2a + inference, agora coord)
wrote keys un-chmod'd and passed only by `%TEMP%` inheritance — each
gained the `cfg(windows)` custody twin; (d) keyfile's tests gained
`provision()` + the Windows twins incl.
`created_key_dacl_is_protected_from_a_permissive_parent_dir` (the
protected DACL defeats an Everyone-inheriting parent — the content of
mode-at-creation); (e) ZERO new windows-sys features (every Win32 symbol
already under `Win32_Security(+Authorization)`); the ledger-4 hedge is
answered — the guest-image hatch is NOT needed on `windows-latest`
(build.rs short-circuits every image to a placeholder on a Windows
target). Evidence (Mjolnir 2026-07-15): the post-change lane green —
clippy 0 warnings ×4; tests proxenos-ipc 16+2+1 (the 7 `file_acl` tests
named green), proxenos-mesh 53+7+1+4 (the 7 keyfile tests named green),
proxenos-agora 18+10, proxenos-daemon 44+3; the loose-ACL refusal recorded
live in `acl_grant_beyond_owner_key_is_refused` (a real `icacls` Everyone
grant on a real created key → `InsecurePermissions`, the error text pinned
to carry `S-1-1-0`). macOS: the unix arm byte-identical — mesh 64/64,
agora 28/28, daemon mesh suite green, workspace fast gate green. The
hosted `windows` lane rides the DRAFT PR opened at this close
(operator-ratified: `ci.yml` triggers only on `pull_request`, so criterion
7's green-at-7.3 needs the PR early; it stays draft until the 7.4 close —
the one-merge-commit discipline unchanged). Kinds stay 51; no IPC tag; no
proto/migration; no new dep; no version bump.

**byzantion/7.4 — the m74 capstone: Mjolnir joins the fleet (recorded-live;
the close IS the phase close at `0.19.0`).**

> Sequencing within the run: provision Mjolnir's mesh identity (transport +
> capability keys under the 7.3 custody arm) → compose the member-add
> ceremony request (v3; membership + capability_pubkey for mjolnir; relays
> UNCHANGED fsn1-only) → **THE OPERATOR GATE: the phone ceremony — epoch +1
> against the post-m65 baseline; the session STOPS and waits; membership is
> never touched autonomously** → distribute (fsn1 agora + embedded
> coordinators; boot files refreshed per the standing recipe) → presence
> both directions → a2a both directions → inference arm (a) from-Windows →
> inference arm (b) to-Windows → the JSONL verdict. Phone choreography: one
> pass of the standing seven-step runbook (baseline = the post-m65 value;
> the epoch below is RELATIVE — written as +1 against it).

*What lands where:* the `m74` runner in the spike workspace
(`spikes/iroh-mesh` — orchestrates from the Mac; drives Mjolnir over the
win-pwsh idioms; strip-ANSI before key=value matching, runtime-computed
pass, deferred-never-masks-pass); `results/M7.4.jsonl`; NO daemon code
(any fix a run surfaces is its own commit, named). Mjolnir runs proxd built
`--features mesh` (the selfhost posture the unix seats already use), in the
DPAPI-capable session type 7.2 recorded.

*Resolved shapes — falsifiable criteria (gating, runtime-computed; policy +
hardware named per run):*

- `ceremony_arm` — the phone signs exactly baseline+1; the snapshot
  installs on every seat incl. Mjolnir (`snapshot_installed` epoch
  matches); `Production` + the M1.5 SE root named; the replay ledger
  advances (phone `last_signed` = the new epoch).
- `custody_arm` — Mjolnir's transport + capability keys pass the 7.3
  owner-scoped-ACL check at load (the enforcement is IN the path, not
  beside it); the daemon boots doctor-enabled (7.2).
- `presence_arm` — Mjolnir appears in a unix seat's fleet/mesh-status
  reads (tags 97/98) AND Mjolnir's own reads see the unix seats;
  observation-based presence, advisory as specced.
- `a2a_arm` — `query_peer_audit` (tag 96) succeeds unix→mjolnir AND
  mjolnir→unix with `Requestor::FleetPeer` attribution in the serving
  seat's audit; the envelope gate live (one refusal control — an
  un-enveloped or wrong-epoch dial refused loudly — reusing the m34 arm
  shape).
- `inference_from_windows_arm` — an HCS-sandboxed Claude Code on Mjolnir,
  brokered (`proxenos://broker`, the inference HvSocket), routes over
  `proxenos/inference/1` to a unix seat's local pool (Odin LM Studio or
  the Mac's oMLX — named per run) and replies; `route.decided` on Mjolnir
  attributes the sandbox (`requestor_context=sandbox:<id>`) and the
  cross-node selection; the serving seat's audit carries the FleetPeer.
- `inference_to_windows_arm` — a unix seat's brokered harness is served
  cross-node by Mjolnir's LM Studio pool (the five-clause serving gate +
  the ONE rewrite on Mjolnir; `lms load … -c 40960` is the stated
  precondition); the reply lands; attribution symmetric to arm (a).
- `hosted_never_offered` — the standing structural check: no hosted pool
  crosses the node boundary in either direction's `query_pools` view
  (re-asserted, not re-proven — the m44 machinery).
- `final_epoch` + `hardware` — recorded (fleet end-state epoch; Mjolnir's
  build/OS strings; models + context sizes named).

*Milestone non-goals:* no revocation/sweep re-proof (m44/m55 own those
arms; the sweep machinery is epoch-driven and platform-agnostic); no relay
ceiling change (fsn1-only stands); no app work; no Windows service-mode
(SCM) seat — the per-user posture is the seat.

*Exit:* `results/M7.4.jsonl` PASS on every gating criterion; the close text
records the as-builts + any honest descope; the phase closes: version
`0.19.0` + the CLAUDE.md status/citation edits + the invariants.md staged
annotations, one closing merge to main (merge-commit, never squash).

*Close (recorded 2026-07-16; the m74 runner `bdfadd7`/`f2248c7` + this close,
on `feat/byzantion-7-windows-seat`):* **`results/M7.4.jsonl` is PASS on every
gating criterion — all eight arms, ZERO deferrals** — under `Production` + the
durable M1.5 iPhone Secure-Enclave root. Mjolnir (AMD Ryzen AI MAX+ 395 /
Strix Halo, Windows 11 Pro 26200) is a permanent fleet member; the fleet ends
at **epoch 14**, six members {mac, odin, frigg, agora, pub, **mjolnir**},
fsn1-only ceiling, phone `last_signed = 14`. The one member-add ceremony was
phone-signed epoch 13 → 14 (the operator drove the phone; the session stopped
at the gate — ledger 6; diff = `+mjolnir`, relays untouched; fingerprint
`9ed016bec53df028` on both the composer and the phone). Both inference
directions gate green (ledger 5): **arm (a)** an HCS-sandboxed Claude Code on
Mjolnir → `proxenos://broker` → `proxenos/inference/1` → **odin's**
`openai/gpt-oss-120b` (reply `proxenos`; Mjolnir's `route.decided` attributes
the sandbox + `remote_device_uuid=odin`; odin's chain carries the FleetPeer
with the nil sentinel + all-None actors); **arm (b)** a mac **AVF**-sandboxed
Claude Code → **Mjolnir's** `qwen/qwen3.5-9b` (reply `proxenos`; the ONE
rewrite on Mjolnir — request alias `proxenos/m74-remote` → served
`qwen/qwen3.5-9b`; FleetPeer=mac on Mjolnir's chain). Model disjointness
(only odin serves gpt-oss-120b, only Mjolnir serves qwen3.5-9b, mac serves
nothing) made the cross-node selection structural. `hosted_never_offered`
re-asserted from BOTH fleet views (`endpoint_url` structurally absent).

**The first-ever Windows mesh-daemon boot is the milestone's real find, and it
worked** — proxd `--features mesh`, doctor-enabled (7.2), booted under the
interactive-token schtasks vehicle, installed the epoch-14 snapshot from its
boot file, dialed fsn1, and served + consumed cross-node. Run-surfaced items
(each its own honest record, none masking a pass):
- **The 7.3 custody arm fired for real BEFORE the deliberate control:** the
  first boot refused because `scp` over the elevated SSH session had set the
  key files' owner to `BUILTIN\Administrators` (not the daemon user) — the
  load-path ACL check caught it, remedied with `icacls /setowner MJOLNIR\Dustin`
  (the recorded Windows provisioning trap). The deliberate `Everyone:R` grant
  then produced the specced `InsecurePermissions` refusal naming `S-1-1-0`. Two
  live refusals, one arm.
- **The M12.5b privilege split is load-bearing at RUNTIME, not just at install:**
  the first sandbox launch failed `HcsCreateComputeSystem (hr=0x8037011b)`
  because the HCS helper had ridden inside the *interactive-token* task, which
  carries the LIMITED token. The fix put the narrow helper in a **separate
  SYSTEM (LocalSystem) scheduled task** (operator-authorized for the run,
  unregistered at teardown) with the pipe SDDL-scoped to the daemon SID —
  proxd stayed UNELEVATED. This is exactly ADR 0013's split, and the run proved
  a per-user daemon genuinely cannot create an HCS UVM without the privileged
  helper. (The m74 runner's emitted seat bundle now splits helper/seat
  accordingly.)
- **The flagship needs a ONE-SESSION driver:** a recipe launch pre-issues
  session-bound capabilities (they cascade-revoke at session close), so
  launch + exec cannot chain across `proxenos-test-client` invocations. The
  `m74-flagship` bin (spike workspace) runs the whole flagship in one IPC
  session — the `windows_daemon_e2e` frame sequence onto the running seat.
- **The mac AVF seat needed the virtualization entitlement re-applied** after
  the dev rebuild (the standing `project_avf_entitlement` fact); ad-hoc
  codesign with `proxd.entitlements`.
- **The seat log colors `key=value` pairs with separate ANSI runs**, breaking
  contiguous matching under cmd-style redirection; the custody folds
  strip-ANSI per line (the m22 parser precedent), unit-pinned.
- **fsn1's boot-file refresh** installed root-owned and crash-looped the agora
  (User=proxenos); `chown proxenos:proxenos` fixed it, then the fetch probe
  read `epoch=14 verified=true`. Recorded in the graduation mark.
No product-code change: audit kinds stay **51**, no IPC tag, no proto/migration,
no new dep (the m74 + m74-flagship runners live in the spike workspace). Two
spike commits surfaced (`bdfadd7` the runner; `f2248c7` the flagship driver's
per-OS `connect` cfg — the first Windows spike compile caught the
always-compiled drift class the 7.3 CI lane exists for, here in the spike no
hosted lane covers). Evidence: `~/m74-fleet/` (logs · reads · arms · collected ·
phases.jsonl); `results/M7.4.jsonl`. The fleet ends fsn1-only at epoch 14 with
Mjolnir a permanent seat.

## The Mjolnir runbook (byzantion/7.x prerequisites — the load-bearing dev-loop facts)

- Drive via `tools/fleet/win-pwsh` (base64/UTF-16LE `-EncodedCommand`;
  scripts ASCII-ONLY; files via plain `scp`). Redirect cargo output to a
  file on Mjolnir and `Get-Content` it; trust `$LASTEXITCODE`. The SSH
  session is already elevated; `vmcompute` is auto-start.
- Tree sync = push the branch, then on Mjolnir
  `git fetch && git reset --hard origin/feat/byzantion-7-windows-seat`
  (NEVER pull; never commit on Mjolnir; check `git rev-parse HEAD` first).
- Toolchain: rustup MSVC + VS Build Tools + protoc (`PROTOC` user env var).
  No cargo-nextest (plain `cargo test` — the sanctioned fallback); no
  libz3 (`--exclude proxenos-prover` on workspace-wide invocations).
- Mac cross-`check` (`--target x86_64-pc-windows-msvc`) works ONLY for
  pure-Rust crates; the C-dep crates (sandbox/kernel/daemon) compile on
  Mjolnir only. The mesh crates are pure-Rust — cross-check is a fast
  pre-flight, Mjolnir is the truth.
- Live tests: env-gated (`PROXENOS_RUN_WINDOWS_HCS_TESTS` /
  `_DAEMON_E2E` / `_IPC_TESTS`); guest kernel/initrd staged at
  `C:\Users\Public\...` need `icacls /grant "*S-1-5-83-0:(RX)"` after
  EVERY overwrite; guest artifacts build on Odin (podman) and scp across;
  `lms load <model> -c 40960` BEFORE any flagship run; a panicking test
  leaks proxd/helper/vmwp — `Stop-Process` the orphans before re-running.
- **DPAPI:** key-based SSH logons can't unlock the user's DPAPI master key
  — Credential-Manager-touching steps may need the interactive console
  session (7.2 settles and records the session-type matrix; every later
  step names its requirement).

## Testing strategy

- **Hermetic (the default gate — everywhere):** the 7.1 shared-host tests +
  the new macOS handshake trio + every existing pin (the extraction's
  safety net rides the everyday gate); 7.2 is gate-neutral off-Windows.
- **Mjolnir (the Windows gate):** `cargo check`/`clippy --all-targets -D
  warnings`/`cargo test` per touched crate (workspace-wide minus prover at
  milestone closes); the four-crate mesh lane (7.3); the keyfile
  cfg(windows) refusal tests; the opt-in live suites (HCS round-trip,
  daemon e2e — doctor-enabled from 7.2 on, IPC seam) at 7.1/7.4.
- **Odin (the Linux gate):** the standing remote-gate at 7.1 commits 4–6
  and every milestone close (in bursts, per the coordination rules).
- **Hosted CI:** the new `windows` check/clippy lane (7.3) joins the
  standing linux/macos/app/license jobs; the mesh lanes unchanged.
- **Recorded-live:** m74 (JSONL, runtime-computed pass,
  deferred-never-masks-pass; policy + hardware + models named; every claim
  naming its enforcing component).

## Acceptance criteria

1. The three sandbox backends share ONE extracted control-channel host
   (`backend/control_host.rs`); the 8 catalogued functions are
   single-sourced; the twins' duplicated bodies are GONE (net LOC recorded);
   behavior-preserving — every existing pin green unmodified; the wire is
   byte-identical. (7.1; evidence: the macOS gate + Odin remote-gate +
   Mjolnir suites + the three live e2e runs.)
2. macOS gains the non-live loopback handshake trio — the pin-gap closed
   BEFORE the move, in the default gate. (7.1 commit 1.)
3. keyring `windows-native` is ON; the backend doctor passes against the
   real Credential Manager on Mjolnir; the Windows daemon e2e runs
   doctor-enabled (no `PROXENOS_SKIP_BACKEND_DOCTOR`); the DPAPI
   session-type matrix is recorded. (7.2.)
4. The per-user custody proof is recorded: a second local user AND SYSTEM
   cannot read a credential enrolled by the per-user daemon. (7.2; evidence:
   the probe transcript in the close text.)
5. `keyfile.rs`'s Windows arm ENFORCES owner-scoped ACLs on load (the
   silent `Ok(())` is gone) and sets an owner-only DACL on create, for both
   `transport.key` and `capability.key`; the loose-ACL refusal is
   live-recorded on Mjolnir; proxenos-mesh stays `unsafe`-free (the helper
   lives in proxenos-ipc). (7.3.)
6. The four mesh-lane crates are green on Mjolnir under `--features mesh`
   (check + clippy `-D warnings` + test) — the first Windows mesh compile,
   fallout fixed and named. (7.3.)
7. The hosted `windows` CI job (clippy workspace-minus-prover +
   `--all-targets` + the per-crate mesh block) is green and REQUIRED on the
   PR. (7.3.)
8. Mjolnir joins the fleet by a phone-signed member-add ceremony — exactly
   baseline+1, under `Production` + the M1.5 SE root, fsn1-only ceiling
   unchanged; the operator drives the phone; the session waits. (7.4
   `ceremony_arm`.)
9. `results/M7.4.jsonl` PASS on every gating criterion: presence + a2a both
   directions with FleetPeer attribution, and mesh inference BOTH
   directions (Windows consuming; Windows serving) over
   `proxenos/inference/1`. (7.4.)
10. The gate stays green throughout (macOS + Odin + Mjolnir + hosted CI
    incl. the new lane); kinds STAY 51, no IPC tag, no proto/migration, no
    new dep; NO version bump before close; the close bumps to **`0.19.0`**
    with the CLAUDE.md citation in the same commit (after `cargo clean`).

## Risks and open questions

- **The DPAPI session-type constraint is the phase's sharpest operational
  edge** (the recorded gh-CLI trap generalizes to the vault): the dev loop
  is SSH, the vault may demand console. Mitigation: 7.2 step 1 settles it
  empirically before anything depends on it; the schtasks logon-task
  posture is the recorded fallback vehicle; worst case the doctor-enabled
  runs are console-session-only and the SSH limitation is a recorded
  dev-loop fact, not a custody defect.
- **The first-ever Windows mesh compile is an unknown of unknown size.**
  Exploration says small (no production unix deps found; feature-gated test
  binaries); Mjolnir decides. 7.3 budgets it; if a fix materially grows
  `supervisor.rs`, 0048's test-split fires as its own mechanical prep
  commit (the non-goal's trigger).
- **The extraction makes `control_host.rs` always-compiled on an OS the
  default gate never sees** — the exact drift class 0047 exists to prevent.
  Mitigation: the 7.3 CI lane lands the standing tripwire; until it lands,
  7.1 commits 4–6 carry explicit Mjolnir check gates (sequencing accepts
  the window).
- **Mjolnir is ONE box** — Windows validation is serial (the M12.5b
  lesson); 7.2/7.3 interleave on the operator's schedule, never in
  parallel. The sibling session never touches Mjolnir.
- **keyring `windows-native` vault semantics** (persist flags, scope) are
  assumed per-user but verified, not trusted; the fallback (a small
  `wincred` StorageBackend) is recorded IN ADVANCE and the 7.2 close states
  which shipped (the 5.3 sweep-clause pattern).
- **The ceremony depends on the phone + operator availability** — schedule
  the 7.4 window explicitly; everything before the operator gate is
  rehearsable without membership changes (compose + diff-render, never
  sign).
- **Guest-image build.rs on the hosted Windows runner** may need the
  empty-file hatch the macOS CI job already uses (`--all-targets` runs
  build.rs) — recorded so the 7.3 executor mirrors, not discovers.
- **Scope-creep tripwire:** any pull toward Lemonade, M12.7 hardening, a
  Windows app, VHDX/shares, 0032 items, release signing, or a hosted test
  lane is recorded-trigger material — STOP and defer (the non-goals name
  every trigger).
- **Open (deliberately deferred, recorded):** the hosted Windows
  test-execution lane (trigger: supported public posture); the Windows
  backend's dead `attribution` field cleanup (post-7.1, its own commit);
  0048 (its own trigger); the `windows-service` seat posture for the mesh
  (the per-user logon-task posture is the v1 seat; SCM-service mesh
  operation is a release-engineering question).

## Staged annotations (applied at the named close; recast as-built per the standing rule)

- **At 7.2:** `invariants.md` "Credentials" — one line: keyring custody on
  Windows is the user's Credential Manager vault (`windows-native`); the
  backend doctor is real on all three platforms; `PROXENOS_SKIP_BACKEND_DOCTOR`
  is a test/dev hatch, never a shipped posture. `docs/release-engineering-followups.md`
  — the 0036 hard-gate line updates.
- **At 7.3:** `invariants.md` "Mesh coordinator & device identity" — the
  keyfile custody line gains the Windows arm (owner-scoped DACL ↔ 0600
  parity, refusal semantics, the proxenos-ipc helper home);
  `docs/future/0036` closed in full.
- **At 7.4 (the phase close):** CLAUDE.md — the phase-7 closed entry +
  the byzantion table row + workspace version `0.19.0`; `docs/versioning.md`
  — the 0.19.0 row drops PLANNED; `invariants.md` "Windows native sandbox" —
  the control-host extraction note (the twins are now delegates; the
  parity discipline is structural) + the seat line (Mjolnir a fleet member;
  the Windows daemon runs doctor-enabled).

## What this phase does NOT cover

Billing/entitlement (byzantion/phase-8 — shifted from 7 at this kickoff, the
second such shift; `future/0043` §5 + `future/0046` unchanged); the Lemonade
adapter (`future/0031` — trigger unchanged); M12.7 Windows inference
hardening (release checklist); a Windows control-plane app (standing
non-goal); VHDX rootdisk + host shares (`future/0037`); the `future/0032`
spectrum (silos, Entra, VBS/VSM); Windows release artifacts/signing
(release-engineering checklist); a hosted Windows test-execution CI lane
(trigger: supported public posture); standalone agora on Windows (trigger: a
fleet topology needing it); `future/0048` (its own trigger); every standing
byzantion deferral not named here (their triggers unchanged).
