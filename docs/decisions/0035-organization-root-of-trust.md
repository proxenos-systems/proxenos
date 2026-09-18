# ADR 0035 — Organization root of trust as a ceiling authority

> **Status:** Draft
> **Date:** 2026-08-18
> **Graduates:** `future/0038` (organizational key authority and non-phone
> keystore backends) — this is the commercial-tier decision 0038 waits on. It
> takes 0038's keystore-backend menu, provenance-token assignment, and k-of-n
> model by reference and does not restate them; it **diverges on shape**, and
> that divergence is the substance of the ADR (§"Which reserved shape"). 0038
> is not superseded — its persona survives unserved by this ADR.
> **Closes / declines:** ADR 0011's flagged-open question, *"where the depth-≥2
> chain roots"* — declined rather than answered, by proposing a shape with no
> depth-≥2 chain. The question survives for the hierarchical path.
> **Depends on:** ADR 0016 items ⑥ (key provenance), ⑦ (issuer chain,
> reserved and left unexercised), and ⑤-tightened (authority-scoped epochs) —
> the reservations that make this implementable with no certificate format
> revision. Answerable to ADR 0012 §3 (do not foreclose the org tier) and
> consistent with ADR 0012 §4 (authorization vs policy).
> **Paired with:** ADR 0031. The ceremony-schema v6 cut is specified in
> ADR 0031 decision 6 and referenced here, never restated.
> **Related:** [future/0104](../future/0104-policy-scoped-audit-compliance-record.md)
> scopes enterprise audit governance and verification without making ceiling
> attachment consent to read or export evidence.
> **Note:** Proposal drafted 2026-08-18 from the Proxenos × nono assessment.
> Nothing here is built or scheduled.

## Context

Organizations want to bound what their people's machines may do — revoke a
departing employee's fleet access, forbid a class of capability across every
seat, satisfy an auditor. Proxenos has no org concept. Its root is one person's
phone Secure Enclave, and its sovereignty claim — no account, no control plane,
the daemon is not the authority — is the thing that distinguishes it from every
system in `landscape.md`.

Those two facts are in obvious tension, and the tension has a wrong answer that
is easy to reach: give the org the root. That is where a control plane comes
from.

### Which reserved shape

ADR 0016 froze the certificate format against **two different** org futures, and
they are not variations on a theme:

- **Item ⑦, issuer chain.** *"This is what lets an organizational authority
  later sit **above** device certificates without a format break."* Hierarchical:
  the org root issues, device certs chain to it at depth ≥ 2.
- **Item ⑤ (tightened), authority-scoped epochs.** *"Organizational revocation
  epochs must not collide with personal-root epochs. v1 has exactly one
  authority per mesh (the phone root), so behavior is unchanged."* Parallel: two
  authorities coexist, each with its own epoch namespace.

`future/0038` sketches the **hierarchical** one — *"org-custodied root, depth ≥ 2
chains, k-of-n operator quorum; phones demote to operator credentials."* It is a
coherent design for its stated persona: organizations whose principals refuse
any individual's phone as the mesh root.

It also has a consequence 0038 does not dwell on. If your device cert chains to
the org root, then leaving the organization is an identity event: your seat's
trust path runs through a key you do not hold, and the org can end your
machine's participation in your own fleet. The sovereignty guarantee inverts.
For the persona 0038 names — an enterprise that wants exactly that — this is the
feature. For everyone else it is the thing they were avoiding by choosing
Proxenos.

**The org tier is a direction the project committed to keeping open, not a new
proposal.** ADR 0012 §3 (the pluggable-allocator rule) states the mandate
directly:

> ***"Do not hard-code phone-allocation as the only path** in the v2
> implementation — that is the trap that would foreclose the org tier."*

The specific rule that mandate governed is since dissolved — ADR 0015 removed
`mesh_ip`, so no address allocation remains to make pluggable — but the mandate
is why an org story is owed at all, and it is the standard this ADR is
answerable to: whichever shape wins must not itself become the trap that
forecloses the other.

**The weight of recorded expectation, however, is on the hierarchical side, and
this ADR should not pretend otherwise.** Three places assume it: ADR 0016 item
⑦; `future/0038`'s sketch; and `invariants.md`'s "the allocator rule is
dissolved (ADR 0015)" bullet, under §Mesh coordinator & device identity — which
is worth citing for what it actually says rather than for the mandate above,
since it records that with the allocator rule dissolved, *"the rule's purpose
(never hard-code a phone-only path that traps out the org tier) survives in
0011's chain-depth ≥ 2 issuance structure."* That is a claim about which
**embodiment** now carries the purpose forward, and the embodiment it names is
hierarchical.

