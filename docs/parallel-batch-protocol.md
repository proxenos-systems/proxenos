# The parallel-batch protocol — fan out to author, integrate to merge

How a large, pre-verified body of work is executed by several agents at once and
still reaches `main` as **one** reviewed merge. Written from the run that proved
it out: the repo-wide correctness hardening batch (2026-08-19, `0.24.1`) —
46 findings, seven parallel groups, eight PRs, one merge.

This is a companion to [`plan-template.md`](plan-template.md), which governs the
*plan*; this governs the *execution* when the plan is big enough to parallelise.

## When it applies

All four should hold. If they do not, the house default wins: **one branch,
sequential reviewed commits, one PR.**

1. **The work is already enumerated and verified.** A shared evidence base
   exists — every item with quoted current source — so no agent has to re-derive
   anything, and two agents cannot reach different conclusions about the same
   line.
2. **It decomposes into groups whose file sets barely overlap.** This is the
   load-bearing precondition; see "Grouping" below.
3. **There are ≥3 genuinely independent workstreams.** Below that the
   coordination cost exceeds the parallelism.
4. **Nothing in the batch has to ship early.** If a subset must unblock
   something, that subset is its own PR to `main` and leaves this protocol.

**A fan-out is not a stack.** A fan-out is parallel independents converging on
one integration point: `main` moves once, for a tree reviewed as a whole.

Stacked PRs are a *sequential dependency chain*, allowed only for a real
dependency, with the number of layers set in the plan. In a stack headed for
`main`, the maintainer approves a layer once it points at `main` and its CI has
passed on that base (take `main` into it and push); an upper layer is never
merged while its base is another branch. A plan that says "no stacked PRs" for
its own sessions still holds.

## The shape

1. **Plan centrally; write the evidence base.** One session produces the plan and
   a findings file with quoted source per item, fix sketch, and the test that
   would pin it. Forks are told: *do not re-derive this, and do not trust a PRD's
   line numbers over it.*
2. **Group by blast radius and order by it.** The critical alone first, then the
   highs, then the rest (see "Grouping").
3. **Fork. Each group commits, pushes, and opens its own PR off `main`.**
   **Nothing merges.** Each fork works in its own worktree.
4. **The driver reviews each PR** as it lands, and relays findings back to the
   fork that owns them.
5. **Integrate.** Retarget each PR onto ONE integration branch and merge them
   one at a time, in the same blast-radius order, **each gated on a full CI run
   of the tree that merge produced**.
6. **One consistency pass over the whole**, then one merge to `main`.

Retargeting rather than cherry-picking keeps each PR a real merged PR with its
review record and inline comments intact.

## Grouping

Group by **file set**, not by theme, and prove it before starting:

```sh
# read-only; writes nothing. Run over every pair.
git merge-tree $(git merge-base A B) A B >/dev/null && echo "A×B clean"
```

The 2026-08-19 run measured all 28 pairs of eight branches: **zero textual
conflicts**, and every subsequent merge came out `MERGEABLE/CLEAN`. Files touched
by several groups (here `CLAUDE.md` by five, `invariants.md` by five) are fine
**iff** the hunks are disjoint — which is a property of grouping by file set.

Order by blast radius so the largest, most structural change lands while the
tree is otherwise still `main`, and everything after it integrates against a
known-good base.

## Why integrate rather than merge each PR into `main`

Piecemeal merging is simpler and would have shipped every one of these:

- **A claim that spans two PRs' subject matter and is false.** An `invariants.md`
  bullet said the grant plane would *inherit* the mesh install gate's emission
  bound. The two gates are in different crates sharing no code. Neither the PR
  that wrote the sentence nor the PR that owns the other crate could see it.
- **A doc/code mirror gap.** One group strengthened an invariant to say
  cgroup-scoping is *not on its own sufficient*, while `CLAUDE.md`'s one-line
  headline still asserted the bare proposition it corrects. A mirror audit across
  all seven found it was the only gap — an audit that only exists once the seven
  are in one place.
- **An overstated acceptance.** A milestone's acceptance had three clauses; two
  were proven and one was never executed. Visible only when the close text and
  the milestone body are read together.
- **A flaky test, correctly identified as flaky.** A merge went red on a tree
  whose diff could not reach the failing subsystem. Because the tree was known,
  the disagreement was resolvable: re-running the *identical commit* gave
  `TRY 1 FAIL / TRY 2 PASS`. Merged piecemeal, that red would have been noise
  against a moving `main`.

The general principle: **an integration branch makes the tree a controlled
variable.** A failure on it is attributable, which is what makes both real
regressions and flakes diagnosable.

## A long-lived integration branch takes main weekly

