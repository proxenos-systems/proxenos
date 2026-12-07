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

Each item that adds **permanent mechanism** answers the Warrant questions
before its design gets field names, verification agents, a list of options
for the operator, or a review round. Permanent mechanism is anything the repo
cannot later remove without a migration or a broken promise: an audit kind, a
migration, a wire tag or field, an IPC error code or other append-only
discriminant, a key on a public listing, a daemon config key, an ADR or
invariant — and any repair or compatibility path for an old stored shape,
wherever it runs (daemon start, store open, first connection) and however
rarely it fires, "one-shot" included. Stopping what produces a bad state is an
ordinary fix; repairing the shapes it already stored is the permanent part.

A **released build** is the build a version close distributes on the platform
in question: the `proxd-artifact-<os>` bundle of the merge that bumps to V
([`docs/versioning.md`](versioning.md), "A version rev's close includes its
artifacts", what `tools/release/verify-close.sh` checks — the one
sha-identified bundle that counts), or, per that file's "Released bytes", a
tagged `release.yml` artifact or a fleet-wide install treated as V's release.
Any other sha-identified bundle, a source build, and a fleet roll to a sha pin
are not.

| Question | What a good answer looks like |
|---|---|
| Can a released build produce the state this fixes, and will anything still produce it once this fix lands? | From the record, not from today's holders. Yes: the release that produces it. No: the commit that creates the state and the one that ends it, with no release on that platform between them. Still produced by: another path on `main`, an older release still installed, or nothing (a dev seat on a stale checkout is updated, never repaired for). A state no release produces is "no" even on a live seat; one a release produces is "yes" even when every known holder is a dev seat. "Not a fix" for a new capability |
| Who needs what it adds? | The consumers, counted and named: released users or a goal a phase thesis ships (either counts while every install is still the operator's), or "none outside the dev seats" (no consumer, a dogfood tool, a need only the operator's own seats have). A dogfood tool counts once, however much it is used |
| What does it commit us to? | The class of permanent item (an audit kind, a migration, a startup repair path) and what must stay true for as long as it exists — not yet its name |
| What is the cheapest alternative? | A real option, not a strawman: an honest refusal plus a documented manual path, a value under a config key that already exists, or shelving as `future/NNNN` with the triggers that reopen it |

The cheapest alternative is the default when the first answer is "no" and
nothing will still produce the state, or when it is "not a fix" and the second
is "none outside the dev seats". A fix whose state a release produces is never
defaulted because of who holds that state today: before 1.0 every holder is a
dev seat. A plan that builds anyway puts that choice to the operator as
a question, with the cheapest alternative beside it, before any design
detail. When the plan's own analysis turns up a Warrant answer ("fires about
twice ever; no released build produces it"), it goes into the Warrant line and the
recommendation is rewritten to follow it, never left standing above it as a
footnote.

**A check on what third parties publish about their packages answers three
more lines, though the repo could remove it later.** A dependency's metadata,
its packaging, its licence and notice files, and what an upstream tool reports
about them vary without limit and change on someone else's schedule, so a
check over them does not converge the way a check on our own code does. Before
any design:

- **Worst case if we take it as published:** what happens, who notices, and
  how long the fix takes once someone reports it.
- **What a comparable project does:** one named project of similar shape, read
  from its repository, with its mechanism's size.
- **What it costs to keep:** how often it would have failed a PR over the last
  60 days of real changes, and who must act when it does.

Gate only a deal breaker: an outcome that a day or two cannot cure once it is
reported, such as an unacceptable licence in what we ship. For anything else
the default is to take it as published, print a report that blocks nobody, and
fix on report. A plan that builds a gate anyway puts that choice to the
operator with the no-gate option beside it.

