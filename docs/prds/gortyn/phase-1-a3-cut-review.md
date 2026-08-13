# gortyn/1.1 A3 cut review — independent pre-freeze pass

> **Status: REVIEW COMPLETE — TWO BUCKET-B FINDINGS FIXED; A3 VECTORS CUT
> 2026-08-13.** The independent review ran against the stated HEAD. Its
> tag-5/tag-6 and version-ordering fixes and focused tests landed with this
> record. The separate A3 artifact cut has since been executed
> (operator-gated, derivation-first): A3-02 and A3-03 are CLOSED — per-finding
> close texts below — and the cut totals thirteen stems / 39 files under the
> amended manifest (the resolved canonical-encoding matrix decision, plus the
> decode-granularity completion stem from the second post-cut review).
>
> **Run from:** `gortyn/1.1-grant-plane` at `14f79d2` (2026-08-12).
> **Instructions:**
> [`phase-1-a3-cut-review-brief.md`](phase-1-a3-cut-review-brief.md).
> **Read with:**
> [`phase-1-code-security-review.md`](phase-1-code-security-review.md) ·
> [`threat-model-review.md`](threat-model-review.md) ·
> [ADR 0029](../../decisions/0029-factor-signed-grant-records.md).

## Verdict

The field-by-field audit found two new bucket-B format gaps. Contrary to the
prior sweep's inherited claim, `scope_device_uuid` fails open when unknown: a
set scoped to seat A may legally carry a valid record for seat B, and a B-side
verifier that drops the unknown scope tag reads the set as fleet-wide and can
authorize that B record. At the reviewed HEAD, tag 5 had neither a literal wire
pin nor a place in the A3 required-vector list
(`proxenos-mesh-cert/src/grant.rs:312-325,648-657,1130-1144`;
`proxenos-grants/tests/vectors/README.md:77-115`).

`issued_at_unix` also fails open if it is unknown. A pre-field verifier has no
signed freshness input at all, so it cannot apply the freeze defense that a
tag-6-aware verifier can apply; defaulting the known field to zero is not the
same experiment as a verifier that lacks the field and its semantics. At the
reviewed HEAD, tag 6 also had no literal wire pin or explicit required-vector
entry (`proxenos-mesh-cert/src/grant.rs:326-339`;
`proxenos-grants/src/verify.rs:472-482`;
`proxenos-grants/tests/vectors/README.md:77-115`).

There are therefore five record/set fields whose absence makes an old verifier
more permissive: `scope_device_uuid`, `issued_at_unix`, `use_count`,
`human_in_loop`, and `refresh_interval_secs`. The latter three were already
known, have literal wire-tag tests, and appear in the A3 required-vector list
(`proxenos-mesh-cert/src/grant.rs:1980-2137`;
`proxenos-grants/tests/vectors/README.md:97-109`).

Both bucket-B code pins landed in this change, and the bucket-A recipe ambiguity
is closed by an exact manifest. The separate artifact cut still has two
bucket-A deliverables: implement the independent derivation, and commit the
specified acceptance and evergreen max-version refusal/mixed artifacts so the
cross-language gate can execute them.

The binding plane remains deliberately opposite to the record/set plane:
non-default unknown binding fields refuse through decode/re-encode byte equality
(`proxenos-grants/src/binding.rs:513-540`), while an all-default append is
byte-identical to v1 and therefore invisible. Every binding evolution is a new
per-class label, unconditionally.

The missing seat-side `min(signer_declared, locally_configured)` cadence
enforcement is not a finding. It is a ratified bucket-C descope, and it gates the
first production consumer rather than the A3 format cut
(`phase-1-capability-grant-model.md:382-413`; commit `9291402`).

## Version-hardening addendum (2026-08-12)

The first review draft proposed committed v2 refusal files. The follow-up
versioning pass found that expectation had an expiry date: once an adopting
class legitimately accepts v2, the current verifier must advance past
`UnsupportedVersion`, so a golden file requiring that result would become
wrong. Pre-cut, the manifest now reserves `0` and `u32::MAX` permanently in
both version namespaces and uses `u32::MAX` for the record refusal, set refusal,
and mixed-set drop artifacts. Those three stems remain executable against every
future current verifier.

No grant v2 or set v2 bytes are frozen at A3. The in-code private synthetic v2
profiles and labels rehearse launch-v1 error ordering plus transition and
retirement architecture; they are nonnormative and define no future label,
binding, algorithm, or set semantics. A real record v2 is cut per adopting
class after its readers land; the grant-set version remains independent.
The hardened API records reader acceptance in `SUPPORTED_GRANT_PROFILES` and
`SUPPORTED_GRANT_SET_PROFILES`, separately from exactly-one mint state in
`MINT_CURRENT_GRANT_PROFILES` and `MINT_CURRENT_GRANT_SET_PROFILE`. Record
resolution returns `UnsupportedVersion`, `UnknownClass`, then
`UnsupportedProfile` for the three observable failure stages before signature
parsing; while registered, an accepted historical profile remains
verifiable/assemblable but new mint or signing-byte construction returns
`ProfileNotMintCurrent`
(`profile_not_mint_current`). The rollout/retirement rules, atomic distinct-id
replacement rule, and rejection of generic critical extensions or a
payload-selected algorithm live in ADR 0029 decision 10 and the phase-1 PRD's
matching locked decision. In particular, a semantic old/new replacement never
overlaps: the same id drops both as a duplicate, while distinct counted ids
could double the intended budget.

## Method and polarity key

The review read the complete files at HEAD rather than diff hunks, including the
record/set format and verifier, all binding codecs and validation, verdict logic,
the vector tests and READMEs, the PRD's resolved decisions, ADR 0029, and both
prior review records. Runtime exploitability, resource exhaustion, dependency
posture, and other non-goals from the brief were excluded.

The tables use these terms:

- **Open** — ignoring the field authorizes something the field was added to
  forbid. It must exist before A3 and needs both a literal tag pin and A3 vector
  coverage.
- **Closed** — ignoring/defaulting the field denies, narrows, or installs an
  authorization-empty result.
- **Inert** — ignoring the field preserves authorization semantics. Policy may
  later consume the carried fact in a strictness-only direction.

Every experimental statement below names the mutation and observed discriminator.
Unmutated fields classified through a self-protecting rejection mechanism are
not described as wire-pinned merely because a round-trip test exists.

## Grant record polarity

`GrantRecordPayload` has ten fields (`proxenos-mesh-cert/src/grant.rs:181-262`).

