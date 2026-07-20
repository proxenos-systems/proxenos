# ADR 0019 — Mesh-cert format v2: the authorized relay set + signature domain separation

> **Status:** Accepted
> **Date:** 2026-07-07
> **Ratified:** 2026-07-07 — with the byzantion/phase-5 PRD
> ([`phase-5-fleet-discovery-and-embedded-coordinator.md`](../prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md)
> — ledger entries 1–6); the format-bump ADR event `future/0043` §4 and
> `future/0042` both name, taken deliberately and ONCE: the relay set and
> the domain-separation hardening ride the SAME bump, exactly as the
> pairing rule records.
> **References:**
> [`future/0043`](../future/0043-authorized-relay-set-and-relay-entitlement.md)
> §1/§2/§4 (the transparency requirement, the ceiling/policy split, the
> three candidate shapes), [`future/0042`](../future/0042-mesh-cert-signature-domain-separation.md)
> (the hardening this discharges whole),
> [ADR 0012](0012-zero-knowledge-boundary.md) §2/§4 (the conceded metadata
> envelope the ceiling binds; authorization-vs-policy),
> [ADR 0015](0015-mesh-transport-iroh.md) / [ADR 0016](0016-cert-format-multi-authority-reservations.md)
> (the seven-item v1 freeze this bump succeeds; the reservation idioms the
> new field reuses), `crates/proxenos-mesh-cert` (the v1 formats + the
> envelope's domain-label precedent), the byzantion/phase-2 PRD §3
> (multi-region identity — deliberately NOT decided here).

## Context

Two independent pressures converge on one format event. First, the
operator-stated transparency requirement (`future/0043` §1): adding a relay
or relay region must never require per-seat config edits — which needs the
relay set to travel to every seat on an existing trusted channel, and 0043
§2 establishes that the set is a genuine AUTHORIZATION (relays never see
payload, but they do observe the ADR 0012 §2 conceded metadata envelope —
*whose infrastructure may observe that* is a phone-signed decision, not an
advisory hint). Second, `future/0042`: the root key signs three message
types over bare payload bytes with no domain separation — safe in v1 only
incidentally (field-1 wire-type divergence + the pinned-key-at-a-fixed-tag),
with the standing rule that the fix folds into the next format bump made
for any other reason. The frozen-format discipline (ADR 0015/0016) makes
any such change an ADR event with fail-closed versioning.

## Decision

1. **The authorized relay set rides the membership snapshot**
   (`future/0043` §4 option (a)): `SnapshotPayload` gains
   `relays: repeated RelayEntry` at tag 6 (tags 1–5 untouched);
   `SNAPSHOT_FORMAT_VERSION` 1 → 2. The snapshot's one-signature
   atomicity is the property the ceiling wants — membership and the relay
   ceiling can never skew under an untrusted cache (freeze item ⑤
   generalized); epoch monotonicity, the replay ledger, the phone
   baseline, the coord protocol (opaque bytes), and the ONE install gate
   are all reused unchanged. Alternatives rejected: a SECOND phone-signed
   artifact (its own replay ledger/baseline/FFI/distribution channel, and
   it re-opens exactly the skew item ⑤ closes); role-tagged member certs
   (violates §2's "relay entries are … never mesh peers" — a pure relay
   would enter `AuthorizedSet.ids` as an admissible peer).
2. **`RelayEntry` is minimal-frozen:** `{ name (stable human handle — the
   diff/display/selection key), url (the enforcement key; signed as the
   exact string, compared as parsed-`RelayUrl` equality under pinned
   canonical-form rules), roles (u32 bitflags — `RELAY_ROLE_RELAY = 1`,
   the only bit v2 mints; bit 2 documented-reserved for `coord`; per-bit
   ignore-unknown, the fail-closed direction for a grant; a no-known-bit
   entry contributes nothing), region (advisory display/grouping) }`.
   Role-bit growth is a const append, NOT a format bump (the ADR 0016
   key-provenance token idiom). The signed set is RELAYS-ONLY:
   coordinators are members serving a self-authenticating artifact — no
   authorization exists for a ceiling to bind. The EMPTY set is the
   LAN-only posture, signed and explicit. Entitlement/operator fields are
   deliberately absent (phase-7's voucher never reads the snapshot; a
   future *advisory* field is an additive append, any
   authorization-semantic field is a version bump).
3. **`future/0042` is discharged WHOLE in this bump:** cert
   `FORMAT_VERSION` 1 → 2 alongside the snapshot; all three root-signed
   types sign `LABEL || payload_bytes` under per-type, per-version,
   NUL-terminated, append-only-versioned labels (the capability-envelope
   precedent): `proxenos-device-cert-v2\0`,
   `proxenos-membership-snapshot-v2\0`, `proxenos-revocation-list-v2\0`.
   Wire containers unchanged. `RevocationPayload` versions WITH the
   snapshot (no new field; its own label — separation by construction,
   not by container). The rationale for whole-not-half: every ceremony
   re-mints ALL member certs, so the cert bump is free at the first v2
   ceremony; a snapshot-only prefix would leave cert separation emergent
   for another generation and buy a second ADR + vector churn later for
   zero savings now. The capability envelope is untouched
   (`ENVELOPE_FORMAT_VERSION` stays 1 — already domain-separated).
4. **Verifiers are STRICT v2-only; no dual-accept release.** v1 artifacts
   refuse loudly by name (`Unsupported…FormatVersion`), installed sets
   kept — downgrade-resistant by construction (a prefix hardening that
   still accepted unprefixed artifacts would be theater). The committed
   v1 golden vectors are RETAINED as executable refusal fixtures in the
   default gate. The operational consequence is the MINT-FIRST rollout
   (the PRD runbook): ceremony first, then a per-seat atomic flip
   (binary + snapshot file + restart, any fleet order) — no outage
   window, because admission interop depends on membership CONTENT,
   identical across the version boundary; laggards keep meshing on v1
   and refuse v2 pushes visibly, bounded by cert validity.
5. **The ceremony request schema moves to v3** (the phone's import
   surface, versioned-from-birth): `relays` REQUIRED, may be empty —
   LAN-only is explicit, never an omission accident (the v2
   capability-key lesson: an additive key would let a stale composer
   silently mint an empty ceiling); Proxenos Root accepts v3 ONLY,
   refusing v1/v2 loudly by name; relay diffs render as their own rows
   against the phone's baseline. The replay-ledger mechanism gains no
   second ledger.
6. **Selection is mutable policy beneath the ceiling** (ADR 0012 §4
   applied): per-seat `relay_selection` (absent = all-authorized — the
   transparency default) and the phase-6 UX above it change without
   re-issue and can never widen the ceiling. Enforcement is seat-side
   (bind ∩, dial-time hint strip, the epoch-0 bootstrap window) — the
   fleet-policy half of 0043 §5's enforcement-direction split.

## Consequences

- The v2 formats are byte-stable from the byzantion/5.1 vectors onward:
  the byzantion/1.2 freeze DISCIPLINE continues at v2 verbatim
  (append-only tags and label constants, reject-unknown verifiers); any
  further trust-affecting change is a v3 + a new ADR.
- Adding a relay region is now one ceremony tap + zero seat work — which
  also weakens the shared-service-key case in the multi-region identity
  question (`future/0043` §3), deliberately NOT decided here: the
  reserved `coord` bit and per-instance member certs keep both shapes
  open. **Trigger: a real second AGORA region** (relay-only boxes never
  trip it).
- Every relay-set change is an epoch advance — relay churn IS membership
  churn cadence-wise. Accepted: ceiling changes are rare authorization
  events by definition (§2); URL rotation under a stable name is a
  ceremony, priced accordingly.
- One-way doors taken: the two version constants, the three label
  strings, the `RelayEntry` field tags and the roles-bitflag semantics,
  the relays-only scope of the signed set. Reversibility on each: a
  future v3 fails closed under the same discipline (old verifiers
  reject-unknown — a clean, loud migration, never a silent
  re-interpretation); role-bit and advisory-field growth are appends;
  widening the set beyond relays (if a coordinator ceiling were ever
  actually wanted) is an in-place role-bit append, not a redesign.
- The external-signer/FFI surface moves to signing-bytes entry points
  (the phone signs `LABEL || payload` opaquely; assembly validates +
  strips the known label) — old symbols deleted, shim and app versioning
  together; the custody-closed ABI discipline is unchanged.
