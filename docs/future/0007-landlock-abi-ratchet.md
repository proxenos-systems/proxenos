# future/0007 — landlock ABI ratchet (best-effort v2 → v6)

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking any release; pure defense-in-depth (the entrypoint
> asks for ABI 5, and the Firecracker guest's kernel has ABI 7). Bundle the rest
> with the next guest-image/kernel bump
> **Note:** Optimization. Pure defense-in-depth; the current ABI V5 ruleset is
> correct and safe — this only *adds* controls on newer kernels. Not blocking
> any release.
> **First flagged:** 2026-06-03, during the MXC/OpenShell landscape review
> ([`docs/architecture/landscape.md`](../architecture/landscape.md)).
> **Owner:** founder

## Amended 2026-08-19 (repo-correctness M1) — the probe touch-point is done

One of the three touch-points below has since moved, and this item's
account of the fail-open question was stale in BOTH directions. Recorded
here rather than closing the item: the **ABI ratchet itself is untouched**
and stays Open.

- `KernelFeatures::landlock_v2` **no longer exists.** It was
  `kernel_at_least(5, 19)` — a `/proc/sys/kernel/osrelease` parse — and the
  Firecracker 9p share plane had adopted it as a security gate, so a
  ≥ 5.19 kernel with the LSM compiled out, absent from the boot `lsm=`
  list, or blocked by an outer seccomp filter passed the gate and was then
  served an unconfined 9P2000.L server at daemon-euid. It is replaced by
  `probe_landlock_support` (`backend/kernel_features.rs`), which asks the
  LSM via `landlock_create_ruleset(2)`. That is the third touch-point's
  "generalizes from a single 5.19 bool" — done, in the *availability*
  direction. The *max-supported-ABI* direction it also contemplates is
  still open and is the ratchet's business.
- The floor for the 9p tier is recorded as **ABI v1 (5.13), not v2**:
  confinement rests on the v1 access bits alone. That is a fact about the
  share server, not a change to `backend/landlock.rs`'s V2 pin.
- **The fail-open/fail-closed bullet below was wrong when written.** The
  entrypoint has been fail-closed since the v1.0/8r doc fix — a
  `NotEnforced` ruleset is `Err` → `exit(64)` unless `/` is mounted
  read-only (`linux.rs::apply_landlock_from_env`,
  `rootfs_is_read_only`). The bullet is corrected in place below and
  re-scoped to what is genuinely still open there: the RO-rootfs
  exemption.

## Summary

`backend/landlock.rs` pins the ruleset to **ABI V2** — RW paths get
`AccessFs::from_all(ABI::V2)`. Newer Landlock ABIs add access modes that
Proxenos currently leaves on the table:

- **ABI v3 (kernel 6.2):** `LANDLOCK_ACCESS_FS_TRUNCATE` — control
  `ftruncate` on otherwise-RO handles.
- **ABI v4 (kernel 6.7):** TCP **network** rules (`BIND_TCP` /
  `CONNECT_TCP`) — an in-kernel egress restriction that could complement
  the capability-gated `CONNECT` proxy as defense-in-depth.
- **ABI v5 (kernel 6.10):** `LANDLOCK_ACCESS_FS_IOCTL_DEV` — ioctl on
  device files.
- **ABI v6 (kernel 6.12):** scoping — `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET`
  and `LANDLOCK_SCOPE_SIGNAL`, restricting cross-boundary abstract-socket
  connection and signaling.

The `landlock` crate already supports a **best-effort / compatibility**
builder: request the highest ABI and let it degrade gracefully on older
kernels. Moving from a pinned V2 to best-effort-highest means newer
kernels automatically gain the above, while old kernels keep today's
behavior. Proxenos's existing handling on older kernels is preserved: the
per-mode negotiation degrades, and total unavailability stays the
entrypoint's fail-closed refusal.

## Touch-points (must move in lockstep)

- `backend/landlock.rs::compute_paths` — RW grant is `from_all(ABI::V2)`;
  becomes a best-effort highest-ABI access set.
- `proxenos-agent-entrypoint` (`src/linux.rs`) — the `restrict_self`
  application site; must request the ratcheted ABI and keep the EXISTING
  fail-closed handling (`NotEnforced` → `exit(64)` unless `/` is RO). The
  "log-and-continue fallback" this bullet used to name has not been the
  behaviour since the v1.0/8r doc fix.
- `backend/kernel_features.rs::probe_landlock_support` — answers
  availability only (see the amendment above). If the ratchet wants a
  max-supported-ABI reading, that is a second, additive probe; do NOT
  regrow a version parse here.

## Secondary considerations

- **Network rules (v4)** as defense-in-depth over the egress proxy: the
  proxy remains the policy/audit point; Landlock v4 would additionally
  deny raw TCP at the kernel for sandboxes in `NetworkingMode::None`.
  Decide whether that is worth the per-kernel-version branching.
- **The remaining fail-open surface is the RO-rootfs exemption, not the
  entrypoint:** the entrypoint already refuses to proceed on a
  `NotEnforced` ruleset (`exit(64)`) — but only when `/` is writable. A
  root daemon whose rootfs mount is read-only is admitted with no landlock
  at all, on the reasoning that the mount is the equivalent confinement.
  Whether that equivalence holds under the ratcheted access set (it does
  not cover `Truncate` on a v1/v2 kernel, and covers nothing at all for
  the writable tmpfs surfaces) is the open policy question. The 9p share
  plane has NO such exemption — it refuses at create.

## Recommendation

Bundle the ABI ratchet with the next guest-image / guest-kernel bump (it
pairs naturally with kernel-version movement). Low risk, pure hardening,
independent of the Linux micro-VM tier
([`docs/architecture/strong-isolation-linux-microvm.md`](../architecture/strong-isolation-linux-microvm.md)).
Defer the network-rules and fail-closed questions to that milestone unless
a concrete need surfaces first.

*Carrier note (byzantion/phase-8):* the concrete vehicle this recommendation
was waiting on now exists — the phase ships a pinned from-source guest kernel
(`linux-6.6.87` virtio-delta, `assets/firecracker-guest/build.sh`), and the
Firecracker guest APPLIES landlock in-guest (tier-local RW paths), so a
ratchet would harden both tiers at once. The next FC guest-kernel bump is the
natural moment; the item stays Open.

*Note of 2026-12-22:* the Firecracker guest's kernel is `linux-6.18.70` now, whose
landlock reports ABI 7. The entrypoint already asks for ABI 5, not the ABI 2 that this
item's header named and its older text above still names, so the device-ioctl right
(ABI 5) came into force with the kernel and
`live_fc_landlock_refuses_a_device_ioctl_outside_the_list` pins it. Still open: the
network rules (ABI 4), the scopes on signals and abstract sockets (ABI 6), and the
question of a read-only root without landlock.
