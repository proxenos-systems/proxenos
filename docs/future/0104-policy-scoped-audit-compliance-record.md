# future/0104 — Policy-scoped, independently verifiable audit evidence

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking any planned release. Required before claiming a
> complete, independently verifiable enterprise compliance record; collection
> and dashboards alone do not establish that claim.
> **Trigger:** an enterprise design partner needs portable audit evidence,
> reporting obligations, or organization-resource access conditioned on audit
> freshness; also review before implementing ADR 0033.
> **Related:** [ADR 0033](../decisions/0033-off-box-audit-attestation.md),
> [ADR 0035](../decisions/0035-organization-root-of-trust.md),
> [future/0004](0004-audit-sequence-reservation.md),
> [future/0034](0034-ee-tier-and-scale-storage.md).
> **Note:** Design input from the enterprise-audit discussion. Nothing in this
> note is implemented or scheduled. It refines the draft attestation proposal;
> it changes no shipped authority, audit format, or enforcement default.

## Decision

Build toward a **policy-scoped, continuity-verified evidence record**. An
auditor supplies trusted keys, an expected device roster, a reporting interval,
and a coverage policy, then checks portable evidence without consulting the
hosted database. Every expected device/interval has an explicit result:
evidence verified, evidence insufficient, or an observed policy violation.
Missing devices and reporting gaps remain visible after service recovers.

This is a conditional assurance claim. A signature authenticates a statement
by a key holder; a hash commitment binds bytes. Neither proves the statement
describes reality. A compromised daemon holding its key can omit an operation
before sequence assignment, append plausible events to the last accepted hash,
and keep heartbeats fresh. It need not fork the chain or fall silent. Even a
reporting gap is not guaranteed in that attack.

The enterprise promise therefore assumes the Proxenos reference monitor and
its audit emission paths are functioning correctly during the assessed period.
Source review and fault-injection tests support that assumption; checking a
signature cannot establish it. Host activity outside the covered Proxenos
operations is excluded. Regulatory sufficiency requires a separately defined
control scope; this note does not certify a regulatory framework.

### What each verifier result means

| Property | Evidence and trust needed | Limit |
|---|---|---|
| Statement provenance | Device signature, historical certificate and membership, independently pinned trust root | The key holder made the statement; the bytes may describe invented events |
| Integrity and sequence continuity | Canonical entries, authenticated segment bounds, previous accepted checkpoint | Detects changed, omitted or reordered entries within the committed interval; cannot detect an operation never recorded |
| Reporting coverage | Independently supplied signed enrollment roster and profile history, expected interval, receiver receipts and clock | Identifies missing devices, late delivery and silence; a fresh fabricated heartbeat still passes |
| Policy evaluation of recorded acts | Signed policy/grant artifacts, per-operation inputs and state references | Some decisions can be replayed; missing inputs mean insufficient evidence, and policy identifiers alone do not prove installation or enforcement |
| Outcome | Correlated intent and terminal events, optionally corroborated by the target service | Intent is not completion; a crash can leave an outcome unknown |

Keep these dimensions separate in the verifier output. A byte-valid but late
segment remains late; a complete delivery with an allowed policy violation
remains a violation. Do not label either simply `compliant: true`.

### Present substrate and gaps

The [audit crate](../../crates/proxenos-audit/src/lib.rs) already supplies a
typed event registry, per-seat sequences, actor fields and SQLite storage.
Its [hash layout](../../crates/proxenos-audit/src/hash.rs) is permanent.
The [IPC queries](../../proto/ipc.proto) support cursor paging and peer reads,
but `AuditEntry` exports neither stored hash column. An exporter could compute
a chain over returned values; it could not compare that chain to an
authenticated commitment from the producer. Peer reads are not a durable
collector, and their `SystemMetadata` gate is not an enterprise audit-reader
role. `append_or_log` can lose an event without leaving a sequence gap.

Local SQLite transaction completion also needs a stated failure model. The
store uses WAL with `synchronous = NORMAL`; that is not a promise that every
acknowledged transaction survives power loss. A strict audit-before-effect
profile must specify and test the actual persistence barrier. The deferred
sequence-reservation optimization in future/0004 cannot turn an in-memory
reservation into durable evidence.

### Smallest implementation, in dependency order

