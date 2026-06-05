# Phase-3 design notes (3.2)

> **Status:** Locked. Output of milestone 3.2 of [`phase-3-network-policy.md`](phase-3-network-policy.md), per its instruction: "a short design note (markdown, 1-2 pages) in `docs/prds/v1.0/phase-3-design-notes.md` capturing the decisions with brief rationale. This is the document Claude Code will reference during implementation; subsequent milestones consume it."
> **Date:** 2026-05-21
> **Decided after:** 3.1 commit `2e8a14e` shipped (data model + types green).

## Summary

| Decision | Outcome |
|---|---|
| 1. Crate boundary | New submodule `crates/proxenos-sandbox/src/egress/` — **not** a separate `proxenos-egress` crate. Promote later if it exceeds ~2,000 LOC. |
| 2. Firewall tooling on Linux | **nftables**, shell-out via `Command::new("nft")`. No Rust crate dep. **(SUPERSEDED — as-built shipped no nftables: an empty netns + an in-guest `HTTPS_PROXY` relay, no DNAT. See §2 + milestone 3.6.)** |
| 3. DNS path | **Daemon-side resolver.** Linux: small UDP listener on the host-side veth IP. macOS: a vsock-tunnelled DNS path through the guest-side shim. **No seccomp delta required** — the existing allow-list already permits the relevant syscalls; iptables/nftables (Linux) or the vsock-only egress posture (macOS) provides the destination restriction. **(SUPERSEDED — no resolver shipped: DNS is closed by the empty-netns no-route posture and allow-listing is enforced at the proxy by hostname. See §3 + milestone 3.6.)** |
| 4. macOS guest-side shim | **Fold into `proxenos-agent-entrypoint`** as a companion `std::thread`. v1.0 supports HTTPS (CONNECT-proxy semantics) and HTTP (when `allow_http = true`) on macOS. **SSH and raw TCP egress from macOS guests is deferred to v1.x** — Linux's `SO_ORIGINAL_DST` doesn't have a clean equivalent in the vsock-mediated path, and no first-class v1.0 harness needs SSH/raw-TCP egress from the macOS backend. |
| 5. MITM mode timing | **Defer to v1.x.** `NetworkPolicy.mitm_enabled` stays in the v1.0 wire format (already shipped at 3.1), but sandbox-create in v1.0 rejects `mitm_enabled = true` with a typed `mitm_with_brokered_credentials` reason (overloaded discriminant — see §5). |

The rest of this document is rationale.

## 1. Crate boundary: module, not crate

The PRD's heuristic: ~2,000 LOC warrants a new crate.

**Estimate of the proxy's production-code footprint** (drawn from the 3.1 PRD §"Daemon-side proxy architecture" + the runtime work blocked by 3.3-3.6):

| Component | LOC |
|---|---|
| UDS listener + accept loop (Linux) | ~100 |
| vsock listener registration per VM (macOS) | ~50 |
| Originating-sandbox identification (peer creds on UDS, per-VM identity on vsock) | ~50 |
| HTTP `CONNECT` parser, hand-rolled, no `httparse`/`hyper` | ~80 |
| HTTP plain-request parser (used only when `allow_http = true`) | ~100 |
| Per-sandbox policy registry (`Arc<RwLock<HashMap<SandboxId, RegisteredPolicy>>>`) | ~50 |
| Capability re-check wrapper (calls `engine.check`) | ~30 |
| Audit emission helpers (4 event kinds + payload encoders) | ~50 |
| Outbound TCP `connect` | ~30 |
| Bidirectional byte-copy with per-direction counters | ~80 |
| Connection-close handler (counters → `network.connection_closed`) | ~50 |
| DNS UDP resolver (Linux side; macOS side is in the entrypoint shim) | ~150 |
| Error types + telemetry hooks | ~100 |

Subtotal: **~920 LOC** of production code, plus ~500–800 LOC of integration tests = **~1,500 LOC total**.

That sits comfortably below the 2,000-LOC threshold and within the existing `proxenos-sandbox`'s scope (sandbox lifecycle + supporting infrastructure). Splitting into a new crate would pay for itself only if either (a) the proxy grows past the threshold during 3.3-3.6 implementation, or (b) MITM mode lands in v1.0 (which §5 rules out).

