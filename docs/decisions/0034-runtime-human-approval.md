# ADR 0034 — Runtime human approval as an authority source

> **Status:** Accepted
> **Date:** 2026-08-18
> **Ratified:** 2026-10-07 — the gortyn/phase-6 flagship, run 2026-10-06 on
> mac-dev (AVF, posture `on`, Touch ID at the seat) at `106b22ac`:
> `docs/prds/gortyn/results/M6.5.jsonl` + `M6.5-real-fleet.md` (transcripts
> `results/transcripts/M6.5/`), the ceremony in `M6-fleet-ops.md`, and the
> per-item close texts P6-25…P6-27 in
> `docs/prds/gortyn/phase-6-touch-approval.md`. The criterion below, item by
> item: (1) `touch-flagship` with the 4-use K_F; (2) arms 2 and 2b, a touch
> and the push proceeding, the spend recorded `counted true`; (3) arm 3,
> `budget_exhausted` with no sheet; (4) arm 4, `approval_timeout` inside its
> bound; (5) arms 5a and 5b, no sheet and `no_matching_grant`; (6) arm 6, an
> approval the post-answer check refused `grant_expired`, with P6-2's tamper
> splices (`M6.1.jsonl`); (7) every lane green, the audit-kind total still
> 60, and no new IPC oneof tag (the one new tag is the sandbox control
> frame's 18).
> **Amendment ratified:** 2026-10-22 — the gortyn/7.5 legs on the real fleet (L1 on odin-dev,
> L2 on mac-dev; `docs/prds/gortyn/results/M7.5.jsonl`): the 2026-10-21 amendment's YubiKey
> factor asked, spent and refused as written on both platforms.
> **Note:** Drafted 2026-08-18 from the Proxenos × nono assessment. Extends
> `future/0063` with a third legitimate role for a screenless hardware factor;
> `future/0063` now records that role and points here for it. Paired with
> `future/0097`, which builds the revocation path on this doctrine.
> **Amended:** 2026-10-21 — gortyn/7.4, the phase-7 docs milestone, ahead of
> the phase close at 7.5 (YubiKey PIV as a screenless factor on Linux and
> macOS, `docs/prds/gortyn/phase-7-yubikey-approval.md`):
> one amendment block after decision 10 — the YubiKey at the screenless tier
> (decision 2), PIN + touch at endpoint scope and the PIN's cadence (decision
> 6), six factor-failure values (decision 8), the answering factor recorded
> with strings only (decision 9), and the custody consequence; 2026-09-29 —
> the gortyn/phase-6 planning (Touch ID runtime
> approval on a local Mac, `docs/prds/gortyn/phase-6-touch-approval.md`):
> names a Mac's Secure Enclave key behind Touch ID as a screenless factor
> (decision 2); each ASK spends (decision 4); biometry-only is user-verified
> (decision 6); the four typed no-approval reasons (decision 8); recorded
> spends are chain-derived and the kind total 60 (decision 9); `audit` shows
> no prompt (decision 10); the inventories, the approval surface, the
> consequences and the acceptance criterion follow. The status was Draft
> then; it flipped to Accepted at that phase's close, on its recorded flagship
> (Ratified 2026-10-07, above).

## Context

A denial is terminal. When a sandbox hits a policy boundary — a host outside
the egress allow-list, a credential it was not granted, a tool it may not
launch — the operation fails and the only remedy is to change the recipe or the
grant set and start over. There is no way to say *this specific thing, once,
now*. The nono comparison named the cost of that: its agent-harness operator
counted day-two debuggability among the dimensions the gap infects, because
*"a denial is a bodiless 403 I have to reconstruct from `query-audit`."*

nono has three answers to this and we have none: capability elevation via
seccomp user-notification with fd injection, a supervisor `ApprovalBackend` that
prompts a human and denies on timeout, and supervised URL opening. Each is a
runtime human decision that unblocks a specific act without editing policy.

The reason this is an ADR and not a feature is that the obvious implementation
destroys the property that distinguishes this system from every other one in
the landscape. In MXC, OpenShell, and nono the local process is the policy
authority; compromise it and you can widen policy. Here the phone is the
authority and proxd only enforces, so compromising the daemon does not let an
attacker widen a grant. **A local prompt that can widen authority hands that
property back.** A prompt is rendered by the daemon, on a display the daemon
controls, to a human who cannot independently verify what the daemon is asking
about. That is the compromised-composer hole, relocated from the ceremony to
the runtime.

