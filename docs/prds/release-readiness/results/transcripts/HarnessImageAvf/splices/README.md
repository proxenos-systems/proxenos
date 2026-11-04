# HarnessImageAvf splice batches

Committed as run (the live batch and its controls, the hermetic batches). `BRIEF.md` and
`BRIEF-hermetic.md` are copies with the host's worktree path shortened to `<worktree>`; the
freeze hashes in `RESULT.md` are of the unshortened originals as they stood before C1′ ran
(2026-11-04 02:00:17 and 02:00:09 PST). Every other file here is byte-identical to the batch's.

- `BRIEF.md` (the live batch S1, C1, S5, S6, S7, and the C1′ addendum), `RESULT.md`.
- `BRIEF-control.md` (L0, L1, the clean-tree controls; the arbiter, rr-avf-harness-image-27).
- `BRIEF-mode.md`, `RESULT-mode.md` (M0, M1, M2; hermetic).
- `BRIEF-hermetic.md`, `RESULT-hermetic.md` (the touched-pin re-verifications cited by #804's
  `Re-verified:` trailers; their patches live under `transcripts/T13i/splices/`).
