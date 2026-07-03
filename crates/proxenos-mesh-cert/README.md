# proxenos-mesh-cert

The mesh device-trust primitives (ADR 0011 field model, ADR 0015 addressing,
ADR 0016 multi-authority reservations): the P-256 phone-rooted **DeviceCert**
binding an iroh Ed25519 `EndpointId` as the transport-identity slot, the
root-signed **membership snapshot** (`SignedSnapshot` — epoch + certs +
revocation as one atomic signed unit), and the **`AuthorizedSet`** a peer
enforces at connection admission.

**The cert format is FROZEN at byzantion/1.2** — all seven checklist items of
ADR 0015 (as amended by ADR 0016) are decided and enforced here; field tags
are one-way and fielded certs may exist from this point. Any further
trust-affecting change is a new cert `format_version` / snapshot
`format_version`.

Graduated from the `spikes/iroh-mesh` evaluation (the recorded H1/H9 evidence:
one-way-door admission + provision/revoke through an untrusted signed-state
cache). Deliberately **iroh-free** — pure trust logic; the transport that
consumes it lives behind `proxenos-ipc`'s `mesh` feature.

Key facts (normative background in `docs/decisions/0011` + `0015` + `0016`;
the consolidated rules in `docs/architecture/invariants.md` "Mesh coordinator
& device identity"):

- **No `mesh_ip` field.** The addressing anchor is `DeviceCert`-signs-`EndpointId`
  (ADR 0015 decision 2); there is no overlay IP.
- **The transport-key slot is type-tagged** (`transport_key_kind`, v1 =
  `TRANSPORT_KEY_ED25519_IROH`) — the format-level reversibility hedge: a
  hypothetical WireGuard-fallback X25519 key is byte-indistinguishable from an
  Ed25519 key without it. An unknown kind (or `format_version`) is **rejected**,
  never silently ignored (ADR 0011 decision 4).
- **Three keys, kept distinct** (ADR 0015 decision 4): the P-256 root signs; the
  Ed25519 `endpoint_id` is the transport identity; `capability_pubkey` is the
  *distinct* `future/0022` capability-envelope slot. Both `MeshRoot::mint` and
  `verify_cert` **reject** a cert whose `capability_pubkey` equals its
  `endpoint_id`.
- **Both validity bounds** (`not_before_unix` / `not_after_unix`, the Nebula
  field model) are enforced at verify.
- **Key provenance is a mint-stamped closed enum** (freeze item ⑥, ADR 0016):
  `key_provenance` describes the custody class of the **issuing** key
  (self-attested by the signer; at depth 1 the mesh root). The software
  `MeshRoot` always stamps `dev_software` — it cannot honestly claim SE
  custody. Unknown values are rejected under every policy (fail closed); which
  known values a verifier *accepts* is the required **`VerifierPolicy`**
  parameter (`Production` rejects `dev_software`; no `Default` — every
  callsite states its posture). The policy selects strictness only, never
  which cryptography runs. Token growth is NOT a `format_version` bump.
- **Every cert names its issuer, and verification walks the chain** (freeze
  item ⑦, ADR 0016): `issuer_key_sec1` is a **claim, never a key source** —
  `verify_cert` resolves it byte-equal against the pinned trust anchor and
  verifies with the resolved pinned key. The root self-roots explicitly (mint
  stamps its own public key — no empty sentinel). v1 input has no
  intermediates, so the walk terminates in one step and `chain_depth` must
  be 1; deeper chains fail closed until a future `format_version` defines
  intermediates. There is deliberately no `AuthorityCert` type yet.
- **Membership travels as ONE root-signed snapshot** (freeze item ⑤,
  authority-scoped per ADR 0016): `SignedSnapshot` binds `{format_version,
  epoch, authority claim, certs, revocation}` under a single signature — an
  untrusted cache cannot serve new revocation with an old cert set. Inner
  artifacts keep their individual signatures (every granularity stays
  independently verifiable). `AuthorizedSet::from_snapshot` is a `Result`: a
  bad outer signature, authority mismatch, unknown snapshot version, or
  unverifiable inner revocation is a **hard error** — the consumer keeps its
  installed set (installing empty on tamper would be a mesh-wide DoS lever);
  individually-invalid certs inside a validly-signed snapshot still drop
  silently. Rollback resistance is the **caller's** install-iff-greater check
  on `AuthorizedSet::epoch` (authorities publish from epoch 1; the
  `RevocationPayload.seq` field is doc-deprecated — stamped equal to the
  epoch, no consumer enforces it).
- **Revocation is device-scoped** (`revoked_device_uuids`): identity is the
  stable device UUID (ADR 0011 decision 1); revoking a device invalidates every
  cert bound to it without enumerating its rotatable `EndpointId`s.
  **Cert-hash-scoped revocation was DECLINED at byzantion/1.2** (freeze
  item ②): retiring a superseded cert is omitting it from the next snapshot —
  atomic with provisioning the replacement, replay-blocked by the epoch.
  Recorded revisit trigger: the first presentation-based verification flow
  (offline verification; `future/0038` depth-≥2 org flows), where
  absence-from-snapshot stops meaning "retired". Re-openable as a snapshot
  `format_version` bump — old verifiers reject-unknown and fail closed.
- **Software roots sign RFC 6979 deterministic ECDSA** (ADR 0011); `MeshRoot` is
  that software root — the phone Secure-Enclave root (H6, M1.5) replaces it
  with format-identical cert output stamped `se`.
- Trust decisions are the **consumer's**: an untrusted cache can store/serve
  the signed blobs, but `AuthorizedSet::from_snapshot` re-verifies everything
  against the pinned root under an explicitly-chosen policy, and callers
  enforce epoch monotonicity across snapshots.
