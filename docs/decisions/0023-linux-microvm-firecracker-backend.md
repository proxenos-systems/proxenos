# ADR 0023 — The Linux micro-VM sandbox backend: Firecracker (the third VM twin)

> **Status:** Accepted
> **Date:** 2026-07-16
> **Note:** [ADR 0038](0038-linux-container-tier-is-opt-in.md) (Proposed, 2026-10-19,
> release-readiness T7f) makes this micro-VM tier the Linux default wherever
> Proxenos writes the request; the container tier becomes opt-in.
> **Ratified:** 2026-07-16 — Ratified-by: Dustin Douglas
> **Evidence:** [`0023-evidence/`](0023-evidence/) (environment report +
> findings memo + `results.jsonl`/`console-s2.log` + the fully re-runnable
> spike harness under `spike/`), recorded on Odin 2026-07-16 — **GO on all
> five gating arms**.
> **Graduates:** [strong-isolation-linux-microvm.md](../architecture/strong-isolation-linux-microvm.md)
> (its VMM recommendation — option A — and open decisions 1–3; this ADR
> records the empirical validation. The sketch's "Graduates to: ADR 0008"
> line predates 0008's assignment to rootless-by-default and is corrected in
> the same change that lands this ADR.)
> **Related:** ADR [0007](0007-sandbox-session-authority-hardening.md) (the
> per-sandbox control-channel-only listener), ADR
> [0008](0008-rootless-by-default.md) (the rootless posture this tier must
> not regress), ADR [0013](0013-windows-native-hcs-uvm-backend.md) (the
> structural-twin precedent and the graduation template), [Amendment
> 06](../architecture/amendments/06-platform-with-sandboxed-harnesses.md),
> futures [0007](../future/0007-landlock-abi-ratchet.md) /
> [0011](../future/0011-macos-security-probe-parity.md) /
> [0037](../future/0037-windows-guest-vhdx-rootdisk-host-shares.md).

## Context

Linux is the only seat platform without a separate-kernel sandbox tier. macOS
harnesses run inside AVF micro-VMs; Windows harnesses run inside HCS Linux
UVMs (ADR 0013, v1.0/phase-12); Linux harnesses run in youki/libcontainer
containers — the strongest *shared-kernel* posture in the landscape (allow-list
seccomp + Landlock + cgroups + user namespaces + the capability-gated egress
proxy), but a shared kernel nonetheless. The Linux-isolation sketch
([strong-isolation-linux-microvm.md](../architecture/strong-isolation-linux-microvm.md))
recorded the closing move in 2026-06-03: a KVM micro-VM tier with Firecracker
as an **external process** — the true mirror of AVF, keeping all VMM `unsafe`
outside the tree exactly as the macOS backend keeps arcbox-vz's vendored.

The sketch's sequencing preconditions have long since discharged (the v1.0
egress/inference phases 6–7 defined the network model the tier must carry),
and byzantion/7.1's `control_host.rs` extraction (`future/0047`) collapsed the
per-backend control-plane cost to a single `PeerAttribution` hook — the three
existing backends are one-line delegations into the shared host. What remained
was the sketch's empirical question, never flagged as high-risk but never run
to ground either: does Firecracker's hybrid-vsock + RO-rootdisk + unprivileged
KVM path actually compose on a stock fleet host, under the rootless posture
ADR 0008 commits to?

