# ADR 0029 — Factor-signed grant records (the third authorization plane)

> **Status:** Accepted
> **Date:** 2026-08-08
> **Ratified:** 2026-08-18 — the gortyn/phase-1 increment-0 spike executed
> its gates (G1–G5 the criterion; G6 recorded, its human-mediated baseline
> deferred to the ceremony-v5 grant block): evidence
> `docs/prds/gortyn/results/M1.1-d.jsonl` + transcripts; per-gate close
> texts in the phase-1 PRD §Spike gates; runbook
> `docs/prds/gortyn/phase-1-grant-arming-runbook.md`.
> **Amended:** 2026-09-29 — a prompt-marked record is also spendable at
> runtime by a user-verified factor whose approval scope covers the enforcing
> seat (decision 6), and the rejected interim desktop-approval channel answered (both at the
> gortyn/phase-6 planning, under ADR 0034); 2026-08-17 — seat
> self-identification on decision 3, and the
> ratified staleness posture on decision 4 with its narrowing clause recast to
> as-built (both at gortyn/1.1 Chunk C, the first enforcement points);
> 2026-08-13 — the canonical wire language on decision 1 (unknown
> tags stay accepted; ambiguous encodings do not), refined twice after
> ratification: the failure-granularity clause (an ambiguous nested wrapper
> drops its record rather than refusing the set) in the implementing commit,
> and the scoping rationale corrected against the voucher plane
> (`future/0070`) once it was checked; 2026-08-12 — version-profile,
> rollout, and retirement discipline in decision 10; 2026-08-11 —
> typed-principal addenda on decisions 1, 2, and 8 (the subject stays untyped;
> the acting principal is a post-A3 binding-plane dimension).

Proposed at the gortyn track opening; flipped to Accepted when the
gortyn/phase-1 increment-0 spike passed its gates (G1–G5) — the model is
ratified by execution, not by landing (see `Ratified:` above). PRD:
[`docs/prds/gortyn/phase-1-capability-grant-model.md`](../prds/gortyn/phase-1-capability-grant-model.md).

## Context

Three launch consumers need human-rooted, offline-verifiable authorization
that neither existing plane provides: SSH stream admission at ALPN accept
(gortyn/phase-2), per-signature ssh-agent verdicts (gortyn/phase-3), and
hosted inference-egress budgets. The in-daemon capability engine
(foundation/phase-2) mediates *sessions* on one seat; the capability
envelope (byzantion/phase-3) lets a *seat* present an engine grant across
the mesh, signed by its own capability key. Neither can say "a human
authorized this class of operation on this seat" — the daemon can mint
engine grants at will (by design, ADR 0007), and the envelope's authority
roots in the seat, not the phone.

The trust substrate this builds on is already frozen: the v2
`LABEL || payload` root-signed artifact discipline with per-type domain
labels (ADR 0019); the relay voucher as the proof that a **parallel**
root-signed artifact family can be added with no format break (ADR 0028
decision 3); device-scoped revocation as the only revocation namespace, with
presentation-based verification recorded as the revisit trigger
(byzantion/1.2 freeze, item ②); certs at `chain_depth` 1 with no
intermediate authority type; and Proxenos Root's bounded egress with
file-based ceremony I/O as a load-bearing isolation property.

## Decision

