# ADR 0037 — SSH egress rides the CONNECT path; the protocol label is a declaration

> **Status:** Accepted
> **Date:** 2026-09-07
> **Amends:** [`docs/prds/v1.0/phase-3-network-policy.md`](../prds/v1.0/phase-3-network-policy.md)
> §"SSH/TCP passthrough" and its acceptance line ("the v1.0 runtime is
> HTTPS-CONNECT-only; SSH/TCP egress is reserved") — superseded, not extended:
> SSH and the other declared protocols ride the one existing CONNECT path; the
> port-distinguished raw passthrough (`SO_ORIGINAL_DST`, the framed vsock
> prefix) is not built and is folded into the reserved transparent-proxy
> follow-on.
> **Amended:** 2026-09-28 — decision 3 and decision 4, by gortyn/phase-5
> (the sandbox → mesh SSH branch); see §Amendment below.
> **Related:** [gortyn/phase-3](../prds/gortyn/phase-3-ssh-agent-brokering.md)
> decision 9 (G1's reading, the client plumbing, the derived known_hosts);
> [gortyn/phase-2](../prds/gortyn/phase-2-ssh-stream-bridge.md) decision 3
> (the `ProxyCommand` client-capture precedent);
> [`invariants.md`](../architecture/invariants.md) §"Network egress is the sole
> BYTE-STREAM off-box path" (renamed at gortyn/4.3; the section was "…the sole
> off-box path" when this ADR was written); [`future/0013`](../future/0013-mitm-deep-audit-mode.md) (MITM
> stays refused).

## Context

A `DnsAllowList` sandbox's sole off-box path is the attributed CONNECT proxy,
which pinned `Protocol::Https` at its one policy call. gortyn/phase-3's G1 needs
unmodified Git-over-SSH from inside such a sandbox. The policy model, the wire
enum, the lattice, the audit payload and the `network_connections` column all
modeled `Ssh`/`Tcp`/`Http` from v1.0/phase-3, inert. OpenSSH does not read
`HTTPS_PROXY` but has a first-class proxy affordance (`ProxyCommand`), so the
transparent-proxy revisit trigger (a client with no proxy affordance) is not met.

## Decision

1. The proxy admits `CONNECT host:port` iff some declared destination admits
   `(host, port)` under one of ITS declared protocols (a `NetworkPolicy` read
   that names the admitting protocol, port-affine canonical order: the
   protocol whose scheme default equals the port first, then `Https`, `Ssh`,
   `Http`, `Tcp`); the admitting protocol's string is the audit and mirror
   `protocol`. All four protocols are live under this one rule; `allow_http`
   gates `Http` inside `permits` as before; `Tcp` still needs explicit ports;
   `bandwidth_cap_bps` stays inert.
2. The protocol label is the recipe author's DECLARATION of intent and the
   scheme-default-port macro. The proxy enforces host and port; it cannot see
   the stream (CONNECT-passthrough) and does not classify it. A bare `Https`
   destination admits nothing on 22 (effective ports {443}); an `Https`
   destination with explicit `ports: [22]` is admitted and audited as
   `https`/22 — visible, reviewable, never silently relabeled by the proxy.
   Nonstandard SSH ports are declared as `Ssh` with explicit ports.
3. The path count stays one; no invariant clause is amended. "CONNECT-passthrough
   only" is a statement that the proxy terminates nothing — SSH is end-to-end
   encrypted inside the tunnel exactly as TLS is. Every bound (`HEAD_READ_DEADLINE`,
   `MAX_INFLIGHT_EGRESS`), the per-connection capability re-check, daemon-side
   DNS, and the four `network.*` kinds apply unchanged.
4. The in-sandbox client is captured by platform plumbing, not by recipe content:
   an image drop-in `Include`s a per-sandbox `/run/proxenos/ssh_config` whose
   `ProxyCommand` is `proxenos-agent-entrypoint --egress-connect %h %p` (a
   stdio↔CONNECT pump to the existing in-guest relay); `GlobalKnownHostsFile`
   is a per-sandbox `known_hosts` derived from the operator's own trust store
   filtered to the declared `(host, port)`s; `StrictHostKeyChecking yes`;
   `IdentityAgent` names the brokered socket iff present. Injected for every
   `DnsAllowList` sandbox. On the container tier the files ride the read-only
   control-directory bind. On AVF and Firecracker they are 0644 files on the
   guest's `/run/proxenos` tmpfs, so guest root can modify or replace them.
   These client defaults bound no authority: the proxy and the signing broker's
   destination check are the controls, including when a user config overrides
   them.
5. The transparent path (in-guest synthetic DNS + interceptor) stays reserved
   with its trigger restated: a first-class harness whose git/ssh transport
   cannot be pointed at `ProxyCommand`.

## Consequences

- `docs/architecture/network-policy.md`'s as-built scope note is rewritten;
  `Protocol::Ssh`'s doc comment loses the `SO_ORIGINAL_DST` text.
- An already-registered recipe carrying an `Ssh` (or `Tcp`, or `Http` +
  `allow_http`) destination becomes live at the next launch — disclosed in the
  0.26.0 release notes; the seeded recipes carry none.
- The VM guests need `openssh-client` and the per-sandbox files delivered by a
  control frame (gortyn/3.3). *As built (3.3, 2026-09-09):* the AVF and
  Firecracker images carry `openssh-client`, the `ssh_config.d` Include and a
  `/usr/local/bin/proxenos-agent-entrypoint` symlink to their `/sbin` install
  (the stanza bytes identical on every tier); the two files cross as the
  `SshClientFiles` control frame (tag 17) into the per-sandbox `/run/proxenos`
  tmpfs, `known_hosts` first, bounded by the 16 MiB frame cap.
- The network row and the agent row correlate by sandbox and time, not
  cryptographically; a derived hostname on the agent row from the provisioned
  known_hosts is decoration, marked `derived`. *As built (3.4, 2026-09-15):*
  not built — the network row carries the declared `host:port`, the agent row
  carries the destination host-key fingerprint and, when the pin store maps it
  to a seat, `derived_device_uuid`; no hostname is derived on either row.

## Amendment (2026-09-28, gortyn/phase-5)

Decision 3's "no invariant clause is amended" held for gortyn/3.2; gortyn/phase-5
amends it (the phase's PRD, decision 13: a dated amendment rather than a new ADR,
so the SSH-egress story stays in one place). A declared fleet seat,
`<uuid>.mesh`, rides this same CONNECT path, so the path count stays one. What
differs is resolution: the proxy claims the whole `.mesh` suffix and resolves a
seat by mesh MEMBERSHIP, through the dialer the host's tag-102 door uses. It
never uses DNS and has no fallback, so decision 3's "daemon-side DNS … apply
unchanged" now reads "for ordinary destinations".

The invariants changed:
- the byte-stream clause gains the branch's five-reason argument (declared and
  gated twice per CONNECT, by the `NetworkPolicy` and the pre-issued `SshDial`;
  one exact uuid, never a glob; passthrough; posture `on` only; no authority
  beyond the launcher's pre-issue);
- the bounds clause gains a per-sandbox `.mesh` stream cap;
- the `network.*` reason set gains four appended reasons.

Decision 2's examples (`Https` on an explicit 22, a nonstandard SSH port under
`Ssh`) are for ordinary destinations. A seat declares only `Ssh` on 22 at one
canonical uuid (the shape rule). Decision 4's derived `known_hosts` gains a
second source: for a seat, the host's pin store is the only positive source.
The operator's store contributes only `@revoked` lines, and a guard keeps an
operator positive for another destination from vouching for a seat. The
branch verifies a seat's served host keys against those pins and never writes
one.

Unchanged: the proxy terminates nothing, the guest asserts nothing, every
CONNECT is re-checked (a seat twice), the client defaults still bound no
authority, and decision 5's reserved transparent path is untouched.

Full text: `docs/architecture/invariants.md` §Sandboxing and §Mesh;
`docs/prds/gortyn/phase-5-sandbox-mesh-ssh.md`. Evaluated live at gortyn/5.4:
`docs/prds/gortyn/results/M5.4-real-fleet.md`.