An integration branch that lives for weeks (`release-readiness/beta-2`, PR
#759) merges main into itself at least once a week, and sooner when main
merges a change to build, release or lockfile inputs. It takes main by merge
commit, never by rebase (the release-readiness PRD's integration rule). No
workflow reminds anyone of the cadence.

## Mechanics that are easy to get wrong

Every one of these was hit or nearly hit on the first run.

- **Retargeting a PR does not re-run CI.** `on: pull_request:` with no `types:`
  defaults to `[opened, synchronize, reopened]`; changing the base fires
  `edited`, which is not in that list. The checks you see after a retarget are
  the run against the *old* base. The real gate is the integration PR's own CI
  after each merge — which is strictly stronger, because it tests the cumulative
  tree on every lane.
- **Pin the CI wait to a sha.** Immediately after a merge the integration PR's
  head has moved but its `statusCheckRollup` can still be the previous head's:
  all green, entirely stale. Wait for `headRefOid` to equal the expected sha
  *before* believing any rollup. This is the same shape as the rsync/mtime trap.
- **A cancelled run is not a failure.** CI here uses per-ref concurrency with
  `cancel-in-progress: true`, so pushing anything while a waiter is watching that
  ref cancels the run it is watching. Treat `CANCELLED` as "re-measure", not as
  red — and do not push during a wait.
- **Make the driver resumable from observable state**, and never hot-patch it.
  A merge driver that skips already-merged PRs costs nothing to restart. Editing
  a shell script while bash is executing it corrupts its parse mid-run (bash
  reads by byte offset), and the resulting syntax error points at a line that is
  valid on disk.
- **`--locked` is what catches lockfile staleness, and CI may not use it.** Here
  CI passes `--locked` only when installing `cargo-deny`, never for the workspace
  build, so a stale lock is invisible to a green run. `cargo metadata --locked`
  at the root **and** in `ee/` is the check. (On this run the predicted staleness
  did not materialise — the hunks were disjoint and git's union was correct — but
  only the explicit check established that.)
- **Serialize heavy work on shared boxes** with `tools/fleet/fleet-lock.sh`.
  Parallel agents mean parallel gates; two on one devbox contend badly, and a
  mutation sweep beside them took odin to load 109.

## Commit granularity inside a fork

"One commit per logical unit" does not mean one commit per finding. The
gortyn/4.6 minors batch (2026-09-23) made one commit per finding: 109 commits
for 96 minor findings, which cost a 4,100-line message review before the merge
and 30-odd dangling-sha repairs once forks rewrote their history. The same
evidence fits in roughly a quarter of the commits:

- **Its own commit:** a major, any production behaviour change, anything an
  operator ruling shaped, and any normative or invariant change — the units
  you would revert or bisect to.
- **Grouped:** everything else, by subsystem AND kind — "mesh: test-only guard
  hardening", "docs: PRD corrections", "daemon: perf cleanups". Split a group
  past about five to eight findings, or when it would span two subsystems.
- **The proof stays per finding.** A grouped commit's body carries one row per
  finding: its id, the splice, the red run (or "doc"), and any deviation.
  CLAUDE.md's "proved to discriminate" bar applies to each row unchanged; only
  the packaging moves.
- **Cite findings by id across forks, not by sha.** A fork that rewrites its
  own unmerged history (an amend, a fixup) changes every later sha; a sibling
  fork or a doc that cited one is left pointing at nothing.

State the rule in every fork's brief: a fork that is not told defaults to one
commit per finding.

## Evidence discipline (unchanged, but harder to hold at fan-out)

- **Every fork asserts its measurement is about its own tree.** panoptest takes a
  per-call `root` + `expected_branch`; assert `context.root_source == "call"`.
  Without it a fork gets a real run with a confident verdict about the *parent*
  checkout, byte-identical to a correct one.
- **A named test is not proof.** Splice the fix out, watch that test fail, quote
  the failure in the commit body. New self-test harnesses additionally need a
  **positive control** — a mechanism that silently never engages prints the same
  PASS as one that works.
- **Re-verify the plan against the tree as you execute it.** Plans age between
  authoring and execution. On this run that re-verification rewrote two tracker
  entries, dropped a third entirely (another group had already fixed it, better),
  and retired a planned step that measurement showed was unnecessary.

## The consistency pass

Once everything is on one branch, in one commit:

- reconcile files several groups appended to, and re-read them as a whole;
- audit that every `invariants.md` change has its `CLAUDE.md` one-line mirror;
- verify both lockfiles with `--locked`;
- record the loose ends that live only in PR bodies — they evaporate on merge —
  as `docs/future/` entries;
- make the PRD/status legible from the top, not only from the bottom;
- run the full gate matrix on the integrated tree: every host lane, the tracker
  lint, the vendored-tree drift check, and any lane `gate.sh` does not cover.

## What it cost

Seven parallel groups overnight, unattended; integration the next morning in
about 75 minutes of mostly-waiting (~8–10 min of CI per merge). `main` moved
once. Every intermediate state was reversible precisely because it did.
