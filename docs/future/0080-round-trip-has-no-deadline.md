# future/0080 — `round_trip` has no deadline, and two session paths await one under the lock

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing. It needs a daemon that accepts a connection and then
> never answers — a hang, not a crash, and not a state any shipped daemon
> reaches on its own.
> **First flagged:** repo-correctness hardening (2026-08-19), Group F's R38 work,
> which named the fact in a test helper; raised there, out of that group's scope.
> **Owner:** founder

## Shape

`DaemonSession::round_trip` (`app/src-tauri/src/daemon.rs:75`) is a bare
`send` → `recv` with no wall-clock budget of any kind. A peer that accepts the
connection and then writes nothing leaves the `recv` pending forever.

Two session paths await one while holding the session mutex:

- `connect_into` — after a successful connect it does `slot.replace(session)` and
  *then* closes the session it replaced. The new session is already in the slot,
  so the connect itself is safe; what is not bounded is the best-effort
  `CloseSession` to the OLD peer, which runs under the lock the caller holds
  across the whole operation.
- `daemon_disconnect` — takes the session out of the slot and round-trips
  `CloseSession` under the same lock.

Every other session-scoped command queues behind that mutex. The UI does not
deadlock outright; it simply stops making progress on anything that needs the
session, with no error, no timeout, and no log.

## Why it is low, and why it is still worth a bound

The trigger is a daemon that is up, accepting, and mute. A crashed daemon closes
the socket and the `recv` fails fast; a busy one still answers. There is no known
path that reaches this in normal operation — and in `connect_into` the *stale*
peer is by definition one that has already been replaced, so the most likely
version of the peer is one that has gone away, which fails rather than hangs.

It is worth bounding anyway because the presentation is the worst kind: the
operator's mental model ("the daemon is running") stays correct while nothing
works, and there is no recovery short of restarting the app. Group F already
had to design around it — its regression tests use a stub that accepts and
immediately drops the connection specifically so a pre-fix failure surfaces as a
failed assert rather than "a 6-minute nextest hang", and the helper's doc says
so in as many words.

Fix shape: a `tokio::time::timeout` inside `round_trip` with an error naming the
RPC. Separately worth deciding whether either `CloseSession` needs to be awaited
under the mutex at all — in `connect_into` the replacement is already live, so it
could be handed to a detached task.
