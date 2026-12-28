| Id | Date | Decision |
|---|---|---|
| rr-operator-ssh-dial-kind-1 | 2026-12-27 | Operator: the text on `dial_kind` says that an SSH stream that waited for the peer's one shared dial counts as `cold`. [§](#rr-operator-ssh-dial-kind-1--a-stream-that-waited-for-a-shared-dial-is-cold) |

### rr-operator-ssh-dial-kind-1 — a stream that waited for a shared dial is cold

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Since #1098, SSH requests that come while a connection to the peer is being dialed wait for that one dial, and each of their streams is recorded as `cold`. The text on the audit field `dial_kind`, in `invariants.md` and in `audit_events.proto`, leaves this case out. Is it to be named there?
- **Decision:** Yes, with the words shown, the same in both places: a connection was dialed for the stream, alone or shared with others that waited for the same dial.
- **Why:** The operator gave no reason. The reason shown: the text then says what the code does. No field and no value of the audit log changes.
- **Supersedes:** none
