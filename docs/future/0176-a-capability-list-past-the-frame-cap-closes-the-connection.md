# future/0176 — A capability list past the IPC frame cap closes the connection

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking; `--scope session` and `--scope user:live`
> answer while the live user-bound rows stay small. `cap list --scope user`
> returns every row the owner has ever held, revoked ones included, and every
> owner session mints 7 rows that are never pruned (57,273 rows on a dogfood
> seat at gortyn/4.4, the reason `user:live` exists). Once the encoded
> `ListCapabilitiesResponse` passes `MAX_FRAME_BYTES` (16 MiB), the daemon's
> `conn.send` fails with `FrameTooLarge`, `handle_list_capabilities`
> propagates it with `?`, and the connection handler ends: the client sees
> only "daemon closed connection while awaiting ListCapabilities response",
> and the daemon logs a WARN. Any response that grows with history fails the
> same way.
> **Trigger:** the next consumer of the `user` scope, or any other RPC whose
> response grows with history (sandbox lists with `include_terminated`).
> **Related:** [future/0175](0175-a-session-bound-capability-outlives-a-daemon-crash.md),
> `proxenos-ipc/src/codec.rs` (`MAX_FRAME_BYTES`),
> `handle_list_capabilities` in `proxenos-kernel/src/dispatch/capabilities.rs`
> (its doc comment records the 57,273-row measurement).

## Reproduced (2026-10-01, a throwaway daemon)

Reported from the mac-dev selfhost daemon during the PR #459 review;
reproduced without touching it, on a fresh `proxd --backend memory` with its
own state and runtime directories:

1. 300 × `proxenos-test-client cap issue --grant-base64 OgMKAXg=
   --binding user --label <60,000 × "L">` (a `SandboxExec` grant over `x`;
   the large label stands in for row count, 6 s in all).
2. `proxenos-test-client cap list --scope user` → exit 1, `Error: daemon
   closed connection while awaiting ListCapabilities response`.
   `--scope user:live` fails the same way here, since every one of those rows
   is live and user-bound.
3. The daemon log: `connection handler error error=ipc error: frame too
   large: 18378436 bytes (max 16777216 bytes)`.

A fresh daemon without step 1 answers `--scope user` normally.

## The fix it wants

- **Never answer an oversized response by dropping the connection.** A send
  that would exceed the frame cap answers with one of the existing IPC error
  codes and a message that says the response was too large and which scope
  or filter narrows it (the codes are append-only; no new one is needed).
- **Page the list.** An append-only cursor and limit on
  `ListCapabilitiesRequest` (the audit query's `since` + `limit` shape), so
  `user` stays answerable on a seat that has run for a year.
- **Prune or age out revoked session rows**, or stop listing them under
  `user` by default: the owner's 7 per-session rows are most of the volume
  and say only that a session existed, which `session.opened` already
  records.

*Since 2026-12-28 (release-readiness):* an audit read (tags 13 and 96) no
longer fails this way. It ends before the frame is full and says with `more`
that entries follow. The capability list and the sandbox list are as before.