`future/0063` already settled the adjacent question for hardware factors and its
finding governs here: a YubiKey has no display, so it signs whatever the
composer shows it. It permitted two roles — witness co-signer, and
pre-authorized narrowly-scoped succession authority — and refused the ordinary
ceremony signer outright. This ADR adds a third permitted role, runtime
approval, and has to justify it without reopening the hole 0063 closed;
`future/0063` carries that role as its item 3 and defers the formalization
here.

The justification is not effort. A ladder ordered by how much work the human
does (touch < PIN + touch < phone) looks principled and is not: a PIN proves
possession and knowledge, which defends a stolen token, but it establishes
nothing about whether the human understood the artifact. Under 0063's doctrine
touch and PIN + touch are the *same* approval tier. The axis that actually
separates them from the phone is **whether the approver could see what they were
approving**.

## Decision

### 1. Runtime human approval exists, as a third role beside `future/0063`'s two

A hardware factor may participate in a decision at the moment of use, not only
at ceremony time or in recovery. This is additive to 0063's role list and does
not disturb its refusal of the ordinary-ceremony-signer role.

### 2. There are exactly two approval tiers, and trusted display sets them

- **Screenless tier** — a factor that cannot render what it is approving. A
  YubiKey touch is here. A YubiKey PIN + touch is *also* here.
  - *Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* A Mac's Secure Enclave key behind Touch ID is here too. The
    macOS sheet does show text, but the text is the daemon's — the same
    daemon whose lies this ADR assumes — so it is context, not a trusted
    display.
- **Trusted-display tier** — a factor that renders a reviewable diff before it
  signs. Today that is the phone, and only the phone.

**PIN is an authentication dimension, not an approval tier.** It raises the bar
against a stolen or borrowed token; it says nothing about comprehension. Decision
6 gives it the job it is actually good for.

Rationale: this is the only ordering that survives the approval-surface
question. Any ladder that lets accumulated factors substitute for a display is
asserting that enough ceremony makes blind signing sighted, which is false.

### 3. A screenless factor may only *consume* authority; only a trusted display may *create* it

This is the load-bearing decision and it is structural, not policy.

- **Creating** authority — issuing a grant, adding a member, raising a tier,
  widening a binding — requires the trusted-display tier. Always.
- **Consuming** a pre-authorized allowance — spending one unit of something the
  phone already approved, on its own screen, in advance — may be decided at the
  screenless tier.

The structural part: a screenless factor's signature is only accepted over
artifact types that have no encoding for *add*. It is not that we choose not to
let a token widen authority; it is that the artifact a token can sign cannot
express widening, so a compromised composer has nothing to swap it into. This
mirrors `future/0063`'s role 2 — the blast radius of blind signing is bounded to
an act the phone approved in advance, on its own screen — moved from succession
to runtime.

The consequence worth stating plainly: **runtime approval never unblocks
something no grant anticipated.** "Allow this once" is only available where the
phone previously signed an allowance saying this class of act may be
human-acknowledged at runtime. An act outside every allowance is a policy
change, and policy changes need the phone. This is narrower than nono's model,
where a supervisor prompt can grant a path the profile never mentioned, and the
narrowing is the point.

### 4. A runtime approval mints nothing durable — it decrements a budgeted allowance

No ephemeral grant is issued, no capability is minted, nothing outlives the
operation. The pre-authorized allowance is a budgeted grant in the existing
ledger and each approval spends against it, reusing the machinery that already
reports `budget_exhausted`. An exhausted allowance denies exactly as it does
today.

*Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* Each ASK
spends, not each approval: a finite use is spent AFTER the factor reports it
can ask and BEFORE the prompt, answered or not. The allowance bounds the
prompts a human can be shown as well as the acts they can approve. An
unlimited allowance still asks, but consumes no counted budget. One prompt
is shown at a time, asks queue in order within a sandbox and take turns
across sandboxes (the gortyn/phase-6 design review's H1, the operator's
ruling), and a sandbox whose asks held the sheet permit and ended without
an approval backs off exponentially (H2; the Codex round's Q10). This
includes failures before readiness, exhausted allowances and ledger faults;
asks ending while queued do not advance it. Q02 includes unlimited
allowances, whose asks spend no counted budget; `audit` has no such streak.
A fresh standing allow under the permit neither advances nor resets the
streak (Codex round 2's R2-Q04).

A queued timeout, a withdrawal before spending, a deadline expired at the
permit or after readiness but before spending, and a fault before readiness
spend nothing. A deadline or withdrawal during a successful finite spend
leaves that use spent with no prompt; a post-readiness fault can likewise
prevent a prompt without refunding a spend. An exhausted allowance raises
no prompt. Cancellation never abandons an in-flight ledger spend. These
are the PRD's readiness, deadline and O1 rules, not a refund policy.

Rationale: minting an ephemeral grant would create a second, short-lived
authority object whose attenuation, audit, and revocation semantics would all
need to be defined and would all be places to get it wrong. Spending a budget
introduces no new object.

### 5. Authority-reducing operations are decidable at the screenless tier directly

Revocation, removal, denial, and killing a live session may be approved by a
screenless factor without a pre-authorized allowance, because the failure mode
of a swapped artifact is *revoking more than intended* — recoverable, and never
an escalation. The direction of the authority change is what makes this safe,
not the ceremony around it.

`future/0097` builds the fleet revocation path on this decision. Note the
asymmetry it implies, which is deliberate: **a screenless factor may set a
suppression; only a trusted display may lift one.** Emergency revocation is
cheap and un-revocation is expensive, which is the correct direction for both
to be hard in.

### 6. PIN gates blast radius, not approval depth

Where a screenless decision's scope varies, the authentication tier scales with
it:

- **Touch alone** — scoped to the endpoint the human is physically at.
- **PIN + touch** — fleet-wide scope.

*Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* A biometry-only factor — Touch ID with no passcode fallback,
the key invalidated when the enrolled fingers change — verifies the USER, not only presence; whether that licenses fleet scope is
the live channel's decision, not this amendment's. gortyn/phase-6 uses it at
endpoint scope only: the Mac's own sandboxes. What satisfies a record marked
human-in-the-loop is a user-verified factor whose approval scope covers the
enforcing seat — Touch ID at the seat now; PIN + touch at fleet scope, and the
phone at any scope (decision 7), later. A weaker factor needs an appended
loosening field on the record, which an older verifier ignores and so stays
strict.

Both are the same approval tier and both are reducing-only. The PIN is
proportionate to what a stolen token could cost, which is a genuine security
property, unlike a PIN used to pretend a screenless approval became a sighted
one.

### 7. The phone is a universal substitute

The trusted-display tier strictly dominates the screenless tier, so the phone
may approve anything a YubiKey may approve, at any scope. A human already
holding their phone never needs to find the token. There is no operation that
requires a YubiKey specifically.

### 8. Absence of an approver fails closed, in bounded time

A pending approval that receives no answer within its bound resolves to
**denied**, never to allowed and never to an indefinite block. The refusal is
typed and distinguishable from a policy denial, so a human reading it can tell
"no one answered" from "this was never permitted" — the distinction
`future/0096` is about. Timeout, factor error, and a malformed response all
resolve identically to denied, matching nono's `ApprovalBackend` on the one
design point where it is unambiguously right.

*Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* The typed reasons are `approval_timeout` (no answer in the
bound), `approval_declined` (the human refused), `approval_failed` (the
factor could not be used) and `approval_withdrawn` (the caller went away or
the seat is stopping before an answer — the fourth added by the gortyn/phase-6
design review's O1, the operator's ruling), appended to the grant plane's
denial vocabulary.
They are local-only: no peer can honestly author one, so the forwarding door
refuses them from a peer. An exhausted allowance keeps the existing
`budget_exhausted`.

### 9. The approving factor is recorded, and so is what it consumed

The audit records the factor class and its key provenance when engaged, the
scope decided, the allowance consumed, and the observed spend and outcome.
It makes no remaining-balance claim (R2-Q08, below). An entry that records
approval without recording *which pre-authorization was spent* cannot answer
the question an auditor will actually ask.

Whether this needs new audit kinds or extends existing ones is an
implementation question with a known bar: ADR 0013 and ADR 0023 each landed a
whole backend with zero new kinds, and 57 is the current registered total.

*Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* The total is 60, and the screenless tier adds no kind: the
factor kind, its policy, its key fingerprint, its registration, the wait and
the effective timeout, and whether the deciding record was human-in-the-loop
are appended to the existing `grant.allowed` and `grant.denied` rows, with the spent allowance's id and whether a use was
counted on the denial too. The budget position is DERIVED from the chain (the
counted rows for that allowance), not read from the ledger, whose one-method
seat stays frozen until `future/0119` widens it once.

*Amended 2026-09-29 (the gortyn/phase-6 Codex round's Q01; the operator's
ruling).* What the chain gives is RECORDED spends, a lower bound. A spend
that commits after the ledger's timeout, or a best-effort row that is lost,
leaves the chain short, never long, so the ledger stays the authority and
nothing overspends. A ledger fault on an approval records no claim about a
spend: `counted` is absent.

*Amended 2026-09-29 (the gortyn/phase-6 Codex round 2's R2-Q05 and R2-Q08;
the operator's ruling).* A denial also records whether a human had approved
(`optional bool approved`, true only when the authority lapsed after an
approval, absent otherwise); the factor fields say only that the factor
was engaged, from readiness. The chain makes no remaining-balance claim,
since a pruned ledger counter restarts for a reused id; grant ids are never
reused.

### 10. Runtime approval respects the enforcement posture

The gate participates in `off` / `audit` / `on` like every other grant-plane
consumer. Under `audit` a runtime approval is computed and recorded and the
operation proceeds regardless, which is how the prompt's own defects get found
on a live seat before anyone depends on it.

*Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* Under `audit` the verdict is computed and the would-be ask is
recorded, but the human is NOT asked: no prompt is shown, the operation
proceeds, and the row says it would have asked. A prompt whose answer cannot
change the outcome would teach the human to touch without reading.

### Amendment 2026-10-21 — gortyn/phase-7: a YubiKey PIV key as a screenless factor

*Amended 2026-10-21 (gortyn/phase-7; its PRD's decisions 1, 5, 6, 7, 8).*

- **Decision 2.** A YubiKey PIV key behind PIN + touch is at the screenless
  tier, as the ADR already says; the desktop prompt's text and the banner
  are the daemon's — context, not a trusted display. Human-in-the-loop is
  a person AT the seat: no session PIN over SSH, no headless mode.
- **Decision 6.** gortyn/phase-7 uses PIN + touch at ENDPOINT scope only
  (the seat's own sandboxes); whether PIN + touch licenses fleet scope is
  the decision of the phase that adds `phone_signed` registration and
  re-presents peer-bound records. The PIN's cadence is the platform's:
  per ask where the helper verifies (Linux desktop) and per operation on
  macOS;
  the token's policy is PIN ALWAYS in every case (Q9).
- **Decision 8.** Six factor-failure values are appended under
  `approval_failed`: `token_absent`, `token_busy`, `smartcard_unavailable`,
  `pin_required`, `pin_wrong`, `pin_blocked`. A wrong PIN after readiness
  is an answered ask that spends; before readiness nothing is spent.
- **Decision 9.** Strings only: the factor kind, policy and the failure
  values are new VALUES of the existing fields; the factor recorded is the
  one that answered `ready`. The token's serial is not recorded (Q11).
- **Custody consequence.** The PIN is held by the OS smart-card stack, the
  prompt program and, on Linux, the helper until its one VERIFY; never by
  proxd, and never on disk, with three exceptions: the prompt's register state
  where the hard core limit is 0 and the crash handler ignores the limit; a
  crash of a prompter the helper does not start (pinentry-gnome3's
  gcr-prompter, whose limit is the session's; `future/0305`); and, if an
  operator turns on pcscd's or libccid's APDU tracing (off by default; the
  runbook forbids it), the system journal (the code security review's S14).

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Approval request | Scope, the act being acknowledged, the allowance id, a nonce | Daemon → local approver surface → factor | RAM only; never persisted | Life of the request; discarded at resolution or timeout |
| Approval response | Factor signature over the request, factor provenance | Factor → daemon | RAM; the decision lands in the audit chain | Signature discarded after verification; the audit row is permanent |
| Audit row | Factor class and provenance when engaged, scope, allowance consumed, recorded spend and outcome; `approved` on approved-then-lapsed denials only | Daemon → local audit chain | Local hash-chained store | Permanent, append-only |
| Factor enrollment (amended 2026-09-29) | A Mac factor's public key and its Secure-Enclave-wrapped key handle, the factor kind and policy | Enrollment → local disk → daemon | A local file, owner-only | Until re-enrollment or removal |
| Refusal notice (amended 2026-09-29 and 2026-12-27) | One line per reason, and per key for at most 16 keys that a grant covers: the latest refusal's time, reason, key fingerprint, timeout and a fixed gloss — registered strings only | Daemon → the sandbox that asked | Inside that sandbox only | Each line until a newer one takes its place; ends with the sandbox |

No approval artifact crosses a machine boundary in this ADR. The fleet-scoped
case is `future/0097`'s and its inventory is there.

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Factor private key | YubiKey PIV slot, or phone Secure Enclave, or (amended 2026-09-29) a Mac's Secure Enclave behind Touch ID | Hardware-held, non-extractable | No one; the device signs, the key never leaves |
| Mac factor key handle (amended 2026-09-29) | The enrollment file | A Secure-Enclave-wrapped handle, not the key | The same local user by design; each use still needs an enrolled finger at that Mac, and the handle is useless on any other |
| PIN | Human memory; entered on the token | Never transits the daemon | The human and the token's own verifier |
| Request nonce | Daemon RAM | Plaintext, ephemeral | The daemon process |
| Signature | Daemon RAM during verification | Plaintext, discarded after | The daemon process |

No new secret is stored. The factor keys are the ones `future/0063` already
contemplates and their custody story is unchanged: generation, transit, storage
and use all hardware-held.

## Approval surface

The four questions, answered as a component of the format. This block is the
heart of the ADR: the whole design exists to keep a runtime prompt from becoming
the hole the ceremony's diff screen was built to close.

- **What exactly does the approver see?** At the screenless tier, *nothing* —
  and the design is built on admitting that rather than dressing it up. The
  token reports presence, not comprehension. What bounds the decision is the
  allowance the phone rendered and signed in advance, on its own screen: the
  class of act, the principal it applies to, the budget, and the expiry. At the
  trusted-display tier the phone renders the act itself as a diff, in the same
  vocabulary ADR 0030 established for membership rows.
  *Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* A Mac's Touch ID sheet shows the daemon's text: which
  sandbox asked, the destination, the allowance being spent. It is context,
  deliberately not shaped like a diff, and a lying daemon can make it say
  anything; decision 3 is still the bound.
- **Can a compromised composer change what is signed without changing what the
  approver sees?** At the screenless tier, yes — trivially, and that is assumed.
  The mitigation is not detection but reachability: the artifact a screenless
  factor can sign has no encoding for widening (decision 3), so every
  substitution a compromised composer could make lands somewhere inside the
  envelope the phone already approved, or is a reducing operation whose worst
  case is over-revocation (decision 5). At the trusted-display tier the answer
  is ADR 0030's: the composer cannot alter the rendered diff without altering
  what is signed.
- **Is it a diff or an inventory?** At the trusted-display tier, a diff — the
  act, against the current position. At the screenless tier the question does
  not arise, because the token is not being shown a document; it is confirming
  that a human is present at a specific machine at a specific moment. Presenting
  a token approval as though it were a reviewed diff would be the actual error,
  and the UI must not.
- **Where does human-readable naming come from?** Approver-side, as everywhere
  else. The phone's petname map names principals when it renders an allowance.
  Nothing on the wire supplies a display name, so a composer cannot influence
  how the act is described.

The residual, stated rather than hidden: a human who touches a token when
prompted is confirming *that they were asked*, not *what they were asked*. A
prompt that lies about the act still gets a touch. Everything above is arranged
so that a lying prompt cannot convert that touch into authority the phone had
not already granted.

## Disclosure

**No user-visible change** at proposal. If built, the runtime-approval prompt,
the factor requirement, and the timeout-denies behaviour are all user-visible
and land in the changelog and the release notes; the pre-authorized-allowance
concept additionally needs operator documentation, because a recipe author has
to understand that an allowance is the thing that makes a runtime prompt
possible at all.

## Consequences

- **A denial stops being terminal, but only inside an envelope.** Recipes gain a
  new authoring concern: which acts should be human-acknowledgeable at runtime.
  Getting that wrong is now a design error rather than an outage.
- **The daemon still holds no authority it did not have.** A compromised proxd
  can lie about what it is asking, waste a human's touches, and deny — it cannot
  produce authority the phone did not pre-authorize.
- **The system remains narrower than nono's**, deliberately. Their supervisor can
  grant a path no profile mentioned; ours cannot. The comparison should say so
  as a trade rather than a gap.
- **A second signer class appears in the trust model.** Even bounded to
  consumption and reduction, accepting YubiKey PIV signatures means the verifier
  discriminates on provenance for a new class. `future/0063` records that
  `key_provenance` is appendable and verifier policy already discriminates on
  it, so the format cost is small — but it is not zero, and it should be
  sequenced with whatever other schema event is in flight rather than cut alone.
  *Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* The Mac's Touch ID factor is registered seat-local, by an
  enrollment file, so it adds no verifier policy over grant records: at touch
  alone and endpoint scope, a compromised daemon already holds the agent it
  guards. A phone-signed registration is a later, additive second source, for
  the fleet scope where the approving seat is not the enforcing one.
- **A new denial reason vocabulary.** "No approver answered" and "allowance
  exhausted" are distinguishable outcomes and both need typed reasons, which are
  append-only once shipped.
  *Amended 2026-09-29 (gortyn/phase-6 planning; its PRD's decision 9).* "Allowance exhausted" is the existing `budget_exhausted`;
  "no approver answered" is `approval_timeout`, joined by `approval_declined`,
  `approval_failed` and `approval_withdrawn` (decision 8).

## Alternatives considered

- **A local prompt with no hardware factor at all** (nono's `ApprovalBackend`
  shape). Cheapest, and the one most likely to be built by accident. Rejected
  because a prompt answered by a keystroke is authorizable by anything that can
  synthesize a keystroke, including the compromised daemon rendering the prompt.
  The hardware factor is what makes the human's presence unforgeable.
- **An effort-ordered tier ladder** (touch < PIN + touch < phone). Rejected per
  decision 2: it implies factor accumulation substitutes for a display, which is
  the exact claim `future/0063` refuses.
- **Runtime approval mints a short-lived grant.** Rejected per decision 4 — a
  second authority object with its own attenuation, audit, and revocation
  semantics, for no gain over spending a budget.
- **Screenless approval for widening, with a post-hoc phone confirmation.**
  Attractive because it fits the emergency case, and rejected because the window
  between the act and the confirmation is exactly when an attacker acts, and
  because un-doing an already-executed widening is not a real remedy.
- **No runtime approval; make recipes complete instead.** The status quo. It is
  coherent and it is what ships today. Rejected as an end state because the
  set of acts an agent legitimately needs is not knowable in advance, and the
  cost of that shows up as an operator experience nobody defends.

## Acceptance criterion

The merge gate is a recorded flagship, in the house pattern:

1. A recipe carrying a phone-signed runtime allowance with a finite budget.
2. An agent hitting the boundary that allowance covers; a prompt raised; a
   YubiKey touch; the operation proceeding; the budget decremented in the
   ledger. *(Amended 2026-09-29: a user-verified touch — Touch ID at the Mac in
   gortyn/phase-6 — in place of "a YubiKey touch".)*
3. The same boundary hit again after the budget is exhausted, denied with the
   typed exhausted reason, transcript captured.
4. A prompt raised and **not** answered, resolving to denied inside its bound,
   with the no-approver reason distinguishable from a policy denial.
5. A negative: an act *outside* every allowance raising no prompt at all and
   denying as it does today — the structural proof that runtime approval cannot
   create authority.
6. A tampered-prompt arm: a request whose act is altered after the allowance was
   issued, confirmed to land inside the phone-approved envelope or be refused —
   the decision-3 property proved rather than asserted.
7. Gates green on both lanes; audit-kind total accounted for; no new IPC oneof
   tags.

Evidence recorded as a `results/*.jsonl` file plus transcripts, per the phase
close discipline.

## References

- `future/0063` — the trusted-display gate this extends; its item 3 is this
  role, recorded there and formalized here.
- ADR 0029 — the grant plane, its budgets, and the enforcement posture.
- ADR 0030 — the approval-surface vocabulary and the phone's diff rendering.
- `future/0097` — fleet revocation, built on decisions 5 and 6.
- `future/0096` — the denial-legibility surface decision 8 depends on.
- `future/0095` — supervised URL opening, the first concrete act worth an
  allowance.
- `docs/plan-template.md` — the approval-surface doctrine this document applies.
