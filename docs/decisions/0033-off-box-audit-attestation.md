# ADR 0033 — Off-box audit attestation

> **Status:** Draft
> **Date:** 2026-08-18
> **Provenance:** Recorded from the Proxenos × nono assessment (2026-08-18).
> The finding is the security judge's, and it is the *one* dissent the panel
> recorded on the audit dimension — that judge alone held Proxenos at 8 where
> the other two scored 9, *"for the absence of signing or off-box shipping —
> 'a host-root attacker recomputes the entire chain silently and the
> tamper-evidence is worth nothing.'"* The transport reference is nono's
> `audit-delivery-v1` (`nolabs-ai/nono` @ `11fc2446`, Apache-2.0).
> **Depends on:** nothing.
> **Referenced by:** ADR 0035 (an organization root needs a floor of
> verifiable evidence beneath it), `future/0096`.
> **Note:** Nothing here is built or scheduled.

## Context

### What the chain does and does not prove today

`proxenos-audit` is a hash-chained, tamper-evident SQLite log. The canonical
byte layout in `hash.rs` is permanent and documented; `compute_entry_hash`
commits sequence, RFC-3339 timestamp bytes, event kind, the four optional actor
UUIDs, the payload bytes, and `prev_hash`. `SqliteAuditLog::open` reads the
sequence-0 row and panics unless its stored `entry_hash` equals `GENESIS_HASH`,
so a swapped genesis is caught at startup. `verify_chain` walks the chain and
reports `valid`, `entries_checked`, and `first_invalid_sequence`. 57 kinds are
registered, and `proto_audited_markers_match_registered_kinds` keeps the
`// AUDITED:` markers in `proto/audit_events.proto` in lockstep with
`REGISTERED_AUDIT_KINDS`.

All of that establishes **internal consistency**. None of it establishes
**authenticity**, and the distinction is the whole of this ADR.

The hash format is public and the code is AGPL — anyone can compute it. An
attacker with write access to the store can delete or alter any entry, recompute
every `entry_hash` and `prev_hash` from that sequence forward, and leave a chain
that `verify_chain` reports as `valid: true` with `first_invalid_sequence: None`.
Nothing in the tree signs the chain, timestamps it against an external clock, or
publishes any part of it. The tamper-evidence is evidence to *the operator*, of
*accidental* corruption. Against a deliberate adversary who reached the box, it
is decorative.

There is a second, quieter gap. Every phase close in this project is gated on a
recorded capstone (`results/*.jsonl` plus transcripts), and those artifacts are
persuasive precisely because a human wrote them down and stands behind them.
There is no mechanism by which a seat can produce, unattended, an artifact a
*third party* could check. For a single operator that is tolerable. For the
organizational root of trust ADR 0035 contemplates — an org that authorizes seats
and needs to know what they did — it is the missing floor. An org root that can
grant and revoke but cannot verify is an authorization system with no audit
half.

### What nono does here, and what is worth taking

nono's `audit-delivery-v1` is a well-drawn open client contract, and three of
its properties are worth taking directly:

- **A domain-separated canonical signing payload.** The signed bytes are
  `nono-request-v1\nMETHOD\npath\nsubject\ntimestamp\nrequest-id\nbody-digest`
  — not the body, and not an implicit concatenation.
- **Freshness and one-time request-ID consumption**, with idempotent retry: the
  same authenticated request ID and body returns the original receipt.
- **Acceptance is not verification.** The receipt carries
  `verification_status: "pending"` and the doc says outright that acceptance
  means the platform authenticated and durably stored the submission, nothing
  more. Final verification is exposed separately rather than by mutating the
  receipt.

And one property worth taking as a shape but not as a mechanism: a **durable
local outbox** written before the first network attempt, so delivery survives a
receiver being down.

What is **not** worth taking is `canonical_session_digest_payload`. It commits
to nono's session semantics — redacted command, executable identity, tracked
paths, snapshot state, exit code, network events. Those are the right things for
nono to commit to and the wrong things for Proxenos, which has no snapshot state,
whose network events are already first-class audit kinds, and whose interesting
unit is not a session but a **segment of a hash chain**. Adopting their payload
would import a foreign model to save writing a proto message.

