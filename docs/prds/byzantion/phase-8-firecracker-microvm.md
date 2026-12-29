# PRD: byzantion/phase-8 — The Firecracker micro-VM tier (Linux separate-kernel parity: the third VM twin, capability-scoped tiers, the VM-isolated harness default)

> **Status: OPEN** — scope authored 2026-07-16 on the recorded GO spike
> ([`0023-evidence/`](../../decisions/0023-evidence/), all five gating arms,
> Odin, unprivileged); ADR 0023 is **Accepted** (ratified 2026-07-16 at
> 8.0). Billing shifts **8 → 9** (the third such shift; the README records
> the lineage). Operator sign-off on the resolved-decisions ledger below IS
> the PRD greenlight (the phase-2/3/6/7 pattern). Milestones follow the
> executable-spec pattern (each milestone section is the spec the
> implementation session executes; close texts append inline).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> [ADR 0023](../../decisions/0023-linux-microvm-firecracker-backend.md) (the
> seven durable decisions this phase implements) + its evidence dir (the
> validated API/mux/boot mechanics), the sketch
> ([strong-isolation-linux-microvm.md](../../architecture/strong-isolation-linux-microvm.md)
> — the seed; banner graduated), ADR
> [0013](../../decisions/0013-windows-native-hcs-uvm-backend.md) + the
> v1.0/phase-12 PRD (the structural-twin precedent, incl. the M12.6b flagship
> format), `invariants.md` "Sandboxing" (the universal rules) + "Windows
> native sandbox" (the section shape this phase's new invariants block twins),
> `crates/proxenos-sandbox/src/backend/control_host.rs` (the byzantion/7.1
> extraction — the shared host this backend delegates into),
> `backend/native_macos_vm.rs` + `backend/native_windows_vm.rs` (the twins;
> AVF is the vsock model, HCS is the bind-before-start model),
> `proto/sandbox.proto` (`SandboxKindRequestProto` — the enum whose comment
> anticipates this phase's one wire addition), `proto/recipes.proto`
> (`HarnessRecipeProto.kind_requested = 6` — the tier-selection vehicle that
> already exists).
> **Spike basis:** `docs/decisions/0023-evidence/` — GO 5/5 (2026-07-16,
> Odin, uid 1000, no `kvm` group, no sudo): 0.68 s boot-to-init; the
> 61-byte control-frame echo over `<uds>_52000`; `EROFS` on the RO rootdisk;
> the orphan-survival/`killpg` pair. The harness under `spike/` is fully
> re-runnable.
> **Sequencing:** 8.1 (backend skeleton + lifecycle) is the trunk. 8.2
> (production guest image) parallelizes against 8.1's tail (8.1 runs on the
> spike-grade guest). 8.3 (tier selection) and 8.4 (data planes) follow 8.1
> and are mutually independent; 8.5 (the m85 capstone) depends on all and its
> close IS the phase close. Odin is the one Linux truth box — live
> validation serializes operationally.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.20.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds **STAY
> 51** — ZERO new kinds, ZERO IPC `oneof` tags, ZERO new message fields,
> ZERO migration, ZERO new grant kinds. The phase's ONE wire addition is an
> **append-only enum value** (`SANDBOX_KIND_REQUEST_NATIVE_VM = 3` — the
> addition `sandbox.proto`'s own comment reserves for "their owning
> milestone"). In-tree deps: none intended (ledger rider). External pinned
> deps: the Firecracker binary + the guest kernel (ADR 0023 decision 7).
> `cargo clean` before the bump rebuild.

## Phase summary

Standing commitments this phase inherits:

1. **Linux is the last seat platform without a separate-kernel tier** — AVF
   (macOS) and HCS (Windows, v1.0/phase-12) already run every harness inside
   a micro-VM; Linux harnesses run in youki containers (the strongest
   shared-kernel posture in the landscape, but a shared kernel). The sketch
   recorded the closing move in June; its sequencing preconditions (the
   v1.0/6–7 network model) discharged long ago.
2. **The fourth twin is cheap by prior investment.** byzantion/7.1's
   `control_host.rs` extraction (`future/0047`) reduced a new backend's
   control-plane cost to one `PeerAttribution` hook; the vsock attribution
   path (`Attribution::register_vsock` / `lookup_vsock`,
   `attribute_connection_vsock(cid)`) has been on the frozen trait since
   foundation/phase-4 with Linux returning `None` — this phase makes it
   return a sandbox on Linux for the first time, exactly as the sketch
   predicted.
3. **The rootless posture is non-negotiable** (ADR 0008): the spike proved
   the whole tier runs unprivileged on a stock Fedora-family host (udev's
   0666 `/dev/kvm` default; no helper, no group change, no sudo anywhere) —
   the sharpest possible contrast with the HCS LocalSystem helper split.
4. **Odin is the Linux source of truth** (Bazzite, AMD 9950X3D, the
   `tools/fleet` gate box and the vLLM/LM Studio host). One box: Linux live
   validation is a serial bottleneck by construction.

The phase lands the tier in five moves plus a gate: **(8.0)** ratify ADR 0023
and amend the universal invariants line; **(8.1)** the `FirecrackerBackend` —
lifecycle over the API UDS, the three hybrid-vsock muxes with control riding
`control_host.rs`, the first runtime two-backend registry composition, and
the kill-based reconcile the spike's S5 arm demands; **(8.2)** the production
guest image — the virtio-delta kernel + the Debian-trixie RO rootdisk on the
existing pipeline, full entrypoint integration; **(8.3)** capability-scoped
tier selection — the `SandboxKindRequest::NativeVm` floor, the
`SandboxLifecycle` allowed-tier bound, recipe threading, and the seeded
harness recipes flipping to the VM tier; **(8.4)** the egress + inference
data planes on muxes 52001/52002 with VM-OOM classification; **(8.4b,
inserted at the 8.3 close)** the app's tier-aware launch UX; **(8.5)** the
m85 capstone — the recorded brokered flagship inside a Firecracker sandbox on
Odin, coexistence and refusal arms live, close at `0.20.0`.

## Goals

1. **The Firecracker backend behind the frozen registry** (byzantion/8.1):
   `backend/firecracker.rs` — spawn/configure/boot via the API UDS (the
   spike-validated five-PUT sequence), bind-before-start mux listeners,
   control channel delegating to `control_host.rs`
   (`PeerAttribution::peer_kind() == "cid"`, the AVF attribution verbatim),
   own-pgid spawn + PID/start-time identity + scoped-kill reconcile, the
   two-backend `SandboxRegistryImpl` composition, `SandboxKind::NativeLinuxVm`
   additive, the doctor's KVM/binary probe.
2. **The production guest** (byzantion/8.2): `assets/firecracker-guest/` —
   the linux-6.6 virtio-delta `vmlinux` (Landlock-ABI-capable config, the
   `future/0007` carrier) + the RO ext4 rootdisk carrying the Debian-trixie
   base userland; digest-pinned, SHA-256-validated at unpack; the full
   entrypoint path live (nonce handshake, `CredentialEnv` delivery +
   zeroization, `tmpfs.N` tokens, the in-guest MAC stack).
3. **Capability-scoped tier selection** (byzantion/8.3): the
   `SANDBOX_KIND_REQUEST_NATIVE_VM` enum value with floor semantics; the
   `SandboxLifecycle` allowed-tier bound on the `Attenuable` lattice
   (proptest + table in lockstep); `recipe_launch` threading; typed refusals
   (KVM-less host, Bind-mount × VM-floor); the seeded harness recipes
   request the VM tier under a new seed generation.
4. **The data planes** (byzantion/8.4): egress CONNECT proxy on `_52001`,
   the inference channel on `_52002` (iff `proxenos://broker`), NIC-less
   guest posture, VM-level OOM in `TerminationReason`.
5. **The recorded flagship** (byzantion/8.5, the m85 capstone): Claude Code
   inside a Firecracker sandbox on Odin → the per-sandbox inference channel →
   the daemon → a local engine (vLLM or LM Studio) with `route.decided`
   attributed to the sandbox; coexistence (a youki sandbox alive beside it);
   the refusal arms recorded; evidence `results/M8.5.jsonl`.

## Non-goals (each with its recorded trigger)

- **Host-visible `Bind` mounts under the micro-VM tier** — Firecracker has
  no virtio-fs, deliberately; v1 is RO-rootdisk + tmpfs. Bind-declaring
  recipes (the interactive `claude-code-subscription` mount pattern) stay on
  the youki tier; Bind × VM-floor is a typed refusal
  ([`future/0049`](../../future/0049-firecracker-host-shares.md)). Trigger:
  a recipe needing host binds AND a micro-VM floor; Cloud Hypervisor
  (virtio-fs) is the recorded revisit path.
- **The jailer** — fails unprivileged at `unshare(CLONE_NEWNS)` (spike S6);
  adopting it forces the privileged-helper split Linux doesn't need (ADR
  0023 decision 6). Trigger: multi-tenant density or a security review
  recommending VMM chroot/namespace jailing.
- **gVisor / `runsc` middle tier** — a user-space kernel is not
  separate-kernel parity
  ([`future/0050`](../../future/0050-gvisor-middle-tier.md)). Trigger: a
  KVM-less deployment demanding stronger-than-container isolation.
- **aarch64-linux guest** —
  ([`future/0051`](../../future/0051-aarch64-linux-microvm-guest.md)).
  Trigger: an aarch64 Linux fleet seat (none exists; the fleet's aarch64
  boxes are Macs).
- **VM pooling / pre-warm / snapshot-restore** — the 0.68 s cold boot makes
  latency machinery premature. Trigger: measured launch-latency pressure at
  fleet density (record numbers first). No design content — deliberately no
  stub (the no-premature-docs rule).