1. **Declare the coverage contract and expected population.** A versioned,
   signed audit profile names covered operations, required event fields and
   lifecycle pairs, supported schemas, checkpoint and outcome deadlines,
   maximum offline allowance, failure policy, receiver identity and retention.
   A separately governed enrollment manifest names the expected devices and
   streams with effective boundaries. The receiver derives expectations from
   these artifacts, never from the set of devices that happened to report.
   Profile/roster changes are themselves retained and signed; a new version
   cannot retrospectively excuse a missed deadline or remove a missing device.

2. **Record intent durably before a covered effect.** Authorize, durably record
   intent with a unique operation ID, then perform the effect and record its
   outcome against that ID. An intent-write failure refuses new covered work.
   A crash between intent and outcome leaves `unknown/pending`, not success.
   Concurrent executions need actual correlation IDs; adjacency on a chain or
   a shared argv hash is insufficient. Refusals remain refusals when their
   audit write fails. Revocation, termination and other authority-reducing
   safety actions must still run: latch audit degradation and block subsequent
   authority-using work covered by the profile. The latch is sticky across
   restart, reported through health/checkpoint state, and never requires the
   failed audit append to succeed first. If its own durable storage fails,
   stay degraded in memory and require explicit recovery after an unclean or
   unverifiable startup. Recovery records the uncertainty; it cannot restore
   a missing event. This requires an emission-site inventory and fault tests,
   not a blanket replacement of every `append_or_log` call.

3. **Export and sign complete segments.** Reuse ADR 0033's opt-in `AuditAttest`
   capability, receiver binding and separate content signature. Export the
   exact fields and bytes committed by the existing hash layout, including
   stored `prev_hash` and `entry_hash`; retain raw payloads and timestamp
   representations. Do not hash a JSON projection or alter `compute_entry_hash`.
   The current row UUID is not part of that hash input and must not silently
   become an authenticated identity. Use device + stream + sequence for
   evidence identity, or explicitly commit any additional fields in the new
   wrapper. Full segments need no Merkle tree; selective disclosure can follow
   in a separately versioned profile.

   The first profile exports every payload in the selected chain interval,
   including events outside the policy's required operation set. Export consent
   and reader authorization must cover that inventory. A category-filtered
   dashboard is possible, but a filtered export must not masquerade as a complete
   segment; refuse it when full disclosure is unauthorized, or use a later
   selective-disclosure profile with explicitly narrower verification claims.

   The signed wrapper binds format/profile version, device/certificate identity,
   enrolled stream identity, sequence bounds/count, start previous hash, end
   hash, audit-profile digest, claimed grant/membership state, boot ID and
   producer time. The shared genesis constant is a format anchor, not a unique
   device or stream ID. Reboots continue the same chain. A new stream requires
   an authorized enrollment/reset record linking the previous checkpoint and
   marking any discontinuity; a fresh ID cannot silently clear a gap. A boot ID
   is producer-reported context, not proof against rollback.

   A single grant sequence sampled at segment end cannot describe every action
   in a segment spanning updates. Bind per-operation state references, or cut
   segments at serialized state transitions and retain the transition records.
   Archive the actual signed policies, grants and membership snapshots needed
   to evaluate those references. Missing subject, request, budget or time inputs
   yield `insufficient evidence`; a signed digest does not manufacture them.

4. **Anchor externally, with bounded delivery and explicit coverage gaps.** A
   durable, bounded outbox retries the same signed bytes and delivery ID until
   receipt. A dedicated receiver authenticates the sender and validates the
   segment hashes/signature, then atomically advances the stream's durable
   checkpoint only when its start is the successor of the previous end and
   its previous hash matches. Same ID/same content returns the original
   receipt; same ID/different content or conflicting successors are refused.
   A receipt binds the submitted artifact digest, stream, sequence interval,
   receiver identity and receipt time. `Stored`, `chain verified` and `policy
   evaluated` are distinct states. A quarantine receipt for invalid material
   must never advance the verified head.

   Anchor enrollment at genesis or an explicitly approved starting checkpoint;
   pre-enrollment history has no earlier external witness. Retain accepted
   segments and receipts before acknowledging durability. Later alteration of
   that accepted prefix is detectable while the independent copy survives.
   A malicious producer can still invent a valid suffix, so the receiver makes
   no claim to detect all forks or suppressed operations.

   Idle seats send freshness assertions naming their latest checkpoint and a
   receiver challenge or replay-protected reporting counter. The receiver uses
   its own clock to check deadlines; producer timestamps do not establish event
   time or a global order across seats. Receipt time establishes that submitted
   bytes existed by that time only under trust in the receiver's clock and
   honesty. A late backfill can repair sequence availability, never erase the
   historical delivery violation. After an unrecoverable hole, retain the old
   stream as incomplete and require an explicit reset; do not accept a silent
   jump. Outbox pressure or a reporting deadline can block new covered work
   under the profile, but never require keeping revoked authority alive.

