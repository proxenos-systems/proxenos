# future/0321 — the agent-hooks checkout fetches every blob of history
> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The full clone costs about 1–2 s per agent-hooks run (measured), and a blobless partial clone would add a lazy-fetch dependency to every step in the job.

## The gap

owed/release-readiness/t9/23 (#775) runs `ios/tools/assert-bounded-egress.sh` on the real tree as
the first step of CI's `agent-hooks` job. That step's check 3 needs a merge base, so the job's
checkout went from the default depth 1 to `fetch-depth: 0`. That is a full clone, every blob of
every commit, on every pull request and queue entry.

**Dated note (2026-11-05):** "the first step" is the first placement only. As built, the real-tree
run is the job's LAST step, under `if: !cancelled()` (`.github/workflows/ci.yml`, the step's own
comment): as the first step its failure skipped every later self-test (#775's review). The
full-depth checkout and this item's gap are unchanged. Found by #817's review (run 42162201654,
finding 7).

#775's review (finding 6) proposed `filter: blob:none` with `fetch-depth: 0`: a blobless partial
clone. The merge base, `git diff --name-only` and the blob ids check 3 compares need only commits
and trees.

## Measured (2026-10-29)

- Pack: 71.21 MiB (`git count-objects -vH`), 3,907 commits.
- The agent-hooks checkout step took 5 s at depth 1 (#777, job 123689491863), and 6 s and 7 s at
  depth 0 (#775, jobs 123699479502 and 123728418332). The full clone costs about 1–2 s per run.
- preflight already checks out at depth 0 on pull requests and queue entries.

## Why it is not built

A partial clone makes every blob outside the checked-out tree a lazy fetch from the remote. In
this job that includes check 3's FAIL path (`git diff --stat` reads both blobs), and any later
step that reads history. A network hiccup there turns a verdict into a fetch error, for a saving
of about 1–2 s.

The candidate fix, if the numbers change (a much larger pack, or a slower checkout): `filter:
blob:none` on the agent-hooks checkout, with a measurement that every step still passes offline
after the checkout.