Nor is their enrollment model portable. It roots device identity in an
operator-provisioned single-use bearer token bound server-side to a tenant, and
returns `management_mode: "audit_only"`. Proxenos already has a stronger device
identity — a P-256 cert chaining to a hardware-resident root, with membership
distributed as a signed snapshot — and no account. Enrollment is a solved
problem here; only delivery is open.

### The constraint that shapes the answer

The obvious receiver is the coordinator. It cannot be.

`proxenos-agora` is Zero-Data-Retention by construction: its crate docs state
that received membership and directory state is RAM-only and that **the crate
has no persistence API**; boot state is a read-only deployment-authored snapshot
on a SIGHUP-only intake; restart means deny-all until the deploy channel
re-feeds. The invariant in CLAUDE.md is that agora is distribution and naming,
never enforcement and never a signer, and that served coordinator traffic is
never audited. A CI dependency check guards the boundary.

Receiving audit evidence means durably storing other people's audit payloads.
That is the precise thing agora exists not to do, and it is a property the
project has scored well on and advertised. So the receiver is not the
coordinator, and this ADR must say so explicitly rather than leave a future
implementer to discover it.

## Decision

### 1. Proxenos ships signed audit evidence off-box, opt-in, with no mandatory receiver

A seat may attest a contiguous segment of its audit chain and deliver it to a
receiver. The capability is **off by default** and requires an explicit grant.

The property that must survive is the no-account one. A receiver may be:

- **another seat in your own mesh** holding the receiver role — the ordinary
  single-operator case, and the one that makes the feature useful with no third
  party involved at all;
- **an organization's receiver**, under ADR 0035;
- **any conforming endpoint**, including one Proxenos did not write.

There is no hosted receiver, no enrollment, no tenant, and no path that requires
one. A seat with no receiver configured behaves exactly as today.

*Rationale:* the finding is real and the fix is cheap in mechanism and expensive
only in discipline. Making it opt-in keeps the default posture unchanged and
keeps the decision to let audit payloads leave a machine an explicit,
human-authorized act rather than a default.

### 2. The receiver is a seat role. It is never `proxenos-agora`

The receiving half is a role a **proxd seat** may serve, config-gated and
default-false, in the shape of `serve_coordinator` (ADR 0020). It stores
received evidence in the seat's own store, alongside — never merged into — its
own audit chain.

`proxenos-agora` is explicitly excluded, permanently, and the exclusion is
already mechanical. The ZDR dependency guard in `.github/workflows/ci.yml`
asserts that **neither `proxenos-mesh` nor `proxenos-agora` takes a
`proxenos-store` or `proxenos-audit` edge** — in the guard's own words, the
serving code "cannot NAME the durable types, so served traffic structurally
cannot reach a seat's store or hash-chained audit log." Any design that gives
agora a durable evidence store fails CI before review.

**That guard also constrains where the receiving handler may live.** It cannot
be in `proxenos-mesh`, because the handler must name audit types. So the
receiver follows the established seam pattern: a handler trait declared in
`proxenos-mesh` — the `A2aHandler` / `InferenceHandler` idiom, where the ALPN is
offered iff a handler is configured, fail-closed — implemented in the daemon or
kernel layer where the store already lives. This is the same shape ADR 0020 used
to embed the coordinator serving half without giving the mesh crate durable
state, so no new architectural pattern is required.

*Rationale:* the coordinator's value is that it is boring and holds nothing. The
receiver's value is that it holds something. They are opposite jobs and belong
in different components even though both are "the other end of a mesh dial." The
existing guard already encodes that distinction; this decision just declines to
erode it.

### 3. Delivery is envelope-gated on a new ALPN; the ALPN registry is append-only

Add `proxenos/attest/1` to the ALPN registry in `proxenos-mesh`, offered **iff**
a receiver handler is configured, fail-closed — the `proxenos/a2a/1` and
`proxenos/inference/1` pattern, with the `proxenos/ssh/1` reservation as the
precedent for naming a service before binding it.

Delivery carries a `CapabilityEnvelope` like every other mesh service. A new
`CapabilityGrant` variant — call it `AuditAttest` — is appended to the lattice
and to `proto/capabilities.proto`, both append-only.

*Rationale:* evidence delivery is a consequential operation over the mesh, so it
is capability-mediated like every other one (Principle 16). Reusing the existing
admission machinery means the seat boundary, the membership gate, and the
revocation sweep all apply for free.

### 4. Two signatures, two domain labels: the envelope authorizes the delivery, a separate attestation signs the evidence