5. **Retain portable evidence and build the read product over it.** Keep signed
   segments, receipts, profile/roster history, certificates, grants and
   revocation/key-rotation records in storage with an enforced retention lock,
   under an administrative boundary separate from the sending endpoint.
   Postgres is a reasonable initial query index; it must be rebuildable from
   those artifacts. Introduce explicitly scoped audit-read/export authorization
   for receiver access rather than inheriting fleet-wide `SystemMetadata` reads;
   bind reader role, tenant, permitted seats/categories and export scope.
   Retention-lock administration, access/export, legal holds,
   deletion and profile changes need their own governed audit trail. Checksums
   and signatures detect alteration; they do not recover deleted evidence.
   Historical validation uses the relevant trust/policy state and anchored
   receipt time, with explicit handling of subsequently reported compromise.
   Do not reject all historical evidence merely because a certificate expired
   today, or accept backdated device claims merely because its signature fits.

6. **Ship an offline verifier and explicit report boundary.** Its trusted input
   is the organization's independently obtained keys, profile/roster history,
   requested time interval, and required starting/ending checkpoint or witness
   view. The untrusted bundle cannot supply its own sole root of trust or choose
   a conveniently earlier report cutoff. Check certificates, content signatures,
   entry/segment continuity, reporting deadlines, policy references and required
   lifecycle pairs. Report unsupported versions and missing artifacts explicitly.
   Keep the verification format and implementation in the open core; multi-user
   administration, hosting and reporting belong in `ee/` under ADR 0010.

The receiver is an opted-in proxd seat role, never `proxenos-agora`. Its
organization layer owns record access, retention and reporting, not a new
ability to issue personal device authority. An org may condition access to its
own resources on fresh evidence under an explicit grant. Revoking export or
detaching stays possible; access may then cease and the reporting interval
closes visibly. Already received evidence follows its disclosed retention
policy. None of this turns ADR 0035's ceiling attachment into consent to read.

### Trust and the optional stronger profiles

The first increment trusts the organization-controlled receiver, its clock and
retention boundary. That permits independent checking of exported evidence
without trusting a dashboard's verdict. It does not withstand endpoint and
receiver collusion or a receiver selectively withholding the latest checkpoint.

If those are in scope, send checkpoint digests and signed receipts to a
customer-controlled witness under separate administration. The witness enforces
continuity and publishes an authenticated view of expected streams and latest
checkpoints; the auditor obtains that view independently. A signature from a
second key on the same server is not a second trust boundary. A public
transparency service is optional; no audit payload needs to leave for the
witness to detect conflicting checkpoints it actually observes. Hidden branches
never presented to any independent observer remain undetectable.

Periodic export also leaves an unanchored suffix. For a requirement that every
authorized operation have off-box evidence *before* execution, require a
durable receiver receipt for its intent before allowing the effect. This adds
network latency and makes receiver availability part of execution availability;
an offline grace period weakens that specific guarantee. Even this profile
cannot guarantee an outcome record after a crash, or stop a compromised host
from performing an operation outside the reference monitor. Target-service
receipts can corroborate outcomes for operations where the service cooperates.

Hardware key custody reduces key extraction risk. Proving which collector ran
and whether it mediated an operation needs a separately designed trusted
execution/attestation boundary and its own assumptions. A software-reported
build digest or a TPM-held key signing arbitrary inputs supplies no such proof.

### Data inventory

