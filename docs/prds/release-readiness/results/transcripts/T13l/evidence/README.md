# T13l: evidence beside the record

`verdicts.jsonl` holds one line for each of the 39 run ids that T13l's close texts cite at the
record's rev, in the block's order. That is 31 splice runs (met) and 8 batch controls (violated).
Each line is `{"id", "show"}`, the run's `panoptest show --json`, because all 39 were still in this
branch's worktree store when the file was written (`tools/evidence/README.md`, "Cited runs'
verdicts"):

`node tools/evidence/evidence.mjs verdicts --record T13l --root <this worktree> --from <this worktree>/.claude/runs`

The `--from` copies (each run directory minus `artifacts/`) were not needed. Every run ran on
mac-dev, so only the local home is shortened, and no `--home` is passed. `config_root` and
`worktree_root` read `<worktree>` on all 39 lines. The file is the tool's output, unedited.

Two kinds of proof the close text cites are logs, not panoptest runs, so they have no line here:
- the gate-step proofs, B6 and E3;
- the build proofs, H3 and H3c.

Their patches are in `../splices/`.
