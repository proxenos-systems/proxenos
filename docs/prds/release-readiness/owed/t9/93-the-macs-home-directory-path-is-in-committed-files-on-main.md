# owed/release-readiness/t9/93 — the Mac's home directory path is in committed files on main

> **Status:** Accepted
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate: before the repository is made public** (the operator's ruling, 2026-11-26,
> rr-home-path-owed-1): the operator chooses one end before the repository is made public; it
> blocks no merge, no wave PR and no release build.
> **Filed:** 2026-11-26 — the tooling lane, on the operator's pick recorded in rr-home-path-owed-1;
> number assigned by the orchestrator
> **Accepted:** `docs/release-engineering-followups.md`, "Old history is published as it stands" —
> the operator's pick of the first end below, 2026-12-16 (rr-home-path-accepted-1): the path stays
> where it is. Counted again that day at `25cda50d1c49c7151bc5305739a8692fd750c4e4` with the same
> command: 229 files, 970 lines, each folder as in the table. The broader pattern is not part of
> this: its hits are left to the go-public disclosure scan (PRD SRC-4). A new commit still carries
> no absolute home or scratch path (rr-home-path-owed-1).

## The gap

Committed files on `main` carry the Mac's home directory path, an absolute path that includes the
Mac's user name. The user name is already public on the commits themselves; the path adds where the
work tree sat on that machine.

Counted 2026-11-26 at `origin/main` 514da7c30787fea5a00b83c2ef87307f13603440, with
`git grep -c -I -F "/Users/$(id -un)" <that sha> -- .` run on that Mac: 229 files, 970 lines. By
folder:

| Lines | Files | Folder |
|---:|---:|---|
| 841 | 166 | docs/prds/gortyn/results |
| 69 | 37 | docs/prds/release-readiness/results |
| 10 | 4 | docs/prds/byzantion/results |
| 9 | 9 | crates/proxenos-ssh-agent-broker/tests |
| 8 | 1 | spikes/context-delta/results |
| 8 | 1 | spikes/ssh-session-bind-survey/results |
| 6 | 5 | spikes/iroh-mesh/results |
| 6 | 1 | tools/m98/run-mjolnir.sh |
| 4 | 1 | tools/m910/run-mjolnir.sh |
| 4 | 1 | tools/m99/run-mjolnir.sh |
| 2 | 1 | docs/prds/release-readiness/owed |
| 2 | 1 | tools/context-footprint/score_replay.py |
| 1 | 1 | tools/fleet/README.md |

A broader pattern, `git grep -c -I -E '/Users/[^/ ]+/|/private/tmp/claude-|/home/[^/ ]+/'` at the
same sha, matches 413 files and 1,844 lines. It is NOT sorted: which of those are private and which
are ordinary examples or fleet paths the repository names on purpose is not known.

Most of the files are closed evidence records, and other records cite their hashes. So a clean-up
is a record revision, each with its notes and new hashes, not a sweep.

How it came up: another lane found such lines in its new record's transcript copies and shortened
them, and said older committed folders carry the same path. Nobody had counted them.

From now on, a new commit carries no absolute home or scratch path; a transcript copy shortens the
prefix and its folder's README says so (rr-home-path-owed-1).

## The two ends (neither chosen)

- **Accept as is:** the path and the name stay in the closed records, stated as an accepted residual
  where the release's disclosure review reads it.
- **Revise the records:** each affected record gets a revision that shortens the prefix, with its
  notes and new hashes, and the records that cite it are updated in turn; the non-record files (the
  scripts, the test vectors, the owed item, the README) are corrected directly. A revision changes
  the files from then on; the path stays readable in the repository's history unless the history is
  rewritten or the repository is published from a fresh start.

## What closes it

The operator's choice of one end, and that end carried out: the residual stated, or the revisions
merged and the count re-run at zero for the narrow pattern.
