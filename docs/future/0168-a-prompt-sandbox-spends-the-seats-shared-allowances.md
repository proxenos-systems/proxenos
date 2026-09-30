# future/0168 — A `prompt` sandbox spends the seat's shared allowances

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. From gortyn/phase-6, a human-in-loop allowance
> is spendable by EVERY sandbox on the seat holding a `prompt`-valued
> agent-brokering capability, whether recipe-issued or supplied at raw
> create (Q05), for any key an allowance covers: the grant plane's
> requester for a local sandbox is the seat (`Requester::SelfSeat`), so a
> record cannot name a sandbox or a recipe. Each ask spends, answered or
> not, so a compromised `prompt` sandbox can drain an allowance its
> neighbours rely on. The phase's per-sandbox backoff slows that drain from
> ~120 uses an hour to 10 in the first hour and about 7 an hour after,
> when each unanswered sheet lasts the full 30 s timeout. Faster exits
> follow the same backoff schedule (see below); it does not isolate one
> sandbox's allowance from another's. Raised at the gortyn/phase-6 design
> review (2026-09-29, H2) under
> a lens the operator raised: Proxenos may be used to run hostile payloads or
> to test more capable models, and such a sandbox should be able to ask with
> its own key and allowance without touching the operator's daily ones.
> **Trigger:** the first recipe for a model under evaluation (or any sandbox
> the operator does not trust with the whole allowance) that needs to ask
> for approval; or ADR 0031's durable-principal work.
> **Related:** `docs/prds/gortyn/phase-6-touch-approval.md` (decision 5's H2
> amendment, §Deferred), [ADR 0031](../decisions/0031-agent-durable-principal.md),
> [ADR 0034](../decisions/0034-runtime-human-approval.md), `future/0166` (the
> same seat-granular limit, seen from a target).

## Why the phase stops at a backoff

The drain is a denial of service against the allowance, plus prompts: it
is not an authority breach. Every signature authorized by an allowance at
`on` still needs the operator's touch, and only inside what the phone signed.
The isolation it lacks is a feature, and the phase's review kept it out of
scope.

The current streak counts asks that held the sheet permit and ended without
an approval (Q10), including pre-readiness faults, exhaustion and ledger
errors, for finite and unlimited allowances. A request reclassified to a
standing allow under the permit neither advances nor resets the streak
(R2-Q04). Queued exits do not count; `audit` bypasses the line and backoff.
At the 30 s default, immediate
non-approvals permit 11 acquisitions in the first hour and 7.5 an hour at
the cap; pre-readiness failures show no sheet and spend nothing. The
full-timeout figures above describe that workload, not all outcomes or the
rate of audit rows (`future/0169`).

## The shapes it could take

- **Per-sandbox quotas, raised at the Mac — the preferred target** (the
  operator's direction at the gortyn/phase-6 Codex round, 2026-09-29). The
  expected setup is an unlimited allowance for the seat, with lower limits
  for some sandboxes: a few commit signatures, a few runs of a forced
  command on a test machine. The phone signs the CEILING once per renewal;
  the owner gives a sandbox a quota at launch or later, and when it runs out
  the app asks, one touch raises it, and the phone is not involved.
  - It is attenuation, so it needs no ceremony: a quota only narrows what
    the phone signed, and a touch still never approves a key, destination
    or user no record anticipated (ADR 0034 decision 3).
  - A NEW capability tag, for the reason below, designed across doors from
    the start (keyed by the approval's operation kind, which gortyn/phase-6
    puts in the helper's challenge), not one tag per door.
  - Per sandbox and in memory, like the phase's line and backoff: it ends
    with the sandbox, so a relaunch starts from the recipe's quota.
  - Until it exists, raising or renewing a cap is a phone ceremony (a
    reissue).
- **A recipe-declared scope on tag 28.** The recipe names which keys (or
  which allowances) its sandboxes may ask with; the identities answer and
  the approval entry both honour it. Open: whether it scopes standing keys
  too, and how it names an allowance whose id changes at each reissue.
  - **It needs a NEW capability tag, not a field.** gortyn/phase-6 creates
    tag 28's own message, and a restricting field appended to it later
    would be ignored by a rolled-back `0.29.0` daemon, which would then let
    the sandbox ask with any key — fail-open. A new tag is refused by an old
    daemon instead (the tag-6 precedent in `invariants.md` §Capabilities).
- **A finer principal in the grant record** (ADR 0031): records that name
  a recipe or an agent, not only a seat, so an allowance is minted for one
  principal. The durable answer, and the larger one.
- **A decline demotes the sandbox** (considered at the review): after the
  operator declines, the sandbox asks no more for its life. Cheap, and it
  stops a present operator being prompted again, but it does nothing when
  nobody is there (the fastest drain), and a mis-tapped Cancel locks the
  sandbox out. A complement, not a fix.
