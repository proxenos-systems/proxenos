# Golden vectors (byzantion/1.5; envelope family byzantion/3.1; v2 family byzantion/5.1; voucher family byzantion/10.1; v3 family gortyn/1.1; grant family gortyn/1.1 A3)

The repo's first committed cross-language conformance contract: fixed-key,
`se`-stamped artifacts assembled via the external-signer mint API and signed
RFC 6979 deterministic, so every live byte below is a pure function of the
in-code inputs in `../format_freeze_table.rs` (`VECTOR_SIGNING_SCALAR` + the
`vector_fields` constants).

**Three families live here** (ADR 0019 at v2; ADR 0030 at v3): the **v3
vectors** are the live encoding contract (byte-compared +
`Production`-admitted in the default gate), and the retained **v1 AND v2
files are executable REFUSAL fixtures** — strict v3-only verifiers must
refuse each of them naming the version
(`v1_vectors_are_executable_refusal_fixtures` /
`v2_vectors_are_executable_refusal_fixtures`). The superseded bytes are
frozen history: `regenerate_golden_vectors` never rewrites them.

## The v3 family (live pins)

Member names are canonical UUIDs (the v3 grammar — `is_canonical_device_uuid`
at mint AND verify); the trailing bytes echo the old `vector-device-a/b`
mnemonics (`…ec0a` / `…ec0b`).

| File | Contents |
|---|---|
| `root-pub.sec1` | The vector signer's public key — 65-byte uncompressed SEC1 (byte-identical to CryptoKit's `x963Representation`; unchanged across every version bump) |
| `cert-v3-payload.bin` | The bare signed-over payload for cert A (the signature covers `CERT_DOMAIN_LABEL_V3 \|\| payload` — the label is NOT in this file) |
| `cert-v3-sig.bin` | The 64-byte `r\|\|s` P-256 signature over the labeled message |
| `cert-v3.bin` | The full encoded v3 `DeviceCert` for cert A |
| `snapshot-v3-1.bin` | The epoch-1 v3 `SignedSnapshot` (certs A + B, no revocation, ONE fsn1-shaped relay entry — the first-ceremony shape) |
| `snapshot-v3-2.bin` | The epoch-2 v3 re-mint shape: cert A retained, cert B omitted, the ceiling carried |
| `snapshot-v3-empty-relays.bin` | The signed LAN-only shape: certs A + B, `relays = []` |
| `capability-pub.bin` | byzantion/3.1 — the fixture capability key's 32-byte Ed25519 public half (`VECTOR_CAPABILITY_SEED`, the seed in code) |
| `envelope-payload.bin` | byzantion/3.1 — the canonical `CapabilityEnvelopePayload` bytes. The envelope FORMAT stays v1 (`ENVELOPE_FORMAT_VERSION` = 1), but its vector world is built over member certs, so the gortyn/1.1 cert bump regenerated these bytes (UUID-shaped issuer/audience) — values change shape, format does not |
| `envelope-sig.bin` | byzantion/3.1 — the 64-byte Ed25519 (RFC 8032, deterministic) signature over the domain-separated message |
| `envelope.bin` | byzantion/3.1 — the full encoded `CapabilityEnvelope`; `envelope_golden_vectors_pin_the_frozen_encoding` also verifies it end-to-end against a deterministic in-memory member set |
| `swift-v3-root-pub.sec1` | gortyn/1.1 session B, layer 2 — the SWIFT-produced v3 fixture's software P-256 public key |
| `swift-v3-cert-signing-bytes.bin` / `swift-v3-cert-sig.bin` | gortyn/1.1 session B, layer 2 — v3 SIGNING BYTES (`CERT_DOMAIN_LABEL_V3 \|\| payload`) + the CryptoKit signature, built on-simulator; the device is the canonical uuid whose tail spells "swift" |
| `swift-v3-cert-cap-signing-bytes.bin` / `swift-v3-cert-cap-sig.bin` | gortyn/1.1 session B, layer 2 — the capability-slot-bearing v3 fixture (tail "swiftc") |
| `swift-v3-snapshot-2.bin` | gortyn/1.1 session B, layer 2 — the epoch-2 relay-bearing v3 snapshot (`swift_v3_*_is_byte_identical_and_production_valid` byte-compares + Production-verifies these) |

## A3 grant-vector manifest

