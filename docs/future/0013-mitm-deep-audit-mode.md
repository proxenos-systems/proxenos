# future/0013 — MITM deep-audit mode (TLS-terminating egress proxy)

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0 (the phase-3 PRD defers MITM to v1.x). v1.0
> ships CONNECT-passthrough + **refuses** `mitm_enabled` at sandbox-create
> (v1.0/3.9 guardrail); this is the engine spec-in-waiting. Revisit on a
> concrete deep-audit requirement that accepts the no-brokered-credentials
> tradeoff
> **Note:** Deferred to v1.x (engine). The v1.0 create-time **guardrail
> shipped** (v1.0/3.9).
> **First flagged:** v1.0/phase-3 PRD milestone 3.9 ("defer if the budget is
> tight"); reconciled 2026-06-05.
> **Related:** [future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md)
> (termination for credential injection, the operator's direction of
> 2026-10-13).
> **Owner:** founder

## Summary

Milestone 3.9 specced an *optional* MITM mode: when `NetworkPolicy.mitm_enabled = true`,
the egress proxy stops being a CONNECT-passthrough and instead **terminates** the harness's
TLS with a per-host certificate minted by a daemon-held CA, inspects/audits the plaintext,
and re-encrypts to the destination — deep audit for security teams who explicitly accept the
credential-exposure tradeoff. The PRD flagged it as the most deferrable milestone in the phase
("v1.0 hard requirement is the CONNECT-style passthrough").

v1.0 **defers the engine** and ships only a **guardrail** (below). This note is the
spec-in-waiting so the v1.x implementor doesn't re-derive the surface.

## What v1.0 shipped (the guardrail)

`mitm_enabled` had **no runtime consumer** — the proxy never read it — so a harness that set
it expecting interception would have silently received plaintext passthrough. v1.0 closes that
latent surprise by **refusing** the mode at sandbox-create:
`proxenos-kernel::sandbox_create::create_sandbox_in_process` (reached from
`dispatch/sandbox.rs` → `handle_sandbox_create`), at the top of the
`NetworkingMode::DnsAllowList` arm, rejects any policy with `mitm_enabled = true` with
`bad_request` ("mitm_enabled is reserved for a future release and not supported in v1.0"),
before the backend-availability guard. Host-independent, hermetically tested by
`sandbox_e2e.rs::sandbox_management_through_ipc` case (d). Capability issuance/attenuation is
untouched — a grant carrying `mitm_enabled = true` is valid but inert.

## Why it was deferred (the rationale to weigh against the next request)

1. **A CA private key on disk is a categorically new at-rest asset.** Today the daemon holds
   **zero** signing keys (credentials live in the OS keychain); that was true at v1.0/3.9.
   It now holds the mesh transport and capability keys at rest (`<state_dir>/mesh/`,
   `proxenos-mesh/src/keyfile.rs`), each of which can impersonate one device at most. A MITM CA can mint a trusted
   cert for *any* host — its leak makes every MITM sandbox's trust forgeable. That is a
   permanent security-audit liability, not a feature toggle.
2. **TLS-termination correctness is load-bearing.** The re-encrypted **outbound** leg MUST
   verify the upstream certificate (default rustls `ClientConfig` with the platform/webpki
   roots — never a no-verify verifier). A MITM proxy that doesn't verify upstream is a
   *downgrade* vector strictly worse than passthrough.
3. **The macOS half fights the read-only-rootfs posture.** The AVF guest rootdisk is RO;
   trusting the CA needs a pre-baked guest mountpoint (Containerfile change) **plus** in-guest
   trust-store mutation (`update-ca-certificates` / hash symlink), i.e. relaxing exactly the
   in-guest immutability that [`0011`](0011-macos-security-probe-parity.md) deliberately
   preserves. Linux is only moderate (bind-mount + hash symlink).
4. **It deliberately erodes the credential-safety differentiator.** The whole point of
   CONNECT-passthrough is that the proxy never sees Authorization headers or bodies; MITM is
   the one mode that breaks end-to-end TLS. The conflict check contains it, but it is opt-in
   surface with no current demand.

## Already reserved (so building the engine is non-breaking)

- **Proto:** `NetworkPolicyProto.mitm_enabled = 3` (`proto/capabilities.proto`; round-tripped
  in `proxenos-capabilities/src/codec.rs`). Tags 5–9 are reserved for future MITM options.
- **Type + lattice:** `NetworkPolicy.mitm_enabled` (`proxenos-capabilities/src/policy.rs`); the
  `Attenuable` direction (a non-mitm child ≤ a mitm parent) already holds, with proptest +
  table coverage.
- **Audit:** the denial reason `mitm_with_brokered_credentials` is in the canonical
  `NETWORK_DENIAL_REASONS` (`proxenos-audit/src/lib.rs`), reserved but never emitted.
- **Splice hook:** the v1.0 proxy splices with `copy_bidirectional` in
  `proxenos-sandbox/src/egress/proxy.rs` (`serve`); MITM replaces that single call with a
  conditional TLS-terminate-and-inspect path. Every backend shares `serve` (its one call
  site is `egress/mod.rs`), so the engine lands in one place.

## The deferred design (sketch for the v1.x implementor)

- **Deps** (all `deny.toml`-allow-listed today — MIT/Apache-2.0/ISC): `rustls` 0.23,
  `tokio-rustls` 0.26, `rcgen` 0.14 (what `Cargo.lock` resolves, as of 2026-10-13),
  and PEM parsing (`rustls-pemfile` 2, first sketched here, is not in `Cargo.lock`;
  `rustls-pki-types`' `PemObject`, which is, may serve instead: check before adding
  either). `ring` (rustls' crypto provider) is
  ISC and listed, but run `cargo deny check licenses` — if its BoringSSL/OpenSSL-derived
  components trip the check, add a `[[licenses.clarify]]` entry. All are pure-safe-Rust
  consumers (no new `unsafe`); the proxy already lives in `proxenos-sandbox` (unsafe-allowed).
- **CA generation + storage:** generate once at first MITM use; store the key + cert under
  `<state_dir>/tls/` (the `Store::open` state dir is already 0o700; write the key 0o600, the
  same posture as `state.db`). No new secrets infrastructure — just tight-perm file I/O.
- **Per-host certs:** mint on demand (`rcgen`), signed by the CA, cached in-memory keyed by
  SNI host. rustls `ServerConfig` with a dynamic `ResolvesServerCert` that mints/caches.
- **TLS termination at the splice point:** when `reg.policy.mitm_enabled`, wrap the inbound
  `client` stream in a `tokio_rustls::TlsAcceptor` (per-host cert) and the **outbound** stream
  in a verifying `tokio_rustls::TlsConnector`; inspect/audit the decrypted HTTP, then copy
  request↔response. Body recording is a **separate** opt-in flag, off by default.
- **CA injection into the guest** (before first HTTPS): **Linux** — write the CA PEM into the
  per-sandbox control dir and bind-mount it to `/etc/ssl/certs/proxenos-mitm-ca.crt` (via
  `oci_spec.rs` `translate_mount`); add the OpenSSL hash symlink in the entrypoint (the base
  image ships `ca-certificates` + `openssl`). **macOS** — pre-bake the mountpoint in
  `assets/macos-guest/Containerfile`, inject via a virtio-fs share, and mutate the trust store
  in the entrypoint (see rationale #3 — this is the hard part; reconcile against `0011`).
- **Conflict check (now subsumed by the guardrail):** when the engine returns, replace the
  blanket refusal with the PRD's narrower rule — reject `mitm_enabled = true` **only** when the
  spec carries brokered credentials (`EnvValue::Credential` present; detect alongside
  `split_env` in `native_linux.rs`), emitting `mitm_with_brokered_credentials`. Without
  brokered creds, allow MITM and run the engine.
- **E2E:** a Linux live test — a `DnsAllowList` + `mitm_enabled` sandbox does a real HTTPS
  fetch, the audit log shows the decrypted request line, and the harness trusts the injected CA.

## Revisit trigger

A **concrete deep-audit requirement** whose owner explicitly accepts the
no-brokered-credentials tradeoff (e.g. a security-team deployment reviewing harness behavior).
Until then the guardrail's blanket refusal is the correct posture and the CA-on-disk surface
stays off the box.

## 2026-10-13: the operator wants termination for credential injection

The operator's direction of 2026-10-13 reverses this note's framing for one use. In that use,
termination is how a brokered tool credential gets attached, not a deep-audit mode that must
refuse brokered credentials: the guest holds a placeholder, and proxd terminates TLS only for
hosts with a credential binding and attaches the credential there.
[future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md) tracks
it as its door 2, and proposes three differences from the sketch above, each an open ruling
there:

- **The CA.** A per-sandbox CA held only in memory would replace the CA-on-disk sketch.
- **Guest trust.** A CA bundle on the guest tmpfs plus the CA environment variables would replace
  trust-store mutation.
- **The conflict check is inverted.** The planned `mitm_with_brokered_credentials` refusal
  would become the opposite: termination exists for brokered credentials.

Nothing changes yet. The v1.0/3.9 guardrail, the egress invariant in invariants.md and
CLAUDE.md, and this note's deep-audit revisit trigger all stand until 0256's plan is ruled.

## Pointers

- Guardrail: `crates/proxenos-kernel/src/sandbox_create.rs` → `create_sandbox_in_process`
  (DnsAllowList arm), reached from `dispatch/sandbox.rs` → `handle_sandbox_create`.
- Guardrail test: `crates/proxenos-daemon/tests/integration/sandbox_e2e.rs` → case (d).
- Splice point: `crates/proxenos-sandbox/src/egress/proxy.rs` → `serve` (`copy_bidirectional`).
- Policy type + lattice: `crates/proxenos-capabilities/src/policy.rs`; proto: `…/codec.rs`.
- Reserved reason: `crates/proxenos-audit/src/lib.rs` → `NETWORK_DENIAL_REASONS`.
- PRD: `docs/prds/v1.0/phase-3-network-policy.md` → milestone 3.9 + §"Optional MITM mode".