| Field | Tag / type | Absent or proto default | Polarity if unknown | Deciding mechanism | Literal pin / A3 coverage | Experimental evidence |
|---|---|---|---|---|---|---|
| `format_version` | 1 / `uint32` | `0` | Closed | The version gate returns `UnsupportedVersion` before class or signature processing (`proxenos-mesh-cert/src/grant.rs:1057-1063`). | A valid v1 payload necessarily carries `1`; no bucket-B pin required. | Removing the record version gate made `version_gate_precedes_the_signature` fail with `UnknownClass`, proving the named ordering test fires. |
| `grant_id` | 2 / `string` | empty | Closed | The positive ASCII grammar rejects empty at `is_canonical_grant_id`, reached by the shared shape check (`proxenos-mesh-cert/src/grant.rs:525-536,550-565`). | A useful record vector necessarily carries a non-empty id. | Self-protecting shape rejection; no literal wire-pin claim. |
| `subject_user` | 3 / `string` | empty | Closed | Empty is not a canonical UUID; the subject predicate feeds the shared shape refusal (`proxenos-mesh-cert/src/grant.rs:539-565`). | A valid record necessarily carries a canonical UUID. | Self-protecting shape rejection; no literal wire-pin claim. |
| `seat_device_uuid` | 4 / `string` | empty | Closed | The canonical device-UUID predicate is required by the shared shape check (`proxenos-mesh-cert/src/grant.rs:550-565`). | A valid record necessarily carries a canonical UUID. | Self-protecting shape rejection; no literal wire-pin claim. |
| `class` | 5 / `uint32` | `0` | Closed | `(class, version)` has no label for class zero, so verification returns `UnknownClass` before the signature (`proxenos-mesh-cert/src/grant.rs:492-503,1062-1068`). | A valid record carries a known nonzero discriminant; the four literal discriminants are pinned separately (`proxenos-mesh-cert/tests/format_freeze_table.rs:174-179`). | Self-protecting label lookup; the literal discriminant mutation evidence is recorded with the freeze-table fix, not inferred from round trip. |
| `binding` | 6 / `bytes` | empty bytes | Closed | Mesh-cert treats it as opaque, but every launch codec rejects its default message and `privileged-command` has no codec (`proxenos-grants/src/binding.rs:367-503,521-539`). No enforcement path can authorize through empty bytes. | The exact A3 manifest selects a committed, non-empty binding for each implemented class. | Self-protecting class validation; no literal record-tag pin claim. |
| `not_before_unix` | 7 / `uint64` | `0` | Closed for any currently usable grant | With a contemporary `expires_at_unix`, dropping the lower bound makes the window exceed the 365-day format ceiling; a tiny epoch-era window is already expired at use time (`proxenos-mesh-cert/src/grant.rs:570-579,863-866`). | A stable vector should carry an explicit nonzero instant; no bucket-B pin required. | Self-protecting window ceiling plus use-time expiry; no literal wire-pin claim. |
| `expires_at_unix` | 8 / `uint64` | `0` | Closed | `checked_sub(not_before)` rejects underflow, and a zero/zero window is rejected explicitly (`proxenos-mesh-cert/src/grant.rs:570-579`). | A valid record necessarily carries a nonzero exclusive upper bound. | Self-protecting checked subtraction/zero-window refusal; no literal wire-pin claim. |
| `use_count` | 9 / optional `uint32` | `None` = unbounded uses inside the window | **Open** | The uncounted arm returns `Allow` without consulting the ledger (`proxenos-grants/src/verify.rs:503-545`); mint attenuation also names `(None, Some(_))` as `BudgetWiden` (`proxenos-grants/src/lib.rs:233-238`). | Literal field-9 read/write pin exists (`proxenos-mesh-cert/src/grant.rs:2078-2137`); the A3 list requires a present value (`proxenos-grants/tests/vectors/README.md:106-109`). | Renumbering tag 9 to 13 made `the_use_budget_is_pinned_to_field_9_on_the_wire` fail; the pin discriminates. |
| `human_in_loop` | 10 / `bool` | `false` = ordinary standing grant | **Open** | Dropping `true` removes the prompt requirement; the verdict then proceeds to uncounted/count spending instead of `PromptUnavailable` (`proxenos-grants/src/verify.rs:510-545`). | Literal field-10 write/absence pin exists (`proxenos-mesh-cert/src/grant.rs:2037-2075`); the A3 list now requires one true mark (`proxenos-grants/tests/vectors/README.md:102-105`). | Renumbering tag 10 to 13 made `the_human_in_loop_mark_is_pinned_to_field_10_on_the_wire` fail; the pin discriminates. |

Result: the record has two open fields, both already present. Their tag pins are
structurally appropriate, and the canonical A3 manifest makes both non-default;
only production and commitment of those specified bytes remain pending.

## Grant set polarity

`GrantSetPayload` has seven fields (`proxenos-mesh-cert/src/grant.rs:288-359`).

