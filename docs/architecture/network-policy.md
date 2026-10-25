# Network policy & mediated egress

v1.0/phase-3. How a sandbox reaches the network without the daemon ever
losing the thread: a `DnsAllowList(NetworkPolicy)` sandbox has **no ambient
network** at all, and its single off-box BYTE-STREAM path runs through a daemon-side
**egress proxy** that matches every connection's destination against a
declarative allow list, re-checks the authorizing capability, audits the
decision, and — on allow — splices an end-to-end-encrypted tunnel it cannot
read. (The one other off-box path, gortyn/4.3's agent-forward door, carries
whole ssh-agent messages and no byte stream: `invariants.md` §"Network egress
is the sole BYTE-STREAM off-box path".)

This is the substrate v1.0/phase-4 (harness recipes) builds on: a recipe that
needs more than the daemon socket declares a `NetworkPolicy`, and the harness
inside the sandbox reaches exactly the hosts the recipe named, nothing more.

The declarative types live in
[`proxenos-capabilities/src/policy.rs`](../../crates/proxenos-capabilities/src/policy.rs)
(next to the [`Attenuable`](capabilities.md) lattice they participate in); the
runtime lives in
[`proxenos-sandbox/src/egress/`](../../crates/proxenos-sandbox/src/egress/).

## Threat model

Mediated egress defends against a **compromised or misbehaving harness inside
the sandbox** trying to reach hosts its recipe never declared — exfiltration to
an attacker endpoint, pulling a second-stage payload, calling an unapproved
API. The defense is structural, not advisory: the sandbox has no route off-box
*except* the proxy, so a process that ignores the `HTTPS_PROXY` env var doesn't
get a fallback path — it gets `ENETUNREACH`. Every reachable destination is on
the allow list because there is nowhere else to go.

What it deliberately does **not** defend against in v1.0:

- **In-stream content.** The proxy is CONNECT-passthrough; it never terminates
  TLS, so it sees the destination but not the bytes. A harness that is
  *authorized* to reach `api.github.com` and chooses to send your secrets there
  is outside this boundary (that is what the capability grant and the recipe
  author vouch for). Deep content audit (MITM) is deferred to v1.x and refused
  at sandbox-create — see [CONNECT-passthrough](#connect-passthrough-and-the-credential-safety-posture).
- **DNS as a covert channel.** v1.0 closes DNS by construction (no resolver, no
  route), which removes the *accidental* exfil channel, but a transparent DNS
  proxy that would let the daemon observe and allow-list individual queries is
  reserved for v1.x — see [DNS](#dns-closed-by-construction).

The proxy is the enforcement point; the capability is the authority; the audit
log is the forensic record. None of the three trusts the guest.

## The four networking modes

`NetworkingMode` ([`proxenos-sandbox/src/spec.rs`](../../crates/proxenos-sandbox/src/spec.rs))
is the sandbox's whole network posture, `#[non_exhaustive]`:

| Mode | Off-box network | Use |
|---|---|---|
| `None` | none | a fully air-gapped sandbox |
| `DaemonOnly` | none (only the daemon IPC socket) | **the default** for agent sandboxes; the daemon mediates any need |
| `Host` | full host networking | **strongly discouraged**, development only; requires the matching `SandboxLifecycle` attenuation |
| `DnsAllowList(NetworkPolicy)` | the declared allow list, via the egress proxy | this subsystem |

Only `DnsAllowList` carries a policy and engages the egress proxy; the other
three are postures the backend realizes directly (an empty netns for `None` /
`DaemonOnly`, host netns for `Host`). `Host` exists for local development and is
gated behind capability attenuation precisely because it is the escape hatch the
rest of the design exists to avoid.

## Architecture: mediated egress

The as-built data path, identical in shape on both backends:

```
harness in sandbox
   │  HTTPS_PROXY=http://127.0.0.2:3128
   ▼
in-guest relay  (proxenos-agent-entrypoint, binds 127.0.0.2:3128)
   │  Linux: bind-mounted Unix socket   macOS: vsock port 52001
   ▼
daemon egress proxy  (EgressProxy, proxenos-sandbox/src/egress)
   │  CONNECT host:port  →  policy match  →  capability re-check  →  audit
   ▼
real destination  (daemon-side TcpStream::connect; daemon resolves DNS)
   — or, for a declared fleet seat `<uuid>.mesh` (gortyn/phase-5): the mesh
     dialer, by MEMBERSHIP, never DNS → the seat's sshd over `proxenos/ssh/1`
```

The sandbox has **no NIC and no route off-box** — an empty network namespace on
Linux (only `lo`), a NIC-less AVF guest on macOS (only `lo`). The single
outbound path is the in-guest relay the entrypoint binds at
`EGRESS_RELAY_ADDR` (`127.0.0.2:3128` — a single source of truth shared by both
backends' env injection, so the address can never drift; `127.0.0.2` avoids
colliding with a harness's own `127.0.0.1:3128`). The relay forwards to the
daemon's `EgressProxy` over a bind-mounted Unix socket (Linux) or vsock 52001
(macOS).

This **diverged from the original design** (veth pair + NAT + nftables +
a daemon-side DNS resolver, sketched in the PRD and `phase-3-design-notes.md`):
the empty-netns + `HTTPS_PROXY`-relay posture subsumes all of it, and v1.0/3.6
reconciled the docs to match. The reconciliation is not a downgrade — it is
strictly simpler and closes the same channels (see [DNS](#dns-closed-by-construction)).

### The egress module

[`proxenos-sandbox/src/egress/`](../../crates/proxenos-sandbox/src/egress/) is
one pipeline:

- **`mod.rs`** — `EgressProxy`, constructed once at daemon startup over the
  shared capability engine, audit log, `Attribution` map, per-sandbox
  `PolicyRegistry`, and `SandboxStore`. `bind_uds(path)` binds the Linux UDS
  listener (`0600`, owner-only) and spawns the accept loop; `serve_vsock_connection`
  is the macOS entry. Backends call `register_sandbox_policy` /
  `unregister_sandbox_policy` as `DnsAllowList` sandboxes start and stop.
- **`connect_parser.rs`** — `parse_connect` turns the `CONNECT host:port` request
  line into a `ConnectTarget`. The head is read one byte at a time up to the
  terminating `\r\n\r\n` (bounded at 8 KiB) so no tunnel bytes are ever consumed
  into the header buffer.
- **`policy_registry.rs`** — `PolicyRegistry` maps `SandboxId → RegisteredPolicy`
  (`{ policy, capability_id, session, recipe_id }`), the in-memory authority the
  proxy consults per connection.
- **`proxy.rs`** — `serve`, the transport-neutral per-connection handler both
  backends converge on.
- **`mesh.rs`** — the `.mesh` branch's dial seam (gortyn/5.3): `MeshDialSeam`
  (the local pre-check and the dial), late-bound through `MeshDialSlot`,
  its refusals, and `MESH_STREAM_LIMIT`. The kernel's `EgressMeshAdapter`
  implements it over the host door's dialer, pin store and grant plane.

### The per-connection flow (`proxy::serve`)

Every connection runs the same sequence; the audit log records the whole arc:

1. **Attribute** the connection to a `SandboxId`. Linux reads the peer's PID via
   `SO_PEERCRED` (`read_peer_info`) and looks it up in the `Attribution` map;
   macOS already knows it from the per-VM vsock listener's CID. An
   unattributable connection is dropped silently — there is no policy to check it
   against and no sandbox to attribute a row to.
2. **Load** the sandbox's `RegisteredPolicy` from the `PolicyRegistry`; a
   sandbox with no registered policy is dropped.
3. **Parse** the `CONNECT` line. A malformed head gets `400 Bad Request`.
4. **`network.connection_attempted`** — emitted as soon as the target is
   recognizable, before any decision.
5. **Policy match** — `policy.admitting_protocol(host, port)`: the first
   DECLARED protocol that admits `(host, port)` in port-affine order (ADR
   0037). `None` emits **`network.connection_denied`**
   (`destination_not_in_policy`) and returns `403 Forbidden`. The label
   every row of the connection carries — the attempt row is emitted before
   this step — is the admitting protocol's string, or for a refused target
   the scheme-default macro (`:22` → `ssh`, `:443` → `https`, else `tcp`).
   **A `.mesh` host takes a stricter row 5** (gortyn/5.1 P5-2a; the Codex
   review's Q4). The proxy claims the whole `.mesh` suffix, and a request is
   admitted only if the host is a canonical `<uuid>.mesh`, the port is 22,
   the admitting protocol is `Ssh`, AND every `.mesh` row of the registered
   policy passes the shape rule. Anything else — a declared seat on port
   2222, a seat admitted under another label, a policy carrying a malformed
   `.mesh` row — is `destination_not_in_policy`. So for a seat, row 5 is
   also where a right-host, wrong-port request refuses.
6. **Per-connection capability re-check** — `engine.check(capability_id,
   CapabilityGrant::NetworkPolicy(policy), ctx)`. This is **never cached**
   (Principle 16): it catches a revocation, expiry, or session close that
   happened *since* sandbox-create. A failure emits `network.connection_denied`
   with the mapped reason (`capability_revoked` / `capability_expired` /
   `policy_disagrees_with_capability` / `internal`) and returns `403`.

   **Rows 6a–6e, for a `.mesh` seat only** (gortyn/5.3; the full argument
   and each rung's pin are in [`invariants.md`](invariants.md) §Sandboxing's
   byte-stream bullet). **6a** re-checks the registry-held `SshDial`
   capability for EXACTLY this seat, with the same codes as row 6. Then come
   the local rungs. Each is decidable from this seat's own state, and each
   is a `403` before step 7 with no mesh contact:
   - **6b**, the dial seam is unset (`mesh_unavailable`);
   - **6c**, the seat is this seat's own device (`mesh_self_target`);
   - **6d**, no pin exists for the seat (`mesh_seat_unpinned`), or the pin
     store cannot be read (`internal`);
   - **6e**, the per-sandbox stream cap is reached (`mesh_stream_limit`,
     `MESH_STREAM_LIMIT = 4`), never queued.
7. **`network.connection_allowed`** — records the authorizing
   `policy_capability_id`.
8. **Splice** — open the upstream, reply `200 Connection established`, and
   `copy_bidirectional` the two streams.
   - An ordinary destination gets a daemon-side `TcpStream` (the daemon
     resolves DNS here).
   - A `.mesh` seat is dialed through the mesh dialer (membership, never
     DNS). Its served host keys are then verified against the host's pins
     with `verify_only`, which never writes one.
   - An upstream failure is `502 Bad Gateway` after the `allowed` row, with
     an unclean zero-byte close: a connect error, a failed dial, or a seat
     host key that does not verify (a mismatch, a pin removed since the
     pre-check, a store fault). The admitted seat stream is dropped before
     the splice.
   - **The tunnel re-judges its authority for its whole life**
     (`owed/release-readiness/t13/04`). The connection subscribes to the
     capability engine's revocation generation before row 6. Once the
     generation moves (any revocation in the daemon) or the wall clock
     passes the earliest expiry of the capabilities rows 6 and 6a judged, it
     runs rows 6 and 6a again through `check`. A refusal records
     `capability.denied` (`revoked` / `expired` / ...) and ends the
     connection as an unclean close. A pass changes nothing.
   - A refusal that lands during the upstream open, before the `200`, answers
     **`403 Forbidden` after the `allowed` row**, with an unclean zero-byte
     close and no `network.connection_denied` row; the sandbox writes
     nothing upstream. A refusal after the `200` cuts the live tunnel, its
     close recording zero bytes (`owed/release-readiness/t13/13`).
9. **`network.connection_closed`** — bytes uploaded/downloaded, duration, and a
   `clean_close` flag, at teardown (including the 502 path, the post-`allowed`
   403 and a cut).

## The policy type and its lattice

`NetworkPolicy` is the declarative allow list carried both by
`CapabilityGrant::NetworkPolicy` (the *authority*) and by
`NetworkingMode::DnsAllowList` (the *request*). It is built from validated
parts:

- **`DnsHostPattern`** — `Exact("api.github.com")` or `SubdomainGlob("github.com")`.
  The glob is **apex-excluding**: `*.github.com` matches `api.github.com` but
  **not** the bare `github.com` (PRD-normative). Construction lowercases and
  strips the trailing FQDN dot so two patterns naming the same host compare
  byte-equal. This is deliberately distinct from Phase 5's `HostPattern::SuffixMatch`
  (which *includes* the apex) — the two describe different scopes and coexist.
- **`Protocol`** — `Https` (default 443), `Http` (80, gated by `allow_http`),
  `Ssh` (22), `Tcp` (no scheme default — requires explicit ports).
  `#[non_exhaustive]`.
- **`AllowedDestination { host_pattern, ports, protocols }`** — empty `ports`
  means "the protocol's scheme default"; a non-empty list is exact ports (no
  ranges in v1.0). The constructor rejects an empty protocol set and port `0`.
- **`NetworkPolicy { allowed_destinations, allow_http, mitm_enabled, bandwidth_cap_bps }`**
  — the constructor rejects an empty allow list (a "block everything" policy is
  just `NetworkingMode::None`) and `bandwidth_cap_bps = Some(0)` (the canonical
  "no cap" is `None`, which round-trips cleanly through proto3's zero-as-unset).

Two methods carry the weight:

- **`permits(host, port, protocol)`** is the per-connection gate the proxy
  applies — some `AllowedDestination` must `admit` the concrete triple, and an
  `Http` connection additionally requires `allow_http`.
- **`is_subset_of(parent)`** is the [`Attenuable`](capabilities.md#the-lattice)
  lattice rule: every child destination is subsumed by some parent destination;
  `allow_http` and `mitm_enabled` may only go `false → true` toward the parent;
  `bandwidth_cap_bps` is `child ≤ parent` (a `None` parent is unlimited and
  subsumes any child; a `None` child is the widest setting and is only a subset
  of a `None` parent). The lattice has proptest + table coverage
  (`attenuation_proptest.rs` / `attenuation_table.rs`).

**Empty `ports` in the lattice.** Per-destination subsumption compares the
two sides' **effective** port sets, **per protocol** — `effective_ports(d,
proto)` is `d.ports` when non-empty, else `{default_port(proto)}` (empty for
`Tcp`), i.e. exactly the resolution `admits` performs. An empty list is the
scheme default on **both** sides: a parent's empty `ports` does not mean
"every port", and a child's empty `ports` is not a widening against a parent
that already carries the default. A protocol the parent does not declare
contributes the empty set, so the protocol-subset rule falls out of the same
comparison. The expansion is deliberately **not** a union across the
destination's protocols — child `{ports: [22], protocols: [Https]}` under
parent `{ports: [], protocols: [Https, Ssh]}` is refused, because the
parent's `admits` resolves `Https` to 443 alone. `is_subset_of` is sound (it
never admits a triple `admits` would refuse at the parent) and exact on the
port and protocol axes; the one residual conservatism is the host axis,
where a destination admitting nothing at all is still refused against a
non-subsuming host pattern. `policy.rs`'s
`lattice_and_enforcement_agree_on_a_shared_table` pins the agreement by
enumerating concrete triples. This rule was the subject of the
repo-correctness-hardening M4 ruling (`docs/future/0060`), which resolved a
long-standing disagreement between the lattice and enforcement in favour of
`admits`.

**Scope note (ADR 0037, 2026-09-07).** The egress proxy admits `CONNECT
host:port` under the **first declared protocol that admits `(host, port)`**, in
port-affine order (the protocol whose scheme default equals the port first,
then `Https`, `Ssh`, `Http`, `Tcp`), and records that protocol's string in the
`protocol` field of the `network.*` rows and the `network_connections` mirror.
All four protocols are live under that one rule. The proxy **never classifies
the stream** (CONNECT-passthrough): the label is the recipe author's
declaration and the scheme-default-port macro; host and port are what is
enforced. A bare `Https` destination admits nothing on 22 (effective ports
`{443}`); `Https` with explicit `ports: [22]` is admitted and audited as
`https`/22 — visible, never relabeled; a nonstandard SSH port is declared
truthfully as `Ssh` with explicit ports. `allow_http` still gates `Http`
inside `permits`; `Tcp` still requires explicit ports. The port-distinguished
raw passthrough the v1.0 PRD sketched (`SO_ORIGINAL_DST` on Linux, a framed
prefix on macOS) is superseded, not built. A refused target has no admitting
protocol; its rows are labeled by the scheme-default macro that leads the
port-affine order (`:22` → `ssh`, `:443` → `https`, any other port →
`tcp`) — a description of the request, never a classification of a stream
that never opened. The rule is pinned by `admitting_protocol_table` (the
policy read, incl. the port-affine tie and the `Https`-on-22 declaration)
and, at the proxy, by `ssh_destination_is_admitted_and_audited_as_ssh` and
`bare_https_refuses_port_22_and_labels_refusals_by_the_scheme_default`. The
`bandwidth_cap_bps` field is modeled but not enforced (the reserved
`bandwidth_exceeded` denial reason marks where enforcement will attach).

## Capability gating

A `DnsAllowList` create is authorized twice over, by two different checks:

1. **At create time**, `SandboxCreateRequest.network_policy_capability_id`
   (field 4) names a `CapabilityGrant::NetworkPolicy` grant, and the dispatch
   gate enforces `requested ⊆ grant` — the spec's policy must be
   `is_subset_of` the grant's policy (attenuation, never escalation). A
   `DnsAllowList` spec with no policy capability is rejected; a policy that
   exceeds its grant is rejected.
2. **Per connection**, the proxy re-checks that same `capability_id` against the
   live engine (step 6 above). The create-time check is a point-in-time
   snapshot; the per-connection re-check is what makes **revocation take effect
   on the next connection attempt** without restarting the sandbox.

The grant is `CapabilityGrant::NetworkPolicy` (capabilities wire tag 22), issued
and attenuated through the existing `IssueCapability` / `AttenuateCapability`
RPCs — there is no policy-mutation RPC; minting a narrower policy is just
issuing an attenuated capability.

## DNS, closed by construction

There is **no daemon-side or in-guest DNS resolver, and no nftables/iptables, in
v1.0.** DNS is closed by the no-route posture, two ways:

- A **proxy-aware** client (anything honoring `HTTPS_PROXY`) never resolves
  in-guest — it sends `CONNECT host:port` and the *daemon* resolves the name,
  host-side, only after the policy match passes.
- A **non-proxy-aware** client's resolver attempts fail immediately
  (`ENETUNREACH` / `ECONNREFUSED`) because the sandbox has no route off-box — so
  the DNS-exfiltration channel that the original design's NXDOMAIN resolver was
  meant to guard is already closed, with no resolver to run.

This is the heart of the v1.0/3.6 reconciliation: the empty-netns posture closes
DNS *more* simply than a daemon-side resolver would have. **Reserved for v1.x**
(each a documented add-on, not a casual change): a DNS-based **transparent
proxy** — synthetic-loopback answers plus an in-guest interceptor — so
*non-proxy-aware* clients (e.g. Node `fetch`/undici, which ignore `HTTPS_PROXY`)
can egress; and a `network.dns_query` audit kind. The revisit trigger
(restated by ADR 0037) is a first-class harness whose transport ignores the
proxy env AND has no proxy affordance of its own — an embedded libgit2/libssh2
git transport would meet it; OpenSSH does not (`ProxyCommand`, which the
gortyn/3.2 client plumbing uses).

## CONNECT-passthrough and the credential-safety posture

The proxy reads the `CONNECT host:port` line, enforces policy by hostname, then
splices bytes with `copy_bidirectional` — it **never terminates TLS**, so it
never sees `Authorization` headers or request/response bodies. This is the
credential-safety posture, and it is *why* brokered credentials and the egress
path coexist: a credential injected into a harness's environment travels inside
the harness's own end-to-end TLS to the destination, and the proxy — which can
see the destination host but not the encrypted stream — is structurally incapable
of reading it. (See [credentials.md](credentials.md) for the broker side.)

The one mode that would break this — `NetworkPolicy.mitm_enabled`, a
TLS-terminating "deep audit" proxy — is **deferred to v1.x and refused at
sandbox-create** in v1.0. Leaving the flag unhandled would silently downgrade a
deep-audit request to plaintext passthrough, so `handle_sandbox_create` rejects
any `DnsAllowList` create whose policy sets `mitm_enabled = true` with
`bad_request`, before the backend-availability guard (host-independent;
hermetically tested). The wire field (`NetworkPolicyProto.mitm_enabled = 3`) and
the `mitm_with_brokered_credentials` denial reason stay reserved, so the engine
is a non-breaking v1.x addition. The deferred design and its rationale — a
daemon-held CA private key is a categorically new at-rest asset that can forge
trust for any host; the outbound leg must verify upstream certs or it becomes a
downgrade vector; the macOS half fights the read-only-rootfs posture; it
deliberately erodes the credential-safety differentiator — live in
[`docs/future/0013-mitm-deep-audit-mode.md`](../future/0013-mitm-deep-audit-mode.md).

## Audit and observability

**Four append-only `network.*` audit kinds**
([`proxenos-audit/src/lib.rs`](../../crates/proxenos-audit/src/lib.rs)), emitted
across a connection's life and sharing one `event_id`:

| Kind | When | Carries |
|---|---|---|
| `network.connection_attempted` | target parsed | sandbox, recipe, destination host:port, protocol |
| `network.connection_allowed` | every rung passes (rows 5–6, and 6a–6e for a `.mesh` seat) | the authorizing `policy_capability_id` |
| `network.connection_denied` | a rung refuses | a `denial_reason` |
| `network.connection_closed` | teardown | bytes up/down, duration, `clean_close` |

The **denial-reason strings** are an append-only set (`NETWORK_DENIAL_REASONS`):
`destination_not_in_policy`, `protocol_not_allowed`, `capability_revoked`,
`capability_expired`, `policy_disagrees_with_capability`,
`mitm_with_brokered_credentials`, `bandwidth_exceeded` (reserved),
`dns_resolution_failed`, `destination_unreachable`, `internal`, and the `.mesh`
branch's four — `mesh_unavailable` (gortyn/5.1), `mesh_self_target`,
`mesh_seat_unpinned`, `mesh_stream_limit` (gortyn/5.3). A round-trip
test (`network_denial_reason_strings_round_trip`) is the tripwire against silent
renames. `protocol_not_allowed` is likewise reserved with no producer: under ADR
0037 a declared host+port is admitted under its declared protocol
(`admitting_protocol`), so a miss is `destination_not_in_policy` and there is no
"right host, wrong protocol" case to name (settled gortyn/3.2 S9). The `.mesh`
branch keeps it so: a declared seat CONNECTed on another port, or admitted
under a label other than `Ssh`, is `destination_not_in_policy` at row 5
(gortyn/phase-5; the Codex review's round-2 note).

Audit emission **fails closed**: a failed append is logged loudly but the
connection's decision still completes (mirroring the engine's
`emit_denied_fail_closed` discipline). The hash-chained audit log is the
canonical record.

**The queryable mirror (v1.0/3.8).** Alongside the audit chain, the proxy writes
a `network_connections` table via `SandboxStore`: `insert_network_connection` at
the allow/deny decision, `finish_network_connection` (stamping `ended_at` and
final byte counters) at close. This mirror is **best-effort** — a DB error is
logged but never blocks the connection, and the audit chain remains the source
of truth. `list_recent_network_events` (IPC tag 61) pages over it, owner-scoped
via a `sandboxes` JOIN (no capability gate, consistent with `SandboxList`); the
`proxenos-test-client network events` subcommand exposes it.

## Backends

Both backends converge on the same transport-neutral `serve`; only attribution
and transport differ.

- **Linux** (`backend/native_linux.rs`, `backend/oci_spec.rs`). The sandbox runs
  in an empty network namespace; the shared `egress.sock` is hard-linked into the
  per-sandbox control dir (it rides in via the `/run/proxenos` directory bind) so
  the guest can reach it, and the netns `lo` is brought up via a transient
  `CAP_NET_ADMIN` grant+drop (youki-0010 resolved; the cap-drop is gated to the
  Linux path). Attribution is by peer PID (`SO_PEERCRED`). See
  [`docs/future/0010`](../future/0010-youki-socket-bind-mount-egress.md) and
  [`0012`](../future/0012-youki-loopback-bring-up.md).
- **macOS AVF** (`backend/native_macos_vm.rs`, v1.0/3.5). The guest is NIC-less;
  egress runs over a **second per-VM vsock listener on port 52001** (distinct
  from the 52000 control channel — a data-plane channel earns its own listener,
  see [invariants.md](invariants.md)) plus an in-guest relay. `lo` comes up with
  the AVF guest root's ambient caps, so the Linux cap-drop is gated off this
  path. Attribution is by the per-VM listener's CID — no per-connection peer
  lookup. The egress channel has **no nonce handshake**: the guest never asserts
  an identity on it (the daemon attributes by listener), so there is no claim to
  bind.

## Deferred to v1.x

- **MITM deep-audit engine** — TLS-terminating proxy mode; refused at create in
  v1.0. [`docs/future/0013`](../future/0013-mitm-deep-audit-mode.md).
- **DNS transparent proxy** — synthetic-loopback answers + in-guest interceptor
  for non-proxy-aware clients, and a `network.dns_query` audit kind. Trigger
  (ADR 0037): a first-class harness whose git/ssh transport cannot be pointed
  at `ProxyCommand`. The v1.0 PRD's port-distinguished raw passthrough
  (`SO_ORIGINAL_DST` / the framed vsock prefix) is folded in here — SSH and TCP
  ride CONNECT instead.
- **`bandwidth_cap_bps` enforcement** — type-modeled, not wired in the proxy.
- **`get_network_policy_for_recipe` (IPC tag 60)** — previews the policy a recipe
  would launch with. It needs the **recipe registry**, which is a
  **v1.0/phase-4** deliverable; the dispatch handler is a documented `bad_request`
  stub until then, and the wire tag is reserved. This is the one phase-3
  acceptance item that closes in phase-4 by construction, not a gap.

## Where to look

- [`crates/proxenos-capabilities/src/policy.rs`](../../crates/proxenos-capabilities/src/policy.rs)
  — `NetworkPolicy`, `AllowedDestination`, `DnsHostPattern`, `Protocol`; `permits`
  + `is_subset_of`.
- [`crates/proxenos-sandbox/src/egress/`](../../crates/proxenos-sandbox/src/egress/)
  — `EgressProxy` (`mod.rs`), `parse_connect` (`connect_parser.rs`),
  `PolicyRegistry` (`policy_registry.rs`), the per-connection flow (`proxy.rs`).
- [`crates/proxenos-audit/src/lib.rs`](../../crates/proxenos-audit/src/lib.rs)
  — the four `network.*` kinds and `NETWORK_DENIAL_REASONS`.
- [`crates/proxenos-kernel/src/dispatch.rs`](../../crates/proxenos-kernel/src/dispatch.rs)
  — the create-time `requested ⊆ grant` gate, the `mitm_enabled` refusal, and
  `list_recent_network_events` (tag 61) / the tag-60 stub.
- [`docs/prds/v1.0/phase-3-network-policy.md`](../prds/v1.0/phase-3-network-policy.md)
  — the normative PRD; [`invariants.md`](invariants.md) — the consolidated
  do-not-break rules; [`capabilities.md`](capabilities.md) — the lattice;
  [`credentials.md`](credentials.md) — the broker side of the credential-safety
  posture.