- **Bundling the Firecracker binary** — operator-installed + doctor-verified
  in v1 (ADR 0023 decision 7). Trigger: the standalone-distribution
  release-engineering work (the `future/0028` installed-then-bundled seam is
  the model).
- **The Landlock ABI-ratchet *code*** (`future/0007`) — the new guest
  kernel's config enables the newer ABIs (the natural carrier, ledger 6);
  the best-effort runtime ratchet stays 0007's own independently-shippable
  item. Trigger: 0007's own.
- **AVF in-guest seccomp parity** (`future/0011` point 1) — this phase's
  guest KEEPS the MAC stack (ADR 0023 decision 5), which sharpens the
  recorded AVF asymmetry but stays AVF's own item. Trigger: 0011's own.
  (Point 2 — VM-OOM classification — IS discharged here for Linux, 8.4.)
- **WSL2 micro-VMs** — the Windows seat's sandbox story is HCS (ADR 0013);
  nested-KVM-under-WSL2 is nobody's posture. Trigger: none foreseen;
  recorded only so the youki-on-WSL line's scope is unambiguous.

## The resolved decisions ledger (operator sign-off at the PRD greenlight)

The phase scope (Firecracker tier; billing → phase-9; spike-before-PRD;
capability/recipe-scoped selection, no global default flip; mounts deferred)
was operator-ratified at the 2026-07-16 planning session. The entries below
resolve the remaining forks; the PRD greenlight is their sign-off.

**1 — Tier selection = the existing `kind_requested` vehicle + an
allowed-tier capability bound.** The request side rides what already exists:
`HarnessRecipeProto.kind_requested` (field 6, already persisted in
`descriptor_blob`) and `SandboxSpec.kind_requested` gain
`SandboxKindRequest::NativeVm` via the ONE append-only enum value
(`SANDBOX_KIND_REQUEST_NATIVE_VM = 3` — `sandbox.proto`'s comment reserves
exactly this addition). **Floor semantics:** `NativeVm` means "the
platform's separate-kernel tier" — on macOS/Windows it resolves identically
to `Native` (the VM is already the only primitive; the sketch's
cheapest-tier-meeting-the-floor model), on Linux it requires the Firecracker
backend. `Native` keeps meaning "the platform's default primitive" (Linux:
the youki container). The authority side is the `SandboxLifecycle`
capability gaining an **allowed-tier set bound** (attenuation = subset, the
existing set-bound idiom; proptest + table tests in lockstep — the standing
lattice rule): who may request which tier is lattice property, not flat
policy, and a grant attenuated to `{separate_kernel}` makes the VM floor
*mandatory* for its holder — under-isolation refused by the keystone.
`recipe_launch` pre-issues the `SandboxLifecycle` grant attenuated to the
recipe's declared tier, exactly as it already direct-scopes `NetworkPolicy`.
Rejected: a tier field outside the capability system (bypasses the
keystone); a new proto message field (unnecessary — field 6 exists);
TOML-side-only selection (unenforceable at create). Revisit trigger:
cross-node tier requests (the `future/0022` envelope carrying tier claims).
Superseded in part by release-readiness t7/13, 2026-12-22: `Native` now
names the Linux container tier, not the platform's default primitive, and
macOS and Windows refuse it `unavailable`. `NativeVm` is unchanged.

**2 — `SandboxKind::NativeLinuxVm`, tier-named.** The concrete kind mirrors
`NativeMacOsVm`/`NativeWindowsVm` — the tier, not the vendor
(`FirecrackerVm` rejected: wire naming outlives VMM choices; Cloud
Hypervisor is the recorded fallback and must not force a rename).
`#[non_exhaustive]` holds; the store's `sandboxes.kind` TEXT gains the
`'native_linux_vm'` discriminator string — **zero migration** (verified:
0002's column is free TEXT). `ensure_native` admits the new kind;
`HOST_NATIVE_KIND` becomes per-request resolution on Linux.

**3 — Two-backend composition: kind-keyed enum dispatch, not `dyn`.** On
Linux `SandboxRegistryImpl` holds BOTH concrete backends (`youki` +
`firecracker`; the Firecracker arm `Option`-al — absent when the doctor
probe fails) and dispatches on the resolved kind; macOS/Windows keep the
single-backend shape via the existing per-target alias. `NativeSandboxBackend`
stays a marker trait; promoting it to a full `dyn` object trait is rejected
(the shared logic already lives in `control_host.rs` — a trait would
abstract two call sites, against no-premature-abstraction). The daemon's
Linux wiring block constructs the Firecracker backend iff the probe passes
and logs the tier's availability either way (the ADR-0008 observability
contract). Revisit trigger: a third same-target backend.

**4 — KVM/binary probe + typed refusal, never silent downgrade.** The
daemon startup probe: `/dev/kvm` opens RW AND the pinned `firecracker`
binary resolves (config-keyed path, version-checked). Failure ⇒ the VM tier
is *absent*: a `NativeVm` request refuses `unavailable` naming the missing
prerequisite (the doctor says which: no KVM / no binary / version mismatch /
0660-KVM-without-group on non-Fedora-family hosts), and the youki tier is
untouched. Silent fallback rejected (ADR 0008: degraded hosts are
observable; under-isolation is exactly what the floor exists to prevent).
Revisit trigger: an explicit best-effort request semantics if operator
demand appears (would be a NEW enum value, never a reinterpretation of
`NativeVm`).

**5 — Guest image: virtio-delta kernel + RO ext4 rootdisk (AVF-shaped, not
HCS-shaped).** The pair is the ELF `vmlinux` (linux-6.6 series, the spike's
recipe promoted into `assets/firecracker-guest/build-kernel.sh`) + a
read-only ext4 rootdisk built from the existing Debian-trixie base-image
pipeline — demand-paged, host-page-cache-shared; the fat-initramfs RAM tax
(`future/0037`) is rejected for a fleet-density tier. Writable space is
tmpfs via the existing `proxenos.tmpfs.<i>` tokens. Embed/validate via a
`firecracker_guest_image.rs` twin of `macos_guest_image.rs` (SHA-256
sentinel, wipe-and-reunpack on drift). x86_64 only (aarch64-linux
named-deferred, `future/0051`).