**Decision:** new submodule `crates/proxenos-sandbox/src/egress/` with `mod.rs` + a small handful of files (`proxy.rs`, `resolver.rs`, `connect_parser.rs`, `policy_registry.rs`). Promote to a `proxenos-egress` crate at 3.3 close **only** if the implementation comes in over the LOC budget by a meaningful margin. Reversible decision; no premature crate.

## 2. Firewall tooling on Linux: nftables, shell-out

> **Superseded (as-built, 3.4/3.6).** No nftables shipped. The 3.4 Linux backend uses an
> empty network namespace + an in-guest `HTTPS_PROXY` relay to the per-sandbox daemon egress
> proxy — no DNAT, no firewall rules. The rationale below is retained for history; see the
> phase Status, milestone 3.6, and `invariants.md`.

**libcontainer doesn't touch firewall rules.** Confirmed: `crates/proxenos-sandbox/src/backend/native_linux.rs` and `oci_spec.rs` don't reference `iptables` / `nftables` / `nft ` / `netfilter`, and there's zero precedent for either tool in the workspace. libcontainer 0.6.0 builds the network namespace; everything past that is ours.

**Debian trixie defaults to nftables** (`assets/base-image/Containerfile` line 10 pins `debian:trixie-slim`). iptables is available through the `iptables-nft` compatibility shim, but nft is the native, modern, kernel-recommended path. Aurora (Fedora-Atomic) on one of the dev hosts is also nftables-native.

**Shell-out via `Command::new("nft")` over a Rust crate:**

- nftables CLI semantics are stable across debian releases; the few rules we set (DNAT outbound HTTPS/HTTP/SSH to the proxy IP; allow UDP/53 to the resolver IP; drop everything else) are short and one-shot at sandbox-create.
- No additional Rust dep — the existing `proxenos-sandbox` crate stays lean.
- Operators can `nft list ruleset` inside the sandbox's namespace to debug; behavior is observable without daemon introspection.
- An nftables Rust crate exists but isn't widely used; shell-out is the path of least surprise.

The nft script will look approximately like the PRD's outline at lines 338-358 — one `nft -f` invocation with the full ruleset, applied to the per-sandbox namespace via `ip netns exec <ns> nft -f <ruleset>` or equivalent. 3.4 nails the exact form.

