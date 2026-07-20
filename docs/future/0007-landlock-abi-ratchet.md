# future/0007 — landlock ABI ratchet (best-effort v2 → v6)

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking any release; pure defense-in-depth (Landlock is
> already integrated at ABI V2). Bundle with the next guest-image/kernel bump
> **Note:** Optimization. Pure defense-in-depth; the current ABI V2 ruleset is
> correct and safe — this only *adds* controls on newer kernels. Not blocking
> any release.
> **First flagged:** 2026-06-03, during the MXC/OpenShell landscape review
> ([`docs/architecture/landscape.md`](../architecture/landscape.md)).
> **Owner:** founder

## Summary

`backend/landlock.rs` pins the ruleset to **ABI V2** — RW paths get
`AccessFs::from_all(ABI::V2)`, and `KernelFeatures::landlock_v2`
(`backend/kernel_features.rs`) probes only the 5.19 floor. Newer Landlock
ABIs add access modes that Proxenos currently leaves on the table:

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
behavior. Proxenos's existing graceful-skip pattern (the entrypoint logs
and continues when Landlock is unavailable) is preserved.

## Touch-points (must move in lockstep)

- `backend/landlock.rs::compute_paths` — RW grant is `from_all(ABI::V2)`;
  becomes a best-effort highest-ABI access set.
- `proxenos-agent-entrypoint` (`src/linux.rs`) — the `restrict_self`
  application site; must request the ratcheted ABI and keep the
  log-and-continue fallback.
- `backend/kernel_features.rs::landlock_v2` — generalizes from a single
  5.19 bool toward a max-supported-ABI probe (or stays a floor and lets
  the `landlock` crate's compat layer do the per-mode negotiation).

## Secondary considerations

- **Network rules (v4)** as defense-in-depth over the egress proxy: the
  proxy remains the policy/audit point; Landlock v4 would additionally
  deny raw TCP at the kernel for sandboxes in `NetworkingMode::None`.
  Decide whether that is worth the per-kernel-version branching.
- **Fail-open vs fail-closed:** today Landlock unavailability is fail-open
  (entrypoint continues without it). Consider fail-closed in production
  when a policy explicitly demands FS confinement. This is a policy
  decision, not a mechanical change — left open here.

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