*As-built note, 2026-12-22 (#1033): the kernel is `linux-6.18.70` now, no longer from the 6.6 series (`rr-guest-kernel-618-1`). Nothing else in this decision changes.*

**6 — We own the kernel pin; the config carries the Landlock ratchet.**
`build-kernel.sh` adapted from the windows-guest script (virtio delta for
hv_sock; `vmlinux` for bzImage; same pinned-version + deterministic-KBUILD
discipline — the spike already built it). The config enables the newer
Landlock ABIs so the guest kernel is ratchet-capable the day `future/0007`'s
code lands; the ratchet code itself does NOT ride (kernel-config-only — the
operator-ratified split). Rejected: consuming a distro/upstream prebuilt
kernel (unpinned, un-reproducible).

**7 — In-guest DiD: the full MAC stack runs inside the guest.** seccomp
allow-list + Landlock + cgroups + entrypoint, verbatim from the container
tier (ADR 0023 decision 5) — nearly free on the Linux-guest path and the
sketch's stated posture. The AVF divergence (no in-guest seccomp there) is
recorded, not resolved here (`future/0011`). One shift of role: the host-UID
userns mapping becomes in-guest hygiene (the VM boundary owns host
separation).

**8 — Reconcile is identity-checked scoped kill, then orphan.** The backend
spawns `firecracker` into its **own process group**; `backend_handle`
records `fc_<pid>_<starttime>` (the PID-reuse guard — start-time from
`/proc/<pid>/stat` field 22). `reconcile_at_startup`: for each active
`native_linux_vm` row, verify identity (PID alive AND start-time matches) ⇒
`killpg(SIGKILL)` (S5-validated to reap), then mark `Orphaned` /
`daemon_restart` via the shared `orphan_active_rows` body; identity-mismatch
or already-dead ⇒ straight to orphan (never a raw `kill(pid)` at a recycled
PID — the youki idiom). Rejected: pure metadata orphaning (S5: the VMM
child SURVIVES a daemon crash — AVF's in-process assumption does not hold
here); cgroup-scope-per-VM (heavier than pgid for a single supervised
process; revisit at density alongside the jailer trigger).

*Note (2026-12-24, #1076): in spike S5 no guest was running. Measured 2026-12-24
(`owed/release-readiness/t11/16`): the VM of an idle guest ends itself about a
second after proxd; one whose guest is stuck runs on until the next start of
proxd.*

**9 — No jailer in v1** (ADR 0023 decision 6; spike S6 evidence). The
daemon cgroup-bounds the VMM process (the wall-clock/memory supervisor);
the guest holds no host resources beyond the API socket + two image fds.
Trigger: density / security review.

*As-built note, 2026-12-23 (#1055): a proxd that runs as root, which is
unsupported, no longer cgroup-bounds the VMM process; it warns at each
create, and the guest's RAM stays capped by `mem_size_mib`. For every other
proxd this stands as before.*

**10 — Firecracker distribution: operator-installed, pinned, doctored.**
The doctor verifies presence + version (`firecracker --version` against the
pinned `v1.16.x` line; the config key `firecracker_binary` overrides the
PATH default). NOT bundled in v1 (release-engineering owns bundling; the
`future/0028` installed-then-bundled seam is the model). The pin is a
security-review-flagged external dep (the `libcontainer`/`arcbox-vz`
precedent) — the spike's checksum-verified upstream-release flow
(`spike/get-firecracker.sh`) is the documented install shape.

**11 — Mount posture: `Bind` never silently drops.** The backend translates
`Tmpfs` (cmdline tokens, unchanged), skips `DaemonSocket`/`InferenceSocket`
as mounts (vsock, ADR-0007 D1 — the AVF arm), and **refuses `Bind`**:
`recipe_launch` refuses a VM-floor recipe declaring Bind mounts
`bad_request` naming `future/0049` (BEFORE create, the pre-issuance-abort
idiom), and `create` itself carries the same guard (defense against
non-recipe callers). Verified: the `mount.N` cmdline tokens are
virtiofs-specific (`agent-entrypoint/src/linux.rs` `mount_one(...,
"virtiofs", ...)`) and are simply never emitted by this backend. Bind
recipes stay youki-tier (their seeds/registration keep `Native`).

**12 — The seeded harness recipes flip to `NativeVm` — a new seed
generation.** `claude-code-local`, `pi`, and `opencode` brokered recipes
(keyless, no Bind mounts) request the VM tier; on macOS/Windows this is a
semantic no-op (floor already met), on Linux it moves the default harness
posture to the micro-VM — the phase's headline behavior change, realized
through recipe declarations exactly as the operator ratified (no
registry-level default flip). Sentinel-gated per-generation (the
`default-recipes-*` idiom): a fresh generation seeds the new
`kind_requested`; operator-modified/removed recipes are never overwritten.
**Recorded consequence:** on a Linux host WITHOUT KVM/firecracker, the
seeded harness recipes now refuse with the typed `unavailable` (remedy in
the message: install firecracker, or `recipe register --tier container` /
re-register `Native`) instead of silently launching containers —
operator-ratified as the honest posture; the `--tier` escape hatch ships in
the same milestone (8.3). The interactive-broker variant
(`--interactive`, Bind-mounted config dir) keeps `Native` (ledger 11).
Rejected: keeping seeds `Native` (the phase's stated purpose unrealized);
per-platform seed forks (one seed value has per-platform floor semantics by
construction).
Superseded in part by release-readiness T7f (ADR 0038), 2026-10-20: on Linux
the container tier is opt-in, so the recorded remedy `recipe register --tier
container` (and any `Native` row) refuses `unavailable` unless
`allow_container = true` is set under `[sandbox]` in `<state_dir>/config.toml`;
the interactive-broker variant and the `recipe register` shape now request
`NativeVm` too (`every_builder_requests_the_vm_floor`), and ledger 11's
"keeps `Native`" holds only for rows stored before T7f.

**13 — Data planes: the AVF wiring on muxes.** Egress: the guest's
`HTTPS_PROXY` relay dials CID2:52001 → `<uds>_52001` → the per-sandbox
CONNECT proxy (hostname allow-list, CONNECT-passthrough-only — the proxy
code is NOT modified; the egress-diff-is-empty rule from v1.0/phase-7
applies to this phase too). Inference: `<uds>_52002` → the endpoint
dispatch, channel exists iff the recipe targets `proxenos://broker`
(fail-closed). No nonce on either (per-sandbox by construction — each mux
UDS belongs to exactly one VM); the CID allocator is monotonic per daemon
lifetime (reuse/extract the AVF allocator — the recorded invariant caveat
that keeps the no-handshake posture sound). The NIC-less guest (no
virtio-net device is ever configured) IS the no-route posture: DNS fails
closed, the proxy is the only off-box path.

**14 — VM-OOM classification.** The supervisor reads the VMM process's
cgroup `memory.events` (the daemon places the firecracker process in a
per-sandbox scope — rootless via the systemd user manager, the youki
precedent; as-built since `future/0085`, the scope sits in a per-VM SLICE
and the slice is what the supervisor samples — `invariants.md` §Firecracker)
and classifies ceiling kills as `MemoryLimitExceeded`
(VM-level), joined with the in-guest cgroup flow; spontaneous VMM exit
without OOM evidence stays `Graceful`/`BackendError` (the AVF supervisor's
poll shape — but with a REAL exit signal: `wait()` on the child, no 100 ms
poll). Discharges the sketch's composition note + `future/0011` point 2 for
Linux.

**Rider — kinds/tags/wire.** Audit kinds STAY **51** (sandbox lifecycle
kinds are backend-agnostic — the AVF/HCS precedent; the new refusals reuse
the eight wire codes + append-only denial-reason strings where needed).
ZERO new IPC `oneof` tags; ZERO new message fields; ZERO migration; the ONE
wire change is the append-only `SANDBOX_KIND_REQUEST_NATIVE_VM = 3` enum
value. Each claim re-verified against the tree at authoring (recipes
descriptor_blob is a BLOB; `sandboxes.kind` is free TEXT;
`SandboxKindRequestProto` is an enum with the reservation comment).

**Rider — deps.** No new cargo dependency intended: the Firecracker API is
five JSON PUTs over a UDS — a minimal hand-rolled HTTP/1.1-over-`UnixStream`
client (~50 lines, `tokio` + `serde_json`, both workspace deps) beats a
client crate for provenance and footprint. If the executor judges a crate
warranted mid-phase, that is a flagged dep decision, not a quiet add.
`proxenos-sandbox` is already an allowed-`unsafe` crate; the backend itself
is expected to add NO new `unsafe` (the vsock-fd wrapping it reuses already
lives behind existing SAFETY blocks).

**Rider — the versioning row.** `docs/versioning.md` gains the `0.20.0`
row marked PLANNED at authoring (the phase-7 precedent); the close drops
the marker.

## Architecture

```
proxd (rootless, per-user)                                    Linux seat
│
├─ doctor probe: /dev/kvm RW? firecracker binary+version?  ──► tier offered / absent (logged)
│
├─ SandboxRegistryImpl ── the FIRST runtime two-backend composition
│    ├─ NativeLinuxBackend (youki)          kind = native_linux        ◄─ SandboxKindRequest::Native
│    └─ FirecrackerBackend (NEW)            kind = native_linux_vm     ◄─ SandboxKindRequest::NativeVm
│         │                                                               (floor: separate-kernel;
│         │  spawn: firecracker --api-sock <sbx>/fc-api.sock              macOS/Windows: ≡ Native)
│         │         (own pgid; handle fc_<pid>_<starttime>)
│         │  configure (5 PUTs): machine-config · boot-source ·
│         │         drives/rootfs(RO) · vsock(cid, <sbx>/v.sock) · InstanceStart
│         │  bind BEFORE InstanceStart (the HCS posture):
│         │    <sbx>/v.sock_52000 ─ control  ─► ControlHost (hello+nonce, exec/attach, CredentialEnv)
│         │    <sbx>/v.sock_52001 ─ egress   ─► per-sandbox CONNECT proxy (hostname allow-list)
│         │    <sbx>/v.sock_52002 ─ inference─► endpoint dispatch (iff proxenos://broker)
│         │  supervisor: wait() on the child (real exit signal) + wall-clock
│         │         + cgroup memory.events ─► TerminationReason (incl. VM-OOM)
│         └─ guest: vmlinux (virtio delta) + RO ext4 rootdisk (/dev/vda, EROFS)
│              └─ /sbin/proxenos-init → proxenos-agent-entrypoint
│                   proxenos.transport=vsock (the AVF in-guest ABI, unchanged)
│                   dials AF_VSOCK CID2:52000; tmpfs.N tokens; NO virtio-net (DNS fails closed)
│                   in-guest seccomp allow-list + Landlock + cgroups (DiD, verbatim)
│
└─ Attribution: register_vsock(cid, sandbox_id) — attribute_connection_vsock
                returns Some on Linux for the first time
```

## The isolation-tier contract (normative for the tier claim)

1. **Floor semantics.** `SandboxKindRequest::NativeVm` names a *minimum
   isolation strength* (separate kernel), not a VMM: each platform maps it
   to its cheapest primitive meeting the floor (Linux: Firecracker; macOS:
   AVF; Windows: HCS — the latter two identically to `Native`). `Native`
   names the platform default and never implies the floor on Linux.
   Superseded in part by release-readiness t7/13, 2026-12-22: `Native` names
   the Linux container tier and is refused on macOS and Windows, so
   `NativeVm` no longer resolves identically to it there. The floor itself
   is unchanged.
   Superseded in part by ADR 0039, 2026-12-27: `Native` names a kind that no
   longer exists and is refused `bad_request` on every platform. A request
   that names no kind gets the virtual machine. The floor is unchanged.
2. **No silent tier movement, either direction.** A `NativeVm` request on a
   host without the tier is a typed refusal naming the remedy — never a
   container launch. A `Native` request never silently upgrades (the VM tax
   is a choice, not a surprise).
   Superseded in part by ADR 0039, 2026-12-27: there is one tier. A `Native`
   request still never becomes a virtual machine: it is refused `bad_request`.
3. **The tier is capability-gated.** The `SandboxLifecycle` allowed-tier
   bound (subset attenuation) decides who may request which tier;
   `recipe_launch` pre-issues at the recipe's declared tier. Under-floor
   requests die at the capability check with the standing denial idiom.
4. **Both tiers stay first-class.** The youki container is not legacy debt:
   KVM-less hosts, Bind-mount recipes, and density workloads are its
   permanent constituency. Retiring it is out of scope for any phase
   without its own ADR.
   Superseded by ADR 0039, 2026-12-27, which is that ADR: proxd starts no
   container, and a Linux host without `/dev/kvm` has no sandbox.
5. **Per-sandbox by construction, three ports, no more.** One mux UDS trio
   per sandbox (52000 control · 52001 egress · 52002 inference); egress and
   inference carry no nonce; the control protocol retains the
   `SandboxControlHello` nonce (on this transport the CID is implied by the
   accepting socket, not hypervisor-stamped — the nonce does real work, as
   on AVF). New control ops extend `SandboxControlFrame.body`, never a
   port; a fourth port needs the standing data-plane justification.
6. **CID hygiene.** The CID allocator is monotonic per daemon lifetime;
   listener teardown precedes any possible reuse. If CIDs ever become
   reusable, the recorded egress/inference handshake trigger fires.
7. **The VMM is reaped, never leaked.** Every exit path (destroy,
   wall-clock, OOM, daemon restart) ends with the VMM process group dead —
   scoped kills only, identity-checked at reconcile.
   *Note (2026-10-26, `owed/release-readiness/t11/01`, PR #762):* `destroy`
   now SIGKILLs the VMM process through its pidfd, not the group; the group
   is the VMM alone (live-guarded), and a jailer re-opens it. The wall-clock
   arm, reconcile and create's pre-registration rollback keep the group
   `killpg`; create's post-registration rollback shares destroy's pidfd close.
   *Note (2026-12-24, #1076): in spike S5 no guest was running. Measured
   2026-12-24 (`owed/release-readiness/t11/16`): the VM of an idle guest ends
   itself about a second after proxd; one whose guest is stuck runs on until the
   next start of proxd.*

## Implementation plan (milestones — each section is the executable spec)

**byzantion/8.0 — ratify + amend (gate; no code).** ADR 0023 Proposed →
Accepted (operator ratification recorded in the ADR header; the ledger
above signed off as the same act). Amend `invariants.md`'s universal
backend-enumeration line ("libcontainer-managed Linux containers or Apple
Virtualization Framework VMs…" gains the Firecracker tier) and Amendment
06's default-backends sentence — the two places the container is pinned as
Linux's only vehicle. The versioning PLANNED row, the byzantion README
phase-8 entry (billing → 9), the decisions README rows (0023 + the 0022
backfill), and the sketch banner land with the PRD authoring commit; 8.0
verifies them coherent. *Exit:* ADR Accepted; docs coherent; zero code.

*Close (recorded 2026-07-16; this ratification commit):* executed as
specified, on the operator's sign-off of the resolved-decisions ledger
(the same act). ADR 0023 **Accepted** (`Ratified: 2026-07-16 —
Ratified-by: Dustin Douglas`, the 0013 header format; the in-body M0-gate
sentence recast to record the act); the decisions README row flipped.
`invariants.md`'s universal backend-enumeration line and Amendment 06's
default-backends sentence now name the Firecracker micro-VM tier — and
gained the HCS Linux-UVM clause neither line acquired at v1.0/phase-12
(the coherence fix, operator-approved at the 8.0 plan review). The sketch
banner and this PRD's own banner flipped Accepted. Coherence verified
against the authoring commit's edits: the versioning `0.20.0` PLANNED row,
the byzantion README phase-8 entry (billing → 9), the decisions README
0022 backfill, futures 0049–0051. Zero code; kinds stay 51; no bump.

**byzantion/8.1 — the backend skeleton + VMM lifecycle (trunk).**
*What lands where:* `crates/proxenos-sandbox/src/backend/firecracker.rs`
(the fourth twin, ~1,500 LOC by precedent) + the two-backend
`registry_impl.rs` composition + `SandboxKind::NativeLinuxVm` +
`SANDBOX_KIND_REQUEST_NATIVE_VM = 3` decode plumbing (the enum value lands
here; 8.3 wires selection semantics) + the daemon Linux wiring block + the
doctor probe. *Resolved shapes (the executor refines; semantics normative):*
the five-PUT lifecycle behind a minimal HTTP/1.1-over-UDS helper; mux trio
bound before `InstanceStart`; control accept loop → `read_bound_control_hello`
→ `accept_control_handshake` with `PeerAttribution{peer_kind: "cid"}`;
`ActiveVm`-shaped state (pgid, cid, gate, supervisor + three listener
tasks); supervisor `wait()`s the child racing the wall-clock; destroy
follows the AVF order (gate, abort tasks, killpg, attribution/nonce sweep,
`Killed{9}`, audit); reconcile per ledger 8. Live tests run on the
**spike-grade guest** (the committed `spike/build-guest.sh` artifacts) —
the production image is 8.2's. *Test matrix:* hermetic (no KVM): lifecycle
state machine against a scripted fake API socket, refusal/probe arms,
handle parse/identity-check unit tests; Odin (env-gated, the AVF live-test
idiom + the nextest serial-sandboxes group): create→exec→destroy, handshake,
orphan-kill (SIGKILL the daemon mid-sandbox, restart, assert reaped+orphaned).
*Milestone non-goals:* production guest, tier capability, data planes.
*Exit:* the round-trip on Odin; hermetic lane green without KVM; the
orphan-kill test.

*Close (recorded 2026-07-17; two commits — the additive kind/wire layer,
then the backend + composition):* landed as specified, with these
as-built refinements. **The hermetic lane exceeded the plan** — a
committed `fc-fake-vmm` stand-in binary (`src/bin/fc_fake_vmm.rs`, located
via `CARGO_BIN_EXE`) binds the API socket and answers `204`, so the FULL
spawn → own-pgid → handle-capture → mux-bind → five-PUT-configure →
killpg-reap lifecycle AND the surviving-VMM reconcile-kill run with NO KVM
on hosted CI (`create_spawns_configures_and_destroy_reaps`,
`reconcile_kills_a_surviving_vmm_process_group` reaping a real SIGKILLed
group). The control-mux wiring is proven hermetically via the rejection
arms (non-hello first frame; a right-id/wrong-nonce hello that reaches the
shared handshake's `pending_nonces` pop) — the happy-path handshake needs
the create-internal nonce and stays the Odin lane, alongside
create→exec→destroy and the daemon-crash orphan-survival case. **Shapes
that firmed up:** the API client is a ~130-line hand-rolled
HTTP/1.1-over-`UnixStream` (`fc_api.rs`, `Connection: close` → read-to-EOF;
no dep); the supervisor OWNS the `tokio::process::Child` and gets a REAL
`wait()` exit signal (no poll), `kill_on_drop(false)` so a crash orphans
rather than kills; `destroy` signals `killpg` and the supervisor reaps; the
egress/inference muxes are bound-then-accept-and-drop until 8.4 (guest-ABI
stability, fail-closed — the NIC-less guest has no other path); a new
`Connection::from_uds_with_cid` (safe — the hybrid-vsock CID is implied by
the mux socket, no `SO_PEERCRED`); a typed `SandboxError::TierUnavailable`
→ the `unavailable` wire code (vs `FeatureUnsupported`'s `bad_request`);
`firecracker_binary` a config-file key (env `PROXENOS_FIRECRACKER_BINARY` ▸
file ▸ PATH default); 8.1 guest artifacts env-sourced
(`PROXENOS_FIRECRACKER_GUEST_{KERNEL,ROOTDISK}`) pending 8.2's embedded
image; the doctor's Linux `virtualization` arm is self-contained (no
backend-crate dep — the Windows-arm precedent; the pinned-version constant
duplicated in lockstep). ZERO new `unsafe`; ZERO new audit kind (stays 51);
ZERO new IPC tag/proto/migration/dep. Gates green on macOS AND Odin
host-native (`tools/fleet/remote-gate`).

*Note (2026-10-26, `owed/release-readiness/t11/01`, PR #762):* `destroy` now
signals and observes the VMM through a pidfd taken at spawn rather than
`killpg` + a bare-PID death poll; the supervisor still reaps. Reconcile keeps
the identity-checked `killpg` (`owed/release-readiness/t11/02`).

**byzantion/8.2 — the production guest image (leaf; parallelizes against
8.1's tail).** *What lands where:* `assets/firecracker-guest/`
(`build-kernel.sh` promoted from the spike + `build.sh` composing the
rootdisk from the base-image pipeline + Containerfile as needed) +
`firecracker_guest_image.rs` (embed, hash sentinel, unpack validation —
the `macos_guest_image.rs` twin) + entrypoint integration.
*Resolved shapes:* kernel config = spike delta + the Landlock-ABI enables
(ledger 6); rootdisk = Debian-trixie base userland + `/sbin/proxenos-init`
trampoline + the x86_64-musl entrypoint (the existing cross-compile), ext4,
RO; cmdline carries `proxenos.sandbox_id/nonce/transport=vsock/env.N/tmpfs.N`
(NO `mount.N` — ledger 11); `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE`
env hatch (the windows-guest precedent — kernel builds don't run at cargo
time). *Test matrix:* hermetic: image module unit tests (sentinel, drift
re-unpack); Odin: the full handshake + `CredentialEnv` delivery/zeroization
+ in-guest MAC stack asserted (the seccomp/landlock probes the container
tests already use, run in-VM), boot budget recorded. *Exit:* hardened-guest
exec with the full handshake on Odin; digests pinned; boot-to-init recorded
against the 2 s budget.

*Close (recorded 2026-07-17; three commits — the MAC-stack arming, the guest
image + daemon flip, then the live lane):* landed as specified, live-proven on
Odin. **The recorded run:** create → vsock handshake-ready in **0.87 s** (well
under the 2 s budget; the 486 MB Debian+Node userland demand-pages, so it stays
close to the spike's 0.68 s minimal guest), `node v24.16.0` runs jailed, and
every in-guest MAC probe passes — all in one VM boot. Guest digests (Odin
`assets/firecracker-guest/build.sh`, linux-6.6.87): `vmlinux`
`d3ecb779…ccf2fd8` (51,000,016 B), `rootdisk.ext4` `87b65e65…1cd51790`
(486,539,264 B), `proxenos-firecracker-guest.tar.zst` `685a4599…962cb5b4`
(114,549,271 B).

**AS-BUILT refinements (flagged per the standing rule):**

- **Ledger 7 was NOT "nearly free."** The plan assumed the full in-guest MAC
  stack was mostly image plumbing. In fact NO VM guest applied seccomp before
  this phase — the container tier's filter is installed by libcontainer from
  the OCI spec, and the entrypoint had zero seccomp code; landlock's
  env-gated pass was inert on every VM path (no backend emitted its env), and
  `no_new_privs` was set nowhere. So the arming is genuinely NEW entrypoint
  machinery: `seccomp_filter.rs` (the new `seccompiler` dep — rust-vmm,
  Apache-2.0/BSD-3, security-review-flagged) + the prelude NNP-set + the
  backend's `proxenos.seccomp=allowlist` token + landlock-env emission.

- **`clone3` → `ENOSYS`, via TWO stacked filters (a blocking bug caught in
  review).** The container tier gives `clone3` an explicit `ENOSYS` (not the
  `EPERM` default) so glibc ≥ 2.34 `pthread_create` falls back to the
  allow-listed `clone`; without it every glibc harness (Node, Claude Code,
  git) aborts at startup — and the name-set lockstep structurally cannot catch
  it (`clone3` is in neither allow-list). `seccompiler` is a two-action model,
  so `apply_allowlist` installs the allow-list filter THEN a `clone3`→`ENOSYS`
  override (install order load-bearing: the override, installed last, wins the
  `ERRNO` tie; its `Allow` default can never re-permit anything). Proven
  behaviorally: `node --version` running in-guest IS the proof (libuv's
  threadpool exercises exactly this path). Guarded hermetically by a forked
  `clone3_returns_enosys_after_arming` test.

- **The applier is `x86_64`-gated, not just `linux`-gated.** The macro's
  `libc::SYS_*` table is x86_64-only (aarch64 lacks `SYS_pause` etc.), and the
  SAME entrypoint is cross-built to aarch64-musl for the macOS AVF guest — so
  `seccomp_filter` + its prelude wiring are `all(target_os="linux",
  target_arch="x86_64")`. The AVF guest never emits the token, so gating it out
  is correct. (CI never cross-builds the aarch64 guest — it uses the empty-image
  hatch — so this surfaced only on a real macOS-guest build.)

- **An 8.1 `fc_api` bug the fake VMM masked (the live lane's first blocker).**
  `fc_api::put` read the HTTP response to EOF, assuming firecracker closes on
  `Connection: close`. The `fc-fake-vmm` stub DOES close, so hermetic tests
  passed; REAL firecracker keeps the API connection open, so the read hung on
  the FIRST successful (204) PUT — create() never reached `/boot-source`. Fixed
  to a framed HTTP read (204/304 → no body; else `Content-Length`; else
  EOF-delimited); guarded by a `put_returns_when_server_keeps_connection_open`
  regression test.

- **The FC landlock RW set is computed tier-locally**, NOT via the container
  tier's `compute_paths`: that helper adds `/run/proxenos` (a real bind-mount
  there) to RW, but on the VM tier the daemon socket + inference are vsock, so
  the backend never creates it and the entrypoint's `PathFd::new` would fail
  fatally on a path that isn't there. FC emits RO=`/`, RW=the tmpfs mounts only.
  (The `/dev/tty` + `/dev/pts` landlock skips seen in the live console are the
  non-fatal best-effort `DEFAULT_WRITABLE_DEVICES` grants — absent in this
  minimal guest, correctly skipped.)

- **The daemon guest-artifact env overrides RETIRED.** The embedded,
  SHA-256-validated image is the daemon's only source (a runtime path override
  would bypass the `.hash` validation); `PROXENOS_FIRECRACKER_GUEST_{KERNEL,
  ROOTDISK}` survive ONLY as live-test inputs (the backend takes plain paths).
  The tier is OFFERED iff the probe passes AND the image unpacked; a Linux host
  without the embedded image gets the tier ABSENT naming the prebuilt hatch.

**Scope honesty:** the `CredentialEnv` post-handshake frame rides the SHARED
`control_host.rs` (host-side-tested + AVF/HCS-live-proven); this lane proves
exec-time env delivery live and leaves the full brokered-credential path to the
8.5 flagship. The recipe/daemon-path e2e (a recipe launching INTO a Firecracker
sandbox) awaits 8.3's tier selection — pre-8.3 there is no request surface that
routes to the FC backend. The live run is backend-direct (env-sourced
artifacts); the embedded-image daemon wiring is compile- + unit-validated (the
`firecracker_guest_image` module tests + the tier-absent gate path).

**byzantion/8.3 — capability-scoped tier selection + recipe wiring.**
*What lands where:* the `SandboxLifecycle` allowed-tier bound
(`proxenos-capabilities`: lattice arm + attenuate + proptest/table in
lockstep), `recipe_launch` threading (pre-issue at the recipe's tier;
Bind × VM-floor refusal BEFORE create), the create-side guards, the seed
generation flip (ledger 12) + `recipe register --tier
<container|separate-kernel>` (the escape hatch + the operator surface),
refusal wiring (`unavailable` naming the doctor finding). *Test matrix:*
hermetic: lattice proptest+table, under-floor denial, KVM-less refusal
(probe stubbed absent), Bind × floor refusal, seed-generation
idempotence/sentinel tests; Odin: recipe-launched Firecracker sandbox
end-to-end, **coexistence** (a youki sandbox and a Firecracker sandbox
alive under one daemon — the acceptance-2 arm), the `--tier container`
re-register path. *Exit:* the seeded `claude-code` recipe launches into a
Firecracker sandbox on Odin; coexistence recorded; every refusal arm
hermetically tested.

*Close (recorded 2026-07-17; seven commits — the capability tier bound + its
required-side wiring, the direct-scoped recipe pre-issue, the tier-aware
mount realization, the seed flip + reseed primitive, the CLI/app surfaces,
the review-fix batch, and this close):* landed as specified with four
AS-BUILT recasts, live-proven on Odin.

**The recorded run (Odin, host-native, one session):** the daemon offered the
tier (probe + the embedded 8.2 image) and the vm-floor reseed reported
`AlreadyNew ×3` (a fresh state dir — the insert generations had already
seeded the flipped builders, the designed same-boot convergence); all three
seeds listed `kind_requested=native_vm`; `--workspace` on the VM-floor seed
refused `bad_request` naming `future/0049`; the seeded launch booted the
guest (~0.97 s console: RO ext4 root, `/sbin/proxenos-init`) and
**established the control channel on `backend="native_linux_vm"`** — the
sandbox ALIVE with `kind=native_linux_vm` — while the setup
`npm install -g` failed `EAI_AGAIN` (EXPECTED at 8.3: the guest is NIC-less
and the egress data plane is 8.4 — DNS fails closed by the no-route posture;
the full provision is 8.5's flagship); `recipe register --name cc-container
--tier container` produced `kind_requested=native` and its launch FULLY
provisioned through the live youki egress (`kind=native_linux`), leaving
**coexistence recorded: `['native_linux', 'native_linux_vm']` concurrently
alive under one daemon** (the acceptance-2 arm + the re-register path in one
move). The hosted-hermetic gate (macOS) AND the Odin host-native
`tools/fleet/remote-gate` both `GATE: PASSED (full)`.

AS-BUILT recasts (flagged per the as-built-beats-staged rule):

1. **The wire is a NEW oneof tag, not a tag-6 swap.** The old `UnitGrant`
   and an empty tiered grant are wire-indistinguishable (both zero bytes),
   so an in-place swap would force empty→ALL decode normalization — making
   "no tiers" unexpressible and silently promoting a future
   attenuate-to-empty (deny-all intent) to grant-all. As built:
   `SandboxLifecycleGrant sandbox_lifecycle_tiered = 26` (the Rust variant
   always encodes there); tag 6 is RETAINED decode-only, a legacy blob → the
   MAXIMAL set — distinguished by TAG, never by overloading empty. No added
   authority (`IssueCapability` is unbounded per ADR 0007 D2 and the pre-8.3
   unit grant was already maximal); the empty set is the lattice BOTTOM
   (destroy/signal's tier-agnostic required transient; no create authority).
2. **Ledger 12's "no Bind mounts" premise was stale; ledger 11's
   `recipe_launch` Bind×floor refusal recast.** Every brokered seed declares
   Workspace/Harness ROLE mounts (host Bind pre-8.3) — a naive flip would
   have refused every seeded launch. As built: role mounts are tier-aware
   (`MountRealization`, computed by the KERNEL caller so `proxenos-recipes`
   stays cfg-free and every arm — refusals included — hermetically tests on
   every CI lane): Linux × `NativeVm` ⇒ guest tmpfs (1 GiB/role,
   VM-ephemeral — the scratch dies with the VMM); everything else keeps Bind
   (macOS AVF virtio-fs — the "semantic no-op" promise holds; HCS keeps its
   recorded skip). The recipe path can never present a Bind to the FC
   backend; the pre-create refusals that remain are a SUPPLIED host path
   (checked FIRST, so a shape nit never masks it) and an ro role mount
   (tmpfs has no ro arm — refusing beats silently widening), both
   `bad_request` naming `future/0049`; the backend's create-time raw-Bind
   refusal stays the non-recipe-caller arm (acceptance-5's two points).
3. **The lifecycle pre-issue moved off the owner template.** `recipe_launch`
   direct-scopes `SandboxLifecycle` attenuated to exactly the recipe's tier
   (decision 1's own wording), as it already direct-scopes `NetworkPolicy`;
   `LifecycleTemplateMissing` is gone.
4. **The flip generation is a RESEED, not a seed — and it knows the seed's
   HISTORY.** `seed_recipes` is insert-only, so
   `default-recipes-vm-floor.seeded` rides the new `reseed_recipes`:
   update-only by the seeds' stable UUIDs, replacing a row IFF it equals a
   KNOWN prior shape (Replaced / AlreadyNew / Skipped-loudly-with-the-remove
   -then-re-register remedy / Absent-never-resurrected). The review caught
   that "today's builder minus the flip" alone would strand pre-v1.0/8.6
   stock installs (the `/work`→`/harness` rename was an in-place builder
   amendment under the same `-v2` sentinel), so claude-code carries the
   reconstructed `/work`-era shape as a second recognized prior;
   pi/opencode postdate the rename.

Also recorded: the interactive-broker AND `recipe register` variants PIN the
container tier (a clone of the flipped base can never silently inherit the
floor; `--tier separate-kernel` is the explicit opt-in, refused ×
`--interactive`); `recipe list`/`get` surface `kind_requested`; `sandbox
create --kind native-vm` is CLI-reachable and an unknown kind is a loud
error; the app labels `native_vm` (the silent future-kind fold removed) —
the full tier-aware launch-pane UX is the operator-inserted **8.4b**
milestone (below), which also resolves the review's app-on-Linux finding;
the youki live-lane drivers launch a container-tier COPY of the seed through
the real tag-80 register (ledger 12's remedy exercised on every run; the
macOS lane launches the seed unedited; the 8.5 FC lane needs a
no-host-paths launch helper — noted on `launchable_recipe_id`); live
coverage of the VM-floor seeded launch is 8.5's recorded flagship by phase
design (this close's Odin run is the interim evidence). The keystone diff
survived a four-lens adversarial review (one confirmed finding — the
`IsolationTier::all()` lockstep guard — fixed in-commit) and the full slice
a 19-agent high-effort review (the `/work`-era reseed miss + five smaller,
fixed in 5.5/6); two pre-existing macOS doc-gate breaks from the 8.1/8.2
commits (cfg-gated intra-doc links) were found by this milestone's gate and
fixed. Kinds stay **51**; the one wire addition is grant-body oneof tag 26;
no IPC tag, no migration, no new dep.
Superseded in part by release-readiness T7f (ADR 0038), 2026-10-20: the
interactive-broker and `recipe register` variants no longer pin the
container tier; every builder requests `NativeVm`
(`every_builder_requests_the_vm_floor`). On Linux the `--tier container`
escape hatch, and any `Native` row, now refuses `unavailable` unless
`allow_container = true` is set under `[sandbox]` in
`<state_dir>/config.toml` (ledger 12's note).

**byzantion/8.4 — the egress + inference data planes.** *What lands
where:* the `_52001`/`_52002` mux accept loops feeding the EXISTING
per-sandbox CONNECT proxy and endpoint dispatch (the egress-proxy diff is
empty — the v1.0/phase-7 rule re-asserted for this phase); env injection
(`HTTPS_PROXY`/`NO_PROXY`, the broker base URL) mirrors AVF; the VM-OOM
classification (ledger 14). *Test matrix:* hermetic: mux-wiring unit
tests, OOM classification from a synthesized `memory.events`; Odin:
in-guest `git clone` allow AND deny arms through the CONNECT proxy (the
v1.0/3.8 E2E shape), a brokered inference call attributed to the sandbox,
an OOM-killed VM classified `MemoryLimitExceeded`. *Exit:* both egress
arms + attributed inference + OOM classification live on Odin.

*Close (recorded 2026-07-17; three commits — the data planes, the VM-OOM
classification, and this live lane + close):* landed as specified,
live-proven on Odin; every exit arm recorded.

**The recorded run (Odin, host-native):** the automated live lane
(`PROXENOS_LIVE_FIRECRACKER_TESTS=1`, real firecracker v1.16.1 + the
Odin-built guest) PASSED all three arms — the 8.2 boot/MAC test unchanged
(handshake 0.88 s), `live_egress_git_clone_allow_and_deny` (a real
`git clone --depth 1` of github.com/octocat/Hello-World through guest
relay → `_52001` mux → the CONNECT proxy with full TLS verification,
content materialized; the out-of-policy gitlab.com clone 403'd at the
proxy with both decisions audited), and
`live_vm_oom_classified_memory_limit_exceeded` (a REAL kernel ceiling
kill: the scope's `memory.max` tightened under a booted guest →
`oom_kill` in `memory.events` → the row AND the
`sandbox.unexpected_termination` audit read `memory_limit_exceeded`).
The daemon-level m84 run (proxd + test-client, fresh state dir, the m83
idiom): the seeded VM-floor `claude-code` launch **FULLY provisioned** —
the setup `npm install` exited 0 ("added 2 packages in 3s") through the
CONNECT proxy on `kind=native_linux_vm`, closing the 8.3 recorded
`EAI_AGAIN` as the before-picture — and an in-sandbox brokered call
through the pump (`ANTHROPIC_BASE_URL=http://127.0.0.1:52002`, model
`proxenos/default`) was served by the registered vLLM pool
(`gpt-oss-120b-vllm` via the ONE model rewrite), replying the single
word `proxenos` in 1.6 s, with **`route.decided` attributed
`actor_sandbox=<the FC sandbox>`** — structural attribution through the
per-VM mux, no handshake. Both platform gates `GATE: PASSED (full)`
(macOS hosted-hermetic + Odin host-native `remote-gate`).

As-built notes (small, no spec recast): the ONE egress-module edit is
the cfg attribute widening `serve_vsock_connection` to Linux (zero
proxy-logic change — the empty-diff rule holds); the FC data-plane gates
reuse one flag pair (`egress_wired` feeds env + policy registration +
the loop choice; `inference_wired` feeds env + `sink.open` + the loop);
an unwired dep or ungated sandbox keeps the 8.2 drop loop (fail-closed).
The OOM half required the FLAGGED dep declaration the deps rider
anticipated: `nix = "=0.29.0"` (default-features off, already in
Cargo.lock via libcgroups — zero new compiled code) because libcgroups'
public `add_task` takes `nix::unistd::Pid` and re-exports nothing. The
ceiling is `memory_bytes + 32 MiB` headroom (`VMM_MEMORY_OVERHEAD_BYTES`
— the balloonless VMM's RSS is monotone and guest page cache faults ~all
guest RAM, so an exact ceiling would host-kill healthy IO-heavy guests);
consequently NO in-guest workload can trip the host kill by design — the
live OOM arm tightens the live scope host-side (in-guest exhaustion is
the guest kernel's OOM killer, `future/0011` pt 2's own observation).
Cgroup placement failure DEGRADES loudly (WARN; guest RAM stays capped
by `mem_size_mib`; no OOM classification) — never a create failure (the
hermetic CI lane has no session bus; 8.1–8.3 hosts keep running).
Promotions at their second user: `read_oom_kill_count` → pub(crate),
the `/proc/<pid>/cgroup` parse → `backend/mod.rs`. Kinds stay **51**
(`memory_limit_exceeded` is the existing discriminant); no IPC tag, no
proto field, no migration.

*As-built note, 2026-12-23 (#1055): proxd now asks the user's systemd itself
for the VMM's scope, over the `dbus` crate, and `nix` is no longer a direct
dependency. A placement that fails before systemd is asked still degrades as
above. From the request on, a failure refuses the create, as it has since
`future/0085`; a request that times out and a scope without its limits
within 5 s are such failures. A proxd that runs as root, which is
unsupported, places no VMM and warns at each create.*

**byzantion/8.4b — the app tier-aware launch UX** *(inserted at the 8.3
close — the operator's call: the app work the 8.3 mount realization makes
necessary, kept out of 8.3's scope).* *What lands where:* the app's launch
pane becomes tier-aware — for a `native_vm` recipe it SKIPS the
workspace/harness folder pickers (the roles are guest tmpfs; a supplied
host path is the resolve_launch `bad_request` refusal, which today the
pane would hit on Linux) and says so in plain language (the
friendly-UI-explanations rule); the recipes pane renders the
`native_vm` label 8.3 already wired (+ any pane copy the tier needs).
Svelte-runes-only; ts-rs codegen drift-checked; no daemon change of any
kind. *Test matrix:* `svelte-check` + the app job; a manual Linux
launch-pane drive of the seeded VM-floor recipe (create reaches
`TierUnavailable`/success rather than the host-path refusal). *Exit:* the
seeded VM-floor `claude-code` launches from the app pane on a
Firecracker-capable Linux host without hand-edits.

*Close (recorded 2026-07-17; one commit — the app change + this close):*
landed as specified, with ONE as-built recast (flagged per the as-built
rule): **the picker skip is PLATFORM-CONDITIONED, not kind-only** — the
tmpfs realization is Linux × `native_vm` (the kernel's mount-realization
arm in `recipe_launch.rs`); on macOS/Windows the SAME VM-floor recipe
rides AVF/HCS with Bind mounts and host paths REQUIRED, so an
unconditional skip would have broken the macOS launch flow. The pane
learns the platform via a new `host_os` app-core command
(`std::env::consts::OS` — the `host_memory_total` precedent; no
plugin-os, no permission change, and the app is a UDS-only local client
so its OS is the daemon's). What landed: the skip predicate
(`hostPlatform === "linux" && kind_requested === "native_vm"`) gates the
pickers, `launchReady`, and the submitted mounts (empty — the 8.3
`recipe launch --workspace`-optional precedent; validation stays
daemon-side, one enforcement point); the dialog explains the tier in
plain language and renders each role's `role → guest_path` row as
"VM-private scratch (starts empty)" in the slot the pick-row occupies
(filled, not collapsed — no-CLS); the recipes table gains the
**Isolation** column (container / micro-VM / wasm; unknown verbatim —
the 8.3 DTO map delivered the string, the pane column is this
milestone's work); the sandboxes table folds `native_linux_vm` →
micro-VM (+ `native_linux` → container, `native_windows_vm` → HCS VM)
beside the existing AVF fold; the launching placeholder copy is
platform-generic ("a VM boot"). The `TierUnavailable` arm needs no pane
work — launch failures already surface the daemon's typed message
verbatim through the job-failure banner. (Correction, 2026-12-28: they
did not. The app cleared that banner before it was drawn, until #1149, so
the arm did need pane work.)

**The recorded drive (Odin, 2026-07-17):** the working tree's app (the
distrobox-built release `proxenos-app`) against a fresh-state proxd (the
m84 idiom: `systemd-run --user`, `PROXENOS_FIRECRACKER_BINARY`, the
embedded prebuilt FC guest), driven under a scripted Xvfb/xdotool
harness in the `proxenos-build` distrobox with a screenshot at every
step: Connect → the Recipes pane shows all three seeds **micro-VM** →
Launch `claude-code` opens the dialog with the scratch explanation,
both roles as VM-private scratch, NO pickers, Launch ENABLED with zero
paths → submit → the placeholder row → the live sandbox row
`claude-code-21538641 · micro-VM · 4 GB · 2.0 cores` with
Attach/Destroy (the async job completes only on full provision; guest
boot ~1.0 s, control channel on `native_linux_vm`, the setup npm
install in-guest) → Destroy from the pane back to "Nothing running".
The exit arm holds: the seeded VM-floor `claude-code` launched from the
app pane on a Firecracker-capable Linux host with zero hand-edits.
Checks: `svelte-check` 0 errors; ts-rs bindings ZERO drift; the full
macOS gate green; the Linux desktop-half compile proven by the same
distrobox AppImage build. NO daemon change of any kind (kinds stay
**51**; no IPC tag, no proto, no migration, no dep, no permission).

**byzantion/8.5 — the m85 capstone: the recorded flagship (merge gate) +
close.** The one-session recorded run on Odin, `results/M8.5.jsonl`
(deferred-never-masks-pass): **(a)** the seeded `claude-code` recipe →
Firecracker sandbox → interactive-grade `claude -p` through the per-sandbox
inference channel → the daemon → a local engine (vLLM `gpt-oss-120b` or LM
Studio — executor's call at run time) → a reply, with `route.decided`
attributed to the sandbox (the M12.6b transcript-block format goes in this
section's close text); **(b)** coexistence live (a youki sandbox concurrent);
**(c)** the KVM-less refusal arm (binary path stubbed away) + the
Bind × floor refusal recorded; **(d)** orphan-kill under a real daemon
crash; **(e)** the gate green on BOTH lanes (hosted hermetic no-KVM +
Odin host-native `tools/fleet/remote-gate`). Then the close: staged
annotations applied (below), `0.20.0` bump + CLAUDE.md citation in the
closing commit, the versioning row's PLANNED marker dropped, the README
phase-8 entry flipped CLOSED. *Exit:* the phase close.

*Close (recorded 2026-07-17; two commits — the milestone close [test-support
lane + the committed runner + the recorded run], then the phase close):*
landed as specified, with these as-built refinements (flagged per the
standing rule):

1. **The in-gate FC exercise was tried and REVERTED.** A
   `FLEET_FIRECRACKER_GUEST_IMAGE`/`_BINARY` remote-gate hook (the
   `FLEET_BASE_IMAGE` precedent) made EVERY proxd-spawning hermetic test
   unpack the ~540 MB guest into /tmp at daemon startup; the gate's
   concurrency exhausted Odin's 16 GiB tmpfs (24 ENOSPC failures). The hook
   is gone — `remote-gate` carries the warning comment instead — and the FC
   live arms are `tools/m85/run-odin.sh`'s job (ONE nextest invocation per
   arm, env set there). The gate's FC posture is unchanged from 8.4:
   tier-absent hermetic (the refusal test runs; the live tests self-skip).
2. **The launch-or-skip response tail is shared** (`launch_body_or_skip`),
   and the FC lane launches through the new
   `recipe_launch_no_host_paths_or_skip` (mounts submitted EMPTY — the 8.4b
   app-pane shape; `bad_request` stays a loud failure, only
   `internal`/`unavailable` self-skip). The shared broker driver dispatches
   by kind (`recipe_launch_for_kind_or_skip`) and gained the M12.6b
   transcript opener; the youki container-copy remedy path is untouched.
3. **The orphan arm's reason assertion is EXACT** (`daemon_restart`, not
   the youki test's three-way tolerance): on this tier the reason doubles
   as the survival proof — `daemon_restart` is reconcile's alive-survivor
   branch, so recording it proves the VMM outlived the daemon SIGKILL
   (spike S5) before the identity-checked `killpg` reaped it.
   *Note (2026-12-24, #1076): in spike S5 no guest was running. Measured
   2026-12-24 (`owed/release-readiness/t11/16`): the VM of an idle guest ends
   itself about a second after proxd; one whose guest is stuck runs on until the
   next start of proxd. The reason `daemon_restart` is written for every row and
   does not prove that the VM survived.*

**The recorded run (Odin, host-native, one session —
`tools/m85/run-odin.sh`; record `results/M8.5.jsonl` [both lines kept: the
trial with gates deferred, then the definitive PASS on 10/10 criteria],
per-arm transcripts beside it; deferred-never-masks-pass is MECHANIZED in
the runner — a `skipping <test>` marker forces `status:"deferred",
pass:false`):**

- **(c) refusals** (3.1 s, hermetic — the binary path stubbed to a
  nonexistent file, deterministic on any Linux host): with host paths
  supplied, `bad_request` — "host path supplied for a role realized as
  guest tmpfs under the micro-VM tier; host-visible mounts are
  docs/future/0049" (raised BEFORE the tier check); bare launch,
  `unavailable` — "the separate-kernel (micro-VM) tier is not offered by
  this daemon: firecracker binary not runnable at … (install per
  docs/decisions/0023-evidence/spike/get-firecracker.sh, or set
  `firecracker_binary` in config.toml / PROXENOS_FIRECRACKER_BINARY)" —
  the typed refusal naming the probe finding AND the remedy, never a
  container downgrade.
- **(d) orphan-kill** (4.4 s): the VMM `fc_2148512_12422045` SURVIVED the
  proxd SIGKILL (spike S5, live); the restarted daemon's
  `reconcile_at_startup` identity-checked the persisted handle and
  `killpg`ed the group; row `orphaned`, `sandbox.orphan_reconciled`
  `reason=daemon_restart` (the alive-survivor branch — the survival proof),
  chain valid.
  *Note (2026-12-24, #1076): in spike S5 no guest was running. Measured
  2026-12-24 (`owed/release-readiness/t11/16`): the VM of an idle guest ends
  itself about a second after proxd; one whose guest is stuck runs on until the
  next start of proxd. The reason `daemon_restart` is written for every row and
  does not prove that the VM survived.*
- **(b) coexistence** (9.3 s): `d8ff88ac…` (`native_linux_vm`) +
  `3f184003…` (`native_linux`) alive under ONE daemon, concurrency proven
  by an exec SERVED IN EACH while both ran; two `recipe.launched` audits,
  chain valid — acceptance #2 re-confirmed live.
- **(a) THE FLAGSHIP** (11.0 s end-to-end) — the M12.6b transcript block:

  Host: Odin (Bazzite 44, AMD 9950X3D), `/dev/kvm` 0666 (udev default),
  firecracker v1.16.1 (`~/fc-spike/bin`), the embedded FC guest
  (`685a4599…`, linux-6.6.87). Backend: the local **vLLM**
  (`http://127.0.0.1:8000/v1`, keyless), model `gpt-oss-120b-vllm`
  (auto-detected from `/v1/models`, left UNCLASSIFIED — the
  zero-operator-action shape). The env-gated test
  `live_fc_recipe_launch_claude_code_broker_vllm` in
  `crates/proxenos-daemon/tests/integration/recipes_live_e2e.rs` (gates
  `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_VLLM_TESTS`/`_MODEL`).

  The sequence: register vLLM (tag 70) → the daemon's probe discovers the
  pool → the SEEDED VM-floor `claude-code` recipe launched UNEDITED with NO
  host paths (GuestTmpfs realization) into a Firecracker micro-VM →
  `npm install -g @anthropic-ai/claude-code` through the CONNECT egress →
  in-guest broker env `ANTHROPIC_BASE_URL=http://127.0.0.1:52002` + the
  alias → `claude -p 'Reply with exactly the single word: proxenos'`
  brokers over the per-sandbox inference mux → daemon endpoint → vLLM.

  Recorded result:

  ```
  live_fc_recipe_launch_claude_code_broker_vllm: vLLM pool 19774f87-… for gpt-oss-120b-vllm discovered (left unclassified)
  live_fc_recipe_launch_claude_code_broker_vllm: launched sandbox f82bfb94-2e59-4060-b0e4-cfbbd9c70223 (kind native_linux_vm)
  live_fc_recipe_launch_claude_code_broker_vllm: npm install -g @anthropic-ai/claude-code OK
  live_fc_recipe_launch_claude_code_broker_vllm: in-guest claude 2.1.214 (Claude Code)
  live_fc_recipe_launch_claude_code_broker_vllm: in-guest env carries the translated pump address + the alias
  live_fc_recipe_launch_claude_code_broker_vllm: claude (brokered, local vLLM) replied: proxenos
  live_fc_recipe_launch_claude_code_broker_vllm: route.decided sandbox:f82bfb94-… → alias proxenos/default → pool 19774f87-… ✓
  test result: ok. 1 passed; 0 failed; finished in 10.98s
  ```

  The `route.decided` evidence: `requestor_context = sandbox:f82bfb94-…`,
  `outcome = decided`, `target = proxenos/default` (the seeded `Any`
  alias), `resolution = alias`, `selected_pool_id =` the vLLM pool — the
  response provably came THROUGH the daemon. Engine choice: vLLM was the
  executor's call (the m84 + `0.19.1`-flagship precedents; 32k context
  clears Claude Code's ~20k system prompt); the LM Studio alternate test
  ships beside it, same drive.

- **(e) gates** — hosted hermetic no-KVM: `GATE: PASSED (full)` (macOS,
  2026-07-17); Odin host-native `tools/fleet/remote-gate`: `GATE: PASSED
  (full)` (2026-07-17); both recorded in the JSONL as evaluated criteria
  (`--gate-hosted=pass --gate-odin=pass`).

The 8.5 milestone diff itself is test-support + tooling only: ZERO new
`unsafe`; ZERO new audit kind (stays 51); ZERO new IPC
tag/proto/migration/dep in this milestone. Coexistence re-confirms
acceptance #2 live; acceptance #1 (the merge-gate flagship) and #10 close
with this run — #10 with an as-built recast (flagged per the standing
rule): the criterion's "the wire diff is exactly the one enum value" was
the kickoff's pre-8.3 phrasing; the verified phase-wide wire diff is the
sandbox.proto enum value PLUS the tag-26 `sandbox_lifecycle_tiered` grant
surface recorded at the 8.3 close (its as-built #1) — both append-only,
kinds stay 51, no new IPC RPC tag, no migration. **The phase close.**

## The Odin runbook (byzantion/8.x prerequisites — the load-bearing dev-loop facts)

- Odin = `dustin@odin` (Bazzite 44, AMD 9950X3D 16C/32T, 30 GiB;
  `tools/fleet` `FLEET_LINUX_HOST`). `/dev/kvm` is **0666 by udev default**
  (`50-udev-default.rules` `static_node=kvm`) — no group work needed there;
  the 0660-distro story is the doctor's to surface, not Odin's.
- Firecracker is NOT packaged: install per
  `docs/decisions/0023-evidence/spike/get-firecracker.sh` (pinned release +
  published-checksum verify). v1.16.1 is the spike-validated pin.
- The guest builds via podman (`debian:trixie-slim`; the kernel compile is
  ~3–4 min at `-j32`, dominated by the source fetch on first run). SELinux:
  keep the `:z` volume relabels (the standing Fedora-family gotcha).
- A vLLM container (`vllm-gptoss` quadlet, loopback-only, ~75 s warm start)
  and LM Studio live on Odin — the flagship's backends. Don't disturb the
  quadlet; it autostarts OFF.
- Leaked-VM cleanup between test runs: `pkill -g <pgid>` per handle, or
  bluntly `pkill -f 'firecracker --api-sock'` — then verify with
  `pgrep -af firecracker` in a SEPARATE command (the exit-144 wrapper gotcha
  from the youki cleanup applies to any pkill chain).
- The live tests are env-gated and serialized (`serial-sandboxes`); don't
  run two full gates on the box at once (the standing rule).

## Testing strategy

- **Hermetic (hosted CI, both lanes — no KVM anywhere):** the lifecycle
  state machine against a scripted fake API socket; probe/refusal arms with
  the probe stubbed; the tier-bound lattice proptest (1024 cases) + table
  twins; seed-generation sentinels; image-module sentinel/drift tests;
  handle parse + identity-check; OOM classification from synthesized
  `memory.events`. The `linux` `--workspace` gate stays green with no
  KVM/firecracker present — the tier's absence is a first-class tested
  state, not a skip.
- **Odin devbox (env-gated live, the AVF-idiom gate + serial-sandboxes):**
  create→exec→destroy; the full handshake + credential delivery; the
  in-guest MAC probes; egress allow/deny; attributed inference; OOM;
  orphan-kill; coexistence; the recipe path. Driven via
  `tools/fleet/remote-gate` / `remote-sh`.
- **Recorded-live (8.5):** `results/M8.5.jsonl`, deferred-never-masks-pass;
  the transcript block lands in the 8.5 close text.

## Acceptance criteria

1. The recorded flagship on Odin — in-sandbox Claude Code → inference
   channel → daemon → local engine, `route.decided` attributed to the
   Firecracker sandbox (8.5) — **the merge gate**.
2. Coexistence: a youki sandbox and a Firecracker sandbox concurrently
   alive under one daemon; a Bind-mount recipe stays youki-tier (8.3/8.5).
   Superseded by ADR 0039, 2026-12-27: there is no second tier to coexist
   with. The recorded runs stand; their test is gone, and
   `live_fc_two_micro_vms_serve_side_by_side` runs two micro-VMs instead.
3. KVM-less/binary-less hosts: the typed `unavailable` refusal + doctor
   surfacing; the hermetic lane proves the tier's absence is green (8.1/8.3).
4. Control-plane parity over `_52000`: exec/attach/signal/destroy +
   `CredentialEnv` delivery with zeroization, through the shared
   `control_host.rs` with zero control-frame changes (8.1/8.2).
5. RO rootdisk enforced (`EROFS`); tmpfs writable; Bind × VM-floor refused
   at `recipe_launch` AND at create (8.2/8.3).
6. Egress is CONNECT-only over `_52001` with the allow AND deny arms
   recorded; the inference channel exists iff `proxenos://broker`; the
   guest is NIC-less (8.4).
7. Orphan-kill: a daemon crash leaves no VMM alive after restart —
   identity-checked scoped kill, rows `Orphaned`/`daemon_restart` (8.1).
8. VM-level OOM classified `MemoryLimitExceeded` (8.4).
9. The tier bound rides the `Attenuable` lattice with proptest + table in
   lockstep; under-floor requests refused via the standing denial idiom
   (8.3).
10. Gates green on BOTH lanes (hosted hermetic; Odin host-native full
    gate); audit kinds **51**; the wire diff is exactly the one enum value
    (8.5 verifies).
11. Guest kernel + rootdisk digest-pinned and SHA-256-validated at unpack;
    the boot budget recorded against 2 s (8.2).
12. The Firecracker binary pinned + doctor-verified; the install runbook
    documented (8.1).

## Risks and open questions

- **The two-backend composition is the phase's real novelty** — every
  prior backend hid behind a per-target alias. The risk is scope creep into
  a general backend-registry refactor; the tripwire below guards it.
- **Seed-flip UX on tier-less Linux hosts** (ledger 12's recorded
  consequence): the refusal must name the remedy crisply or out-of-box
  Linux feels broken. Mitigation: the doctor line + the error text carry
  the same two remedies; 8.3's exit includes reading both cold.
- **Kernel-pin maintenance** joins the standing image-pin set (base image,
  AVF guest, Windows guest) — a fourth artifact to rebuild on CVE-class
  kernel events. Accepted; the deterministic build keeps it one-command.
- **firecracker version drift**: the API surface the backend uses is five
  stable PUTs; the doctor pins the version line to keep drift visible.
  Upstream's release cadence is the revisit input at each phase boundary.
- **Scope-creep tripwire:** ANY work toward host-visible shares
  (virtiofsd, block-sync, copy-in/out), VM pooling, jailer adoption, or a
  `dyn` backend trait ⇒ stop and record; those are `future/0049`/the
  named non-goals, not this phase.
- **Open (deliberately deferred, recorded):** the `--tier` flag's exact
  CLI shape (flag vs kind string) is the executor's at 8.3; the flagship
  engine choice (vLLM vs LM Studio) is the executor's at 8.5.

## Staged annotations (applied at the named close; recast as-built per the standing rule)

- **8.0:** `invariants.md` universal backend-enumeration line; Amendment 06
  default-backends sentence; ADR 0023 → Accepted. (The README/versioning/
  banner/index edits land with the PRD authoring commit.)
- **8.1:** `invariants.md` gains the tier's reconcile line (kill-based,
  identity-checked — the one rule that diverges from the VM-twins' pure
  orphaning); CLAUDE.md checklist one-liner for the new backend.
- **8.3:** `invariants.md` capability section gains the allowed-tier-bound
  line (append-only lattice discipline); the recipe section gains the
  Bind × floor refusal line.
- **8.5 (close):** the NEW `invariants.md` section "Linux micro-VM sandbox
  — Firecracker backend" (the Windows-section twin: full normative text;
  this PRD's contract section is its seed); CLAUDE.md status snapshot +
  checklist; `versioning.md` PLANNED marker dropped; byzantion README
  phase-8 CLOSED; `future/0011` point 2 gains the Linux-arm-discharged
  note; `future/0007` gains the kernel-config-carrier note.

## What this phase does NOT cover

Host-visible Bind mounts under the micro-VM tier (`future/0049` — youki
carries Bind recipes; Cloud Hypervisor is the recorded revisit path), the
jailer (density/review trigger), gVisor (`future/0050`), aarch64-linux
guests (`future/0051`), VM pooling/pre-warm (no stub — record numbers
first), bundling the firecracker binary (release engineering), the Landlock
ratchet code (`future/0007` — config-only rides), AVF in-guest-seccomp
parity (`future/0011` point 1), WSL2 micro-VMs, and any billing work —
billing is byzantion/phase-9, shifted at this kickoff (the third shift).
