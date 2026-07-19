# Plan template

Skeleton for the plan that precedes any new milestone or non-trivial change
(CLAUDE.md "Workflow conventions": propose a plan first, wait for explicit
greenlight). Copy the four sections below and keep their order. The three
sub-blocks marked **required** are hard requirements, not prompts — a plan
that skips one that applies is incomplete and goes back for revision.

## Decision

What we're doing and why, in committed terms: scope, the normative specs
touched, dep additions, and the calls worth vetoing. Write what the plan
*commits to*, not what it leans toward.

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

### Disclosure — **required** line for every plan

Any change to user-visible behavior, defaults, or semantics states where it
is disclosed — changelog entry, advisory, or release note. If nothing
user-visible changes, say so explicitly.

**Disclosure:** _changelog / advisory / release note — and where; or "no user-visible change"_

## Alternatives considered

The options that lost and the reason each lost, stated concretely enough that
a reader could re-open one if the deciding fact changes.

## Risks

What can go wrong, how we'd notice, and what bounds the damage. Include the
rollback/recovery story for anything hard to reverse.

## First milestones

The first few milestones with the acceptance criteria you'll verify against —
each one checkable, none of them "the rest of the work."

## Before submitting — hard-requirement check

- [ ] Every data stream the change touches is a row in the data inventory,
      and every row states a retention duration.
- [ ] If key material or credential custody is in scope: the custody table
      covers every step — where the material lives, in what form, and who
      can reach it.
- [ ] The Disclosure line is filled in: where the behavior/default/semantics
      change is disclosed, or an explicit "no user-visible change."
