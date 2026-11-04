# T13h: evidence beside the record

**Salvaged verdicts (dated note, 2026-11-03).** `verdicts.jsonl` was written after the T13h
record merged, by `node tools/evidence/evidence.mjs verdicts --record T13h --out …`, under the
operator's ruling on rr-cited-run-verdicts-1 Q1 (owed/release-readiness/t9/04's fix). It holds one line
for each of the 63 run ids T13h's close texts cite, every one as `{"id", "meta"}`: the run had left
its panoptest store, and the line is its run directory's `meta.json`, copied from the surviving
directories on mac-dev (the release-readiness coordinator's local archive and the building
worktrees' `.claude/runs/`), with local paths shortened to `<worktree>` and `~`. `meta.json` is
`panoptest show --json` without its derived `run_dir` and `state` (`tools/evidence/README.md`
"Cited runs' verdicts"). The record itself is unchanged and predates the verdicts file, so
`evidence.mjs validate` does not check this one.