ADR 0011 goes further and flags the live question by name:

> *"**One semantic decision remains genuinely open — flagged so it is not
> lost:** **where the depth-≥2 chain roots.** The prosumer root is the phone.
> The `org → user → device` chain needs a root: an **admin's phone** (preserves
> the phone-rooted differentiator at the org tier) versus an **org CA / managed
> key** (breaks phone-rooting for orgs). … the phone-rooted thesis argues for
> admin-phone-rooting, and the commercial-tier ADR must close it."*

This is that ADR, and it declines the question's framing. Both of ADR 0011's
options are hierarchical — they differ only in *what* sits at the top of an
`org → user → device` chain. **This ADR proposes a third answer that dissolves
the question rather than closing it:** keep the chain at depth 1, rooted where it
is, and add the organization as a *parallel* authority that can only narrow.
ADR 0016 item ⑤-tightened is the reservation that makes it legal; ADR 0011's
open question survives untouched, to be closed only if the hierarchical path is
ever taken.

That framing is a claim this ADR has to earn, not assume. It earns it on the
failure mode (decision 8) and on the sovereignty guarantee, and it pays for it
by leaving `future/0038`'s persona unserved.

## Decision

1. **Org authority is a ceiling, never a union: effective = personal ∩ org.**
   An organization can narrow what a seat may do. It can never grant a machine a
   capability its owner did not approve, and it never appears in the chain that
   makes a seat's identity valid. The shipped precedent is the relay ceiling,
   which `invariants.md` records as enforced seat-side (byzantion/5.3, ADR 0019)
   and which CLAUDE.md's mesh checklist compresses to *"The relay ceiling is
   seat-side: effective = authorized ∩ `relay_selection`, never widens."* This
   is that pattern one level up, and the seat-side enforcement posture carries
   over — the ceiling is applied by the seat's own daemon against its own
   installed state, not by a remote decision the seat trusts.

2. **Certificates stay depth-1 self-rooted to the personal phone root.** The org
   root does not issue device certs and does not appear in a chain walk. ADR
   0016 item ⑦ stays reserved and unexercised. What the org signs is a distinct,
   parallel root-signed artifact family — an **org ceiling set** — in the ADR
   0019 `LABEL || payload` discipline with its own per-type domain label, exactly
   as the relay voucher (ADR 0028 decision 3) and the grant set (ADR 0029)
   established. Adding an artifact family is the well-worn path; re-rooting
   identity is not.

3. **The org root is hardware-custodied, and its provenance token comes from
   the append-only provenance list.** `tpm2` for a machine-resident org root,
   `pkcs11` for an HSM, `fido2`/`piv` for a portable one — the provenance values
   ADR 0016 lists as anticipated and leaves `future/0038` to finalize.
   Provenance stays a self-attested custody claim (ADR 0016 ⑥) and
   `VerifierPolicy` continues to select strictness only. The backend menu is
   `future/0038`'s and is not restated here.

   **k-of-n is 0038's model and it composes with the ceiling, in one direction
   only.** A quorum that narrows is safe and needs no further analysis: it is
   the reducing direction, and decision 8 already bounds what an org signature
   can do regardless of how many operators produced it. Nothing in this design
   may let a quorum *widen* a seat — not as an emergency path, not as an
   override, not as a "the org vouches for this" exception. A quorum inherits
   the ceiling's limits rather than escaping them, because the limit is a
   property of what an org signature *means*, not of how hard it was to
   produce. Under the ceiling model a single-custodian org root is also safe
   enough to ship first, for the same reason.

4. **An org attaches by personal ceremony. The org cannot attach itself.** A
   seat comes under an org ceiling only when the seat's own phone root signs an
   **org attachment** naming the org's public key and its human-readable
   petname. This is the sovereignty hinge: attachment widens the set of parties
   who can affect this seat, so it requires the trusted display, on the owner's
   phone, as a diff. No enrollment token, no invite link, no server-initiated
   join — the shapes that make an account.

5. **Detachment is unilateral, and it falls out of ceiling semantics.** A seat
   leaves an org by a personal ceremony that removes the attachment. The org's
   cooperation is neither required nor possible to withhold, and no key the org
   holds is involved. This is safe *because* the ceiling only narrows: removing
   a ceiling can only widen the seat back toward its own personal authority,
   which its own phone already approved. The seat keeps its identity, its certs,
   its fleet, and its machines; it loses access to whatever the org's shared
   resources were, because those live behind the org's own grants and
   entitlements, not behind the seat's.

