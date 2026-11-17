# T9c: the splice batch the close text cites

Every splice is a patch file against the code head `03c3e9b5` (`tools/review/report.py`, sha256
`bd50740a…` unspliced), applied with `git apply`, checked to land as made (`git diff | cmp`), run
once with `panoptest run report-step-table --root <abs worktree>` (panoptest 0.6.0-dev, mac-dev),
and reversed under a trap; the file was re-hashed to `bd50740a…` after each. One log line per run.

Predictions were frozen before any run in two copies, the builder's (`../predictions/builder.md`,
`15d6ff7e…`) and a fresh blind subagent's (`../predictions/blind.md`, `1f2c2d25…`), and recorded
by a separate verifier session at 02:03:54 PST, before the control (10:04:16Z).

**Polarity and exits.** The suite expects a pass, so a splice reads **VIOLATED** and the control
**MET**, the reverse of the `discriminate` suites. Two exit codes are in play: panoptest's own exit
(0 met, 2 violated) and the suite's, which panoptest records as `tool_exit` (unittest: 0 OK, 1
failed). WEAK BY CONSTRUCTION: the suite's parser is generic, so panoptest stores no counts; each
row's "Ran", failure count and failing tests are read from the run's raw stderr
(`panoptest output <id> --stream stderr`). Every run shows "Ran 92" and no error, so no splice
broke the import or the syntax.

| splice | what it breaks | patch sha256 (16) | spliced file sha256 (16) | run id | verdict (panoptest exit / tool_exit) | failures | failing tests |
|---|---|---|---|---|---|---|---|
| — | control, the unspliced head, clean tree | — | `bd50740afc3f66eb` | `20261117-100416Z-43922-000000` | MET (0 / 0) | 0 | none |
| S1 | `--full-index` dropped | `851d11a0469008f6` | `17623b55264dbc75` | `20261117-100419Z-44393-000000` | VIOLATED (2 / 1) | 2 | WriteDiffs.test_big_diffs_split_into_whole_line_parts; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S2 | the part line carries the path | `3249f82548a8fee2` | `26047230560b6943` | `20261117-100422Z-44845-000000` | VIOLATED (2 / 1) | 1 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only |
| S3 | main does not print the notes | `bd37c4fd5bf640c6` | `fe0a87f74f7cc919` | `20261117-100425Z-45288-000000` | VIOLATED (2 / 1) | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S4 | the per-file credits never join the credited set (`seen \|= by_parts` dropped) | `b2efdea0c7cfe58c` | `e21d3260f1cd69c4` | `20261117-100428Z-45741-000000` | VIOLATED (2 / 1) | 6 | PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another; WriteDiffs.test_reads_of_every_written_file_certify_every_path |
| S5 | the notes appended to the status comment | `c554f89e0ae8e3c7` | `db83acf9a50182b4` | `20261117-100431Z-46234-000000` | VIOLATED (2 / 1) | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S6 | a short Read covers (lines past the last one returned ignored) | `eede395171aa1d6e` | `339a74dd192d6e22` | `20261117-100434Z-46679-000000` | VIOLATED (2 / 1) | 1 | WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S7 | a never-Read part covers | `e03e1a8fc075498d` | `024f5497cc90d1bd` | `20261117-100437Z-47129-000000` | VIOLATED (2 / 1) | 10 | PerFileDiffs.test_a_binary_stanza_counts_only_for_a_binary_diff; PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_other_content_at_that_path_credits_nothing; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_same_content_anywhere_else_credits_nothing; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log; WriteDiffs.test_a_path_with_a_unicode_line_separator_is_one_path; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S8 | the notes printed after the posting path | `011bd19583a3c182` | `0ea755dcff2f0f2b` | `20261117-100440Z-47584-000000` | VIOLATED (2 / 1) | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S9 | never-Read parts listed one by one | `6d64643797d9a6e5` | `a67c36422daf1f40` | `20261117-100443Z-48040-000000` | VIOLATED (2 / 1) | 2 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S10 | a Read that returned nothing counted as a part reached | `847641bd90c2d238` | `a2c77b3ef7f70a56` | `20261117-100446Z-48515-000000` | VIOLATED (2 / 1) | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |

Every failing set equals both frozen copies exactly. Under S6, the pre-existing
`test_a_partial_cover_credits_nothing` passes (its partial Read numbers an empty line after the
cut, which mismatches inside the returned range): only this PR's width-test assertion catches a
clean short Read.

An earlier batch, before #861's first review round changed the diagnostic, is superseded for this
record: S1–S5 and its control at `10a77610` (predictions `f8c13591…` builder, `1909f8f6…` blind) and
S6–S7 at `d1360be2` (its `tools/` as at `10a77610`; predictions `bea02f55…`, `ab93c603…`). It gave
the same failing sets as above for S1 and S3–S7, and one more failing test for S2 (the summary-line
test, whose never-Read part was then listed by its own line); each run matched its own frozen copies.
S8–S10 are new in this batch: they pin the round's fixes.
