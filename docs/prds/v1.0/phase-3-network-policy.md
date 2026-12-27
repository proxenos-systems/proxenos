# PRD: v1.0/phase-3 — Network policy framework

> **Status:** **Fully closed** — phase closed at milestone 3.10; its last open item, `get_network_policy_for_recipe` (tag 60), **resolved at v1.0/4.5** (which stamped the workspace `0.3.0`). The layered notes below track each milestone's as-built state. **Milestones 3.1–3.7 are built** (3.1 data model `2e8a14e`, 3.2 decisions `e10874b`, 3.3 egress proxy `97c7dab`, 3.4 Linux backend wiring `a85f924`, 3.5 macOS AVF backend — a second per-VM vsock-**52001** egress listener + an in-guest relay; 3.7 the `NetworkPolicy`-capability threading + create-time gate + the live allow path); 3.6 is **reconciled** (docs-only — the resolver is subsumed by the as-built design; see milestone 3.6); **3.7 is SHIPPED** (the egress allow path is live — a real `NetworkPolicy` capability is threaded through create and gated `requested ⊆ grant`); **3.8 observability is SHIPPED** (the egress proxy now writes the `network_connections` table over each connection's lifecycle — INSERT at the allow/deny decision, UPDATE at close — `list_recent_network_events` (tag 61) pages over it owner-scoped, and `proxenos-test-client network events` exposes it; the real-internet `git clone github.com` E2E + Claude-Code dogfooding + the guest-image ca-certificates/git addition remain a manual devbox gate, not the deterministic CI core); **3.9 is reconciled** (the MITM deep-audit *engine* — a TLS-terminating proxy mode — is **deferred to v1.x**; the create-time **guardrail SHIPPED**: a `SandboxCreate` whose policy sets `mitm_enabled = true` is refused at the gate rather than silently downgraded to plaintext passthrough — see milestone 3.9 + `docs/future/0013`); **3.10 is SHIPPED** — the documentation pass + phase close-out (the `docs/architecture/network-policy.md` subsystem deep-dive + the CLAUDE.md/invariants reconciliation); the sole open item, `get_network_policy_for_recipe` (tag 60), was a **v1.0/phase-4** deliverable by nature (it needs the recipe registry) and **resolved at v1.0/4.5** — the handler now returns a recipe's declared `NetworkPolicy` (`RecipeManage`-gated, the `GetRecipe` sibling), replacing the `bad_request` stub and stamping `0.3.0`. The **allow AND deny paths are proven on BOTH backends**: a `DnsAllowList` sandbox creates with its `NetworkPolicy` capability, the in-guest relay reaches the daemon egress proxy, and the proxy enforces by hostname — out-of-policy → `destination_not_in_policy`; in-policy → `network.connection_allowed` (authorized by the issued cap) + a spliced tunnel (`connection_closed` with bytes that crossed it). Transport specifics: **Linux** (youki-0010 resolved) hard-links the egress socket into the control dir and brings `lo` up via a transient `CAP_NET_ADMIN` grant+drop; **macOS/3.5** routes the relay over vsock 52001 and brings `lo` up with the AVF guest's ambient root caps — the cap-drop is gated to the Linux path so the AVF root keeps its caps (in-guest hardening is the deferred `docs/future/0011` decision). **3.7** threaded a real `NetworkPolicy` capability into create (the create-time gate enforces `requested ⊆ grant`, and the proxy's per-connection re-check authorizes against it), landing the **allow-path** live E2E on both backends. The macOS live tests self-skip in CI (AVF needs Apple Silicon + ad-hoc signing) — they are the manual gate. See `docs/future/0010`. The as-built mediated-egress design also **diverged from the 3.4/3.6 sketches below** — it uses an empty network namespace + the bind-mounted egress UDS (Linux) / vsock 52001 (macOS) + an in-guest `HTTPS_PROXY` relay (not veth + nftables + a daemon-side resolver), which subsumes 3.6's resolver entirely — 3.6 reconciled the milestone to documentation (DNS allow-listing is enforced at the egress proxy by hostname; no daemon-side resolver or nftables ship in v1.0).
> **Priority:** v1.0 (blocks phase-4 harness recipes)
> **Target executor:** Claude Code (Opus 4.7, xhigh reasoning by default; bump to max for the outbound-HTTPS architectural decision in milestone 3.2)
> **Sequencing:** Lands after both preliminary PRDs and after foundation/phase-4.7-4.10 close-out. Lands before v1.0/phase-4 (harness recipes).
> **Estimated effort:** 3-5 weeks for one engineer; some overlap possible with phase-1 (pool registry) and phase-2 (oMLX adapter), which have no dependency on phase-3.

> **As-shipped reconciliation (3.1, 2026-05-21):** the data-model
> commit landed eight intentional deviations from the original draft.
> They are documented inline in this PRD — search for the
> "**(as shipped, 3.1)**" markers — and surface in the commit body
> of `2e8a14e`. Highest-impact items: `host_pattern` is the typed
> `DnsHostPattern` (not `String`); the types live in
> `proxenos-capabilities/src/policy.rs` (not `proxenos-sandbox`);
> the migration is `0003_network_policy.sql`; and the sidecar
> policy on `SandboxSpecProto` rides tag `10` (alongside
> `NETWORKING_MODE_DNS_ALLOW_LIST = 4` on the enum, with the
> decoder rejecting mismatches).

## Phase summary

This phase ships the network-policy framework that lets sandboxed harnesses reach external services in a capability-gated, audited way. The existing sandbox infrastructure (foundation/phase-4, shipped through 4.5e) supports `NetworkingMode::DaemonOnly` (no ambient network; daemon socket is the only egress) and `NetworkingMode::Host` (full host network access; intended for development only, never for v1.0 harness use). Neither is appropriate for typical harness usage: Claude Code needs to `git push` to GitHub directly, npm-based harnesses need to fetch from the npm registry, an OpenCode session might need to fetch a doc page the user requested.

The substrate phase-4 (harness recipes) needs is a third mode that allows specific, declared, audited egress. This phase delivers it.

Concretely, this phase ships:

1. A new `NetworkingMode::DnsAllowList(NetworkPolicy)` variant on `SandboxSpec` carrying a declarative policy of allowed egress destinations.
2. A new `NetworkPolicy` capability grant in `proxenos-capabilities` gating which recipes can declare which policies.
3. Updated seccomp profile that permits the syscalls DNS resolution and TCP/TLS need, but only those.
4. A daemon-side outbound-HTTPS proxy that mediates harness traffic to declared destinations, providing per-connection audit attribution, capability re-checks, and (optionally) bandwidth accounting.
5. Linux backend changes: a network namespace per sandbox with the proxy reachable via a deterministic IP/port, plus iptables (or nftables) rules that DROP non-proxy egress and DNAT proxy-bound traffic transparently.
6. macOS AVF backend changes: vsock-mediated egress where the guest's HTTP/HTTPS client points at a vsock-based proxy endpoint rather than a TCP destination.
7. Three audit kinds covering connection attempts, allowed connections, and denied connections.
8. Two new IPC RPCs for management (`get_network_policy_for_recipe`, `list_recent_network_events`) and updates to sandbox-create IPC to carry the policy.

The fundamental design commitment: **harness egress is mediated by the daemon, not by the kernel's network stack alone.** This preserves audit attribution (the daemon sees every connection), preserves capability-gating (the daemon checks the policy on every connection), and preserves the no-TCP-listener rule for the daemon itself ([ADR-0002](../../decisions/0002-no-local-tcp-boundary.md)) by reaching the proxy over UDS on Linux and over vsock on macOS.

## Goals

1. **Enable harness recipes to declare egress requirements.** A recipe says "this harness needs to reach `*.github.com:443` and `registry.npmjs.org:443`" and the policy is enforced at the network boundary.
2. **Mediate all egress through the daemon.** Every TCP connection a sandbox initiates is observed by the daemon; the daemon checks the destination against the policy and the policy against the recipe's capability; allows or denies; audits.
3. **Per-connection audit attribution.** Audit entries record sandbox ID, recipe ID, destination (hostname + port), capability used, decision (allowed/denied), and (where computable) bytes transferred.
4. **Preserve the no-TCP-listener rule.** The daemon does not open TCP listeners. The harness reaches the egress proxy via UDS (Linux) or vsock (macOS), and the daemon's *outbound* TCP connections to the actual destination are made by daemon-side proxy logic, not by the harness.
5. **Reasonable performance.** Sub-100ms additional latency per HTTPS connection setup; throughput within 10% of unmediated egress for typical harness workloads. (Not a hard SLO; a design guideline.)
6. **Capability-gated.** A recipe cannot exceed its declared network policy at runtime; the policy is fixed at sandbox-create time and the capability check happens at sandbox-create time and at each new connection.

## Non-goals

- **Outbound UDP.** v1.0 supports TCP-based protocols only (HTTP, HTTPS, Git over HTTPS, SSH). UDP is not in scope. The seccomp profile blocks UDP socket creation; the egress proxy is TCP-only. If a future harness needs UDP (e.g., QUIC), it's a v1.x extension.
- **Inbound connections to the sandbox.** Sandboxes do not listen for external connections in v1.0. Harnesses that want to expose a service (e.g., Open WebUI on `localhost:8080`) do so over the bind-mounted daemon socket; the daemon can optionally forward via a host-side mechanism that's *not* in scope for v1.0.
- **TLS termination by the proxy.** The proxy does *not* terminate TLS in the default configuration. Connections are passed through via HTTP `CONNECT` (proxy semantics), preserving end-to-end encryption. An optional MITM mode is sketched but defaults to off. This is critical for credential safety: the proxy never sees Authorization headers or request bodies in the default config.
- **Bandwidth-based billing or quotas.** Bandwidth is recorded for audit but no quota enforcement in v1.0. Could be added in v2.0 if needed.
- **Per-process granularity within a sandbox.** All processes in a sandbox share the same egress policy. A harness that wants different policies for different sub-tools must use multiple sandboxes.
- **DNS-over-HTTPS or DNS-over-TLS specifically.** The daemon's DNS resolution path uses the host's resolver by default. DoH/DoT is not configured by default but isn't precluded.
- **`NetworkingMode::Host` deprecation.** The existing `Host` mode stays as a development-only escape hatch; v1.0 harness recipes do not use it. *As-built note, 2026-12-24 (#1071): a create that asks for `Host` is now refused on every platform and tier (ruling rr-operator-host-network-1).*

## Background

### Why this is its own phase

The harness-recipes work (phase-4) needs a way to declare and enforce egress. Inlining that into phase-4 would have meant:
- A single PRD covering both recipe data model and network policy mechanism.
- The recipe schema being designed without the network model fully specified.
- The seccomp profile changes happening as a side-effect of recipe work, complicating the security review.

Splitting them means phase-3 can be researched and shipped independently, with the network model fully designed before phase-4 commits to its recipe schema. The cost is one extra phase boundary and the dependency arrow from phase-4 → phase-3. The benefit is clean separability and a much easier security-review story for both.

### Why daemon-mediated egress, not direct kernel-level filtering

Three options were considered:

**Option A — Direct kernel-level filtering (iptables/nftables only).** Configure the sandbox's network namespace with strict egress rules; rely on the kernel to enforce. Simplest implementation. Rejected because:
- No audit attribution. The daemon doesn't see the connection; the kernel does. Recording "sandbox 12345 contacted 192.0.2.10:443" would require kernel-side logging (eBPF), which is complex and limited.
- No capability re-check. The kernel rules are static after sandbox-create. If a capability is revoked mid-flight, the kernel doesn't know.
- DNS resolution is hard to filter cleanly. Allow-listing by IP doesn't work for CDN-fronted services; allow-listing by hostname requires inspecting DNS responses, which is doable but invasive.

**Option B — Daemon-mediated egress proxy.** Sandbox traffic flows to a daemon-side proxy via UDS (Linux) or vsock (macOS). Proxy enforces policy, audits, and forwards. Selected.
- Audit attribution is structural.
- Capability re-checks happen per-connection.
- DNS resolution is handled by the daemon, which can apply allow-list semantics cleanly.
- The proxy reuses the existing daemon-socket bind-mount pattern.

**Option C — eBPF-based filtering + audit.** Use eBPF to filter and log at the kernel level. Rejected for v1.0 because:
- eBPF tooling is Linux-only; macOS would need a different mechanism anyway.
- eBPF in `proxenos-sandbox` would significantly expand the security-sensitive surface (eBPF is one of the categories the existing seccomp profile *blocks*).
- Maintenance burden is high; eBPF programs are sensitive to kernel version.

Option B is the right v1.0 choice. eBPF (Option C) remains an option for v2.0 if scale demands or if a future use case wants kernel-level enforcement *in addition to* daemon-mediated enforcement.

### Why CONNECT-style proxying, not TLS termination

The default proxy mode is **HTTP `CONNECT` for HTTPS traffic** (and direct passthrough for HTTP, though HTTP is discouraged in v1.0 — see below). This preserves end-to-end TLS encryption: the proxy sees the destination hostname and port (from the `CONNECT` request line) but never sees the request body, Authorization headers, or response content.

This is critical because:

- **Credentials brokered by the daemon flow through Authorization headers.** A GitHub token attached by `Broker::use_handle_from_sandbox` ends up in a `Authorization: Bearer ghs_XXX` header. If the proxy terminated TLS and re-encrypted, the proxy code would see the token in cleartext, expanding the credential-exposure surface significantly.
- **Recipe authors expect end-to-end TLS.** Documenting "the proxy MITMs your TLS connections" would surprise recipe authors and break harnesses that pin certificates (e.g., harnesses that use mTLS).
- **Audit attribution doesn't require TLS termination.** The destination hostname (from `CONNECT`) and the connection size (from byte counters on the proxy's socket) are sufficient for the v1.0 audit model.

An *optional* MITM mode is sketched in §"Optional MITM mode" below but defaults to off. It exists for users who explicitly want deeper audit of harness traffic and accept the credential-exposure tradeoff.

### Why HTTPS only, not HTTP

The v1.0 default rejects plain HTTP for two reasons:
- Modern egress destinations are HTTPS-only in practice; allowing HTTP serves edge cases that aren't worth the complexity.
- HTTP-on-the-wire means the proxy would *see* the request body and headers, expanding the credential-exposure surface even without MITM.

Recipes can declare `allow_http: true` in their network policy as an explicit opt-in, but the default is HTTPS-only. v1.0's first-class recipes (Claude Code, OpenCode, Open WebUI) do not need plain HTTP.

### Existing infrastructure this phase builds on

- **`SandboxSpec.networking_mode`** — currently `DaemonOnly` | `Host`. This phase adds `DnsAllowList(NetworkPolicy)`.
- **`proxenos-capabilities`** — capability engine. This phase adds the `NetworkPolicy` grant variant.
- **`proxenos-sandbox/backend/native_linux.rs`** — libcontainer-backed Linux backend with existing network namespace setup. This phase extends the namespace setup with proxy reachability + iptables/nftables rules.
- **`proxenos-sandbox/backend/native_macos_vm.rs`** — AVF backend with existing vsock control channel. This phase adds a vsock-based egress channel separate from the control channel.
- **`proto/sandbox_control.proto`** — frame definitions for the daemon↔sandbox control channel. This phase reserves new tags for network-policy-related frames (audit events from sandbox; not strictly required since the daemon-side proxy generates audit entries directly, but useful for observability).
- **`proxenos-audit`** — hash-chained audit log. This phase adds three new audit kinds.

## Architecture

### Data model

**(as shipped, 3.1)** — the types live in
`crates/proxenos-capabilities/src/policy.rs`, NOT in
`proxenos-sandbox`. The dep arrow is `proxenos-sandbox →
proxenos-capabilities`; placing the types in sandbox and
re-exporting from capabilities would have cycled. Capabilities is
also the natural home for the `Attenuable` impl, which sits next to
its sibling impls. `proxenos-sandbox` re-exports
[`NetworkPolicy`, `AllowedDestination`, `Protocol`,
`DnsHostPattern`] for ergonomics so callers constructing
`NetworkingMode::DnsAllowList(...)` don't need a second `use`.

`host_pattern` is the typed enum `DnsHostPattern` rather than a
`String` — apex-exclusion is enforced at construction. The existing
`proxenos_capabilities::HostPattern::SuffixMatch` (used by Phase 5's
`HttpRequest` grant) uses `ends_with` semantics that include the
apex (`"github.com".ends_with("github.com")` → true); the DNS rule
from PRD lines 140-143 explicitly excludes it. Parallel types
because of parallel semantics; unifying them would conflate
apex-inclusive and apex-exclusive matching.

```rust
// In crates/proxenos-capabilities/src/policy.rs
// (re-exported from proxenos-sandbox::{NetworkPolicy, ...} for
// callers constructing NetworkingMode::DnsAllowList).

/// Network policy declared by a sandbox or harness recipe.
/// Carried inside NetworkingMode::DnsAllowList.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPolicy {
    /// Allowed egress destinations. **Constructor rejects empty**
    /// — a "block everything" policy is `NetworkingMode::None`,
    /// and keeping the lattice bottom out of the type avoids
    /// subsumption-rule ambiguity.
    pub allowed_destinations: Vec<AllowedDestination>,

    /// Allow plain HTTP (not just HTTPS). Default false.
    pub allow_http: bool,

    /// Enable optional MITM mode for deeper audit. Default false.
    /// MUST NOT be true when the harness uses brokered credentials,
    /// because MITM would expose them to the proxy.
    pub mitm_enabled: bool,

    /// Bytes-per-second egress cap. None = no cap. v1.0 enforces
    /// this as a soft limit (per-connection) with audit-only on
    /// breach.
    ///
    /// **Constructor rejects `Some(0)`** — proto3 encodes
    /// `uint64 = 0` as the wire-default for "unset", so allowing
    /// `Some(0)` (meaning "block all bandwidth") would collide with
    /// `None` (meaning "no cap") through the proto round-trip.
    /// Canonical "no cap" is `None`.
    pub bandwidth_cap_bps: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedDestination {
    /// Hostname matcher. Typed enum, not a `String` — see
    /// `DnsHostPattern` below for the apex-exclusion rule and the
    /// normalization performed at construction.
    pub host_pattern: DnsHostPattern,

    /// Allowed destination ports. Empty = default port for scheme
    /// (443 for HTTPS, 22 for SSH; 80 for HTTP if allow_http is
    /// true). Non-empty must be explicit list; no port ranges in
    /// v1.0. **Constructor rejects port `0`.**
    pub ports: Vec<u16>,

    /// Protocols this destination supports. v1.0: Https | Http |
    /// Ssh | Tcp. Tcp is a generic fallback for non-HTTP TCP
    /// services (e.g., git over ssh+tcp); proxy passes through
    /// unchanged. **Constructor rejects empty.**
    pub protocols: Vec<Protocol>,

    /// **(as built, 2026-10-29, future/0158)** The opt-in to a PRIVATE
    /// resolved address (RFC 1918, CGNAT, unique-local) for this
    /// destination. `false` from the constructor; proto field 5,
    /// `optional`, absent = false. A child carries it only when its
    /// subsuming parent does.
    pub allow_private_addresses: bool,
}

/// **(as shipped, 3.1)** A hostname-pattern, normalized at
/// construction.
///
/// Construction (`DnsHostPattern::parse`) normalizes case (DNS is
/// case-insensitive per RFC 4343) and strips the FQDN trailing dot,
/// so `"API.GitHub.COM"` and `"api.github.com."` construct equal
/// patterns. Rejects empty strings, double dots, leading `.`, and
/// any character outside `[a-z0-9.-]` after normalization (plus
/// the `*.` leading marker).
///
/// **(as built, 2026-10-29, future/0112)** `matches` holds the
/// connection target to the same body grammar after the same
/// normalization: a host with an empty label, a leading or trailing
/// dot, or a character outside `[a-z0-9.-]` matches nothing, so
/// `.github.com` and `x..github.com` are not under `*.github.com`.
///
/// Subsumption rules (also in `Attenuable for CapabilityGrant`):
/// - `Exact(a) ≤ Exact(b)` iff `a == b`.
/// - `Exact(a) ≤ SubdomainGlob(b)` iff `a` is a proper subdomain
///   of `b` (i.e. `a.ends_with(format!(".{b}"))`).
/// - `SubdomainGlob(a) ≤ SubdomainGlob(b)` iff `a == b` or `a` is
///   a proper subdomain of `b`.
/// - `SubdomainGlob ≤ Exact` is never true (glob matches
///   infinitely many hosts; exact matches one).
///
/// Why this type isn't a variant of the existing
/// `proxenos_capabilities::HostPattern`: that enum's `SuffixMatch`
/// uses `ends_with` semantics that include the apex
/// (`"github.com".ends_with("github.com")` → true), which is the
/// opposite of the DNS rule here. Different scope semantics →
/// different types.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DnsHostPattern {
    /// A fully-qualified hostname, e.g. `api.github.com`.
    Exact(String),
    /// A bare suffix domain matching any subdomain but NOT the
    /// apex itself. `SubdomainGlob("github.com")` matches
    /// `api.github.com` but NOT `github.com`. Declare both forms
    /// if both are needed.
    SubdomainGlob(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Protocol {
    Https,
    Http,
    Ssh,
    Tcp,  // generic TCP passthrough; used for ssh tunnels and similar
}

/// Updated NetworkingMode variant. Definition lives in
/// `proxenos-sandbox::spec` (unchanged crate); the carried
/// `NetworkPolicy` is re-exported from `proxenos-capabilities`.
///
/// `Copy` was dropped at 3.1 (forced by the `Vec` payload on
/// `NetworkPolicy`). The pre-shipped variants (`None`,
/// `DaemonOnly`, `Host`) are unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NetworkingMode {
    /// No ambient network — the `None` variant predates this PRD
    /// and is preserved as-shipped.
    None,
    /// No ambient network. Daemon socket is the only egress path.
    /// Existing behavior.
    DaemonOnly,

    /// Full host network. Development/debugging only. Existing behavior.
    Host,

    /// Mediated egress to declared destinations via daemon-side
    /// proxy. **(as shipped, 3.1)** in v1.0/phase-3.
    DnsAllowList(NetworkPolicy),
}
```

### Capability grant

```rust
// In proxenos-capabilities/src/grant.rs - extends existing CapabilityGrant enum

pub enum CapabilityGrant {
    // ... existing variants ...

    /// Authority to launch a sandbox with the given network policy.
    /// Checked at sandbox-create time; the resulting sandbox's policy
    /// must be at-most-as-permissive-as this grant.
    NetworkPolicy(NetworkPolicy),
}
```

Attenuation rule (proptest-verified per the existing Phase 2 invariants):

```
NetworkPolicy(parent) at-most-as-permissive-as NetworkPolicy(child)
  iff for every dest in child.allowed_destinations,
      there exists a dest' in parent.allowed_destinations such that
      dest is at-most-as-permissive-as dest'
  AND parent.allow_http implies child.allow_http does not need to be true
      (children can opt out of HTTP even if parent allows it)
  AND similarly for mitm_enabled
  AND parent.bandwidth_cap_bps either None or >= child.bandwidth_cap_bps
```

Per-destination attenuation:

```
AllowedDestination(child) at-most-as-permissive-as AllowedDestination(parent)
  iff parent.host_pattern matches every hostname that child.host_pattern matches
  AND for every proto in child.protocols:
        effective_ports(child, proto) subset effective_ports(parent, proto),
        where effective_ports(d, proto) = d.ports if non-empty,
                                         else {default_port(proto)},
        and a proto the parent does not declare contributes the empty set
```

The port comparison runs **per protocol**, over each side's *effective*
port set — an empty `ports` list is the protocol's scheme default
(443/80/22; `Tcp` has none, so it resolves to the empty set) on **both**
sides, exactly as `AllowedDestination::admits` reads it at enforcement
time. That makes the lattice agree with the function the egress proxy
actually runs. The expansion must not be a union across the destination's
protocols: a child `{ports: [22], protocols: [Https]}` under a parent
`{ports: [], protocols: [Https, Ssh]}` is a **widening** and is refused,
because the parent's `admits` resolves `Https` to 443 alone. The
protocol-subset rule falls out of the same comparison, which is why it is
no longer a separate clause.

This lets a parent capability "all of github.com over HTTPS" attenuate to a child "api.github.com over HTTPS on port 443 only", which is the structural pattern we want for hierarchical orchestration.

> **Errata (repo-correctness hardening, M4).** As originally written this
> block had `parent` and `child` transposed in its header, and its port
> clause read `parent.ports is empty OR parent.ports superset
> child.ports` — an empty parent list meaning "every port", which
> contradicted this same document's `ports` field comment above, the
> `AllowedDestination::admits` implementation, `architecture/network-policy.md`
> and the app's own DTO and UI. `is_subset_of` implemented the dissenting
> reading, so a child could be judged `≤` a parent while admitting ports
> the parent's proxy refuses. Ruled in favour of the `admits` reading and
> corrected above; `docs/future/0060` carries the full history.

### IPC additions

Two new RPCs at the management surface:

```protobuf
message ClientFrame {
  oneof body {
    // ... existing ...
    GetNetworkPolicyForRecipeRequest get_network_policy_for_recipe = 60;
    ListRecentNetworkEventsRequest list_recent_network_events = 61;
  }
}

message GetNetworkPolicyForRecipeRequest {
  string recipe_id = 1;
}
message GetNetworkPolicyForRecipeResponse {
  NetworkPolicyProto policy = 1;
}

message ListRecentNetworkEventsRequest {
  string sandbox_id = 1;  // empty = all sandboxes; capability-checked
  uint32 limit = 2;
  string after_event_id = 3;  // pagination cursor
}
message ListRecentNetworkEventsResponse {
  repeated NetworkEvent events = 1;
}

message NetworkEvent {
  string event_id = 1;
  string sandbox_id = 2;
  string recipe_id = 3;
  string destination_host = 4;
  uint32 destination_port = 5;
  string protocol = 6;
  string decision = 7;  // "allowed" | "denied"
  string reason = 8;    // empty if allowed; typed reason string if denied
  uint64 bytes_uploaded = 9;
  uint64 bytes_downloaded = 10;
  string started_at = 11;
  string ended_at = 12;
}

// NetworkPolicyProto mirrors NetworkPolicy. Append-only fields.
// **(as shipped, 3.1)** Lives in proto/capabilities.proto as the
// single source of truth, imported by sandbox.proto and ipc.proto.
// Reserves tags 5-9 for future burst params / MITM options /
// per-direction caps — proto tag stability is forever, so
// reserving up front is free and costs us nothing now.
message NetworkPolicyProto {
  repeated AllowedDestinationProto allowed_destinations = 1;
  bool allow_http = 2;
  bool mitm_enabled = 3;
  uint64 bandwidth_cap_bps = 4;  // 0 = no cap (Rust None); Some(0) rejected at construction
  reserved 5 to 9;  // **(as shipped, 3.1)** future: burst params, MITM options, per-direction caps
}

// **(as shipped, 3.1)** Host pattern is a oneof (Exact |
// SubdomainGlob), not a plain string — apex-exclusion needs to be
// representable on the wire. Protocols are an enum (proto-level),
// not strings.
message AllowedDestinationProto {
  oneof host_pattern {
    string exact = 1;
    string subdomain_glob = 2;
  }
  repeated uint32 ports = 3;
  repeated ProtocolProto protocols = 4;
}

enum ProtocolProto {
  PROTOCOL_UNSPECIFIED = 0;  // proto3 default; rejected on decode
  PROTOCOL_HTTPS = 1;
  PROTOCOL_HTTP = 2;
  PROTOCOL_SSH = 3;
  PROTOCOL_TCP = 4;
}
```

#### Wire encoding for the policy sidecar **(as shipped, 3.1)**

The original draft was silent on how `DnsAllowList(NetworkPolicy)`
travels through `SandboxSpecProto`. 3.1 locked in:

- `NetworkingModeProto` stays an `enum` (not promoted to a
  `oneof`-bearing message); the existing tags 1-3 (`NONE`,
  `DAEMON_ONLY`, `HOST`) are preserved as-shipped.
- `NETWORKING_MODE_DNS_ALLOW_LIST = 4` is added to the enum.
- The policy itself rides as a sidecar field
  `SandboxSpecProto.policy = 10` (the
  `capabilities.NetworkPolicyProto` message defined above). Tags
  6-9 were already taken by `wasm_module_id`, `wasi_features`,
  `label`, `name_hint`; 10 is the next free slot.
- The decoder rejects mismatched pairs:
  `(NETWORKING_MODE_DNS_ALLOW_LIST, policy=None)` and
  `(non-DNS, policy=Some(_))` are both malformed and surface as
  typed codec errors.

The "promote `NetworkingModeProto` to a message-with-oneof" path
was considered and rejected — it's cleaner type-theoretically but
breaks every existing wire user for a benefit the sidecar form
already delivers (typed (mode, policy) pairing with
decoder-enforced consistency).

Plus the existing `SandboxCreateRequest` (from foundation/phase-4.8, which lands as part of foundation close-out) accepts the new `DnsAllowList(NetworkPolicy)` variant via its `NetworkingModeProto` field.

### Audit kinds

Four new kinds **(as shipped, 3.1 — the "optional fourth kind" landed in 3.1 with the other three)**:

| Kind | Trigger | Payload |
|---|---|---|
| `network.connection_attempted` | Sandbox initiates a connection to the proxy | sandbox_id, recipe_id, destination_host, destination_port, protocol |
| `network.connection_allowed` | Proxy verifies policy + capability, accepts connection | event_id (correlates with attempt), policy_capability_id |
| `network.connection_denied` | Proxy verifies policy + capability, rejects | event_id, denial_reason ("destination_not_in_policy" \| "capability_revoked" \| "protocol_not_allowed" \| "policy_disagrees_with_capability" \| "bandwidth_exceeded" \| ...) |

Reason strings are append-only (per the CLAUDE.md invariant). The canonical set lives in `proxenos_audit::NETWORK_DENIAL_REASONS` and is exercised by the smoke test `network_denial_reason_strings_round_trip`.

| `network.connection_closed` | Connection terminates | event_id, bytes_uploaded, bytes_downloaded, duration_ms |

### Linux backend changes

> **Superseded (as-built, 3.4/3.6).** The veth + nftables + daemon-side-resolver design in
> this section was **not** built. The 3.4 Linux backend runs the sandbox in an empty network
> namespace whose only off-box path is the in-guest `HTTPS_PROXY` relay → the per-sandbox
> daemon egress proxy (no veth, no nftables, no resolver). The narrative below is retained
> for history; see the phase Status, milestone 3.6, and `invariants.md`.

#### Network namespace setup

Each sandbox gets its own network namespace with:

- A `veth` pair: one end (`vsol-<sandbox-id>`) in the host namespace, the other (`eth0`) in the sandbox namespace.
- The sandbox-side veth gets an IP in a daemon-reserved range (e.g., `10.42.<sandbox-counter-high>.<sandbox-counter-low>/30`).
- The host-side veth has the proxy listener reachable at a deterministic IP (e.g., `10.42.<sandbox-counter-high>.<sandbox-counter-low + 1>`).
- iptables (or nftables; see §"iptables vs nftables") rules in the sandbox namespace:
  - DNAT all outbound TCP traffic (ports 80, 443, 22, anything in the proxy-bound port list) to the proxy's IP:port.
  - DROP all other outbound TCP.
  - DROP all UDP (except DNS to the daemon-side resolver — see §"DNS path").
  - DROP all other protocols.

The DNAT-everything-to-proxy pattern means harness code can do `https://api.github.com/...` normally; the kernel transparently redirects to the proxy; the proxy reads the `Host:` header (or, for HTTPS, the `CONNECT` request line) to determine the intended destination; checks policy; forwards.

#### iptables vs nftables

Both work; nftables is the modern choice on current Debian/Ubuntu. The decision rests on:

- **libcontainer/youki's existing network setup.** Does it use iptables or nftables? Use the same to avoid mixing rule systems on the same namespace.
- **Distribution support.** Debian 12 (the macOS guest's base) defaults to nftables but ships iptables-nft compatibility shim. Ubuntu 24.04 same. Modern Linux distros are nft-native.

**Recommended: nftables.** Investigate libcontainer's network setup during implementation to confirm compatibility.

#### DNS path

> **Superseded (as-built, 3.6).** No DNS resolver ships in v1.0. DNS is closed by the
> empty-netns no-route posture and allow-listing is enforced at the proxy by hostname; a
> transparent-proxy resolver + `network.dns_query` are reserved for v1.x. See milestone 3.6.

Harness DNS queries are tricky. Three options:

**Option A — DNS allow-list lookups via daemon-side resolver.** Sandbox `/etc/resolv.conf` points at the daemon's resolver (which lives on the same veth as the proxy). The daemon's resolver consults the policy's `host_pattern` list; if the queried hostname matches a pattern, the resolver does the actual lookup (via the host's resolver or DoH/DoT) and returns the answer; if not, NXDOMAIN. **Selected for v1.0.** Aligns with the daemon-mediated principle; gives audit on DNS queries too.

**Option B — Skip DNS allow-listing; let any DNS query succeed.** Hostnames are checked at proxy-time, not at DNS-time. Simpler but less defense in depth — a leaked credential could be exfiltrated via DNS even though the proxy would block the actual connection. Rejected.

**Option C — DNS via the daemon socket as a special-cased query.** No `/etc/resolv.conf` mechanism; harness code makes DNS queries through a custom resolver that talks to the daemon. Rejected because it requires harness-side changes; not transparent.

The daemon's resolver implementation is straightforward (a UDP listener on the host-side veth that proxies to the host's resolver for allowed names, NXDOMAIN otherwise), but it's the one place this phase touches UDP. The seccomp profile permits UDP sockets but only with `sendto`/`recvfrom` to/from the daemon's resolver IP — enforced by socket-creation interception (the syscall allow-list lets `socket(AF_INET, SOCK_DGRAM, ...)` through; the rule that restricts the destination is at the iptables layer).

