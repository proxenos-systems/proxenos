# Mesh-cert crypto: prior art & adversarial review

A design-validation companion to [`proxenos-mesh-cert`](../../crates/proxenos-mesh-cert/README.md)
(the frozen device-trust primitives) and the mesh sections of
[`invariants.md`](invariants.md). It answers two questions we want on the
record for the trust-critical crypto:

1. **Are we rolling our own cryptography anywhere?** (The answer we want, and
   have: *no.*)
2. **Does the certificate handling survive a hostile read?** (No live exploit;
   a short list of honest hardening notes.)

This is a point-in-time review of the handling as frozen at byzantion/1.2,
extended by the byzantion/2.3 phone ceremony. It is grounded in the cited
prior-art systems, not an exhaustive literature search.

## We do not reinvent cryptographic primitives

"Don't roll your own crypto" is a hard rule here, and the mesh-cert design
keeps it. Every load-bearing mechanism is a recognized, battle-tested
construct used in a standard way; the primitives are all off-the-shelf
(P-256/ECDSA from the `p256` crate, SHA-256, SEC1 key encoding, RFC 6979
deterministic signing for the software root, Apple Secure Enclave / Android
StrongBox platform keys). Nothing invents a signature scheme, a KDF, a custom
MAC, or a bespoke handshake.

The *trust constructs* are equally conventional. Each maps directly onto an
established system:

| Mechanism in `proxenos-mesh-cert` | Established prior art |
|---|---|
| Atomic signed membership snapshot + monotonic-epoch rollback check + re-verification of a blob served by an **untrusted cache** against a pinned anchor | **The Update Framework (TUF)** / **Uptane** — this reads almost verbatim as TUF's *snapshot* role plus its version-number rollback rule ("reject any version ≤ trusted") and its untrusted-mirror threat model |
| Custom-binary (non-X.509) CA cert binding a transport key + role/groups + a `not_before`/`not_after` window, signed by a self-hosted root whose key never touches the nodes | **Nebula** (Slack / Defined Networking) — the code explicitly credits *"the Nebula field model"* for carrying both validity bounds |
| An out-of-band, owner-held signing root authorizes mesh membership; the coordinator only *distributes* the signed state and is never trusted for authorization | **Tailscale Tailnet Lock** — the closest whole-system match by purpose and threat model (a device-held key signs node-key authorizations the control plane merely relays) |
| The public key **is** the address — dial-by-key, no overlay IP, the same key that names the endpoint secures the channel | **iroh** (`EndpointId`) / **libp2p** (`PeerId`) — the self-certifying-address substrate we sit on; `endpoint_id` in the cert *is* the iroh `EndpointId` |
| A personal-device secure element as the durable trust root, with **out-of-band QR + short-hash fingerprint** verification of the root public key | **Keybase** sigchains, **Signal** safety numbers, **Matrix** cross-signing (SAS / QR device verification) |
| `key_provenance` as a signer-asserted custody-class tag (`se` / `strongbox` / `dev_software`), reject-unknown, policy-gated | **FIDO2 / WebAuthn** *self attestation* — a self-asserted claim about key protection with no attestation chain (the stronger, vendor-rooted variant is Android Key Attestation / Apple App Attest, which we deliberately omit — see below) |
| Build the canonical payload bytes in-process, sign in the secure element **outside** the process, reattach the raw `r‖s` | textbook **HSM / PKCS#11 detached signing** (`external_cert_payload_bytes` → sign on device → `assemble_cert`) |

## What is actually ours