1. **A grant record is a root-signed authorization tuple**: {grant id,
   subject user (`UserId`), seat scope (`device_uuid`), capability class,
   class-specific binding, not-before, TTL, optional use-count,
   human-in-loop mark}. The last of these is present **in v1 rather than
   appended later**, and the reason is general enough to state here: prost
   drops an unknown tag silently, so appending a tag is safe only for a fact
   a v1 verifier may correctly *ignore*. Anything a verifier must not ignore
   fails **open** when appended — old verifiers drop the new restriction and
   allow exactly what it was added to forbid. A constraint therefore arrives
   as a new `(class, format_version)` record profile with its own per-class
   label, which refuses by name on every verifier that predates it. It is the
   next parallel `LABEL || payload` artifact family in the ADR 0019
   discipline, with **per-class, per-version domain labels** (append-only
   constants, never edits; the voucher precedent). Seat scope is
   `device_uuid` — the cert-bound fleet-unique identity, resolved to the
   live `EndpointId` through the installed snapshot at verify time —
   never a hostname (naming is advisory) and never a bare transport key
   (not fleet-unique, rotates). The signed scalar identifiers have one
   cross-language wire form: grant ids match
   `[a-z0-9]+(?:-[a-z0-9]+)*`, and `subject_user` is `UserId`'s canonical
   lowercase, hyphenated UUID display form.
   - *`device_uuid` stayed free-form in shape and was NOT given a grant-only
     grammar.* **Superseded at gortyn/1.1 — see the closing note on this
     bullet.** That namespace belongs to the frozen cert plane, so narrowing it
     here alone could have stranded a legitimately enrolled seat. What every
     `device_uuid` position in a grant DOES enforce — the record's
     `seat_device_uuid`, the set's `scope_device_uuid`, and the dialer and
     requester sets inside bindings — is that the identifier carries only
     allowed scalars under a frozen rule: **Unicode 17.0 `Cf ∪
     Default_Ignorable_Code_Point`, plus `Cc`, plus U+2028/U+2029**, refused
     at mint and independently at verify. The version is pinned normatively,
     and the refused set is committed as a machine-readable UCD-derived
     fixture (`grant-v1-refused-scalars.json`, byte-checked against the
     predicate over every Unicode scalar) — a second implementation conforms
     to that file, never to its platform's current Unicode properties.
     Ordinary spaces are NOT refused. Enforcing it on two of four positions
     and not the other two was incoherent, since the seat name is the most
     approval-visible field a grant carries.
     *Superseded at gortyn/1.1 by [ADR 0030](0030-device-identity-returns-to-uuid.md):
     once the fleet re-enrolled under phone-minted UUIDs at epoch 18, the
     stranding risk that justified the free-form stance was gone. All four
     `device_uuid` positions — the record's `seat_device_uuid`, the set's
     `scope_device_uuid`, and the dialer and requester sets inside bindings —
     now enforce the canonical grammar (`is_canonical_device_uuid`: exactly 36
     bytes, lowercase hex, 8-4-4-4-12) at mint **and** independently at verify,
     and `subject_user` carries the same grammar. For those positions the
     canonical form subsumes the emptiness, length, and frozen-scalar checks
     spelled out above: a 36-byte lowercase-hex-and-hyphen string can hide no
     invisible, confusable, or oversized identifier. The frozen scalar rule
     itself is NOT retired — it still governs the free-form strings a binding
     carries (`grant_v1_string_has_allowed_scalars`, applied in
     `proxenos-grants`), and its committed UCD fixture remains the
     cross-language contract for those.*
   - *This closes the invisible-character class only.* Spaces, mixed case, and
     every visible script remain legal, so a Cyrillic homoglyph is still
     indistinguishable from its Latin twin on an approval line. Closing that
     needs a positive charset grammar at **enrollment** — a strictness change
     to a frozen format and therefore its own decision, not this one. That
     decision is now [ADR 0030](0030-device-identity-returns-to-uuid.md)
     (2026-08-09): device identity returns to ADR 0011's phone-minted UUID at
     cert/snapshot v3, closing the confusable class for seat identifiers by
     removing free-form names from the wire entirely. Until that ceremony
     lands, the signing device MUST render identifiers defensively: resolve
     seat and scope only from its own membership baseline rather than
     composer-supplied text, refuse unknown identifiers, escape controls,
     whitespace, bidi and default-ignorable characters visibly, apply no
     normalization or case folding (checking Unicode scalars one by one, per
     the committed fixture), and disambiguate visually colliding members. The
     rendering half of that contract needs cross-language vectors, not prose.
     *Discharged at gortyn/1.1 session B (the ceremony this clause was
     scoped to): seat identifiers left the wire (ADR 0030), the Swift side
     conforms to the committed scalar/UUID/words fixtures with
     cross-language vectors, and the disambiguation duty landed as the
     petname-collision flag — a colliding proposal is flagged naming the
     prior bearer by petname + uuid fragment + confirmation words, never
     silently rendered alike.*
   - *Amended 2026-08-11 (the typed-principal decision, operator-ratified).*
     The subject stays the untyped human `UserId` **permanently**; the typed
     acting principal is a per-class binding dimension, post-A3, never a
     record field. The fail-open rule above governs fields appended to
     artifacts old verifiers *accept* — under the binding path its predicate
     is vacuous, because no v1 artifact ever carries principal semantics:
     principal-bearing grants are v2-labeled per adopting class and refuse at
     `UnsupportedVersion` before any signature check, so there is no field
     for a v1 verifier to drop. The record's own placement test agrees:
     `human_in_loop` sits on the record as class-agnostic policy *about* the
     grant; the principal is set-valued, attenuable, per-class in policy, and
     renderability-critical — a dimension of what the grant *reaches*. And
     until attribution plumbing exists, a typed subject would be revocation
     theater: agent requests are indistinguishable from the human's and
     simply ride the human's grant. Schedule and duties: the phase-1 PRD's
     resolved open-decision entry (the phase-3 increment-2 window).
   - *Amended 2026-09-04 (gortyn/phase-3 re-partition).* The phase-3
     increment-2 window named above is now
     [gortyn/phase-4](../prds/gortyn/phase-4-mesh-agent-forwarding.md);
     schedule and duties unchanged.
   - *Amended 2026-08-13 (the canonical wire language, operator-ratified).*
     **Unknown TAGS stay accepted; ambiguous ENCODINGS do not.** The append-only
     rule above is about *tags* — which additive facts a v1 verifier may
     correctly ignore — and it is unchanged. It says nothing about how a given
     field set may be spelled in bytes, and prost's acceptance there is wide:
     non-minimal varints in keys, length prefixes and values; a repeated
     occurrence of a non-repeated tag (last-wins, so two `seat_device_uuid`
     fields make one signature name two seats); a `uint32` varint that silently
     truncates (`class = 0x1_0000_0001` decodes as `1` and resolves the
     ssh-admission label); `bool` spelled by any of 2⁶⁴−1 nonzero values inside
     a human-approved artifact; and proto3 group wire types, which the language
     does not have. Each is a distinct byte string mapping to a message a
     conforming second implementation could map differently — and the A3 golden
     vectors cannot see any of it, because every vector is produced by our own
     encoder and is therefore already canonical.
     Grant-plane payload bytes are therefore **wire-scanned at verify**, after
     the signature and before the shape guards, under eight rules: minimal
     varints in all three positions; a varint on a known tag fits its declared
     type; group wire types refused; non-decreasing tag order; no repeat of a
     known non-repeated tag; a known tag carries its declared wire type; unknown
     tags accepted, repeatable, and free to carry any of the four legal wire
     types; and exact termination with no trailing or truncated bytes and no
     field key above the wire grammar's ceiling — a key varint above
     `u32::MAX`, equivalently a tag above 2^29 − 1, protobuf's own
     field-number bound (the ceiling clause added 2026-08-13 with the
     post-cut review's F1 fix, so this recital and the manifest state the
     same eight rules). Scoping
     the no-repeat rule to *known* tags is what preserves this decision's
     evolution path: a future additive field may legitimately be `repeated`, and
     a v1 verifier cannot know which unknown tags are plural.
     Two consequences are deliberate. **The rule set is stricter than protobuf
     requires** — non-decreasing order in particular is a dialect, chosen because
     the direction is cheap to reverse (loosening a verifier is an acceptance
     widening under the usual reader-first rollout) while the opposite is not:
     adding a constraint post-freeze arrives as a new profile per class, by this
     very decision. **And the scan descends one level into the `GrantRecord`
     wrapper** nested in a set, because a wrapper body spelling
     `payload_A, payload_B, sig_A, sig_B` is tag order 1,1,2,2 — legal under the
     ordering rule, caught only by the no-repeat rule — and yields two coherent,
     validly root-signed records to two readers, letting one signed set install a
     record on one implementation that revocation-by-omission removed on another.
     *Failure granularity was settled during implementation, not at ratification
     — the clause below is the refined one.* It follows the existing
     drop-don't-fail rule rather than the container's: the set's OWN framing
     hard-errors, but an ambiguous wrapper DROPS that record and installs the
     rest. Refusing the set outright would
     strand the seat on its previous set with the grant the operator was revoking
     still live — fail-open in the one direction that matters, since a set that
     cannot install cannot deliver revocations. Dropping is fail-closed, and
     neither reading of an ambiguous wrapper is honoured, including the one a
     last-wins parser produces. The same granularity covers the DECODE layer
     (refined 2026-08-13, the Sol post-cut review): a wrapper body the record
     decoder cannot decode drops the same way, which obliges a conforming
     verifier to keep tag-4 bodies OPAQUE during container decoding and decode
     each record individually — an eager recursive container decode converts a
     wrapper-body fault into a whole-set refusal, exactly the stranding this
     clause forbids (the `grant-set-v1-with-undecodable-record` golden vector
     pins it from committed bytes).
     The unsigned outer envelope is deliberately NOT scanned: a courier could
     hand over a different file regardless, so there is no "the signer approved
     exactly this" claim for its framing to violate.
     Scope is the grant plane alone — though NOT for the reason this clause
     first gave. It said narrowing the cert, revocation, snapshot, envelope and
     voucher formats would invalidate bytes seats already hold. Checking
     whether the rule transferred to the entitlement voucher (`future/0070`)
     showed that is wrong, and the correction is kept here rather than quietly
     dropped because the false version reads as a permanent bar where the true
     one reads as a scheduling call. All five formats have ONE producer between
     them — this crate's prost encoder — and the external-signer seams marshal
     Rust-built signing bytes rather than encoding independently, so a scan
     would refuse nothing any seat holds. What actually scopes it is three
     things, none of them permanent. *Value:* encoding latitude becomes
     divergence only when a SECOND implementation reads it, and only the grant
     plane has one scheduled — A3-02's independent derivation, against a format
     about to freeze — which is what made the rule now-or-never here.
     *Blast radius:* `proxenos-grants` has no production consumer, so its scan
     could break nothing, while the other four sit on live enforcement paths
     (mesh admission, relay access) where a new refusal is an availability risk
     before it is a security gain. *Frozen history:* the retained v1/v2 refusal
     fixtures assert particular errors that a new refusal reason could change,
     and those stems are cut once and never regenerated. The rule may therefore
     extend to another plane later, at that point's cost — the shape
     `future/0070` records for the voucher.
