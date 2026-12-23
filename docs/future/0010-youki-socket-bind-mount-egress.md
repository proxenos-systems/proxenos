# future/0010 — youki 0.6.0 cannot bind-mount a socket file (egress path)

> **Status:** Resolved
> **Kind:** defect
> **Severity:** moderate
> **Resolved:** v1.0/3.4 (live bring-up) — hard-link + loopback grant+drop;
> proven live on the rootless x86_64 devbox (Aurora).
> **Blocking:** Hard-link the shared `egress.sock` into the per-sandbox
> control dir (rides in via the `/run/proxenos` directory bind) + bring the
> netns `lo` up (grant+drop `CAP_NET_ADMIN`). `DnsAllowList` egress proven
> live (create + connectable socket + audited deny path)
> **Note:** Was Moderate — the `DnsAllowList` egress path (v1.0/3.4) was
> non-functional on youki 0.6.0. Now proven live on the rootless x86_64
> devbox: `DnsAllowList` sandboxes create, the egress socket is connectable
> in-guest, and the deny path is audited.
> **First flagged:** v1.0/phase-4.9 rootless bring-up on x86_64 Aurora.
> **Owner:** founder

## Summary (original problem)

youki 0.6.0 cannot bind-mount a **socket** file. In `rootfs/mount.rs`,
`mount_into_container` decides how to create the bind destination from
`src.is_file()` — which is `false` for a socket — so it falls through to
`mkdir` a *directory* destination and then bind-mounts the socket onto a
dir, which the kernel rejects with `EINVAL`.

The daemon-control socket hit the same wall and was fixed in 4.9 by
bind-mounting the per-sandbox *directory* that holds `daemon.sock` (the
`SbMount::DaemonSocket` arm in `oci_spec.rs`) rather than the socket file.
The **egress** socket had the same problem — but is a single shared
listener (`EgressProxy`, bound once at daemon start, resolving the caller
per-connection via `SO_PEERCRED`), so it could not simply move into one
sandbox's directory.

## Resolution — Option 1 (hard-link) + the loopback prerequisite

**The socket mount (Option 1, hard-link).** At create, the daemon
`hard_link`s the shared `${state_dir}/egress.sock` into the per-sandbox
control directory (`${state_dir}/sandbox-sockets/<id>/egress.sock`) —
which the `DaemonSocket` arm already directory-bind-mounts onto
`/run/proxenos`. The link surfaces at `/run/proxenos/egress.sock`; a hard
link is another directory entry for the same socket inode, so connecting
through it reaches the daemon's listener, and `SO_PEERCRED` attribution is
unchanged. The separate socket-file bind in `oci_spec.rs` was dropped
entirely. Source and link share the `${state_dir}` filesystem (no
`EXDEV`); destroy's `remove_dir_all` of the control dir carries the link
away. Touched `oci_spec.rs` (drop the socket bind, keep the proxy-env
injection) + `native_linux.rs` (link at create).

**The loopback prerequisite (discovered live).** The in-guest egress
relay binds `127.0.0.2:3128`, but youki 0.6.0 (unlike runc) leaves the
sandbox netns `lo` administratively **DOWN**, so the relay path is dead
(`ENETUNREACH`). Bringing `lo` up needs `CAP_NET_ADMIN`, but the sandbox
init runs with an empty capability set. Fix: the daemon grants the
`DnsAllowList` init `CAP_NET_ADMIN` (bounding/permitted/effective only,
never inheritable/ambient), and the entrypoint brings `lo` up at startup
then **immediately drops all capabilities** (`capset`) — before the relay
thread or any exec, while single-threaded — so the init serves its whole
life at zero caps and exec'd harness children never inherit the cap. This
is the **grant+drop** design (chosen over a daemon-side `nsenter` helper
or a youki patch). Touched `oci_spec.rs` (`capabilities_for`) +
`proxenos-agent-entrypoint/src/linux.rs` (`bring_up_loopback` +
`drop_all_capabilities`).

The fully-upstream-correct fix — patch youki to bring `lo` up in its init
phase *before* the spec's cap drop, removing even the transient grant — is
tracked in [`0012-youki-loopback-bring-up.md`](0012-youki-loopback-bring-up.md).

**Since libcontainer 0.7.0 (2026-12-23, `owed/release-readiness/t7/03`).** 0.7.0
can mount a single socket. Nothing here changes: proxd's own sockets still ride
the directory bind, and a caller's bind of a single socket, pipe or device file
is refused at create on the container tier (`refuse_special_bind_sources`,
`native_linux.rs`).

## Proven live

- `proxenos-sandbox/tests/native_linux.rs::egress_policy_registered_on_create_unregistered_on_destroy`
  now **runs and passes** (no longer self-skips): a `DnsAllowList` sandbox
  creates, and the policy registers at create / unregisters at destroy.
- `proxenos-daemon/tests/integration/sandbox_live_e2e.rs::live_dns_allow_list_egress_denies`
  drives a real `curl` through `HTTPS_PROXY` and asserts, in the audit log,
  that an out-of-policy CONNECT is denied `destination_not_in_policy` (proving
  the hard-linked socket is connectable in-guest and the policy gate fires).
- `proxenos-daemon/tests/integration/sandbox_live_e2e.rs::live_dns_allow_list_egress_allows`
  (v1.0/3.7) proves the allow path: with a real `NetworkPolicy` capability
  threaded through create (gated `requested ⊆ grant`), an in-policy CONNECT to
  a host-side echo server yields `network.connection_allowed` (authorized by
  the issued cap) + `network.connection_closed` with bytes that crossed the
  spliced tunnel.
- `proxenos-sandbox/tests/egress_uds.rs::revocation_between_connections_denies_next_and_records_both`
  (v1.0/3.8) drives two connections through the proxy socket — the first
  allowed, then the capability is revoked and the next denied by the
  per-connection re-check — and asserts both land in the queryable
  `network_connections` mirror. The v1.0/3.8 live allow/deny egress E2E (both
  backends) now also asserts that mirror reflects the real sandbox's egress.
- `proxenos-daemon/tests/integration/sandbox_live_e2e{,_macos}.rs::live_*real_internet_git_clone_{allows,denies}`
  (v1.0/3.8, opt-in `PROXENOS_LIVE_INTERNET_TESTS`) close the loop against the REAL
  internet: a `DnsAllowList` sandbox shallow-clones `github.com/octocat/Hello-World`
  over **verified HTTPS** (no `-k`) through the hard-linked socket (Linux) / vsock 52001
  (macOS) and the clone SUCCEEDS (`exit 0` + `README` present), while an out-of-policy
  `gitlab.com` clone is 403'd at the proxy on the CONNECT line. Validated live on macOS
  AVF; the Linux pair runs on the x86_64 devbox.

## Options considered (for the record)

1. **Hard-link the shared egress socket into each sandbox's control dir.**
   Selected. Smallest change; removes the separate egress bind-mount.
2. **Per-sandbox egress sockets.** Cleaner isolation, but multiplies
   listeners and restructures `EgressProxy`. Not needed once Option 1 was
   proven to yield a connectable socket in-guest.
3. **Vendor + patch youki** to bind non-directory sources. Avoided for the
   socket mount; a narrower youki patch for the *loopback* gap is tracked
   in 0012 as a future hardening.
