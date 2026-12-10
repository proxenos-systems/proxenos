| Id | Date | Decision |
|---|---|---|
| rr-stall-round2-triage-1 | 2026-12-09 | Spent. Arbiter: the second local review round's findings are fixed in one commit: neither half of the relay goes first again, since preferring the output side held off input under steady output; after a failed send the relay checks once more for the program's exit, best effort, reporting it only if already seen; and a test-module doc corrected. |
| rr-stall-round1-triage-1 | 2026-12-09 | Spent. Arbiter: the first local review round's findings are all fixed in one commit: the relay prefers the program's exit over a failed send; an attach sends no CloseSession, since the daemon closes the session itself when attach ends; the resize doc and a coalescing pin; and the changelog and owed/release-readiness/t13/151 claim only what was measured. |
| rr-stall-scope-1 | 2026-12-09 | Operator: the attach stall fix is client-only: the client's relay reads output while it sends input, which ends the `--raw` stall; the plain-mode stall in the daemon's control channel is filed as its own owed item for a later lane. [§](#rr-stall-scope-1--the-attach-stall-fix-is-client-only-the-plain-mode-stall-is-owed) |

### rr-stall-scope-1 — the attach stall fix is client-only; the plain-mode stall is owed

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The lane's trace found two stalls. `--raw` stalls between the client's relay and the daemon's attach relay, and a split client relay ended it in every run measured up to 4 MiB. Plain mode stalls between the daemon's control-channel owner and the guest, and a split client did not end it (0 of 2 at 1 MiB). Does the lane fix the client only, or the daemon's control-channel owner as well?
- **Decision:** The client only, in this change. The plain-mode stall is filed as owed/release-readiness/t13/151, with the trace as its evidence and the daemon split as its candidate fix. owed/release-readiness/t13/147 closes with that deviation named. The final live re-run counts both modes and reports the plain-mode stalls as the carried gap.
- **Why:** The client fix is small and ends the stall for `--raw`, the byte-pipe mode. The daemon fix touches the control channel that every virtualized tier shares and that carries credentials, so it needs its own higher-tier lane, with the review choice made first.
- **Supersedes:** none