2. **Courier-never-authority extends to the grant plane.** No daemon,
   relay, or seat component can mint, widen, or extend a grant; possession
   of every proxd private key yields denial of service, never
   authorization. Outside a factor ceremony, only verification code paths
   touch grants.
   - *Amended 2026-08-11 (the typed-principal decision).* Two clauses, split
     deliberately. The **union bound** — a machine may attest which of its
     own principals is acting, but never exceed the union of authority
     granted to that machine — is a *corollary* of this decision plus the
     verify structure: candidates filter on the snapshot-proved local seat
     and class before any binding is read, so an attested principal can only
     select among the enforcing seat's installed grants. An operation
     attribute is not grant custody; this decision's text needs no
     rewording. The genuinely new clause: a cross-seat acting-principal
     claim will be the system's **first requester-asserted verify input** —
     today every verify input is locally proved or channel-proved, never
     taken from anything the requester asserts. Its honest limit, recorded
     now: the principal partition holds against a compromised *agent* under
     an honest seat; under a compromised *seat* it collapses to
     misattribution within that seat's granted union — never authority
     beyond it. The verify-path doctrine comment is re-scoped when the
     dimension lands: the seat is channel-proved; the principal within it is
     seat-attested, bounded by the union.
3. **Verification is offline at the enforcement point.** Inputs: the pinned
   root anchor, the installed snapshot (subject-seat resolution and — once
   non-root factors exist — factor-cert currency), the installed grant-set,
   and the seat-local ledger. Subject-seat resolution is a **forward**
   `device_uuid` → `EndpointId` lookup that the enforcing seat's own transport
   identity must satisfy: an `EndpointId` is not a fleet-unique reverse key, so
   resolving backwards would let grant scope depend on map iteration order.
   **Every class therefore requires current fleet enrollment, including the
   purely local `inference-egress`** — a seat absent from the installed
   snapshot authorizes nothing, which is what makes removing a seat revoke its
   own local spending as well as its inbound access. Consequence to wire
   deliberately: `proxenos-endpoint` has no mesh edge today, so Chunk C passes
   membership context into the enforcement seam rather than giving that crate
   mesh policy of its own. Standalone, non-enrolled grants would need a second
   trusted seat identity and are out of scope pre-A3. No network round trip
   on any verify path; the phone round trip exists only at mint time. Grant-format and signature
   verification live in `proxenos-mesh-cert` (pure, vectored,
   freeze-table-covered); class registry, binding partial orders, verdict
   logic, and the ledger trait live in a new `proxenos-grants` crate — one
   shared verify path for every class, no per-consumer forks.
   - *Amended 2026-08-17 (seat self-identification, as-built at gortyn/1.1
     Chunk C).* This decision says how a seat's claimed name is PROVED. It did
     not say how the seat finds the name to claim — which the enforcement layer
     needs before it can assemble a verify context at all. A seat names itself
     by **sole binding**: the `device_uuid` whose installed cert binds this
     process's `EndpointId`, **and only when exactly one does**
     (`AuthorizedSet::sole_device_uuid_of`). Zero matches and a tie alike yield
     `None`, and a seat that cannot name itself authorizes nothing
     (`subject_seat_not_member`). The tie branch is unreachable on any set this
     crate builds — a v3 snapshot binding one `EndpointId` under two device
     UUIDs is refused whole (ADR 0030 decision 8) — and fails closed regardless,
     so the property is local to the lookup rather than inherited from a refusal
     several hundred lines away, and a future `format_version` relaxing that
     refusal cannot silently make grant scope depend on map iteration order.
     Resolving backwards is how a seat *finds* its name; the forward re-proof
     this decision already requires is how it *earns* it, and the two stay
     separate on purpose.
     The **subject user** takes the same sole-binding shape: the seat's one
     local user, latched at first resolution, with a different later user
     logged and ignored rather than adopted — silently re-pointing the plane at
     a second human would retarget every grant on the seat, which is an
     authorization event and not a bookkeeping one. An unowned seat has no
     subject and denies (`subject_user_unknown`): a seat with no human is not a
     seat with a permissive default.