A spike ran that to ground on Odin (Bazzite 44 / Fedora-Atomic family, AMD
9950X3D — the permanent Linux fleet seat), **entirely unprivileged**: uid 1000,
no `kvm` group membership, no sudo, no host configuration. All five gating
arms recorded **GO** (`0023-evidence/findings-memo.md`): unprivileged
`/dev/kvm` RW open (the systemd-udev 0666 default); a kernel we compiled
(linux-6.6.87 defconfig + the virtio delta — the same LTS pin and build recipe
as ADR 0013's Stage B kernel, `hv_sock` swapped for
`VIRTIO_MMIO`/`VIRTIO_BLK`/`VIRTIO_VSOCKETS`) booting from a read-only ext4
rootdisk to our static PID-1 in **0.68 s**; a guest-initiated `AF_VSOCK` dial
to CID 2 **port 52000** — the control channel's exact direction and port —
accepted by the host on the hybrid-vsock UDS mux (`<uds>_52000`) with a
61-byte payload round-tripped and bytewise-verified; `EROFS` enforced on the
rootdisk with tmpfs writable; and the orphan-survival/scoped-kill pair that
shapes reconcile. This ADR graduates the sketch on that evidence; the
production phase is **byzantion/phase-8** (PRD:
`docs/prds/byzantion/phase-8-firecracker-microvm.md`). **It was ratified by
the operator on 2026-07-16** (Dustin Douglas) at byzantion/8.0, on the
recorded spike evidence + the phase-8 PRD's decisions-ledger sign-off; the
decisions below are normative.

## Decision

### 1. Adopt Firecracker as the Linux micro-VM VMM — one micro-VM per sandbox, an external process (the AVF twin)

The Linux micro-VM backend boots, supervises, and stops **one Firecracker
micro-VM per sandbox**, behind the frozen `SandboxRegistry` — the sketch's
option A, validated. Firecracker runs as an **external process** driven over
its Unix-socket JSON API (`PUT /machine-config`, `/boot-source`,
`/drives/rootfs`, `/vsock`, `/actions{InstanceStart}` — the exact sequence the
spike recorded): process spawn + UDS + serde_json, all safe Rust, **no new
allowed-`unsafe` crate** — a strictly lighter binding posture than AVF (FFI
via vendored arcbox-vz) or HCS (FFI + a LocalSystem helper). Per-sandbox VMs
keep the 1:1 with AVF/HCS and make ADR-0007 D1 fall out for free. In-tree
VMMs (rust-vmm) stay rejected per the sketch; gVisor stays a recorded,
unbuilt middle tier.

### 2. The hybrid-vsock control channel — the AVF wiring, finally on Linux

The per-VM control channel is Firecracker's virtio-vsock with the hybrid UDS
mux: the guest entrypoint dials `AF_VSOCK` CID 2 **port 52000** exactly as it
does under AVF and HCS (`proxenos.transport=vsock` — the in-guest ABI is
identical), and the connection surfaces host-side on `<uds>_52000`, which the
daemon binds **before** `InstanceStart` (the HCS bind-before-start posture —
no post-start accept race). The guest CID is **host-assigned** in the `/vsock`
configuration, so attribution reuses the existing vsock path verbatim:
`Attribution::register_vsock(cid, sandbox_id)` at create, the accepted
`UnixStream` wrapped via the existing vsock-tagged `Connection` constructor,
`PeerAttribution::peer_kind() == "cid"`. Firecracker's 32-bit CIDs fit the
frozen trait's `attribute_connection_vsock(cid: u32)`, which **returns a
sandbox on Linux for the first time** — the sketch's prediction, no trait
change. CID allocation is monotonic per daemon lifetime (the recorded
invariant caveat that keeps the egress/inference channels handshake-free).

The control *protocol* retains the `SandboxControlHello` nonce handshake
unchanged (ADR-0007 D1), and for a sharper reason than on Windows: a hybrid
vsock connection arrives as an ordinary `UnixStream` whose CID is *implied by
which mux socket it arrived on*, not stamped by a hypervisor — so the nonce
is doing real attribution work here, as it does on AVF. The three-port split
carries over whole: **52000 control · 52001 egress · 52002 inference**, one
mux UDS trio per sandbox, per-sandbox by construction; egress and inference
carry **no nonce** (the data-plane posture, unchanged); new control-plane
operations extend `SandboxControlFrame.body`, never a port. Control frames
1–7 (+ 12, 13–16) are reused; **zero new IPC `oneof` tags; zero
`SandboxControlFrame` tags; zero proto/migration change.**

