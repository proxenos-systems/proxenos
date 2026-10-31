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
  that software root — the phone Secure-Enclave root (H6, byzantion/1.5)
  replaces it with format-identical cert output stamped `se`, built via the
  external-signer mint API below.
- **External-signer minting (byzantion/1.5) keeps the ⑥ stamping discipline**
  when the issuing key lives in a platform secure element that signs outside
  this process: `external_cert_payload_bytes` / `external_snapshot_payload_bytes`
  force-stamp exactly what `mint` / `sign_snapshot` stamp (parity is
  byte-exact under a software key — RFC 6979) and return the exact bytes to
  sign; `assemble_cert` / `assemble_snapshot` reattach the platform's 64-byte
  `r||s` signature. Custody crosses ONLY as the closed `ExternalKeyCustody`
  enum (`se` / `strongbox`) — `dev_software` is structurally unrepresentable
  in the external path (software roots use `MeshRoot`), and a raw-u32 custody
  parameter is the hole this API must never grow. The builders fail fast on
  an issuer/authority key that doesn't parse as SEC1 P-256. An
  externally-signed revocation list is deliberately out of scope (no
  consumer; recorded trigger: the first phone-driven revocation ceremony).
  The committed golden vectors under `tests/vectors/` are the cross-language
  conformance contract — fixed-key, `se`-stamped, byte-checked in the default
  gate (which also pins the encoding against prost upgrades).
- **This crate is the domain-label registry** (byzantion/5.1, ADR 0019): every
  root-signed artifact signs `LABEL || payload`, and each label is per-type,
  per-version, and NUL-terminated. There are five families — cert, snapshot,
  revocation, the byzantion/10.1 relay-entitlement **voucher**
  (`VOUCHER_DOMAIN_LABEL`; signed by a Proxenos *issuer* key over a mesh root
  carried as payload data — the one inverted trust direction), and the
  byzantion/10.4 **subscribe-bind proof-of-possession**
  (`SUBSCRIBE_BIND_DOMAIN_LABEL`; signed BY a mesh root to prove key
  possession when binding a purchase). Labels are append-only-versioned — a v2
  is a NEW constant, never an edit — and the freeze table asserts the whole set
  stays distinct and non-prefixing, so a sixth family inherits the guard.
  Subscribe-bind is deliberately **ephemeral**: never stored, no validity
  window (its server nonce is the window), and so no `Verified…` type; this
  crate contributes only the byte layout, while the signature check and every
  entitlement decision live in the commercial `ee/` tier.
- Trust decisions are the **consumer's**: an untrusted cache can store/serve
  the signed blobs, but `AuthorizedSet::from_snapshot` re-verifies everything
  against the pinned root under an explicitly-chosen policy, and callers
  enforce epoch monotonicity across snapshots.

## Fuzzing

`fuzz/` is the crate's cargo-fuzz package (release-readiness T8.4;
workspace-excluded; nightly + libFuzzer + ASan; its own committed
`Cargo.lock`), for the relay formats an attacker hands a relay:
`voucher_decode` (a Bearer token through both decoders a relay runs before any
signature: never both a voucher and a connect token, the cap first, a decoded
connect token re-encodes to the same artifacts), and `verify_voucher` /
`verify_basic_voucher` (one shared input through BOTH verifiers: raw, an
encoded voucher against the vector issuer; structured, a payload of ANY tier
signed by one of two keys under any pinned set; a voucher never passes both,
each passes only its own tier, and away from the tier gate they refuse alike).
The seeds under `fuzz/corpus/<target>/` are extracted from `tests/vectors/`
and pinned by `fuzz_seeds_are_the_committed_vectors`;
`voucher_decode/regression-*` are fuzzer finds kept as seeds.
`fuzz/corpus/<target>_seed_corpus.zip` holds the harvested rest, so a replay
starts from T8.4's odin run's full coverage: that run's corpus merged
(`-merge=1`, which `cargo fuzz cmin` wraps) into a fresh directory holding the
named seeds, then built by `scripts/fuzz-seed-archive.py`, which gives the same
bytes on any host. `scripts/fuzz.sh` extracts it for each run. The pins and the
commands are the broker package's (`scripts/fuzz.sh`, see
`crates/proxenos-ssh-agent-broker/README.md` §Fuzzing), and so is CI: ci.yml's
`fuzz` job replays the three seed corpora, and `fuzz-explore.yml` explores
each target weekly beside the broker's.
