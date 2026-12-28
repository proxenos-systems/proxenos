# ADR 0026 — Writable host mounts across the VM tiers: 9p as the share transport (Firecracker daemon-served over vsock; Windows host-served Plan9)

> **Status:** Accepted
> **Date:** 2026-07-20
> **Ratified:** 2026-07-20 — Ratified-by: Dustin Douglas
> **Prior-art basis:** the hcsshim/LCOW source (the HCS `Plan9` creation-
> document device, the single-port/aname model, the guest
> 9p-over-hvsocket `trans=fd` mount, the initrd-less SCSI VHD boot — read
> from `microsoft/hcsshim` main 2026-07-20); the `p9` crate
> (google/rust-p9 — crosvm's 9P2000.L server, BSD-3-Clause; **AS-BUILT
> correction, byzantion/9.3**: the crate does NOT clamp `..`/symlinks — it
> relies on an external minijail, so our per-thread landlock is the sole
> confinement, see decision 2); this repo's
> shipped AVF rw virtio-fs path (the model both new arms imitate). The
> remaining unknowns are named in-phase spike arms in the PRD (S1–S3, S8),
> each with a recorded fallback.
> **Amended (decision 6, byzantion/9.5):** the realization seam went per-launch
> as decided here, then per-ROLE once the share plane's symlink refusal was
> measured. Decision 6's "both roles ride 9p when paths are supplied — no mixed
> per-role special case" is the one clause that did NOT survive contact: the
> `p9` server answers `TSYMLINK` with `EACCES` by policy, and npm AND bun both
> realize `node_modules/.bin` entries as symlinks, so a shared `/harness` is a
> `HOME` no package manager can install into. The harness role is therefore
> guest tmpfs on this tier ALWAYS; the workspace role keeps the per-launch
> choice. Recorded rather than reasoned: `live_fc_share_link_semantics_and_installers`
> measures the link matrix, both installers' mechanism, and why the
> configuration escapes (`--no-bin-links`) were rejected. The rest of decision 6
> — the preserved scratch launch, the all-or-nothing loudness, the pure-layer
> guards as defense-in-depth — stands. What remains open is the SHARED WORKSPACE
> asterisk (a project's own `npm install` hits the same refusal), tracked in
> [`future/0049`](../future/0049-firecracker-host-shares.md).
> **Amended by:** [ADR 0027](0027-9p-symlink-creation-containment.md)
> (2026-07-21) — decisions 2/5 territory: the share plane now CREATES
> symlinks under a target-containment policy (vendored `p9` TSYMLINK
> patch, default-off knob), closing the shared-workspace asterisk above.
> The per-thread-landlock confinement model and the ro-Bind typed refusal
> stand unchanged.
> **Amended (decision 2, 2026-12-25):** the vendored `p9` now checks
> names and attribute changes itself, because landlock has no right for
> them; the per-thread landlock confines every open, create, remove,
> rename and link. A share is the folder that create opened, and takes
> one connection for its VM's life. Current rule: `invariants.md`,
> "Host `Bind`s".
> **Amended (decision 6, release-readiness 0141 B-lite, 2026-10-13; keyed by the recipe id, with the collection refusal, release-readiness T13 `future/0268`, 2026-10-19):** an omitted **harness** path no longer refuses the launch on a tier where that role binds (Linux container, macOS AVF, Windows `Native`). proxd realizes it as the recipe's managed harness folder, `<collection>/<recipe id>/harness` (`~/.proxenos/recipes` on Linux/macOS, `%LOCALAPPDATA%\proxenos-recipes` on Windows); the per-recipe directory `<collection>/<recipe id>/` holds the recipe's harness data (the `harness/` folder today). It is created on first launch and kept across launches and recipe removal, so the harness's installed tools and login persist without a second folder pick. One sandbox per daemon may use a folder at a time; a second launch is refused, naming the holder. Exclusivity across daemons and across a daemon restart is deferred ([`future/0250`](../future/0250-one-live-sandbox-per-harness-folder-across-daemons.md)). A supplied path overrides the default. A host path supplied on a recipe launch for any role that is inside the collection, or that contains it, is refused (`bad_request`) unless it is the HARNESS role's path to this recipe's own folder. So a recipe launch cannot name another recipe's harness data, sign-in or installed tools through the collection, nor bind the whole collection through an ancestor such as a home-directory workspace (`~`, `~/.proxenos`, `/`; on Windows `C:\Users\<you>`, `%LOCALAPPDATA%`); the refusal names the fix: choose a folder that does not contain the collection. This is stricter than N12, which only warns on a bind that contains the state directory. The test is lexical and runs against both the configured and the canonical spelling of the collection, so a collection-side alias (`/home` ↔ `/var/home`) is caught; a caller-side spelling of the collection or of an ancestor (a symlink, a Windows short name, trailing dot, admin share or junction, a non-ASCII case or normalization variant, a `/proc/self/root` path, the macOS `/System/Volumes/Data` firmlink spelling) is not. Raw create is not checked: the lifecycle capability already admits any host path, and the owner session holds both, so this guards a mistaken launch path and a future launch-only principal, not the session holder. Decision 6's all-or-nothing loudness now governs the **workspace** role only: it stays required on those tiers, because a forgotten picker is not consent to scratch. The `NativeVm` tiers (Linux Firecracker, Windows HCS) are unchanged: the harness is guest tmpfs and a supplied harness path is refused.
> **Amended (decision 6, the collection refusal, 2026-12-26):** the test described in the paragraph of 2026-10-13 is still lexical, but it now runs against the configured, the bound and the canonical spelling of the collection, on the supplied path as given and as resolved. So a link on the supplied path, a Windows junction included, is caught, which that paragraph says it is not. An alias that is no link is still not caught: a Windows short name, trailing dot or admin share, a non-ASCII case or normalization variant, the macOS `/System/Volumes/Data` firmlink spelling. Current rule: `invariants.md`, "A recipe launch refuses a host path inside or containing the managed harness collection".
> **Amended (decision 6, release-readiness harness image, 2026-10-20):** on Linux Firecracker and Windows HCS (both kinds), the harness role is the recipe's harness image, `<collection>/<recipe id>/harness_image` (`.vhdx` on HCS), attached as a writable block device and mounted ext4 by the guest entrypoint; the host never mounts or interprets its filesystem. A supplied harness path is refused on those tiers. A launch whose lifecycle lacks `allow_writable_binds` gets guest tmpfs instead. The Linux container tier keeps the managed folder (B-lite, above); the 2026-10-13 amendment's folder now applies to the Linux container and, until its own build, macOS AVF. Windows `Native`'s managed `harness/` folder is no longer used (kept, never deleted).
> **Supersedes (partially):** [ADR 0023](0023-linux-microvm-firecracker-backend.md)
> **decision 6's** "no host-visible mounts" scope line — the RO-rootdisk +
> tmpfs posture and the no-jailer line stand; the host-share deferral is
> discharged here. 0023's "Cloud Hypervisor is the recorded revisit path"
> is **recast, not retired**: CH remains the virtio-fs performance revisit,
> now behind a measured threshold
> ([`future/0049`](../future/0049-firecracker-host-shares.md), recast at
> byzantion/9.5).
> **Related:** [`future/0037`](../future/0037-windows-guest-vhdx-rootdisk-host-shares.md)
> (the Windows VHDX + shares follow-up this phase executes in full), ADR
> [0007](0007-sandbox-session-authority-hardening.md) (the per-sandbox
> listener authority model the new data planes inherit), ADR
> [0013](0013-windows-native-hcs-uvm-backend.md) (the HCS backend + the
> M12.5b privilege split these shares must not disturb), ADR
> [0008](0008-rootless-by-default.md) (the rootless posture — the 9p
> server runs as the daemon's own uid), `invariants.md` "Tier-aware role
> mounts" (byzantion/8.3 — the seam relaxed per-launch here).

## Context

Agent harnesses need a writable host workspace inside their sandboxes.
The recipe layer has declared one since v1.0/phase-4 (`RecipeMount`'s
per-role `read_write`; every seeded harness recipe declares `/workspace`
and `/harness` rw), and two backends honor it: youki (rw OCI bind +
landlock RW) and macOS AVF (rw virtio-fs, host-enforced RO). The other
two cannot: Firecracker deliberately ships no filesystem-share device
(no virtio-fs, no 9p, no vhost-user-fs — ADR 0023 decision 6 deferred
host shares to `future/0049` with Cloud Hypervisor as the revisit path),
and the Windows HCS backend silently drops `Mount::Bind` (the recorded
M12.3 skip, `future/0037`). Since byzantion/8.3 flipped the seeded
recipes to the VM floor, the **default Linux harness launch has no host
workspace at all** — the gap is now on the shipped happy path, which is
`future/0049`'s recorded trigger ("a recipe that needs host-visible
`Bind` mounts AND a micro-VM floor") firing in earnest.

The constraint that shapes the Linux answer: Firecracker upstream has
declined virtio-fs for years and supports no vhost-user-fs; no
configuration or sidecar makes a filesystem device appear. What
Firecracker *does* have is the hybrid-vsock substrate this repo already
runs three per-sandbox data planes on (52000 control / 52001 egress /
52002 inference, host-UDS-muxed, bound before `InstanceStart`) — and the
Linux kernel's 9p client mounts over **any connected stream socket**
(`trans=fd`). The constraint that shapes the Windows answer: HCS already
ships a host-served Plan9 share device (the hcsshim/LCOW and WSL2
lineage) — the platform serves 9p over HvSocket, which Linux guests dial
as AF_VSOCK. The two answers therefore share one guest-side mechanism.

**It was ratified by the operator on 2026-07-20** (Dustin Douglas) at
byzantion/9.0, on the phase-9 PRD's resolved-decisions-ledger sign-off
(the same act as the PRD greenlight, the ADR-0023 pattern); the decisions
below are normative.

## Decision

### 1. The share transport for both new arms is 9P2000.L over a connected AF_VSOCK socket; one guest branch serves both

A new cmdline token family
`proxenos.mount9p.<i>=<port>:<aname>:<guest_path>:<ro|rw>` and ONE new
branch in the guest entrypoint's `mount_shares_from_cmdline`: dial
AF_VSOCK CID 2 on the token's port (bounded retry), then `mount -t 9p`
with `trans=fd,rfdno,wfdno,version=9p2000.L,msize=1048576,aname,
cache=mmap` (+ `MS_RDONLY` for ro). `cache=mmap` is load-bearing
(execve/dlopen of workspace binaries needs mmap; `cache=none` refuses
it). The existing virtiofs token family (`proxenos.mount.<i>`) is
untouched — AVF is wire-identical before and after. The token carries
BOTH port and aname so the two fill patterns coexist: Firecracker emits
distinct ports with cosmetic anames; Windows emits one port (564) with
distinct anames. Guest kernels gain `CONFIG_NET_9P` + `CONFIG_9P_FS`
(`trans=fd` is 9pnet core; no transport config).

### 2. Firecracker: the daemon serves, using the `p9` crate, one listener per share

In-daemon 9P2000.L serving via the **`p9` crate** (google/rust-p9,
crosvm's server, BSD-3-Clause — allow-listed; + `p9_wire_format_derive`),
a Linux-target-only dependency of `proxenos-sandbox`. Per rw `Bind`, the
backend binds one more hybrid-vsock mux listener —
`P9_SHARE_PORT_BASE = 52003`, `MAX_P9_SHARES = 4`, so the range
**52003–52006** — before `InstanceStart` (the trio pattern), and serves
each accepted connection rooted at the declared host path.

**AS-BUILT correction (byzantion/9.3 — recorded in the PRD 9.3 close text;
[[feedback_asbuilt_beats_staged_annotations]]).** Two claims above were
written from the header's prior-art read and are corrected here against the
`p9` 0.3 *source*:

- **The crate does NOT self-confine.** `lookup` opens components
  `O_PATH|O_NOFOLLOW` but **does not clamp `..`** and does not check
  attach-root identity, and `open_fid` reopens a fid through
  `/proc/self/fd/N` with `O_NOFOLLOW` **cleared** — so an in-share symlink
  pointing outside the root is followed to its target on open. The crate is
  written to run *inside* a mount-namespace/`pivot_root` minijail (the crosvm
  deployment); it has no path confinement of its own. **Our per-thread
  landlock IS the sole filesystem-confinement boundary on this tier** — not
  defense-in-depth below a crate floor — asserted by our own symlink/`..`
  escape tests against the real server on every Linux lane (verified, never
  trusted). Because the daemon process is not namespaced, the backend
  **fails closed**: a writable `Bind` is refused at create on a host where a
  Landlock ruleset cannot be armed, rather than served unconfined. AS-BUILT
  CORRECTION (the M1 repo-correctness fix): the shipped 9.3 gate read
  `KernelFeatures::landlock_v2`, i.e. `kernel_at_least(5, 19)` — a version
  parse, so a ≥ 5.19 kernel with the LSM unavailable passed it and was served
  unconfined. The gate is now `probe_landlock_support`, which asks the LSM;
  the floor is ABI v1 (5.13), which is what the confinement actually rests
  on. See `docs/architecture/invariants.md` §"Host `Bind`s".
- **The serving thread is a dedicated `std::thread`, not `spawn_blocking`**
  (operator-ruled at the 9.2 security review): the thread landlock-self-
  restricts to its share root before the first frame, and landlock applies
  per-thread, so a self-restricted thread from tokio's `spawn_blocking` pool
  would poison the pool for every later user. Bounded ≤ `MAX_P9_SHARES` per
  sandbox.

uid/gid maps `{daemon euid/egid → 0}` so the root-running guest sees the
operator's files as root-owned (git's "dubious ownership" would otherwise
break the primary use case; the map affects only `getattr` display — it
grants no `chown` authority). Port-per-share, not aname routing:
`p9::Server` ignores the Tattach aname, each `trans=fd` mount is its own
connection anyway, and the per-share listener makes the share binding
structural. Rejected: a hand-rolled "minimal" server (a real `npm install`
exercises essentially the whole .L op set — 2–3k LOC of security-critical
parsing against a hostile client, versus a maintained crate hardened by
crostini's file sharing); rs9p (dormant, no hostile-client confinement
design); a sidecar process. On the sidecar the AS-BUILT sharpens the
analysis: an **unconfined** same-uid sidecar buys ~nothing under the
rootless posture (a same-uid process already reads `$HOME` — mesh keys,
the sqlite store), so the value is specifically the **landlocked** sidecar,
whose remaining delta over the shipped per-thread landlock is
**address-space isolation** (containing a memory-corruption RCE in the
parser — the unlikely class in a memory-safe crate). Note the crosvm
precedent: upstream runs this exact server inside a minijail-ed *process*,
so the in-daemon placement is *less* confined than the crate's home, now
partially recovered by the thread landlock. The trigger stays "a security
review demanding blast-radius reduction"; the recorded path is the
landlocked sidecar per share root, not built.

### 3. Windows: the host serves — the HCS Plan9 device, port 564, scoped SDDL, never World

`Mount::Bind` realizes as `Plan9Share { name, access_name, path,
port: 564, flags: LINUX_METADATA | (ro ? READ_ONLY : 0) }` entries in
the creation document's `Devices.Plan9.Shares[]` — the hcsshim/LCOW
model verbatim (single port, aname-multiplexed, vp9fs serving from
vmwp). No daemon-side server exists on Windows; the daemon is not on the
data path at all. The 564 HvSocket service GUID gets an explicit
service-table entry with the existing scoped principal set (`SY`,
`S-1-5-83-0`, the daemon SID) — hcsshim's `D:P(A;;FA;;;WD)` World-bind
default is forbidden by the standing invariant; **never World**. Shares
ride the creation document, so the M12.5b privilege split is untouched
(the helper stays lifecycle-only). **PROBED on Mjolnir 2026-07-21 (the
S1/S2 spike): `HcsCreateComputeSystem` ACCEPTS a static
`Devices.Plan9.Shares[]` entry AND a scoped 564 service-table DACL
(`SY` + `S-1-5-83-0`, never World) — the UVM creates, starts, and boots
with the device attached.** So the static-at-create path stands: the
`ModifyUvm` hot-add fallback (for the untrodden corner where HCS might
have rejected static shares) is NOT needed, and the observed vp9fs
principal is the already-recorded `S-1-5-83-0`. (Detail + the deferred
guest-mount half — the current Windows guest kernel still lacks 9p until
9.8 — in the PRD risk table S1/S2.) RO is enforced host-side by the flag
— stronger than any guest mount option.

> **Amended (2026-12-25, PR #1092):** the helper adds the shares after the
> start, with the connecting user's token, so it does more than the VM's
> lifecycle. A share without that token is served past the access lists inside
> the folder (measured 2026-12-23). The S2 finding above, `S-1-5-83-0`, says
> which account opens the port, not whose rights hold the guest.

### 4. The new planes carry no identity claim; attribution stays structural

No nonce, no handshake on any 9p connection — the guest asserts nothing
(the egress/inference model, inherited verbatim and sharpened): on
Firecracker the per-(VM, share) listener doesn't just identify the
sandbox, it IS the share binding — one listener, one
`(sandbox_id, host_root)` pair fixed at create; on Windows the per-UVM
service binding scopes the plane and the platform serves. The
52003–52006 range and the 564 plane each get the standing documented
data-plane justification in `invariants.md` (bulk file I/O would
head-of-line-block control frames; the same reasoning as 52001/52002).

### 5. Per-backend RO semantics are a stated matrix

youki: OCI `ro` + landlock RO (`EACCES`). AVF: host-side
`SharedDirectory(readonly)` (`EROFS`). HCS: host-side `READ_ONLY` flag
(vp9fs refuses; a guest remount gains nothing). Firecracker: **ro Binds
are a typed refusal** — the `p9` crate has no server-side RO mode and
the guest is root in its own kernel (a guest `MS_RDONLY` is
remountable), so RO cannot be honestly enforced; both seeded roles are
rw, nothing shipping needs it, and the recorded path is a small upstream
RO patch. A guest-side mount option is defense-in-depth everywhere,
enforcement nowhere.

> **Amended (2026-12-27, release-readiness t7/06):** Firecracker now serves a
> read-only Bind. The vendored `p9` has the read-only mode, and the serving
> thread's Landlock rule allows reading alone, so proxd refuses every change on
> its own side (`EROFS`). On every tier read-only holds for the share, not for
> the folder: another writable share that reaches the same files still changes
> them.

### 6. The realization seam goes per-launch; the scratch launch stays first-class

The kernel's byzantion/8.3 matrix (Linux × `NativeVm` ⇒ guest tmpfs)
becomes per-launch: **paths supplied ⇒ `HostBind` everywhere; no paths ⇒
the 8.3 tmpfs scratch launch, preserved**. `resolve_launch` stays
all-or-nothing and loud; the pure-layer tmpfs guards stay as
defense-in-depth; the audit mount records (decision 7) make the fired
realization observable per launch. Both roles ride 9p when paths are
supplied — no mixed per-role special case (a persistent host-visible
`/harness` is a feature; the benchmark decides if a recipe-level escape
is ever warranted).

### 7. Mounts become audited facts

One `MountRecordProto { guest_path, host_path, read_write, realization,
role }` message; `sandbox.created` gains backend-truth records,
`recipe.launched` gains launch-intent records — append-only fields, no
new audit kind (the registered count stays 51). A writable host mount is
the most host-consequential thing a create does; it stops being
invisible to the log. Host paths in the operator-local audit log are
accepted (precedent: the FC refusal detail already embeds them).

### 8. Windows also completes the VHDX rootdisk half of `future/0037`, shares-first

The phase executes 0037 in full but inverted: shares land on the current
fat-initramfs guest first (zero boot risk; the writable root can mkdir
mountpoints; the decisive semantics spike runs earliest), then the RO
ext4-in-VHDX rootdisk (dynamic VHDX via qemu-img on the deterministic
macOS-guest pipeline; SCSI `VirtualDisk` ReadOnly; initrd-less
`root=/dev/sda ro` boot — the hcsshim-proven shape; the archive's
contents select the boot path, no runtime flag). The VHDX half is
independently droppable; the shares half is not.

## Consequences

- Every platform × tier combination offers host-visible writable role
  mounts; the seeded harness recipes work out-of-box with a real
  workspace on all three OSes, including the VM floors they request.
- The Linux VM tier accepts 9p's performance profile knowingly:
  metadata-chatty (npm-class writes 5–20× native is the honest
  expectation; the WSL2 `/mnt/c` lineage), fine for the agent
  read/grep/edit loop. The phase-9 benchmark records real numbers and
  rewrites `future/0049`'s Cloud-Hypervisor trigger into a measured
  threshold — the escape hatch is preserved because the recipe/kernel
  seam and the token grammar are transport-agnostic (a CH backend would
  slot behind the same contract; the tier naming already anticipates a
  VMM swap, ADR 0023 decision 2).
- The daemon gains its first filesystem-protocol server facing a
  potentially compromised guest (Linux only). Bounded: memory-safe crate,
  msize-capped frames, ≤ `MAX_P9_SHARES` dedicated serving threads per
  sandbox, and — the AS-BUILT load-bearing point (decision 2) — a
  **per-thread landlock restriction to the share root that IS the
  filesystem confinement** (the crate self-confines nothing), asserted by
  our own escape tests every lane, fail-closed where a ruleset cannot be
  armed (the M1 correction — see decision 2).
  The sidecar isolation upgrade is a recorded revisit whose real value is
  address-space isolation (memory-corruption RCE containment), not the
  same-uid blast-radius the rootless posture already nullifies.
- Two proto payloads grow append-only fields; one grant may grow one
  field (the phase's droppable capability milestone); no new IPC tag, no
  migration, and NO new `unsafe` — one new Linux-only dep (`p9`). The 9p
  serving thread's `no_new_privs` (which `landlock_restrict_self` requires)
  goes through rustix's safe `thread::set_no_new_privs`, keeping the 9p path
  `unsafe`-free.
- The fat-initramfs Windows guest retires (RAM-per-UVM tax, no shared
  page cache) once the VHDX half lands; the RO-root posture is restored
  on Windows.

## Alternatives considered

- **Cloud Hypervisor now** (0023's recorded revisit): native virtio-fs,
  the best performance, a mature self-sandboxing share daemon
  (virtiofsd) — at the cost of swapping and re-validating a
  three-days-closed VMM tier (orphan reconcile, OOM classification, MAC
  stack, the flagship) plus per-sandbox sidecar lifecycles. Rejected
  *for this phase*; retained as the measured-threshold perf revisit.
- **virtiofsd beside Firecracker**: upstream has no vhost-user-fs; not
  a real option (0049's own finding, re-verified).
- **Block-device sync / copy-in-out**: no live host view — "writable
  with writeback is the hard case that made v1 defer" (0049). Rejected.
- **A hand-rolled minimal 9p server**: the minimal subset is illusory
  (see decision 2). Rejected.
- **aname-routing on one FC port**: `p9::Server` ignores aname; would
  require forking the crate to peek Tattach; per-share listeners are
  structurally stronger anyway. Rejected.
- **Extending the virtiofs token family with an fstype field**: changes
  the arity of the parser serving the stable AVF path for zero benefit.
  Rejected.
- **A daemon-served 9p on Windows** (the FC shape mirrored): only as
  the last rung of the S1–S3 fallback ladder — the platform server is
  production-hardened by Docker Desktop/WSL2 scale and keeps the daemon
  off the data path entirely.