| Field | Tag / type | Absent or proto default | Polarity if unknown | Deciding mechanism | Literal pin / A3 coverage | Experimental evidence |
|---|---|---|---|---|---|---|
| `format_version` | 1 / `uint32` | `0` | Closed | The set version gate returns `UnsupportedVersion` before authority or signature checks (`proxenos-mesh-cert/src/grant.rs:1117-1123`). | A valid v1 set necessarily carries `1`; the future refusal-vector coverage is finding A3-03, while the in-code order pin is at `proxenos-mesh-cert/src/grant.rs:1313-1335`. | Moving the new `set_version_gate_precedes_the_signature` gate below signature parsing made it fail with `BadSignatureEncoding`; the final focused mesh-cert selection passed 48/48. |
| `seq` | 2 / `uint64` | `0` | Closed | Zero is malformed and values above the JSON-safe ceiling refuse (`proxenos-mesh-cert/src/grant.rs:1145-1152`). | A valid set necessarily carries a nonzero value. | Self-protecting range refusal; no literal wire-pin claim. |
| `authority_key_sec1` | 3 / `bytes` | empty bytes | Closed | The signed claim must byte-match the pinned root, so empty returns `AuthorityMismatch` (`proxenos-mesh-cert/src/grant.rs:1122-1124`). | A valid set necessarily carries the 65-byte key. | Self-protecting pinned-anchor comparison; no literal wire-pin claim. |
| `records` | 4 / repeated message | empty list | Closed | An empty installed set yields no candidates and therefore no authorization (`proxenos-grants/src/verify.rs:392-435,493-501`). | The exact manifest requires three nested records in fixed order, so the cut must emit tag 4. | Self-protecting authorization-empty result; the actual cut must still carry tag 4. |
| `scope_device_uuid` | 5 / optional string | `None` = fleet-wide completeness | **Open** | A present scope is checked after signature and again against the snapshot-proved local seat (`proxenos-mesh-cert/src/grant.rs:1130-1144`; `proxenos-grants/src/verify.rs:352-370,484-489`). The set builder does not require every nested record to name the outer scope (`proxenos-mesh-cert/src/grant.rs:638-657`), so a set scoped to A may carry a valid B record. If B drops tag 5, the outer gate disappears and that record can authorize on B. | At reviewed HEAD there was no literal field-5 pin or required present scope. This change adds the exact tag-5 test (`proxenos-mesh-cert/src/grant.rs:1874-1928`) and requirement (`proxenos-grants/tests/vectors/README.md:91-93`). | Pre-fix tag 5 to 11 ran the full targeted nextest selection 248/248 green. With the pin added, the same move fails that exact test: literal tag-5 bytes are dropped, the set decodes fleet-wide, and B accepts. The restored focused selection passed 48/48. |
| `issued_at_unix` | 6 / `uint64` | `0` = Unix epoch | **Open** | A tag-6-aware verifier can reject frozen delivery using the signed timestamp (`proxenos-grants/src/verify.rs:472-482`). A verifier predating the field has neither the timestamp/accessor nor the staleness comparison, so appending it later leaves that old verifier permissive; current-decoder default-zero behavior is not the relevant compatibility experiment. | At reviewed HEAD there was no literal field-6 pin or required nonzero issue time. This change adds the exact tag-6 test (`proxenos-mesh-cert/src/grant.rs:1931-1977`) and requirement (`proxenos-grants/tests/vectors/README.md:94-96`). | Pre-fix tag 6 to 12 ran the full targeted nextest selection 248/248 green. With the pin added, the same move fails that exact test: literal tag-6 bytes decode as unknown and the accessor returns zero instead of 300. The restored focused selection passed 48/48. |
| `refresh_interval_secs` | 7 / optional `uint64` | `None` = no signer declaration; local configuration alone | **Open** | Ignoring a present cadence discards a signer-imposed tightening. Present zero is refused through the shared helper at mint and verify (`proxenos-mesh-cert/src/grant.rs:680-717,1154-1156`). | Literal field-7 read/write pin exists (`proxenos-mesh-cert/src/grant.rs:1980-2034`); the A3 list requires a nonzero value (`proxenos-grants/tests/vectors/README.md:97-101`). | Renumbering tag 7 to 11 made `the_refresh_cadence_is_pinned_to_field_7_on_the_wire` fail; the pin discriminates. |

Result: the set has three open fields. Refresh cadence was already pinned and
listed; scope and issue time were not. Their literal pins land with this review,
and the canonical manifest requires all three at non-default values plus exactly
three nested records in fixed order. Only production and commitment of those
specified bytes remain pending.

## Binding polarity

### Plane-wide rule

All binding rows below are closed or inert for two independent reasons. First,
each present message is validated so an absent dimension is invalid, narrower,
or governed by a separate affirmative wildcard. Second, a **non-default** field
unknown to a v1 binding decoder changes the received bytes; prost drops it,
re-encoding omits it, and byte equality fails with `NonCanonicalBinding`
(`proxenos-grants/src/binding.rs:513-540`). An appended field at its proto3
default emits no bytes, is invisible, and supplies no evolution mechanism.

The observed splices distinguish both halves. Removing the decode/re-encode
equality made `binding_refusal_vectors_are_executable` fail because the
unknown-tag fixture returned `Ok` instead of `NonCanonicalBinding`; the
unmodified exact test passed after restoration. Conversely,
`a_default_valued_appended_tag_is_v1_compatible_and_the_docs_must_say_so`
passed: an all-default append emitted identical bytes and was invisible. A
7/9 transpose in the then-named `SshSigningBinding` (now
`SshSigningBindingV1`) also made
`golden_vectors_pin_the_binding_encoding` fail on
`binding-ssh-signing-wildcards.bin`. These are the load-bearing experimental
claims; each row's polarity otherwise follows the cited validation predicate.

### `SshAdmissionBinding` (now `SshAdmissionBindingV1`)

| Field | Tag / type | Default semantics | Polarity | Deciding validation | Existing vector coverage |
|---|---|---|---|---|---|
| `dialer_device_uuids` | 1 / repeated string | empty = no named dialer | Closed | Required non-empty canonical UUID set (`proxenos-grants/src/binding.rs:304-311,367-372`). | `binding-ssh-admission.bin` carries two UUIDs (`proxenos-grants/tests/integration/vectors.rs:25-32`). |
| `target_services` | 2 / repeated string | empty = no service | Closed | Required non-empty and restricted to the launch vocabulary (`proxenos-grants/src/binding.rs:367-372`). | `binding-ssh-admission.bin` carries `ssh` (`proxenos-grants/tests/vectors/README.md:13-16`). |

### `SshSigningBinding` (now `SshSigningBindingV1`)