#### iptables rules outline (nftables equivalent applies)

```
# In sandbox namespace, applied at sandbox-create time

# DNAT outbound HTTPS, HTTP (if allowed), SSH to proxy
nft add rule ip nat OUTPUT tcp dport 443 dnat to 10.42.x.y:<proxy_https_port>
nft add rule ip nat OUTPUT tcp dport 80 dnat to 10.42.x.y:<proxy_http_port>  # if allow_http
nft add rule ip nat OUTPUT tcp dport 22 dnat to 10.42.x.y:<proxy_ssh_port>

# Custom-port DNAT for non-standard destinations the policy allows
# (e.g., a destination on port 8443):
#   nft add rule ip nat OUTPUT tcp dport 8443 ip daddr <ip> dnat to ...

# Drop all other outbound TCP
nft add rule ip filter OUTPUT tcp drop

# Allow DNS to daemon resolver only
nft add rule ip filter OUTPUT udp dport 53 ip daddr 10.42.x.z accept
nft add rule ip filter OUTPUT udp drop

# Drop everything else (already default-deny in filter)
```

The destination-IP-aware DNAT for non-standard ports requires the daemon to pre-resolve the policy's destinations and configure rules with IPs (because DNAT happens at packet time, before DNS resolution by the harness). For glob-pattern hostnames (`*.github.com`), the DNAT can't be IP-specific; in that case all traffic to the specified port goes to the proxy regardless of IP, and the proxy itself decides whether to allow based on the `Host:` header or SNI.