The existing `CapabilityEnvelope` is **not** the vehicle for the evidence
signature, and reusing it would be a category error. It is an authorization
artifact: minted daemon-internal per call, short-lived
(`INFERENCE_ENVELOPE_TTL_SECS` is 300 s), addressed to exactly one
`audience_device_uuid` so a leaked envelope is useless elsewhere, and it wraps a
`grant_payload`. Evidence has the opposite requirements — it must remain
verifiable years later, by a party that was not the audience when it was signed,
and it carries no grant.

So: the envelope authorizes the *dial*, and a distinct **attestation** signs the
*content*, under its own domain label. `proxenos-mesh-cert`'s
`ALL_DOMAIN_LABELS` registry already carries sixteen — the cert, snapshot and
revocation labels at v2 *and* v3, the envelope, voucher and subscribe-bind
labels, the five grant-plane labels (four classes plus the set), and the two
confirmation-words labels — so the per-type, per-version domain-separation
discipline is well established and a seventeenth is an ordinary addition rather
than a new pattern. Adding it means appending to that registry and advancing its
length pin in the same commit. Proposed: `proxenos-audit-attestation-v1\0`.

The container is the `{payload, sig}` idiom used by `DeviceCert` and
`CapabilityEnvelope`: canonical payload bytes plus an Ed25519 signature over
`LABEL || payload`. Signing key is the device's existing capability key (the
cert's tag-9 slot), so no new key class and no cert-format event. Field tags are
append-only from birth and the format gets golden vectors in
`crates/proxenos-mesh-cert/tests/vectors/` like its siblings.

*Consequence worth stating:* because the attestation signs content rather than a
request, evidence is transport-independent. A seat can write an attested segment
to a file and a human can carry it on a USB stick, and it verifies identically.
That is a better property than the delivery protocol it was designed for.

### 5. The attested payload commits to a chain segment and to the authority that produced it

The canonical `AttestationPayload` commits to, at minimum:

| Field | Why it is there |
|---|---|
| `format_version` | the version-profile discipline of every other signed format here |
| `device_uuid` | the attesting seat, resolved against the installed set at verify |
| `genesis_hash` | pins chain lineage and hash-format identity; a verifier can refuse a segment from a foreign or reformatted chain |
| `segment_start_sequence`, `segment_end_sequence` | the closed interval attested |
| `start_prev_hash` | the hash the segment chains *from* — what makes segments linkable |
| `end_entry_hash` | the chain head at segment end |
| `entry_count` | cheap consistency check against the interval |
| `merkle_root` | see decision 6 |
| `attested_at_unix` | when the claim was made, distinct from when events occurred |
| `installed_grant_seq`, `installed_epoch` | **the Proxenos-native part** — see below |

The last row is the reason to build this rather than adopt someone else's.
Proxenos knows, at every moment, which signed grant set and which membership
epoch were installed. Binding those into the attestation means the evidence does
not merely say *what happened*; it says *what authority was in force while it
happened*. A verifier holding the corresponding grant set can check whether the
recorded acts were within the authority that was installed at the time. No other
system in the landscape can make that statement, and it is the natural evidence
half of the factor-signed grant plane ADR 0029 established.

`events_ndjson` — or its protobuf equivalent — travels **beside** the
attestation, not inside it. The attestation commits to the Merkle root; the
entries are the disclosed material. That separation is what makes decision 6
work.

### 6. A Merkle root over the segment, in addition to the chain head

