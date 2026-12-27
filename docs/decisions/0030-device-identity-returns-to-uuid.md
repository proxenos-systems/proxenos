# ADR 0030 — Device identity returns to the phone-minted UUID

> **Status:** Accepted
> **Date:** 2026-08-09
> **Ratified:** 2026-08-10 — the epoch-18 transition ceremony (gortyn/1.1
> B4): all 8 members re-enrolled under phone-allocated UUIDs at
> cert/snapshot v3, retiring names tombstoned; runbook
> `docs/prds/gortyn/phase-1-transition-ceremony-runbook.md`, evidence
> `docs/prds/gortyn/results/M1.1-b4.jsonl`.
> **Amends:** [ADR 0011](0011-device-cert-format-and-trust-chain.md) decision 1
> (a reaffirmation: that decision already specifies the UUID; this ADR ratifies
> the return after an implementation drift, and adds the allocation, entropy,
> and rendering rules it left open) and
> [ADR 0029](0029-factor-signed-grant-records.md) (resolves its open
> enrollment-grammar hook; renumbers its proposed grant-block ceremony bump
> from v4 to v5, since this ADR's identity split lands first and takes v4).
> **Related:** [ADR 0019](0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> (the v2 freeze discipline this ADR's v3 continues), the gortyn threat-model
> review (G5 — seat-identity reuse), `docs/plan-template.md` (the
> approval-surface doctrine this ADR applies to naming).
>
> Proposed → Accepted when the v3 fresh ceremony closes (every seat
> re-enrolled under a UUID; the gortyn "session B" increment).

## Context

ADR 0011 decision 1 already says it: *"The principal is a stable, opaque
device ID (a UUID), minted at first pairing and never reused."* The byzantion
implementation drifted: the `device_uuid` cert field ships holding
operator-typed member names (`mac`, `odin-dev`, `mjolnir`), and every later
layer inherited the drift — the composer's name-verbatim discipline, the
fleet-view row keys, the grant plane's seat scopes, and eventually
invariants.md itself, which describes the field as "the operator-typed member
name". No ADR ever overrode decision 1. The drift is documented in code
comments and one invariants bullet; it was never decided. This ADR is
therefore a **ratified return**, not a new direction.

The forcing threat is **G5**: a `device_uuid` is simultaneously the member
name and the seat scope of every factor-signed grant, so retiring `frigg` and
later enrolling different hardware as `frigg` **revives the old grants on the
new machine**. Verification proves only that the current endpoint owns the
current name; there is no historical generation binding. The phone's
`Baseline` retains only current members, so it cannot detect the reuse
either. gortyn/1.1 pinned the non-reuse rule procedurally (invariants.md:
retiring a seat retires its name); a UUID closes it structurally — an
allocator that never re-issues an identifier beats a rule that humans must
remember not to break.

Secondarily, free-form names on a signed wire are the confusable-glyph
surface ADR 0029 documents and defers: a Cyrillic homoglyph of a member name
is indistinguishable on an approval line. Removing names from the wire
entirely — UUIDs on the wire, petnames on the signing device — closes that
class for seat identifiers without a charset grammar debate.

**Why now:** re-enrolling every seat is currently cheap. All machines are
physically at hand or operator-controlled, a fresh ceremony is acceptable,
and — decisive for ordering — **zero grant artifacts exist**. A3 (the grant
golden-vector freeze) has not happened. After A3, every signed grant names
seats by the old identifiers and the migration cost compounds with every
grant signed. This is the last cheap moment.

## Decision

1. **Identity shape.** `device_uuid` holds the canonical lowercase-hyphenated
   UUID string: 32 lowercase hex digits plus 4 hyphens in the 8-4-4-4-12
   grouping, 36 bytes — the exact grammar `is_canonical_subject_user`
   already pins for `subject_user` on grant records. Validation at mint and
   verify is **shape-only** (version-nibble-agnostic): the version bits are
   an allocation policy, not a format property, so a future allocation
   change is not a format change.

2. **Format: UUIDv4 (random), argued not assumed.** Allocation mints
   **version 4** UUIDs (RFC 9562): 122 random bits, no embedded structure.
   UUIDv7 is rejected because it embeds the mint timestamp — a linkability
   and metadata leak in a signed, distributed, long-lived artifact — and its
   ordering/locality benefit has no consumer here. Name-derived UUIDs (v3/v5)
   are rejected outright: deterministic derivation reintroduces exactly the
   coupling being removed. And identity is **never derived from transport or
   capability keys**: those rotate, and deriving identity from them would
   invalidate grants, envelopes, ACLs and audit identity on every rotation —
   ADR 0011's original argument, restated. Key rotation re-issues a cert for
   the *same* UUID; re-enrollment mints a new one.

3. **Entropy at allocation, platform-named.** The allocator draws its 16
   bytes from the platform CSPRNG, by name: on the iOS root,
   `SecRandomCopyBytes` (`kSecRandomDefault`), then stamps the RFC 9562
   version/variant bits and renders canonical. (Foundation's `UUID()` is
   believed equivalent on Apple platforms; the named API removes the doubt
   from a trust-critical path.) If allocation ever moves to another root
   platform from ADR 0011's set — Android StrongBox, a self-hosted TPM — the
   implementing change names that platform's CSPRNG the same way. Never a
   time-seeded PRNG, never key material. At 122 random bits collision is
   negligible, but the phone's baseline-uniqueness check (decision 9) stays
   as the structural backstop — defense against an allocator bug, not
   against birthday odds.

4. **Human-confirmable rendering, client-side.** Every surface that shows a
   UUID may also show its **confirmation words**: SHA-256 over the
   **domain-prefixed** input `proxenos-confirmation-words-uuid-v1\0` ‖ the
   36-byte canonical UUID string, first 4 digest bytes, each indexing a
   fixed 256-word English list, rendered hyphen-joined (the humanhash
   construction over a labeled digest; the list is the upstream humanhash
   `DEFAULT_WORDLIST`, committed as a fixture with cross-language vectors so
   Swift and Rust render identical words). *Amended at implementation
   (gortyn/1.1 session B): the original text specified a bare SHA-256; the
   domain prefix was added before the construction froze as a
   cross-language contract, because an undomained digest would make any
   later second rendering of the same identifier a silent construction
   change rather than a new label. The word LIST is the shared,
   version-independent artifact — a future words-v2 reuses it under a new
   prefix; only the prefix was time-sensitive.* Presentation-only: never on
   the wire, never an identifier, never compared by machines — a
   confirmation aid so a human can match a seat across surfaces (phone diff
   row against seat CLI output) without comparing 36 hex characters. **The
   canonical identity is always the UUID.**

5. **Phone-only allocation; ceremony request v4.** The ceremony request
   schema moves to **v4** with a structural member split:
   - `existing` — carries a UUID plus the (possibly changed) keys and
     relay-era fields. Accepted **only** when the UUID is in the phone's
     current baseline. This is the key-rotation / re-cert path.
   - `new` — carries keys and, optionally, a **proposed petname**; it
     carries **no caller-selected UUID**. The phone allocates the UUID at
     approval time.
   A removed device can never return as `existing`; re-enrollment is `new`,
   which means a new UUID and new authorization from zero. Proxenos Root
   accepts v4 only, refusing v1/v2/v3 loudly by name (the v3 discipline).
   The composer cannot allocate, guess, or replay an identity: the split is
   structural, not a validation rule. ADR 0029's proposed grant-block
   ceremony bump is renumbered **v5** and stacks on this schema when it
   lands. The exact v4 field layout and digest block stay owned by the
   phone-side increment (the PRD's standing assignment). *Amended at
   implementation (gortyn/1.1 session B): the field layout froze with the
   composer increment (B2) — top-level `{ceremony_id, existing[],
   installed_epoch, new[], relays[], version: 4}`, `existing` rows
   `{capability_pubkey, endpoint_id, uuid}`, `new` rows
   `{capability_pubkey, endpoint_id, proposed_petname?}` (an unproposed
   petname OMITS the key); both member arrays are REQUIRED-may-be-empty —
   absence stays distinguishable from empty, the v3 `relays` lesson
   applied schema-wide. `installed_epoch` is REQUIRED: the fleet's
   currently-installed epoch, composer-supplied (the app's tag-98 read;
   the spike's structural read of the installed snapshot artifact). It is
   the anti-rollback floor — the fleet is the one anchor a phone-side
   restore does not restore — and it is untrusted only in the safe
   direction: a lying composer can push the floor UP, an immediately
   visible refusal at signing, and never down, because the phone's own
   baseline already floors what it signs. To be binding it must be folded
   into the phone's replay digest, which — with the rest of the digest
   block — remains owned by the phone-side increment, where the floor rule
   is: the phone signs at `lastSignedEpoch + 1` and REFUSES, never skips
   ahead, when that is ≤ `installed_epoch` (a restored or rolled-back
   baseline must SURFACE, not be papered over by a quietly bumped epoch).*
   *Amended 2026-08-11 (session H — threat-model M2): the "untrusted only
   in the safe direction" claim above was REFUTED for the full same-device
   restore case, which is the one case decision 9's anchor cannot see
   (both keychain items move together) and therefore the one case this
   floor exclusively carries. The argument was circular there: "the
   phone's own baseline already floors what it signs" assumes the baseline
   is intact, and a restore is precisely the event that rolls it back —
   understating the composer-supplied integer switched the restore
   detector off (reproduced, session G). The floor's conveyance is now
   split by direction: the composer's integer remains binding UPWARD
   (unchanged — a visible refusal), and the DOWNWARD guarantee is the
   restore witness — a third keychain item (`ceremony-restore-witness`,
   constant bytes, `kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly`, the
   one accessibility class never included in any backup, re-armed by every
   baseline save). Records present beside an absent witness is mechanical
   evidence of a restore no composer can fabricate away; in that state the
   phone REFUSES (`restoreUnreconciled`) until the operator confirms the
   fleet's installed epoch from a trusted seat's Fleet pane, and the floor
   becomes max(`installed_epoch`, confirmation) — MAX, never replace, so
   neither party's lower number silences the other's higher one. The
   confirmation is transient: never persisted, never in the replay digest
   (it is not part of the ceremony bytes; no format change). A phone with
   no records at all skips the gate — fresh provision and total loss are
   unchanged. The verified platform-custody matrix behind the witness
   class, and the one flow then unresolved on hardware (Finder no-erase
   restore vs SE-key survival, drill tracked as `future/0069` — resolved
   2026-09-30: Finder erased first and the restored SE root could not
   sign), live in `mesh-cert-crypto-review.md` → "Platform custody".*

6. **Petnames are advisory presentation state.** Human-friendly names live
   in the phone's `Baseline` as a petname map, phone-side only, rendered
   with a UUID fragment and with decision 4's confirmation words available.
   A `new` entry's proposed petname is untrusted advisory input — length-
   bounded, checked against the frozen scalar rule, rendered as an editable
   proposal, and never signed or distributed (the `gate_reason` display-text
   discipline). No signed artifact carries a free-text label; a wire label
   is a display-trust problem owned forever, and the approval-surface
   doctrine already ratified petnames-on-the-signing-device as the naming
   mechanism.

7. **Cert, snapshot, and revocation move to format v3** under ADR 0019's own
   rule — a verify-side grammar restriction is a trust-affecting strictness
   change, so it is a v3 plus this ADR. At v3: per-type v3 domain labels
   (append-only constants beside the v2 ones), the UUID shape of decision 1
   enforced at mint AND at verify for `device_uuid` and
   `revoked_device_uuids` entries, and decision 8's duplicate-binding
   refusal. Verifiers are strict v3-only; the committed v2 vectors are
   RETAINED as executable refusal fixtures, exactly as the v1 vectors were
   at the v2 cut. The capability envelope stays at its own version 1: its
   `issuer_device_uuid`/`audience_device_uuid` values change shape with the
   fleet, but the format does not.

8. **Duplicate current bindings are refused, not tolerated.** A v3 snapshot
   in which one `EndpointId` or one capability key appears under two
   distinct `device_uuid`s is refused at install — replacing today's
   keep-first-WARN in `AuthorizedSet::from_snapshot` for those axes. Under
   name identity a duplicate could be operator sloppiness; under phone-
   allocated UUID identity it is always either a composition bug or an
   attempted identity split, and the mix-and-match state is exactly what
   the signed snapshot exists to prevent. (Duplicate `device_uuid` entries
   already drop entire; that stands.)

9. **Baseline loss is an identity event, not an inconvenience.** The petname
   map, tombstones, and member set live in the phone keychain `Baseline`.
   Recovery is either an **authenticated restore** of that state or an
   **explicit identity reset**: a fresh ceremony in which every member is
   `new` — new UUIDs, and every grant re-issued. The phone never accepts
   composer-supplied "these are your existing UUIDs" without a baseline
   that already contains them; there is no trust-the-composer recovery
   path. **Tombstones** (retired UUIDs) persist in the baseline: a ceremony
   request presenting a tombstoned UUID as `existing`, and any collision of
   an allocated or presented UUID with a tombstone, refuses by name. This is
   what makes G5's revival *detectable* on the phone, not merely forbidden.
   *Amended at implementation (gortyn/1.1 session B): the store gained the
   monotonic high-water guard the session plan's decision 16 specifies — a
   second keychain item (`ceremony-baseline-anchor`, same service and
   accessibility class) records the last-signed epoch plus the FULL
   replay-ledger key set and tombstone-uuid set (full sets, not counts: a
   substituted ledger of unchanged size re-arms specific replays and must
   trip too), and a baseline decode that regresses any of the three throws
   a distinct `regressed` error — an identity event surfaced loudly, never
   mapped to the loss path, never silently accepted. It catches
   partial/selective restores and blob swaps of the baseline item alone; a
   full same-device restore moves both items together by design — that
   case is decision 5's `installed_epoch` floor, the one anchor a
   phone-side restore does not restore. Anchor writes follow baseline
   writes (the reverse order would false-positive a regression on a failed
   baseline write); an anchor-write failure after a successful baseline
   write throws, the artifacts drop, and the retry is refused as
   already-signed — recovery is a fresh ceremony id at the next epoch:
   annoying, never unsafe.*
   *Amended 2026-12-25: the artifacts no longer drop once the baseline is
   written. After a failed save the phone's record decides, as after a stop
   of the app: the files of a recorded epoch are listed, those that it shows
   were never recorded are removed, and where it cannot tell they wait. The
   error is still shown. Once the baseline is written, the open review is
   refused as changed and a new import as already-signed; before that, the
   retry signs.*
   *Amended 2026-08-11 (session H — threat-model M3): recovery of a
   corrupt-or-absent baseline blob beside a surviving anchor SEEDS the
   rebuild from the anchor's monotonic quantities
   (`CeremonyEngine.recoveryBaseline`) instead of rebuilding bare — the
   bare rebuild dropped tombstones and ledger keys the union-advanced
   anchor remembered, so every later load threw `regressed`, permanently
   (the session-G brick; the union itself was correct). Seeding:
   last-signed epoch = max(anchor, manual confirmation) — the confirmation
   is honored only UPWARD, and becomes optional when an anchor survives;
   ledger keys re-enter the replay ledger under sentinel epoch 0 (replay
   refusal now SURVIVES the loss); tombstone uuids re-enter with nil
   petnames (display-only loss — the anchor holds uuids, deliberately).
   Membership remains non-recoverable and this decision's recovery
   posture stands unchanged: an authenticated restore or the all-`new`
   identity reset, never trust-the-composer. The witness item of the
   decision-5 session-H amendment also counts anchor-only records as
   records: a rolled-back or selectively-wiped store still demands
   reconciliation before its seeded rebuild signs.*

10. **Grant-v1 adopts the UUID shape on all four device_uuid positions,
    before A3.** `seat_device_uuid`, `scope_device_uuid`, and the binding
    `dialer_device_uuids` / `requester_device_uuids` members all validate
    against decision 1's grammar at mint and independently at verify, once
    the fleet is re-enrolled. All four, not seat+scope alone: enforcing a
    rule on some positions of the same identifier and not others is the
    incoherence gortyn/1.1 already fixed twice, and this ADR does not
    reintroduce it. Stated honestly: this is a **consistency** win, not a
    safety one — the authorization path is already covered by the snapshot
    transitivity argument (a non-UUID name simply resolves to no enrolled
    seat) — and it is available cheaply only pre-A3, which is why it rides
    this sequence rather than its own.

11. **The frozen scalar rule stays; its seat duty shrinks.** The canonical
    UUID grammar (ASCII `[0-9a-f-]`) is strictly stronger than the frozen
    renderability rule on the four device_uuid positions, so the UUID check
    subsumes it there. `grant_v1_string_has_allowed_scalars` itself is
    UNCHANGED — it is a frozen predicate — and remains the normative rule
    for the genuinely free-form grant strings: `target_services`, `users`,
    provider and endpoint-host scopes, sshsig namespaces, and decision 6's
    proposed-petname input.

12. **Ordering against A3, explicit.** (a) mesh-cert v3 formats + vectors;
    (b) ceremony request v4 (composer, agora, phone); (c) the fresh ceremony
    re-enrolling every seat — runbook first, standing revocations carried
    forward or confirmed empty (decision 7 makes the old name-scoped list
    void); (d) grant-v1 UUID adoption + binding-vector regeneration; then,
    and only then, **A3 freezes the grant golden vectors**. The hard gate:
    **A3 must not freeze before (d)** — every step before it is cheap
    re-minting of operator-held artifacts, and the first frozen grant vector
    makes the identity shape permanent. If any step slips, the interim risk
    is G5 remaining procedurally-pinned only; the trigger to re-run this
    analysis is any request to cut A3 early.
    - *Amended 2026-08-10, after (a)–(c) had landed.* Step (a) was re-run: the
      v3 cert and snapshot vectors were recut, and the six phone-produced
      `swift-v3-*` fixtures with them. **This did not reopen the format.** The
      v3 *verifier* gained a strictness rule — a non-empty `capability_pubkey`
      must be a prime-order Ed25519 point, and the envelope verifier moved to
      `verify_strict` (see [`mesh-cert-crypto-review.md`](../architecture/mesh-cert-crypto-review.md)
      finding 6) — which the standing "verifier policy is strictness-only"
      invariant permits without a `format_version` bump; the payload encoding
      and every field number are unchanged, and the recut files are
      byte-length-identical to their predecessors. The vectors moved only
      because they had carried filler byte patterns where capability keys
      belong, which was legal exactly while the slot was unvalidated. Doing it
      pre-A3 is this decision's own argument applied to itself: the artifacts
      were operator-held and cheap to re-mint, and the alternative — enforcing
      at mint only, to leave the fixtures untouched — would have left a
      root-signed mixed-order key installable, which `verify_strict` does not
      catch.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Ceremony request v4 | Member keys, `existing` UUIDs, relay set, optional proposed petnames (untrusted display text) | Composer → operator transfer → phone | Not persisted as such; its digest enters the replay ledger | Digest: until baseline reset/restore. Request itself: transient |
| Phone `Baseline` | Current members (UUID + keys), petname map, tombstoned UUIDs, the key history (since 2026-12, owed t9/51: the endpoint ids and capability public keys that members held until a signed request changed or removed them, each with the member's UUID and the epoch), replay digests, relay set | Phone-local only | iOS keychain (`ceremony-baseline`) | Until authenticated restore or explicit identity reset (decision 9) |
| Cert / snapshot / revocation v3 | UUIDs in every `device_uuid` slot — hostnames/petnames no longer on the wire (strictly less operator-meaningful data distributed than today) | Phone → seats → agora slots (RAM-only) | `<state_dir>/mesh/snapshot.bin` per seat | Until the next epoch replaces it; agora holds RAM-only |
| Audit rows naming seats | Historical `device_uuid` values (old names before the cutover, UUIDs after) | Seat-local audit chain | `audit_entries` | Permanent by design — the hash chain keeps old names forever; the cutover seam is visible and documented |
| Confirmation words / petname renderings | Derived or looked-up display text | Rendered in-place, per surface | Not stored (words are re-derived; petnames live in `Baseline`) | n/a |

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Mesh root key (unchanged) | Phone Secure Enclave | Hardware-held | The phone user, via biometric/passcode gate |
| Transport + capability keys (unchanged) | Each seat's `<state_dir>/mesh/` | On-disk key files, as today | The seat's daemon user |
| UUID allocation entropy | Phone, at approval time | Transient CSPRNG output (`SecRandomCopyBytes`) → immediately public identifier | n/a — a UUID is a public identifier, not secret material |
| `Baseline` (members, petnames, tombstones) | iOS keychain | Keychain-encrypted at rest | The phone user; ProxenosRoot app |

No new key material exists anywhere in this change. Seats keep their
transport and capability keys across the re-enrollment (identity is the
rotatable-attributes model of ADR 0011); only the certs binding them are
re-minted.

## Approval surface

The four questions, answered as the format's component (Principle 17: the
composer is untrusted by design; the approving human is the control a
compromised composer cannot route around):

- **What exactly does the approver see?** Diff rows against the phone-held
  baseline. An `existing` member renders its petname (from the phone's own
  map, never the wire), a UUID fragment, the confirmation words, and the
  concrete key/relay changes. A `new` member renders as an addition: the
  proposed petname marked as the composer's untrusted suggestion (editable),
  the phone-allocated UUID, its confirmation words, and the keys. The
  one-time transition ceremony renders as N removals + N additions — maximal
  churn, once, stated in Consequences.
- **Can a compromised composer change what is signed without changing what
  the approver sees?** The composer cannot select, revive, or collide a
  UUID at all: `existing` requires baseline membership, `new` carries no
  UUID, and the phone allocates. A re-bind of an existing identity to new
  keys cannot masquerade as a new member (it would show as an addition
  beside a removal, not a key change), and a new machine cannot masquerade
  as an existing one (no baseline membership). Display names are not on the
  wire, so the composer cannot influence how a member is rendered — the one
  advisory exception, the proposed petname on `new` entries, is rendered
  explicitly as an untrusted proposal. *Amended at implementation
  (gortyn/1.1 session F): the closed classes above are the UUID identity
  model's — selection, revival, collision, and the two masquerades. They do
  NOT close key substitution under a live identity: on an `existing`
  member's key-change row, a composer that substitutes its own key for the
  seat's is byte-identical to a legitimate rotation — the row carries
  (uuid, old key, new key) and nothing an approver could distinguish. That
  residual is carried by the key-change row being loud, and — once the
  phone renders them — by the key-binding confirmation words (the shared
  word list under a new domain label over `endpoint_id` ‖
  `capability_pubkey`; the seat-side print and cross-language vectors land
  in session F, the phone rendering with the next phone increment). A
  procedure, not a control: it works only if the operator performs the
  comparison before approving.*
- **Is it a diff or an inventory?** A diff, unchanged in kind: the phone's
  baseline diff remains the gate, now with tombstones extending it to
  detect the one change class it previously could not (identity reuse).
- **Where does human-readable naming come from?** The approver's side,
  structurally: the petname map lives on the signing device, and the wire
  carries only UUIDs. This is the plan-template's fourth-question answer
  realized in the format rather than in UI discipline.

## Disclosure

Pre-1.0, no external users; the fleet is operator-owned. The change is
disclosed by this ADR, the session-B ceremony runbook, and the amended
invariants; there is no changelog surface yet. Operator-visible impact (the
fresh ceremony, new CLI `--device` values, the N+N diff) is listed in
Consequences and lands in the runbook.

## Consequences

The migration inventory — every consumer keyed on the old names, verified
against the tree. A missed consumer is a broken fleet.

**Breaks — re-minted or re-issued by the ceremony:**

- Every device cert (`CertPayload.device_uuid`) and the snapshot; the
  `AuthorizedSet` resolution tables both directions.
- **The revocation trap:** `RevocationPayload.revoked_device_uuids` is
  name-scoped, so every standing revocation is silently voided by
  re-enrollment under new UUIDs. The runbook must carry each forward
  (re-cut against tombstoned UUIDs) or confirm the list empty. Nothing in
  the code notices this; only the runbook does.
- Capability envelopes in flight fail closed at epoch install (bounded by
  the 300 s TTL; the documented clause-2 behavior).
- `mint_compare`'s cross-epoch parent/child identity checks; any future
  narrow-only comparison across the cutover.
- The ceremony composer and its committed fixtures (the m55
  "name == device_uuid" discipline becomes "UUID, verbatim from the
  installed set" — same discipline, new value shape).
- iOS `Baseline` and `MembershipDiff`: the transition ceremony renders as
  **N removals + N additions** — the accepted one-time UX cost, called out
  in the runbook so the operator expects it; tombstones and petnames arrive
  in the same increment, so this is also the last name-keyed diff.
- The grant plane: **nothing** — zero grant artifacts exist, which is the
  entire point of the ordering in decision 12.

**Refreshes itself (advisory/RAM state):** the fleet view (tag 97), routing
attribution (`decide()` never keys on names; `RemoteOrigin` refreshes),
supervisor peer orderings, a2a/inference call shapes, the app's Fleet and
mesh panes. **The audit chain is the permanent seam**: rows before the
cutover carry old names forever, by design; an operator querying a seat's
history crosses the seam with nothing renaming the past.

**Untouched (verified, load-bearing for the runbook):** `[mesh]` config
(peers/coordinators are EndpointId-keyed — no operator config edit), relay
and agora admission (EndpointId against the verified snapshot), the
entitlement voucher and `ee/` (root-keyed, device-blind), the store schema
(zero device-name columns), keychain service names, and each seat's
transport/capability keys.

**Operator surfaces:** every scripted `proxenos-test-client --device <name>`
invocation and any `tools/` automation naming seats; grep before the
ceremony. Petnames + confirmation words are the mitigation for daily
ergonomics.

## Alternatives considered

- **A `NodeId`-style name grammar at enrollment** (the withdrawn draft's
  choice). Rejected. It answers the confusable-glyph question but not G5 —
  a retired *name* remains expressible and re-enrollable, so grant revival
  survives; it deepens the drift from ADR 0011 instead of resolving it; and
  the specific candidate was factually oversold (`NodeId::new` lowercases
  its input and permits `--`: a normalizer, not an acceptor, and never the
  `grant_id` grammar).
- **Identity derived from a key.** Rejected — ADR 0011's own alternatives
  analysis: rotation becomes indistinguishable from replacement, and every
  ACL/audit/grant reference breaks on rotation. Freezing an *initial*
  derivation just yields a complicated opaque identifier with a misleading
  provenance story.
- **A free-text friendly-name field on the wire.** Rejected, previously
  ratified against (`gate_reason`): free text in a distributed signed
  artifact is a display-trust obligation owned forever. Petnames on the
  signing device provide the same ergonomics with none of the wire trust.
- **Unicode normalization + a UTS #39 confusables skeleton.** Rejected as
  the primary mechanism: acceptance would track a large evolving table, so
  a toolchain/data upgrade silently changes which signed artifacts verify —
  the exact failure mode the frozen scalar rule exists to prevent.
- **Keep names; police reuse procedurally.** Rejected — the shipped interim
  state, adequate only while grants do not exist. It depends on human
  memory of retired names, the phone cannot detect reuse (no history), and
  the invariant is one hurried re-enrollment away from silently failing.
- **UUIDv7 / time-ordered allocation.** Rejected in decision 2: timestamp
  leakage into signed artifacts with no consumer for the ordering.
- **Publishing tombstones (snapshot/wire distribution).** Rejected:
  distributed tombstones only work if every seat accumulates them
  append-only — a rolled-back phone would otherwise publish a rolled-back
  tombstone set and silently un-tombstone retired identities — and an
  append-only seat-side set is a second revocation namespace beside
  `revoked_device_uuids`. Declined under the byzantion/1.2 freeze
  discipline, and un-undoable once shipped besides; tombstones stay
  phone-local, where the diff and replay ledger already carry them.

## Sequencing

Decision 12 is the plan of record: v3 formats → ceremony v4 → fresh ceremony
(runbook first; revocations carried forward) → grant-v1 UUID adoption →
**then A3**. The companion amendments land with this ADR: ADR 0011 gains its
reaffirmation note, ADR 0029's ceremony numbering moves to v5 and its
grammar hook closes, invariants.md's non-reuse bullet gains the
forward-pointing note (its full as-built rewrite happens when the ceremony
closes — as-built beats staged), and the gortyn phase-1 PRD's open decision
on the enrollment grammar is resolved by reference here.

## References

- ADR 0011 decision 1 (the original UUID specification) and its
  alternatives analysis; ADR 0019 (v2 freeze discipline, "a v3 + a new
  ADR"); ADR 0029 (the grant plane this identity underpins).
- `docs/prds/gortyn/threat-model-review.md` — G5, and the petname /
  `gate_reason` display-trust doctrine.
- `docs/plan-template.md` — the approval-surface questions applied above.
- RFC 9562 (UUIDv4); Unicode 17.0 UCD (the frozen scalar rule's source).
- The gortyn/1.1 review artifacts (the multi-model review and triage that
  surfaced the drift), and the 2026-08-09 kickoff recording the operator
  decision that re-enrollment is currently cheap.