4. **Grants distribute as root-signed grant-sets; revocation is omission.**
   A grant-set carries the current grant records under one root signature
   with a monotonic sequence, installed under the caller-owned
   install-iff-greater rule and distributed like snapshots (file, and
   coordinator publish with the immediate sweep). Revoking a grant is
   omitting it from the next set — the cert-retirement discipline reused —
   beside device-scoped revocation and TTL expiry. This adds **no new
   revocation namespace** (answering the freeze-② revisit trigger without
   reopening it) and **no snapshot field** (ADR 0019's rule that an
   authorization-semantic snapshot change is a version bump stands
   untouched; the grant-set is a parallel artifact, exactly as the voucher
   never rode the snapshot). Live-connection teardown is an
   enforcement-point duty triggered by grant-set install, backstopped by
   the sweep tick.
   - *Amended (2026-12-27, future/0102):* sets are distributed by file, and from
     seat to seat over `proxenos/keryx/1` with the immediate sweep. No
     coordinator carries a grant set: it is signed, but not public.
   - *As-built at gortyn/1.1 Chunk D (the spike).* The install trigger this
     clause promises was wired IN the spike (nothing had connected the
     grant-set install gate to the mesh sweep before it): `install_grant_set`
     fires `GrantSweepClient` → `Event::GrantSetInstalled` → an immediate
     `sweep()`, on the one install gate so every delivery source inherits
     it, in the coordinator-snapshot immediate-sweep mould. `SshAdmitted`
     also rechecks after recording, closing the inverse event ordering.
     Measured on the live spike leg: 3,872 µs from install start to teardown
     with the tick parked; the every-tick backstop alone tears down at ≤ one
     tick (195 ms on a 500 ms test cadence). Evidence:
     `docs/prds/gortyn/results/M1.1-d.jsonl`, gate G3.
   - *The **signer** owns the sequence* (added gortyn/1.1, from the
     threat-model review): the signing device holds a grant counter in its
     own baseline and signs `last_signed_seq + 1`, exactly as it owns
     `epoch` for membership. A caller-supplied `seq` is the software-root
     rig's affordance, not a licence to choose one. This is the one path by
     which a non-factor component could falsify decision 2: a single set
     signed near `u64::MAX` **permanently bricks the grant plane**, because
     install-iff-greater then admits nothing ever again — revocation
     becomes impossible while every grant already installed stands to its
     TTL. The owned baseline and `+1` rule are the control that prevents such
     a jump. `GRANT_SET_MAX_SEQ` (2^53 − 1, the JSON-safe integer bound the
     ceremony rail marshals through) is still enforced at mint **and at
     verify** to preserve lossless cross-language transport and reject grossly
     out-of-range signer output, but it does not prove monotonicity: every
     finite accepted range has a terminal largest value. Stateful signer
     ownership makes that value unreachable over the product's lifetime.
   - *Freshness is carried, and its policy is not frozen.*
     `GrantSetPayload.issued_at_unix` lets a seat distinguish "this is the
     newest set" from "the operator signed a revocation an hour ago and my
     courier never delivered it" — the case `seq` cannot express. How a
     seat acts on it (window length; deny versus a bounded, audited
     acknowledgement; whether a live-connection recheck consults it) is
     seat-side policy over an already-carried field, revisable after the
     format freezes.
     *A second freshness field landed at gortyn/1.1 (G6):*
     `GrantSetPayload.refresh_interval_secs` (tag 7, optional) — **the
     signer-declared cadence**, how often the authority intends to re-issue.
     Absent = no declaration, and staleness policy is then wholly the seat's
     local configuration; present ⇒ nonzero, refused at mint and re-enforced
     at verify (the `use_count` discipline), because a zero cadence declares
     every set stale at birth. The enforcement layer is specified to take
     `min(signer_declared, locally_configured)` — **narrow-only**: a signer
     can tighten a seat's staleness posture, never loosen it. *Implemented at
     gortyn/1.1 Chunk C as `proxenos_kernel::GrantPlane::effective_staleness_secs`,
     the sole writer of `VerifyCtx::max_set_staleness_secs`.
     `proxenos_grants::verify` still reads only the number it is handed, so the
     narrowing sits in the enforcement layer exactly as specified rather than in
     the verifier. An absent declaration is not a declaration of "no ceiling":
     it hands the question wholly back to local config. The wire half shipped
     pre-A3 because appending the field afterwards would fail open.* Unlike
     `issued_at_unix`'s policy, the field itself is NOT revisable after the
     freeze, and it is the worked example of decision 1's fail-open rule: a
     verifier must not ignore a declared cadence, so appending the tag after
     the set vectors froze would leave pre-field verifiers silently falling
     back to local config alone — the widening direction. It therefore landed
     **before A3**, deliberately, and the field number is pinned by
     literal-wire-byte tests rather than by round-trip alone (a renumbering
     moves mint and verify together and is otherwise invisible). Carrying it
     leaves this module clock-free: a duration is not a timestamp, so the
     golden vectors stay byte-stable.
   - *Amended 2026-08-17 (the staleness posture, gortyn/1.1 Rider 2 —
     operator-ratified).* The seat-side policy this decision deliberately left
     open is now settled, entirely over the already-carried fields.
     **Below half the effective ceiling, nothing happens.** **On crossing it,
     one advisory `grant.set_aging` row** naming the sequence, the age, the
     effective ceiling, and which half of the `min()` is binding
     (`ceiling_source`, append-only `"signer" | "local"` — an operator reading
     a tightened ceiling otherwise cannot tell whether their own config or the
     signer's cadence produced it, and the two call for opposite fixes).
     Reported once per installed set, driven from the poller tick so idle seats
     are covered, and in **every posture including `off`** — an unarmed seat's
     stale set has never denied anything, so no verdict row exists to notice
     it, and the operator about to arm is the one who needs the warning most.
     The band has a second trigger the set cannot express: the seat's OWN cert
     lapsing within half the ceiling, since a set perfectly fresh against its
     cadence still stops authorizing the moment enrollment ends.
     **Past the ceiling every new operation denies** `grant_set_stale`, audited
     **once per class per ceiling-length window** (and per requesting sandbox
     within the class since `future/0150`). A stale set denies
     everything in its class, so one identical row per request would bury the
     chain under a fact its first occurrence already fully states; the window
     is keyed on the clock rather than on elapsed-since-last, so a restart
     adds at most one row per key, and per class because two classes failing are two
     operator-visible outages. The suppression governs the CHAIN only — the
     refusal happens every time.
     **The stale-ack grace window stays DEFERRED, not defaulted-off.** Its
     shape is recorded (a bounded, audited operator acknowledgement that serves
     past the ceiling for a fixed period) and deliberately not shipped: a grace
     window that exists and is merely off is one config edit away from
     disabling the freshness gate entirely, which is the property the gate
     exists to deny.
     **The sweep does not consult staleness**, and that is a decision rather
     than an omission. Freshness and budgets gate NEW operations; tearing down
     a live stream because a courier is late is an availability loss with no
     authorization gain. The teardown triggers stay revocation-by-omission, TTL
     expiry, and membership loss. *(2026-12-25, coordinator-roles part 1: and a
     lost capability key, of the enforcing seat or of the peer.)*
5. **The launch factor set is the root, alone.** Certs are frozen at
   `chain_depth` 1, the cert `role` string is reserved-unenforced, and no
   intermediate authority type exists — so the only qualifying enrolled
   factor today is the mesh root (the phone's Secure-Enclave key, pinned as
   `root-pub.sec1`). Non-root factors (second device, hardware token, org
   authority) arrive only with a future cert `format_version` defining
   depth ≥ 2 (the `future/0038` line), at which point factor-cert currency
   joins the verify inputs. Minting rides the existing ceremony rail — a
   v5 ceremony-request schema (grant block folded into the replay digest,
   the v3 relay-block discipline; renumbered from v4 by ADR 0030, whose
   device-identity `existing`/`new` split lands first and takes the v4
   slot) and a grant-set assembler on the signing-bytes FFI surface.
6. **Verdicts are a grant-existence front-end; prompt is deferred.**
   Allow = a standing grant covers the operation; deny = out of scope.
   The prompt state (mint-on-demand) is registered in the model from birth
   but ships only with a future **live factor channel** phase: today the
   phone's egress is bounded to exactly two origins and ceremony I/O is
   files by design — a load-bearing invariant this ADR deliberately does
   not revise. Until then, prompt-marked policy answers
   deny-with-named-reason plus an audit line, and standing grants are
   pre-minted via the file ceremony.
   - *Amended 2026-09-29 (gortyn/phase-6 planning, operator-ruled).* A prompt-marked (`human_in_loop`) record is
     ALSO spendable at runtime by a user-verified factor whose approval
     scope covers the enforcing seat — ADR 0034's screenless tier, built by
     gortyn/phase-6 as Touch ID at the Mac's own seat (the phone's approvals,
     at any scope, stay the live channel's). That is consumption, not the prompt state
     above: the record was minted in advance through the file ceremony, the
     factor spends one use of its budget per ask, and nothing is minted at
     runtime. Mint-on-demand stays the live factor channel's. Everywhere the
     enforcing seat has no such factor, or the requester is a peer, the record
     still answers deny-with-named-reason (`prompt_unavailable`).
7. **Attenuation is narrow-only and happens at mint, at launch.** Each
   class binding defines its own partial order; the mint comparison
   enforces child ≤ parent scope. A single factor signature expresses no
   holder-to-holder delegation, so there is no chain and no depth parameter
   at launch; holder delegation is deferred with the `future/0006` /
   `future/0033` triggers. proxenos-prover obligation per class before it
   ships: model the binding order (a predicate beside `host_leq`) with a
   differential proptest against the Rust order (the
   `host_leq_matches_is_subset_of` pattern) and prove narrow-only closure.
8. **The class registry is an open, domain-separated enum**; launch classes
   are `ssh-admission` and `ssh-signing` (two classes — the stream/agent
   three-layer non-collapse held structural) plus `inference-egress`;
   `privileged-command` is designed-not-implemented. Grant records
   **compose with, never replace, the other planes**: every IPC door still
   names an engine-plane `CapabilityGrant` (Principle 16), mesh enforcement
   points still sit behind membership admission, and the envelope keeps its
   role for seat-presented engine grants. Enforcement sites at launch:
   `proxenos/ssh/1` ALPN accept (target seat), the ssh-agent sign-verdict
   path, and the endpoint's hosted-dispatch arm (`serve_resolved` under the
   `endpoint_dispatch` consumer — source-agnostic, so the host listener's
   no-caller-auth invariant is untouched; `mesh_dispatch` never serves
   hosted pools, `backend_probe` is non-generative, and `pool_calibrate`
   cannot reach hosted adapters).
   *(2026-12-24, rr-operator-http-key-1: the host listener now asks every
   caller for one key. The key names no caller. See `future/0179`.)*
   - *Amended 2026-08-11 (the typed-principal decision).* The per-class
     `…-v2\0` label path is the sanctioned mechanism for the acting-principal
     dimension: the label map is keyed on class AND version precisely so an
     adopting class gets a v2 label of its own while every other class stays
     put. A launch-v1 reader refuses such a record at `UnsupportedVersion`;
     once that reader knows version 2 for some other class but not this exact
     pair, it refuses at `UnsupportedProfile`. Both results precede the
     signature check.
     The pre-A3 version-hardening pass converts the label resolver's global
     `format_version` guard into registry-driven per-(class, version)
     acceptance while every entry is still v1, keeping version-before-class
     error ordering. The later v2 cut appends one profile rather than changing
     the dispatch architecture. Parallel *agent classes* were
     considered and rejected: cross-class bindings are never comparable, so
     attenuating a human grant into its agent sibling would be inexpressible
     at the mint comparison — the same label machinery, minus the coherence.
