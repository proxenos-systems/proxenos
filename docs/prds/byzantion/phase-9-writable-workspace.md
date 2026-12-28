# PRD: byzantion/phase-9 — Writable workspace across the board (host-visible writable role mounts on all four backends: Firecracker 9p-over-vsock, HCS Plan9 + the VHDX rootdisk, the audited mount record)

> **Status: CLOSED** (2026-07-22, `0.21.0`) — all twelve milestones closed
> (9.0–9.11, NONE dropped — the droppable 9.9/9.10 VHDX half and the
> droppable 9.11 axis all landed); the merge gate held on both recorded
> flagships (`results/M9.6.jsonl` Odin + `results/M9.10.jsonl` Mjolnir) plus
> the 9.2 twins. Scope authored 2026-07-20. [ADR
> 0026](../../decisions/0026-writable-host-mounts-across-vm-tiers.md) is
> **Accepted** (ratified at byzantion/9.0, 2026-07-20 — the ADR-0023
> pattern: operator sign-off on the resolved-decisions ledger below WAS the
> PRD greenlight AND the ratification act). Billing shifts **9 → 10** (the
> fourth such shift; the README records the lineage). Milestones follow the
> executable-spec pattern (each milestone section is the spec the
> implementation session executes; close texts append inline).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> ADR 0026 (the durable decisions this phase implements),
> [`future/0049`](../../future/0049-firecracker-host-shares.md) +
> [`future/0037`](../../future/0037-windows-guest-vhdx-rootdisk-host-shares.md)
> (the two gap-trackers this phase discharges), `invariants.md` "Sandboxing"
> (the universal rules) + "Tier-aware role mounts" (byzantion/8.3 — the seam
> this phase relaxes) + "Linux micro-VM sandbox" + "Windows native sandbox"
> (the two sections this phase amends),
> `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` (the SHIPPED
> writable-share model — rw virtio-fs since v1.0/phase-4; this phase's twins
> imitate it, never modify it), `backend/firecracker.rs` (the Bind refusal
> at the create-mount loop; the mux-trio bind-before-start pattern the 9p
> listeners extend), `backend/native_windows_vm.rs` (the recorded
> `Mount::Bind` skip this phase makes loud, then real),
> `crates/proxenos-agent-entrypoint/src/linux.rs::mount_shares_from_cmdline`
> (the guest seam gaining the ONE new branch),
> `crates/proxenos-recipes/src/launch.rs` +
> `crates/proxenos-kernel/src/recipe_launch.rs` (the `MountRealization`
> seam), `proto/audit_events.proto` (the two payloads gaining mount
> records).
> **Prior-art basis (the honest divergence from the spike-before-PRD
> precedent):** phase-8's PRD was authored on a recorded GO spike; this PRD
> is authored on **verified prior art** — the hcsshim/LCOW source (the HCS
> Plan9 device shape, the single-port/aname model, the guest 9p-over-hvsock
> mount recipe, the initrd-less SCSI VHD boot — all read from
> `microsoft/hcsshim` main, 2026-07-20), the `p9` crate (google/rust-p9 —
> crosvm's server; **AS-BUILT, byzantion/9.3**: the crate does NOT clamp
> `..`/symlinks — it relies on an external minijail, so our per-thread
> landlock is the sole confinement, see the writable-mount contract clause
> 4), and this repo's own
> shipped AVF rw-share path. The remaining unknowns are **named in-phase
> spike arms** (S1 static-shares, S2 SDDL bind, S3 the Windows semantics
> matrix, S8 FC `cache=mmap` exec — each with a recorded fallback in the
> ledger), run at the earliest milestone that can host them — so the
> ledger sign-off remains meaningful.
> **Sequencing:** 9.0 (ratify + amend) gates everything. 9.1 (groundwork)
> is the trunk. The Linux arc (9.3 → 9.4 → 9.5 → 9.6) and the Windows arc
> (9.7 → 9.8 → 9.9 → 9.10) parallelize after 9.1; 9.8 additionally needs
> 9.4's guest branch; 9.2 (the RO→RW live gap-fill) is independent after
> 9.1. The Mjolnir S1–S3 probes run as a manual spike as early as possible
> — they are the only findings that could redirect the Windows approach.
> 9.11 (the capability attenuation) is deliberately last and **droppable**.
> Odin is the Linux truth box; Mjolnir the Windows one — live validation
> serializes per box.
> **Version:** NO bump during the phase (bump-at-close only). Close
> version: **`0.21.0`**.

## Phase summary

Standing commitments this phase inherits:

1. **The recipe layer has been writable-aware since v1.0/phase-4** —
   `RecipeMount { role, guest_path, read_write }`; every seeded harness
   recipe declares `/workspace` and `/harness` read-write, because the
   sandbox rootfs is read-only everywhere and everything a harness writes
   must land on a writable mount. Two backends honor it fully: youki (rw
   OCI bind + the landlock RW set) and AVF (rw virtio-fs shares,
   host-enforced RO for ro binds). This phase adds **zero recipe-schema
   change** — it makes the declaration true on the other two backends.
2. **The gaps are recorded, not discovered.** `future/0049`: Firecracker
   has no virtio-fs, deliberately — `Mount::Bind` is a typed refusal and
   VM-floor role mounts realize as 1 GiB guest tmpfs (byzantion/8.3), so
   the default Linux harness launch has no host workspace. `future/0037`:
   the Windows backend silently DROPS `Mount::Bind` — the app's launch
   pane collects folder picks on Windows and they vanish (a live bug this
   phase first makes loud, then fixes).
3. **Cross-cutting debt rides along**: no audit payload records mounts (a
   writable host mount is the most host-consequential thing a create
   does); the `Mount::Bind` docstring in `spec.rs` promises a
   `writable_mounts` capability attenuation that was never built; and no
   live test anywhere exercises a writable host bind — the two working
   backends are proven RO-only.
4. **The VM boundary stays the isolation; RO stays the posture.** Rootfs
   read-only on every backend, writable space only via declared mounts;
   per-backend RO enforcement semantics are stated (not assumed) in the
   contract section below.

The phase lands writable workspaces in eleven moves plus a gate: **(9.0)**
ratify ADR 0026 + amend the standing docs; **(9.1)** groundwork — the
audited mount record on both payloads, the docstring fix, the Windows
silent-drop → typed refusal; **(9.2)** the RO→RW live gap-fill on the two
working backends; **(9.3)** the Firecracker 9p server (the `p9` crate
in-daemon, port-per-share listeners on 52003–52006); **(9.4)** the shared
guest side — 9P kernel configs + the ONE new `proxenos.mount9p.<i>`
entrypoint branch serving FC vsock AND HCS HvSocket; **(9.5)** the
realization seam goes per-launch (paths supplied ⇒ host shares; empty ⇒
the 8.3 tmpfs scratch, preserved) + the app's pickers un-gated on Linux;
**(9.6)** the recorded FC flagship with a real writable workspace + the
benchmark arm that rewrites `future/0049`'s Cloud-Hypervisor trigger into
a measured threshold; **(9.7)** the HCS Plan9 device + share wiring;
**(9.8)** the Windows guest kernel + the decisive Mjolnir semantics
matrix; **(9.9)** the VHDX rootdisk (the fat-initramfs retirement);
**(9.10)** the recorded Windows flagship on the VHDX guest with a
workspace share + the `future/0037` close; **(9.11, droppable)** the
`SandboxLifecycle` writable-mounts attenuation. Close at `0.21.0`.

## Goals

1. **Host-visible writable role mounts on the Linux VM tier**
   (byzantion/9.3–9.6): a per-sandbox 9P2000.L server in the daemon (the
   `p9` crate) serving the declared host directories over the existing
   Firecracker hybrid-vsock substrate — new mux listeners `_52003+i`
   bound before `InstanceStart`, exactly the 52001/52002 pattern;
   Firecracker itself unmodified.
2. **Host-visible writable role mounts on the Windows tier**
   (byzantion/9.7–9.8): `Mount::Bind` realized as HCS Plan9 shares —
   host-served (vp9fs in vmwp), single port 564, aname-multiplexed,
   `LinuxMetadata` flags, scoped SDDL (never World) — the hcsshim/LCOW
   model on the backend we already have.
3. **One shared guest branch** (byzantion/9.4): the
   `proxenos.mount9p.<i>=<port>:<aname>:<guest_path>:<ro|rw>` token family
   + one entrypoint branch (dial AF_VSOCK, `mount -t 9p` with
   `trans=fd`) serving both new backends; the existing virtiofs token
   family untouched — AVF is wire-identical before and after.
4. **The VHDX rootdisk** (byzantion/9.9–9.10): the full `future/0037`
   production-hardening half — RO ext4-in-VHDX on the existing
   deterministic pipeline, the SCSI attachment, the initrd-less
   `root=/dev/sda ro` boot (hcsshim-proven), restoring the RO-root
   posture on Windows and retiring the fat-initramfs RAM tax.
5. **The audited, honest mount contract** (byzantion/9.1–9.2): a
   `MountRecordProto` on `sandbox.created` (backend truth) and
   `recipe.launched` (launch intent) — append-only fields, kinds stay
   **51**; the `spec.rs` docstring rewritten to reality; writable-bind
   live twins on youki and AVF filling the RO-only coverage gap.
6. **Recorded flagships with real workspaces on every platform**
   (9.6 + 9.10 — jointly the merge gate): in-sandbox Claude Code editing
   a host-visible workspace, guest-written files observed on the host and
   vice versa, `route.decided` sandbox-attributed; plus the 9p benchmark
   arm whose numbers set the Cloud-Hypervisor revisit threshold.

## Non-goals (each with its recorded trigger)

- **Cloud Hypervisor / virtio-fs on Linux** — 9p-over-vsock keeps the
  just-shipped Firecracker investment intact and needs no VMM change;
  virtio-fs is faster but costs a VMM swap + virtiofsd sidecar lifecycles.
  `future/0049` stays open, **recast at 9.5** from "no host shares" to
  "9p perf ceiling": trigger = the 9.6 benchmark exceeding the recorded
  threshold on real harness workloads (numbers first, per the
  VM-pooling precedent).
- **Arbitrary guest mountpoints** — role mounts land on the pre-baked
  `/workspace` `/harness` `/scratch` dirs on every VM guest (the shipped
  AVF constraint: an RO root cannot mkdir at boot). Trigger: a harness
  needing a non-role guest path (would need a writable-root overlay —
  the recorded AVF deferral, unchanged).
