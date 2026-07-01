# proxenos-mesh-cert

The mesh device-trust primitives (ADR 0011 field model, ADR 0015 addressing):
the P-256 phone-rooted **DeviceCert** binding an iroh Ed25519 `EndpointId` as
the transport-identity slot, root-signed **revocation lists**, and the
**`AuthorizedSet`** a peer enforces at connection admission.

Graduated from the `spikes/iroh-mesh` evaluation (the recorded H1/H9 evidence:
one-way-door admission + provision/revoke through an untrusted signed-state
cache). Deliberately **iroh-free** — pure trust logic; the transport that
consumes it lives behind `proxenos-ipc`'s `mesh` feature.

Key facts (normative background in `docs/decisions/0011` + `0015`):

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
- **Revocation is device-scoped** (`revoked_device_uuids`): identity is the
  stable device UUID (ADR 0011 decision 1); revoking a device invalidates every
  cert bound to it without enumerating its rotatable `EndpointId`s. Cert-hash
  revocation (single-cert rotation hygiene) is an open format-freeze item.
- **Software roots sign RFC 6979 deterministic ECDSA** (ADR 0011); `MeshRoot` is
  that software root — the phone Secure-Enclave root (H6) replaces it with
  byte-identical cert output.
- Trust decisions are the **consumer's**: an untrusted cache can store/serve the
  signed blobs, but `AuthorizedSet::from_state` re-verifies everything against
  the pinned root, and callers enforce revocation-seq monotonicity across
  snapshots via `AuthorizedSet::revocation_seq` (the production coordinator
  cache versions the *snapshot* — one atomic epoch over certs + revocation —
  so provisioning is never hostage to revocation-list delivery).