9. **Grants carry no secrets, and budget ledgers are seat-local and
   durable.** No key material, tokens, or credentials in grant records — a
   leaked grant-set is authorization metadata, never a credential leak.
   Use-counts decrement against a seat-local ledger that survives daemon
   restart (a restart-reset would re-arm spent budgets — a named defect
   class); the ledger's honest floor is that of every host-resident
   control: the local root can reset it, auditable but not preventable.
10. **Record profiles evolve per class; the set evolves independently.** The
    launch registry is deliberately uniform: every launch class accepts and
    mints `(class, 1)`. That launch convenience is not a global-version rule.
    After launch, record-profile identities are append-only, immutable exact
    `(class, format_version)` definitions: a retired pair is never reassigned.
    The append-only identity registries (`ALL_GRANT_PROFILES` and
    `ALL_GRANT_SET_PROFILES`) retain even retired labels so crate-wide domain
    separation remains mechanically checked forever.
    A reader's active acceptance registry (`SUPPORTED_GRANT_PROFILES`) grows
    reader-first, then may remove an old entry only through the retirement gate
    below. A separate mint-current registry (`MINT_CURRENT_GRANT_PROFILES`)
    contains exactly one profile for each class. The independently-versioned
    set has the same accepted-versus-one-current split
    (`SUPPORTED_GRANT_SET_PROFILES` and `MINT_CURRENT_GRANT_SET_PROFILE`).
    Adding v2 for one class neither enables v2 for another class nor requires a
    new grant-set format.
    Conversely, a new grant-set version changes only the container and does
    not relabel or reinterpret nested records. Version `0` (the protobuf
    absent/default value) and `u32::MAX` are permanently unassignable in both
    the record and grant-set version namespaces.
    - *Resolution order is observable protocol.* A record reader first rejects
      a reserved version or a version absent from the accepted registry as
      `UnsupportedVersion`; with a known version it rejects a class outside the
      closed class vocabulary as `UnknownClass`; with a known version and known
      class whose exact pair is absent it returns `UnsupportedProfile`. Only a
      resolved exact profile selects the label and reaches signature parsing.
      A set has no class dimension, so its accepted-version resolver returns
      `UnsupportedVersion` for a reserved or absent version. Assembly accepts
      any reader-accepted profile because it may be completing an already
      approved old-format ceremony. Software minting and external signing-byte
      construction additionally require the exact mint-current profile;
      supplying an accepted but historical profile returns
      `ProfileNotMintCurrent` (`profile_not_mint_current`) before serialization
      or signing. New-record composers obtain that entry through
      `resolve_mint_current_grant_profile(class)`; set composers use
      `mint_current_grant_set_profile()` rather than pinning a launch constant.
    - *Rollout is reader-first.* For a record profile, every enforcement point
      for the adopting class accepts the new pair before the phone may mint it.
      Once confirmed, one later set atomically omits the old record and inserts
      its new-profile replacement under a distinct `grant_id`. The signer MUST
      NOT dual-publish a semantic replacement beside its predecessor: reusing
      one id invokes the duplicate-id rule and drops both, while distinct ids
      can make two counted records independently spendable and double the
      intended budget. A mixed-profile set is valid only when its records are
      genuinely distinct authorizations, not migration twins. Retire
      old-profile reader support only after the replacement/omission set has
      reached every affected seat and the last old-profile validity window has
      ended.
      A set-version rollout is stricter and fleet-wide: all readers must accept
      the new container before the signer emits it, because an old reader
      refuses the entire set and would miss its revocations. Retire the old set
      reader only after every seat has installed a newer-version set.
    - *One registry owns cryptographic meaning.* Each exact record profile, and
      each set version, selects its domain label and signature suite. There is
      no payload-selected `alg` field. A semantics-critical extension is a new
      profile/version, not a generic `critical_extensions` escape hatch; such a
      hatch would create a second version registry with its own canonicality,
      rendering, attenuation, and downgrade rules.
    - *Future bytes are cut with their future semantics.* Pre-v2 tests may use
      private, test-local synthetic v2 profiles and labels to rehearse the
      launch-v1 unknown-version path and the transition/retirement mechanics.
      Those values are nonnormative and reserve no v2 binding encoding, label,
      or acceptance fixture. The adopting class's actual v2 decision and cut
      define those together, after its reader-first gate is satisfied.

