| Id | Date | Decision |
|---|---|---|
| rr-operator-1066-texts-1 | 2026-12-24 | Operator: a live terminal also ends when its right cannot be checked again, and two texts say so. [§](#rr-operator-1066-texts-1--a-terminal-ends-when-its-right-cannot-be-checked) |
| rr-attach-revoke-7 | 2026-12-24 | Spent. Arbiter: the ssh door's wait to send its OK is fixed in this pull request too, in a commit of its own, and a dial cut off there gets no closed frame, because the switch was never complete. |
| rr-attach-revoke-4 | 2026-12-24 | Operator: a revoke or an expiry of its `SandboxExec` ends a live terminal, and the invariants say what that stops and what it does not. [§](#rr-attach-revoke-4--a-revoke-ends-a-live-terminal) |

### rr-operator-1066-texts-1 — a terminal ends when its right cannot be checked

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** When proxd cannot read its database or write its audit log at a re-check, it ends the live terminals that it is checking,
  although nothing was revoked. Should it, or should it try again first? And what do `CLAUDE.md` and `proto/ipc.proto` say about a live
  terminal that ends?
- **Decision:** It ends them, as it ends ssh sessions. The changed words for `CLAUDE.md`'s line on PTY attach and for the comment on
  `AttachServerFrame` in `proto/ipc.proto` are approved.
- **Why:** The reasons shown: proxd does not go on under a right that it cannot check, and trying again first would let typing go on for up
  to about 15 seconds under such a right. The cost is known: a terminal cannot be reattached, so unsaved work in it is lost.
- **Supersedes:** none

### rr-attach-revoke-4 — a revoke ends a live terminal

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** A live terminal went on after its `SandboxExec` was revoked or had expired (`owed/release-readiness/t13/219`). What should a
  refusal do to it, and what do the invariants say?
- **Decision:** proxd checks the right again after every revocation and at its expiry. On a refusal it takes no more input, sends no more
  output, closes the connection and sends the hang-up, with no change to the protocol. The words for it are approved for the invariants' rule
  on PTY attach. They also say what goes on: input already taken, a program that ignores the hang-up, and a command that was already started.
- **Why:** An earlier wording said that a refusal hangs the terminal up. That is not true while the program leaves input unread, because the
  hang-up waits behind that input.
- **Supersedes:** none
