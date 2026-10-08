# future/0203 — the REISSUED pairing rule lives only in Swift

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. The phone pairs a revoked and an added grant into one REISSUED card
> by a key computed in Swift (`GrantDiff.reissueKey`), and splits the inventory into its partitions
> in Swift too; Rust owns only the signing-byte encoder and the binding validator those calls reach
> through the FFI. A second implementation (Android) would be a second place to keep the rule, and
> the phone stores no record's format version or original payload, so a grant format other than
> v1 could not be paired faithfully.
> **Ruled:** 2026-10-05, the operator, on the Codex round's recommendation (D1–D3 below).
> **Trigger:** the vectors first after gortyn/phase-6 closes, with
> [`0204`](0204-ci-runs-no-ios-or-spike-tests.md)'s iOS lane; the Rust move before any client in a
> second language writes pairing code; the stored provenance before a grant format other than v1
> enters pairing, which `every_grant_profile_is_v1_until_pairing_stores_provenance` enforces.
> **Note:** 2026-10-08: D1's lane exists — ci.yml's `ios` job runs the Swift suite with the vectors
> directory wired in and fails on a skip ([`0204`](0204-ci-runs-no-ios-or-spike-tests.md)'s phone
> half). The shared pairing vectors themselves are still owed.
> **Related:** `docs/prds/gortyn/phase-6-touch-approval.md` P6-12 (REISSUED and its Codex
> amendment); [`0204`](0204-ci-runs-no-ios-or-spike-tests.md) (the vectors need an iOS lane to run
> unattended); [`0130`](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md).

## Where the rule lives today

- `ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift`: `compute` builds the REVOKED, ADDED, CHANGED
  and unchanged partitions, and `reissueKey` (:225) derives the pairing key. The key is the record's
  canonical signing bytes from the signer's own FFI builders, with `grant_id`, `not_before_unix`,
  `expires_at_unix` and `use_count` replaced by fixed placeholders. Only a key unique on both sides
  pairs; a record whose key cannot be derived never pairs.
- The composer (`mesh-root allowance reissue`) masks a `GrantRecordPayload` on its own. It has no
  authority over what the phone shows.
- The v1 key preserves every field the phone does not mask, case and Unicode bytes included. Set
  order and duplicates are canonical on both sides, because the signer produces canonical sets and
  the enforcer refuses non-canonical bindings.

## What the split permits

The rule can drift between languages. A later caller could omit a field, change the placeholder
validation, pair an ambiguous group greedily, or compare strings with its language's Unicode
equality. The gortyn/6.3 Codex round found the last one in the adjacent, pre-existing carried-id
comparison (fixed in `232d77ae`); the reissue key's byte comparison did not have it.

## The format limitation

`GrantBaselineRecord` stores no format version and no original payload bytes. Today that is safe by
provenance, not by comparison: the wire refuses a `format_version` key, every production grant
profile is v1, both the engine and the reissue key call explicit v1 builders, and nothing in the
tree produces a v2 baseline. Moving today's field reconstruction into Rust would not fix this.

## The staged steps (ruled 2026-10-05)

1. **Shared pairing vectors (D1): first after gortyn/phase-6 closes, with 0204's iOS lane.** One versioned fixture holding semantic inputs and their
   canonical payload and key bytes, the expected pairs, the unpaired indices and the carried-id
   partitions. Cover every non-masked field, both Unicode spellings, case, members carrying
   separators, sorted and deduplicated encodings, invalid wildcard mixes, unknown or mismatched
   profiles, FFI refusals, 1×2, 2×1 and 2×2 groups, same-id edits, history, empty inventories and
   finite ↔ unlimited transitions. Rust validates the bytes and the pair relation; Swift runs its
   real `GrantDiff.compute` against the same cases. The existing render fixture's Rust test
   validates inputs only, so copying it would not establish parity. Without a lane the vectors are
   one more hand-run suite, which is why they land with it. Not a gortyn/6.5 blocker.
2. **Move the pairing and partition decision into the Rust core (D2): before any client in a
   second language writes pairing code.** The trigger is that code's first line, not Android's
   ship date: the regret case is a Kotlin port of the rule written before the move. A pure
   inventory comparison in `proxenos-grants`, behind one FFI call that takes both inventories and
   returns index pairs, never labels or a composer's mapping. It resolves each payload's ORIGINAL
   class and version, never stamps a caller's version into v1, and leaves unknown or
   unrepresentable records unpaired. Counts and lengths are bounded, malformed framing and duplicate
   ids are refused, and an error yields no pairs. No root key or signature operation belongs in it.
   The vectors stay afterwards as cross-language marshaling tests. It edits `GrantDiff.swift` and
   `MeshCertFFI.swift`, both on `assert-bounded-egress.sh`'s byte-unchanged list, so the diff goes
   in the commit body.
3. **Persist each grant's format version and original payload, and refuse to pair
   unrepresentable history (D3): before a grant format other than v1 enters pairing.** This
   touches the protected baseline (`Baseline.swift`) and the signing integration, which is why the
   review made no change, and designing it now would mean a migration for a format that does not
   exist. The trigger enforces itself:
   `pairing_provenance_tripwire::every_grant_profile_is_v1_until_pairing_stores_provenance`
   (proxenos-grants' integration binary) fails when a profile of another format joins
   `ALL_GRANT_PROFILES`, and its message names this note. `format_freeze_table` also reddens on any
   registry change, but its remedy is updating the pinned list.

Source: the gortyn/6.3 Codex round on #514 (GPT-6 Astra), question CX-D1, 2026-10-05. The
operator ruled the same day: the review's recommendation, with the timing above (D1–D3) and the
tripwire.
