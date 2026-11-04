# T13j splices — batch-3 (live-cited, head d71e6153)

- `predictions.md` and `verifier-report.md` are the verifier's FROZEN pre-run copies: their sha256s
  equal the `batch-3.log` header's (file births: `predictions.md` 23:13:29 PST, the first patch
  23:13:44, `verifier-report.md` 23:16:03, all before the first run at 23:16:35; the verifier's
  own report gives 23:12:45 for writing the predictions, its clock, not the file stamp). Their
  "Verdict" columns are PREDICTIONS. The observed verdicts, run ids and counts are in
  `../batch-3.log` and the PRD's T13j close block; the assertion lines are in `../run-excerpts.md`.
- Paths inside those frozen files and in `batch.tsv` are the session's working paths:
  `.claude/splices/batch-3/<patch>` is the `<patch>` in this directory,
  `.claude/verifier-report-batch3.md` (the `batch-3.log` header's name) is this directory's
  `verifier-report.md`, and `.claude/verifier-report-batch2.md` is batch-2's report, kept in
  history at b2501461's `results/transcripts/T13j/splices/verifier-report.md`.
  `.claude/bin/odin-discriminate.sh` was the session's untracked runner script; it is not
  checked in.