### 3. The guest-image contract — x86_64 vmlinux + a read-only ext4 rootdisk

The guest artifact pair is a micro-VM-tuned **ELF `vmlinux`** (Firecracker's
x86_64 boot format; linux-6.6 series, `defconfig` + the virtio delta, built
by the same podman/`debian:trixie-slim`/pinned-version/deterministic-KBUILD
recipe as the Windows guest kernel) plus a **read-only ext4 rootdisk** on
virtio-block, demand-paged and host-page-cache-shared — deliberately NOT the
HCS fat-initramfs, whose whole-image-resident RAM tax `future/0037` records.
Writable guest space is tmpfs (the existing `proxenos.tmpfs.<i>` cmdline
tokens, reused unchanged). Both artifacts are digest-pinned and
SHA-256-validated at unpack — the standing guest-image invariant. The spike's
RO enforcement is `EROFS` at the mount layer (S4), the same posture as the
AVF rootdisk. The rootdisk carries the Debian-trixie base userland via the
existing base-image pipeline; aarch64-linux is out of scope (no aarch64 Linux
seat exists; named-deferred in the PRD).

- *As-built note, 2026-12-22 (#1033).* The guest kernel is `linux-6.18.70` now, no longer from the 6.6 series (`rr-guest-kernel-618-1`). Nothing else in this decision changes.

### 4. Both tiers stay; the micro-VM is capability-scoped, never a silent default flip

The youki container remains a **first-class tier** — the sketch's horizontal
argument stands (KVM-less hosts: CI runners, nested virt, locked-down
deployments; and proportionality/density). There is **no global default
flip**: the isolation tier is selected per-recipe / via a capability bound
with **floor semantics** ("at least separate-kernel"), the sketch's option 2 —
who may (and must) get a micro-VM is a property of the capability lattice,
not flat policy. Seeded harness recipes select the micro-VM tier, which is
how "harnesses run VM-isolated by default" is realized on Linux. A
micro-VM-floor launch on a KVM-less host is a **typed refusal, never a
silent downgrade** (ADR 0008's degraded-hosts-are-observable contract). The
exact selection mechanism (the `SandboxLifecycle` tier bound, recipe
threading, refusal surfaces) is the PRD ledger's to pin.

### 5. In-guest defense-in-depth is kept

The Firecracker guest runs the **full existing in-guest MAC stack** — the
allow-list seccomp, Landlock, cgroups, and `proxenos-agent-entrypoint` —
exactly as the container tier does; the VM wraps that stack in a separate
kernel rather than substituting for it (a hypervisor escape lands in a
confined process, not a root shell). This intentionally diverges from the
AVF guest, which ships no in-guest seccomp today; that asymmetry is recorded,
and AVF parity remains `future/0011`'s own item with its own trigger. The
host-UID user-namespace mapping becomes in-guest hygiene, and
`TerminationReason` gains a **VM-level OOM** classification (the VMM memory
ceiling joins the in-guest cgroup `memory.events` read) — discharging the
sketch's composition note and `future/0011` point 2 for Linux.

- *As-built note, 2026-10-01 (#459's review).* "Exactly as the container tier
  does" holds for the seccomp allow-list, Landlock and cgroups, not for
  capabilities. A container exec runs with none; a Firecracker exec is guest
  root with the full set, because the entrypoint's capability drop is gated to
  the container transport. The review showed one guest process typing into
  another's terminal (`TIOCSTI`) and taking over PID 1's console (`TIOCCONS`).
  The in-guest seccomp filter now refuses those two and `TIOCLINUX` with
  `EPERM` (an argument rule on `ioctl`; no syscall added). The capability gap
  itself is [future/0182](../future/0182-firecracker-exec-children-keep-full-capabilities.md).

### 6. Scope: v1 is RO-rootdisk + tmpfs; no host-visible mounts; no jailer

v1 of the tier ships **no host-visible `Bind` mounts** — Firecracker has no
virtio-fs, deliberately. Recipes declaring host Bind mounts (e.g. the
interactive `claude-code-subscription` config-dir mount pattern) stay on the
youki tier; a micro-VM floor combined with a Bind declaration is a **typed
refusal at `recipe_launch`**, never silent mount-dropping. The deferral and
its trigger (a recipe needing host binds AND a micro-VM floor) are recorded
as a future-note; Cloud Hypervisor (which has virtio-fs) is the recorded
revisit path if that trigger fires before Firecracker grows an answer. The
**jailer is not adopted in v1**: it fails unprivileged at
`unshare(CLONE_NEWNS)` (S6) and would force an HCS-style privileged helper
that Linux otherwise does not need — the daemon already cgroup-bounds the
VMM process, and the guest holds no host resources beyond the API socket and
image fds. Named-deferred with a density/security-review trigger.

### 7. Dependencies: the Firecracker binary + the guest kernel, pinned under the security-review rule

Two new external dependencies, each flagged per the dependency rule (the
`libcontainer`/`arcbox-vz` precedent): the **Firecracker release binary**
(operator-installed, version-pinned, startup-doctor-verified — the spike's
checksum-verified v1.16.1 release flow is the shape; NOT bundled in v1,
bundling is release-engineering scope) and the **guest kernel** we build and
pin (digest-validated at unpack, per decision 3). The kernel config enables
the newer Landlock ABIs — the `future/0007` ratchet's natural carrier — with
the best-effort ratchet *code* remaining 0007's own independent item.

> ⚠ **As built (2026-10-01): the binary is bundled.** This decision left
> bundling to release engineering, and the operator ruled it in on
> 2026-10-01. Linux proxd bundles and the release AppImage carry the upstream
> x86_64 `firecracker` v1.16.2 beside `proxd`, with its LICENSE, NOTICE and
> THIRD-PARTY. `assets/firecracker-vmm/fetch.sh` fetches it and refuses a
> tarball or binary that misses its sha256 pins. The jailer is not shipped
> (decision 6). The daemon and `proxenos-doctor` resolve the VMM as env ▸
> config.toml `firecracker_binary` ▸ the `firecracker` beside the running
> executable ▸ `PATH`, so an operator-installed binary still wins. The
> startup probe's version-line check (`v1.16.`) applies to every arm; tests
> keep the bundled pin inside it. The guest kernel half is unchanged, except
> that CI now builds it per commit (`guest-image-firecracker`). This
> decision's text is unchanged.
>
> ⚠ **As built (2026-12-23): the line is v1.19.** Upstream ended v1.16 on
> 2026-12-03, and the operator chose v1.19 (`rr-fc-version-line-1`). Bundles
> carry v1.19.0, the probe's line is `v1.19.` with no patch floor above 0, and
> a v1.16 binary that a user installed is refused. v1.19's own host seccomp
> filter, wider than v1.16.2's, is accepted as upstream ships it.

## Consequences

The binding-swap thesis is confirmed a third time, with the smallest delta
yet: after byzantion/7.1, the shared `control_host.rs` supplies the
handshake, exec/attach/signal, credential delivery, and audit surfaces; the
vsock attribution path exists; the guest ABI (`transport=vsock`, cmdline
tokens, the AF_VSOCK dial) is already what the entrypoint speaks. The new
code is the Firecracker lifecycle (API-UDS JSON), the three mux accept
loops, the supervisor, mount translation, and reconcile — structurally a
fourth ~1,500-line twin beside `native_macos_vm.rs` / `native_windows_vm.rs`.

**The first runtime two-backend composition on a single target.** Every
platform today binds exactly one backend at compile time
(`registry_impl.rs`'s `NativeBackend` alias). Linux gaining a second backend
forces the registry to hold both (youki + Firecracker) with kind-keyed
dispatch, an additive `SandboxKind::NativeLinuxVm` variant
(`#[non_exhaustive]` holds; a new store discriminator string, zero
migration), and a daemon-startup KVM/binary probe deciding whether the
micro-VM tier is offered. The composition shape is the PRD ledger's to pin;
promoting the marker trait to a `dyn` object trait is not required.

**Reconcile is kill-based on this backend.** A `firecracker` child outlives
a crashed daemon (S5 — unlike AVF's in-process VMs), so
`reconcile_at_startup` cannot be pure metadata orphaning: the backend spawns
the VMM into its own process group, records PID + start-time (the PID-reuse
guard), and reconcile identity-checks then **kills scoped** (`killpg`,
S5-validated) before orphaning rows — the youki idiom (kills are never a raw
`kill(pid)`) applied to the VMM process.

*As-built note, 2026-12-24 (#1076): in spike S5 no guest was running. Measured
2026-12-24 (`owed/release-readiness/t11/16`): the VM of an idle guest ends
itself about a second after proxd; one whose guest is stuck runs on until the
next start of proxd. The pass runs also when the tier is not offered.*

**The rootless posture holds with zero privilege machinery.** Unprivileged
`/dev/kvm` is the Fedora-family udev default (0666), and Firecracker needs
no elevation, no helper, no group change on such hosts — the contrast with
HCS's LocalSystem helper split could not be sharper. On distros shipping
0660, `kvm`-group membership is the documented operator step; the doctor
surfaces both.

All wire and audit guardrails hold: **audit kinds stay 51** (the sandbox
lifecycle kinds are backend-agnostic — the AVF/HCS precedent); **no new IPC
`oneof` body tags** (sandbox RPCs 40–45 unchanged, the 46–49 WASM
reservation untouched); no proto or migration change; every canonical-tree
change is additive. The isolation-tier selection surface (the capability
bound, the recipe field) is the one place the phase touches
non-sandbox-crate territory, and it rides the existing `Attenuable` lattice
discipline (proptest + table tests in lockstep).

Friction, characterized and non-blocking: Firecracker is not packaged on
Fedora-family hosts (the operator-installed pin is the answer); serial
console capture worked first-try on the VMM's stdout (a free boot-diagnostics
channel the supervisor should keep); and the S6 jailer result closes the
jailer question for v1 rather than leaving it open.

## Alternatives considered

- **Cloud Hypervisor.** The same external-process shape with a richer device
  model — including virtio-fs, which Firecracker deliberately lacks. Heavier
  than the need: the v1 tier defers host-visible mounts by design, so
  virtio-fs buys nothing yet. Recorded as the revisit path if the
  host-shares trigger fires (decision 6) or a future Firecracker constraint
  surfaces — the API-orchestration shape is near-identical, so the swap cost
  is bounded.
- **gVisor / `runsc`.** A user-space kernel, not a separate kernel — a
  middle tier, not AVF/HCS parity (the sketch's own verdict). Stays
  documented as a lighter option for KVM-less deployments demanding
  stronger-than-container isolation; recorded as a deferral, not built.
- **In-tree rust-vmm VMM.** Rejected in the sketch and here: it reinvents
  Firecracker and forces VMM `unsafe` into the tree against the
  allowed-unsafe-crates rule, for no parity gain.
- **QEMU + KVM.** A general-purpose VMM where a minimal device model is the
  point; it abandons the Firecracker/AVF minimal-attack-surface posture and
  imports a vastly larger dependency for features (PCI, graphics, USB) the
  tier must not have.
- **The jailer from day 1.** Firecracker's own hardening wrapper — but it
  requires privilege (S6: `unshare(CLONE_NEWNS)` → `EPERM` unprivileged),
  which would force a privileged-helper split on the one platform whose
  rootless posture (ADR 0008) makes that split unnecessary. Deferred with a
  trigger rather than adopted.
- **A shared multi-sandbox VM (density tier).** Cheaper per-sandbox; breaks
  the 1:1 VM↔sandbox mapping that makes ADR-0007 D1 fall out for free and
  re-imports an in-VM multiplexed control surface. Rejected for the clean
  first cut, as on Windows.
