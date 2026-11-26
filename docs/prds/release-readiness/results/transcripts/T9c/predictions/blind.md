# T9c re-run batch predictions — blind copy, frozen before any run

Head: `03c3e9b552d23311958597fb1ef8507ff47303c4` (worktree review-cert-fix).
Suite: `python3 -I tools/review/test_report.py`, expect=pass. 92 test methods in 12 classes.
Each splice is applied alone to tools/review/report.py at HEAD. GITHUB_WORKSPACE is assumed unset.

| Run | Verdict | Ran | Failures | Errors | Failing tests |
|---|---|---|---|---|---|
| control | MET | 92 | 0 | 0 | none |
| S1 drop-full-index | VIOLATED | 92 | 2 | 0 | WriteDiffs.test_big_diffs_split_into_whole_line_parts; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S2 part-line-carries-the-path | VIOLATED | 92 | 1 | 0 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only |
| S3 main-does-not-print-the-notes | VIOLATED | 92 | 1 | 0 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S4 drop-the-per-file-credit-union | VIOLATED | 92 | 6 | 0 | PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; WriteDiffs.test_reads_of_every_written_file_certify_every_path; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S5 notes-reach-the-status-comment | VIOLATED | 92 | 1 | 0 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S6 a-short-read-covers | VIOLATED | 92 | 1 | 0 | WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S7 a-never-read-part-covers | VIOLATED | 92 | 10 | 0 | PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_other_content_at_that_path_credits_nothing; PerFileDiffs.test_the_same_content_anywhere_else_credits_nothing; PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log; PerFileDiffs.test_a_binary_stanza_counts_only_for_a_binary_diff; WriteDiffs.test_a_path_with_a_unicode_line_separator_is_one_path; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S8 notes-print-after-the-post-path | VIOLATED | 92 | 1 | 0 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S9 never-read-parts-listed-one-by-one | VIOLATED | 92 | 2 | 0 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S10 parts-reached-counts-an-empty-read | VIOLATED | 92 | 1 | 0 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |

All failures are assertion failures. No errors are predicted: S8's second `main` still raises RuntimeError inside `assertRaises`, and the next assertIn on stderr is what fails.

## Per-splice reasons

- **S1**: without `--full-index`, the parts carry abbreviated hashes. The big.txt parts then differ from `git diff --full-index`, and in the hash-width test, parts written at width 7 and recomputed at width 8 differ, so nothing is credited. These still pass: test_writes_what_pinned_parts_recomputes_and_an_index and test_reads_of_every_written_file_certify_every_path, because the write and the recompute use the same width; the hostile-config and gitlink tests also pass, because their configs do not change the abbreviation.
- **S2**: the part note becomes `part 0003-1 (secret/name.md): …`, which breaks the exact `notes[:-1]` equality. test_the_summary_line still passes, because its Reads produce no part-mismatch note: 0002-1 matches, and 0002-2's empty Read counts as never Read.
- **S3**: the notes never reach stderr, so the first assertIn on stderr in the summary-line test fails. Every direct `credited_headers` notes test still passes.
- **S4**: by_parts is computed but no longer added to `seen`, so every test that expects credit through the per-file diffs fails. test_the_summary_line still passes: doc.md is no longer in `seen`, but its part matches, so it adds no note; the summary still says "1 files credited by them", and main's Bash `git diff` credits all four expected files. test_a_binary_stanza still passes, because its credit comes from headers_in. The negative PerFileDiffs tests still pass.
- **S5**: once notes exist, `main` always appends at least the summary line, so the status body holds "Reads of" and the summary-line test's assertNotIn on the body fails. These still pass: the Markers model-marker test, Main end-to-end, the Credentials main tests (their assertNotIn list holds nothing from "0 Reads … (0 of 0 parts)…"), the Anchors lone-CR test (it parses the payload, which stdout prints first), and the WriteDiffs main tests (assertIn only).
- **S6**: a cut=2 Read leaves no trailing empty numbered line, so max(got) is L-1 and the short Read covers. That over-credits short_read in the second half of the hash-width test. test_a_partial_cover_credits_nothing still passes: shown(head) numbers a trailing empty line 5, and DOC's line 5 `@@ …` is not in {""}. The diagnostic test still passes because line 4 mismatches with max 5. Parts that were never Read or had empty Reads still pass too, because `bool({})` is False.
- **S7**: an empty `got` covers, so every unread part (and 0002-2's empty Read) credits its file. That turns big.rs, doc.md and every real WriteDiffs path into credits. test_without_the_recomputed_parts_credits_nothing still passes (parts=None). So do test_reads_of_every_written_file_certify_every_path (every part is Read) and the Main/Credentials tests (no workspace, so diff_dir is None). WriteDiffs.test_a_failed_recompute_names_gits_reason also passes, because parts is None.
- **S8**: the notes print only after review_payload. The first main call still prints them, but the second raises first, so the "printed before the posting path" assertIn fails. The direct notes tests still pass.
- **S9**: a never-Read part gives `part 0002-2: first mismatching line 1` instead of `file 0002: 1 of 2 parts never Read`, and that breaks the diagnostic test's notes[:-1] equality. It also breaks the summary-line test, which still checks the file line in main's stderr. That test's direct notes[-1] check passes; its stderr assertIn of the file line fails.
- **S10**: 0002-2's empty Read leaves a `got` key set to {} by setdefault, so "reached" becomes 3 of 3 and the summary-line test fails. test_the_diagnostic_names_a_part_and_a_line_number_only still passes: it only checks notes[:-1], and its empty-message call has no `got` keys (0 of 4).