The segment carries a Merkle root over the entry hashes it covers, with a
domain-separated internal-node hash (the `nono.audit.merkle.alpha` construction
is a reasonable model; the label must be Proxenos's own). **Proxenos has no
Merkle tree anywhere today** — this is new, and it should be justified rather
than assumed.

The justification is selective disclosure. The chain head alone proves a chain
to a verifier who holds the *entire* chain. That is the wrong shape for the two
cases that matter:

- showing an auditor, an incident responder, or an org the **three entries that
  matter** without handing over every command you have ever run;
- letting a receiver confirm that a **single** disclosed entry belongs to a
  segment it has already accepted, without re-fetching the segment.

With a Merkle root and an inclusion proof, a verifier checks one entry against
an attested root in logarithmic work and learns nothing about the others. With a
chain alone, partial disclosure is impossible: the entries are only verifiable in
sequence, so proving entry *n* means revealing every entry up to it.

*Rationale for per-segment rather than whole-chain:* a whole-chain Merkle root
must be recomputed as the log grows, which is unbounded work on an append-heavy
store. Per-segment roots are computed once, and segments chain to each other via
`start_prev_hash` / `end_entry_hash`, so the sequence of attested segments is
itself a chain at a coarser granularity.

### 7. The receiver enforces segment continuity — this is what actually defeats rewriting

A receiver refuses a segment whose `start_prev_hash` does not equal the
`end_entry_hash` of the last segment it holds for that `device_uuid`, and
refuses a segment whose `segment_start_sequence` is not the successor of the last
`segment_end_sequence`. Refuse, never skip ahead; the discipline is the grant
plane's install-iff-strictly-greater and the snapshot plane's, applied to a third
artifact.

This is the load-bearing decision, and it deserves to be stated plainly because
decision 4 alone does not solve the problem. Signing the chain moves the trust
boundary from "the SQLite file" to "the capability key at the moment of signing"
— it does not eliminate it. An attacker with host root has the capability key
too, and can attest a fabricated chain.

What they cannot do is make a fabricated chain **chain onto what a receiver
already holds**. Once a segment ending at sequence *n* is off the box, every
entry at or below *n* is frozen: rewriting any of them changes `end_entry_hash`,
and the next segment will not link. The attacker's options collapse to declining
to attest further (visible as a gap, see decision 8) or forking the chain
(visible as a refusal at the receiver).

*So the security property is a function of shipping frequency, not of the
signature.* A seat that attests every hour has one hour of rewritable history. A
seat that attests once and never again has all of it. Frequency policy is
therefore part of the feature, not a deployment detail.

### 8. Acceptance is not verification, and gaps are first-class

Following nono's discipline: a receipt confirms that a receiver authenticated
the delivery and durably stored it. It does not assert that the evidence was
checked. Verification state is a separate query, never a mutation of the
original receipt.

Additionally — and beyond what nono specifies — a receiver exposes the **latest
attested sequence and timestamp per device**, so silence is legible. An attacker
who stops attesting produces no invalid artifact; they produce an absence. An
absence is only detectable if someone can ask "when did this seat last attest?"
and get an answer.

### 9. New audit kinds for the attestation plane itself

Three, appended to `REGISTERED_AUDIT_KINDS` with matching `// AUDITED:` markers,
raising the count from 57 (and updating both CLAUDE.md citations, which
`docs_cite_current_audit_kind_count` checks at every occurrence, not the first):

- `attestation.segment_signed` — a seat attested a segment
- `attestation.delivered` — a receiver accepted it (recorded on the sender)
- `attestation.rejected` — a receiver refused, with an append-only reason
  discriminant set: `not_continuous`, `sequence_gap`, `unknown_device`,
  `revoked_device`, `bad_signature`, `format_unsupported`, `genesis_mismatch`

The receiver's own acceptance is recorded on the receiver's chain, which is
itself attestable. That recursion terminates naturally and is the point: a
receiver's behavior is as auditable as a sender's.

### 10. Shipping is a widening of what leaves the box, so it is phone-tier

Granting `AuditAttest` lets audit payloads — which name hosts, paths, model
identifiers, credential handle ids, and argv hashes — leave the machine. Under
ADR 0034's direction-of-authority rule, that is a widening, so it requires a
trusted display: the phone, not a screenless token.

Revoking it is a reduction and is therefore touch-tier.

---

### Data inventory — **required**

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Attested segment | Audit entry rows for a sequence interval: kind, RFC-3339 timestamp, four actor UUIDs, protobuf payload bytes. Payloads name hosts, guest paths, model ids, credential **handle ids** (never secret material), argv **hashes** (never argv) | Sending seat → receiver over `proxenos/attest/1`, envelope-gated | Receiver's store, in a table separate from the receiver's own audit chain | Receiver-configured; **no default retention is proposed** — an unbounded default is how an evidence store becomes a liability. The sending seat's grant expiry ends future shipping but does not reach already-delivered evidence |
| Attestation artifact | The signed payload of decision 5 plus the Ed25519 signature. No event content | Same path; also writable to a local file | Receiver's store; optionally a local file | Same as its segment. Verifiable indefinitely; verification needs the device cert and the pinned root |
| Local outbox | A pending segment plus its attestation and delivery id, written before the first network attempt | Local only, never leaves the box except as the delivery above | Sending seat's state dir | Until a receipt is recorded, or an operator-configured abandonment bound. **A stuck outbox is a growing plaintext audit copy on disk and must be bounded** |
| Receipts | Delivery id, device uuid, segment interval, accepted-at, verification status | Receiver → sending seat | Both sides' stores | With the segment |
| Attestation-plane audit events | The three kinds of decision 9 | The sending and receiving seats' own audit chains | The ordinary audit store | The audit log's own retention |

### Custody table — **required**

Key material is in scope: the attestation signature uses the device capability
key.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Generation | Provisioner, at device enrollment — a daemon never self-generates a capability key (an unattested key no cert carries can sign nothing anyone accepts) | Ed25519 private scalar in memory | The provisioning flow |
| Storage | Sending seat's mesh key file | On disk, `0600` / owner-only DACL. `CapabilityKey` has no `Display`, no secret accessor, and `Debug` redacts to the public half | Seat owner; **host root** |
| Use | In-process signing over `LABEL \|\| payload` | Never leaves the process | proxd |
| Transit | Not transmitted. The public half travels in the device cert, cert tag 9 | Public only | Anyone holding the cert |
| Backup / recovery | None specific to this ADR. Key loss is a re-key event under the existing device-identity model; already-signed attestations remain verifiable against the old cert for as long as the cert chain is retained | — | — |

**The honest entry is the "host root" cell.** This ADR does not defend the
signing key against an attacker who owns the box; decision 7 is what bounds the
damage. A hardware-resident attestation key would tighten this and is deferred
(see Alternatives).

### Approval surface — **required**

The change adds a grant variant and alters what a human authorizes, so all four
questions are answered.

| Question | Answer |
|---|---|
| **What exactly does the approver see?** | Field by field, on the phone's diff screen: the grant class (`AuditAttest`), the **receiver's device uuid and its human-readable petname held on the signing device**, the seat the grant is for, and the expiry. Not "an attestation grant" — the receiver identity is the whole decision, and it must render as a name the approver already knows |
| **Can a compromised composer change what is signed without changing what the approver sees?** | It must not be able to, and the failure mode to design against is exactly the gortyn/1.1 lesson recorded in `docs/plan-template.md`: a grant whose *class* was renderable while the *binding* was opaque bytes. The receiver device uuid must be a rendered field of the signed payload, not an opaque blob the composer summarizes. If the approver cannot see which machine will receive their audit log, the format is wrong |
| **Is it a diff or an inventory?** | A diff. "Add: ship attested audit to `frigg`" — never a list of N current grants for the approver to re-confirm |
| **Where does human-readable naming come from?** | Approver-side petnames on the signing device, matching the existing membership discipline. A `display_name` field on the wire would be a display-trust problem owned forever |

### Disclosure — **required**

**Disclosure:** a changelog entry and a release note. This is user-visible
behavior change of the most sensitive kind — audit records leaving a machine —
and it must be documented as opt-in, off by default, naming what is transmitted
and what is not (handle ids and argv hashes, never secret material or argv). The
receiver role is a second changelog item, since running one means durably
holding another machine's audit payloads. If the feature ships disabled and
undocumented, the disclosure obligation is not discharged.

## Consequences

- **The trust boundary moves; it does not disappear.** Local tamper-evidence
  becomes tamper-evidence-plus-external-anchoring. History older than the last
  delivered segment becomes effectively immutable; history since it remains
  rewritable by an attacker with host root and the capability key.
- **Shipping frequency becomes a security parameter**, and therefore something
  an operator must be able to see and set.
- **A receiver is a liability as well as an asset.** It durably holds other
  seats' audit payloads. Retention must be explicit and defaulted conservatively;
  this is why the data inventory proposes no default retention rather than a
  generous one.
- **A new signed format joins the frozen family**, with the version-profile,
  golden-vector, and append-only-tag obligations that implies. The mesh-cert
  crate gains a seventeenth domain label and a new vector suite alongside the
  existing cert / snapshot / envelope fixtures.
- **Three new audit kinds**, 57 → 60, with the CLAUDE.md citation update the
  count test enforces at every occurrence.
- **The org story gains its floor.** ADR 0035's organization root can require
  member seats to attest to an org receiver — and because org authority is a
  ceiling and never a union, an org can require attestation as a condition of
  membership without ever gaining the power to read a seat it has not been
  granted.
- **Proxenos becomes able to produce evidence someone else can check.** The
  assessment scored audit as one of Proxenos's three leading dimensions, so this
  is not a lagging score being rescued — it is the one gap named inside a
  strength, and closing it is what turns a local property into a transferable
  one.

## Alternatives considered

1. **Do nothing; the local chain is enough.** Rejected — it is the finding. The
   chain detects accident, not adversary, and the project's own comparison scored
   this honestly.
2. **Reuse `CapabilityEnvelope` for the evidence signature.** Rejected on three
   independent grounds: a 300-second TTL versus evidence that must verify for
   years; binding to a single `audience_device_uuid` versus evidence any party
   should be able to check; and a `grant_payload` field that evidence has no use
   for. Reusing it would also entangle two formats whose freeze schedules should
   be independent.
3. **Make `proxenos-agora` the receiver.** Rejected, permanently. The crate has
   no persistence API by design, and the ZDR dependency guard already fails CI on
   a `proxenos-store` or `proxenos-audit` edge from either `proxenos-agora` or
   `proxenos-mesh`. This is the alternative most likely to be re-proposed by
   someone who has not read the crate docs — it looks like the obvious answer,
   since the coordinator is already the thing every seat dials — which is why it
   is named here rather than left implicit.
4. **Adopt nono's `audit-delivery-v1` wholesale.** Rejected. The transport and
   receipt discipline are worth borrowing and are borrowed. The enrollment model
   assumes a tenant and an operator-provisioned bearer token — an account, which
   is the property Proxenos most wants to keep — and
   `canonical_session_digest_payload` commits to a session model Proxenos does
   not have.
5. **Sign every audit entry individually.** Rejected. Per-entry signatures cost a
   signature per append on the hot path, and buy nothing over a Merkle segment:
   selective disclosure is already available from an inclusion proof, and
   per-entry signatures still do not stop an attacker who holds the key from
   re-signing a rewritten history. Decision 7 is what stops that, and it works at
   segment granularity.
6. **Whole-chain Merkle root instead of per-segment.** Rejected — unbounded
   recompute on an append-heavy store, for no additional property.
7. **A hardware-resident attestation key (TPM / Secure Enclave on the seat).**
   Deferred, not rejected. It would close the "host root holds the signing key"
   row of the custody table, which decision 7 currently mitigates rather than
   solves. It is a natural companion to ADR 0035's TPM-backed organization root
   and should be evaluated with it rather than separately.
8. **Publish to a transparency log rather than a receiver.** Deferred. It is a
   stronger anti-equivocation answer than a single receiver and is the obvious
   direction if split-view resistance ever becomes a requirement — the mesh
   crypto review already records the absence of split-view detection as a known
   gap. It also introduces a public artifact and a third-party dependency, both
   of which conflict with the no-account posture, so it is not the first cut.

## Acceptance criterion

A recorded capstone on real hardware, plus one discriminating negative test.

1. **Two seats, one receiver.** Seat A attests a segment; seat B, serving the
   receiver role, accepts it and issues a receipt with verification pending.
   Recorded as `results/*.jsonl` in the house style.
2. **Third-party single-entry verification.** A verifier holding only the
   attestation, one disclosed entry, its inclusion proof, seat A's device cert,
   and the pinned root confirms the entry belongs to the attested segment —
   **without** possessing the rest of the log. This is the property that
   justifies the Merkle root; if it is not demonstrated, decision 6 is not
   earned.
3. **Continuity refusal, proved to discriminate.** Rewrite a historical entry on
   seat A, recompute the chain forward so `verify_chain` reports `valid: true`,
   attest the next segment, and confirm the receiver **refuses** with
   `not_continuous`. Then splice the check out and confirm the same run is
   accepted — the test must be shown to fail on the pre-fix code, per the
   repo's close-text discipline. This is the acceptance criterion that matters;
   the others are plumbing.
4. **Gap legibility.** Stop attesting on seat A; confirm the receiver's
   last-attested query reports the stale timestamp rather than silence.
5. **Invariants intact.** No new allowed-`unsafe` crate; the ALPN registry grows
   by exactly one append; `proxenos-agora` gains no persistence and its
   dependency guard stays green; audit kinds land at 60 with both CLAUDE.md
   citations updated; the new signed format ships with golden vectors and refuses
   an unknown `format_version` closed.
