# proxenos-root-ceremony

The root phone's ceremony logic, pure. From a ceremony request's bytes and the
phone's own baseline it computes what the iOS root app computes before any
signature. The Android root app uses it from its first build
([`docs/prds/android/README.md`](../../docs/prds/android/README.md), session S1);
the iOS app keeps its Swift (`ios/ProxenosRoot/`) until a later decision moves it.

No I/O, no clock, no randomness, no `unsafe`, no FFI: the caller passes the
request bytes, the baseline, the time and the allocated ids. Signing, the JNI
entry points and the staged signing plan are session S4's.

## What it holds

| Area | Public items | Ported from |
|---|---|---|
| The version-5 request decode | `decode_request`, `CeremonyRequest`, `RequestError`, `petname_error`, `grant_id_error` | `CeremonyRequest.swift` |
| The replay ledger's key | `canonical_digest` | `CeremonyRequest.canonicalDigest` |
| The phone's record and its anchor, as JSON | `Baseline`, `BaselineAnchor` (`regression`, `advanced`), `baseline_to_json` / `baseline_from_json`, `anchor_to_json` / `anchor_from_json` | `Baseline.swift` |
| Both diffs | `MembershipDiff::compute`, `GrantDiff::compute` (reissue pairing by `reissue_key`) | `MembershipDiff.swift`, `GrantDiff.swift` |
| The approval rows | `GrantCard` (the render fixture's rows), the set-level rows and `approve_title`, the membership and new-member copy, `BaselineHealth`, `approval_screen` (every entry in the iOS screen's order) | `GrantDiff.swift`, `ApprovalRows.swift`, `MembershipRows.swift`, `NewMemberCopy.swift`, `ApprovalCopy.swift` |
| The engine's pure part | `preflight`, `recovery_baseline`, `CeremonyError` (every text, the sign-only ones included) | `CeremonyEngine.swift` |

Rules with a Rust implementation are called, never copied: the relay set rule,
the device-uuid and grant-id grammars and the frozen grant-v1 scalar rule
(`proxenos-mesh-cert`); the binding types, codecs and class ceilings
(`proxenos-grants`). Every decoded grant record is also built through
`encode_binding` and `grant_record_signing_bytes`, so the screen never shows a
record the signer would refuse.

## The decode, against iOS

The refusal ORDER and TEXT are iOS's: the first refusal is the one the approver
reads. `tests/table/messages.rs` holds every refusal's text as Swift 6.4.2 printed
it. iOS parses JSON with Foundation's `JSONDecoder`; this crate with serde_json.
Measured on 2026-12-16 with Swift 6.4.2 (macOS 27.2 Foundation); each row is a
test in `tests/table/decode.rs`:

