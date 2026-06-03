# Future 0007 — youki 0.6.0 cannot bind-mount a socket file (egress path)

> **Status:** Open.
> **Severity:** Moderate. The `DnsAllowList` egress path (v1.0/phase-3 N.4)
> is **non-functional on youki 0.6.0** — a sandbox with mediated egress
> cannot be created, because the per-sandbox egress *socket* bind-mount
> fails. `NetworkingMode::None`/`DaemonOnly` sandboxes are unaffected.
> `egress_policy_registered_on_create_unregistered_on_destroy` self-skips
> (its create fails), so CI stays green but the feature is silently
> untested.
> **First flagged:** v1.0/phase-4.9 rootless bring-up on x86_64 Aurora.
> **Owner:** founder

## Summary

youki 0.6.0 cannot bind-mount a **socket** file. In `rootfs/mount.rs`,
`mount_into_container` decides how to create the bind destination from
`src.is_file()` — which is `false` for a socket — so it falls through to
`mkdir` a *directory* destination and then bind-mounts the socket onto a
dir, which the kernel rejects with `EINVAL`.

The daemon-control socket hit the same wall and was fixed in 4.9 by
bind-mounting the per-sandbox *directory* that holds `daemon.sock` (the
`SbMount::DaemonSocket` arm in `oci_spec.rs`) rather than the socket file.
The **egress** socket has the same problem but is not fixed yet:

```
oci_spec.rs (DnsAllowList branch): bind-mount
  source = ${state_dir}/egress.sock          ← a SHARED listening socket
  dest   = /run/proxenos/egress.sock         ← fails EINVAL (socket source)
```

## Why it isn't the same one-line fix

`daemon.sock` is per-sandbox, so moving it into a per-sandbox directory
and binding the directory was clean. `egress.sock` is a **single shared**
listener (`EgressProxy`, bound once at daemon start) that resolves the
calling sandbox per-connection via `SO_PEERCRED`. It can't simply move
into one sandbox's directory.

## Options

1. **Hard-link the shared egress socket into each sandbox's control dir.**
   `std::fs::hard_link(${state_dir}/egress.sock,
   ${sandbox_socket_dir}/<id>/egress.sock)` at create (same filesystem,
   so the link is cheap); the existing directory bind-mount then exposes
   it at `/run/proxenos/egress.sock`. Connecting through a hard link
   reaches the same listener, and `SO_PEERCRED` attribution is unchanged.
   Smallest change; removes the separate egress bind-mount entirely.
   Needs the per-sandbox control dir to be writable by the daemon (it is)
   and the hard link cleaned up on destroy (the dir is already removed).
2. **Per-sandbox egress sockets.** Bind one egress listener per sandbox in
   its own directory. Cleaner isolation, but multiplies listeners and
   restructures `EgressProxy`.
3. **Vendor + patch youki** to create a non-directory bind destination for
   socket/fifo/device sources (a one-line `is_file()` → `!is_dir()` style
   fix). Matches the `arcbox-vz` vendor precedent but makes a
   security-critical dependency a maintenance burden; avoid unless the
   directory-bind workaround proves insufficient.

## Recommendation

Option 1 when the `DnsAllowList` egress path is next exercised. Until
then the directory-bind for `daemon.sock` keeps every non-egress sandbox
working; only mediated-egress sandboxes are blocked, and the skipped test
documents it.