6. **A "class of capabilities" is expressed over the existing frozen
   discriminants, as a subset.** On the factor-signed plane, over the
   `GrantClass` discriminants (`1` ssh-admission, `2` ssh-signing, `3`
   inference-egress, `4` privileged-command — designed only). On the engine
   plane, over `CapabilityGrant` variants. In both cases the ceiling is a
   **set-subset** with the same semantics as `SandboxLifecycle`'s allowed-tier
   axis: the empty set is the lattice bottom, absence of a ceiling means
   unconstrained, and an unknown discriminant in a received ceiling **fails
   closed** rather than being ignored. No new grammar; the org narrows using the
   vocabulary that already exists.

   - *Design input from the gortyn/4 planning (2026-09-17; this ADR is still
     Draft).* Mesh agent forwarding shows where a discriminant-subset ceiling
     has purchase and where it does not. On the DIALING seat it has: forwarding
     is mediated by its own engine-plane variant (`agent_forward`, tag 29),
     created deliberately so a ceiling can forbid "use another seat's agent"
     without forbidding the local agent door (tag 28) — and because the door
     checks the capability per request, the ceiling must be enforced at
     CHECK, not only at issue: the host-side door's capabilities are
     owner-issued User-bound through the ordinary issue door (the gortyn/4
     Codex round replaced daemon issuance from config, 2026-09-17), so an
     issue-time filter would see them, but a per-request check is still the
     enforcement that binds. On the KEY-HOLDING seat it has NONE: serving
     `proxenos/agent/1` is gated by `[mesh].serve_agent` plus a class-2
     verdict, so a ceiling could forbid a seat from SERVING its agent only by
     excluding `ssh-signing` entirely, which also ends local signing.
     gortyn/4 names this and does not build around it. Two ways to close it
     when this ADR leaves Draft: a serving-side engine-plane variant,
     owner-armed like the host door's pair (so the retrofit costs operators
     one arm step), or a binding-level narrowing on class 2's requester
     dimension ("no peer requesters") — the second is a grammar beyond
     "subset over discriminants", which is the thing to decide.

7. **An org sees nothing about a seat.** No telemetry, no inventory, no
   heartbeat, no confirmation that a ceiling was applied. The org signs ceilings;
   it does not receive state. This is not an omission to be filled in later — it
   is what keeps the org plane from becoming the control plane, and it extends
   the coordinator's zero-knowledge discipline (RAM-only, ZDR, CI-enforced by a
   dependency-tree deny step) to a second authority. An org that needs to know
   whether a seat complied is asking for a control plane and should be told so.
   Attestation of *evidence* is a different question and belongs to ADR 0033,
   where the seat chooses to ship it.

   [future/0104](../future/0104-policy-scoped-audit-compliance-record.md) describes
   a separately authorized audit profile, receiver and expected reporting roster.
   An org may gate its own resources on fresh evidence under that grant; it
   cannot silently enroll a seat in collection or prevent export revocation or
   personal detachment. Policy, receipt and checkpoint signatures authenticate
   statements, not proof that a compromised seat enforced the ceiling.

8. **Org-root loss and compromise are bounded by construction.** A **lost** org
   root is a stuck ceiling: seats stay at their last-installed org constraint
   until they detach, which decision 5 lets any of them do unilaterally at any
   time. A **compromised** org root can narrow arbitrarily — it can deny — and
   can do nothing else. It cannot grant, cannot issue, cannot impersonate a
   seat, and cannot read anything. The worst case is fleet-wide denial of
   service against seats that have voluntarily attached and can voluntarily
   detach. Compare the hierarchical model, where a compromised org root can
   issue certs for seats that do not exist and end the ones that do. **This
   asymmetry is the strongest argument for the parallel shape and should survive
   into any future re-litigation.**

9. **Authority-scoped epochs go live.** ADR 0016 item ⑤-tightened stops being a
   reservation: the org ceiling set carries its own monotonic epoch in the org's
   own namespace, and install-iff-strictly-greater applies per authority. A
   personal epoch and an org epoch never compare. The anti-rollback floor
   discipline (refuse, never skip ahead) applies within each namespace
   independently.

10. **A ceiling update needs no user approval; an attachment does.** This falls
    straight out of the direction-of-authority rule of ADR 0034: an org
    tightening its ceiling only reduces authority, and the worst case of a
    swapped artifact in the reducing direction is that too much was revoked —
    recoverable, never escalation. So an org ceiling installs on the seat's next
    sweep without the owner touching anything. Attachment, which widens who may
    affect the seat, requires the phone's trusted display. Detachment reduces
    the set of parties with authority over the seat and is therefore also safe
    at the lower tier — see ADR 0034 for the tiering doctrine and `future/0063`
    for why a screenless token may decide reducing operations at all.

