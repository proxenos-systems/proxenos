| Id | Date | Decision |
|---|---|---|
| rr-916-counts-1 | 2026-12-09 | Spent. Operator: the attach-raw changelog and the stall item carry no running count of the 256 KiB runs, because each proof run adds one; the change's description carries the counts. |
| rr-916-bound-texts-2 | 2026-12-09 | Spent. Arbiter: the both-ways bound is restated over every run: up to 64 KiB all passed, at 256 KiB this change passed three of four and main's client two of two, at 1 MiB none; the stall item names its fix as the next lane after this change. |
| rr-916-duplex-4 | 2026-12-09 | Spent. Operator: with main's client passing at 256 KiB, the full-duplex stall still does not block this change, which merges with its measured limit stated; the stall's fix is its own lane right after it merges. |
| rr-916-round2-triage-1 | 2026-12-09 | Spent. Arbiter: the second local round's text fixes: the raw help says any stdin that is not a terminal is not scanned; the stall item tells a clean first run from one that followed a killed run; the changelog names the platform its byte-pipe bound was measured on. |
| rr-916-round1-triage-1 | 2026-12-09 | Spent. Arbiter: the local round's fixes to the review answers: the raw help says when `~.` detaches and that piped input is not scanned; the stall's no-block call is recorded and the owed items cite it; the changelog bounds its byte-pipe claim to what was measured. |
| rr-916-answers-1 | 2026-12-09 | Spent. Operator, on the delta review's three text findings and two live-test findings: the marker scan's cost and the output step's after-error contract are each stated in a doc line rather than enforced; the raw help names `~.` typed at a terminal as a way out; an attach stall at volume, which main's plain client also shows, does not block this change; the stall and the deferred Linux live leg are each filed as an owed item. |
| rr-916-delta-triage-1 | 2026-12-09 | Spent. Arbiter: the delta review's test and cleanup findings fixed at once (a property twin and a full split sweep for the refusal-marker rule, the one-caller search helper inlined, the alternate-screen observer built only when not raw); its three text findings wait for the operator. |
| rr-916-triage-1 | 2026-12-09 | Spent. Operator, on the arbiter's triage of the PR review: a refusal marker is no longer reported as guest output, the marker search scans only new bytes, one helper quotes both bounded reports, the alternate-screen observer is skipped under raw, future 0328's wrapper sentence is corrected; stdin's end still sends nothing and a marker refusal still carries no exit status, each now said in the docs. |
| rr-trc-triage-5 | 2026-12-09 | Spent. Arbiter: round 3's triage of the raw attach: the second report site capped, the refusal-record row un-blinded, a detach before the marker marked `before_ready`, the shared pre-handshake paths left unchanged. |
| rr-trc-m1-1 | 2026-12-09 | Operator: a refused raw-attach handshake prints a record on stderr and exits 255. [§](#rr-trc-m1-1--a-refused-raw-handshake-exits-255-with-a-record) |
| rr-herdr-plan-2 | 2026-12-08 | Arbiter: the client-side raw attach is accepted as scoped: test-client only, no wire or invariant change, refused when stdout is a terminal. [§](#rr-herdr-plan-2--the-client-side-raw-attachs-scope) |
| rr-herdr-plan-1 | 2026-12-08 | Operator: raw attach for program-to-program use is built client-side now; the wire option waits for its trigger. [§](#rr-herdr-plan-1--client-side-raw-attach-now-the-wire-option-on-trigger) |

### rr-trc-m1-1 — a refused raw handshake exits 255 with a record

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** When the guest refuses the raw attach's handshake (no `stty`, `stty` failed, `sh` never started, no marker), what does a runner that reads exit codes see?
- **Decision:** A record on stderr naming `refused`, the reason, and the session's own exit status when there was one; the attach exits 255, the status `attach` documents for a session that ended without the program's.
- **Why:** Exiting 1 with no record could not be told apart from a program that ran and exited 1.
- **Supersedes:** none

### rr-herdr-plan-2 — the client-side raw attach's scope

- **Date:** 2026-12-08
- **Decided by:** arbiter
- **Status:** in force
- **Question:** What does the client-side raw attach include, and what must it not touch?
- **Decision:** `sandbox attach --raw` in `proxenos-test-client` only: the program runs behind an `sh`/`stty raw -echo` handshake with a per-run marker; no input is sent until the marker arrives; the marker is stripped however the output is split; no 0x04 at stdin's end; the exit record goes to stderr; a guest without `sh` or `stty` is refused by name; `--raw` is refused when stdout is a terminal. No proto field, daemon, guest or invariant change.
- **Why:** It covers the one consumer with no permanent mechanism, and keeping unfiltered guest output off a person's screen keeps the output filter's protection where people read.
- **Supersedes:** none

### rr-herdr-plan-1 — client-side raw attach now, the wire option on trigger

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** A program that speaks as soon as an attach opens loses its first bytes to the guest terminal's cooked mode. Fix it with a wire option on PTY attach, or on the client side?
- **Decision:** On the client side now, in the test-client. The wire option (a raw field on the attach and exec requests) is deferred as future 0328, triggered by an integration that uses attach as a program-to-program transport being shipped or documented, or by a second such consumer.
- **Why:** The wire option is permanent protocol surface for one internal consumer; the client-side handshake covers that consumer without any.
- **Supersedes:** none