- **RO 9p shares on Firecracker** — the `p9` crate has no server-side RO
  mode and the guest is root-in-its-own-kernel (a guest `MS_RDONLY` is
  remountable), so `Bind { readonly: true }` stays a typed refusal on the
  FC tier (per-backend RO semantics are in the contract below; both
  seeded roles are rw, so nothing shipping needs it). Trigger: an actual
  ro-role VM recipe; the recorded path is a small upstream rust-p9 RO
  patch, not a wrapper.
- **A sidecar-isolated 9p server** — in-daemon is the v1 shape (the
  daemon already terminates guest-controlled streams on this exact mux:
  egress CONNECT, inference HTTP), now with a per-thread landlock
  restriction as the fs boundary (byzantion/9.3 as-built). Trigger: a
  security review demanding blast-radius reduction. **The value is
  specifically a *landlocked* sidecar**: an unconfined same-uid sidecar
  buys ~nothing under the rootless posture (a same-uid process already
  reads `$HOME` — mesh keys, the sqlite store), and the landlocked
  sidecar's only remaining delta over the shipped per-thread landlock is
  **address-space isolation** (memory-corruption RCE containment — the
  unlikely class in a memory-safe crate). Precedent: crosvm runs this same
  server inside a minijail-ed process, so the in-daemon placement is *less*
  confined than the crate's home, partially recovered by the thread
  landlock. The recorded path is the landlocked sidecar process per share
  root, not built.
- **A daemon-served 9p on Windows** — the host's vp9fs serves; we add no
  server. Trigger: ONLY if S1–S3 disqualify the platform server (the
  fallback ladder is in the risk table; a daemon-served 9p over HvSocket
  mirroring the FC shape is the last rung).