11. **The ceremony request carries org attachment at v6**, per ADR 0031 decision
    6 — one schema event for both ADRs, specified there.

12. **Nothing commercial enters the signed plane.** ADR 0012 §4 already draws
    this seam: the cert binds *authorization* — what a device may do, rare and
    re-issue-gated — while mutable operational *policy* lives in the coordinator
    and `ee/` layer and changes without re-issue, which `invariants.md` states as
    *"so business reconfiguration never generates cert churn."* An org
    attachment and an org ceiling are authorization and belong on the signed
    side. **Seat counts, licence terms, billing state, renewal dates, and
    entitlement status are policy and stay off it** — they live where ADR 0028's
    voucher lives, and ADR 0036 builds there. The test is the churn question: if
    changing it should not require a ceremony, it does not belong in a signed
    artifact. An org that lets its subscription lapse must not thereby
    invalidate a cert, and a seat that cannot reach the entitlement layer must
    not thereby lose its identity.

**What does not change.** Cert format version, chain depth, and the seven-item
freeze. `VerifierPolicy`'s two arms. The personal root's exclusive authority
over membership, revocation, and grant issuance. The coordinator's
publish-never-sign posture and its zero-knowledge boundary. Enforcement stays
off; this ADR arms nothing.

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Org attachment | Org public key, org petname, attach epoch | Phone → signed ceremony → seat | Phone baseline; seat's installed state | Until the seat detaches |
| Org ceiling set | Org public key id, epoch, per-plane class subsets | Org admin app → seat (any transport; it is root-signed and self-verifying) | Seat's installed state, latest only | Superseded by the next greater epoch, or discarded on detach |
| Org petname | key id → human label | Never leaves the phone | Phone baseline | Life of the attachment |

**Nothing flows from the seat to the org.** That row's absence is decision 7 and
is the point.

### Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Org root generation | Org's TPM 2.0 / HSM / portable authenticator | Hardware-resident, non-extractable | The org's designated operator(s) at the device |
| Org root at rest | Same hardware | Hardware-held; never exported | Same |
| Org signing | In-hardware over `LABEL \|\| payload` bytes marshalled by the admin app | Signature only leaves the hardware | The operator performing the ceremony |
| Org public key in transit | Inside a personally-signed attachment | Public material | Anyone; it is public by construction |
| Org root backup | **Out of scope here** — deliberately | — | Unspecified: a lost org root is survivable per decision 8, which is why this is not a ship gate. `future/0035`'s seed-escrow track is the *personal* root's recovery story and does not transfer — an org root is hardware-resident with no seed |

The seat holds no org secret at any step. The personal root's custody is
unchanged and is not restated.

### Approval surface

| Question | Answer |
|---|---|
| What exactly does the approver see? | At **attachment**: the org's petname and a key-id fragment, the fact that attaching permits this key to narrow this seat's authority, and the specific class subsets the initial ceiling asserts — each class named on its own line, never "an org policy." At **detachment**: which org, and what regains availability. Ceiling *updates* are not approved on the phone (decision 10) and therefore have no phone approval surface; their surface is the seat's grant-plane read view, which must show the effective set, the personal set, and the org ceiling as three distinguishable things. |
| Can a compromised composer change what is signed without changing what the approver sees? | For attachment, **no**, under the same discipline as ADR 0031 decision 7: the composer proposes a key; the phone renders the petname *it* holds, refuses an unknown key rather than rendering it raw, and flags a petname collision naming the prior bearer. The org's key id is the thing signed and the thing rendered. For ceiling updates the question is differently answered rather than dodged: nothing is approved, so nothing can be mis-shown, and the safety comes from the reducing direction rather than from the display. |
| Is it a diff or an inventory? | A **diff**, at both attachment and detachment, against the phone's baseline. The seat's read surface additionally owes a diff view for ceiling updates, because "what did this org change" is the operator's first question after a capability stops working. |
| Where does human-readable naming come from? | Approver-side. Phone-held org petnames, on the seat-petname pattern, with the same collision flag. An org-supplied display name on the wire is refused for the ADR 0030 reason — it is a display-trust problem the project would own forever, and an org is exactly the party with an incentive to choose a confusable one. |

