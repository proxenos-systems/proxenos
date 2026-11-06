# T13i: evidence files the close texts cite

Copied from the building sessions' local logs. `s2-live-pins-commit3.log` and
`s2-live-fixround4-pins-6b68a9a7.log` each lose nine lines that carry a local path, and nothing else
changes. `s3-commit5-sweep-classified.md` is the first pass's classification with its corrections
appended; `lock_edges.py` is the lock comparison `C1` cites.

`verdicts.jsonl` is the record's own copy of each cited run's stored verdict, one line per id as `{"id", "show"}`, where `show` is `panoptest show --json` with local paths shortened. A reader needs no live store.

`evicted-runs.md` covers the cited runs that had already left the store: where their directories live, and each run's nextest summary line.

**Salvaged verdicts (dated note, 2026-11-03).** `verdicts-salvaged.jsonl` holds the 23 cited runs
`verdicts.jsonl` lacks (the `evicted-runs.md` rows 1-23), written after the record merged by
`node tools/evidence/evidence.mjs verdicts --record T13i --out …`, under the operator's ruling on
rr-cited-run-verdicts-1 Q1 (owed/release-readiness/t9/04's fix), filtered to the ids `verdicts.jsonl`
does not hold. Each line is `{"id", "meta"}`: the run directory's `meta.json` from the surviving
directories on mac-dev (the coordinator's local archive), local paths shortened to `<worktree>` and
`~`; `meta.json` is `panoptest show --json` without its derived `run_dir` and `state`
(`tools/evidence/README.md` "Cited runs' verdicts"). The two files together cover all 110 cited ids;
`verdicts.jsonl` and the record are unchanged, and `evidence.mjs validate` checks neither (the record
predates the verdicts file).