## Consequences

- A sixth signed family (and fifth root-signed one) enters
  `proxenos-mesh-cert`, with test vectors, freeze-table rows, and
  signing-bytes assemblers — the cross-language conformance contract grows
  accordingly, and the phone app gains a grant-approval surface (v5
  ceremony requests, diff rendering, per-epoch export).
- The daemon gains: grant-set install beside snapshot install (one
  install-gate idiom), a sweep clause for grant-driven teardown, a ledger
  migration in `proxenos-store`, `grant.*` audit kinds (append-only
  registration), and per-consumer enforcement call sites wired through
  `proxenos-grants`.
- Real-fleet dogfood is gated on the phone-side increment — the fleet runs
  `Production` permanently, so `dev_software` rigs prove the mechanism but
  never authorize on the fleet.
- The prompt/mint-on-demand experience is explicitly out of scope until a
  live factor channel phase revises the bounded-egress invariant on its own
  ADR; consumer phases must not design around its early arrival.

## Alternatives considered

- **Snapshot v3 carrying grants/policy** — rejected: forces a format bump
  and re-verification churn for an orthogonal artifact; ADR 0019's
  parallel-artifact rule exists for exactly this case.
- **Per-grant revocation records (a new revocation namespace)** — rejected:
  the freeze declined non-device revocation namespaces; set-omission plus
  monotonic install gets the same effect inside the existing discipline.