| Field | Tag / type | Default semantics | Polarity | Deciding validation | Existing vector coverage |
|---|---|---|---|---|---|
| `allow_self_requester` | 1 / bool | false = self may not request | Closed | False requires a non-empty requester set; true is an affirmative permission (`proxenos-grants/src/binding.rs:375-381`). | True in `binding-ssh-signing-wildcards.bin`, false with peer requesters in `binding-ssh-signing-unbound.bin` (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `requester_device_uuids` | 2 / repeated string | empty = no peer requester | Closed | Empty is legal only when self is allowed; otherwise the whole requester dimension refuses (`proxenos-grants/src/binding.rs:375-381`). | Peer-set and self-only shapes are both committed (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `key_fingerprints` | 3 / repeated string | empty = no key | Closed | Required non-empty and canonical OpenSSH SHA-256 fingerprints (`proxenos-grants/src/binding.rs:340-355,381-385`). | Every signing vector carries a key fingerprint (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `kinds` | 4 / repeated string | empty = no request kind | Closed | Required non-empty and checked against `userauth`/`sshsig` (`proxenos-grants/src/binding.rs:386-390`). | The wildcard vector carries both; the other signing vectors carry userauth (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `any_user` | 5 / bool | false = users must be explicit for userauth | Closed | `(false, empty)` refuses and `(true, members)` is ambiguous/refused (`proxenos-grants/src/binding.rs:314-326,392-393`). | True and explicit-user shapes are both committed (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `users` | 6 / repeated string | empty = only valid with `any_user`, or when userauth is absent | Closed/inert | The wildcard pair is jointly exhaustive; kind-inapplicable data also refuses (`proxenos-grants/src/binding.rs:392-418`). | Empty-under-wildcard and explicit `git` are both committed (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `any_destination` | 7 / bool | false = proved destinations must be explicit | Closed | False with no fingerprint and no unbound permission refuses; true with fingerprints is ambiguous/refused (`proxenos-grants/src/binding.rs:394-405`). | True in wildcard vector, false in unbound vector (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `dest_hostkey_fingerprints` | 8 / repeated string | empty = no enumerated proved destination | Closed | With `any_destination=false`, only the separately affirmative unbound bit can keep the dimension non-empty; fingerprints are canonicalized and checked (`proxenos-grants/src/binding.rs:394-408`). | Empty-under-wildcard and explicit-host-key shapes are both committed (`proxenos-grants/tests/integration/vectors.rs:70-108`). |
| `allow_unbound_destination` | 9 / bool | false = unproved destinations forbidden | Closed | It is an affirmative permission and participates in the non-empty destination check (`proxenos-grants/src/binding.rs:394-414`). | False while tag 7 is true, and true while tag 7 is false, so the observed 7/9 transpose is caught (`proxenos-grants/tests/integration/vectors.rs:63-108`). |
| `sshsig_namespaces` | 10 / repeated string | empty = no SSHSIG namespace | Closed/inert | Required non-empty when SSHSIG is covered and forbidden otherwise (`proxenos-grants/src/binding.rs:420-424`). | Wildcard vector is the committed SSHSIG/namespace arm (`proxenos-grants/tests/integration/vectors.rs:70-86`). |

### `ProviderScope` (now `ProviderScopeV1`)

| Field | Tag / type | Default semantics | Polarity | Deciding validation | Existing vector coverage |
|---|---|---|---|---|---|
| `provider` | 1 / string | empty = no provider | Closed | Empty or oversized provider refuses (`proxenos-grants/src/binding.rs:450-454`). | The egress vectors carry `anthropic` and `openai_compatible` (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |
| `any_endpoint_host` | 2 / bool | false = one explicit endpoint required | Closed | The flag and scalar host are mutually exclusive and jointly exhaustive (`proxenos-grants/src/binding.rs:455-468`). | The multi-scope vector carries both bit states for one provider (`proxenos-grants/tests/integration/vectors.rs:39-57`). |
| `endpoint_host` | 3 / string | empty = valid only when `any_endpoint_host=true` | Closed/inert | Empty with the flag false refuses; non-empty with the flag true also refuses (`proxenos-grants/src/binding.rs:455-468`). | Endpoint-pinned and any-endpoint scopes are both committed (`proxenos-grants/tests/integration/vectors.rs:39-57`). |
| `any_model` | 4 / bool | false = models must be explicit | Closed | Governed with `models` by the jointly-exhaustive wildcard check (`proxenos-grants/src/binding.rs:314-326,486`). | True in `binding-inference-egress-any.bin`, false with explicit models in the multi-scope vector (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |
| `models` | 5 / repeated string | empty = valid only when `any_model=true` | Closed/inert | False plus empty refuses; true plus members is ambiguous/refused (`proxenos-grants/src/binding.rs:314-326,486`). | Wildcard and explicit-model shapes are both committed (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |

### `InferenceEgressBinding` (now `InferenceEgressBindingV1`)

| Field | Tag / type | Default semantics | Polarity | Deciding validation | Existing vector coverage |
|---|---|---|---|---|---|
| `provider_scopes` | 1 / repeated message | empty = no provider/model scope | Closed | Required non-empty and bounded (`proxenos-grants/src/binding.rs:442-449`). | Both inference vectors carry at least one scope (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |
| `any_request_class` | 2 / bool | false = request classes must be explicit | Closed | Governed with the set by the jointly-exhaustive wildcard check (`proxenos-grants/src/binding.rs:488-491`). | True in the `-any` vector, false in the multi-scope vector (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |
| `request_classes` | 3 / repeated string | empty = valid only when `any_request_class=true` | Closed/inert | False plus empty refuses; explicit values use the closed request-class vocabulary (`proxenos-grants/src/binding.rs:488-491`). | Wildcard and explicit `large` shapes are both committed (`proxenos-grants/tests/integration/vectors.rs:39-57,110-121`). |

## Secondary review

### Required-vector list

The reviewed list named three open fields and the unknown-payload acceptance
rule, but was not a recipe from which two implementers would produce the same
files (pre-fix `proxenos-grants/tests/vectors/README.md:77-115`):

- `human_in_loop=true` is a `SHOULD` while the other open fields are `MUST`;
- `use_count` permits any `n >= 1`, and the cadence has no exact value;
- the unknown field names tag 1000 and wire type 2 but not the exact body bytes
  `[c2 3e 03 aa bb cc]` used by the in-code record/set arms
  (`proxenos-mesh-cert/src/grant.rs:2191-2264`);
- “fixture” is singular even though the executable rule has a record-payload
  arm, a nested unknown-field record that must not drop, and a set-payload arm;
- it does not require a real non-empty binding, a nested record (set tag 4), a
  present set scope (the bucket-B tag-5 gap), or a nonzero issue time (tag 6);
  and
- it does not say whether one record or one per class is required, even though
  each class selects a distinct signature label
  (`proxenos-mesh-cert/src/grant.rs:492-503`).

Both in-tree record fixtures use `use_count=None` and `human_in_loop=false`; the
mesh-cert fixture also uses opaque `binding-bytes`, not a committed class codec
(`proxenos-mesh-cert/src/grant.rs:1194-1206`). Copying it would therefore miss
both open record fields and would not prove the nested binding bytes mean a
legal authorization.

The two vector READMEs now close this finding with one canonical manifest:
exact stems and three-file shapes, fixed scalar and semantic values, three
implemented classes with committed binding inputs, fixed record order, all five
open fields present somewhere, exact unknown-field bytes/nesting, and exact
permanently-reserved max-version refusal/mixed-set constructions. The binaries
remain future-cut work.

### Provenance and deterministic signing

The existing mesh-cert vector framework has a sound deterministic signing
primitive: a fixed public test scalar and RFC 6979 make signatures a function of
key and message (`proxenos-mesh-cert/tests/format_freeze_table.rs:448-462`). Its
generator explicitly writes only the v3 cert/snapshot, envelope, voucher, and
subscribe-bind families; it does not build grants
(`proxenos-mesh-cert/tests/format_freeze_table.rs:1661-1708`).

No Python/spec-derived grant encoder and no Swift/iOS grant fixture producer is
present. The external record/set signing-byte seams are byte-compared only with
the Rust software mint that shares their Rust payload types
(`proxenos-mesh-cert/src/grant.rs:725-815,2363-2413`). Extending that same encoder
to write the A3 files would make deterministic bytes, but it would not detect a
bug shared by the encoder and its test.

The minimum defensible cut therefore independently derives every record/set
payload and labeled signing preimage from the documented tag/type/value table,
then compares that derivation with Rust before signing. Independent signature
generation is useful but not required to detect a protobuf encoder error: the
stable RFC 6979 Rust signature can be verified independently over the already-
independently-derived preimage.

### Refusal fixtures

The binding side is adequate in shape: committed mutations exercise unknown
tags, unsorted sets, and non-minimal varints, with the tests re-deriving the
mutation before asserting the exact `NonCanonicalBinding` refusal
(`proxenos-grants/tests/integration/vectors.rs:155-253`). Acceptance vectors
alone could not establish any of those refusals.

Record/set payloads are intentionally permissive, so they do not need binding-
style canonicality refusals. They do need the complementary unknown-field
**acceptance** artifacts, plus an evergreen version refusal. The in-code record
test uses synthetic `format_version=2` to require `UnsupportedVersion` before
signature processing (`proxenos-mesh-cert/src/grant.rs:1295-1309`), but v2 is a
planned per-class profile and cannot carry that expected result forever. It is
therefore rehearsal evidence, not a future wire contract.

The amended manifest uses the permanently unassignable `u32::MAX` instead: one
full record refusal, one independent outer-set refusal, and a valid v1 mixed set
that retains a v1 record while dropping the distinctly identified max-version
record. The mixed records cannot share a `grant_id`, because that would exercise
the duplicate-id rule and drop both instead of proving compatible set install.
There is no set-v2 fixture and no fake record-v2 schema; each real version cut
owns its semantics and acceptance vectors.

### Domain-label space

The current five grant labels are literal-pinned
(`proxenos-mesh-cert/tests/format_freeze_table.rs:137-187`), explicitly members
of `ALL_DOMAIN_LABELS` (`proxenos-mesh-cert/tests/format_freeze_table.rs:1366-1383`),
and the registry is checked for NUL termination, equality, and prefixing in both
pair orders (`proxenos-mesh-cert/tests/format_freeze_table.rs:1336-1364`).

The guards were splice-proved in an isolated clone. A literal `v1` → `w1`
mutation failed `grant_domain_labels_and_constants_are_pinned`. Making the
admission and signing labels equal failed both the local
`every_class_has_a_distinct_non_prefixing_label` test and the crate-wide
`every_domain_label_is_distinct_and_non_prefixing` test. Extending one label so
the other became its strict prefix failed both guards as well. Each mutation
was restored and the two guard tests passed again.

At the reviewed HEAD, `grant_class_label(class, version)` already took both keys
but its implementation still had a launch-only global-v1 gate
(`proxenos-mesh-cert/src/grant.rs:480-503`). The post-review hardening contract
replaces that convenience with separate `SUPPORTED_GRANT_PROFILES` and
`MINT_CURRENT_GRANT_PROFILES` registries before any class adopts v2. Record
resolution is observably version, then
closed class vocabulary, then exact pair: it returns `UnsupportedVersion`,
`UnknownClass`, or `UnsupportedProfile`, respectively, before parsing a
signature. Each class has exactly one mint-current profile, and, while it
remains registered for migration, an accepted historical profile is assembly-
and verification-capable but refuses new
mint/signing-byte construction at `ProfileNotMintCurrent`. The independently
versioned set uses `SUPPORTED_GRANT_SET_PROFILES` and
`MINT_CURRENT_GRANT_SET_PROFILE` for the same split but has no class-resolution
step. A new class appends a discriminant, label, pair, registry member, and
literal/member pins. The predeclared
`proxenos/agent/1` name is an ALPN identifier, not a signature-domain label
(`phase-3-ssh-agent-brokering.md:174-180`), so it occupies no slot in
`ALL_DOMAIN_LABELS` and cannot collide in a signing preimage.

The append-only `ALL_GRANT_PROFILES` and `ALL_GRANT_SET_PROFILES` registries now
retain even retired grant labels, and the default freeze test derives
`ALL_DOMAIN_LABELS` membership from every entry. A future profile therefore
cannot omit its label from crate-wide equality/prefix collision review without
failing the gate. Arbitrary non-grant `*_DOMAIN_LABEL` constants still depend
on the enlistment convention documented beside `ALL_DOMAIN_LABELS`.

## Findings

### B-01 — Dropping set scope widens a scoped set to fleet-wide (fixed)

- **Location:** reviewed field at `proxenos-mesh-cert/src/grant.rs:312-325`;
  fixed pin at `proxenos-mesh-cert/src/grant.rs:1874-1928` and cut requirement at
  `crates/proxenos-grants/tests/vectors/README.md:91-93`
- **Bucket:** B — fails open if deferred
- **Severity:** high
- **After-freeze failure:** A v1 implementation that omitted or renumbered tag 5
  can accept a set scoped to seat A on seat B. Because the outer format does not
  require every nested record to match the outer scope, a valid record for B
  inside that set then passes its own seat check and authorizes on B. The field
  intended to say “this completeness statement is only for A” has become
  “fleet-wide.”
- **Fix:** A literal field-5 write/read pin now uses the discriminating case of a
  set scoped to A and carrying a valid B record; B must return `ScopeMismatch`.
  The exact A3 fixture matrix now makes a present canonical scope mandatory;
  its default gate must run the same wrong-seat check against the committed live
  set (`crates/proxenos-mesh-cert/tests/vectors/README.md:110-116`). No separate
  scope-refusal artifact is required.
- **Cost:** Before A3, hours for the literal pin, exact scoped fixture rule, and
  splice proof. After A3, a correctly behaving implementation can adopt an added
  conformance fixture cheaply, but an implementation that already encoded or
  ignored scope incorrectly needs a coordinated verifier repair; any scoped sets
  it signed under incompatible bytes may require v2 and reissue.
- **Splice:** Before the pin, renumbering tag 5 to 11 left the targeted suite
  green (248/248). After the pin, the same mutation failed
  `the_set_scope_is_pinned_to_field_5_on_the_wire`; restoration left all 48
  grant tests green.
- **Confidence:** 10/10.

### B-02 — Set issue time was carried but not frozen as field 6 (fixed)

- **Location:** reviewed field at `proxenos-mesh-cert/src/grant.rs:326-339`;
  fixed pin at `proxenos-mesh-cert/src/grant.rs:1931-1977` and cut requirement at
  `crates/proxenos-grants/tests/vectors/README.md:94-96`
- **Bucket:** B — fails open if deferred
- **Severity:** high
- **After-freeze failure:** A verifier shipped before the signed issue time has
  neither the timestamp nor a staleness comparison. Appending the field later
  cannot stop that verifier from continuing to use a frozen set. A field-aware
  verifier's defensive treatment of default zero does not protect an
  implementation that predates the field itself.
- **Fix:** A literal field-6 write/read pin now fixes `issued_at_unix = 300` as
  `[30 ac 02]` and checks the verified accessor. The exact A3 set manifest now
  requires a nonzero issue time.
- **Cost:** Before A3, hours for the tag pin and fixture requirement. After A3,
  already-shipped verifiers need a coordinated freshness-aware format update
  before freeze resistance can be relied on.
- **Splice:** Before the pin, renumbering tag 6 to 12 left the targeted suite
  green (248/248). After the pin, the same mutation failed
  `the_set_issue_time_is_pinned_to_field_6_on_the_wire`; restoration left all
  48 grant tests green.
- **Confidence:** 9/10.

### A3-01 — The reviewed required-vector list was not a reproducible cut recipe (fixed)

- **Location:** reviewed `crates/proxenos-grants/tests/vectors/README.md:77-115`;
  fixed contract at `crates/proxenos-mesh-cert/tests/vectors/README.md:42-213`
- **Bucket:** A — frozen at A3
- **Severity:** high
- **After-freeze failure:** Two conforming implementers can choose different
  counts, cadence values, unknown-field bodies, class coverage, and set shapes.
  Worse, a generator can legally follow the prose while emitting no record tag
  10, no set tag 4, no set tag 5, and no set tag 6. The committed files would
  then bless an implementation that never encoded those frozen fields.
- **Fix:** The vector READMEs now replace the prose choices with one exact fixture
  matrix: filenames, class(es), every field value, exact binding source, exact
  unknown bytes and nesting, expected acceptance/refusal, and whether the set is
  scoped. Every open field is mandatory and non-default somewhere in the
  matrix. This review still does not cut the artifacts.
- **Cost:** Before A3, hours to make the recipe exact. After A3, adding coverage
  is still mechanically possible, but any divergence it exposes requires a
  coordinated cross-language correction and may require v2/reissue if deployed
  implementations attached different semantics to the underspecified bytes.
- **Evidence:** The reviewed fixtures encode `use_count=None`,
  `human_in_loop=false`, and fleet-wide sets, so copying them emits none of
  record tags 9/10 or set tag 5. The new manifest names exact non-default values
  and exactly three nested records.
- **Confidence:** 10/10.

### A3-02 — Grant vectors have no independent derivation

- **Location:** `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:1661-1708`
- **Bucket:** A — frozen at A3
- **Severity:** high
- **After-freeze failure:** If the Rust encoder assigns a tag, wire type, field
  order, or signing preimage incorrectly, a vector generated and rechecked by
  that encoder canonizes the same mistake. A future phone can faithfully match
  the written format and still fail the committed contract—or match the buggy
  bytes and freeze the bug into every signer.
- **Fix:** Independently derive payload and labeled signing bytes from the exact
  fixture table, compare them byte-for-byte with Rust, and independently verify
  the deterministic signature. Keep the independent derivation unable to import
  the Rust message definitions or call the Rust encoder.
- **Cost:** Before A3, roughly one to two engineer-days for a small spec-derived
  encoder/verifier and review. After A3, the same work becomes compatibility
  archaeology across every consumer; a discovered semantic mismatch can require
  a versioned format and artifact reissue.
- **Evidence:** Repository search found no grant arm in the current generator
  and no Swift, Python, or dependency-free grant encoder. This remains an
  explicit gate on the separate A3 cut; this review-only change claims no
  independent derivation.
- **Confidence:** 10/10.
- **CLOSED (2026-08-13, the A3 cut):**
  `crates/proxenos-mesh-cert/tests/grant_vector_reference.rs` — a separate
  test binary (structural isolation) deriving every committed payload,
  signature, and wrapper from the manifest's tables with handwritten varint
  writing AND reading, no prost, no project types, `p256` only to
  sign/verify; it also implements the full eight-rule scan with per-rule
  attribution and the drop-vs-refuse granularity, and re-derives all six
  frozen stems from committed acceptance bytes. The derivation↔encoder
  reconciliation ran out-of-repo (`PROXENOS_GRANT_VECTOR_DIR` staging) before
  any byte was committed: zero disagreements. Deviation from the finding's
  sketch: none material — the "small spec-derived encoder/verifier" landed as
  specified, plus the scan half the amended manifest added. Pinned by
  `the_derivation_matches_every_committed_stem_byte_for_byte` +
  `every_signature_is_carried_verbatim_and_verifies_independently`
  (reference side) and `grant_golden_vectors_pin_the_a3_encoding` (production
  side). Discrimination proved: (S1) one flipped committed vector byte fails
  the reference byte-compare naming the stem; (S3a) splicing the ordering
  arm out of `walk_grant_wire` fails
  `grant_canonical_encoding_stems_are_executable` on the committed
  reordered-fields stem; (S3b) splicing the value-minimality arm out fails
  the same test on the committed nonminimal-varint stem — each beside a
  prost-decode-accepts hazard pin proving a bare prost reader accepts what
  the committed artifact refuses. All splices restored; tree clean.

### A3-03 — The unknown-version fail-closed rule has no committed artifact

- **Location:** record/set gates at
  `proxenos-mesh-cert/src/grant.rs:1057-1068,1117-1123`; in-code order pins at
  `proxenos-mesh-cert/src/grant.rs:1295-1335`; future artifact contract at
  `crates/proxenos-mesh-cert/tests/vectors/README.md:141-188`
- **Bucket:** A — frozen at A3
- **Severity:** high
- **After-freeze failure:** A second implementation can pass every v1 acceptance
  vector yet accept an unknown record version under known semantics, or check
  the signature first and report only `BadSignature`. A second implementation
  can likewise reject an entire otherwise-valid set because one nested record
  has an unsupported profile, preventing the set's revocations from installing.
- **Fix:** The manifest now requires max-version record and set refusal artifacts
  plus a v1 mixed set carrying one v1 and one distinctly identified max-version
  record. Because `u32::MAX` is permanently reserved, the production verifier's
  exact `UnsupportedVersion` expectation never becomes stale. No v2 or set-v2
  semantics are fabricated before their own decisions and cuts.
- **Cost:** Before A3, less than a day once the exact vector matrix and independent
  derivation exist. After A3, adding the fixture is cheap only if every shipped
  verifier already behaves correctly; repairing a permissive verifier must
  precede any v2 issuance and coordinate fleet/phone rollout.
- **Splice:** Removing the record gate made
  `version_gate_precedes_the_signature` fail with `UnknownClass`. Moving the
  new set gate below signature parsing made
  `set_version_gate_precedes_the_signature` return
  `BadSignatureEncoding` instead of `UnsupportedVersion`. Both passed after
  restoration. Those synthetic v2 mutations prove launch-v1 ordering without
  claiming v2 golden bytes; no grant record/set artifact exists yet, as expected
  before the cut.
- **Confidence:** 10/10.
- **CLOSED (2026-08-13, the A3 cut):** the three max-version artifacts are
  committed exactly as the manifest specifies —
  `grant-ssh-admission-version-max-refused` and
  `grant-set-version-max-refused` (both with the literal `08 FF FF FF FF 0F`
  field 1 and the 64-zero-byte signature), plus the validly-signed
  `grant-set-v1-with-version-max-record` mixed set. Deviation: none. Pinned
  by `grant_version_max_stems_are_executable_refusal_fixtures` (decode +
  production verify only; the mint seams' `ProfileNotMintCurrent` guard
  untouched — the frozen payloads came from the reference encoder's one-shot
  writer) and, reference-side, by the scan-ACCEPT arm proving both
  max-version payloads are canonically encoded, so their refusal is purely
  the version gate's. Discrimination proved from the committed artifacts:
  splicing a signature-parse ahead of the version gate in both verify paths
  (the signature-first second implementation this finding names) made the
  freeze row fail with `BadSignatureEncoding` where the committed artifact
  requires `UnsupportedVersion`; restored, green. The mixed set's required
  result (accepted, v1 retained, `dropped_unverifiable = 1`) executes the
  drop-not-refuse compatibility contract from files.

## Evidence and operational closure

- Every one of the 20 binding fields was individually renumbered to an unused
  high tag. Each mutation made
  `golden_vectors_pin_the_binding_encoding` fail against a committed file; the
  restored test passed. The separate tag-7/tag-9 transpose also failed on
  `binding-ssh-signing-wildcards.bin`.
- Removing binding decode/re-encode equality made the unknown-tag refusal file
  return `Ok` and fail `binding_refusal_vectors_are_executable`. The existing
  default-append test passed, confirming that an all-default extension is
  byte-identical and therefore needs a new class label.
- Canonicalizing record/set payloads before signature verification made
  `a_resigned_unknown_payload_field_verifies_with_known_field_semantics` fail
  with `BadSignature`, proving verification covers the received bytes.
- Existing literal pins discriminated record tag 9, record tag 10, and set tag
  7 when each was renumbered; their exact tests failed and passed after restore.
- All splices ran one at a time in the worktree or in isolated local clones,
  were restored without reset/checkout, and left no mutation diff. The intended
  final tree contains only this report, the vector-contract READMEs, test-only
  grant pins/order test, the Gortyn index, and corrected prior-review prose.
- Final targeted validation: 251/251 nextest tests passed (3 skipped), freeze
  table 25/25 passed (1 generator ignored), binding vectors 2/2 passed (1
  generator ignored), and tracker lint/citations passed.

No production/customer data path changes. The only retained material is this
Git review evidence and public test-fixture specifications, kept indefinitely
in repository history. No production key custody changes: the fixed vector
scalar is deliberately public test material and temporary generated test keys
exist only in process memory. No approval UI ships here; the future ceremony-v5
phone surface still must render a field-by-field diff of identifiers,
subject/seat, decoded binding, validity window, count, human mark, set issue
time, and cadence using approver-side names. There is no user-visible behavior
change; disclosure is this review and the Gortyn index.

No vector should be cut until the manifest's independent derivation, committed
acceptance files, and committed max-version refusal/mixed files exist and pass
the default gate. *(Satisfied at the 2026-08-13 cut, in that order —
derivation first, reconciliation out-of-repo, operator greenlight, then the
files; see the A3-02/A3-03 close texts.)*

## Post-cut verification (2026-08-13, independent)

A fresh reviewer with no prior session context verified the executed cut at
`236ac94` against the amended manifest, per the adapted brief (the pre-cut
polarity audit was not re-run — it is this document's earlier half). Method:
full-file reads; an independent hand-rolled python wire decoder plus a
pure-python P-256 verifier, trusting no Rust test's own assertions.

- **Byte conformance:** 213 independent checks across all 12 stems, zero
  failures — every payload field value, tag sequence, minimal encoding,
  three-file shape, embedded record ordering, binding byte-equality against
  the `proxenos-grants` files, and the `root-pub.sec1` = scalar×G identity;
  all ten non-zero signatures verify over `label || payload`, and exactly
  the two named version-refusal signatures are 64 zero bytes.
- **Isolation:** the reference binary imports only `p256::ecdsa` and
  `std::path` — no prost, no project types, no production-source reads;
  varint reading is hand-rolled with consumed-length minimality.
- **Splices:** one byte flipped per family (live acceptance, frozen
  version-refusal, frozen canonical) — in every case both judges failed
  naming the stem, including the frozen stems' re-derivation coupling
  firing on the acceptance-byte splice; each restored, tree clean.
- **Writer orphanhood:** `regenerate_grant_vectors` writes exactly the six
  live stems; `regenerate_golden_vectors` and `regenerate_binding_vectors`
  write no grant stem; `write_frozen_grant_stems_once`, run against the
  committed tree, REFUSED listing all 18 frozen files and wrote nothing.
- **Scan position/results and doc-tree consistency:** verified as the close
  texts state.

**F1 (bucket A, low, confidence 9) — the rule list stated no field-number
ceiling.** prost's `decode_key` refuses any key varint above `u32::MAX`, so
the production scan is structurally bounded at tag 2^29 − 1, while the
reference reader (and the manifest text) accepted unknown tags up to
2^32 − 1: the two judges disagreed on a signer-only-reachable input, and a
manifest-derived second implementation would read signed bytes every Rust
seat refuses. **Fixed same day, before push:** rule 8 now names the key
ceiling; the reference's `read_field` refuses a key above `u32::MAX`; the
synthetic-rules test pins both sides of the boundary (tag 2^29 − 1 accepted
as unknown, one past refused). Text + reference-test only — no committed
byte moved. Discrimination: the new boundary arms fail on the pre-fix
reader by construction (the ceiling check is the only refusal on that
path).

## Second post-cut review (GPT-5.6 Sol, 2026-08-13, pre-push)

An independent second-model review of the cut at `0aa3d62` confirmed the
vector bytes (12 stems / 36 files, all fields/bindings/orderings/signatures
matched; the reference genuinely prost-free; full gate + tracker green;
worktree clean) and held the push for two contract-consistency findings,
both closed the same day. Its verdict: "approve the existing vector bytes
without a recut."

- **Sol-1 (medium) — nested-wrapper failure behavior contradicted the
  frozen contract.** Production decoded the whole set through prost's eager
  recursive `GrantSetPayload::decode` BEFORE the wrapper scan, so a
  correctly-framed tag-4 field with an UNDECODABLE record body (an inner
  truncation) hard-refused the entire set as `Malformed` — while the
  manifest's granularity paragraph promises that record drops and the rest
  installs, and the independent reader implements the drop. Empirically
  reproduced before any change. **Resolved as the manifest-conforming fix,
  operator-ratified** (freezing prost's incidental recursion into the
  contract would have weakened the explicitly chosen revocation-delivery
  behavior): verification now decodes the container through
  `GrantSetPayloadWireV1` — the v1 set profile's verify-side wire view,
  tag-for-tag identical with `records` opaque, lockstep-pinned by
  `the_wire_view_stays_in_lockstep_with_the_set_payload` — and decodes each
  record individually; an undecodable wrapper joins `dropped_unverifiable`.
  The record-count ceiling judges the raw tag-4 count before any drop;
  duplicate-id detection runs over decoded records only, so a malformed
  wrapper poisons nothing; outer-container faults remain hard errors; mint
  and encoding are untouched. Pinned in-code by
  `an_undecodable_record_wrapper_drops_without_failing_the_set` (with the
  recursive-decode hazard asserted beside the drop) and from committed
  artifacts by the additive **thirteenth stem**
  `grant-set-v1-with-undecodable-record` — a validly signed set with the
  truncated wrapper BETWEEN two valid records (parsing provably resumes;
  indices hold), independently derived, freeze-row re-derived by splice
  from committed acceptance bytes, excluded from every regeneration path.
  The manifest moves to thirteen stems / 39 files; the original 36 files
  are byte-unchanged (an addition, never a recut). Discrimination: with the
  pre-fix eager decode spliced back in, both the in-code test and the
  committed-stem freeze row fail (`Malformed` where install-with-drop is
  required); restored, green.
- **Sol-2 (medium) — the F1 ceiling was stated in the manifest but missing
  from the other complete rule recitals.** ADR 0029's eight-rule recital,
  the production scanner's rustdoc, and the reference's `Frame` description
  now all carry the key ceiling, so no rule list contradicts another.
- **Nonblocking hardening, all applied:** the default vector tests can no
  longer be redirected by `PROXENOS_GRANT_VECTOR_DIR` (committed-dir reads
  unconditionally; the override survives only in the `#[ignore]`d writers
  and the new `reconcile_staged_candidates` staging entry point — proven by
  running the default suites with the variable pointed at a nonexistent
  directory); a root `.gitattributes` marks `*.bin`/`*.sec1` as binary
  (several vector payloads contain no NUL and would otherwise sniff as
  text under `core.autocrlf`; `git diff --check` is clean); the
  `scan_canonical_grant_set_wire` rustdoc's mistaken `SeqExceedsMax` cite
  is corrected to `NonCanonicalWire`; and
  `the_committed_grant_corpus_is_exactly_the_manifest_stems` asserts the
  committed `grant-*.bin` inventory equals the manifest's 39 files exactly
  (an obsolete corpus can no longer pass by checking only the files it
  knows about — proven to fire on a stray file).

Sol's second pass over the fix confirmed the 13th stem's construction and
signature, the frozen/live writer boundaries, and the override isolation,
and added three refinements, all applied: (1) the wire view is decoded for
EVERY accepted set profile before resolution, which is sound only while v1
is the sole accepted profile — resolved as a registry tripwire
(`a_second_set_profile_requires_wire_view_dispatch` pins
`SUPPORTED_GRANT_SET_PROFILES` to exactly v1 until per-profile wire-view and
scan-table dispatch exists; dispatch machinery deliberately deferred — no
second implementer, no abstraction), with the synthetic set-v2 test
annotated as registry/signature rehearsal that deliberately retains the v1
layout; (2) the ceiling ordering the fix made load-bearing is regression-
pinned (`the_record_ceiling_judges_the_raw_count_before_any_drop`:
`GRANT_SET_MAX_RECORDS + 1` malformed wrappers refuse `TooManyRecords`
before any drop); (3) ADR 0029's failure-granularity clause now records the
decode-layer half — undecodable wrapper bodies drop, tag-4 bodies stay
opaque during container decoding.

Sol's final pass approved the implementation and corpus and asked for the
re-cut ceremony to be documented; applied with its cleanups: the manifest's
regeneration section now spells the three-step ceremony (stage BOTH writer
outputs out-of-repo → `reconcile_staged_candidates` REQUIRED → promote:
live stems via the regenerator at default paths, frozen changes by copying
the affected stem's reconciled files from the stage — see below), and
`reconcile_staged_candidates` now refuses the committed
directory (a tautology dressed as validation) and any stray or missing
staged file (exact inventory equality against the manifest's 39 — both
guards proven to fire). The `VerifiedGrantSet` accessor docs carry the
undecodable-wrapper drop case, and the manifest's mislabeled
"unknown-outer-tag artifacts" sentence now states what the unknown-field
artifacts actually are: unknown fields INSIDE the signed payloads, admitted
by rule 7, distinct from the unscanned outer envelope. Its recheck caught
the first ceremony draft's frozen-promotion recipe contradicting the
writer's refuse-if-any-exists check — corrected to promote-from-stage (copy
the affected stem's reconciled files; the writer serves only a from-scratch
cut), which is how the 13th stem actually landed — and retired two stale
grant.rs comments: the scan's grant-plane-only rustdoc now carries ADR
0029's corrected scope rationale instead of the falsified
would-invalidate-held-bytes one, and the `assemble_grant_record` REVISIT
now names its real trigger (a foreign encoder's output entering the
assembly seam, not "post-A3").