The contribution is the **integration**, not any new primitive — and it is an
architecture decision, not a cryptographic one. The non-obvious move is
collapsing two layers that every comparable mesh keeps separate: Nebula and
Tailscale bind the transport key *and* allocate an overlay IP as the routable
name; libp2p/iroh use the key as the name but ship no membership/authorization
layer. `proxenos-mesh-cert` makes the self-certifying iroh dial-key **itself**
the certificate subject and the membership-set element, and deletes the
overlay-IP namespace entirely (ADR 0015: "the allocator rule is dissolved — no
address allocation exists"). Around that it wraps a TUF-style epoch-versioned
signed membership snapshot, a single phone-Secure-Enclave root, device-scoped
omission-based revocation, and a provenance-class + verifier-policy split.

That specific composition ("Tailnet Lock's untrusted-coordinator-plus-out-of-
band-root topology + Nebula's cert field model, retargeted onto iroh's
key-as-address substrate, with the overlay-IP namespace dropped") reads as
coherent and could not be found as an existing product — but it is a
recombination of standard parts. The finer refinements (the type-tagged
`transport_key_kind` reversibility hedge, three-key non-unification enforced at
mint *and* verify, the issuer-claim-is-never-a-key-source chain walk, the
external-signer stamping discipline) are careful engineering hygiene, not new
trust constructs.

## Adversarial review

An independent hostile read of the core crate ([`lib.rs`](../../crates/proxenos-mesh-cert/src/lib.rs)),
the C-ABI shim ([`ios/mesh-cert-ffi`](../../ios/mesh-cert-ffi/src/lib.rs)), the
byzantion/2.3 Swift ceremony, and both production consumers
([`proxenos-agora/src/store.rs`](../../crates/proxenos-agora/src/store.rs),
[`proxenos-mesh/src/supervisor.rs`](../../crates/proxenos-mesh/src/supervisor.rs))
found **no live exploit**. The design is consistently fail-closed. The
following attacks were tried and cleared:

- **Forged issuer claim** — the claim is resolved *byte-equal* against the
  pinned anchor and then verified with the **resolved pinned** key, never the
  claimed key. The claim is never a key source.
- **Cross-authority replay** — `authority_key_sec1` lives *inside* the signed
  payload and must byte-equal the pinned anchor (`SnapshotAuthorityMismatch`);
  a relabeled snapshot fails the signature under the pinned key.
- **Revocation strip / mix-and-match** — the whole snapshot is one signature,
  so stripping the inner list breaks the outer signature; a present-but-
  unverifiable inner list is a **hard error**, not a silent drop.
- **Non-canonical protobuf / re-encode skew** — sidestepped: verification is
  over the **stored** payload bytes, not a re-encode, so there is no
  verified-vs-interpreted byte skew.
- **Rollback** — both shipped consumers enforce install-iff-greater on the
  epoch, *including* refusing an equal-epoch-different-bytes snapshot (closing
  the same-epoch fork).
- **FFI memory safety** — `arg_slice` treats `len == 0` as an empty slice
  (NULL permitted) and rejects NULL with `len > 0`; `write_out` / `pxm_buf_free`
  are a matched same-allocator `Box` pair; the Swift side copies-then-frees
  exactly once on `PXM_OK`. No double-free, cross-allocator free, or
  uninitialized read.

## Hardening notes (not bugs)

None of these is exploitable in the current tree; they are defense-in-depth /
future-format-robustness observations, listed with their trigger so they are
not lost.

1. **No explicit cryptographic domain separation** across the three signed
   message types. The single P-256 root key signs `CertPayload`,
   `SnapshotPayload`, and `RevocationPayload` as plain ECDSA over raw prost
   bytes with **no context/type prefix**, and the outer wrappers are
   byte-identical `{payload, sig}`. Cross-type signature confusion is prevented
   today only *incidentally* — by protobuf field-1 wire-type divergence plus
   the requirement that the pinned key appear verbatim at a fixed tag. It is
   not exploitable (an attacker cannot get the root to sign chosen bytes;
   `sign_raw` is test-only), but the property is emergent from the frozen
   layout rather than designed in. *This is the one item not acknowledged
   anywhere else.* An explicit per-type domain-separation prefix would make it
   guaranteed and survive a future `format_version` that realigned a field —
   and because the format is frozen, adding it is itself a `format_version`
   bump.
2. **`key_provenance` is self-attested, not hardware-attested.**
   `VerifierPolicy::Production` rejects the *claim* `dev_software`, but a
   software key routed through the Secure-Enclave entry point is stamped `se`
   and passes `Production` — the crate "cannot and does not check the claim."
   This confers no privilege (the real gate is the pinned-key signature; all
   admitted members are equal in v1), and it is acknowledged in the design.
   The honest reading: `Production` means "the issuer *claims* hardware
   custody," not "the key is hardware-attested." A real App-Attest /
   key-attestation binding is the future hardening — consistent with hardware
   identity being named as a byzantion/2.4 honest-close (non-gating) item.
3. **Rollback resistance is caller-owned.** `AuthorizedSet::from_snapshot`
   returns any epoch; the install-iff-greater check lives in each consumer.
   Both production consumers do it correctly, but a future consumer that
   forgets the check would silently accept a rollback. A non-installable
   `VerifiedSnapshot` newtype that only an epoch-checking install path consumes
   would make the footgun unrepresentable.
4. **ECDSA signatures are malleable** (high-`s` accepted at verify). Inert
   here: signature bytes are never used as identifiers or dedup keys, so a
   malleated snapshot has the same payload/epoch and lands on the equal-epoch
   rollback refusal. Worth a one-line "enforce low-`s` on verify if signatures
   ever become identifiers."
5. **`verify_cert` does not enforce `endpoint_id.len() == 32`.** The length
   constraint is deferred to `to_id32` at set-build, and the live admission
   gate matches the TLS-verified 32-byte iroh `EndpointId`, so a malformed
   endpoint never enters the set. Latent only for a future *direct* `verify_cert`
   caller (the `future/0038` presentation-based / offline-verification flow the
   crate anticipates). Asserting the length inside `verify_cert` would keep the
   guarantee with the validator.

Two **systemic gaps** worth naming — consequences of the trusted-root model,
not defects:

- **No equivocation / split-view detection.** The root is trusted by design
  (the owner's own phone), so — unlike Certificate Transparency, where the log
  is untrusted — there is no consistency proof or gossip. A coerced authority
  could sign two different snapshots at the *same* epoch and nothing would
  catch it.
- **No freshness / timestamp role.** A valid current-epoch snapshot can be
  re-served indefinitely; only per-cert `not_after` windows bound liveness
  (a mild freeze-attack surface). TUF carries a separate timestamp role for
  exactly this; we do not.

## Method

The review read the frozen crate in full (including its tests), the crate
README, the FFI shim, the Swift ceremony flow, and both `AuthorizedSet`
consumers. Prior-art claims are grounded in the primary docs for each system
(TUF/Uptane specifications; Nebula; Tailscale Tailnet Lock; iroh/libp2p;
Keybase / Signal / Matrix verification; FIDO2/WebAuthn attestation; Android Key
Attestation / Apple App Attest). Every candidate security finding was
adversarially re-verified against the real code before landing here; the ones
that survived are the hardening notes above, and none is a reachable exploit.