- **More than 4 shares per sandbox** (`MAX_P9_SHARES = 4`) — two roles
  ship; 4 leaves headroom without unbounded listener fan-out. Trigger: a
  recipe schema with more mount roles (`config_files`' own trigger).
- **The `writable_mounts` attenuation as a phase gate** — it ships as
  9.11 IF the phase has room (the ledger's decision 11); the phase closes
  without it. Trigger for the deferred case: multi-seat/delegation work
  (the first principal who should NOT hold writable-mount authority).
- **Mount hot-add/removal on a live sandbox** — mounts are
  create-time-only on every backend (the hcsshim hot-add machinery exists
  but our mounts are known at create). Trigger: none foreseen; recorded
  so "modify" ambitions don't creep into the helper protocol.
- **WASM-tier mounts** — tags 46–49 stay reserved; nothing here touches
  them. Trigger: `future/0017`'s own.

## The resolved decisions ledger (operator sign-off at the PRD greenlight)

The phase scope (writable host mounts on all four backends; 9p-over-vsock
on unmodified Firecracker; full `future/0037` on Windows, shares-first;
the attenuation included-droppable; billing → phase-10) was
operator-ratified at the 2026-07-20 planning session. The entries below
resolve the remaining forks; the PRD greenlight is their sign-off.

**1 — The transport matrix: one contract, per-backend vehicles.** The
recipe/kernel seam (`RecipeMount` → `resolve_launch` → `Mount::Bind`) is
transport-agnostic; each backend realizes `Bind` with its platform's
native share primitive: youki = OCI rw bind (shipped), AVF = virtio-fs
(shipped), **Firecracker = 9P2000.L over hybrid-vsock (this phase),
HCS = the Plan9 device over HvSocket (this phase)**. Rejected: a Cloud
Hypervisor swap now (re-validates a three-day-old tier for a perf win no
measured workload demands yet); virtiofsd-beside-FC (upstream has no
vhost-user-fs — `future/0049`'s own finding); block-sync/copy-in-out (no
live host view — the case that made v1 defer); a hand-rolled 9p server
(the "minimal" subset is illusory — a real `npm install` exercises
essentially the whole .L op set; a maintained, guest-hostile-hardened,
license-compatible crate exists). Revisit trigger: the 9.6 benchmark
threshold (recast into `future/0049` at 9.5).

**2 — The token grammar: a NEW namespaced family + ONE guest branch.**
`proxenos.mount9p.<i>=<port>:<aname>:<guest_path>:<ro|rw>` — parse
`split_once(':')` → port (decimal, dialed at CID 2), again → aname
(generated, colon-free), `rsplit_once(':')` → mode; the middle remainder
is the guest path (may contain `:`). FC fills distinct ports (`52003+i`)
and cosmetic anames; Windows fills the single port 564 and distinct
anames (`proxenos_mount_<i>`) — the identical entrypoint branch serves
both because the Linux guest sees HvSocket as AF_VSOCK (the hcsshim guest
does exactly this dial-then-`trans=fd` mount). Rejected: extending the
virtiofs `proxenos.mount.<i>` family with an fstype field (changes the
arity of the parser serving the stable AVF path for zero benefit).
Mount options: `trans=fd,rfdno=N,wfdno=N,version=9p2000.L,msize=1048576,
aname=<aname>,cache=mmap` (+ `MS_RDONLY` for ro). **`cache=mmap` is
load-bearing, not tuning**: `cache=none` refuses mmap, and harness
workloads execve/dlopen binaries out of the workspace (esbuild, `.node`
addons). Fallback if S8 finds mmap-exec gaps: `cache=loose` (coherence
caveat recorded).

**3 — The FC server: in-daemon, the `p9` crate, port-per-share.** New dep
**`p9 = "0.3"`** (google/rust-p9 — crosvm's 9P2000.L server; BSD-3-Clause,
already on the `deny.toml` allow-list; one proc-macro companion,
`p9_wire_format_derive`), a Linux-target-only dependency of
`proxenos-sandbox`. **AS-BUILT (byzantion/9.3): path confinement is NOT
the crate's — it is a per-thread landlock restriction.** The `p9` 0.3
`lookup` opens `O_PATH|O_NOFOLLOW` but does not clamp `..`, and `open_fid`
reopens through `/proc/self/fd/N` with `O_NOFOLLOW` cleared (following an
in-share symlink out); the crate is written to run inside a minijail. So
each connection serves on a dedicated `std::thread` that
**landlock-self-restricts to its share root before the first frame** (the
sole fs boundary; `spawn_blocking` forbidden — a self-restricted pooled
thread poisons the pool), fail-closed on landlock-less kernels; the
symlink-escape and `..`-past-root tests against the real server run on
every Linux lane (verified, never assumed).
Port-per-share (`P9_SHARE_PORT_BASE = 52003`, max 4 → **52003–52006**),
NOT aname-routing on one port: `p9::Server::attach()` ignores the Tattach
aname (verified in source), each `trans=fd` mount is its own connection
anyway, and per-share listeners make the share binding structural (see 4).
Each accepted connection runs `Server::handle_message` in a loop on a
**dedicated `std::thread`** until EOF (AS-BUILT — NOT `spawn_blocking`;
see clause 4: the thread self-restricts with landlock, which would poison
tokio's shared pool) — bounded at ≤ `MAX_P9_SHARES` threads per sandbox;
the VMM's death closes the UDS peers and the threads exit. uid/gid:
`uid_map { geteuid() → 0 }`, `gid_map { getegid() → 0 }` — the guest
(which runs as root) sees the operator's files as root-owned, which
avoids git's "dubious ownership" refusal on `/workspace`. Rejected:
sidecar (non-goal; recorded hardening trigger), rs9p (dormant, no
hostile-client confinement design), nine/ninep (no .L server).

**4 — The 52003–52006 range is ONE data-plane decision; the no-nonce
model is inherited.** The invariants entry (staged at 9.3) documents the
share range beside 52001/52002 with the same justification (bulk file I/O
would head-of-line-block control frames) and the same attribution model:
**no nonce handshake — the guest asserts nothing on a 9p connection**;
identity is structural, and here it is *stronger* than egress: the
per-(VM, share) listener isn't just sandbox-scoped, it IS the share
binding — one listener, one `(sandbox_id, host_root)` pair, bound at
create. On Windows the 564 plane gets the same treatment with one
addition: the daemon is not on the data path at all (the platform
serves); audit coverage is the create-time mount record, never per-IO.

**5 — Per-backend RO enforcement is a stated matrix, not an assumption.**
youki: OCI `ro` + landlock RO set (`EACCES`). AVF: host-side
`SharedDirectory(readonly)` (`EROFS`). HCS: host-side
`PLAN9_FLAG_READ_ONLY` — vp9fs refuses writes regardless of guest
behavior (stronger than the guest's own `MS_RDONLY`; stated in the
contract). FC: **ro Binds refused typed** (decision 3's limitation —
seeds are rw-only; the non-goal records the upstream path). The guest
`MS_RDONLY,noload` is defense-in-depth everywhere it applies, never the
enforcement.

**6 — The realization seam goes per-launch; the scratch launch is
preserved.** `recipe_launch`'s platform×kind matrix becomes: Linux ×
`NativeVm` × **`params.host_paths.is_empty()`** ⇒ `GuestTmpfs` (the 8.3
zero-config scratch launch — the m85 live tests and the app's `vmScratch`
flow depend on it); paths supplied ⇒ `HostBind` on every platform.
`resolve_launch` is already all-or-nothing and loud (partial paths refuse
`bad_request`), so there is no silent middle state, and the 9.1 audit
records make whichever realization fired observable per launch. **Both
roles ride 9p when paths are supplied** — no harness-stays-tmpfs special
case (a persistent, host-inspectable `/harness` is a feature; if the 9.6
benchmark says otherwise, the escape hatch is a recipe-level choice, not
new mechanism). The pure-layer GuestTmpfs guards (host-path refusal,
ro-role refusal) stay verbatim as defense-in-depth. Rejected: a wholesale
Linux-VM flip to HostBind (forces pickers on every FC launch and rewrites
every FC live test); a per-mount mixed mode (doubles the matrix for no
shipped need).

**7 — Windows lands shares-first; the VHDX is the second, droppable
half.** Inverting `future/0037`'s listing order: the decisive semantics
spike (S3) gates the whole effort and must be learned earliest; shares
deliver the phase's actual goal on the CURRENT fat-initramfs guest with
zero boot risk (the tmpfs root can mkdir mountpoints — easier than AVF);
the VHDX then becomes independent density/posture hardening. If the phase
runs long, 9.9–9.10's VHDX half drops and `future/0037` stays open for
exactly that half — the shares half closes regardless.

**8 — The VHDX pipeline: dynamic, qemu-img, archive-selects-boot.** Built
on Odin (podman, no Windows build step), mirroring
`assets/macos-guest/build.sh` steps 3–4 verbatim (volatile scrub,
`SOURCE_DATE_EPOCH` mtimes, `mkfs.ext4 -d` with fixed `hash_seed`, 16 MB
size rounding) then `qemu-img convert -O vhdx -o subformat=dynamic`.
`WindowsGuestPaths` becomes `{ kernel, initrd: Option, rootdisk: Option }`
— the embedded archive's contents select the boot path (**no runtime
feature flag**): an old archive keeps booting the initramfs arm, so every
intermediate commit stays green; the legacy arm is removed in the final
cleanup commit only after the flagship re-runs. Boot is initrd-less
(`root=/dev/sda ro rootwait init=/sbin/proxenos-init`, `InitRdPath`
omitted — the hcsshim-proven LCOW shape; no switch_root; the existing
trampoline self-mounts `/proc` `/dev` `/sys`). **Accepted:** the `.vhdx`
is not byte-reproducible (qemu-img stamps header GUIDs); the raw ext4
stays byte-stable, the runtime integrity net is the existing `.hash`
sentinel, the doc pin is per-capture — do NOT build a footer-patching
scheme.

**9 — The privilege split is untouched; shares ride the creation
document.** Plan9 shares and the SCSI rootdisk are creation-document
devices — the per-user daemon already builds that document and
`HelperClient::create_uvm` already carries it; the LocalSystem helper
stays lifecycle-only (the M12.5b invariant, verbatim). Static-at-create
also removes any hot-add-vs-boot race. Fallback iff S1 shows HCS rejects
static `Plan9.Shares` (hcsshim always hot-adds — an untrodden path, not a
documented refusal): a narrow `ModifyUvm` helper op scoped to
Plan9-share-add (append-only pipe message on `proxenos.hcs_helper.v1`,
sequenced create → modify → bind → start, its own invariants amendment).
SDDL: an explicit port-564 service-table entry with the existing scoped
principal set (`SY`, `S-1-5-83-0`, the daemon SID) — hcsshim's
World-bind default (`D:P(A;;FA;;;WD)`) is forbidden here; **never
World**. If S2 shows vp9fs binds under a different principal, add the
observed SID to the entry.

**Update (2026-12-25, PR #1092):** the helper now adds the shares after
the start, because only then does Windows take the user's token with them.

**10 — The mount record: one proto message, both payloads, kinds stay
51.** `MountRecordProto { guest_path = 1, host_path = 2 (empty for
tmpfs), read_write = 3, realization = 4 ("bind" | "virtiofs" | "9p" |
"tmpfs"), role = 5 (recipe layer only) }`. `SandboxCreatedPayload` +=
`repeated MountRecordProto mounts = 8` — **backend truth**, emitted at
all four create sites; `RecipeLaunchedPayload` += `repeated
MountRecordProto mounts = 7` — **launch intent**, with `role` filled.
`DaemonSocket`/`InferenceSocket` are channels, not filesystem mounts —
excluded from both. Host paths in the audit log are fine (operator-local;
precedent: the FC refusal detail already embeds them). Legacy events
decode to an empty list. No new audit *kind* — the CI-checked count stays
**51**.

**11 — The attenuation is included-droppable, and the docstring stops
lying either way.** 9.11 adds a writable-mounts axis to
`SandboxLifecycle` on the byzantion/8.3 `allowed_tiers` pattern exactly:
append-only proto field, **legacy blobs decode to maximal** (the tag-6
trick — existing installs lose nothing), `partial_cmp`/`attenuate` arms
with proptest + table tests in lockstep, the owner template seeded
maximal, one create-core check (`Bind { readonly: false }` present ⇒ the
grant must carry the axis; `grant_exceeded` → `permission_denied`, the
standing idiom), `recipe_launch` direct-scoping. Enforcement is inert in
the single-seat posture (the owner holds the maximal template) — the axis
lands now because the attribute becomes real and universal this phase,
exactly as tiers got their axis when the second tier shipped. **9.1
rewrites the `spec.rs` docstring to reality regardless**; 9.11 makes the
rewritten text's forward reference true.

**12 — Seeds and surfaces don't change shape; they start working.** The
seeded recipes keep `NativeVm` + rw roles (no reseed generation — the
launch-time path supply is what changes); `recipe launch
--workspace/--harness` works unchanged on FC; the app's `vmScratch` gate
relaxes to "pickers optional on Linux × native_vm" (all-empty ⇒ scratch,
all-filled ⇒ host shares; `launchReady = allEmpty || allFilled`; copy
notes "leave empty for VM-private scratch"). On Windows the pickers stop
lying the moment 9.7 lands. Optional test ergonomics: `sandbox create
--bind host:guest:ro|rw` in the test client (9.2).

## Architecture

The end state, per backend:

| Backend | Share vehicle | Server | RO enforcement | Status |
|---|---|---|---|---|
| Linux youki | OCI rw bind + landlock RW | kernel | `ro` opt + landlock (`EACCES`) | shipped; 9.2 proves rw live |
| macOS AVF | virtio-fs share + `proxenos.mount.<i>` token | AVF host | host-side `SharedDirectory(readonly)` (`EROFS`) | shipped; 9.2 proves rw live |
| Linux Firecracker | 9P2000.L over hybrid-vsock, `_52003+i` per share + `proxenos.mount9p.<i>` token | **in-daemon `p9`** | ro Binds refused (typed) | 9.3–9.6 |
| Windows HCS | Plan9 device, port 564, aname-muxed + `proxenos.mount9p.<i>` token | **Windows host (vp9fs)** | host-side `READ_ONLY` flag | 9.7–9.8 |

**The FC data path:** create translates each `Bind` into (a) a UDS mux
listener `<uds>_5200(3+i)` bound before `InstanceStart` (the trio
pattern), (b) a `proxenos.mount9p.<i>=5200(3+i):proxenos_share_<i>:<guest>:rw`
cmdline token, (c) an async accept loop
(`backend/fc_shares.rs::run_p9_share_accept_loop`, shaped like
`run_egress_accept_loop`) that hands each connection to a **dedicated
`std::thread`** (AS-BUILT — see ledger 3) serving `p9::Server` rooted at
the host path with the uid/gid map from ledger 3. Guest PID 1 dials CID 2 on the port
(bounded retry 5 × 200 ms, then the existing fatal-mount posture),
mounts `-t 9p` with `trans=fd`, then proceeds to env/landlock/seccomp
exactly as today — the landlock env tokens gain the Bind guest paths
(rw → RW set) so the pass admits them.

**The Windows data path:** create translates each `Bind` into (a) a
`Plan9Share { name, access_name, path, port: 564, flags: LINUX_METADATA |
(ro ? READ_ONLY : 0) }` entry in the creation document's
`Devices.Plan9.Shares[]`, (b) the same token with port 564 and the aname,
(c) one added HvSocket service-table entry for 564's service GUID with
the scoped principals. The guest branch is byte-identical to FC's — the
dial + `trans=fd` mount, `aname` selecting the share.

**The audit shape:** `recipe.launched` records intent (roles + chosen
realization); `sandbox.created` records ground truth per backend
(`realization` = what actually mounted). A scratch launch shows
`tmpfs`-realized roles; a workspace launch shows `9p`/`virtiofs`/`bind`
with host paths — the observable difference ledger 6 relies on.

## The writable-mount contract (normative for the phase claim; seeds the invariants text)

1. Every backend realizes `Mount::Bind { readonly: false }` as a
   host-visible, writable share of the declared host directory at the
   declared pre-baked guest mountpoint — or refuses typed at create;
   **silent dropping is a structural violation** (the Windows skip dies
   at 9.1 and never returns).
2. RO enforcement is host-side wherever the platform can express it
   (AVF, HCS), kernel/LSM-side on youki, and a typed refusal where
   neither holds (FC ro Binds) — per ledger 5's matrix. A guest remount
   never widens authority.
3. The 9p planes carry no identity claim: no nonce, no handshake —
   attribution is the per-sandbox listener (FC) / the per-UVM service
   binding (HCS), the 52001/52002 model. New data-plane ports/planes
   beyond 52003–52006 + 564 need the same documented justification.
4. The FC share is confined to its attach root — **AS-BUILT (byzantion/9.3):
   the confinement is a per-thread landlock restriction, NOT the crate's**.
   The `p9` 0.3 server does not clamp `..` and follows in-share symlinks out
   on open (it is written to run inside a minijail); so each connection
   serves on a dedicated landlocked `std::thread`, the SOLE fs boundary,
   asserted by our own symlink/`..` escape tests against the real server on
   every Linux lane (never assumed from the dep), fail-closed on
   landlock-less kernels.
5. Every sandbox create and recipe launch records its mounts in the
   audit payload (ledger 10) — realization truth at create, intent at
   launch.
6. The scratch launch stays first-class: a Linux VM-floor launch with no
   supplied paths realizes roles as guest tmpfs, exactly the
   byzantion/8.3 behavior.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/9.0 — ratify + amend (gate; no code).** ADR 0026 Proposed →
Accepted (operator ratification recorded in the ADR header; the ledger
above signed off as the same act). The README lineage (billing → 10, the
fourth shift; the phase-9 row), the versioning `0.21.0` PLANNED row, the
decisions README 0026 row, and CLAUDE.md's phase-track table row land
with the PRD authoring commit; 9.0 verifies them coherent. *Exit:* ADR
Accepted; docs coherent; zero code.

*Close (recorded 2026-07-20; this ratification commit):* executed as
specified, on the operator's sign-off of the resolved-decisions ledger
(the same act, instructed at the phase kickoff). ADR 0026 **Accepted**
(`Ratified: 2026-07-20 — Ratified-by: Dustin Douglas`, the 0013 header
format; the header's Ratifies-at field replaced by the Ratified line and
the act recorded in the ADR's Context prose, the 0023 past-tense recast);
the decisions README row flipped via `tracker.mjs index`, lint OK.
Coherence verified against the authoring commit's edits: the versioning
`0.21.0` PLANNED row, the byzantion README phase-9 entry (billing → 10,
the fourth shift), and CLAUDE.md's track-table row (`9 writable-workspace
(open) · 10 billing (sketch)`) — all present, zero drift fixes needed; no
status-snapshot entry lands until the close bump (the CI version
lockstep). Futures 0037/0049 untouched (`Status: Open` — they resolve at
9.10 / recast at 9.5). This PRD's banner and the byzantion README's
phase-9 line recast Accepted. Zero code; kinds stay 51; no bump.

**byzantion/9.1 — groundwork: the audited mount record + honest
refusals (trunk).** *What lands where:* `proto/audit_events.proto` —
`MountRecordProto` + the two repeated fields (ledger 10);
`crates/proxenos-audit` payload plumbing + round-trip/legacy-decode
tests; the four backend emit sites + the `recipe_launch` emit site
populated; `native_windows_vm.rs` — the `Mount::Bind` arm flips from
`{}` to the Firecracker-idiom typed `FeatureUnsupported` naming
`future/0037` (+ unit test); `spec.rs` — the `Bind` docstring rewritten
to reality (readonly-recommended default; the attenuation named as 9.11 /
future work). *Test matrix:* hermetic only — payload round-trips,
old-blob decode → empty mounts, the Windows refusal test (all lanes; the
`windows` lane is clippy-only). *Milestone non-goals:* any share
transport. *Exit:* gate green; kinds still 51; a Windows folder pick now
refuses loudly instead of vanishing.

*Close (recorded 2026-07-20; one commit):* landed as specified, with
these as-built refinements. **The record builder is shared:**
`codec::mount_records(&spec.mounts, bind_realization)` in
`proxenos-sandbox` serves all four backend emit sites (youki `"bind"`,
AVF `"virtiofs"`, FC/HCS `"9p"` — Bind-unreachable there until 9.3/9.7
since both refuse Bind at create, so only tmpfs records flow today) AND
the kernel's launch-intent records: `recipe_launch` reuses it with
`"bind"` (under `GuestTmpfs` no Bind exists, so the realization string
follows the chosen `MountRealization` by construction) then joins `role`
from the recipe's `mount_spec` by guest path (`MountRole` is
non-exhaustive — the role-string match carries a `_ => "unknown"` arm to
be extended alongside any new role). **The Windows refusal fires in the
cmdline-token loop**, verified pure-work-only above it (id/nonce/env
split — no row, no HvSocket bind, no helper call precedes it); the unit
test `create_refuses_bind_mount_before_any_hcs_call` (the FC twin's
shape on the in-file synthetic fixture) asserts the typed `future/0037`
error AND the empty store. **The legacy-decode idiom is net-new:**
test-local prost mirror structs pin the exact pre-9.1 field sets (1–7 /
1–6) rather than leaning on empty-repeated ≡ absent.
`MountRecordProto` is the audit proto's FIRST marker-less helper
message — the file's one-message-one-kind convention comment records the
exception. The kernel's existing `launch_provisions_pre_issues_and_emits`
now decodes the launch-intent record (role `workspace`, realization
`"bind"`); the 9.1 invariants annotations landed (the audit-section
mount-record bullet; the tier-aware bullet's HCS recorded-skip sentence
recast to the typed refusal); the `spec.rs` Bind docstring tells the
truth (9.11 named as planned-droppable, not existing). Kinds verified
**51**. Gates: local full PASS (macOS) + `tools/fleet/remote-gate` full
PASS (Odin — the youki/FC emit sites compile only there); the `windows`
clippy lane is the CI check for the HCS arm.

**byzantion/9.2 — the RO→RW live gap-fill (independent after 9.1).**
*What lands where:* writable-bind live twins — youki
(`live_sandbox_writable_bind_roundtrip`: guest-touch → host-observe AND
host-touch → guest-observe, devbox) and the AVF twin in
`sandbox_live_e2e_macos.rs` (the AVF live-test idiom: build `--no-run`,
sign, run directly); optional `sandbox create --bind host:guest:ro|rw`
in the test client for ergonomics. *Exit:* both twins recorded green;
the two shipped backends' rw claim is proven, not asserted.

*Close (recorded 2026-07-20; one commit):* landed as specified; both
twins ran live the same evening. **The youki twin**
(`live_sandbox_writable_bind_roundtrip`) on Odin (real rootless
container, 6.7 s): guest-touch → host-observe AND host-touch →
guest-observe proven, and the twin decodes the 9.1 `sandbox.created`
record — the suite's FIRST `SandboxCreatedPayload` decode — asserting
exactly one mount record (`/workspace`, `read_write: true`,
`realization: "bind"`, role empty; the DaemonSocket channel not
recorded). **The AVF twin** (`live_macos_writable_bind_roundtrip`) on
the Mac (real microVM, 4.5 s single-test re-run with `--no-capture` to
prove no self-skip; `scripts/gate.sh avf` green for the whole suite
beside it): the same two-direction roundtrip + record assert with
`realization: "virtiofs"` — no backend change was needed, rw virtio-fs
was shipped-but-unproven exactly as the phase summary recorded. BOTH
twins assert the 9.1 payload (the spec asked for ≥ 1). **The `--bind`
flag shape (the PRD's open item, executor-resolved):** `sandbox create
--bind host:guest:ro|rw`, repeatable; the mode AND guest path parse
right-anchored (`rsplit_once`), so a Windows drive colon in the host
path survives — pinned by parser tests at both layers (`cli.rs` +
`parse_bind` in `main.rs`, incl. the `C:\…` case and six malformed
refusals). Gates: local full PASS (macOS) + `tools/fleet/remote-gate`
full PASS (Odin — where the youki twin also runs in-suite under
`serial-sandboxes`).

**byzantion/9.3 — the FC 9p server (Linux arc trunk; two commits ok:
fc_shares + tests, then backend wiring).** *What lands where:* the `p9`
dep (workspace-registered, Linux-target-only in `proxenos-sandbox`;
flagged in the PR per the deps discipline);
`backend/fc_shares.rs::run_p9_share_accept_loop` + the uid/gid config;
`firecracker.rs` — the Bind arm flips from refusal to: rw ⇒ token +
listener + server task (+ teardown with the other mux tasks), ro ⇒ the
typed refusal naming this PRD (not 0049); `P9_SHARE_PORT_BASE`/`
MAX_P9_SHARES` consts + the `sun_path`-length probe update;
`landlock_env_tokens` gains the Bind arms; the invariants 52003-range
bullet (ledger 4) staged. *Resolved shapes:* accept-loop lifecycle and
teardown mirror egress; > `MAX_P9_SHARES` Binds ⇒ typed create-time
error. *Test matrix:* hermetic — the symlink-escape + `..`-clamp tests
against the real `p9::Server` over a `UnixStream` pair (every Linux
lane); token-emission unit tests; the flipped integration test
(`create_ro_bind_refused_writable_bind_accepted` — rw accepted to the
token/listener seam, ro refused; the fc-fake-vmm hermetic idiom); Odin —
none yet (9.4 delivers the guest half). *Milestone non-goals:* guest
kernel/entrypoint; the realization seam. *Exit:* hermetic lanes green
incl. the escape tests; ADR/invariants text staged.
*Note, 2026-12-27:* `create_ro_bind_refused_writable_bind_accepted` is now
`create_serves_a_bind_in_either_mode`: a read-only Bind is served too
(`owed/release-readiness/t7/06`). Every other place in this record that says
that Firecracker refuses a read-only Bind, or leaves it out, describes the state
before that.

**9.3 close (Odin `tools/fleet/remote-gate` full PASS; hermetic — 9.4
delivers the live guest half).** `backend/fc_shares.rs` serves each
writable `Bind` as 9P2000.L (`p9` 0.3.2 + `p9_wire_format_derive` 0.3.0,
Linux-target-only, flagged) over per-VM mux listeners `_52003`.._52006`
(`P9_SHARE_PORT_BASE`/`MAX_P9_SHARES`), bound before `InstanceStart`;
`firecracker.rs`'s `Bind` arm flips (rw ⇒ `proxenos.mount9p.<i>` token +
listener + accept loops torn down with the trio; ro / `>MAX` / landlock-
absent ⇒ typed refusals before any spawn), `landlock_env_tokens` gains the
rw-Bind guest paths, the `sun_path` probe covers 52006. The pre-wired
`"9p"` realization (byzantion/9.1) now flows — **kinds stay 51**; ONE new
dep, no IPC tag / proto / migration.

*As-built deviations (recorded per [[feedback_asbuilt_beats_staged_annotations]];
the ADR/PRD/invariants prior-art text is corrected to match — clause 4,
ledger 3, decision 2, the headers):*
- **The `p9` crate does NOT self-confine.** Read from the 0.3 source (and
  proven by the escape tests): `lookup` never clamps `..`, and `open_fid`
  reopens through `/proc/self/fd` with `O_NOFOLLOW` cleared (following an
  in-share symlink out). The crate is written to sit inside a minijail;
  **the per-thread landlock IS the sole fs-confinement boundary** on this
  tier. Consequence, operator-ruled 2026-07-21: the backend **fails
  closed** — a writable `Bind` is refused at create on a host without
  Landlock v2 (kernel ≥ 5.19), never served unconfined.
- **The serving thread is a dedicated `std::thread`, not `spawn_blocking`**
  (the 9.2-security-review ruling): it landlock-self-restricts to the share
  root before the first frame; a self-restricted thread from tokio's shared
  `spawn_blocking` pool would poison it for every later user. The
  `no_new_privs` this needs (required by `landlock_restrict_self`) goes
  through rustix's safe `thread::set_no_new_privs` — NO new `unsafe`.
- **Escape refusals are EACCES *or* ELOOP.** The pure-`..` traversal is
  refused EACCES by landlock (the clean proof); a hostile client that
  `Tlopen`s a symlink fid directly is refused ELOOP by the kernel's
  magic-symlink handling (a path the real v9fs client never takes — it
  resolves symlinks client-side). Both block the out-of-root read; a
  successful `Rlopen` is the only failure. The direct landlock-layer test
  is the unambiguous landlock proof (in-root open/write OK, `/etc/passwd`
  denied), gated on the ABI probe like the youki tests.
- The **security-review recast** of ADR 0026 (consequences + the sidecar
  rejection) and the PRD sidecar non-goal is folded in: an unconfined
  same-uid sidecar buys ~nothing under the rootless posture; the value is
  the *landlocked* sidecar, whose only delta over the shipped per-thread
  landlock is address-space isolation (RCE containment); crosvm's minijail
  precedent makes the in-daemon placement the *less*-confined one, now
  partially recovered. Trigger unchanged; not built.

**byzantion/9.4 — the shared guest side.** *What lands where:*
`assets/firecracker-guest/build-kernel.sh` — `CONFIG_NET_9P` +
`CONFIG_9P_FS` enabled + appended to the mandatory-config assertion loop
(`trans=fd` is 9pnet core; no transport config); the rebuilt FC guest
kernel re-pinned (its own commit, the asset-SHA discipline);
`agent-entrypoint/src/linux.rs` — the `proxenos.mount9p.<i>` branch
(ledger 2's exact parse + mount options + bounded retry), positioned
after the virtiofs loop, before tmpfs, inside the existing
`is_vm_transport` gate (which already admits `hvsock`); a doc comment
stating the backend contract (serve 9P2000.L on the token's port,
reachable at CID 2). *Test matrix:* token-parse unit tests (well-formed,
malformed, colon-in-guest-path); Odin — an FC sandbox with a rw Bind:
create → guest writes `/workspace/from-guest.txt` → host observes; host
writes → guest `cat`s (the S8 mmap-exec probe rides this session: `npm
install` esbuild in the share, execute it). *Milestone non-goals:* the
recipe seam (raw `SandboxSpec` mounts only). *Exit:* the Odin round-trip
+ S8 recorded; the guest artifact re-pinned.

**9.4 close (Odin, live-recorded 2026-07-21).** Two commits: (1/2) the
guest mount branch + kernel config + parse tests
(`f4f4304`); (2/2) the live round-trip test + the re-pin + this close text.
`agent-entrypoint/src/linux.rs` gained `parse_mount9p_token` + the
`proxenos.mount9p.<i>` mount loop (dial CID 2, bounded 5×200ms retry,
`mount -t 9p trans=fd,…,cache=mmap`); `build-kernel.sh` gained
`CONFIG_NET_9P` + `CONFIG_9P_FS` in the `--enable` list AND the
mandatory-config assertion loop.

*The live proof* (`firecracker::live_fc_writable_bind_roundtrip`, a REAL
Firecracker micro-VM, `PROXENOS_LIVE_FIRECRACKER_TESTS=1` on Odin): a rw
`Bind` mounts at `/workspace` over 9p, and the round-trip holds BOTH
directions — the guest writes `/workspace/from-guest.txt` → the host reads
it off the share; the host writes → the guest `cat`s it.

*The S8 mmap-exec verdict: PASS — `cache=mmap` admits execve/dlopen out of
the share; NO `cache=loose` fallback needed.* The probe copies node (a
real dynamically-linked binary — it also dlopens libs from the rootfs)
onto the share and execve's it from the `cache=mmap` mount: `node
v24.16.0` runs. AS-BUILT DEVIATION from the plan's "npm install esbuild"
vehicle ([[feedback_asbuilt_beats_staged_annotations]], [[feedback_ci_fix_chains]]):
the npm-esbuild variant was descoped from the committed test after it hit a
CHAIN of npm-in-a-minimal-RO-sandbox environmental issues (the
`#!/usr/bin/env node` shebang not resolving node in the exec PATH; then a
RO `/tmp`; then an opaque npm exit) — none about 9p. The mmap-exec property
those would test is fully proven by the node-from-share probe, which is
network-free and passes on every live run; the fuller npm scenario is a
harness-provisioning exercise for 9.5's recipe seam, not a phase-9 gate.

*The kernel is byte-unchanged (a finding).* The rebuilt `vmlinux` SHA is
identical to the committed baseline (`d3ecb779…`) — `CONFIG_NET_9P` +
`CONFIG_9P_FS` are ALREADY `=y` in this x86_64 defconfig (`strings vmlinux`
shows the `9pnet_fd` `trans=fd` transport was already compiled in), so the
9.4 kernel change is assertion-only: it guards against a future defconfig
silently dropping 9p (the writable-Bind data path), and the vmlinux is not
re-pinned. What DID change is the **rootdisk** (`027a9ba2…`, the new
mount9p entrypoint; same 486,539,264 bytes — the ext4 is fixed-size) and
thus the **archive** (`5dc990a2…`, 114,552,362 bytes) — both re-pinned in
`docs/build/base-image.md`, LIVE-PROVEN 2026-07-21. Kinds stay **51**; no
proto/migration/IPC change.

**byzantion/9.5 — the realization seam + the app.** *What lands where:*
`recipe_launch.rs` — ledger 6's per-launch decision + kernel tests
(Linux × NativeVm × {no paths, paths} → {GuestTmpfs, HostBind});
`launch.rs` — the GuestTmpfs guard error strings recast (0049 → this
PRD/ADR); `RecipesPane.svelte` — the `vmScratch` relaxation (ledger 12)
+ svelte-check; `future/0049` recast (Resolved-for-9p; the CH trigger
rewritten to "the 9.6 threshold, measured"). *Test matrix:* kernel
decision tests both arms; existing FC live tests pass UNCHANGED (the
no-paths scratch arm is now a regression guard); app `bun run check`.
*Exit:* `recipe launch <fc-recipe> --workspace … --harness …` works
end-to-end on Odin; the scratch launch still works with no flags.

**9.5 close (Odin, live-recorded 2026-07-21).** Two commits: the
share-plane characterization test, then the seam + surfaces + this text.
The milestone landed as planned for the workspace role and **amended its
own ADR for the harness role** — the one clause of ADR 0026 decision 6
that did not survive contact with a real launch.

*What was found.* The per-launch seam shipped first (paths ⇒ HostBind,
none ⇒ scratch) and the seeded `claude-code` recipe was launched on Odin
with both role paths supplied. The shares mounted, npm downloaded and
unpacked two packages **onto the host filesystem through 9p** — and then
died creating one bin symlink: the `p9` crate (crosvm's server) answers
`TSYMLINK` with a hardcoded `EACCES` (`// symlinks are not allowed.`), not
a protocol limit and not our Landlock, which grants `from_all` including
`MAKE_SYM`. `mknod` is refused the same way; `link`, `rename_at`, `mkdir`
and ordinary writes all work. The maintained fork `jetstream_p9` carries
byte-identical code, so a dependency swap does not escape it.

*What was measured before deciding* (`live_fc_share_link_semantics_and_installers`,
backend-level so it needs no daemon session, network-free so it runs on
every live pass): the link matrix against a tmpfs control surface in the
SAME VM — share admits REGULAR/MKDIR/HARDLINK/RENAME, refuses SYMLINK;
MKFIFO fails on BOTH surfaces, so that one is the in-guest seccomp and not
the share plane (the control arm is what prevented misattributing it).
Then both installers' mechanism: **npm AND bun both realize
`node_modules/.bin` as symlinks**, so Bun's hardlink-based store does not
rescue it — its package directory lands fine and the one bin symlink is
refused. Bun is the worse of the two: it prints "Failed to install" and
still **exits 0**, so a bun-based `setup_command` would look successful
while leaving a sandbox with no harness binary. Finally the escapes:
`--no-bin-links` DOES let the install through (verified against a
with-bin-links control on the same tarball — an earlier path-dependency
run was confounded, since npm symlinks path deps regardless) at the price
of a `node_modules` nothing can execute out of (`npm run <script>` → 127);
and shadowing `node_modules` with a guest tmpfs is unavailable at runtime
(an exec'd guest process cannot mount, rc=32).

*The decision.* The realization seam became per-ROLE, not per-launch:
`launch_realization(linux, kind, role, path_supplied)`. On Linux ×
`NativeVm` the workspace role shares when a path is supplied and is
scratch when not; **the harness role is guest scratch always**, and a
supplied `--harness` path is a typed `bad_request` rather than a silent
drop. `resolve_launch` now takes an `impl Fn(MountRole) -> MountRealization`
consulted per role, so one launch mixes both arms. Cost of the rule:
harness tools reinstall per launch, measured at **3.3 s** for
`claude-code` — already the status quo on this tier since 8.3, and
`future/0015` §1 (pre-baked harness layer) removes it entirely when it
matters. Rejected: sharing `/harness` behind a package-manager override,
because the directory is SHARED — a `bin-links=false` `node_modules`
follows the operator back onto the host and breaks their host-side
`npm run` too.

*Superseded by the release-readiness harness image, 2026-10-20:* on
Firecracker the harness role is now the recipe's harness image, an ext4
block device kept across launches rather than a share, so the symlink
objection above does not arise; a supplied `--harness` path is still a
typed `bad_request`, now naming the image.

*The exit proof (recorded).* Against the SEEDED recipe, unedited:
**A** `recipe launch <id> --workspace <dir>` → sandbox
`2b1443cd-e20d-467b-a76e-dac25a4dd218`, `kind=native_linux_vm`,
**setup_command exit 0** in 3340 ms ("added 2 packages in 3s") — the exact
shape that failed pre-rule; the daemon emitted exactly ONE share token,
`proxenos.mount9p.0=52003:proxenos_share_0:/workspace:rw`, so the harness
demonstrably got none; the host workspace was untouched by npm.
**B** no flags → sandbox `b3e81a7a-…`, setup exit 0 (the 8.3 scratch launch
preserved). **C** `--workspace` + `--harness` → `bad_request` "host path
supplied for a mount role realized as guest tmpfs scratch". Local gate +
`tools/fleet/remote-gate` full PASS.

*What stays open.* The SHARED WORKSPACE keeps the symlink asterisk: a
project's own `npm install` in a shared `/workspace` hits the same
refusal. Recorded as `future/0049` §1 with the recorded fix shape (a
patched `p9` implementing `TSYMLINK`, with QEMU virtfs's security-model
prior art) and the industry precedent for routing around instead (WSL
`/mnt/c`, Crostini — neither fixed it, but both had a native filesystem to
retreat to and our guest is ephemeral). Sequenced as its own scoped work
before the shared-workspace story is called done. Kinds stay 51; no new
IPC tag, proto, migration, dependency, or `unsafe`.

**byzantion/9.6 — the FC flagship + the benchmark (Linux arc close).**
*What lands where:*
`live_fc_recipe_launch_claude_code_workspace_rw` in the recipes live
suite (devbox; env-gated like the m85 twins): the seeded recipe launched
WITH workspace/harness TempDirs → in-sandbox Claude Code (`claude -p`
against the broker) edits a file in `/workspace` → the edit observed
host-side; `route.decided` sandbox-attributed. The benchmark arm: `git
status` on a reference repo + a scripted edit loop + `npm install`, run
{9p share, guest tmpfs, host native}, wall-times recorded in this PRD's
close text; the number sets `future/0049`'s recast trigger. *Exit:*
`results/M9.6.jsonl` recorded (deferred-never-masks-pass); the threshold
written into `future/0049`.

**9.6 close (Odin, live-recorded 2026-07-21).** The Linux-arc merge-gate
half (`results/M9.6.jsonl` verdict PASS on both arms; the Windows 9.10
flagship is the other leg).

*As-built.* The flagship launches WORKSPACE-ONLY, not the "workspace/harness
TempDirs" the §9.6 sketch above wrote — the byzantion/9.5 per-role seam makes a
supplied harness path a typed `bad_request` on linux × `NativeVm` (the harness
role is guest tmpfs ALWAYS). The new `recipe_launch_workspace_share_or_skip`
helper submits one `MountRoleWorkspace` mount; the hermetic
`fc_vm_floor_launch_refusals_*` test already pinned that shape. Per
[[feedback_asbuilt_beats_staged_annotations]]. Two live-run gotchas, recorded:
(1) Claude Code **refuses `--dangerously-skip-permissions` as root** ("cannot be
used with root/sudo privileges") and the FC guest runs as root — the model-driven
edit uses `--permission-mode acceptEdits` (auto-accepts file edits headlessly).
(2) the milestone record carries only its two live deliverables; the both-lane
hermetic-gate attestation is a phase-close concern (9.10 + merge), not a
per-milestone criterion.

*Superseded by the release-readiness harness image, 2026-10-20:* the harness
role on linux × `NativeVm` is no longer guest tmpfs but the recipe's harness
image, kept across launches; a supplied harness path is still a typed
`bad_request`, now naming the image (the `fc_vm_floor_launch_refusals_*` test
asserts that text). The M9.6 and M8.5 records keep the refusal text they
measured.

*The exit proof (recorded).* `live_fc_recipe_launch_claude_code_workspace_rw`
(vLLM `gpt-oss-120b`): sandbox `9a8da2ce-dbba-418f-9cf9-2262caaea5d5`
(`kind=native_linux_vm`) launched with a 9p `/workspace` share. In-sandbox
Claude Code 2.1.217 wrote `/workspace/flagship.txt` model-driven; the marker
`PROXENOS-9P-FLAGSHIP-OK` was observed HOST-SIDE in the backing dir. `npm
install` of a bin-bearing package (`cowsay`) completed ON the share, its
`node_modules/.bin/cowsay` a host-visible SYMLINK that executed in-guest (the
ADR-0027 headline, end-to-end through a real recipe launch — exec-driven, so the
gate does not hinge on the model choosing npm). `route.decided
sandbox:9a8da2ce-… → alias proxenos/default → pool 1b237cbf-…` attributed the
edit's inference.

*The benchmark (`live_fc_workspace_bench_9p_tmpfs_native`).* Three fs workloads
across {9p share, guest tmpfs, host native} in one run — two FC launches
(workspace-only → 9p share; no-host-paths → guest tmpfs, same guest path
`/workspace/bench`) plus the same scripts on Odin's NVMe. Medians:

| workload | 9p share | guest tmpfs | host native | 9p / tmpfs | 9p / native |
|---|---|---|---|---|---|
| repo generation (2,000 files) | 1644 ms | 63 ms | 34 ms | 26.1× | 48.4× |
| `git status --porcelain` | 411 ms | 2 ms | 4 ms | 205.5× | 102.8× |
| 200-iteration edit loop | 974 ms | 78 ms | 73 ms | 12.5× | 13.3× |
| `npm install` (express, 67 pkgs) | 677 ms | 403 ms | (no host npm) | 1.7× | — |

The ratios are brutal on metadata-fast ops (`git status` 102.8× native) but
**every 9p absolute time is under 1.7 s**, and the recipe-realistic `npm install`
is 1.7× its tmpfs control — so ratio alone is not the pain signal. The one
workload in the PRD's expected 5–20× band is the edit loop (13.3×). That number
sets `future/0049` §2's Cloud-Hypervisor recast trigger as an ABSOLUTE floor
(an npm/build-class share install over 120 s with a sub-15 s tmpfs control, or a
metadata op over 10 s at >20× native, after in-9p tuning) — measured, not vibes
(acceptance #11); no trigger fires today. The native `npm install` arm is `na`
(Odin's host has no npm — the honest fallback; the in-VM tmpfs control is the
baseline). Kinds stay 51; no new IPC tag, proto, migration, dep, or `unsafe`.

**byzantion/9.7 — the HCS Plan9 device + share wiring (Windows arc
trunk; parallel to 9.3–9.6 after 9.1).** *What lands where:*
`proxenos-hcs/src/document.rs` — `Plan9Share`/`Plan9` serde structs, the
flag consts, `PLAN9_PORT = 564`, `.plan9_share(name, path, readonly)`
(ledger 9's flags), the 564 service-table entry with scoped principals;
`native_windows_vm.rs` — the 9.1 refusal arm flips to the real thing
(the AVF-twin shape): shares + `proxenos.mount9p.<i>=564:…` tokens; the
`sandbox.created` mount record now carries `realization: "9p"`.
*Resolved shapes:* the S1 (static shares) + S2 (SDDL bind) Mjolnir
smokes run as a manual M12.2-style probe (minimal doc, one share, cat a
file through a hand-mounted 9p) as early as possible — before this
milestone's close at the latest. *Test matrix:* hermetic — exact-JSON
document tests (share flags math, the service entry never-World),
token-emission tests (all lanes; `windows` lane clippy+check).
*Milestone non-goals:* guest kernel (9.8), VHDX (9.9). *Exit:* hermetic
green; S1/S2 findings recorded (fallbacks per ledger 9 if fired).

**9.7 close (hermetic; Mjolnir clippy + the repurposed refusal test).**
Two code-only commits — `d7e3d32` (the proxenos-hcs Plan9 device:
`PLAN9_PORT = 564`, `Plan9Share` flags rw→4 / ro→5 =
LinuxMetadata|ReadOnly, `Devices.Plan9` skip-if-none) and `6ffcd3f`
(`translate_windows_mounts` + the backend wiring + ONE 564 service
entry iff shares) — their bodies are the close detail; recorded here so
every milestone carries its close. As-built recasts: ledger 9's staged
564 principal set DROPPED the daemon SID (the daemon binds no 564
listener — vp9fs serves; `[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES]`,
never World — the recorded S2 set); the mount→(token, share-plan)
translation is pure codec, unit-tested and EXECUTED on the linux+macos
lanes (the hosted `windows` lane runs no tests). S1/S2 were
pre-resolved by the 2026-07-21 Mjolnir probe (`e80b244` — the risk
table below); the guest-side mount proof was deferred to 9.8. (The 9.8
run then recast the S2 note's premise: the guest KERNEL always had
NET_9P/9P_FS — the blocker was the pre-9.8 initrd's entrypoint, which
predated the 9.4 `proxenos.mount9p` branch.) Kinds stay 51; no
wire/proto/migration/dep/version change.

**byzantion/9.8 — the Windows guest kernel + the decisive semantics
matrix.** *What lands where:* `assets/windows-guest/build-kernel.sh` —
`CONFIG_SCSI, BLK_DEV_SD, HYPERV_STORAGE, EXT4_FS, NET_9P, 9P_FS` +
fail-loudly greps (ONE rebuild serves shares AND the 9.9 VHDX); the
archive recapture + pin. Mjolnir acceptance: **A1** a real folder pick
round-trips (guest write appears in the Windows folder; host edit
visible in-guest); **A2** an ro share refuses writes even after a guest
`mount -o remount,rw` retry (host-side enforcement proven); **A3 — the
decisive matrix**: `chmod +x` round-trip, `ln -s`/`readlink`, `git
clone` + clean `git status`, `npm install` with executing
`node_modules/.bin` symlinks, the `touch a A` case probe. *Exit:* A1–A3
recorded; the S3 verdict written into this PRD (fallback ladder per the
risk table if any arm fails).

**9.8 close (Odin rebuild + Mjolnir matrix, live-recorded 2026-07-22).**
Four commits: `7f47f08` (a 9.7 doc-gate repair), `3fe9680` (1/2 — the
config delta + the A1–A3 harness: three env-gated live tests in
`native_windows_vm.rs` + `tools/m98/run-mjolnir.sh`, the m96 arm/record
shape over the m74 win-pwsh transport), the two run-surfaced fixes
`bd5b129`/`847ed7b` (below), and this recorded close (2/2).

*The rebuild + re-pin (Odin 2026-07-22).* `build-kernel.sh` gained the
config delta (+ `CONFIG_NET_9P_FD` — linux ≥ 5.17 split the `trans=fd`
transport into its own symbol; both guest scripts now pin it, the FC
9.4 comment recast) and the FC-style mandatory-config loop. The bzImage
came back **BYTE-IDENTICAL** (`e224dcfb…`) — all seven symbols already
=y (defconfig members; `HYPERV_STORAGE` `default HYPERV`;
`NET_9P_FD` `default NET_9P`), so the kernel change is assertion-only,
the FC-9.4 finding's twin — and the S2-note premise is RECAST: the
kernel was never the shares blocker; the initrd was (its entrypoint
predated the 9.4 `mount9p` branch), so the initrd + archive moved
(`99925726…` / `896ce18c…`, re-pinned in `docs/build/base-image.md`).

*Run-surfaced fixes.* (1) The fat initramfs does not unpack at the
M12.5-era 1 GiB spec (rootfs tmpfs caps at RAM/2; "Initramfs unpacking
failed: write error", late-cpio dirs missing → the misleading 30s
handshake panic) — the live specs moved to a 2 GiB floor (`bd5b129`).
(2) **The S3 verdict — the case probe fired the ladder's rung 1**: under
LinuxMetadata alone the share is case-INSENSITIVE (`touch a A` → ONE
file, contents collide); hcsshim's `Plan9FlagCaseSensitive` (0x8) is now
ALWAYS set (flags rw→12 / ro→13, `847ed7b`) and the flag ALONE flips it
— no NTFS per-dir fsutil attribute needed, live-proven before commit.

*A1–A3 (Mjolnir build 26200, `results/M9.8.jsonl` — PASS on all seven
criteria, zero deferrals; transcripts `transcripts/M9.8-{a1,a2,a3}.log`).*
**A1**: the picked folder (`C:\Users\dustin\m98-workspace`) round-trips
both directions incl. a MID-FLIGHT host edit; nested mkdir+write lands
host-side; per-run nonce contents (a rerun is never satisfied by stale
artifacts). **A2**: ro read OK, rw control OK, write refused pre-remount,
`mount -o remount,rw` SUCCEEDS (rc=0 — no in-guest seccomp on this
tier), the post-remount write still refuses → `layer=host-vp9fs` (the
decisive host-side attribution); the host dir byte-unchanged. **A3**:
chmod 755 round-trips through a SECOND attach of the same host dir and
execve's; symlinks create/readlink/resolve — and materialize as REAL
NTFS symlinks host-side, with absolute + root-escaping targets ADMITTED
(vp9fs's policy, not ours — recorded; contrast the FC p9 ADR-0027
containment); `git clone` + clean `git status` over a seed carrying a
100755 file AND a 120000 symlink; npm installs by local path with an
executing `.bin` symlink; the case probe reads `files=2 content_a=one
verdict=case-sensitive` under the rung-1 flag. As-built notes: guest
mount dests must be PRE-BAKED mountpoints (/workspace, /harness,
/scratch — the entrypoint's raw `mount(2)` never mkdirs; surfaced by the
pre-commit adversarial review, which also error-chained every probe's
cwd setup so a failed `cd` can never false-pass a probe off-share).
Kinds stay 51; no wire/proto/migration/dep change; no version bump (the
phase closes at 0.21.0 at 9.10).

**Update (2026-12-25, PR #1092):** with the user's token these links are
of WSL's kind, which Windows programs cannot read through (measured with
Developer Mode off).

**byzantion/9.9 — the VHDX rootdisk (droppable with 9.10's VHDX half;
three commits: pipeline, hcs device, boot).** *What lands where:*
`assets/windows-guest/build.sh` + Containerfile builder-stage tools —
ledger 8's ext4→VHDX pipeline; `windows_guest_image.rs` —
`WindowsGuestPaths { kernel, initrd: Option, rootdisk: Option }` +
unpack validation (bzImage AND ≥ one of initrd/rootdisk) + icacls RX on
each present artifact; `proxenos-hcs` — `Attachment`/`Scsi` structs +
`.scsi_rootdisk()` (always RO) + `InitRdPath` omitted-when-empty;
`native_windows_vm.rs` — the boot branch on `rootdisk.is_some()`
(ledger 8's cmdline). Mjolnir **A4**: boot from VHDX; `mount` shows
`/dev/sda on / type ext4 (ro,…)`; a write to `/` fails; `/scratch`
tmpfs writable; clean COM0 console. *Exit:* A4 recorded; both boot
paths green (an old archive still boots).

**9.9 close (Odin VHDX build + Mjolnir A4, live-recorded 2026-07-22).**
Four commits: `55935f2`/`04b0db6`/`fc32f74` (pipeline/HCS-device/boot,
above) + this recorded close (`results/M9.9.jsonl` PASS, Mjolnir build
26200, bare-backend). *The Odin build.* `assets/windows-guest/build.sh`
produced `proxenos-windows-guest.tar.zst` (`4063af8b…`, 114,778,039 B) =
bzImage (`e224dcfb…`, BYTE-IDENTICAL to the 9.8 kernel — the storage
config was already `=y`) + a read-only ext4-in-VHDX rootdisk. The **ext4
is the byte-stable anchor** (`88e623c3…`, reproducible `mkfs.ext4 -d`,
NOT shipped); the **`.vhdx` is per-capture** (`2faf766f…`, 461,373,440 B
— `qemu-img -O vhdx` stamps random header GUIDs, so the vhdx and the
archive that wraps it are NOT byte-stable), re-pinned in
`docs/build/base-image.md`. *A4 (both arms PASS, archive-selects-boot).*
The VHDX arm boots initrd-less from `/dev/sda` (`root=/dev/sda ro`,
SCSI/storvsc) at **1 GiB** — the memory dividend over the fat
initramfs's 2 GiB floor: `/dev/sda` ext4 RO, a write to `/` refused
(EROFS), `/scratch` tmpfs writable, clean COM0. The legacy arm (an OLD
initramfs archive staged at `…-legacy`) still boots + round-trips an
exec — the A/B that isolates VHDX-specific failures, retained through
9.9 and removed at 9.10. *As-built carried into 9.10:* the VHDX root is
read-only, so the seeded recipe's harness writes need a writable mount —
`launch_realization` must give the Windows HCS harness role a guest
tmpfs (9.10's first task; vp9fs carries symlinks, so the workspace share
is unaffected). Kinds stay 51; no wire/proto/migration/dep/version
change.
*[release-readiness/T9, 2026-10-18: the "byte-stable anchor" above is not
expected to reproduce (inferred; that image was not re-checked).
Pre-`no_copy_xattrs` Odin builds copied a per-run SELinux label into every
inode (measured on two 2026-10-17 Windows builds, `future/0183`). The anchor is same-host
reproducible from `98cbc0cc` on; `docs/build/base-image.md`
§Reproducibility.]*

**byzantion/9.10 — the Windows flagship + the `future/0037` close.**
*What lands where:* the M12.6b-style brokered flagship re-run on the
VHDX guest **with a workspace share** (`claude -p` → the inference
channel → a local engine; `route.decided` sandbox-attributed; the
workspace edit observed on the Windows host) — `results/M9.10.jsonl`;
`future/0037` → Resolved; the invariants Windows-section rewrite (the
fat-initramfs clause → VHDX + shares; the 564 plane justification);
the legacy initramfs boot arm + `initrd` archive member removed (the
cleanup commit — droppable). *Exit:* the recorded flagship; docs
coherent.

**9.10 close (Mjolnir, live-recorded 2026-07-22 — the Windows merge
gate).** Three commits: `2e01571` (1/3 `launch_realization` gains a
`windows` platform signal — the guard is now `kind == NativeVm &&
(linux || windows)`, so Windows HCS joins Firecracker's per-role split:
Harness → guest tmpfs on the RO VHDX root, Workspace → vp9fs share;
macOS AVF stays HostBind, the deliberate asymmetry — plus the
workspace-only flagship recast and `minimal_limits` 2→1 GiB) ·
`a9e14a0` (2/3 the recorded flagship: `results/M9.10.jsonl` PASS on
Mjolnir build 26200 — the VHDX guest boots, `npm install` over the
CONNECT egress, **Claude Code tool-use-EDITS the vp9fs `/workspace` on
the RO root, observed host-side**, `route.decided` sandbox-attributed
via the seeded `Any` alias to the local keyless LM Studio pool; runner
`tools/m910/run-mjolnir.sh`) · `19041e0` (3/3 the fat-initramfs boot
arm removed — VHDX-only; the initrd moved out of `.kernel()` into a
chainable `.initrd()` builder, the `.scsi_rootdisk()` twin, retained
for the control-only M12.2 smoke test; the sandbox backend calls
neither). *Durable as-builts:* (a) the run vehicle is ELEVATED SSH +
`PROXENOS_SKIP_BACKEND_DOCTOR=1` — the direct test spawns its own
helper as a child on the high-integrity token, and the key-SSH session
is DPAPI-dead so the 7.2 backend doctor would refuse; keyless-justified
(how the original M12.6b ran). (b) the flagship model is
qwen/qwen3.5-9b — the 35b is too slow on the Strix Halo iGPU
(prompt-processing Claude Code's ~20k context blows the 300 s exec
wall); the 9b runs the whole flagship in 38–120 s including the
tool-use edit. (c) the two-pool trap: the LM Studio probe lists ALL
downloaded generative models, so a second downloaded LLM yields a
second valid pool and the router may legitimately pick it — the
flagship now scopes its registration `model_filter = [model]` (the
hosted-flagship idiom), self-deterministic regardless of other
downloads. Kinds stay 51; no wire/proto/migration/dep/version change.

**byzantion/9.11 — the writable-mounts attenuation (deliberately last;
DROPPABLE).** *What lands where:* ledger 11 in full —
`proxenos-capabilities` grant field + lattice arms + proptest/table
lockstep + legacy-decode-maximal test; the owner template seed; the
create-core check; `recipe_launch` direct-scoping; the `spec.rs`
docstring's forward reference becomes true; the invariants capability
section line. *Exit:* gate green; a grant attenuated without the axis
is refused `permission_denied` on a writable-Bind create (the denial
test); OR the milestone is dropped and the ledger-11 deferred-case
trigger is recorded in a future note.

**9.11 close (all-lane, gate-validated 2026-07-22 — NOT dropped).** One
commit: `f864cf8`. `SandboxLifecycle` gained `allow_writable_binds:
bool` — boolean lattice `true ≥ false` AND'd with the tier subset,
gating ONLY writable `Bind`s; the create core's required grant claims
the axis iff the spec carries one (computed from the request, refused
`grant_exceeded` → `permission_denied` BEFORE the backend guard);
`recipe_launch` pre-issues from the RESOLVED spec (tmpfs-realized role
mounts claim nothing); owner seed maximal on both axes, the
destroy/signal transient bottom on both. *The encoding decision
(operator-ratified):* `optional bool allow_writable_binds = 2` on the
EXISTING tag-26 grant, encoder always emits, ABSENT ⇒ `true` —
backward-compat has zero enforcement impact (all lifecycle grants are
session-bound + re-issued), so the choice is forensic: absent-⇒-maximal
keeps historical `capability.issued` blobs from under-reporting granted
authority and mirrors the tag-6 legacy rule (restrictive values only by
explicit presence, never the proto3 default). Tests: proptest + table
in lockstep on both axes; the pre-9.11 absent-field decode pinned
(`tiered_blob_without_writable_field_decodes_to_allowed`); and the
denial coverage the tier axis never had — a three-leg all-lane wire
test in `sandbox_e2e.rs` (attenuated cap refuses a writable-Bind
create `permission_denied` on every host; the same cap admits the
ro twin; the maximal cap admits the writable spec). Kinds stay 51; the
phase's ONE wire addition, append-only on the existing message; no new
IPC tag, no migration, no dep.

**Close.** The PRD close texts verified; deep-dives updated
(`sandboxing.md`'s mount section extended to the four-backend matrix —
it predates FC/HCS); the CLAUDE.md status snapshot + checklist lines;
the byzantion README phase-9 row CLOSED; **`0.20.0 → 0.21.0`** in the
closing merge commit with the CLAUDE.md citation update (CI-enforced).
The merge gate is **both recorded flagships** (9.6 + 9.10, or 9.6 +
9.8's A1–A3 if the VHDX half dropped) plus the 9.2 twins.

## Runbooks (the load-bearing dev-loop facts)

- **Odin** (Linux truth box): `tools/fleet/remote-gate` / `remote-sh`;
  the FC live tests are env-gated + serial-sandboxes; the guest-image
  rebuilds run in the build distrobox; watch `target/` growth at
  guest-image sessions. **Watch `/tmp` headroom too** (9.5): it is a 16 G
  tmpfs and every daemon test unpacks a ~900 MB base image into its own
  temp state dir, so the parallel suite needs ~12 G free — leftover
  hand-run state dirs drop it below that and the whole `*_e2e` set fails
  at its 30 s ready-wait while each test still passes in isolation. Clean
  hand-run dirs, and `pkill -f fc-spike/bin/firecracker`: a VMM SURVIVES
  its daemon by design (spike S5), so an aborted live run leaves an orphan
  holding GiBs.
  *Note (2026-12-24, #1076): in spike S5 no guest was running. Measured
  2026-12-24 (`owed/release-readiness/t11/16`): the VM of an idle guest ends
  itself about a second after proxd; one whose guest is stuck runs on until the
  next start of proxd.*
- **Mjolnir** (Windows truth box): SSH → PowerShell
  orchestration; the helper runs as LocalSystem via schtasks; vmcompute
  is auto-start. **Preflight for this phase:** build ≥ 17763 and
  `Test-Path "$env:SystemRoot\System32\vp9fs.dll"`.
- **macOS**: the AVF live twin follows the standing recipe (build
  `--no-run`, codesign the test binary, run directly).

## Testing strategy

- **Hermetic (hosted CI, all lanes):** payload round-trips +
  legacy-decode; token emission + parse (incl. malformed and
  colon-in-path); the p9 escape tests against the real server (Linux
  lanes); the flipped FC integration tests on the fc-fake-vmm idiom; the
  HCS document exact-JSON tests (flags, never-World SDDL, omitted
  InitRdPath); the kernel realization decision tests (both arms); the
  9.11 lattice proptest (1024) + table twins. The `windows` lane stays
  clippy-only; the tier-absent state stays first-class green.
- **Odin (env-gated live):** the 9.2 youki rw twin; the 9.4 raw-mount
  round-trip + S8; the 9.5 recipe end-to-end; the 9.6 flagship +
  benchmark; the existing FC scratch-launch suite as a regression guard.
- **Mjolnir (live):** S1/S2 probes; A1–A4; the 9.10 flagship.
- **macOS (env-gated live):** the 9.2 AVF rw twin; the full local gate.
- **Recorded-live:** `results/M9.6.jsonl` + `results/M9.10.jsonl`,
  deferred-never-masks-pass; transcript blocks in the close texts.

## Acceptance criteria

1. The recorded FC flagship on Odin — in-sandbox Claude Code editing a
   host-visible `/workspace` over 9p, the edit observed host-side,
   `route.decided` attributed (9.6) — **merge gate, Linux half**.
2. The recorded Windows flagship on Mjolnir — the brokered run on the
   new guest with a workspace share round-tripping (9.10; on the VHDX
   guest unless the droppable half dropped) — **merge gate, Windows
   half**.
3. Writable host binds live-proven on youki AND AVF (9.2) — the RO-only
   coverage gap closed.
4. The Windows silent drop is gone at 9.1 and never returns: `Bind` is
   typed-refused until realized, then realized (contract 1).
5. The semantics matrix (A3) passes on Windows shares: exec bits,
   symlinks, git, npm, case probe — or the recorded fallback fired and
   is documented (9.8).
6. The scratch launch is preserved: a Linux VM-floor launch with no
   paths realizes tmpfs roles; the existing FC live suite passes
   unchanged (9.5).
7. Every create/launch records its mounts (both payloads); legacy
   events decode empty; kinds stay **51** (9.1).
8. The 9p planes carry no identity claim; the invariants entries for
   52003–52006 and 564 land with their structural-attribution
   justification (9.3/9.10).
9. The p9 escape tests (symlink, `..`) run green on every Linux lane
   against the real server (9.3).
10. RO semantics per the ledger-5 matrix: A2 proves host-side RO on
    Windows; the FC ro refusal is typed; AVF/youki unchanged.
11. The benchmark numbers are recorded and `future/0049`'s CH trigger
    is a measured threshold, not vibes (9.6).
12. Gates green on all lanes every commit; the wire diff is
    append-only (two payload fields + the 9.11 grant field iff it
    lands); no new IPC tag, no migration, no new `unsafe`; the one new
    dep is `p9` (+ its proc-macro), Linux-only, flagged.

## Risks and open questions

- **S3 — Windows 9p semantics (the decisive one):** exec bits, symlinks,
  case, uid/gid on vp9fs-served shares under `LinuxMetadata`. Fallback
  ladder, in order: add `CaseSensitive` per share → `/harness` retreats
  to tmpfs (workspace share kept — the goal survives) → worst case the
  Windows tier ships workspace-shares-only as a recorded limitation.
  Run at 9.8; probe manually earlier.
  **RUN on Mjolnir 2026-07-22 — RESOLVED at rung 1 (the 9.8 close):**
  exec bits, symlinks, git, and npm ALL pass under `LinuxMetadata`
  alone; ONLY the case probe failed (case-insensitive — NTFS showing
  through). `CaseSensitive` (0x8) is now ALWAYS set (rw→12 / ro→13,
  `847ed7b`) and the flag alone flips the probe to case-sensitive with
  every other arm still green (`results/M9.8.jsonl` PASS on all seven).
  Rungs 2–3 never fired: `/harness` keeps riding the share on Windows.
  **Update (2026-12-25, PR #1092):** a share now also carries
  `UseShareRootIdentity` (0x10): rw→28, ro→29.
- **S1 — static `Plan9.Shares` at create** is off hcsshim's trodden path
  (they hot-add). Fallback: the narrow `ModifyUvm` helper op (ledger 9).
  **PROBED on Mjolnir 2026-07-21 — RESOLVED, no fallback: `HcsCreateComputeSystem`
  ACCEPTS a static `Devices.Plan9.Shares[{Name,AccessName,Path,Port:564,Flags:4}]`
  entry in the SchemaVersion-2.1 creation document — the UVM creates, STARTS, and
  boots with the device attached** (the guest dialed control 52000 with it live).
  The recorded static-at-create path stands; the `ModifyUvm` hot-add fallback is
  NOT needed. (Elevated High-integrity token creates directly — no SYSTEM helper;
  the M12.5b split stays lifecycle-only.) `Flags:4` = hcsshim `Plan9FlagLinuxMetadata`.
  **Update (2026-12-25, PR #1092):** the helper now adds the shares after the
  start, because only then does Windows take the user's token with them.
- **S2 — vp9fs's 564 bind under scoped SDDL** (hcsshim ships World).
  Fallback: add the observed vmwp principal; never World.
  **PROBED on Mjolnir 2026-07-21 — RESOLVED, no fallback: the UVM creates + starts
  + boots with the 564 service-table entry scoped to
  `D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)` (never World).** The vmwp principal is the
  well-known `S-1-5-83-0` (`NT VIRTUAL MACHINE\Virtual Machines`), already in the
  recorded scoped set (`SID_VIRTUAL_MACHINES`) — no additional SID to add. NOTE:
  the guest-side 9p mount+cat (the full vp9fs *serve* proof) is DEFERRED to 9.8 —
  the current Windows guest kernel lacks `CONFIG_NET_9P`/`CONFIG_9P_FS` (the guest
  agent's `proxenos.mount9p` branch is already hvsock-ready since 9.4). The spike:
  a throwaway `proxenos-hcs` example injecting the Plan9 block via `serde_json`
  (the crate's Plan9 builder lands at 9.7), run + removed.
  **Update (2026-12-25, PR #1092):** this probe settled the port's access list
  only. Inside a shared folder no access list held the guest (measured
  2026-12-23). Since PR #1092 every share carries the user's own token.
- **S8 — FC `cache=mmap` exec:** execve/dlopen from the share must work
  (the esbuild probe at 9.4). Fallback: `cache=loose` + the coherence
  caveat.
- **9p performance:** metadata-chatty; npm-class writes 5–20× native is
  the honest expectation (the WSL2 `/mnt/c` reference). Mitigations:
  msize 1 MiB, `cache=mmap`; the per-role escape (tmpfs `/harness`)
  stays a recipe-level choice; the 9.6 numbers decide whether the CH
  revisit ever fires.
- **Concurrent host+guest writes:** private-mmap staleness under
  `cache=mmap` — document "don't write the same file from both sides
  concurrently" (the caveat AVF virtio-fs already carries implicitly).
- **uid/gid mapping:** chown-from-guest degrades to EPERM host-side —
  acceptable; assert in a unit test (9.3).
- **S5/S6/S7 — VHDX arc:** `/dev/sda` naming (hcsshim-proven cmdline;
  the controller-key fallback is the v5 GUID
  `df6d0690-79e5-55b6-a5ec-c1e2f77f580a`); VHDX non-reproducibility
  (accepted, ledger 8); initrd-less `LinuxKernelDirect` (hcsshim-proven;
  fallback: a tiny trampoline cpio).
- **p9 crate trust:** pinned version, `cargo deny` clean; our own escape
  tests run against the real server every lane, so an upstream
  regression is caught at bump time; ≤ 4 blocking threads per sandbox.
- **Scope-creep tripwire:** ANY work toward Cloud Hypervisor, virtiofsd,
  arbitrary guest mountpoints, mount hot-add, a daemon-served Windows 9p
  (absent the S1–S3 trigger), or a general share-server abstraction ⇒
  stop and record; those are the named non-goals.
- **Open (deliberately deferred, recorded):** the benchmark's exact
  reference repo + threshold number is the executor's at 9.6 (record,
  then write it into 0049); the `--bind` CLI flag shape is the
  executor's at 9.2.

## Staged annotations (applied at the named close; recast as-built per the standing rule)

- **9.0:** ADR 0026 → Accepted; README lineage (billing → 10);
  versioning PLANNED row; CLAUDE.md track-table row — verified coherent
  (all land with the authoring commit).
- **9.1:** `invariants.md` audit section gains the mount-record line
  (append-only payload fields, kinds stay 51); the Windows section's
  recorded-skip sentence becomes the typed-refusal sentence.
- **9.3:** `invariants.md` gains the 52003–52006 data-plane bullet
  (ledger 4) + the FC-section amendment (Bind realized as 9p; ro
  refusal; the p9 confinement assertion); CLAUDE.md checklist one-liner.
- **9.5:** `future/0049` recast (Resolved-for-9p; CH = the measured
  trigger); the tier-aware role-mounts invariant recast per-launch.
- **9.8:** the Windows-section share lines (Plan9 device, 564 scoped
  SDDL, host-side RO, the semantics verdict) — APPLIED at the 9.8 close
  (as-built: flags carry the rung-1 CaseSensitive, rw→12/ro→13; the
  fat-initramfs clause gained the 2 GiB floor + the shares-landed
  recast; the 9.10 rewrite of the VHDX half stands).
- **9.10:** `future/0037` → Resolved; the Windows-section
  fat-initramfs clause → VHDX + shares rewrite.
- **9.11 (iff it lands):** the capability-section writable-axis line;
  the `spec.rs` docstring forward reference resolves.
- **Close:** CLAUDE.md status snapshot + phase table; `versioning.md`
  PLANNED marker dropped; byzantion README phase-9 CLOSED;
  `sandboxing.md` four-backend mount matrix.

## What this phase does NOT cover

Cloud Hypervisor / virtio-fs on Linux (`future/0049`'s recast trigger —
numbers first), arbitrary guest mountpoints (the writable-root-overlay
deferral stands), RO 9p shares on FC (the upstream-patch path), a
sidecar-isolated 9p server (the recorded hardening trigger), mount
hot-add on live sandboxes, more than 4 shares per sandbox, WASM-tier
mounts (`future/0017`), the MITM deep-audit posture (`future/0013`), and
any billing work — billing is byzantion/phase-10, shifted at this
kickoff (the fourth shift).