| Input | iOS | This crate |
|---|---|---|
| A key named twice in one object | the first value wins | refused, `RepeatedKey` (the operator's ruling; owed `release-readiness/t10/02` asks iOS to refuse too) |
| `5.0`, `5e0`, `1e3` or `-0` where an integer belongs | read as 5, 5, 1000, 0 | refused as malformed, as every float literal is (serde_json can round a fraction to an integer; ruling rr-android-s1-float-1) |
| An integer above `u64::MAX`, a fraction, a negative for an unsigned field | refused | refused |
| A string where a number belongs, a number where a string belongs | refused | refused |
| `null` for an optional field | absent | absent |
| `null` for `version`, `ceremony_id`, `installed_epoch`, `existing`, `new`, `relays` | that field's named refusal | the same |
| `"grants": null` | refused, "missing" | the same |
| An unknown key outside the grant block | ignored | ignored |
| Under such a key, arrays nested more than 126 deep | read to 511 deep, refused at 512 | refused as malformed |
| Under such a key, `1E400` or a raw control character in a string | ignored | refused as malformed |
| An unknown key inside the grant block | refused by name | the same |
| Two refused keys in one grant-block object | the first in hash order, which differed in each of four launches | the first in document order |
| A trailing comma | accepted | refused as malformed |
| A leading UTF-8 byte-order mark | skipped | skipped |
| A UTF-16 file (either byte order) | read | refused as malformed |
| A UTF-32 file | refused | refused |
| A lone surrogate escape, text after the value | refused | refused |
| An encoded binding over `GRANT_MAX_BINDING_BYTES` (4096) | accepted at import, refused at sign (read from the source, not measured) | refused at import, `MintRefusesGrant` (owed `release-readiness/t10/03` asks iOS to refuse at import) |
| `/`, `@`, `[`, `]` or `:` with a combining mark in an endpoint host | not found by the check, which compares Characters (its comparisons measured, not a whole decode), so accepted | compared as scalars, so refused |
| An IPv6 endpoint host with a zone id (`2001:db8::1%en0`), a group over 4 digits (`00001::`) or a zero-padded IPv4 tail (`::01.2.3.4`) | a literal to `inet_pton` (measured), so accepted | not a literal to Rust's `Ipv6Addr`, so refused |

A malformed file refuses with Foundation's own sentence ("The data couldn’t be
read because it is missing." or "… isn’t in the correct format."); the path
where it failed is carried beside the text, not in it.

## The diffs, against iOS

Two Swift behaviours are carried on purpose. Swift's `String ==` folds
canonically equivalent spellings, so the petname-collision check compares NFC
forms (`a_canonically_equivalent_petname_collides`), and so does the check
for a changed relay URL or region; the grant field rows compare bytes, as
Swift does there. Where Swift searches a dictionary for the
first match (one petname borne by two identities), its order is the
dictionary's hash order, which varies between launches; this crate names the
lowest uuid. A reissue key is a record's signing bytes from the signing
crates, as iOS builds it through the shim.

## The rows, against iOS

The strings are ported, never re-typeset. They are iOS's at `f69999aa`; the
review rework (owed `release-readiness/t9/50`) changes them, and S3 re-ports
them before any app uses this crate. A relay whose region alone changed reads
"Relay changed" with the same URL on both sides, here and on iOS: today's row
does not show a region change, and the rework's does. The render fixture
(`crates/proxenos-grants/tests/vectors/grant-approval-render-v1.json`) is judged
here too: its 5 set-level rows and 6 cards reproduce exactly. A grant card's
rows carry the fixture's emphasis set; the screen around them is
`ScreenEntry`s whose emphasis the view maps to style. iOS shows a `plain`,
`monospace` or `fingerprint` card row as `label: value`, sets every row in a
language with no hyphenation (`zxx`), and lays a fingerprint out by
`fingerprint_chunks`: those are the view's. Counts print as plain digits
(iOS groups them by locale, so the two differ from 1,000). Dates are proleptic
Gregorian UTC; Foundation prints nothing past 5828963-12-20 00:00 UTC
(measured), and neither does this crate.

## The baseline's JSON, against iOS

Compatible, not byte-identical. Swift's `JSONEncoder` (no `.sortedKeys`)
leaves key order unspecified and writes `/` as `\/`; this crate writes keys
sorted and `/` plain. Both use the same key names (Swift's synthesized
`Codable`: `lastSignedEpoch`, `grantID`, the binding as
`{"sshAdmission": {...}}`), write every optional field absent when nil (never
`null`), and read a stored `capability_pubkey` of `""` as no key. Each side
reads the other's output to an equal value: `tests/vectors/*-swift.json` are
Swift's own output, read here by `baseline_json_reads_swift_encoder_output`,
and a scratch build of the app's `Baseline.swift` read this crate's output
for the same three values to equal values on 2026-12-16.

One difference since #1120: the iOS record can also hold `keyHistory`, the
endpoints and capability keys that members gave up, and the iOS review names the
last holder from it. This crate has neither yet: it reads such a record and
writes it back without the history, and `endpoint_readd` compares a new member
only with those that the request removes. The crate also accepts one member's
endpoint as another's capability key, which the iOS app refuses. Session S3 ports
all three, before any app uses the crate.

iOS's rule for loading the stored record (`decodeGuarded`) is not in this crate
yet; session S4 ports it. An unreadable baseline goes to the loss path. A
readable one that regresses against its anchor is an identity event, never
loss. An unreadable anchor does not block the baseline. Until then a caller of
`baseline_from_json` runs `BaselineAnchor::regression` before it uses the value.

A last-signed number of `u64::MAX` is not handled here. Last-signed + 1 is a
plain addition: it panics in a debug build and wraps to 0 in a release build,
where Swift's stops the app (read from the source, not measured). S4 refuses
the number before it calls the crate (`docs/prds/android/README.md`, the
handoff from S1 to S4; owed `release-readiness/t10/04`).

## Tests

`tests/ceremony_table.rs` (one binary) ports the iOS tests named in each
module's header; `tests/ceremony_proptest.rs` decodes generated valid requests,
grants `replace` included. The app composer's own property test is
`app/src-tauri/src/ceremony_proptest.rs`.
