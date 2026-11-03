# future/0053 — VMM convergence: collapsing the platform backends onto one cross-platform VMM

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. A watch item, not a plan: whether the three
> platform VM backends (Firecracker · AVF · HCS) should eventually converge
> on one cross-platform VMM — candidates **crosvm**, **Cloud Hypervisor**,
> **OpenVMM**. Verdict at recording: no candidate is consumable across
> platforms today, and the daemon-side convergence (the byzantion/7.1
> control host + the frozen registry) already bounds the per-backend cost.
> Two routes make this real: a candidate maturing into pinnable
> cross-platform support (convergence pull), or a platform leg
> independently needing a backend swap (swap push) — in which case the
> replacement should prefer a convergence candidate over a point solution.
> One platform at a time behind the registry, never big-bang.
> **Note:** Recorded during byzantion/phase-9, 2026-07-21 — prompted by the
> phase's `p9` dependency (google/rust-p9, crosvm's 9P2000.L server) and a
> crosvm-dev thread on macOS support. The `p9` dep itself is deliberate
> component-granularity reuse and implies nothing about crosvm-the-VMM.

## The question

Proxenos runs one VM substrate per platform: Firecracker (Linux),
AVF (macOS), HCS (Windows) — each OS-native or arm's-length, each with its
own guest artifact. Several cross-platform Rust VMMs now exist; if one could
run the guest on all three hosts, the backend matrix and (more valuably) the
guest artifacts could shrink. This note keeps the candidates and the bar in
one place so the question is evaluated once, on triggers, rather than
re-derived per candidate.

## What convergence buys — and what it wouldn't

The youki container tier stays regardless (no VMM involved), so the best
case is four backends → two, not one. The expensive convergence already
happened **daemon-side**: byzantion/7.1 single-sourced the control/egress/
inference planes in `control_host.rs` behind one `PeerAttribution` hook, the
registry seam is frozen, and the data planes (egress proxy, inference mux,
the 9p share plane) live in the daemon, deliberately VMM-agnostic. What each
VM backend still owns is the thin "create VM + wire the port trio" layer.
Nor would one VMM shrink the validation matrix — inside any candidate the
platforms remain separate hypervisor backends (KVM / WHP / hvf), and every
shipped release still owes capstone-grade per-platform flagships.

The genuine remaining duplication is the **guest artifacts** (the AVF image,
the HCS fat-initramfs, the FC virtio-delta kernel) and the three share-plane
realizations (virtio-fs · in-daemon 9p · HCS Plan9). One VMM could unify the
guests toward a single kernel/initramfs family — the real prize — though
partial guest convergence is available without a VMM swap (the images
already share the Debian-trixie base and `proxenos-agent-entrypoint`).

## The bar (what any candidate must clear, per leg)

Our ask is narrow — the guest is NIC-less with no GPU/display; what a
candidate must carry is: boot our kernel/initramfs; the three-port
vsock-style trio (52000 control · 52001 egress · 52002 inference) with a
host side the daemon can serve; a share plane; the platform posture
(rootless/UDS-friendly on Linux, per-user token on Windows, the entitlement
story on macOS); and a **release discipline we can pin against** — otherwise
Proxenos becomes the distributor of an unversioned tree under the
every-dep-is-a-security-review rule.

## Candidates (snapshot 2026-07-21)

- **crosvm** (Google; ChromeOS/Android production heritage). Linux + Windows
  upstream; macOS is a boots-to-shell contributor prototype only — the
  crosvm-dev thread
  (<https://groups.google.com/a/chromium.org/g/crosvm-dev/c/0n3dPJAl6tQ>,
  Feb 2026) has a maintainer welcoming patches but no upstream hvf backend
  five months on. Windows carries a userspace virtio-vsock (the running
  configuration serves a Google downstream product); Linux vsock is kernel
  vhost-vsock — a regression versus Firecracker's UDS-backed hybrid vsock
  that lets the rootless daemon serve plain UDS listeners. **Zero releases**
  (Gerrit, pin-a-commit).
- **Cloud Hypervisor** (Linux Foundation). **Linux-host-only** (KVM/MSHV,
  x86_64/aarch64) — a Linux-leg alternative, not a three-platform vehicle;
  listed here so the Linux swap conversation stays joined to this one. Has
  virtio-fs (the ADR 0023 recorded revisit path, gated on the future/0049
  benchmark) and proper tagged releases — the only candidate with release
  discipline today.
- **OpenVMM** (Microsoft, MIT). The only candidate with **all three host
  OSes upstream** (Windows x64/aarch64 via WHP · Linux via KVM/MSHV · macOS
  aarch64 via Hypervisor.framework) — but self-described as a development
  platform: "OpenVMM on the host is not yet ready to run end-user
  workloads", with **no API or feature-set stability guarantees**; its
  production role is the OpenHCL paravisor. No VMM releases (the repo's two
  tagged releases are a utility). Device fit for our trio/share ask
  unprobed.

## Routes to acting on this

- **Convergence pull:** a candidate reaches pinnable cross-platform support
  — upstream backends for the legs in question, in CI, with releases (the
  bar above). Then a registry-seam spike on ONE platform becomes cheap;
  macOS is the natural first leg if the AVF binding's upkeep becomes a pain
  (the vendored `arcbox-vz` and its queue-affinity patch, the irritation when
  this was written, left with #796).
- **Swap push:** a platform leg independently needs its backend replaced —
  the future/0049 9p benchmark firing on Linux; a Windows probe showing a
  candidate on WHP boots our guest **from the per-user token** (which would
  *delete* the M12.5b LocalSystem helper rather than rewrite it; WHP is
  designed as a user-mode API, but m74 taught us Windows token realities
  bite, so a Mjolnir S-probe is the gate). When a swap fires for its own
  reasons, weigh the convergence candidates against the point solution —
  the swap is the cheap moment to also converge.

Until either route fires, the standing posture holds: the reversibility
asymmetry favors staying put (a converged backend can arrive as a fifth
twin behind the frozen registry, one platform at a time — exactly how
Firecracker arrived), and the right relationship with these ecosystems is
component-granularity consumption (rust-p9 today; conceivably vhost-user
device crates later).
