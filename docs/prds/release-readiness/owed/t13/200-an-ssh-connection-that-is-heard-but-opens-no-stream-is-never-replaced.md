# owed/release-readiness/t13/200 — an ssh connection that is heard but opens no stream is never replaced

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, the review of #1015; read in the code, not run

## The gap

A seat reuses one connection to another seat for its ssh sessions. When a new session cannot open a stream on it, but
the connection has received packets meanwhile, the seat waits 30 seconds and answers "ssh stream open timed out"
(`crates/proxenos-mesh/src/ssh.rs`, `cached_exchange`). It keeps the connection. So every later session to that seat
waits 30 seconds and fails the same way, until the connection closes.

Opening a stream waits only for the other side to allow one more. So "it was heard, it is alive" does not show that the
connection can carry another stream. That permission crosses the link too: with every stream in use on a slow link, it
can come after the 30 seconds.

## Bounds

- On main since t13/12, which brought in the rule that a connection that was heard is never replaced. The
  "heard" row of `a_cached_conn_whose_open_never_completes_is_bounded` holds this behaviour on purpose.
- It needs the other side to allow no new stream while it still sends packets: a leak or a fault there, or 100 ssh
  sessions already open on the connection, the transport's default limit, which nothing in proxd changes. In the
  second case it ends when one of them closes. No case has been seen.
- The SSH-agent leg had the same fault for a few commits of #1015, and replaces the connection there now.
- The seat replaces its cached ssh connection after a host sleep of more than 30 seconds, whatever its state.

## Candidate fix

Unverified: on the stream's open only, treat a connection that has opened none after 30 seconds as one that did not
answer, as the agent leg does. Replacing it closes the ssh sessions still running on it: that cost needs a decision.
With 100 sessions open, a replacement would close 100 working ones, so the fix has to tell the two cases apart.