Activation requires explicit finite durations `R_evidence`, `R_index`,
`R_export` and `R_outbox`, a byte cap for the outbox, and reporting/offline
deadlines. `R_index <= R_evidence`; dependent verification artifacts live at
least as long as the evidence they validate. A recorded legal hold overrides
expiry until an authorized release. No numeric retention policy is selected
here, and activation with an unspecified duration is refused.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Segments and checkpoint/health assertions | Canonical event payloads, actors, hashes, state references and reported health; paths, destinations, model/handle IDs and error text can be sensitive | Seat → explicitly authorized receiver | Receiver evidence store; seat outbox pending receipt | `R_evidence` after receipt, extended by legal hold |
| Policy, roster and historical trust material | Signed expectations, certs, grants, membership, rotations, compromise notices, stream resets | Authorized issuers → receiver/verifier | Evidence store and verifier bundle | Through expiry of the last dependent evidence under `R_evidence`, including holds |
| Receipts and optional witness checkpoints | Artifact digest, device/stream, sequence, receiver time and signature | Receiver → seat; optionally receiver → independent witness | Each recipient's durable store | `R_evidence`, including holds; witness retention agreed before activation |
| Pending outbox | Exact signed bytes and delivery ID | Seat-local until delivery | Bounded local durable store | Until durable receipt, at most `R_outbox`; exhaustion stops covered work and requires explicit gap/recovery handling, never silent deletion |
| Search projections | Decoded audit fields and derived verdicts | Evidence store → index/UI | Postgres or selected index | `R_index`; expiry cannot delete still-retained source evidence |
| Governance trail | Profile/roster changes, data access/export, retention, legal hold, reset and recovery decisions | Administrative service → evidence store | Separate governed audit stream | `R_evidence` from the action or the end of its last dependent record's retention, whichever is later, plus holds |
| Exported verification bundles | Requested evidence and its dependencies | Receiver → authorized auditor | Auditor-controlled storage | `R_export` under an agreed recipient policy; export revocation cannot remotely delete copies |

Export review must cover free-text fields and their sanitization; typed payloads
are not automatically free of secrets. The intended inventory excludes prompt,
completion, plaintext credentials and full argv. Expanding it requires a new
disclosure/approval decision rather than a debugging toggle.

### Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Provisioning | Existing personal/device provisioning; separately authorized org and receiver provisioning | Device capability key as today; distinct profile/receipt/witness signing keys in the chosen keystore | Their respective authorized provisioners; verifier pins public trust separately |
| At rest | Device key file per ADR 0033; org/receiver/witness keystores in their respective administrative domains | Device key accessible to host root; protection of new service keys specified before deployment | Device owner/root; separately scoped service operators |
| Use | proxd signs segment content; org signs policy/roster; receiver signs receipts; witness signs its view | Canonical bytes with distinct signature domains | Each service/key's authorized process; a compromised signer can make false statements |
| Transit | Evidence contains signatures, certificates and public keys | No private signing key or application credential travels with the evidence | Authorized receiver/auditor sees public verification material |
| Backup/recovery | Each signer follows its documented keystore recovery policy | Device key backup unchanged; service key backup protected within its administrative domain | Recovery custodians; loss/re-key is explicit and cannot authorize retrospective stream replacement |
| Rotation/history | New signing key activation is separately authorized; old verification material stays with evidence | Public keys, certs, activation boundaries and compromise notices | Verifiers; private-key retention is not required to verify old signatures |

### Approval surface

| Question | Proposed answer |
|---|---|
| What exactly does the approver see? | Seat and receiver identities, audit categories, profile version, reporting/offline deadlines, retention, optional witness, and the effect of stopping export on org-resource access |
| Can a compromised composer change what is signed without changing what is shown? | Receiver, scope and every authorization-relevant profile change must be rendered from the signed bytes on the trusted display. An opaque profile digest alone is insufficient. Broader collection/new recipients require renewed approval; an org policy cannot widen the export grant |
| Is it a diff or an inventory? | Explicit changes from the approved profile and enrollment; interval boundaries and resets are visible, including any loss of prior coverage |
| Where do readable names come from? | Approver-held petnames and trusted administration records, never an unverified name supplied beside a key or digest |

**Disclosure:** this documentation PR changes no runtime behavior. A future
implementation needs release notes and enrollment UI explaining export,
retention, the selected failure/offline behavior, the distinction between
cryptographic verification and endpoint truth, and how to revoke export.

## Alternatives considered

- **Central SQL ingestion alone:** useful observability, but an index export
  cannot authenticate its own history or expected population.
- **Device signatures alone:** authenticated self-reporting; the holder can
  sign a rewritten prefix unless an independent receiver retained an anchor.
- **Merkle selective disclosure in the first increment:** useful for narrowly
  scoped auditors, but full segments already support verification. An inclusion
  proof also cannot show that omitted records were irrelevant to a policy check.
