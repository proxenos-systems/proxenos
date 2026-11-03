# T13i: evidence files the close texts cite

Copied from the building sessions' local logs. `s2-live-pins-commit3.log` and
`s2-live-fixround4-pins-6b68a9a7.log` each lose nine lines that carry a local path, and nothing else
changes. `s3-commit5-sweep-classified.md` is the first pass's classification with its corrections
appended; `lock_edges.py` is the lock comparison `C1` cites.

`verdicts.jsonl` is the record's own copy of each cited run's stored verdict, one line per id as `{"id", "show"}`, where `show` is `panoptest show --json` with local paths shortened. A reader needs no live store.

`evicted-runs.md` covers the cited runs that had already left the store: where their directories live, and each run's nextest summary line.
