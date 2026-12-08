# T13x — what the ordered `touched` cover flags on merged PRs and open branches

The record of rr-tooling-late-hits-1: what this PR's stricter `touched` rule reads on history that
predates it.

- `touched-late-hits.md`: the runs, and each flagged pin with what its later commit changed.
- `runs-2026-11-26.txt`: both runs' output, with their `date` lines.
- `method/remeasure.mjs`: the run over main's merged PRs.
- `method/open-branches.mjs`: the run over the open PR branches, with main's and this PR's
  `evidence.mjs`.