This is the canonical, decision-complete contract for the A3 cut of
grant-record and grant-set vectors — **executed 2026-08-13**: the committed
artifacts, the default Rust gate (`../format_freeze_table.rs`'s grant rows),
and the independent derivation (`../grant_vector_reference.rs`) agree
byte-for-byte, with the derivation↔encoder reconciliation run out-of-repo
before any byte was committed. The section remains the normative recipe any
re-cut must satisfy.

All valid grant signatures use the existing test-only `VECTOR_SIGNING_SCALAR`, whose
exact bytes are `01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F 10 11 12 13
14 15 16 17 18 19 1A 1B 1C 1D 1E 1F 20`, its already-committed
`root-pub.sec1`, and deterministic RFC 6979 P-256 ECDSA. A
record signature covers its class-specific domain label followed by the
received payload bytes; a set signature covers
`proxenos-grant-set-v1\0 || payload`. The label is never stored in a
`*-payload.bin` file. Both full wrappers encode their payload at tag 1 and
their signature at tag 2, in that order. The cut contains exactly thirteen
stems and 39 files: six live/unknown-field stems, three frozen max-version
stems, three frozen canonical-encoding stems (the 2026-08-13 matrix
resolution — the phase-1 PRD's first open decision), and one frozen
decode-granularity stem (the same-day additive completion, closing the Sol
post-cut review's finding 1 — an addition, never a recut: the other 36 files
are byte-unchanged). The already-committed `root-pub.sec1` is reused and is
not one of those 39. Every stem has exactly this three-file shape:

| Suffix | Contents |
|---|---|
| `-payload.bin` | The bare protobuf payload bytes that follow the domain label in the signed message |
| `-sig.bin` | The 64-byte raw `r\|\|s` signature |
| `.bin` | The full protobuf `GrantRecord` or `GrantSet`, containing those exact payload and signature bytes |

### Launch-v1 acceptance artifacts

The A3 launch family has these four stems, each with all three files above.
"Acceptance" is a reader property, not a promise that v1 remains mint-current
or reader-supported forever:

| Stem | Domain label | Artifact |
|---|---|---|
| `grant-ssh-admission-v1` | `proxenos-grant-ssh-admission-v1\0` | One v1 SSH-admission record |
| `grant-ssh-signing-v1` | `proxenos-grant-ssh-signing-v1\0` | One v1 SSH-signing record |
| `grant-inference-egress-v1` | `proxenos-grant-inference-egress-v1\0` | One v1 inference-egress record |
| `grant-set-v1` | `proxenos-grant-set-v1\0` | One v1 set containing those three exact full records |

The three record payloads use the following exact manifest. A binding value is
the byte-for-byte content of the named file in
`../../../proxenos-grants/tests/vectors/`, not a re-encoding performed inside
the grant-vector generator.

| Field | `grant-ssh-admission-v1` | `grant-ssh-signing-v1` | `grant-inference-egress-v1` |
|---|---|---|---|
| `format_version` (tag 1) | `1` | `1` | `1` |
| `grant_id` (tag 2) | `vector-grant-ssh-admission` | `vector-grant-ssh-signing` | `vector-grant-inference-egress` |
| `subject_user` (tag 3) | `abcdef01-2345-4678-9abc-def012345678` | same | same |
| `seat_device_uuid` (tag 4) | `00000000-0000-4000-8000-0000000000da` | same | same |
| `class` (tag 5) | `ssh-admission` (`1`) | `ssh-signing` (`2`) | `inference-egress` (`3`) |
| `binding` (tag 6) | `binding-ssh-admission.bin` | `binding-ssh-signing-wildcards.bin` | `binding-inference-egress-any.bin` |
| `not_before_unix` (tag 7) | `1_800_000_000` | same | same |
| `expires_at_unix` (tag 8) | `1_800_003_600` | same | same |
| `use_count` (optional tag 9) | `None` (absent) | `None` (absent) | `Some(7)` |
| `human_in_loop` (tag 10) | `false` | `true` | `false` |

`grant-set-v1` has this exact payload manifest:

| Field | Value |
|---|---|
| `format_version` (tag 1) | `1` |
| `seq` (tag 2) | `23` |
| `authority_key_sec1` (tag 3) | The exact bytes of `root-pub.sec1` |
| `records` (repeated tag 4) | The exact full records `grant-ssh-admission-v1.bin`, `grant-ssh-signing-v1.bin`, `grant-inference-egress-v1.bin`, in that order |
| `scope_device_uuid` (optional tag 5) | `Some("00000000-0000-4000-8000-0000000000da")` |
| `issued_at_unix` (tag 6) | `1_800_000_123` |
| `refresh_interval_secs` (optional tag 7) | `Some(86_400)` |

The affirmative/non-default values are load-bearing. In particular, A3 MUST
not replace the present set scope, nonzero issue time, present refresh cadence,
true `human_in_loop`, or present `use_count` with their wire-absent defaults.
The default gate MUST verify `grant-set-v1` successfully for the manifest seat
and require exact `ScopeMismatch` for
`00000000-0000-4000-8000-0000000000db`, then assert every exposed set field
and all three records field-for-field.

### Unknown-field acceptance artifacts

The record/set plane verifies signatures over the received bytes and accepts
unknown payload fields. A3 therefore also commits these two live acceptance
stems, again with `-payload.bin`, `-sig.bin`, and `.bin`:

- `grant-ssh-admission-v1-unknown-field` starts with the exact
  `grant-ssh-admission-v1` payload, appends the six bytes
  `C2 3E 03 AA BB CC` (field 1000, length-delimited, three-byte body), and is
  re-signed under the SSH-admission v1 label. Its known-field semantics MUST
  equal `grant-ssh-admission-v1`; accepting it is required.
- `grant-set-v1-unknown-field` uses the exact non-record set fields from
  `grant-set-v1`, contains the unknown-field admission record above followed
  by the ordinary signing and inference records in the canonical three-record
  order, appends the same six bytes to the **outer set payload**, and is
  re-signed under the set v1 label. Verification MUST retain all three records,
  report zero unverifiable records, and expose known-field set semantics equal
  to `grant-set-v1`.

The suffix must appear inside the nested admission record's signed payload and
again at the end of the outer set's signed payload. A strict/canonicalizing
decoder that refuses either occurrence is non-conforming.

### The canonical wire language

**Read this together with the clause immediately above, or a second
implementation will get it backwards.** Unknown *tags* are accepted; ambiguous
*encodings* are not (ADR 0029 decision 1, amended 2026-08-13). Record and set
payload bytes are scanned at verify, after the signature and before the shape
guards, and a conforming implementation refuses on:

1. a non-minimal varint anywhere — key, length prefix, or value;
2. a varint on a KNOWN tag outside its declared type (`uint32` above
   `u32::MAX`, `bool` outside `{0, 1}`);
3. a group wire type (3 or 4) — proto3 has none;
4. tags in decreasing order (the sequence must be non-decreasing);
5. a repeat of a known, non-repeated tag — `records` (set tag 4) is the only
   repeated field in the grant plane;
6. a known tag carrying the wrong wire type for its declared type;
7. — (unknown tags are exempt from 2, 5 and 6: they are accepted, may repeat,
   and may carry any of the four legal wire types);
8. a truncated or overrun frame, trailing bytes after the last field, or a
   field key above the wire grammar's ceiling — a key varint above
   `u32::MAX`, equivalently a tag above 2^29 − 1, protobuf's own
   field-number ceiling. (Added 2026-08-13, the post-cut review's F1: the
   production reader is structurally bounded there, so a second
   implementation without the bound reads signed bytes every Rust seat
   refuses.)

**Rule 4 is a deliberate dialect, and must be implemented rather than
inferred.** Protobuf does not require ascending field order, so an
implementation derived from the protobuf specification alone will accept
reordered fields and diverge from the fleet on bytes every committed vector
agrees with. It is required here because a field set then has exactly one legal
spelling. The choice is recorded in ADR 0029 decision 1's amendment, with its
reasoning: loosening this later is a single reader-first rollout, while adding
it later would arrive as a new profile per class.

The scan descends one level from set tag 4 into the `GrantRecord` wrapper, so
the framing pinned above — payload at tag 1, signature at tag 2, in that order —
is enforced, not merely documented. It does NOT descend into a record's
`binding` bytes (record tag 6): `proxenos-grants` owns that plane under a
strictly stronger rule. It does NOT scan the unsigned outer `GrantRecord` /
`GrantSet` envelope — a courier could substitute the whole file regardless,
so that framing carries no signer intent for a scan to defend. (The committed
unknown-field artifacts are a different case, not an example of this: their
unknown fields sit INSIDE the signed payloads, and rule 7's unknown-tag
latitude is what admits them.)

**Failure granularity is part of the contract.** A fault in the set payload's
own bytes — its tags, or a tag-4 field's length prefix — is a hard error and the
whole set refuses. A fault INSIDE a wrapper body drops exactly that record,
joining the individually unverifiable ones in the dropped count, and the rest of
the set installs. The asymmetry is deliberate: revocation is by omission, so a
set that cannot install cannot deliver revocations, and refusing outright would
strand a seat on its previous set with the grant an operator was revoking still
live. Dropping is fail-closed — a dropped record is more revoked, never less.
Neither reading of an ambiguous wrapper is honoured, including the one a
last-wins parser produces. The drop granularity covers the DECODE layer too
(clarified 2026-08-13, the Sol post-cut review's finding 1): a wrapper body
the record decoder cannot decode drops exactly the same way, so a conforming
verifier reads the container with tag-4 bodies OPAQUE and decodes each
record individually — never with an eager recursive container decode, which
converts a wrapper-body fault into a whole-set refusal (prost's
nested-message decoding is exactly such an eager decode; the
`grant-set-v1-with-undecodable-record` artifact below pins this from
committed bytes).

Every acceptance vector is produced by an already-canonical encoder, so **the
acceptance vectors alone cannot prove conformance to this section** — an
implementation that emitted, say, reordered fields would agree with every one
of them and still be non-conforming. The frozen canonical-encoding artifacts
below close that gap (ratified 2026-08-13; the phase-1 PRD's resolved matrix
decision): committed hostile encodings a conforming implementation must refuse
or drop exactly as specified.

### Frozen canonical-encoding artifacts

The committed counterpart of §"The canonical wire language" (ratified
2026-08-13). These three stems have the same three-file shape, are cut once,
frozen, and excluded from every regeneration path, like the max-version
family below. Unlike that family, every `-sig.bin` here is a **valid**
RFC 6979 signature over the class or set label followed by the mutated
payload — validity is load-bearing: it proves the required result comes from
the wire scan, which runs after signature verification, never from a
signature error.

| Stem | Exact construction | Required result |
|---|---|---|
| `grant-ssh-admission-v1-nonminimal-varint-refused` | The exact `grant-ssh-admission-v1` payload with the field-1 value varint re-spelled, so the field's bytes read `08 81 00` where the canonical spelling is `08 01` (rule 1) — a pure one-mutation derivative, same `grant_id`; re-signed under the SSH-admission v1 label | Record verification returns `NonCanonicalWire` after signature verification; a bare prost decode accepts the bytes with known-field semantics equal to `grant-ssh-admission-v1` |
| `grant-set-v1-reordered-fields-refused` | The exact `grant-set-v1` payload with the whole tag-3 field emitted before the whole tag-2 field, all field bytes otherwise unchanged (tag order 1, 3, 2, 4, 4, 4, 5, 6, 7 — rule 4); re-signed under the set v1 label | Set verification returns `NonCanonicalWire` after signature verification; the whole set refuses and nothing installs |
| `grant-set-v1-with-duplicated-tag-record` | A validly signed v1 outer set with the same non-record fields as `grant-set-v1`; its records are exactly `grant-ssh-admission-v1.bin`, then a mutant record whose payload otherwise follows the admission manifest but has `grant_id = "vector-grant-ssh-admission-duplicated-tag"` and appends the four bytes `50 00 50 01` after the tag-8 field (tag 10 twice, `false` then `true` — rule 5), validly re-signed under the admission v1 label | The set is accepted with the v1 record retained, the mutant dropped, and `dropped_unverifiable = 1`; prost alone reads the mutant last-wins as `human_in_loop = true` where a first-wins reader sees `false` |

Rule 4's stem is the load-bearing one: it is the deliberate dialect an
implementation derived from the protobuf specification alone will get wrong
(see above), and no acceptance vector can catch it. The duplicated-tag stem
deliberately sits inside a valid set, pinning the drop granularity: a fault
inside a wrapper body drops exactly that record while the set — and its
revocations — still install. Its mutant carries a distinct `grant_id` for the
same reason the mixed-version set's records do: reusing the v1 id would
exercise the duplicate-id rule and drop both copies. The appended `50 00` is
a wire-explicit default — legal under the scan, which polices spelling, not
default elision; the repeat alone is what refuses.

Provenance mirrors the binding refusal trio
(`binding_refusal_vectors_are_executable` in `proxenos-grants`), not the
max-version family: each stem is re-derived from the committed acceptance
artifacts — a byte splice for the two refusal stems, the specified mutant
construction for the mixed set — and byte-compared BEFORE the exact verifier
result is asserted, in both the handwritten reference derivation and the
default freeze gate. A deliberate regeneration of the acceptance vectors
therefore fails these derivations loudly, forcing a conscious re-cut instead
of silent drift. No regeneration path writes them. The production mint seams
cannot produce the two refusal stems (their encoders are canonical by
construction); the mixed set's outer wrapper is deliberately the one hostile
artifact the production set seams CAN produce end-to-end — the mutant's
payload-level fault is invisible to wrapper-level mint checks, which is
itself part of the hazard being pinned.

### The frozen decode-granularity artifact

One stem (added 2026-08-13, closing the Sol post-cut review's finding 1),
same three-file shape, cut once, frozen, excluded from every regeneration
path — under the canonical-encoding stems' re-derivation regime, with a
**valid** signature (the drop must come from the decode layer, never a
signature error):

| Stem | Exact construction | Required result |
|---|---|---|
| `grant-set-v1-with-undecodable-record` | A validly signed v1 outer set with the same non-record fields as `grant-set-v1`; its records are exactly `grant-ssh-admission-v1.bin`, then the three-byte wrapper body `0A 05 78` (well-framed at set tag 4; inside it, wrapper tag 1's length prefix claims five bytes with one present — an exact inner truncation), then `grant-ssh-signing-v1.bin` | The set is accepted with BOTH valid records retained in order and `dropped_unverifiable = 1`. An eager recursive container decode fails outright on these bytes — the hazard pin — proving a conforming verifier judges record bytes per-record |

The malformed wrapper sits BETWEEN the two valid records deliberately:
accepting the set is not enough — parsing must resume after the fault with
index bookkeeping intact, or the second valid record silently vanishes. The
truncated body also cannot carry a `grant_id`, so the artifact
simultaneously pins that a malformed wrapper never participates in
duplicate-id handling ("drops exactly that record" means exactly that).

### Frozen evergreen version-refusal artifacts

These three stems also have the same three-file shape. They are cut once,
frozen, and excluded from every regeneration path after A3:

| Stem | Exact construction | Required result |
|---|---|---|
| `grant-ssh-admission-version-max-refused` | Otherwise follows the admission manifest above, but has `format_version = 4_294_967_295` (`u32::MAX`), `grant_id = "vector-grant-ssh-admission-version-max-refused"`, and a `-sig.bin` of exactly 64 zero bytes | Record verification returns `UnsupportedVersion` before signature parsing or verification |
| `grant-set-version-max-refused` | Matches the non-version fields of `grant-set-v1` and embeds the exact three full v1 record files named there, in the same order, but has set `format_version = 4_294_967_295` and a `-sig.bin` of exactly 64 zero bytes | Set verification returns `UnsupportedVersion` before signature parsing or verification |
| `grant-set-v1-with-version-max-record` | A validly RFC-6979-signed v1 outer set with the same non-record fields as `grant-set-v1`; its record order is exactly `grant-ssh-admission-v1.bin`, then `grant-ssh-admission-version-max-refused.bin` | The set is accepted with the v1 record retained, the max-version record dropped, and `dropped_unverifiable = 1` |

Version `0` (protobuf's absent/default scalar) and `u32::MAX` are permanently
unassignable in both the record and grant-set version namespaces. The max value
therefore gives the current production verifier an evergreen unsupported input;
unlike a v2 refusal fixture, its required result cannot become stale when one
class later adopts v2. In both max-version payloads, field 1 is the exact six
bytes `08 FF FF FF FF 0F` (tag 1 followed by canonical protobuf `u32::MAX`).
The v1 and max-version records in the mixed set
deliberately have distinct `grant_id`s. Reusing the v1 id would exercise the
duplicate-id rule, which drops every copy, instead of proving the compatibility
contract that an unsupported nested record drops without blocking set
installation. Real migrations are stricter: after readers land, one later set
atomically omits the old record and inserts the new-profile replacement under
a distinct id. Semantically equivalent old/new records MUST NOT overlap even
under different ids, because independently spendable counted records can double
the intended budget. Mixed profiles are permitted only for genuinely distinct
authorizations.

Every version-refusal and mixed-version `-payload.bin` is the exact payload
carried by its matching full `.bin`. For the two version-refusal stems, that
means the zero signature remains outside the payload as wrapper tag 2; it is
not part of the signed payload bytes. (The canonical-encoding stems above
state their own `-sig.bin` rule: theirs are valid signatures.)

The max-version refusal payloads are intentionally constructed by the
independent handwritten reference encoder, not by
`grant_record_signing_bytes` or `grant_set_signing_bytes`: those production
mint seams correctly stamp the selected mint-current profile and must not gain
a test-only version override. An accepted historical profile returns
`ProfileNotMintCurrent` (`profile_not_mint_current`); the fixture path must
never weaken that production guard merely to manufacture a negative artifact.
The default Rust gate decodes the committed **version-refusal** wrappers and
exercises the production verifier to the exact result above; it does not
re-mint those frozen negative inputs. (The canonical-encoding stems run under
the opposite, re-derivation regime specified in their own section — their
hazard is drift, and the version stems' is a weakened production guard.)

A3 commits no v2 grant bytes and assigns no v2 binding encoding, signature
label, or set semantics. In-code tests may construct private synthetic v2
profiles and labels to rehearse launch-v1 `UnsupportedVersion`, nested-record
dropping, and transition/retirement mechanics, but those values are
nonnormative, test-only, and never golden vectors. A real per-class v2 cut
defines its label, binding semantics, acceptance artifacts, and reader-first
rollout together. A set v2, if ever needed, is a separate decision and cut;
record-profile growth does not imply it.

### Provenance and regeneration boundary

Before A3 commits any bytes, the default integration test
`../grant_vector_reference.rs` MUST derive the protobuf wire encoding manually
from this manifest and compare every `*-payload.bin` and full `.bin`
byte-for-byte. Its reference builder uses handwritten key, varint, and
length-delimited construction and literal domain labels/scalars: it MUST NOT
import `prost`, a generated schema, a project message type, or a project codec.
It may use the existing `p256` dev dependency only to sign/verify bytes already
derived independently. It also checks that each `*-sig.bin` is exactly the
signature carried by its full artifact.

**The derivation must also implement §"The canonical wire language" above, not
only the encoding.** A conforming verifier both decodes and scans, so a
derivation that reproduces bytes while accepting ambiguous ones validates half
of what a second implementation has to get right — and the half it skips is the
half no acceptance vector can catch. Two consequences of the isolation rule
follow, and they are the reason this is harder than it reads:

- The production scan walks bytes with `prost::encoding`'s `decode_key`,
  `decode_varint` and `encoded_len_varint`. The reference implementation may not,
  so it must hand-roll varint **reading** as well as writing. That is the point:
  a scan borrowing prost's reader cannot catch a bug in prost's reader.
- Minimality is a property of the *encoding*, not of the decoded value, so a
  reference reader that decodes a varint without measuring how many bytes it
  consumed cannot check rule 1 at all. Measure the consumed length and compare
  it against the minimal length of the value recovered.

At the A3 cut, the default `format_freeze_table` gate separately rebuilds all
launch-v1 semantic inputs through the production Rust API, reconstructs the
RFC-6979 signatures, cryptographically verifies every accepted artifact,
checks every expected refusal/result above, and compares all committed bytes.
Thus the implementation that produces the vectors is not the only
implementation judging its encoding.

When a class later advances its mint-current profile, the same change MUST move
that class's v1 stems out of the production-mint rebuild/write path before the
current-profile switch. During the compatibility interval, their committed
bytes remain reader-acceptance fixtures and continue through the handwritten
byte derivation plus production verifier; they are never re-minted through a
historical-profile bypass. The new profile adds its own semantics, label,
acceptance artifacts, and current-profile mint rebuild in that deliberate cut.
A set-profile transition follows the same rule independently.

At an eventual reader-retirement cut, the old bytes remain frozen and the
handwritten derivation/signature checks remain. The current-production result
is deliberately changed to refusal after the old entry leaves `SUPPORTED_*`;
a record's exact result follows the resolver (`UnsupportedProfile` while its
version remains known for another class, otherwise `UnsupportedVersion`), and
an old set version returns `UnsupportedVersion`. A test-local historical
profile table may retain executable compatibility evidence, but production
assembly, verification, minting, and regeneration must not regain the retired
entry. This two-step migration preserves old-reader coverage without making an
old profile mintable forever.

Once implemented, the ordinary regeneration path may write only the four
launch-v1 acceptance stems and the two unknown-field acceptance stems named
above while their profiles are mint-current. A later profile cut freezes the
affected old stems as described above and adds only that cut's named current
stems. No regeneration path may mint an accepted historical profile. It MUST
NOT write `grant-ssh-admission-version-max-refused`,
`grant-set-version-max-refused`, `grant-set-v1-with-version-max-record`,
`grant-ssh-admission-v1-nonminimal-varint-refused`,
`grant-set-v1-reordered-fields-refused`,
`grant-set-v1-with-duplicated-tag-record`, or
`grant-set-v1-with-undecodable-record`; those seven are executable frozen
history, like the retained cert refusal families.

## The confirmation-words fixture (gortyn/1.1, ADR 0030 decision 4 as amended)

`confirmation-words-v1.json` — the cross-language contract for the
human-confirmation rendering: the humanhash 256-word list (upstream
`DEFAULT_WORDLIST`, <https://github.com/zacharyvoase/humanhash>,
Unlicense/public domain) plus derivation vectors, computed INDEPENDENTLY of
the Rust implementation (a python derivation from the same spec), so the two
check each other the way the UCD fixture checks the scalar rule. The
construction: SHA-256 over `proxenos-confirmation-words-uuid-v1\0 || uuid`
(the domain prefix is load-bearing — a future second rendering is a new
label, never a silent construction change); the first 4 digest bytes each
index the list; hyphen-joined. Consumed by
`confirmation_words_match_the_committed_fixture_exactly` Rust-side and by
the Swift implementation (the SAME file). Committed data — never written by
`regenerate_golden_vectors`.

`confirmation-words-keybinding-v1.json` — the second rendering family
(gortyn/1.1 session F): SHA-256 over
`proxenos-confirmation-words-keybinding-v1\0 || endpoint_id ||
capability_pubkey` (both raw 32 bytes, endpoint first; fixed width, so no
length framing), the first **8** digest bytes indexing the SAME shared
256-word list — committed once, in the uuid fixture above, and deliberately
not restated (a rendering family is a new label reusing the list, per d4 as
amended). 8 words, not 4: this family exists for the key-substitution
residual ADR 0030's approval surface records, so the rendering carries 64
bits against a keypair-grinding composer where the uuid family's 32 suffice
for display consistency. Vectors independently derived (python, same
discipline); the swapped-halves pair pins the concatenation order. Consumed
by `key_binding_words_match_the_committed_fixture_exactly` Rust-side; the
phone half (rendering beside key-change rows) rides the next phone
increment against this same file. Committed data — never written by
`regenerate_golden_vectors`.

## The voucher family (byzantion/10.1, ADR 0028 — live pins)

The relay-entitlement voucher: the fourth `LABEL || payload` root-signed family
(P-256/RFC 6979 deterministic, its own `proxenos-relay-voucher-v1\0` label). Its
ISSUER is the shared `VECTOR_SIGNING_SCALAR` (the same signer as every other
vector); its SUBJECT is a DISTINCT fixed mesh root (`VECTOR_VOUCHER_ROOT_SCALAR`)
— the inverted trust direction (the signer is NOT the key the artifact names).

| File | Contents |
|---|---|
| `voucher-issuer-pub.sec1` | The Proxenos issuer's 65-byte uncompressed SEC1 public key — what a relay PINS to verify vouchers (not the entitled mesh root, which is payload data) |
| `voucher-payload.bin` | The bare signed-over `RelayVoucherPayload` (the signature covers `VOUCHER_DOMAIN_LABEL \|\| payload` — the label is NOT in this file) |
| `voucher-sig.bin` | The 64-byte `r\|\|s` P-256 issuer signature over the labeled message |
| `voucher.bin` | The full encoded `RelayVoucher` (161 bytes → a ~215-char base64url token) |
| `voucher-basic-payload.bin` | The BASIC tier's payload (release-readiness T8.4; `VOUCHER_TIER_BASIC = 2` under the same v1 label): the same issuer, root and window as `voucher-payload.bin`, so the two differ in the tier byte only |
| `voucher-basic-sig.bin` | The 64-byte `r\|\|s` issuer signature over the labeled BASIC payload |
| `voucher-basic.bin` | The full encoded BASIC `RelayVoucher` (161 bytes) |

`voucher_golden_vectors_pin_the_encoding` (default gate) byte-compares a fresh
rebuild against the PREMIUM files and verifies the committed voucher against the
committed issuer under the fixed clock; `basic_voucher_golden_vectors_pin_the_encoding`
does the same for the BASIC files, and checks the one-byte difference. Each
committed voucher verifies on its own tier's verifier and is refused
`unknown_tier` by the other one (ADR 0028 binding rules 13 and 14).

### The canonical wire language does NOT yet apply here — deliberately

The grant plane is wire-scanned at verify (see "The canonical wire language"
above): one field set, one legal spelling. The voucher plane is **not**, and a
second implementation must not infer the rule from the grant section.

The hazards are identical, because the format is the same shape in the same
crate under the same decoder. `RelayVoucherPayload.tier` (tag 3, `uint32`) is
the exact analogue of a grant record's `class`: `VOUCHER_TIER_PREMIUM` is 1, and
`verify_voucher` compares `tier != VOUCHER_TIER_PREMIUM` against the *decoded*
value, so a minimal five-byte varint of `0x1_0000_0001` truncates to 1 and reads
as PREMIUM (and `0x1_0000_0002` truncates to 2 and reads as BASIC, at
`verify_basic_voucher`'s `tier != VOUCHER_TIER_BASIC`). Only an issuer signature
makes such a payload verify, so the tiers still never cross: the decoded value
is what each verifier compares, and it is one value. Non-minimal varints, last-wins duplicate tags, and group wire types are
all accepted here too. `RelayVoucher` is additionally decoded whole from
attacker-controlled bytes (`decode_token` — the Bearer token a seat presents),
which the grant containers are not.

None of that is exploitable: minting requires the pinned issuer key, and
container ambiguity buys a presenter nothing, since they already choose which
token to present. The reason the rule is unenforced is that it would buy
nothing today — there is exactly ONE implementation of voucher verification
(`proxenos-agora`'s gate; `ee/` mints), and the Apple rail creates no second one
because subscribe-bind is fixed-width concatenation with no protobuf at all.
Encoding latitude only becomes divergence when a second implementation reads it.

**Trigger to enforce:** a second implementation of voucher verification or
minting — a non-Rust relay gate, an independent conformance derivation like the
grant plane's, or a third party issuing/validating vouchers. At that point apply
the eight rules above to `RelayVoucherPayload` and to the `RelayVoucher`
container.

Two facts that make this cheap to do later, recorded so the next reader does not
have to re-derive them. First, it is a **pure acceptance narrowing**: every live
voucher was produced by our own canonical encoder, so a scan refuses nothing
that exists — the committed fixtures here included. Second, the ordering is not
symmetric with the grant plane's: the voucher is the Bearer token every seat
presents to a live relay, so enabling a new refusal path is a fleet-access risk
where the grant plane had no production consumer at all. Scan the live vouchers
first, then enable — not the reverse.

Tracked as `docs/future/0070`.

## The relay-registration family (release-readiness T8.4, ADR 0028 decisions 14 and 18 — live pins)

The root's proof-of-possession for a BASIC relay registration: subscribe-bind's
fixed-width shape with the ACTION bound in the signed bytes,
`RELAY_REGISTRATION_DOMAIN_LABEL || action (1 byte) || nonce (32) ||
root_pub_sec1 (65)`. Signed BY the mesh root (the fixed
`VECTOR_VOUCHER_ROOT_SCALAR`) over the fixed nonce `0xa1..=0xc0`, RFC 6979
deterministic. Ephemeral, so each vector is the signing bytes plus one
signature.

| File | Contents |
|---|---|
| `relay-registration-root-pub.sec1` | The signing mesh root's 65-byte SEC1 public key |
| `relay-registration-{register,renew,delete}-signing-bytes.bin` | The exact message for each action (action bytes 1, 2, 3) |
| `relay-registration-{register,renew,delete}-sig.bin` | The root's 64-byte `r\|\|s` signature over that action's bytes |

`relay_registration_golden_vectors_pin_the_layout` byte-compares a rebuild of
each action against the files and verifies each committed signature;
`relay_registration_signatures_never_cross_actions_or_families` checks every
ordered pair: a signature verifies over its own action's bytes only, and never
as a subscribe-bind proof over the same nonce and root.

## The connect-token composite (release-readiness T8.4, ADR 0028 decision 12 — live pins)

What a seat presents to a free relay: an UNSIGNED `RelayConnectToken`
container (`format_version = 1` at tag 1, the encoded `RelayVoucher` at tag 2,
the encoded `DeviceCert` at tag 3), carried as base64url without padding. Tag 1
is a varint here and length-delimited in `RelayVoucher`, so neither token
decodes as the other. The length cap (`CONNECT_TOKEN_MAX_LEN`, N8) is checked
before any decode. A paid relay's bare voucher token has its own cap of the same
value (`VOUCHER_TOKEN_MAX_LEN`), checked by `decode_token` before its base64 step.

The composite is a coherent admission: a BASIC voucher for the v3 vector root
(`root-pub.sec1`), issued by the fixed `VECTOR_CONNECT_ISSUER_SCALAR`
(`0xc1..=0xe0`), beside the committed `cert-v3.bin`, at the v3 clock
`VECTOR_NOW`.

| File | Contents |
|---|---|
| `connect-token-issuer-pub.sec1` | The composite voucher's issuer public key (the BASIC pin a free relay would hold) |
| `connect-token.txt` | The base64url token (599 characters), no trailing newline |

`connect_token_composite_vector_pins_the_container` byte-compares a rebuild
against `connect-token.txt`, checks the carried cert is `cert-v3.bin` byte for
byte, and runs the four admission checks on the committed token: the voucher on
the BASIC path, the cert under the voucher's root, and a PREMIUM gate's refusal.

## The v2 family (refusal fixtures — frozen, never regenerated)

Superseded at gortyn/1.1 (ADR 0030): the v3 verifiers refuse every file
below naming the version (`v2_vectors_are_executable_refusal_fixtures`).

| File | Origin |
|---|---|
| `cert-v2-payload.bin` / `cert-v2-sig.bin` / `cert-v2.bin` | byzantion/5.1 — the v2 cert A (`proxenos-device-cert-v2\0`-labeled signature, `format_version = 2`) |
| `snapshot-v2-1.bin` / `snapshot-v2-2.bin` / `snapshot-v2-empty-relays.bin` | byzantion/5.1 — the three v2 snapshot shapes (first-ceremony, re-mint, LAN-only) |
| `swift-v2-root-pub.sec1` | byzantion/5.2, layer 2 — the SWIFT-produced v2 fixture's software P-256 public key |
| `swift-v2-cert-signing-bytes.bin` / `swift-v2-cert-sig.bin` | byzantion/5.2, layer 2 — v2 SIGNING BYTES (`CERT_DOMAIN_LABEL \|\| payload`) + the CryptoKit signature, built on-simulator; reassembled under the retained v2 label constant for the refusal check |
| `swift-v2-cert-cap-signing-bytes.bin` / `swift-v2-cert-cap-sig.bin` | byzantion/5.2, layer 2 — the capability-slot-bearing v2 fixture |
| `swift-v2-snapshot-2.bin` | byzantion/5.2, layer 2 — the epoch-2 relay-bearing v2 snapshot |

## The v1 family (refusal fixtures — frozen, never regenerated)

| File | Origin |
|---|---|
| `cert-payload.bin` / `cert-sig.bin` / `cert.bin` | byzantion/1.5 — the v1 cert A (unlabeled signature, `format_version = 1`) |
| `snapshot-1.bin` / `snapshot-2.bin` | byzantion/1.5 + 2.3 — the v1 epoch-1/2 pair (their era's install-iff-greater rollback fixtures) |
| `snapshot-4.bin` | byzantion/3.3 — the v1 epoch-4 re-key shape |
| `swift-root-pub.sec1` | Layer 2 — the SWIFT-produced fixture's software P-256 public key |
| `swift-cert-payload.bin` / `swift-cert-sig.bin` | Layer 2 — built on-simulator through the OLD (v1) mesh-cert-ffi shim |
| `swift-cert-cap-payload.bin` / `swift-cert-cap-sig.bin` | Layer 2 (byzantion/3.3) — the capability-slot-bearing v1 fixture |
| `swift-snapshot-2.bin` | Layer 2 (byzantion/2.3) — the v1 epoch-2 snapshot built through the old shim |

The `swift-v3-*` fixtures (the live byte-compare arms, RESTORED at the phone
increment) are produced by the operator-run Swift suite
(`produceSwiftFixture`, `PROXENOS_FIXTURE_OUT_DIR` pointed at this
directory), never faked from Rust.

`golden_vectors_pin_the_v3_encoding` (default gate) byte-compares a fresh
rebuild against the v3 files and verifies/admits the committed artifacts under
`VerifierPolicy::Production` — pinning the v3 encoding, including against
future prost upgrades. The Swift suite (CI's `ios` lane) consumes the v3 files:
it verifies `cert-v3-sig.bin` over `CERT_DOMAIN_LABEL_V3 || cert-v3-payload.bin`
via CryptoKit against `root-pub.sec1`.

**The committed bytes are the contract.** Regenerate only on a deliberate
vector change. This writes only the v3 + envelope + voucher (PREMIUM and
BASIC) + subscribe-bind + relay-registration + connect-token families; the
grant family has its own **separate** `regenerate_grant_vectors`
runner in the same test binary, writing only the six launch-v1 grant stems
permitted by the manifest above — never any of the seven frozen stems
(three max-version + three canonical-encoding + the decode-granularity stem;
those are written once by the reference binary's refuse-if-exists
`write_frozen_grant_stems_once`). The
split is deliberate: a grant re-cut must not silently rewrite the other four
families, and vice versa.

The four non-grant families regenerate in place:

```
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_golden_vectors -- --ignored
```

**A grant re-cut is a CEREMONY, never an in-place write** — the provenance
section requires the independent derivation to agree with the encoder BEFORE
committed bytes move, so candidates are staged out-of-repo and reconciled
first (the discipline the original cut ran):

```
# 1. STAGE — a fresh, empty, out-of-repo directory. Run BOTH stagers: the
#    reconciliation judges the full corpus, so the frozen stems are staged
#    too even when only the live stems are being re-cut.
export PROXENOS_GRANT_VECTOR_DIR=/tmp/grant-stage
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_grant_vectors -- --ignored
cargo test -p proxenos-mesh-cert --test grant_vector_reference \
  write_frozen_grant_stems_once -- --ignored

# 2. RECONCILE — REQUIRED before promotion. The handwritten derivation must
#    match every staged candidate byte-for-byte; the runner refuses the
#    committed directory (a tautology) and any stray or missing file.
cargo test -p proxenos-mesh-cert --test grant_vector_reference \
  reconcile_staged_candidates -- --ignored

# 3. PROMOTE — only after 2 passes: unset the override and write the live
#    stems at their default path, then confirm the promotion against the
#    stage and run the default gates.
unset PROXENOS_GRANT_VECTOR_DIR
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_grant_vectors -- --ignored
```

A frozen-stem change is rarer and stricter: it exists only as a deliberate
manifest amendment, and it promotes **from the stage** — after step 2
passes, byte-compare the UNAFFECTED frozen files in the stage against the
committed tree (RFC 6979 determinism means any difference is a finding, not
noise), then copy only the affected stem's three reconciled files from the
staging directory into `tests/vectors/`. That is exactly how the
decode-granularity stem landed. `write_frozen_grant_stems_once` at the
default path serves only a from-scratch cut: it checks ALL frozen targets
and refuses while ANY exists, so it never writes into a populated
directory — selective promotion is the copy, never the writer. After any
promotion, the default gates — both judges plus the corpus-inventory check
— are the acceptance bar.

The signing scalar is test-only and deliberately public.

## Regenerating the `swift-v3-*` half

Needed whenever a change moves the bytes the shim produces. Run it **once, at
the end of a change set**: `produceSwiftFixture` builds its root with a fresh
`SoftwareSigner()` per run, so unlike the Rust half (fixed scalar, RFC 6979,
fully deterministic) it is **not idempotent** — every run rewrites all NINE
files (the six `swift-v3-*` plus the `swift-grant-v1-*` trio below, which
shares the same run's root) with a new root key and new signatures. Two runs
means two unrelated binary diffs.

No Secure Enclave and no phone are involved; it is an Xcode run on a Mac.

```sh
ios/tools/simulator-tests.sh /tmp/pxfix          # a work dir that does not exist yet (an existing one is refused)
cp /tmp/pxfix/fixture/* crates/proxenos-mesh-cert/tests/vectors/
ios/tools/simulator-tests.sh                     # again, over the new files
```

**The first run is expected to fail** when the bytes moved — the reason you
are regenerating: `swiftSetRebuildsThroughTheCurrentWrapperByteExact` rebuilds
the committed `swift-grant-v1-*` trio through the current wrapper, so it goes
red on exactly the staleness being fixed, while `produceSwiftFixture` writes
the new fixture to the work dir all the same. Copy only when that test is the
first run's ONLY failure; any other red is a real one. The second run, over
the copied files, is the acceptance: every test passed, zero skipped.

The script builds the shim first (the Swift suite links it), wires
`PROXENOS_VECTORS_DIR` and `PROXENOS_FIXTURE_OUT_DIR` into the `.xctestrun`
(plistlib, the `ProxenosRootTests` target found by name: PlistBuddy did not
persist the edit), runs the suite, and fails on any skipped test. The fixture
lands in the work dir, never here: `produceSwiftFixture` writing into this
directory would race `swiftSetRebuildsThroughTheCurrentWrapperByteExact`,
which reads four of the same files in the same parallel run.

**The trap — read this before trusting a green run by any other route.**
Passing the variables as `TEST_RUNNER_PROXENOS_FIXTURE_OUT_DIR=…` on the
`xcodebuild test` command line does **not** reach an app-hosted test process
(that prefix is for the XCUITest runner). The fixture and vector tests are
`@Test(.enabled(if: … != nil))`, so they SKIP, and the run reports success
with exit 0. A green `xcodebuild` is therefore not evidence the fixtures were
produced; the script's zero-skip verdict is. After the copy, confirm with
`git status` that all nine `swift-*` fixture files (six `swift-v3-*` + the
`swift-grant-v1-*` trio) actually moved.

Finally, re-run the Rust gate: `golden_vectors_pin_the_v3_encoding`,
`swift_v3_capability_fixture_is_byte_identical_and_production_valid`, and
`swift_grant_v1_set_is_byte_identical_and_production_valid` are what prove
the two halves still agree.

## The `swift-grant-v1-*` trio (gortyn/1.1 Chunk E — additive)

The grant plane's Swift-produced conformance fixture, written by the SAME
`produceSwiftFixture` run as the `swift-v3-*` files (one software root per
run — `swift-v3-root-pub.sec1` is this set's authority key). Three files,
the corpus stem shape, names deliberately OUTSIDE the `grant-*` inventory
glob (the corpus check still pins exactly thirteen stems / 39 files):

| File | Contents |
|---|---|
| `swift-grant-v1-set-signing-bytes.bin` | The set SIGNING BYTES verbatim (`proxenos-grant-set-v1\0 \|\| payload`) as the shim returned them — Swift stays marshaling-dumb |
| `swift-grant-v1-set-sig.bin` | The 64-byte raw `r\|\|s` CryptoKit signature over them |
| `swift-grant-v1-set.bin` | The assembled `GrantSet` a fleet seat would install |

The set carries the three launch-v1 acceptance records rebuilt on-simulator
from the SHARED `GrantVector` literals (ios/ProxenosRoot/ProxenosRootTests/
GrantVectorTests.swift — the same literals the read-only conformance arms
byte-compare against the frozen corpus), each signed by the run's software
root through the FFI's structured-fields builders. Set fields mirror the A3
manifest's affirmative values — `seq = 23`, `issued_at_unix =
1_800_000_123`, `refresh_interval_secs = 86_400` — with two deliberate
differences from `grant-set-v1`: NO `scope_device_uuid` (structurally
inexpressible on the phone ABI — one set per fleet), and the records in the
phone engine's canonical byte-sort by grant id rather than the A3 set's
class order.

The default Rust gate
(`swift_grant_v1_set_is_byte_identical_and_production_valid`) reassembles
the committed halves byte-identically, verifies the set under the
production verifier for BOTH manifest seats (no scope = fleet-wide — the
committed scoped set refuses the neighbour, this one accepts it), and
byte-compares each embedded record payload against the committed
`grant-*-v1-payload.bin` — the echo-only contract pinned from committed
files on both sides.
