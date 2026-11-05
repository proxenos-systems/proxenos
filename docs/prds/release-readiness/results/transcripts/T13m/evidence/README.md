# T13m: evidence beside the record

`verdicts.jsonl` holds one line for each of the 50 run ids that T13m's close texts cite at
5a59eaae, in the block's order. 43 are `met` and 7 are `violated`, the seven controls.

- 37 lines are `{"id", "show"}`, read from this worktree's panoptest store. These are the Mac
  batch, the AVF leg and the Mac re-proof.
- 13 lines are `{"id", "meta"}`: each run directory's `meta.json`, copied back to mac-dev from the
  box it ran on. Their `--from` directories in the author's tree are `.claude/runs/odin`,
  `.claude/runs/mjolnir`, `.claude/runs/odin-fc` and `.claude/runs/odin-reprove`
  (`tools/evidence/README.md` "Cited runs' verdicts").

The runs came from three hosts, so the file was written with both homes named:
`node tools/evidence/evidence.mjs verdicts --record T13m --root <this worktree> --from … --home <odin's logical home>`.
The Mac home is counted by the tool itself. The `--home` covers odin's logical spelling of its home:
there, the logical home is a symlink to the physical one (`owed/release-readiness/t13/47`). Each
run's own root shortens to `<worktree>`, including odin's physical root and mjolnir's root. `config_root` reads `<worktree>` on every line. A dry run
to a scratch file came first and matched this file line for line. The file is the tool's output,
unedited.

Disclosed and not cited, so it has no line here: `20261105-024831Z-31908-000000`. That was the
mjolnir control on the r1 freeze's workspace suite, an instrument error (`build_failed`), and its
directory stays on mjolnir.
