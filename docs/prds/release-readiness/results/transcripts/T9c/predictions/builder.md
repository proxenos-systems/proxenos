# T9c predictions, the re-run batch at 03c3e9b5 — the builder's copy, frozen before any run

Head under proof: 03c3e9b552d23311958597fb1ef8507ff47303c4 (clean report.py sha256 bd50740a…).
Suite `report-step-table` (expect pass): the control MET, a splice VIOLATED. Each patch from
`.claude/splices/r1/`, applied alone to tools/review/report.py. Errors 0 in every row.

| Run | Patch | Verdict | Ran | Failures | Failing tests (exactly these) |
|---|---|---|---|---|---|
| Control | none | MET | 92 | 0 | none |
| S1 drop `--full-index` | 851d11a0… | VIOLATED | 92 | 2 | WriteDiffs.test_big_diffs_split_into_whole_line_parts; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S2 part line carries the path | 3249f825… | VIOLATED | 92 | 1 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only |
| S3 main does not print the notes | bd37c4fd… | VIOLATED | 92 | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S4 drop `seen \|= by_parts` | b2efdea0… | VIOLATED | 92 | 6 | PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another; WriteDiffs.test_reads_of_every_written_file_certify_every_path |
| S5 notes reach the status comment | c554f89e… | VIOLATED | 92 | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S6 a short Read covers | eede3951… | VIOLATED | 92 | 1 | WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S7 a never-Read part covers | e03e1a8f… | VIOLATED | 92 | 10 | PerFileDiffs.test_a_binary_stanza_counts_only_for_a_binary_diff; PerFileDiffs.test_a_partial_cover_credits_nothing; PerFileDiffs.test_a_read_of_the_written_file_credits; PerFileDiffs.test_every_part_is_needed; PerFileDiffs.test_other_content_at_that_path_credits_nothing; PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_same_content_anywhere_else_credits_nothing; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log; WriteDiffs.test_a_path_with_a_unicode_line_separator_is_one_path; WriteDiffs.test_parts_written_at_one_hash_width_credit_when_recomputed_at_another |
| S8 notes print after the post path (F4) | 011bd195… | VIOLATED | 92 | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S9 never-Read parts listed one by one (F5) | 6d646437… | VIOLATED | 92 | 2 | PerFileDiffs.test_the_diagnostic_names_a_part_and_a_line_number_only; PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |
| S10 parts reached counts an empty Read (F6) | 847641bd… | VIOLATED | 92 | 1 | PerFileDiffs.test_the_summary_line_is_numbers_only_and_reaches_only_the_log |

Why the rows that moved since 10a77610:
- S2 now fails 1, not 2: the summary-line test's reads leave big.rs's second part never Read, which
  is counted (a `file` line), not listed, so no `part` line carries the path there; only the
  diagnostic test's secret part does.
- S8: the plain main run still finds the lines on stderr (printed after the dry-run payload); the
  raise sub-case patches review_payload to raise before that print, so the summary line is missing.
- S9: the diagnostic test expects `file 0002: 1 of 2 parts never Read` and gets
  `part 0002-2: first mismatching line 1`; the summary test's main run misses the `file` line.
- S10: `got` holds a key for the Read that returned nothing (setdefault), so D reads 3 of 3, not
  2 of 3; the diagnostic test's empty case has no Reads, so its 0 of 4 stands.
- S7 still fails 10: the summary test fails on M (big.rs credited, 2 files) before its stderr checks.

## (c) arms, on report.py at 03c3e9b5

Unchanged from the 10a77610 batch: the credit decision did not change in this commit. (c1) raw: 0
and 0. (c2) SYNTHESIZED: 4 and 5 index lines rewritten; fixed credits 3 and 4 (the same files);
unfixed (1b6d51ec) 0 and 0.
