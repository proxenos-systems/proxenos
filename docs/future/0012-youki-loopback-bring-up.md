# future/0012 — patch youki to bring up `lo` (remove the transient egress cap)

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), and with it
> libcontainer and the capability that proxd lent it. In a VM the guest brings `lo` up itself, as
> its root. The text below is as it was filed.
> **Kind:** hardening
> **Blocking:** Not blocking; security hardening. Patch youki to bring `lo` up
> before the cap drop, removing the transient `CAP_NET_ADMIN` grant the
> v1.0/3.4 egress fix needs. Bundle with the next youki-vendor / guest-image
> work
> **Note:** Optimization (security hardening).
> **First flagged:** v1.0/3.4 egress live bring-up on x86_64 Aurora.
> **Owner:** founder

## Summary

A `DnsAllowList` egress sandbox needs its network-namespace loopback
(`lo`) UP so the in-guest egress relay can bind `127.0.0.2:3128`. youki /
`libcontainer` 0.6.0 — unlike runc — does **not** bring `lo` up when it
creates the netns (its `network` module is gated on the OCI `netDevices`
feature, which the Proxenos spec does not set; there is no `lo` handling
anywhere in the crate). The same holds for 0.7.0, which
`owed/release-readiness/t7/03` pins (read in its source, not run). See
[`0010`](0010-youki-socket-bind-mount-egress.md).

The v1.0/3.4 fix (shipped) brings `lo` up from our own entrypoint:
the daemon grants the `DnsAllowList` init `CAP_NET_ADMIN`
(bounding/permitted/effective only), the entrypoint brings `lo` up at
startup, then **immediately drops all capabilities** so the init serves
its whole life at zero caps and exec'd harness children never inherit the
cap (`drop_all_capabilities` in `proxenos-agent-entrypoint/src/linux.rs`).
The cap is held only during a single-threaded startup window with no
harness running — but it is, briefly, a deviation from the empty-caps
lockdown.

## The upstream-correct fix

runc brings `lo` up in its `init` phase, **before** it applies the OCI
spec's capability set — so the container process never holds
`CAP_NET_ADMIN` at all. The equivalent for Proxenos is to **vendor +
patch `libcontainer`** (à la the `p9` vendor under `third_party/`
with a `[patch.crates-io]`) to bring `lo` up in youki's init phase before
the cap drop. That would let us:

- restore the **empty capability set** for `DnsAllowList` inits (drop
  `capabilities_for`'s `net_admin_capabilities()` branch in `oci_spec.rs`);
- delete the entrypoint's `bring_up_loopback` + `drop_all_capabilities`
  (the grant+drop dance);
- remove the transient-cap window entirely.

## Why deferred

- The shipped grant+drop already returns the init to zero caps for its
  entire serving life; the residual exposure is a single-threaded startup
  window running only our own ~10 lines of code, with no harness running.
  The security delta is small.
- `libcontainer` is a **security-critical** dependency; forking it is a
  materially bigger maintenance + audit burden than the small queue-affinity
  patch the `arcbox-vz` vendor carried until #796, and each vendor is "a security review" per
  `CLAUDE.md`.
- Best bundled with the next time we are already touching the youki
  vendor / guest-image-kernel surface, or if upstream youki adds a
  loopback-bring-up (track upstream; contribute the fix if feasible).

## When to do it

When the youki vendor is opened for another reason, or before a tagged
release if the transient-cap window is judged unacceptable. Until then,
the grant+drop in v1.0/3.4 is the operative implementation.
