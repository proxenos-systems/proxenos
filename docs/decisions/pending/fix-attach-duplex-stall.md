| Id | Date | Decision |
|---|---|---|
| rr-925-review1-triage-1 | 2026-12-09 | Spent. Operator: the PR review's findings are triaged in one commit: the relay's module doc says that a full local stdout still holds input, and owed/release-readiness/t13/151 says so too; the doc cites t13/147 in its canonical form; 151's candidate fix says the daemon relay's doc, which calls its one-loop shape safe, changes with the split, with no daemon edit in this lane; five findings are declined with reasons. |
| rr-stall-raw-1 | 2026-12-09 | Operator: the client-only scope stands after `--raw` stalled once in 3 at 1 MiB in the final live run; no new code, and the texts are corrected: the changelog and owed/release-readiness/t13/151 give `--raw`'s measured counts and say it can still stall in the daemon, and t13/147 closes with that deviation named. [§](#rr-stall-raw-1--the-client-only-scope-stands-after-a---raw-stall-the-texts-are-corrected) |
| rr-stall-round2-triage-1 | 2026-12-09 | Spent. Arbiter: the second local review round's findings are fixed in one commit: neither half of the relay goes first again, since preferring the output side held off input under steady output; after a failed send the relay checks once more for the program's exit, best effort, reporting it only if already seen; and a test-module doc corrected. |
| rr-stall-round1-triage-1 | 2026-12-09 | Spent. Arbiter: the first local review round's findings are all fixed in one commit: the relay prefers the program's exit over a failed send; an attach sends no CloseSession, since the daemon closes the session itself when attach ends; the resize doc and a coalescing pin; and the changelog and owed/release-readiness/t13/151 claim only what was measured. |
| rr-stall-scope-1 | 2026-12-09 | Operator: the attach stall fix is client-only: the client's relay reads output while it sends input, which ends the `--raw` stall; the plain-mode stall in the daemon's control channel is filed as its own owed item for a later lane. [§](#rr-stall-scope-1--the-attach-stall-fix-is-client-only-the-plain-mode-stall-is-owed) |

### rr-stall-scope-1 — the attach stall fix is client-only; the plain-mode stall is owed

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** partly superseded by rr-stall-raw-1
- **Question:** The lane's trace found two stalls. `--raw` stalls between the client's relay and the daemon's attach relay, and a split client relay ended it in every run measured up to 4 MiB. Plain mode stalls between the daemon's control-channel owner and the guest, and a split client did not end it (0 of 2 at 1 MiB). Does the lane fix the client only, or the daemon's control-channel owner as well?
- **Decision:** The client only, in this change. The plain-mode stall is filed as owed/release-readiness/t13/151, with the trace as its evidence and the daemon split as its candidate fix. owed/release-readiness/t13/147 closes with that deviation named. The final live re-run counts both modes and reports the plain-mode stalls as the carried gap.
- **Why:** The client fix is small and ends the stall for `--raw`, the byte-pipe mode. The daemon fix touches the control channel that every virtualized tier shares and that carries credentials, so it needs its own higher-tier lane, with the review choice made first.
- **Supersedes:** none

### rr-stall-raw-1 — the client-only scope stands after a `--raw` stall; the texts are corrected

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The final live re-run at the lane's head passed `--raw` at 1 MiB 2 of 3; the third stopped after 259,676 bytes, and the daemon logged the same control-channel WARN as at the plain-mode stalls. The changelog and owed/release-readiness/t13/151 said `--raw` did not stall in any run. Do the texts change within the client-only scope, or does the scope change?
- **Decision:** The scope stands, with no new code. The changelog says the client no longer stalls itself, gives `--raw`'s measured counts, and says `--raw` can still stall in the daemon, marking that inferred from the WARN, not traced. owed/release-readiness/t13/151 widens to both modes with this run's counts. owed/release-readiness/t13/147 closes with the deviation named: `--raw` is not stall-free, and its daemon stall is t13/151.
- **Why:** The client fix still ends the stall the client caused, and the daemon stall is already owed to its own lane; what was wrong was the claim, not the change.
- **Supersedes:** rr-stall-scope-1 (in part: its claim that the client fix ends the `--raw` stall)
