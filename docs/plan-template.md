# Plan template

Skeleton for the plan that precedes any new milestone or non-trivial change
(CLAUDE.md "Workflow conventions": propose a plan first, wait for explicit
greenlight). Copy the four sections below and keep their order. The seven
sub-blocks marked **required** (six under Decision, the session plan under
First milestones) are hard requirements, not prompts — a plan that skips one
that applies is incomplete and goes back for revision.

## Decision

What we're doing and why, in committed terms: scope, the normative specs
touched, dep additions, and the calls worth vetoing. Write what the plan
*commits to*, not what it leans toward. Fill the Warrant line below first:
until it is answered, the scope names no kind, tag, field or key.

### Warrant — **required** line for every plan

Every item that adds **permanent mechanism** answers four questions before its
design gets field names, verification agents, a list of options for the
operator, or a review round. Permanent mechanism is anything the repo cannot
later remove without a migration or a broken promise: an audit kind, a
migration, a wire tag or field, an IPC error code or other append-only
discriminant, a key on a public listing, a daemon config key, an ADR or
invariant — and any repair or compatibility path for an old stored shape,
wherever it runs (daemon start, store open, first connection) and however
rarely it fires, "one-shot" included.

| Question | What a good answer looks like |
|---|---|
| Can a released build produce the state this fixes, and does anything still produce it? | Answered from the record, not from today's holders: the commit that creates or ends the state, against the released builds. A state no release produces is "no release" even on a live seat; one a release produces is "released" even when every known holder is a dev seat. "Not a fix" for a new capability |
| Who needs what it adds? | The consumers, counted and named. A dogfood tool counts once, however much it is used, and does not stand in for released users |
| What does it commit us to? | The permanent item by name, and what must stay true for as long as it exists |
| What is the cheapest alternative? | A real option, not a strawman: an honest refusal plus a documented manual path, a line in a config that already exists, or shelving as `future/NNNN` with the triggers that reopen it |

The cheapest alternative is the default when no released build can produce
the state and nothing still produces it, or when the only consumer is a
dogfood tool. A plan that builds anyway puts that choice to the operator as a
question, with the cheapest alternative beside it, before any design detail.
When the plan's own analysis turns up a Warrant answer ("fires about twice
ever, pre-release only"), it goes into the Warrant line and the recommendation
is rewritten to follow it, never left standing above it as a footnote.