This rule never lowers a security or privacy matter: those keep their own
severity, and their fix takes priority. How our code handles untrusted input
at run time (a peer's message, a relay's frame, a service's response) is our
own code and is outside this rule, as is every check on our own code and
formats.

**Why:** the third-party licence checker (#833) grew to 986 lines, 65
hand-kept entries and five review rounds on the PR before anyone asked. The
closest comparable project does the job in about 150 lines, and cargo-deny
already gated unacceptable licences for the Rust crates of the main workspace
and `ee/`.

A prescription in a kickoff or a `future/NNNN` note is a hypothesis, not a
warrant. Any kickoff that prescribes an item, inside a session plan or not,
carries that item's Warrant line with the evidence behind its answers (the
commits and releases, or the named consumers). The session handed one
re-checks that evidence against git and the release record, or answers the
questions itself, before designing.

A phase answers in one line per goal its thesis names, not per numbered item:
every audit kind, tag, field, key or migration that implements one of those
goals shares its line. Only mechanism that serves none of them is answered in
full (a repair path for an old stored shape, a key added for one tool). A cheapest alternative that
loses on an item answered in full is also an entry under Alternatives
considered, which makes the full case; a one-line thesis answer needs none. A
plan reviewed before this block reached `main` (#548) answers it at its next
revision, and an item whose answer now lands on the default goes back to the
operator.

**Why:** twice a design was worked out in detail before anyone asked whether
it should exist. A six-field `/v1/models` extension went through three
verification agents and an adversarial pass before the warrant question
shelved it: one dogfood consumer, against a listing key that freezes on its
first external read (`future/0115`). An audited one-shot repair of the
placeholder Windows owner went through two review rounds and a built,
mutation-tested commit before anyone asked whether a released build could
produce that state. None could (`future/0132`), so it was dropped for the
honest refusal. The same question kept the line-ending heal in that PR (#541):
every Windows close bundle from 0.25.0 through 0.29.0 stamped CRLF checksums.

**Warrant:** _item → released build produces it? (yes: which / no: the two commits, no release on that platform between / not a fix; still produced by?) · who needs it · the commitment · the cheapest alternative, chosen or why it loses; or "no permanent mechanism"_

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
   pinned. A splice is cited by its panoptest run id (the `testing` skill,
   "Discrimination proofs"), never by prose, and the record carries each cited
   run's verdict (`evidence.mjs verdicts`, `tools/evidence/README.md` "Cited
   runs' verdicts"; operator-approved wording, 2026-11-03).
   A close that cites only CI's own verdict needs none: the merge commit is
   the pin.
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

**Only the record and the proofs it cites enter the repository; a raw capture
that is sensitive, or a screenshot or recording, does not.** The record and
its registry line, the cited runs' `verdicts.jsonl` and the splice patches are
committed. A new capture of a sensitive operational surface (an app store or
developer console, a live fleet host or certificate, a billing or account
screen), and any new screenshot or screen recording, is archived privately and
named in the record by its digest (`derivation.raw_archive`); CI's `evidence.mjs
touched` refuses an added or changed screenshot or recording under
`docs/prds/<track>/results/transcripts/` unless a ruling keeps it by name
(`Capture-kept:`). The plan's Evidence line names each such capture and where
it is archived. Tiers, pointer grammar and the hash helper:
`tools/evidence/README.md` "Evidence tiers".

**A measurement that corrects a stated fact closes with a sweep, not a list.**
When a measurement or experiment corrects a mechanism, a timeout, a lifetime or
a bound, the item's close text (or, outside a milestone, the correcting
commit's body or record) attaches a `scripts/prose-grep.sh` sweep for each of
the mechanism's terms across `crates/`, and `docs/` too where the fact is
documented: `scripts/prose-grep.sh '<term>' crates/ docs/`, one run per term,
using the bare words and the identifiers rather than a remembered sentence.
Record the commands and **classify every hit**: true as written, corrected
here, or wrong and filed (an owed item during a phase, else `future/NNNN`;
§Deferrals). The plan commits to that sweep. It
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

**A later change under a record re-verifies its pins or says why not.** CI's
`docs-tracker` job runs `node tools/evidence/evidence.mjs touched <base>` on
every PR and queue entry: a diff that edits or deletes a test a registered
record's close texts cite fails until a commit in the range re-verifies each
flagged pin, at or after the last commit that changes it: `splice <run id> at <sha>` (re-proved to discriminate), `mechanical:
<why the assertions are unchanged>`, or an operator ruling (the only form that
may cover a whole record; a CI run is refused — CI passes a weakened pin). The PR template's "Evidence touched"
block lists each record the tool names, with re-run green at the head,
re-collected, or not affected and why. "Not affected" with a reason stands
only where `touched` flags nothing for that record; a flagged pin of a
clause-1 or clause-3 record (hardware, a live fleet, a splice, a cfg-out tier)
needs a re-run or an operator ruling before merge. A claim made only in prose
is the review's question (`docs/build/review-process.md`).

**A tool that shells out to git or another configurable program states its
inputs at plan time.** The plan answers four things, in this order:

1. **The construction first.** The tool builds the program's environment from
   an allow-list, never a deny-list: a deny-list lets the inputs surface one
   review round at a time.
2. **The documented inputs.** Read them from the program's own documentation,
   never from memory. Each one is isolated by step 1, pinned by a flag, or
   named as a residual in step 3.
3. **The accepted residuals**, each named.
4. **One test under a hostile setup.**

For git (checked against git 2.54's git(1), git-config(1) and
gitattributes(5), and git-init(1)'s "TEMPLATE DIRECTORY" section, which
git-clone(1)'s `--template` points to):

- no inherited `GIT_*` variable;
- `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`;
- `HOME` and `XDG_CONFIG_HOME` pointing at an empty directory the tool makes,
  since gitattributes(5) reads `$XDG_CONFIG_HOME/git/attributes`, else
  `$HOME/.config/git/attributes`;
- `--template=<the empty directory the tool makes>` on an `init` or a
  `clone`, since only the template directory's files are copied;
- the repository named explicitly (`git -C <repo>`), or
  `GIT_CEILING_DIRECTORIES` set for a directory that is not one, since with no
  `GIT_DIR` git finds a repository by walking up from the working directory;
- `PATH` set by the tool, since git runs the helpers and drivers it finds there;
- then the documented inputs still left, such as `diff.*`, `merge.*`,
  `filter.*`, `core.fsmonitor` and `core.hooksPath` in the repository's own
  config, its attributes files and `url.*.insteadOf`, each pinned by a flag or
  named as a residual.

The system attributes file (`$(prefix)/etc/gitattributes`) has no documented
switch, so it is an accepted residual; git also honours an undocumented
`GIT_ATTR_NOSYSTEM`, which a tool may set, and the file stays a named residual.

**Evidence:** _item → clause, per record; or "none — the gate expresses every claim"; each raw capture kept out of the repository and where it is archived; for a tool that shells out to a configurable program, its four answers above_

### Deferrals — where a gap found during the work goes

Not a required line; the rule for every gap the work turns up but does not
close. Pick the first bucket that fits:

1. **Fix it now** when it is a one-commit fix, or a small minor at the review
   cap: filing costs more than fixing.
2. **A residual line** in the record or close text when it is a limit accepted
   by design: no ticket.
3. **The release checklist** when it gates a release: a future hoisted into
   the release-readiness PRD's Appendix B (BETA-6, REL-9), never a plain
   deferral.
4. **An owed item** when the work is a phase (its reviews, builders, fix
   rounds) and the gap is concrete, a later change must act on it, and fixing
   it now costs too much at this stage:
   `docs/prds/<track>/owed/<phase>/NN-<slug>.md`, grammar in
   [`tools/tracker/README.md`](../tools/tracker/README.md). Review-fix rule A
   (a second-opinion pass's minor after a clean review) and rule B (an
   optimization proposed inside a fix) make this the expected path, not a
   failure. The phase's close triage gives each one a fate before the capstone
   collects: Fixed, Follow-up (one named PR, due before the next close),
   Accepted, or Promoted to a future.
5. **A future** (`docs/future/NNNN`) for a gap found outside a phase, or an
   owed item the close triage promotes. Every future on `main` is also a
   GitHub issue.

**Why:** between 2026-10-12 and 10-16, 43 futures were filed, against 3–14 a
week in August and September. Of the 42 the coordinator could read, about 16
could have been fixed in their phase or one follow-up PR, 4 were release
gates, and 3 were limits accepted by design; each was a public issue before
anyone triaged it.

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
Each kickoff carries the Warrant lines of the items it prescribes (§Warrant).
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
  push → every lane green → collect → commit the record → push. The one
  exception is the docs-only form (`tools/evidence/README.md`,
  "The docs-only form"): when every commit since the accepted head touches
  only `docs/` and `changelog.d/` and none is a merge, a record built at the
  last of them is pushed with it. The local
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

- [ ] The Warrant line answers the Warrant questions for each item that adds
      permanent mechanism, or says "no permanent mechanism." An item on the
      default that builds anyway was put to the operator as a question, beside
      the cheapest alternative, before any design detail; no field name, option
      list, verification pass or review round on an item's design predates its
      Warrant answer (a plan reviewed before #548 merged: answered at its next
      revision). Every kickoff carries its items' Warrant lines with their
      evidence.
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
      expresses is transcription. Each raw capture kept out of the repository
      is named with where it is archived. Any item whose measurement may correct a
      stated fact commits to the classified sweep, not to a list of comments
      named in advance. A tool that shells out to git or another
      configurable program answers the four input questions, construction
      first.
- [ ] If the work spans more than one session: the session plan names the
      session that opens the draft PR (the first one that pushes) and places
      every evidence collection after a CI-green push.
- [ ] Every background loop the plan starts has a stated end (a deadline or a
      stop command) and a close step that confirms it stopped.
