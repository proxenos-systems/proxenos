# T13i: cited runs that left the panoptest store

`panoptest.toml`'s `[retention]` keeps the last 100 runs, and `panoptest show` answers "no stored run" for these ids. Their run directories survive only on mac-dev, in the building worktree, at `.claude/runs/<run id>/`, a gitignored path on no other host. Each directory's `meta.json` names a `.panoptest/runs` path that no longer holds it. So these lines are what a reader can check here: each run's nextest summary line, copied from its logs.

Rows 1-21 had left the store before this record was written. Rows 22 and 23 left it when the rows 1-21 rerun began, seconds before the snapshot; they were replayed at `63dd0bf4` as BATCH rows 133 and 134, with control row 132, and those verdicts are in `verdicts.jsonl`. `verdicts.jsonl` holds every other cited run's stored verdict.

| row | splice | run id | nextest summary |
|---|---|---|---|
| 1 | CONTROL | `20261101-080710Z-23278-000000` | `Summary [   3.455s] 292 tests run: 292 passed, 0 skipped` |
| 2 | `admit-depth-plus-one` | `20261101-080722Z-24489-000000` | `Summary [   0.012s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 3 | `admit-refused-fd-leaks` | `20261101-080731Z-24801-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 4 | `admit-queued-fd-outlives-listener` | `20261101-080743Z-25472-000000` | `Summary [   0.012s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 5 | `admit-closed-answers-yes` | `20261101-080752Z-25900-000000` | `Summary [   0.010s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 6 | `warn-every-refusal` | `20261101-080804Z-26389-000000` | `Summary [   0.011s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 7 | `warn-once-per-process` | `20261101-080813Z-26741-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 8 | `closed-warns-every-time` | `20261101-080823Z-27092-000000` | `Summary [   0.009s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 9 | `closed-shares-the-budget` | `20261101-080833Z-27544-000000` | `Summary [   0.010s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 10 | `dup-failure-spends-the-budget` | `20261101-080842Z-27888-000000` | `Summary [   0.009s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 11 | `dup-failure-at-debug` | `20261101-080853Z-28328-000000` | `Summary [   0.008s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 12 | `closed-connection-unguarded` | `20261101-080903Z-28675-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 13 | `prop-depth-plus-one` | `20261101-080913Z-29015-000000` | `Summary [   0.015s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 14 | `prop-refused-fd-leaks` | `20261101-080923Z-29479-000000` | `Summary [   0.016s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 15 | `prop-queued-fd-outlives-listener` | `20261101-080936Z-29906-000000` | `Summary [   0.015s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 16 | `backlog-zero-accepted` | `20261101-080947Z-30351-000000` | `Summary [   0.009s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 17 | `backlog-over-limit-accepted` | `20261101-081000Z-30861-000000` | `Summary [   0.009s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 18 | `sent-refused-true` | `20261101-081011Z-31310-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 19 | `sent-threw-true` | `20261101-081022Z-31777-000000` | `Summary [   0.014s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 20 | `sent-dispatch-timeout-true` | `20261101-081033Z-32321-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 21 | `sent-handler-timeout-false` | `20261101-081044Z-32696-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 22 | `settle-never` | `20261101-081056Z-33248-000000` | `Summary [   0.013s] 1 test run: 0 passed, 1 failed, 12 skipped` |
| 23 | `settle-any-state` | `20261101-081108Z-33638-000000` | `Summary [   0.014s] 1 test run: 0 passed, 1 failed, 12 skipped` |