- **Seat-signed grants (reusing the envelope key)** — rejected: the
  authority must root in the human factor; a seat key is exactly what a
  compromised daemon holds (decision 2 would be unstatable).
- **One composed `ssh` class** — rejected: distinct enforcement points get
  distinct objects; collapsing them re-blurs the three layers the stream
  PRD keeps separate.
- **An interim desktop-approval prompt channel** — rejected: one verdict
  semantics; deny-until-the-channel beats a second, weaker approval plane.
  - *Amended 2026-09-29 (gortyn/phase-6 planning, operator-ruled).* gortyn/phase-6's Touch ID approval is not that
    channel. It keeps ONE verdict semantics — the same verifier and the same
    phone-signed record decide, and a standing grant still wins first — and
    adds no second authority object: it spends the record's own budget. The
    weaker factor is bounded to CONSUMPTION by ADR 0034 decision 3: it can
    spend an allowance the phone approved on its own screen, never create or
    widen one.

## Acceptance criterion

This ADR flips to Accepted when the gortyn/phase-1 spike demonstrates G1–G5
(shared verify path across all three enforcement stubs; offline
verification with networking disabled; revocation-by-omission tearing down
a live stream inside the phase-2 budget; ledger correctness under
concurrency and restart; narrow-only mint refusal) — with the gate evidence
recorded under `docs/prds/gortyn/results/`.

**DISCHARGED 2026-08-18 (gortyn/1.1 Chunk D).** All five criteria measured
and passing — `docs/prds/gortyn/results/M1.1-d.jsonl` (verdict PASS,
mechanically computed; the G2 leg executed inside an empty network
namespace on native Linux; G3's teardown 3,872 µs from install start against the
phase-2 "≤ [target 2] s" budget). The per-gate close texts, including each
deviation and the discrimination proof for every pinning test, are in the
phase-1 PRD §Spike gates.