### macOS AVF backend changes

The macOS path doesn't have a libcontainer-equivalent network setup; AVF guests have a NAT-style network by default but no fine-grained filtering. Two approaches:

**Approach 1 — Configure the guest with no host networking, only vsock.** The guest's `eth0` is brought down (or never configured). All egress goes via a vsock-based proxy that the guest reaches at a known vsock port (e.g., 52001, separate from the existing control channel at 52000). The harness's HTTP/HTTPS client points at `http://daemon.local:<proxy_port>` (or similar) as the proxy URL, where `daemon.local` resolves via the guest's `/etc/hosts` to a loopback address, and a guest-side shim translates loopback traffic to vsock frames the daemon-side proxy reads.

**Approach 2 — Configure the guest with normal NAT, then enforce egress filtering inside the guest with iptables/nftables.** Same as Linux backend but inside the guest. Tradeoff: relies on the guest's kernel being trusted; if a harness compromises the guest kernel, it bypasses filtering. Lower complexity than Approach 1.

**Recommendation: Approach 1.** Aligns with the existing "daemon socket is the only path back to the host" commitment ([Amendment 06](../../architecture/amendments/06-platform-with-sandboxed-harnesses.md)). The guest kernel is not treated as a trust boundary; the daemon is.

The vsock proxy listener is a per-VM `VZVirtioSocketListener` on port 52001 (separate from control channel's 52000). On accept, the daemon-side proxy reads HTTP `CONNECT` framing (for HTTPS) or HTTP request framing (for HTTP if allowed) from the connection, applies policy checks, forwards.

Performance consideration: vsock has lower throughput than veth-based loopback. Expect 10-20% throughput reduction for high-bandwidth harness traffic on macOS. For typical harness usage (API calls, occasional binary downloads), this is invisible. For sustained high-throughput workloads (rare in harness use), it's noticeable.

### Daemon-side proxy architecture

```
                                ┌──────────────────────────┐
                                │       proxenos-daemon     │
                                │                          │
   ┌─────────────┐     UDS      │   ┌──────────────────┐    │     TCP/TLS    ┌─────────────┐
   │  Linux      │◄────────────►│   │  Egress Proxy    │◄───┼───────────────►│ destination │
   │  sandbox    │ /run/proxenos│   │                  │    │                │ (e.g. api.  │
   │             │   /egress    │   │  - policy check  │    │                │  github.com)│
   └─────────────┘              │   │  - cap re-check  │    │                └─────────────┘
                                │   │  - audit emit    │    │
   ┌─────────────┐     vsock    │   │  - byte counter  │    │
   │  macOS AVF  │◄────────────►│   │                  │    │
   │  sandbox    │   port 52001 │   └──────────────────┘    │
   └─────────────┘              │                          │
                                └──────────────────────────┘
```

Proxy implementation:

- A new module `proxenos-sandbox/src/egress.rs` or a new crate `proxenos-egress` (boundary TBD during implementation; if it's >2000 LOC it probably wants its own crate).
- One listener per backend type (UDS for Linux, vsock for macOS AVF). Both listeners share the same accept-loop logic.
- For each accepted connection:
  1. Identify the originating sandbox (from peer credentials on UDS, or from the per-VM vsock listener identity on macOS).
  2. Read the first request line:
     - HTTPS: `CONNECT api.github.com:443 HTTP/1.1`
     - HTTP: `GET /path HTTP/1.1` + `Host: api.github.com`
     - SSH: not HTTP-protocol — see "SSH/TCP passthrough" below.
  3. Look up the sandbox's `NetworkPolicy` (loaded at sandbox-create time, held in memory per sandbox).
  4. Match the destination (host + port + protocol) against the policy's `allowed_destinations`. If no match → emit `network.connection_denied` with reason `destination_not_in_policy`, return HTTP 403 to harness, close connection.
  5. Re-verify the sandbox's `NetworkPolicy` capability via `engine.check()`. If denied → emit `network.connection_denied` with reason `capability_revoked`, close.
  6. Emit `network.connection_attempted` and `network.connection_allowed` audit entries.
  7. Open the outbound TCP connection to the actual destination.
  8. For HTTPS: send `HTTP/1.1 200 Connection established` back to the harness, then bidirectional byte-copy (with counters for audit).
  9. For HTTP: forward the request; copy the response; counters for audit.
  10. On close: emit `network.connection_closed` with byte counts.

#### SSH/TCP passthrough

> *Superseded 2026-09-07 (ADR 0037):* SSH and the other declared protocols
> ride the CONNECT path under the recipe's declared protocol; the
> port-distinguished raw passthrough (`SO_ORIGINAL_DST` / the framed vsock
> prefix) is not built and is folded into the reserved transparent-proxy
> follow-on. The runtime is no longer HTTPS-only. The sketch below is retained
> for history.

`Protocol::Ssh` and `Protocol::Tcp` destinations need raw TCP passthrough — there's no HTTP-style request line to parse for the destination. The proxy distinguishes these by the destination port (22 for SSH, anything else declared in the policy for TCP) and by the policy itself (a destination declared with `Protocol::Tcp` is passthrough-only).

For SSH/TCP, the sandbox-side connection has no application-protocol framing; the harness opens a raw TCP socket to (e.g.) `git@github.com:22`. The Linux iptables rules DNAT this to the proxy; the proxy reads no bytes initially; it knows the original destination via `getsockopt(SO_ORIGINAL_DST)` (the kernel records the pre-DNAT destination). The proxy applies policy based on that destination, opens the outbound connection, and bidirectionally byte-copies.

On macOS AVF, the vsock-based approach doesn't have `SO_ORIGINAL_DST` natively. The guest-side shim (mentioned in the AVF approach above) needs to send a framed header before raw data, telling the daemon-side proxy what the intended destination is. The framing format is a simple varint-prefixed string: `<varint-length><"host:port:protocol">` followed by raw bytes. Documented in `proto/sandbox_egress.proto` (new in this phase).

### Optional MITM mode

> **Deferred to v1.x (reconciled 2026-06-05).** The engine sketched below is **not built**
> in v1.0 — see milestone 3.9 and the spec-in-waiting
> [`docs/future/0013-mitm-deep-audit-mode.md`](../../future/0013-mitm-deep-audit-mode.md). v1.0
> ships CONNECT-passthrough only and **refuses** `mitm_enabled = true` at sandbox-create (the
> wire field stays reserved). The sketch is retained for the v1.x implementor.

For users who want deeper audit of harness traffic (e.g., security teams reviewing harness behavior), `NetworkPolicy.mitm_enabled = true` switches the proxy from CONNECT-style to TLS-terminating.

When enabled:
- The proxy generates a CA certificate at first use (stored in the daemon's state dir, used for all subsequent MITM operations).
- The CA cert is injected into the sandbox at create time (mounted at `/etc/ssl/certs/proxenos-mitm-ca.crt` and added to the trust store).
- The proxy terminates TLS using a per-host generated certificate signed by the CA.
- Decrypted HTTP requests/responses are inspected, audited (with bodies *not* recorded by default; opt-in for body recording is a separate flag), and re-encrypted to the destination.

Constraints:
- MITM mode is **incompatible with brokered credentials.** If the sandbox's spec includes any `EnvValue::Credential` entries, sandbox-create returns `SpecConflict { reason: "mitm enabled with brokered credentials" }`. The user must explicitly choose: deep audit (no brokered creds) or credential safety (no MITM).
- MITM mode is not the default. Recipes that want deep audit must opt in.

The MITM mode implementation can be substantially deferred — it's a v1.0 *or v1.x* feature depending on whether the milestone budget supports it. The default mode (CONNECT-style passthrough) is the v1.0 requirement.

### Per-connection capability re-check

Per [Amendment 05](../../architecture/amendments/05-capability-framework-as-foundation.md) Principle 16, capability checks are not cached. The proxy calls `engine.check(sandbox.network_policy_capability_id, NetworkPolicy(policy), context)` on every new connection. This catches:

- Capability revocation mid-sandbox-lifetime (e.g., user disables a harness recipe; existing sandboxes lose access to allowed destinations on the next connection attempt).
- Capability expiry (capabilities have optional `expires_at`).
- Capability attenuation mid-flight (if some future feature allows in-flight attenuation).

The check cost is one SQL query per connection. For typical harness workloads (a few connections per minute, sometimes a burst during initial setup), this is invisible. For HTTP-call-per-token harnesses (unusual), the cost could matter; for those, a future optimization is to cache the check result with a short TTL (5-10 seconds) — explicitly out of scope for v1.0.

### Bandwidth accounting

Each connection is byte-counted (upload and download). Counters are recorded in the `network.connection_closed` audit event. If `NetworkPolicy.bandwidth_cap_bps` is set and the connection exceeds it, the daemon emits an `audit-only` warning event (no enforcement in v1.0). v2.0 may add enforcement; the counter and audit are in place to make that addition cheap.

Implementation: the proxy's byte-copy loop maintains per-direction counters; on connection close (clean or error), it writes the counters to the audit event.

## Data model summary

### SQLite migration

This phase adds two columns to the existing `sandboxes` table and creates one new table for the in-flight connection state.

```sql
-- Migration 0003 — network policy   **(as shipped, 3.1)**

ALTER TABLE sandboxes
  ADD COLUMN network_policy_blob BLOB;  -- prost-encoded NetworkPolicyProto; NULL if mode != DnsAllowList

ALTER TABLE sandboxes
  ADD COLUMN network_policy_capability_id TEXT REFERENCES capabilities(id);  -- NULL if mode != DnsAllowList

-- In-flight connection tracking. Useful for the `list_recent_network_events`
-- query and for handling daemon restart (open connections are dropped;
-- reconciliation marks them as "incomplete" in the audit log).
CREATE TABLE network_connections (
  id              TEXT PRIMARY KEY NOT NULL,  -- UUID v4 = event_id
  sandbox_id      TEXT NOT NULL REFERENCES sandboxes(id) ON DELETE CASCADE,
  recipe_id       TEXT,  -- nullable; not all sandboxes are from recipes
  destination_host TEXT NOT NULL,
  destination_port INTEGER NOT NULL,
  protocol        TEXT NOT NULL,  -- 'https' | 'http' | 'ssh' | 'tcp'
  decision        TEXT NOT NULL,  -- 'allowed' | 'denied'
  reason          TEXT,           -- nullable; typed reason string if denied
  bytes_uploaded   INTEGER NOT NULL DEFAULT 0,
  bytes_downloaded INTEGER NOT NULL DEFAULT 0,
  started_at      TEXT NOT NULL,
  ended_at        TEXT             -- nullable; set on connection close
);

CREATE INDEX idx_network_connections_sandbox ON network_connections(sandbox_id);
CREATE INDEX idx_network_connections_recipe ON network_connections(recipe_id);
CREATE INDEX idx_network_connections_decision ON network_connections(decision);
CREATE INDEX idx_network_connections_started_at ON network_connections(started_at DESC);
```

The `network_connections` table is informational (useful for the `list_recent_network_events` RPC and the Mac app's audit view). Connection decisions are also in the hash-chained audit log (via the three audit kinds above); the table is for queryability without scanning the audit log.

## API surface

The new public types in `proxenos-sandbox`:

```rust
pub struct NetworkPolicy { /* as above */ }
pub struct AllowedDestination { /* as above */ }
pub enum Protocol { Https, Http, Ssh, Tcp }
pub enum NetworkingMode {
    DaemonOnly,
    Host,
    DnsAllowList(NetworkPolicy),  // NEW
}
```

The new public types in `proxenos-capabilities`:

```rust
pub enum CapabilityGrant {
    // existing variants
    NetworkPolicy(NetworkPolicy),  // NEW
}
```

The new module in `proxenos-sandbox` (or new crate `proxenos-egress`):

```rust
pub struct EgressProxy { /* impl */ }

impl EgressProxy {
    pub async fn new(
        capabilities: Arc<dyn CapabilityEngine>,
        audit: Arc<dyn AuditLog>,
        store: Arc<dyn SandboxStore>,
    ) -> Result<Self, EgressError>;

    /// Bind the Linux UDS listener.
    pub async fn bind_uds(&self, path: &Path) -> Result<(), EgressError>;

    /// Register a per-VM vsock listener for macOS AVF.
    pub async fn register_vsock_listener(
        &self,
        vm_handle: &arcbox_vz::VirtualMachine,
        port: u32,  // 52001 in v1.0
    ) -> Result<(), EgressError>;

    /// Called by the sandbox backend at sandbox-create time to
    /// register the sandbox's policy. The proxy holds it in memory
    /// for the sandbox's lifetime.
    pub fn register_sandbox_policy(
        &self,
        sandbox_id: SandboxId,
        policy: NetworkPolicy,
        capability_id: CapabilityId,
    );

    /// Called at sandbox-destroy time to clean up.
    pub fn unregister_sandbox_policy(&self, sandbox_id: SandboxId);
}
```

## Audit events

Per the audit kinds above. Each emits a prost-encoded payload defined in `proto/audit_events.proto`:

```protobuf
message NetworkConnectionAttemptedPayload {
  string sandbox_id = 1;
  string recipe_id = 2;
  string destination_host = 3;
  uint32 destination_port = 4;
  string protocol = 5;
  string event_id = 6;
}

message NetworkConnectionAllowedPayload {
  string event_id = 1;
  string policy_capability_id = 2;
}

message NetworkConnectionDeniedPayload {
  string event_id = 1;
  string denial_reason = 2;  // append-only enum string
}

message NetworkConnectionClosedPayload {
  string event_id = 1;
  uint64 bytes_uploaded = 2;
  uint64 bytes_downloaded = 3;
  uint64 duration_ms = 4;
  bool clean_close = 5;
}
```

Reason strings for `network.connection_denied` (append-only):
- `destination_not_in_policy`
- `protocol_not_allowed`
- `capability_revoked`
- `capability_expired`
- `policy_disagrees_with_capability`
- `mitm_with_brokered_credentials`
- `bandwidth_exceeded` (reserved; v1.0 doesn't enforce but the reason string is reserved)
- `dns_resolution_failed`
- `destination_unreachable`
- `internal` (unexpected error)

## Implementation plan

This is a large phase; the milestone breakdown matters. Estimated total: 3-5 weeks for one engineer working full-time.

> **Milestone notation.** Milestones are dotted `3.1`–`3.10` (`phase.milestone`; qualified `v1.0/3.x` cross-doc). Early commit messages used the original `M.x`/`N.x` labels for these same milestones (`M.1`/`N.1`→`3.1`, `N.3`→`3.3`, `N.4`→`3.4`); the commit history is not rewritten.

### Milestone 3.1 — Data model + types (3-4 days) — **SHIPPED 2026-05-21 in commit `2e8a14e`**

Goal: land all the type definitions before any runtime code.

> **As shipped.** The eight inline "**(as shipped, 3.1)**" markers in
> this document point at the deliberate deviations the 3.1 commit
> locked in. The audit-kind count is 4 (not 3 — the "optional fourth"
> `network.connection_closed` landed alongside the other three).
> Acceptance gate (fmt + clippy + test + doc) is green at HEAD; total
> registered audit kinds rose from 25 to 29.

- **(as shipped)** Define `NetworkPolicy`, `AllowedDestination`, `Protocol`, and `DnsHostPattern` in `crates/proxenos-capabilities/src/policy.rs` (not `proxenos-sandbox` — see deviation note in §"Data model"). Re-export from `proxenos-sandbox::*` for callers constructing `NetworkingMode::DnsAllowList`.
- Extend `NetworkingMode` with `DnsAllowList(NetworkPolicy)` (mark `#[non_exhaustive]` if not already).
- Extend `CapabilityGrant` in `proxenos-capabilities` with `NetworkPolicy(NetworkPolicy)`.
- Implement the `Attenuable` impl for `NetworkPolicy` and `AllowedDestination`.
- Add proptest cases for the lattice (per existing Phase 2 invariants: reflexivity, transitivity, antisymmetry within the variant; never comparable across variants).
- Add table-driven unit tests covering host-pattern matching (apex vs subdomain, glob semantics).
- Migration `0003_network_policy.sql` **(as shipped, 3.1)** — adds `sandboxes.network_policy_blob`, `sandboxes.network_policy_capability_id`, creates `network_connections` table. (The original draft said "0005"; that referenced pre-3.7a-squash migration numbering. Latest on disk at 3.1 ship time was `0002_sandboxes_and_wasm_modules.sql`.)
- Update `proto/audit_events.proto` with the four new payloads.
- Update `proto/capabilities.proto` if needed (the `CapabilityGrant` oneof needs a new tag).
- Update `proto/ipc.proto` with the new RPC types.
- Acceptance gate: build, test, clippy, doc all green.

### Milestone 3.2 — Architectural decisions (1-2 days; use max reasoning) — **SHIPPED 2026-05-21**

> See [`phase-3-design-notes.md`](phase-3-design-notes.md) for the locked decisions. The five outcomes (crate boundary = module in `proxenos-sandbox`; nftables shell-out; daemon-side DNS resolver with no seccomp delta; macOS shim folded into the entrypoint with HTTPS/HTTP only — SSH and raw-TCP deferred to v1.x; MITM mode deferred to v1.x) are normative for 3.3-3.9. **(Two were superseded by the as-built design: nftables and the daemon-side DNS resolver never shipped — the as-built egress uses an empty netns + an in-guest `HTTPS_PROXY` relay, and 3.6 reconciled the resolver away. See the Status note + milestone 3.6.)**


Goal: lock in the outbound-HTTPS architecture before writing the proxy.

This is the milestone where Claude Code should bump reasoning to max. Decisions to make:

1. **Crate boundary.** Is the proxy a new module in `proxenos-sandbox` or a new crate `proxenos-egress`? Heuristic: if the proxy exceeds ~2000 LOC, it warrants its own crate (cleaner test boundary, faster recompile, easier review). Estimate during this milestone based on the architectural sketches below.
2. **iptables vs nftables on Linux.** Check libcontainer's existing network setup; align with its choice to avoid mixing rule systems.
3. **DNS path implementation.** Confirm the daemon-side resolver approach is workable; assess complexity. Alternative: a guest-side shim that translates DNS to vsock/UDS frames. Decision affects seccomp profile and the namespace setup.
4. **macOS guest-side shim.** Approach 1 from the architecture section needs a shim that translates loopback HTTP/HTTPS traffic to vsock frames. Write a brief design for the shim — is it part of the agent entrypoint? A separate userspace daemon inside the guest? How does it advertise the proxy at `daemon.local`? Document the design in a short addendum to this PRD before implementing.
5. **MITM mode in v1.0 or deferred to v1.x?** If the budget gets tight, defer. The CONNECT-style passthrough is the v1.0 hard requirement.

Output of this milestone: a short design note (markdown, 1-2 pages) in [`docs/prds/v1.0/phase-3-design-notes.md`](phase-3-design-notes.md) capturing the decisions with brief rationale. This is the document Claude Code will reference during implementation; subsequent milestones consume it.

### Milestone 3.3 — Egress proxy implementation (5-7 days) — **SHIPPED 2026-05-29 in commit `97c7dab`**

Goal: the proxy works for HTTPS CONNECT on Linux UDS.

- Implement the proxy listener on UDS (Linux only for this milestone).
- Accept loop: identify originating sandbox (peer credentials), read first request line, parse `CONNECT host:port HTTP/1.1`.
- Policy lookup (in-memory from the per-sandbox registry).
- Capability check via `engine.check`.
- Audit emission for `network.connection_attempted` + `network.connection_allowed`/`network.connection_denied`.
- Outbound TCP connection, response 200 to harness, bidirectional byte-copy.
- Per-connection byte counters; emit `network.connection_closed` on close.
- Integration test: spin up the proxy, register a fake policy, simulate a sandbox UDS connection, verify allowed/denied flows.
- Acceptance gate: build, test, clippy, doc all green; new integration tests pass.

### Milestone 3.4 — Linux backend integration (4-5 days) — **SHIPPED 2026-05-30 in commit `a85f924` (built; unproven live — see Status: youki 0010 + as-built divergence)**

Goal: a Linux sandbox with `DnsAllowList` mode actually works end-to-end.

> **As built (diverged).** The veth + nftables + daemon-side-resolver task list below was
> **not** what shipped. The as-built 3.4 backend uses an empty network namespace + a
> per-sandbox bind-mounted egress UDS + an in-guest `HTTPS_PROXY` relay (no veth, no
> nftables, no resolver; allow-listing enforced at the proxy by hostname). See the Status
> note, milestone 3.6, and `invariants.md`.

- Extend `native_linux.rs::create` to handle `DnsAllowList(policy)`.
- Network namespace setup: create veth pair, assign IPs, bring up.
- iptables/nftables rules per the policy.
- Mount `/run/proxenos/egress.sock` into the sandbox; configure it as the proxy endpoint.
- Resolver setup: daemon-side resolver listening on the host-side veth IP; sandbox `/etc/resolv.conf` points at it.
- Sandbox-destroy: tear down the namespace, remove iptables rules.
- Integration test: create a sandbox with a real policy, exec a curl command inside, verify allowed destination succeeds and denied destination fails. Run inside the existing `tests/native_linux.rs` framework.
- Acceptance gate: all green.

### Milestone 3.5 — macOS AVF backend integration (5-7 days) — **BUILT (deny path proven live; allow path shipped in 3.7)**

Goal: macOS AVF sandbox with `DnsAllowList` mode reaches the daemon egress proxy
over vsock; the deny path is proven live.

> **As shipped.** The macOS egress is the vsock analogue of the Linux 3.4 path
> (which 3.5 follows, not the original veth/nftables sketch): a SECOND per-VM
> `VZVirtioSocketListener` on **port 52001** wired to the same transport-agnostic
> `EgressProxy` (`egress::serve` generalized over the byte stream; the host vsock fd
> is adopted via `proxenos_ipc::AsyncVsockStream`). The guest-side shim is the same
> companion `std::thread` in `proxenos-agent-entrypoint` the Linux path uses — its
> upstream branches on the discovered transport (UDS vs vsock 52001), and the
> `CAP_NET_ADMIN` drop is gated to the Linux container path so the AVF guest (real
> root in the VM) keeps its caps. The daemon injects the same `PROXENOS_EGRESS_PROXY`
> + `http(s)_proxy` env via the kernel cmdline. There is no separate "shim binary"
> and no hash-sentinel bump: the embedded guest image's `.hash` is derived from the
> archive bytes, so the rebuilt entrypoint re-unpacks automatically; the Containerfile
> gains only `curl` (the in-guest CONNECT probe). The DNS shim (`127.0.0.2:53`) was
> planned for **3.6**, which reconciled it away — no in-guest resolver ships (DNS is closed
> by the empty-netns no-route posture; proxy-aware HTTPS needs none).

- Daemon: add an `Option<Arc<EgressProxy>>` dep to `NativeMacOsVmBackend`; install a
  second per-VM `VZVirtioSocketListener` on **52001** for `DnsAllowList` sandboxes;
  route each connection to `EgressProxy::serve_vsock_connection`; register/unregister
  the policy at create/destroy (mirroring `native_linux`; the allow path was fail-closed at 3.5, resolved in 3.7).
- Entrypoint: relay upstream branches on transport (`connect_vsock(cid, 52001)` vs the
  bind-mounted UDS); `bring_up_loopback` runs on both backends; the cap-drop is
  **UDS-only** (the AVF guest keeps its root caps — `docs/future/0011`).
- Containerfile: add `curl` for the in-guest CONNECT probe (`ca-certificates` waits on
  the 3.7 allow path).
- Live test (`sandbox_live_e2e_macos::live_macos_dns_allow_list_egress_denies`): same
  shape as the Linux Test H but no daemon-socket mount (vsock-only). Self-skips in CI
  (AVF needs Apple Silicon + ad-hoc signing) — the manual gate per the AVF live-test
  recipe.
- **Out of scope (deferred):** the allow-path live E2E + real `NetworkPolicy`-capability
  threading (3.7), the DNS resolver (3.6 reconciled it away — deferred to v1.x as a
  transparent proxy), and SSH/raw-TCP egress from macOS (v1.x — no `SO_ORIGINAL_DST`
  equivalent over vsock).
- Acceptance gate: all green (the macOS live test self-skips headlessly).

### Milestone 3.6 — DNS path reconciliation (as-built) — **RECONCILED (docs-only)**

Goal: reconcile the DNS-path design with the as-built egress architecture; ship no resolver.

> **As built.** The 3.4/3.5 egress did not build the veth + nftables + daemon-side
> UDP-resolver design this milestone originally specified. It runs the sandbox in an empty
> network namespace (Linux) / NIC-less AVF guest (macOS) whose **sole** off-box path is the
> in-guest `HTTPS_PROXY` relay → the per-sandbox daemon egress proxy. In that design the
> resolver has nothing to enforce: **DNS allow-listing is already enforced at the proxy, by
> hostname** (`NetworkPolicy::permits` on the `CONNECT` line), and DNS is **closed by
> construction** — a proxy-aware client never resolves in-guest, and a non-proxy-aware
> client's resolution attempts fail immediately (no route off-box, ENETUNREACH/ECONNREFUSED),
> so the DNS-exfiltration channel the NXDOMAIN resolver guarded is already closed. No
> resolv.conf plumbing is added: the empty netns fast-fails for any resolv.conf content, and
> writing it would fight the RO-rootfs invariant.

- Correct the canonical egress/DNS invariant in `docs/architecture/invariants.md` (+ the
  one-line CLAUDE.md mirror) to the as-built reality (egress is the only off-box path;
  allow-listing at the proxy; no daemon-side resolver / nftables in v1.0).
- Reconcile the stale veth/nftables/resolver references in this PRD and
  `phase-3-design-notes.md` (annotated "superseded — as-built", history retained) and fix
  the stale `egress/mod.rs` preamble comment.
- **Deferred to v1.x** (documented add-ons with a revisit trigger): a DNS-based
  **transparent proxy** (synthetic-loopback answers + an in-guest interceptor) so
  *non-proxy-aware* clients (e.g. Node `fetch`/undici) can egress; and the
  `network.dns_query` audit kind. Trigger: a first-class harness recipe (v1.0/phase-4)
  found to ignore the proxy env.
- Acceptance gate: all green (no runtime code; no new audit kind; no version bump).

### Milestone 3.7 — Capability threading + the live allow path — **SHIPPED 2026-06-05**

Goal: flip the egress allow path from fail-closed to a live tunnel by threading a real
`NetworkPolicy` capability through sandbox-create and gating it at create time.

> **As built.** The deny path was already live on both backends (3.4/3.5); the allow
> path was fail-closed only because the backend registered the `SandboxLifecycle` create
> capability with the egress proxy instead of a `NetworkPolicy` one, so the proxy's
> per-connection re-check always failed `policy_disagrees_with_capability`. 3.7 threads
> the real capability and gates it. Almost all machinery already existed — the
> `NetworkPolicy::is_subset_of` attenuation lattice (wired into `Attenuable`),
> the `NetworkPolicyGrant` variant (tag 22), `IssueCapability`, the proxy's full allow
> path (`TcpStream::connect` + `copy_bidirectional` + the four `network.*` audits), and
> migration 0003's `sandboxes.network_policy_{capability_id,blob}` columns.

- **Proto:** `SandboxCreateRequest.network_policy_capability_id` (field 4, append-only),
  REQUIRED iff the embedded spec's networking is `DnsAllowList`.
- **Create-time gate** (`handle_sandbox_create`): a second `check_supplied_capability`
  enforces requested-policy ⊆ the `NetworkPolicy` grant via the engine lattice. Empty
  cap on a `DnsAllowList` spec → `bad_request`; policy exceeds grant → `permission_denied`;
  a cap id on a non-`DnsAllowList` spec → `bad_request`.
- **Threading + persistence:** `SandboxRegistry::create` carries the validated
  `Option<CapabilityId>` to both backends, which register it with the egress proxy
  (replacing the `SandboxLifecycle` placeholder at `native_linux.rs`/`native_macos_vm.rs`)
  and persist it + the policy blob into the migration-0003 columns.
- **`NetworkPolicy` capability** is minted per-sandbox via the existing unbounded
  `IssueCapability` (like `SandboxExec`/`CredentialUse`) — **no new template**; the owner
  template set stays 6. *(Supersedes the original "Capability template additions" bullet,
  which contradicted the frozen owner-template invariant.)*
- **Tests:** the hermetic `sandbox_e2e` gains the four gate outcomes (deny over the IPC
  wire, no container); a live allow-path E2E on **both** backends
  (`live_dns_allow_list_egress_allows` + the macOS analogue) drives curl through the
  in-guest relay to a host-side echo upstream and asserts `network.connection_allowed`
  (authorized by the *issued np cap*, proving the flip) + `network.connection_closed`
  with bytes through the tunnel.
- Acceptance gate: all green (no new audit kind; no version bump).

**Deferred (resolved at v1.0/4.5).** `get_network_policy_for_recipe` (tag 60) needed the
recipe registry → **v1.0/phase-4**; **resolved at v1.0/4.5** (the handler returns a recipe's
declared `NetworkPolicy`, `RecipeManage`-gated, replacing the `bad_request` stub and stamping
`0.3.0`). `list_recent_network_events`
(tag 61) + the `proxenos-test-client` `network events` subcommand **shipped in
v1.0/3.8** — the proxy now writes the `network_connections` table the handler pages over
(owner-scoped, no capability gate, consistent with `SandboxList`). The `network policy
show <recipe-id>` subcommand still follows the recipe registry → **v1.0/phase-4**.

### Milestone 3.8 — End-to-end test + dogfooding (3-5 days)

Goal: confidence that the system works for the next phase's recipes.

**Observability — SHIPPED 2026-06-05.** The deterministic core landed:

- The egress proxy now **writes the `network_connections` table** (migration 0003,
  previously unused) over each connection's lifecycle: an INSERT at the allow/deny
  **decision** (the `decision`/`started_at` columns are `NOT NULL`, so the row is born at
  the decision, not the bare CONNECT attempt) and an UPDATE at **close** (`ended_at`,
  byte counters) for allowed connections. A denied connection is terminal at insert
  (`ended_at` stays NULL — it never opened). Writes fail closed (log-and-continue), so the
  queryable mirror can never fail a connection; the hash-chained audit log stays canonical.
- `list_recent_network_events` (tag 61) pages over the table, **owner-scoped** (a JOIN to
  `sandboxes` on `owner_user`; no capability gate, consistent with `SandboxList` —
  "you may always enumerate your own"), newest-first with a composite `(started_at DESC,
  id DESC)` cursor for `after_event_id` paging.
- `proxenos-test-client network events --sandbox <id> --limit N` exposes it.
  (`network policy show <recipe-id>` still follows the recipe registry in phase-4.)
- Tests: a hermetic capability-**revocation-between-connections** test (`egress_uds.rs`,
  runs in standard CI on both hosts) asserts the per-connection re-check denies the next
  CONNECT and that both rows (allowed+closed / terminal-denied) land; a hermetic
  dispatch-over-IPC test (`sandbox_e2e.rs`, full on Linux CI) proves the RPC pages
  pre-seeded rows and that owner-scoping holds (user A never sees user B's events); and
  the live allow/deny egress E2E on **both** backends now also asserts the
  `network_connections` mirror reflects the real sandbox's egress.
- Acceptance gate: all green (no new audit kind — stays 29; no new proto tag — 61 was
  already assigned; no version bump — appending nothing to the wire).

**Real-internet validation — SHIPPED 2026-06-05 (the manual devbox gate).** The real-egress
E2E and the guest-image change landed as two discrete per-device units, gated behind
`PROXENOS_LIVE_INTERNET_TESTS` (layered on top of the youki/AVF skips) so CI and offline
devboxes stay green:

- E2E (allow): a `DnsAllowList` sandbox with a `NetworkPolicy` for `github.com` (apex +
  `*.github.com` — the apex is what git's smart-HTTP refs/upload-pack hits, and a
  `*.github.com` glob does NOT match the bare apex, so BOTH are declared) shallow-clones a
  tiny public repo (`octocat/Hello-World`) over **verified HTTPS** (no `-k`). The test
  asserts the clone SUCCEEDS (`exit 0` + the repo's `README` present) — which only holds if
  the guest CA bundle validates github's cert through the spliced tunnel — plus the
  `network.connection_allowed`/`closed` audits and the `network_connections` mirror.
  `live_real_internet_git_clone_allows`.
- E2E (deny): same policy, a clone of a real OUT-of-policy host (`gitlab.com`) is 403'd at
  the proxy on the CONNECT host:port string (so no real gitlab traffic ever leaves the
  host); git exits non-zero and the denial is audited + mirrored.
  `live_real_internet_git_clone_denies`.
- macOS AVF: the equivalents (`live_macos_real_internet_git_clone_{allows,denies}`), gated
  to Apple Silicon; validated live on an Apple-Silicon Mac.
- The guest-image change: the macOS AVF guest image now installs **`ca-certificates` + `git`**
  (the Linux base image already shipped them — it was built for exactly this clone flow),
  closing the documented 3.7 `-k` gap so the allow path completes a real end-to-end TLS
  handshake. The Linux side needed no image work.

**Still deferred → v1.0/phase-4.** Full Claude-Code-in-sandbox dogfooding (point a real
Claude Code at the daemon-mediated endpoint and verify real work) is gated on machinery that
ships in phase-4: harness recipes, a per-harness image layer carrying Node (Node is
deliberately absent from the common slim base, Amendment 06), and the phase-2 inference
routing. The real `git clone` over verified HTTPS above is the standing dogfood of the
egress path until then; an authenticated private-repo clone via a broker-delivered PAT is an
available manual smoke (credential + egress together) but is not a committed gated test.

(The capability-revocation-mid-connection E2E from the original plan **shipped** above as
the hermetic `egress_uds.rs` test — it needs no real internet, so it stayed in the CI core.)

### Milestone 3.9 — Optional MITM mode — **RECONCILED 2026-06-05 (engine deferred → v1.x; create-time guardrail SHIPPED)**

Goal: deep-audit mode for security-conscious users — a proxy that terminates the harness's
TLS, inspects/audits the plaintext, and re-encrypts to the destination.

**Deferred to v1.x — the engine.** Building the TLS-terminating proxy now would add the
heaviest, most security-sensitive surface in the phase for an opt-in feature with no current
demand, so — per this milestone's own "defer if the budget is tight" guidance — it moves to
v1.x. The deferred pieces (CA generation + on-disk storage, per-host cert minting, TLS
termination at the splice point, CA injection + guest trust-store wiring on both backends, the
brokered-credentials conflict check, and the body-recording opt-in flag) and the rationale (a
daemon-held CA private key is a categorically new at-rest asset that can forge trust for *any*
host; the outbound leg MUST verify upstream certs or it becomes a downgrade vector; the macOS
half fights the read-only-rootfs posture `docs/future/0011` preserves; and it deliberately
erodes the credential-safety differentiator) are captured as a spec-in-waiting in
[`docs/future/0013-mitm-deep-audit-mode.md`](../../future/0013-mitm-deep-audit-mode.md), with
the revisit trigger (a concrete deep-audit requirement whose owner accepts the
no-brokered-credentials tradeoff). Deferral is **non-breaking**: the wire is already reserved —
`NetworkPolicyProto.mitm_enabled = 3` and the `mitm_with_brokered_credentials` denial reason in
`NETWORK_DENIAL_REASONS` — so the engine drops onto a clean seam.

**Shipped — the create-time guardrail.** v1.0 ships CONNECT-passthrough only, so a true
`mitm_enabled` would otherwise be **silently ignored** by the proxy: a harness that set it
expecting interception would get plaintext passthrough — a latent safety surprise. The daemon
now **refuses** it instead. A `SandboxCreate` whose `DnsAllowList` policy has
`mitm_enabled = true` is rejected at the network-policy gate with `bad_request`
("mitm_enabled is reserved for a future release and not supported in v1.0"), *before* the
backend-availability guard, so the refusal is host-independent and hermetically testable. The
reserved conflict check (MITM + brokered credentials → `SpecConflict`) is **subsumed** — the
broader rule refuses *any* MITM request, so no brokered-credential detection is wired yet; it
returns with the engine. Capability issuance/attenuation is untouched: a grant carrying
`mitm_enabled = true` stays valid but inert (any create under it is refused by this guardrail),
and the lattice direction (a non-mitm child ≤ a mitm parent) already holds.

- Code: the gate in `proxenos-kernel::dispatch::handle_sandbox_create`.
- Test: `sandbox_e2e.rs::sandbox_management_through_ipc` case (d) — hermetic on both hosts,
  runs in the standard CI gate.
- Acceptance gate: all green (no new audit kind — stays 29; no new proto tag; no new wire error
  code — `bad_request` is one of the existing 8; no version bump; no new dependencies).

### Milestone 3.10 — Documentation pass + Phase close-out — **SHIPPED 2026-06-05**

Goal: docs match implementation; nothing dangling. Markdown-only (no code change; no version
bump — stays `0.0.4`; audit kinds stay 29), mirroring foundation's 4.10 close-out.

- ✅ Per-crate README: `proxenos-sandbox`'s `egress/` entry refreshed (no separate `proxenos-egress` crate — the proxy lives in `proxenos-sandbox`).
- ✅ CLAUDE.md: added the `network.*` audit-kinds/denial-reasons append-only invariant; reframed the v1.0/phase-3 status (3.10 shipped; tag-60 → phase-4); added `network-policy` to the deep-dive pointer set. (The CONNECT-passthrough, per-connection-re-check, DNS-closed-by-construction, `Host`-is-dev-only, and MITM-deferred invariants had already landed across 3.4–3.9.)
- ✅ `docs/architecture/credentials.md`: noted the proxy's CONNECT-passthrough default (no `Authorization`-header exposure), cross-linked to the deep-dive.
- ✅ `docs/architecture/network-policy.md`: the new subsystem deep-dive (threat model, the four networking modes, as-built mediated egress, the policy type + attenuation lattice, capability gating, DNS-closed, CONNECT-passthrough/credential-safety, audit & observability, backends, deferrals).
- ✅ `docs/architecture/invariants.md`: added the `network.*` append-only rule for parity with the `sandbox.*` rule.
- ✅ `docs/prds/v1.0/README.md`: phase-3 marked substantially complete; deep-dive cross-linked.
- ✅ Acceptance gate green; doc cross-references resolve; CLAUDE.md internally consistent.

## Normative invariants (what reviewers must protect)

These land in CLAUDE.md as part of milestone 3.10:

- **The proxy never terminates TLS by default.** The CONNECT-style passthrough is the v1.0 hard requirement. Any change that adds TLS termination must come with an explicit opt-in flag and must enforce the no-brokered-credentials conflict check.
- **Per-connection capability re-check is mandatory.** No caching of capability check results in v1.0. (A future optimization with a short TTL is acceptable but requires explicit design.)
- **The four audit kinds are append-only.** `network.connection_attempted`, `network.connection_allowed`, `network.connection_denied`, `network.connection_closed`. New kinds may be added; existing kinds may not be renamed or removed.
- **Denial reason strings are append-only.** Listed above; new reasons added by extension.
- **Egress is the sole off-box path; DNS is closed by construction (v1.0 as-built, 3.6).** A `DnsAllowList` sandbox has no ambient network (empty netns / NIC-less guest, only `lo`); the only off-box path is the in-guest `HTTPS_PROXY` relay → the per-sandbox daemon egress proxy (UDS / vsock 52001). Allow-listing is enforced **at the proxy, by hostname**; there is **no daemon-side or in-guest DNS resolver and no nftables in v1.0**. Direct DNS from the sandbox cannot leave the box (no route). A DNS-based transparent proxy (for non-proxy-aware clients) and a `network.dns_query` audit kind are reserved for v1.x. Full text + revisit trigger in `docs/architecture/invariants.md`. *(Supersedes the two pre-3.6 bullets — "DNS path goes through the daemon-side resolver" / "no UDP egress except DNS to the daemon-side resolver, enforced by iptables/nftables" — which described the unbuilt veth design.)*
- **`NetworkingMode::Host` is development-only.** v1.0 harness recipes never use it. v1.0 first-class harnesses (Claude Code, OpenCode, Open WebUI) all use `DnsAllowList`. *As-built note, 2026-12-24 (#1071): `Host` is now refused at create on every platform and tier, for development too (ruling rr-operator-host-network-1). The rule is in `docs/architecture/invariants.md` §Sandboxing.*
- **MITM mode is incompatible with brokered credentials.** Enforced at sandbox-create time.

## Testing strategy

- Unit tests for the attenuation lattice (proptest at 1024 cases default).
- Unit tests for host-pattern matching.
- Unit tests for policy decoding from proto.
- Integration tests for the proxy in isolation (UDS mock-sandbox).
- Integration tests for the Linux backend with real network namespaces.
- Integration tests for the macOS AVF backend with a real VM.
- E2E tests that exercise the full create→exec→audit flow (per milestone 3.8).
- Capability re-check test: revoke mid-flight, verify next connection fails.
- Audit chain verification: confirm all network audit events appear in the hash-chained log in order.

## Acceptance criteria for the phase as a whole

1. `DnsAllowList(NetworkPolicy)` is a real variant on `NetworkingMode`.
2. The `NetworkPolicy` capability grant is in the engine; templates are seedable.
3. Sandboxes with `DnsAllowList` reach declared destinations over **HTTPS** (CONNECT passthrough) and cannot reach others. SSH/TCP raw passthrough is type-modeled in `NetworkPolicy` (the `Protocol::Ssh`/`Tcp` variants + the lattice) but not yet wired in the egress proxy — the v1.0 runtime is HTTPS-CONNECT-only; SSH/TCP egress is reserved. **(reconciled, 3.10; superseded 2026-09-07 — ADR 0037: SSH and the other declared protocols ride CONNECT under the recipe's declared protocol; the runtime is no longer HTTPS-only)**
4. Every connection generates the appropriate audit events.
5. Capability revocation takes effect on the next connection attempt.
6. Linux and macOS AVF backends both work.
7. Non-matching hostnames are rejected at the egress proxy (hostname check on the `CONNECT` line), and the sandbox has no off-box DNS route; a standalone allow-list resolver is reserved for v1.x (transparent-proxy support for non-proxy-aware clients). **(reconciled, 3.6)**
8. The IPC management surface works end-to-end: `list_recent_network_events` (tag 61) is live (shipped 3.8); `get_network_policy_for_recipe` (tag 60) **resolved at v1.0/4.5** — it needed the recipe registry phase-4 introduces; the handler returns a recipe's declared `NetworkPolicy` (`RecipeManage`-gated), which stamped `0.3.0`. **(reconciled 3.10; resolved 4.5)**
9. `proxenos-test-client` supports the new subcommands.
10. CLAUDE.md updated with normative invariants from §"Normative invariants".
11. `docs/architecture/network-policy.md` exists.
12. Standard acceptance gate (cargo fmt + clippy -D warnings + test + doc -D warnings) is green at HEAD.

## Risks and open questions

- **macOS AVF performance.** Vsock-mediated egress is slower than veth-based loopback. Acceptable for v1.0 harness workloads; might not scale to high-throughput use cases. Mitigation: measure during 3.5; if it's a real problem, document as a known limitation; eBPF-based alternative is a v2+ option.
- **Guest-side shim complexity on macOS.** The shim adds a moving part to the guest image. Mitigation: keep it minimal; ship as part of the agent entrypoint if possible; test thoroughly during 3.5.
- **iptables vs nftables compatibility with libcontainer.** Resolved during 3.2 by inspecting libcontainer's network setup. If libcontainer uses iptables and we use nftables, the systems can coexist via the compatibility shim but it's better to pick one.
- **Capability re-check performance.** One SQL query per new connection. Negligible for typical workloads; could matter for HTTP-per-token harnesses. Mitigation: a short-TTL cache as a v1.x optimization if profiling shows it.
- **DNS allow-listing with CDN-fronted hostnames.** `*.github.com` may resolve to a CDN IP that's also serving non-GitHub traffic. The proxy's policy check is hostname-based (from `CONNECT` request line or SNI), not IP-based, so this works — but it means the IP-level iptables rules can't be the sole defense. Documented; not a real issue with the current architecture.
- **MITM mode interaction with harness-pinned certificates.** Some harnesses (rare) pin specific certificates. MITM mode breaks them. Documented as a v1.x or v2.0 concern; v1.0 doesn't audit harnesses for certificate-pinning behavior.

## What this phase does NOT cover

- **Inbound connections to the sandbox.** v2.0 may add this.
- **UDP egress.** Out of scope.
- **Per-process egress within a sandbox.** All processes share the sandbox's policy.
- **Bandwidth quota enforcement.** Counters and audit only.
- **eBPF-based filtering.** Out of scope; v2.0 option.
- **Cross-machine traffic.** v2.0 mesh work.
- **MITM mode with brokered credentials.** Forbidden by design.
- **Body-content recording in non-MITM mode.** Not possible (would require TLS termination).

## Open questions deferred to implementation

- **Caching of policy lookups.** The per-sandbox `NetworkPolicy` is held in memory in the proxy. If the policy changes mid-sandbox-lifetime (does it ever?), the in-memory copy is stale. Probably the policy *doesn't* change mid-sandbox-lifetime in v1.0 — recipes are fixed at sandbox-create time — but verify during implementation.
- **Connection limits.** Should there be a max concurrent connections per sandbox? Per recipe? Currently no limit; consider adding a soft limit (default 1000) with audit on hit; defer if uncertain.
- **Proxy listener concurrency.** How many concurrent proxy connections does the v1.0 daemon support? Probably bounded by tokio's task scheduler; investigate during 3.3.