**Production host prerequisite:** the `nftables` package must be installed (already a dependency of trixie's `iptables-nft` shim, but state it explicitly in the v1.0 release docs).

## 3. DNS path: daemon-side resolver, no seccomp delta

> **Superseded (as-built, 3.6).** No daemon-side (or in-guest) DNS resolver shipped. The
> as-built empty-netns design closes DNS by construction (no off-box route) and enforces
> allow-listing **at the proxy, by hostname**; a transparent-proxy resolver and the
> `network.dns_query` kind are reserved for v1.x. The design below is retained for history.
> See milestone 3.6 + `invariants.md`.

The PRD selected the daemon-side resolver approach. 3.2 confirms it's workable and identifies no blocker.

**Seccomp check** — `crates/proxenos-sandbox/src/backend/seccomp.rs` already permits `socket`, `bind`, `connect`, `sendto`, `recvfrom`, `sendmsg`, `recvmsg` (line 321 onward). UDP socket creation inside the sandbox is allowed; the iptables/nftables layer is what restricts the *destination* to the daemon-side resolver IP. **No seccomp profile changes needed for the DNS path.**

**Linux implementation:** small UDP listener bound to the host-side veth IP (e.g. `10.42.<sandbox-counter-high>.<sandbox-counter-low+2>:53`). Sandbox `/etc/resolv.conf` points at this IP via a bind mount written at create time. On each query:

1. Parse the DNS question section (`hickory-proto` v0.24 or `domain` v0.10 — pick during 3.6, both are pure-Rust no_std-friendly).
2. Match QNAME against the per-sandbox `NetworkPolicy.allowed_destinations` (case-insensitive, FQDN-strip).
3. If match: forward via `tokio::net::lookup_host` (host resolver) or a configured DoH endpoint. Return answer.
4. If no match: NXDOMAIN.
5. Optional: emit `network.dns_query` audit event. **Deferred from v1.0** — audit volume is potentially high, and the destination-not-in-policy denial would already show up at the proxy layer when the harness tries to connect with the resolved IP. Reserve the kind for v1.x.

**macOS implementation:** the daemon's egress proxy on vsock port 52001 accepts a small `EgressDnsQuery { qname }` frame from the guest-side shim, runs the same policy check + lookup, returns a typed response. Guest-side shim binds `127.0.0.2:53` and forwards questions across vsock. Details in §4.

**The DNS layer is enforcement-in-depth, not the primary policy gate.** Even if a sandbox somehow bypasses DNS (e.g., the harness hard-codes an IP), the proxy still checks `Host:` / `CONNECT` against the policy. The DNS resolver's job is (a) hand back real answers for allow-listed names so HTTP libraries can do their thing, and (b) hand back NXDOMAIN for everything else so leaked credentials can't be exfiltrated via the DNS channel.

## 4. macOS guest-side shim: companion thread in the entrypoint

**Where it lives.** The `proxenos-agent-entrypoint` binary is already PID 1 in the macOS AVF guest (`/sbin/proxenos-init` is a 2-line trampoline that `modprobe`s vsock and `exec`s the entrypoint). The entrypoint stays running for the lifetime of the VM, dispatching frames from the daemon. It already does std::thread-per-exec, has a vsock client path (`proxenos.transport=vsock` cmdline token), and runs without tokio. **The shim folds in as a companion `std::thread`** spawned at startup if the cmdline token `proxenos.egress_shim=on` (new in 3.5) is set.

**Binary-size budget.** Current entrypoint is ~873 KB (static-pie aarch64-musl). The shim adds: raw-socket loopback listener (~300 B), HTTP CONNECT line parser (hand-rolled, ~500 B), DNS responder (~600 B), vsock-frame forwarder (~300 B). Total: **~2 KB of additional code** — 0.2% overhead. Comfortable headroom. **No `hyper` / `httparse` / `tokio` introduction** — those would balloon the binary by 2-3 MB and complicate the static-pie build.

**Daemon-side vsock port allocation.** Per CLAUDE.md's vsock-port invariant: port 52000 is permanent for the control channel. **Port 52001 is allocated for egress in this design.** The daemon's `NativeMacOsVmBackend::create` already calls `config.add_socket_device(...)` once; 3.5 adds a second `dev.listen(52001)` call on the same `SocketDeviceConfiguration` (no obstacle apparent in arcbox-vz 0.1.6's API). The two listeners share the per-VM socket device.

**Why a port, not a control frame — and the control/data-plane rule it sets (ratified at 3.5).** The Phase-4 vsock invariant originally said *all* host-mediated ops (it named "HTTP proxy") should extend `SandboxControlFrame` tags rather than open ports. Egress is the deliberate departure, and the reasoning generalizes into the rule now recorded in `invariants.md`: **control-plane** operations (typed, low-volume, RPC-shaped — exec, signal, credential delivery, the future syscall dispatcher / inference-as-RPC) extend control frames; a **data-plane** channel (high-throughput, concurrent, opaque bytes) may get its own per-VM listener. Multiplexing egress over the control channel was rejected on two grounds: (1) it would head-of-line-block exec behind a bulk transfer and force us to reinvent a stream multiplexer (connection IDs + flow control) inside the frame protocol — strictly *more* surface, not less; and (2) it would put attacker-influenced raw tunnel bytes on the same connection as credential delivery and exec framing, so a bug in the egress byte path could desync the most sensitive channel. A separate listener keeps the data plane clear of the control plane. Opening any *further* port demands the same data-plane justification.

**Channel identity: egress has no nonce handshake — by design (3.5).** The control channel authenticates the guest with the create-time nonce (`SandboxControlHello{sandbox_id, nonce}`): the guest *asserts* an identity and the nonce binds that claim against impersonation. The egress channel deliberately has **no handshake**. The guest never names itself on egress — it opens the per-VM listener and sends a raw `CONNECT host:port`; the daemon attributes the connection from the *listener's own* captured `sandbox_id`. With no identity claim from the guest, there is nothing for a nonce to verify. This is also consistent with the Linux backend, whose egress attributes structurally too (a per-sandbox bind-mounted socket + `SO_PEERCRED`, no nonce) — both backends are **per-sandbox by construction**. A nonce was considered and rejected: it would be paid *per connection* (egress is many short-lived connections, unlike the one-per-VM control channel), would require minting a new long-lived per-sandbox egress secret to deliver to the guest, and would be redundant with the hypervisor's per-VM listener isolation — all to protect a channel that carries no secrets (CONNECT-passthrough) and grants no authority (it cannot issue control ops). Egress's actual defense is the per-connection policy + capability re-check at the proxy. **Revisit triggers** (add a handshake if any fires): egress lets the guest assert an identity/selector; egress becomes secret-carrying (e.g. MITM, v1.x); or CIDs become reusable within a daemon lifetime (today monotonic per process, listener aborted on teardown).

**How harness discovers the proxy.**

- The entrypoint exports `http_proxy`, `https_proxy`, `HTTP_PROXY`, `HTTPS_PROXY` env vars before spawning the harness exec process. Values: `http://127.0.0.2:3128` (Squid's conventional port; chosen because most HTTP clients know it on sight, easing operator debugging).
- The guest's `/etc/hosts` carries a single line `127.0.0.2 proxenos-egress.local` baked in at image-build time (`assets/macos-guest/Containerfile`). The shim binds `127.0.0.2:3128` and `127.0.0.2:53`. **(As-built: only `127.0.0.2:3128` is bound; the `:53` DNS responder was reconciled away at 3.6 — no in-guest resolver ships.)**
- The guest's `/etc/resolv.conf` is bind-mounted at create time to point at `nameserver 127.0.0.2`. **(Superseded — not built; the as-built guest has no off-box DNS route, so it needs no resolver. See milestone 3.6.)**

**Protocol coverage on macOS:**

| Protocol | v1.0 path | Status |
|---|---|---|
| HTTPS | `http_proxy` URL → shim CONNECT parser → vsock 52001 → daemon proxy → outbound TLS | **Supported** |
| HTTP (when `allow_http=true`) | `http_proxy` URL → shim plain-request parser → vsock 52001 → daemon proxy → outbound HTTP | **Supported** |
| SSH (e.g., `git@github.com:22`) | — | **Deferred to v1.x** |
| Raw TCP | — | **Deferred to v1.x** |

The SSH/raw-TCP deferral isn't from laziness; it's from the cost-vs-value math:

- On Linux, the iptables `SO_ORIGINAL_DST` socket option carries the pre-DNAT destination cleanly. On macOS-guest vsock, there's no equivalent — the shim either has to embed a framed header in front of raw bytes (changing the wire shape of the egress channel between Linux and macOS) or pre-resolve DNS-to-loopback-IP mappings per allow-listed hostname so the destination IP carries the hostname implicitly. Both work but cost design time and surface area we don't need for v1.0.
- The three v1.0 first-class harnesses (Claude Code, OpenCode, Open WebUI) all do Git-over-HTTPS, not Git-over-SSH. Git, npm, and the Anthropic/OpenAI API calls all flow over HTTPS. SSH and raw-TCP from a macOS-AVF-hosted harness has no v1.0 customer.

When v1.x needs SSH from macOS, the design path is the framed-header approach (`<varint-length><"host:port:protocol">` prefix on the vsock frame, as the PRD already sketches). Document this in 3.10's normative invariants so the wire shape isn't accidentally painted into a corner by 3.3-3.6.

**Tradeoff against having SSH on Linux but not macOS:** there's an asymmetry between Linux (supports HTTPS/HTTP/SSH/raw-TCP via `SO_ORIGINAL_DST`) and macOS (HTTPS/HTTP only). Document this in `docs/architecture/network-policy.md` at 3.10. The asymmetry surfaces only for SSH-heavy workloads on macOS, which is not a v1.0 first-class shape.

## 5. MITM mode: defer to v1.x

**Cost** of shipping MITM in v1.0:

- Bring in `rustls` or `native-tls` as a runtime dep (the daemon and the entrypoint binary; both touch TLS termination if the MITM mode is to work end-to-end). Adds 1-2 MB to the daemon binary, 200-500 KB to the entrypoint.
- CA generation at first use, stored in the daemon's state dir, hashed-and-validated like the macOS guest image.
- Per-host certificate generation, cached. Either a small in-memory LRU or a state-dir-backed cache.
- CA cert injection into every sandbox at create time — mount path, `update-ca-certificates`-style trust-store update both in the Linux base image and the macOS guest image, plus a code path that bind-mounts the CA into the sandbox.
- Conflict check at sandbox-create: `mitm_enabled && spec.has_brokered_credentials()` → reject. New typed `sandbox.create_failed` reason `mitm_with_brokered_credentials`.
- Body-recording opt-in flag (defaults to off; bodies not recorded by default even in MITM mode).
- Integration tests against a real CA-trusting harness on both backends.

Realistic effort: **2-3 weeks** of focused work on top of the 3.3-3.6 baseline. The "optional in v1.0" framing from the PRD is generous.

**Value** of MITM in v1.0:

- "Deeper audit for security-conscious users" — but the CONNECT-style passthrough already produces `network.connection_attempted`/`network.connection_allowed`/`network.connection_closed` events with destination + bytes, which is the audit envelope a security operator actually wants. MITM gives request bodies and response bodies; that's a different *kind* of audit, not strictly more powerful audit.
- No v1.0 first-class harness needs MITM. The forbidden-with-brokered-credentials rule means MITM is mutually exclusive with the harness recipes that *do* land in v1.0 (all three of which depend on brokered creds).
- Body-content recording is the kind of feature security teams ask for explicitly when they want it; v1.x can ship it on demand.

**Decision: defer to v1.x.**

**Wire stability.** `NetworkPolicy.mitm_enabled: bool` was shipped at 3.1 — both the Rust type and the prost wire encoding (`proto/capabilities.proto::NetworkPolicyProto.mitm_enabled = 3`). Removing the field would be a wire-break; keeping it is free. **v1.0 rejects `mitm_enabled = true` at sandbox-create** with a typed `sandbox.create_failed` reason. The PRD's existing `mitm_with_brokered_credentials` denial-reason discriminant already covers this case (`proxenos_audit::NETWORK_DENIAL_REASONS`); the rejection is "MITM is in the type system but not implemented in v1.0" — semantically a "mitm requires features that haven't shipped" denial. To keep the discriminant set honest, **3.10 adds one new sandbox.create_failed reason `mitm_unsupported_in_v1`** rather than overloading the existing reason. (Adding a reason is append-only-safe; no schema change.)

**Forward-compat.** v1.x's MITM milestone is a clean add-on: the wire shape doesn't change; the lattice rule (`child.mitm_enabled implies parent.mitm_enabled`, already proptest-verified at 3.1) doesn't change; the audit kinds don't change. Only the sandbox-create path and the proxy's TLS-termination machinery change.

## What's locked vs what's still open

**Locked by 3.2 (consumed by 3.3 onward):**

- Crate boundary: module in `proxenos-sandbox/src/egress/`.
- Linux firewall tooling: nftables shell-out. **(superseded — the as-built backend shipped no nftables; reconciled at 3.6)**
- DNS path: daemon-side resolver, Linux UDP veth listener + macOS vsock frame. **(superseded — no resolver shipped; reconciled to docs at 3.6)**
- macOS shim: companion `std::thread` in the entrypoint; vsock port 52001; HTTPS+HTTP only.
- MITM: deferred to v1.x; v1.0 rejects at sandbox-create.

**Still open (3.3-3.6 design-time decisions, not locked here):**

- Exact veth IP-allocation scheme (the PRD sketches `10.42.<high>.<low>/30`; 3.4 finalizes the counter source and reuse-after-destroy behavior).
- How the daemon learns sandbox→policy mappings at restart time (currently `pending_nonces`-style in-memory is the precedent, but persistence-on-create vs reconstruct-from-DB is open).
- Whether DNS lookups go to the host resolver verbatim or via a configured DoH endpoint (`proxenos.dns_upstream = doh://...` config knob? Defer to 3.6).
- Connection-rate limits per sandbox (defer; no PRD requirement).
- Cleanup behavior on capability revocation mid-connection: drop in-flight connections immediately, or let them complete and just deny new ones? PRD line 442 hints at the former; 3.3 implementation decides.

These open items don't block 3.3 from starting. The locked items are sufficient for the proxy implementation to begin.

## File references

- PRD: [`phase-3-network-policy.md`](phase-3-network-policy.md)
- 3.1 commit: `2e8a14e` (data model + types + audit kinds + migration `0003`)
- 3.2 commit: this file, plus any incidental cross-reference updates.
