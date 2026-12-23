# owed/release-readiness/t9/24 — can a ruleset path rule carry the signing-file approvals?
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-10-29 — the operator ruled (A) and filed the ruleset path rule as an owed measurement (rr-t9-23-4, 2026-10-29); written up by the t9/23 builder

## The gap

owed/release-readiness/t9/23 runs `ios/tools/assert-bounded-egress.sh` on the real tree in CI. Its
check 3 passes a change to one of the nine signing files only when the script's `APPROVED_CHANGES`
lists the exact transition. Each entry is `<path> <base blob> <new blob> <commit holding the new
blob>`. That approval lives in the tree, which has two costs:

- **Sequencing.** A ruled edit lands as two commits, the edit and then its entry, because a commit
  cannot cite itself. It needs one entry per base it is compared against: the sub-PR's base, and
  later main's blob if that differs at the beta → main merge.
- **Trust.** Whoever writes the PR can add an entry. That trust equals editing `SIGNING_FILES`:
  review of `ios/tools/` changes.

The operator asked (rr-t9-23-4) whether a GitHub-side restriction on these files could settle the
sequencing by construction, and ruled to keep the allow-list for now and measure the alternative.

## The measurement

The rule in question is a repository ruleset's **"Restrict file paths"** rule over the nine signing
files. It refuses a push that changes those paths, except for the ruleset's bypass actors. As far as
the filer knows, it is a **push-ruleset** rule. A push ruleset has no branch conditions: it applies
to every push to the repository (and its fork network), feature branches included. Whether a
branch ruleset can carry the same rule is the first thing to establish.

1. Does it admit the merge queue's merge commits into `main` (ruleset 24759463, merge method
   MERGE), for a queue entry whose PR legitimately changes a signing file? Or does the queue's
   push count as a change the rule refuses, unless the queue is a bypass actor?
2. Does it admit the PR author's own push of a ruled edit to a feature branch? A repo-wide push
   rule refuses that push before any merge, unless the author bypasses. And does it admit the
   beta-2 sub-PR flow: a PR merged into `release-readiness/beta-2` by the coordinator on the
   operator's words, then the beta-2 → main integration merge?
3. Could it carry the allow-list's authorization? The approval would be one bypassing actor's
   merge, and the in-tree entry would shrink to the blob pair alone: one commit, no commit
   citation. Or is check 3 still needed for the PR-time signal, the ruleset acting only at push
   time?
4. What does it cost to keep it right? That covers the path list kept in lockstep with
   `SIGNING_FILES`, and who holds the bypass.
5. Would a `CODEOWNERS` rule with required review on `ios/tools/assert-bounded-egress.sh` and the
   nine signing files close the gap #775's review found? CI runs the PR's own copy of the
   script, so a PR can add its own `APPROVED_CHANGES` entry or drop a path from `SIGNING_FILES`,
   and check 3 passes; today review of `ios/tools/` is the only guard. This question is decided
   together with the push-rule measurement (rr-t9-23-12).

## Bounds

- Candidate, not built. The allow-list (t9/23) is the shipped mechanism until this measurement
  says otherwise and the operator rules.
- The measurement needs a **scratch repository**. A push ruleset in this repository would refuse
  signing-file pushes on every branch, `main` and `release-readiness/beta-2` included. Any ruleset
  change in this repository is the operator's.
