# ADR 0031 — The agent as a durable principal

> **Status:** Draft
> **Date:** 2026-08-18
> **Successor to:** ADR 0029's typed-principal amendment on decision 1
> (2026-08-11, operator-ratified) — *"The subject stays the untyped human
> `UserId` **permanently**; the typed acting principal is a per-class binding
> dimension, post-A3, never a record field."* This ADR
> does not re-open that decision. It builds the thing 0029 named as the
> precondition: the attribution plumbing without which a typed principal is,
> in 0029's own words, *"revocation theater."*
> **Paired with:** ADR 0035 (organization root of trust). Both change what the
> ceremony request may express; decision 6 below is the single shared
> ceremony-schema event, specified here and referenced there.
> **Related:** `future/0040` (typed `Requestor` + delegation attribution —
> the standing note whose enum decision 2 grows by one variant).
> **Note:** Proposal drafted 2026-08-18 from the Proxenos × nono assessment.
> Nothing here is built or scheduled.

## Context

The product claim is "my ops agent has SSH to frigg permanently, my research
agent does not, and I can see and change that from my phone." The tree cannot
express it.

`proxenos-types` defines fifteen id newtypes — `UserId`, `SessionId`, `TaskId`,
`SandboxId`, `RecipeId` and `CapabilityId` among them — and not one of them
names an agent. Authority is scoped by `BindingKind`, whose three discriminants
are `SessionBound`, `TaskBound`, and `UserBound` (the enum in
`proxenos-capabilities`, its string forms in that crate's `codec`); recipe
`Lifetime` is `Session` or `OneShot` (`proxenos-recipes`); and async jobs are
in-memory, session-scoped, and restart-non-surviving. Every durable scope in the
system is the *human*, and every narrower scope dies with a connection.

So today the only way to say "this agent may reach frigg" is to say "this human
may reach frigg" and then launch the agent inside a session that inherits it.
Two agents owned by the same person are indistinguishable to the capability
engine, to the grant plane, and to the audit chain. That is not a missing
feature; it is the reason ADR 0029 declined to type the subject:

> *"until attribution plumbing exists, a typed subject would be revocation
> theater: agent requests are indistinguishable from the human's and simply ride
> the human's grant."*

The gortyn/1 close (0.24.0) makes this urgent rather than theoretical. Grant seq
1 is installed at epoch 19, ceremony schema v5 carries a REQUIRED `grants`
block, and gortyn/2 (ssh-stream-bridge) is next. An SSH admission grant is the
first authority anyone will want bound to an agent rather than a seat. If
gortyn/2 ships SSH as seat-scoped authority and an agent dimension arrives
later, the dimension arrives as a new per-class profile against records the
fleet already holds — which the format supports, but which costs a second
approval-surface review and a second rollout on a class that could have been
born with it.

**The two planes.** Proxenos has two authorization planes and this ADR touches
both, differently:

- The **engine capability plane** (foundation/phase-2): in-daemon, mediates
  sessions on one seat, `BindingKind`-scoped, minted by the daemon at will by
  design (ADR 0007). Its discriminants are append-only.
- The **factor-signed grant plane** (ADR 0029, gortyn/1): root-signed
  authorization tuples, offline-verifiable, human-rooted. Its records carry
  `{grant id, subject_user, seat_device_uuid, class, class-specific binding,
  not-before, TTL, optional use-count, human-in-loop}`, and its evolution rule
  is one-way: a constraint arrives as a new `(class, format_version)` profile
  with its own per-class domain label, refusing by name at `UnsupportedVersion`
  before any signature check.

## Decision

1. **An agent is a first-class durable principal, `AgentId`, and it is a
   subject — never a signer.** An agent holds no key material, mints nothing,
   and presents no credential of its own. It is a name that authority is scoped
   *to*, resolved locally by the daemon at the point of use. This is the cheap
   fork and it is the right one: making agents key-holders would add a keystore,
   a rotation story, a revocation namespace, and a custody table to a problem
   that is fundamentally about *labelling* authority, not about proving
   possession of it. The seat's key remains the only thing that speaks on the
   wire.

2. **Attribution plumbing lands first, and independently of any signed
   format.** `Requestor` gains an `Agent` variant carrying `{agent: AgentId,
   session: SessionId}` — the session stays because an agent always acts within
   one and the audit trail needs both. The enum is already `#[non_exhaustive]`
   and its own doc anticipates exactly this class of growth (*"`Task` /
   `Sandbox` variants stay v3+ (agent-OS work); the enum is `#[non_exhaustive]`
   so their arrival is non-breaking"* — the doc comment on `Requestor` in
   `proxenos-types`), so this is additive by construction. Its variants today
   are `Session`, `Kernel`, and `FleetPeer`. The standing note for this enum is
   `future/0040` (the typed half shipped at byzantion/3.2; the delegation
   half stays open) — this decision adds a variant under that note's
   discipline rather than re-opening its deferral.

   This decision is the gate. Until a daemon can distinguish an agent's request
   from its owner's *before* consulting any grant, every later decision here is
   decoration. Nothing in decisions 3–6 may be built before this one is.

3. **The engine plane gains `BindingKind::AgentBound`** — an append-only
   discriminant beside `SessionBound`/`TaskBound`/`UserBound`, with the codec's
   string form `"agent"`. Attenuation is unchanged: an `AgentBound` capability
   is strictly below the `UserBound` capability it derives from, and the
   `Attenuable` partial order gains no new axis. A daemon may mint an
   `AgentBound` capability from a `UserBound` parent; it may never widen the
   other way.

4. **On the factor-signed plane the principal is a per-class binding dimension,
   exactly as ADR 0029 ratified.** The record's `subject_user` stays the untyped
   human `UserId`, permanently. An agent dimension arrives inside a class's
   binding message, and therefore as a **new `(class, format_version)` profile
   with its own domain label** — `proxenos-grant-ssh-admission-v2\0` and so on,
   appended beside the v1 constants, never edited. A v1 verifier refuses a v2
   record at `UnsupportedVersion` before any signature check, which is the
   fail-closed direction; the fail-open hazard the append-only-tag rule exists
   to prevent is vacuous here, because no v1 artifact ever carries principal
   semantics for a v1 verifier to drop.

   The dimension is **set-valued and attenuable**: a binding names the agents a
   grant reaches, "any agent" is deliberately inexpressible (the
   `dialer_device_uuids` precedent — widening always means naming the thing that
   was added, on a line the approver reads), and the absent dimension in a v1
   record means seat-scoped, not agent-scoped. Which classes adopt it, and when,
   is each class's own decision — gortyn/2 should consider being born at v2
   rather than adopting later.

     *Answered at the gortyn/2 close (2026-09-01, `0.25.0`): in the negative
     — the phase consumed admission-v1. Born-at-v2 was foreclosed twice over:
     the gortyn/1.1 freeze had cut the v1 profile's golden vectors before
     this ADR was drafted, and decision 2's gate (the typed agent requestor)
     is unbuilt, so a v2 binding would have named a dimension nothing could
     evaluate. The v2 path stays exactly as cheap as this decision says — a
     new `(class, format_version)` profile with its own domain label,
     appended beside v1, never an in-place field. The attachment points
     already exist: the engine-plane `SshDial` grant (oneof tag 27, minted
     per dial) for a recipe-declared, pre-issued agent dial authority, and
     the target-side dial door, caller-agnostic by construction, whose splice
     destination dispatches on `target_service` so a devcontainer target is a
     new match arm on the same seam. Demand evidence at close: the two
     consumers the operator named at planning — a particular agent sandbox
     granted SSH to a specific mesh device (a test machine), and an agent
     granted a devcontainer target — neither of which has a live caller yet.*

     *Re-asked at the gortyn/4 planning (2026-09-17) and answered the same
     way for `ssh-signing`: mesh agent forwarding attributes to the SEAT
     under signing-v1. The gate (decision 2) is still unbuilt, `ssh-signing`
     was already born v1 at gortyn/3, and gortyn/4 adds no class — it consumes
     v1's `requester_device_uuids`. What gortyn/4 does do is keep the v2 path
     cheap across the mesh: `proxenos/agent/1`'s open frame names a
     must-ignore attestation slot (ADR 0029 decision 2's scheduled duty),
     populated today with the dialing seat's sandbox id and recipe content
     hash and open to an agent uuid later, so a signing-v2 profile serves the
     local door and the mesh tenant in ONE profile event. Reopening trigger:
     decision 2 ships. Meanwhile per-sandbox control of forwarding exists on
     the dialing seat through a new engine-plane grant (`agent_forward`, tag
     29) — a separate discriminant from `SshDial`, not the `AgentBound` dial
     authority sketched above, because dialing a seat and using a seat's
     agent are different operations a ceiling must be able to separate.*

5. **An agent belongs to exactly one seat-user and is created locally.** The
   owning `UserId` is fixed at creation and immutable; there is no transfer.
   Creation is an ordinary local operation on the owning seat, requiring no
   ceremony, because creating an agent grants nothing — a fresh agent has empty
   authority and only becomes interesting when a grant names it. Deletion is
   likewise local, and it is *not* a revocation: the grants that name a deleted
   agent are removed the same way every grant is removed, by omission from the
   next complete signed set. A deleted agent whose grants still name it is a
   dangling reference the enforcing seat resolves to no-authority, and the
   grant-plane read surface should surface that state rather than hide it.

6. **The ceremony request goes to v6, once, carrying this ADR's agent dimension
   and ADR 0035's org signer together.** This is the single shared schema event;
   ADR 0035 references this decision rather than restating it. The v5 discipline
   carries forward unchanged: versioned from birth, unknown versions refused
   outright and never best-effort-parsed, versions 1–5 refused by name, every
   key REQUIRED and permitted to be empty so absence stays distinguishable from
   emptiness, and signer-owned fields refusing by presence at every level they
   could appear.

   The agent addition is confined to the `grants` block's `replace` operation:
   a grant entry may carry an optional agent reference by **uuid only**. There
   is no `proposed_agent_name` analogue to `new`'s `proposed_petname` — see
   decision 7 for why.

7. **Agent names are phone-held petnames. The wire carries a UUID and nothing
   else.** This is the ADR 0030 lesson applied one level down: free-form
   identifiers left the wire for seats precisely because a composer-supplied
   display string in a signed artifact is a display-trust problem the project
   owns forever, and a Cyrillic homoglyph is indistinguishable from its Latin
   twin on an approval line.

   The phone resolves an agent uuid to a petname **from its own baseline**,
   never from composer-supplied text, and refuses an unknown agent uuid rather
   than rendering it raw. Agent uuids are phone-allocated at first approval, on
   the `new`-member precedent, so a composer-selected, revived, or replayed
   agent identity is inexpressible rather than merely invalid. Renaming an agent
   is a local petname edit on the phone, never a wire event, and never touches a
   signature.

8. **Audit attribution is an append-only payload field, not a new kind.** The
   agent rides existing payloads exactly as routing attribution does — the
   `route.decided` precedent, where attribution is structural via an append-only
   payload field rather than a new kind. Registered audit kinds stay at 57. The
   permanent `compute_entry_hash` is untouched.

9. **The principal binding does not touch expiry, and does not change what a
   use-count counts.** Both were raised against this v6 by the ADR 0032
   (continuous capabilities) work; both are already answered by the v1 format,
   and the answers are recorded here so the v6 stays as small as it is.

   **Expiry.** `expires_at_unix` is a non-optional field (tag 8) and
   `GRANT_MAX_VALIDITY_SECS` is 365 days — *"a FORMAT ceiling enforced at mint
   and re-enforced at verify, not an operational policy"*, in that constant's
   own doc comment in `proxenos-mesh-cert`. **An indefinite grant is already
   unrepresentable**, on every class, today. No v6 field is needed for it, and
   ADR 0032 does not force a v7 on this account. A class that wants a *tighter*
   ceiling than 365 days — and a microphone class should — gets it the way ADR
   0029 ratified every other constraint: as a new `(class, format_version)`
   profile that refuses by name on verifiers predating it. That is per-class by
   construction, so it needs nothing shared. The format also already knows which
   class a grant is in: `class` is tag 5 and selects the domain label the
   signature is made under, so an unknown class refuses before any signature
   check.

   **The use-count ledger.** The ledger is keyed by `grant_id` — the record's
   own doc calls it *"the ledger key and the revocation reference"*, and
   `GrantLedger::try_spend` takes the `grant_id` and its limit (plus the two
   clock arguments). It is not keyed by subject, session, or seat, so putting
   the principal in the binding changes nothing about what a spend is counted
   against. The consequence is worth stating rather than discovering: **a grant
   whose binding names several agents shares one budget across all of them.**
   If per-agent budgets are ever wanted, the answer is one grant per agent —
   which the format already expresses, which keeps each budget independently
   revocable by omission, and which leaves the ledger untouched.
   Widening the ledger key to `(grant_id, principal)` is refused here: it would
   make a budget's meaning depend on a field the ledger cannot see, since the
   binding is opaque bytes at the record layer.

**What does not change.** `expires_at_unix`, `GRANT_MAX_VALIDITY_SECS`, and the
`grant_id`-keyed use-count ledger, per decision 9. `subject_user` stays the
untyped human `UserId`. Grant seq 1 at epoch 19 stays valid and needs no
re-ceremony — v1-profiled records are seat-scoped by construction and keep
verifying under their v1 labels forever.
The `Attenuable` partial order gains no axis. The eight wire-scan rules, the
drop-don't-fail granularity, the one-set-per-fleet scope, and revocation-by-
omission are all unchanged. Enforcement stays off everywhere; this ADR does not
arm anything. No new capability grant variant, no new IPC oneof tag, no new
audit kind, no migration.

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Agent registry | `AgentId` (UUID), owning `UserId`, creation time | Local daemon only; the uuid alone reaches the phone in a ceremony request and the wire in a v2 grant binding | Daemon store on the owning seat | Life of the agent; deleted on explicit local delete |
| Agent petnames | uuid → human-chosen label | Never leaves the phone | Phone baseline, beside seat petnames | Life of the phone baseline; removed when the agent is removed from a signed set |
| Audit attribution | `AgentId` on existing payloads | Into the local hash-chained audit log | `audit_entries` | The audit log's own retention; append-only, never rewritten |

No new credential, key, or secret stream. No off-box flow beyond the uuid in a
grant binding, which is already root-signed and already crosses to the fleet.

### Custody table

Not applicable in the key-material sense, and decision 1 is what makes that
true: an agent holds no key. The only new custodied datum is the petname map,
which lives on the phone under the same custody as the seat petname map it sits
beside — plaintext in the app's own store, reachable only by the phone holder,
never transmitted.

### Approval surface

| Question | Answer |
|---|---|
| What exactly does the approver see? | Per grant line: the class (ssh-admission), the target seat by **petname + uuid fragment**, the binding's dimensions each named individually, and — new here — the agent by **petname + uuid fragment**. Not "an agent grant"; the specific agent, resolved on-device. |
| Can a compromised composer change what is signed without changing what the approver sees? | **No, provided the phone resolves agent identity from its own baseline.** The composer proposes a uuid; the phone renders the petname it holds for that uuid; an unknown uuid refuses loudly rather than rendering. This is the ADR 0029 rendering contract applied to a second identifier namespace, and it is the reason decision 7 keeps names off the wire. If a future composer were ever allowed to supply the display string, this answer flips to yes and the design is wrong. |
| Is it a diff or an inventory? | A **diff**. The grant plane's `replace` carries the complete desired standing set and revocation is by omission, so an inventory of N grants is unreviewable and misstates the decision. The phone diffs the proposed set against its baseline and shows what is being added, removed, and re-scoped — including a grant whose *only* change is which agent it names, which must render as a modification and never as an unchanged line. |
| Where does human-readable naming come from? | Approver-side, on the signing device. Phone-held petnames, allocated against phone-allocated uuids, with the seat petname-collision flag extended to agents: a colliding proposal is flagged naming the prior bearer by petname + uuid fragment + confirmation words, never silently rendered alike. |

**Disclosure:** No user-visible change — nothing here is built. When built: a
changelog entry for the agent principal and the `Requestor::Agent` attribution;
a release note for the ceremony v6 cut, which is a coordinated phone-and-daemon
upgrade and must say so; and the grant-plane read surface gains agent columns.

## Consequences

The daemon gains a durable object it did not have, and with it the obligation to
resolve one at the point of use on every mediated operation an agent performs.
That cost is real and it is the price of the product claim.

`Requestor::Agent` makes the audit chain answer "which agent" for the first
time. It also makes the *absence* of an agent meaningful: a `Session` requestor
is now positively "the human acting directly," where before it was "someone,
somehow."

Classes that adopt the v2 binding split their verifier surface in two for as
long as both profiles are fielded. That is the designed cost of the ADR 0029
evolution rule and it is bounded — a class retires v1 when no fielded record
uses it, which the grant plane can observe because it holds the complete set.

The phone gains a second petname namespace, a second allocation duty, and a
second collision check. That is the largest ergonomic cost here, and it lands on
the device with the least screen.

Nothing is armed. Enforcement is off everywhere; an agent dimension on a grant
nobody enforces changes no behavior until the arming runbook runs.

## Alternatives considered

- **Type the subject on the grant record.** Rejected — not on the merits here
  but because ADR 0029 settled it permanently and operator-ratified it. The
  reasoning stands: the principal is set-valued, attenuable, per-class in
  policy, and renderability-critical, which makes it a dimension of what the
  grant *reaches*, not a property of the grant. Re-opening it would also
  re-open the fail-open analysis on a frozen record shape.
- **Reuse `RecipeId` as the agent.** Tempting, because a recipe already names a
  durable configuration. Rejected: a recipe is a *template* and several
  sandboxes may launch from one, so recipe-scoped authority is a category the
  operator cannot reason about ("everything launched from this template," not
  "this agent"). It also makes the authority of an agent change when its recipe
  is edited, which is the wrong coupling.
- **Reuse `TaskId` with a longer lifetime.** Rejected: tasks are execution
  units and `TaskBound` already means something narrower. Widening its lifetime
  would silently widen every existing task-bound capability.
- **Agents as key-holders with their own capability keys.** Rejected per
  decision 1 — it converts a labelling problem into a key-management problem
  with a custody table, rotation, and a revocation namespace, for no gain the
  seat's key does not already provide. Worth re-opening only if agents ever need
  to authenticate to something the seat cannot vouch for.
- **Ship gortyn/2 seat-scoped and add agents later.** Viable, and it is the
  status quo. The cost is a second approval-surface review and a second rollout
  on the ssh-admission class, plus a period where the product claim is not true
  of the flagship capability. Recorded as the fallback if this ADR cannot
  precede gortyn/2.

## Acceptance criterion

1. `Requestor::Agent` threads end to end, and an agent-initiated operation is
   distinguishable from its owner's in the audit chain on a recorded run — the
   test that would have failed before decision 2 is that two agents owned by one
   user produce two distinguishable attributions for the same operation.
2. An `AgentBound` capability is provably below its `UserBound` parent under the
   existing `Attenuable` order, with the proptest and the deterministic table
   twin both extended, and the Z3 differential encoding agreeing.
3. A v2-profiled grant record refuses on a v1 verifier at `UnsupportedVersion`
   before any signature check, from committed bytes.
4. A ceremony request naming an agent uuid the phone does not hold refuses
   loudly, and a request whose only change is the agent a grant names renders as
   a modification in the diff — both pinned by cross-language vectors, not prose.
5. Grant seq 1 at epoch 19 still verifies unchanged, and the gate is green with
   no new audit kinds (57) and no new IPC tags.
6. A counted grant whose binding names two agents is proven to share one budget:
   spends attributed to either agent decrement the same `grant_id` row, and the
   grant denies once the budget is exhausted regardless of which agent spent it.
   This is the decision-9 semantic, and it is the one an operator is most likely
   to assume otherwise.