- **Mandatory public ledger or hardware attestation:** additional assumptions,
  deployment requirements and threat models; neither is required for the
  receiver-trusting profile. A private independent witness is a smaller option
  when receiver collusion is in scope.
- **Collector signing key in hardware as proof of truthful collection:** key
  protection alone does not establish what code requested the signature or
  whether every covered operation passed through it.

## Risks

Availability trades are explicit: local persistence, receiver receipt deadlines
and a strict receipt-before-effect profile can stop new work. Safe reduction
remains available. Outbox growth, audit recursion from shipping its own events,
receiver saturation and time skew need bounded behavior and observable recovery.

An untrusted host can conceal audit degradation, forge its subsequent events or
report a false profile/boot ID. No checkpoint cadence bounds that future lying;
cadence only bounds unanchored history under healthy delivery. A retained anchor
protects the already accepted prefix against contradictory replacement. Key
compromise and missing external evidence can leave an interval inconclusive.

Org-readable audit metadata creates a new custody obligation. Keep the receiver
separate from ZDR coordination, scope readers/exporters explicitly, and test
retention locks and backups against the actual administrator roles. A restore
must preserve receiver head and historical violations; resetting a database is
never an implicit new enrollment. The restore/re-enrollment runbook must explain
which evidence can no longer be claimed after loss.

## First milestones

1. **Coverage specification and emission inventory.** Enumerate covered paths,
   event fields, correlation IDs, durability barriers and authority-reducing
   exceptions. Inject audit/disk failures and crashes before intent, before
   effect and before outcome; verify refusal, safe reduction, sticky degradation
   and unknown outcome without claiming missing events have been recovered.
2. **Full-segment export and verification.** Freeze the versioned wrapper,
   byte layout, signing domains, transition/reset rules and approval display.
   Golden vectors and negative tests reject altered payload/timestamp bytes,
   missing/reordered rows, unknown versions and conflicting stream identities.
   Preserve the existing audit hash function. Test a fabricated but correctly
   signed suffix explicitly: integrity passes and no behavioral-truth claim
   appears in the report.
3. **Receiver, outbox and retention.** On two real seats, demonstrate idempotent
   retry, atomic head advance and receipt after durability, concurrent successor
   refusal, idle freshness, outbox exhaustion and restart recovery. Backfill
   repairs bytes without erasing a delivery violation. Never let a quarantine
   receipt or stream reset silently make an incomplete interval verified.
4. **Independent report and central governance.** Verify an exported bundle with
   the hosted service unavailable and its Postgres index absent. Supply expected
   roots, roster and cutoff separately. Omit a whole device, tail, historical
   grant artifact and outcome in separate tests; report the specific deficiency.
   Test profile transitions, late recovery, cert expiry/rotation, revoked export,
   cross-tenant/read-scope refusal, legal hold and restore without deleting the
   historical violation. Refuse a full-segment export when the reader cannot
   access all its payload categories. A recreated query index yields the same
   evidence-based results. An optional witness
   profile additionally detects a receiver-provided view stale against the
   independently obtained witness checkpoint.

## References and scope boundaries

- [ADR 0033](../decisions/0033-off-box-audit-attestation.md) owns the proposed
  opt-in transport, receiver role and content-signature mechanism. This note
  supplies the bounded claims, minimum full-segment profile and governance work.
- [ADR 0035](../decisions/0035-organization-root-of-trust.md) keeps org ceiling
  authority separate from audit-read/export consent.
- [ADR 0010](../decisions/0010-coordinator-open-closed.md) and the
  [commercial workspace](../../ee/README.md) define the open verification floor
  and enterprise administration boundary.
- [future/0004](0004-audit-sequence-reservation.md) owns write-path performance;
  its deferred queue must preserve the chosen profile's persistence barrier.
- [future/0034](0034-ee-tier-and-scale-storage.md) owns storage scaling; choosing
  a database neither establishes evidence truth nor changes coordinator ZDR.
- [future/0087](0087-destroy-as-loser-emits-no-audit.md) and
  [future/0088](0088-termination-reason-records-a-kill-that-may-not-have-happened.md)
  are concrete emission/semantic issues the coverage inventory must assess.
- [ADR 0031](../decisions/0031-agent-durable-principal.md) supplies proposed
  durable agent identity when attribution across sessions is required. It is
  not a prerequisite for a device/user/session-scoped evidence product.
