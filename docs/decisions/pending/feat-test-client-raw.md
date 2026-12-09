| Id | Date | Decision |
|---|---|---|
| rr-herdr-plan-2 | 2026-12-08 | Arbiter: the client-side raw attach is accepted as scoped: test-client only, no wire or invariant change, refused when stdout is a terminal. [§](#rr-herdr-plan-2--the-client-side-raw-attachs-scope) |
| rr-herdr-plan-1 | 2026-12-08 | Operator: raw attach for program-to-program use is built client-side now; the wire option waits for its trigger. [§](#rr-herdr-plan-1--client-side-raw-attach-now-the-wire-option-on-trigger) |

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