A prescription in a kickoff or a `future/NNNN` note is a hypothesis, not a
warrant. A kickoff that prescribes a design carries its Warrant line and the
evidence for the first answer (the commit, the release, the note's Trigger);
the session re-checks that evidence before designing, and a session handed a
design without one answers the questions first.

Items that serve one requirement share one answer. A phase whose thesis
already names the released users it serves answers in one line per
requirement, and in full only for mechanism the thesis does not cover (a
repair path, a migration, a key added for one tool). A cheapest alternative
that loses is also an entry under Alternatives considered, which makes the
full case.

**Why:** twice a design was worked out in detail before anyone asked whether
it should exist. On 2026-09-15 three verification agents and an adversarial
pass narrowed a six-field `/v1/models` extension to two keys and four
questions for the operator; the warrant question then shelved it
(`future/0115`): about 100 lines of Rust, but a key on the OpenAI-shaped
listing that freezes on its first external read, for one dogfood consumer. On
2026-10-07 the lesson was on record and was not applied. The kickoff for #541
prescribed an audited one-shot rewrite of the placeholder `"0"` owner identity
that Windows stores created before `0abb56ee` (2026-08-19) hold. Planning went
straight to which audit kind, and two review rounds, a kind rename and a
built, mutation-tested commit followed before anyone asked who could be in
that state. No released build could produce it: the first Windows bundle came
three days after `0abb56ee`, and `future/0132`'s own Trigger line tied the
state to a seat upgraded from an older build. The commit was dropped, and 0132
closed on its first remedy, the honest refusal. The same question kept the
PR's line-ending heal: every Windows bundle from the first through the
released 0.29.0 stamped its stores' migration checksums over CRLF SQL, and
without the heal those stores would refuse to open after the fix.

**Warrant:** _item → can a released build produce the state (yes / no: the commit, the first release after it; still produced?) or who needs it (counted) · the permanent commitment · the cheapest alternative, chosen or with the one-clause reason it loses; or "no permanent mechanism"_

### Data inventory — **required** whenever the change collects, stores, or transmits data

One row per data stream. Every column is mandatory — a row without a
retention duration is an incomplete row.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
|  |  |  |  |  |

### Custody table — **required** whenever key material or credential custody is in scope

Where the material lives at every step, in what form, and who can reach it —
every step, including transient ones (generation, transit, backup, recovery).

| Step | Where it lives | Form (plaintext / encrypted / hardware-held / split) | Who can reach it |
|---|---|---|---|
|  |  |  |  |

### Approval surface — **required** whenever the change adds or alters a signed format, or changes what a human authorizes

A signature is only worth what the signer could see. Review the **human
approval surface as a component of the format**, not as downstream UI — because
the composer that assembles what gets signed is untrusted by design (Principle
17: the app is an ordinary IPC client with no authority), and the approving
human is the only control that a compromised composer cannot route around.

Answer all four, concretely:

| Question | What a good answer looks like |
|---|---|
| What exactly does the approver see? | Field by field, in the form it renders — not "the payload" |
| Can a compromised composer change what is signed **without** changing what the approver sees? | If yes, the format is wrong, not the UI |
| Is it a **diff** or an inventory? | An approver reviews changes; a list of N current items is unreviewable and misstates what is being decided |
| Where does human-readable naming come from? | Approver-side (petnames held on the signing device) beats a label field on the wire — free text in a distributed signed artifact is a display-trust problem you own forever |

**Why:** gortyn/1.1 froze a grant format in which the class was renderable but
the *binding* — the field naming what is actually authorized — was opaque
bytes. The approver would have seen "an ssh-admission grant for seat X,
expiring in 90 days," and a swapped binding would have rendered identically.
The verifier had been reviewed end to end; the approval surface had not, and it
surfaced only because a threat model ran before the format froze.

### Disclosure — **required** line for every plan

Any change to user-visible behavior, defaults, or semantics states where it
is disclosed — changelog entry, advisory, or release note. If nothing
user-visible changes, say so explicitly.

**Disclosure:** _changelog / advisory / release note — and where; or "no user-visible change"_

### Evidence — **required** line for every plan

Which work items will carry an evidence record, and under which clause below —
or, explicitly, that none will. An item carries a record when **at least one**
holds:

1. **The claim is one CI cannot make** — real hardware, cross-machine, a live
   fleet, a tier that cfg-outs on the runners.
2. **It produces numbers a later decision is DERIVED from** — a bracket, a cap,
   a budget. A number merely checked against an existing bound is a test
   assertion, not evidence.
3. **Its close cites proofs CI does not re-run** — discriminating splices, a
   locally-run tier, a cross-target check — so the head they ran on must be
   pinned. A close that cites only CI's own verdict needs none: the merge
   commit is the pin.
4. **It leaves no code** — a ceremony, an epoch cut, a grant install — so the
   record is the only artifact.

It does **not** carry one when the gate already expresses the claim: an
ordinary fix, a refactor, a feature whose pins run in CI. There the record is
transcription, not evidence.

The rule governs WHETHER a claim is recorded, not its format. v1.0 recorded its
clause-1 runs as as-built prose in the PRD (v1.0/phase-12's "recorded run" on
Mjolnir); byzantion carried jsonl from 1.1, under `spikes/iroh-mesh/results/`
until 8.5 moved them beside the PRDs. From gortyn/4.3a the form is
`docs/prds/<track>/results/M<phase>.<milestone>.jsonl` in the referenced
schema — grammar, registry and collect procedure in
[`tools/evidence/README.md`](../tools/evidence/README.md), checked on every
push by CI's `docs-tracker` job. *When* to collect is the session plan's second
rule, below.

**A measurement that corrects a stated fact closes with a sweep, not a list.**
When a measurement or experiment corrects a mechanism, a timeout, a lifetime or
a bound, the item's close text (or, outside a milestone, the correcting
commit's body or record) attaches a `scripts/prose-grep.sh` sweep for each of
the mechanism's terms across `crates/`, and `docs/` too where the fact is
documented: `scripts/prose-grep.sh '<term>' crates/ docs/`, one run per term,
using the bare words and the identifiers rather than a remembered sentence.
Record the commands and **classify every hit**: true as written, corrected
here, or wrong and filed as `future/NNNN`. The plan commits to that sweep. It
does not name the comments to fix in advance: such a list is a guess about
where the claim lives, and the sweep measures it.

**Why:** gortyn/4.1 scoped P4-8's correction in advance to "whichever of the
tree's two comments (`inference.rs`, `ssh.rs`)" the measurement showed wrong.
The measurement (`ab112c25`, 2026-09-17) proved that iroh's 5 s keep-alive
keeps the 30 s QUIC idle timeout from firing on a reachable peer, and one
paragraph was corrected. Other claims of the same fact were never examined. One
of them, the `serve_remote` doc comment ("an idle survivor dies to the
untouched QUIC idle timeout"), sat in the same file, about 450 lines below the
rewritten paragraph. The mesh dials a connection per inference request and
never closes it on the strength of that claim, so every connection stayed up,
and the leak ran for months. `grep -n idle` on that one file would have shown
the claim, and the sweep tool had been in the tree since 2026-08-20.

**Evidence:** _item → clause, per record; or "none — the gate expresses every claim"_

## Alternatives considered

The options that lost and the reason each lost, stated concretely enough that
a reader could re-open one if the deciding fact changes.

## Risks

What can go wrong, how we'd notice, and what bounds the damage. Include the
rollback/recovery story for anything hard to reverse.

## First milestones

The first few milestones with the acceptance criteria you'll verify against —
each one checkable, none of them "the rest of the work."

### Session plan — **required** whenever the work spans more than one session (~4 commits)

A table of session → commits → why the cut is there, each cut ending with a
kickoff written from the OLD session (`.claude/kickoff-<phase>-<session>.md`).
Two rules that are not optional, because CI is the only instrument for a
whole class of defects:

- **The first session that pushes opens the PR as a DRAFT.** CI's
  `pull_request` trigger is the only thing that runs the Windows lane, and a
  `cfg`-gated item referenced from a shared file (`control_host.rs`,
  `codec.rs`, a `mod.rs`) compiles on macOS AND Linux (both `unix`) and fails
  only there. A draft costs nothing (the Claude review runs only when a
  maintainer asks for it) and puts every lane on every push. gortyn/3.3 held the draft back for three sessions
  and paid two fix + re-collection rounds (~15 min each) for a break the first
  push would have shown in five.
- **An evidence record is collected only on a tree CI has already accepted.**
  A record pins a head; a fix after the collection moves the head and the rule
  "never cite an older head" re-collects every leg on every host. Order:
  push → every lane green → collect → commit the record → push. The local
  cross-target check (`scripts/gate.sh win`) narrows the window but the
  accepted tree is the lanes' verdict, not a local one.
- **Every background loop a session starts has an end.** A sampler, poller,
  watcher or tunnel takes a deadline (`--until`, a maximum duration, a count)
  or has a named stop command, and the session's close step confirms it is
  gone. The loop's shell exits with the session; the loop does not. The
  hermes-daily S4 sampler ran 37 hours past its session (2026-10-04) and wrote
  589,613 permanent audit rows, 47% of mac-dev's chain, which every later
  proxd start re-hashes. `.claude/hooks/orphan-process-report.py` names a
  survivor to the next session at SessionStart; it reports, it never stops one.

## Before submitting — hard-requirement check

- [ ] The Warrant line is filled in for each item that adds permanent
      mechanism (whether a released build can produce the state and whether
      anything still does, or who needs the addition; the commitment; the
      cheapest alternative, chosen or with why it loses), or it says "no
      permanent mechanism." No verification pass or review round on an item's
      design predates its Warrant answer, and an item built against the
      default was put to the operator as a question.
- [ ] Every data stream the change touches is a row in the data inventory,
      and every row states a retention duration.
- [ ] If key material or credential custody is in scope: the custody table
      covers every step — where the material lives, in what form, and who
      can reach it.
- [ ] If a signed format or a human authorization changes: the approval-surface
      block answers all four questions, and in particular states whether a
      compromised composer could alter what is signed without altering what the
      approver sees.
- [ ] The Disclosure line is filled in: where the behavior/default/semantics
      change is disclosed, or an explicit "no user-visible change."
- [ ] The Evidence line is filled in: each record names the clause that earns
      it, or an explicit "none" — a record for a claim the gate already
      expresses is transcription. Any item whose measurement may correct a
      stated fact commits to the classified sweep, not to a list of comments
      named in advance.
- [ ] If the work spans more than one session: the session plan names the
      session that opens the draft PR (the first one that pushes) and places
      every evidence collection after a CI-green push.
- [ ] Every background loop the plan starts has a stated end (a deadline or a
      stop command) and a close step that confirms it stopped.