**Disclosure:** No user-visible change — nothing here is built. When built: a
release note for ceremony v6 (a coordinated phone-and-daemon upgrade, shared
with ADR 0031); a changelog entry for org attachment and detachment; and an
explicit statement, in the org-facing material, that Proxenos transmits nothing
from a seat to an org — because a customer who assumes otherwise has bought the
wrong product.

## Consequences

The sovereignty claim survives contact with organizations, which is the point.
"Your machines remain yours; an org can only narrow what they do, and you can
leave without asking" is a sentence that stays true, and it is a sentence no
competitor in `landscape.md` can say.

The org gets a genuinely weaker product than a control plane offers, and sales
will feel it. An org cannot inventory its seats, cannot confirm a ceiling took
effect, and cannot stop a determined employee from detaching. What it gets is
cryptographic assurance that a seat which *has not* detached is bounded — and
detachment is observable at the point where it matters, because the org's shared
resources are behind the org's own grants and a detached seat simply cannot
reach them. That is the honest pitch and it should be made in those words.

Two authorities means two epoch namespaces, two install paths, and two revisit
questions on every future format change. ADR 0016 anticipated the cost; this
ADR spends it.

`future/0038`'s persona is unserved by this ADR and stays unserved. An
organization that refuses any individual's phone anywhere in the trust path
needs the hierarchical model, and this ADR does not deliver it.

## Alternatives considered

- **The hierarchical model (`future/0038`'s sketch): org-custodied root, depth
  ≥ 2, phones demote to operator credentials.** Rejected as the *default*, kept
  as an option for 0038's persona. It inverts the sovereignty guarantee —
  leaving becomes an identity event and a compromised org root can issue and
  end seats. Shipping both models doubles the trust surface and gives the
  project two incompatible answers to "who is the root," so if both ever ship
  they must be mutually exclusive per fleet, chosen at enrollment, and never
  convertible in place.
- **Org authority as a union (org may also grant).** Rejected outright. It is
  the control plane, wearing a signature. It also breaks the analysis in
  decision 8 — a union-capable org root's compromise is an escalation, not a
  denial.
- **Org attachment by enrollment token, nono-style.** Rejected: a
  one-time bearer token bootstrapping a trust relationship makes the org's
  server the root of the seat's org identity, and it is the exact shape that
  turns into an account. The personal ceremony is slower and is the product.
- **Let the org see attachment state.** Rejected per decision 7 — the first
  telemetry field is the beginning of the control plane, and the demand for it
  will be constant. Recorded so that the next person who proposes it finds the
  refusal and its reason rather than an omission.
- **Defer entirely to `future/0038`.** Rejected because 0038 sketches a
  different shape for a different persona, and reading it as "the org story" —
  which is easy to do from its title — would land the project on the
  hierarchical model by default rather than by decision.

## Acceptance criterion

1. A seat under an org ceiling refuses an operation its personal grants permit
   and the org ceiling excludes, and permits the intersection — proven on a
   recorded multi-seat run, not a unit test.
2. Detachment is unilateral: a recorded run where the seat detaches with the org
   root offline and unreachable, and regains its personal authority.
3. A compromised-org-root drill: an org ceiling signed by a key that narrows
   everything to the empty set is installed, denies as designed, and is fully
   recovered from by detachment alone — no org cooperation, no re-enrollment,
   no personal re-key.
4. An org ceiling naming an unknown class discriminant fails closed.
5. Personal and org epochs are proven non-comparable: an org epoch greater than
   the personal epoch installs neither the personal set nor anything else, and
   each namespace's refuse-never-skip-ahead floor holds independently.
6. Zero seat→org flow, asserted the way the coordinator's zero-knowledge
   boundary is asserted rather than by inspection.
7. The gate is green with no cert-format change, no chain-depth change, and no
   new audit kinds.
8. **`future/0038`'s ship gate, discharged or explicitly deferred.** 0038 gates
   the org authority on *"quorum-loss recovery + operator-collusion bounds
   written down."* Under the ceiling model both are answered by construction
   rather than by mechanism, and the acceptance criterion is that the answers
   are *written down and tested*, not merely argued: **quorum loss** is decision
   8's stuck ceiling, recovered by the unilateral detachment of criterion 2, so
   there is no recovery ceremony to design; **operator collusion** is bounded by
   decision 8 plus the k-of-n clause in decision 3 — colluding operators can
   narrow to nothing and can do nothing else, which criterion 3 already drills.
   If the hierarchical path is ever taken instead, neither answer transfers and
   0038's gate returns in full, along with ADR 0011's open question about where
   the depth-≥2 chain roots.
9. Nothing commercial appears in a signed artifact (decision 12) — checked the
   way the zero-knowledge boundary is checked, not by review.
