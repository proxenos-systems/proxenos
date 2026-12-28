# owed/release-readiness/t13/191 — a silent connection that recovers while a new one is dialed is closed with the streams on it

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, the local review of the PR for t13/23; read in the code, not run

## The gap

A seat keeps one connection to another seat for ssh, and one for SSH-agent requests. When a request finds that
connection silent for 10 seconds, the seat dials a new one, and closes the old one when the new one registers
(`crates/proxenos-mesh/src/supervisor.rs`, `select_dialed_ssh` and `select_dialed_agent`). Until then the old one
stays registered and new requests may use it.

If the old connection recovers during that dial, a new request can be accepted on it. The registration still closes it,
with every stream on it, the new one and the older ones. It checks only that this is the connection that was silent,
not whether the connection has received anything since.

## Bounds

- ssh leg: up to 30 seconds, or about 60 when the request waited behind a dial that failed (since #1098). On main since t13/12.
- Agent leg: 30 seconds when the peer's one dial succeeds, up to about 60 when it fails and a waiting request then dials
  by itself. New with the PR for t13/23: before it, this leg replaced the connection only after a stream failed to open.
- Beside it, on the agent leg: a request that arrives during the dial can wait on the old connection before it joins the
  dial: 10 seconds when nothing is heard on it, up to 30 when it is heard but opens no stream.
- What is lost: the ssh sessions or agent streams on that connection. Nothing wrong is granted, sent or stored, and the
  next request uses the new connection.
- Beside it, in the log only: when a request's second connection is silent too, the line still says "dialing fresh"
  (`crates/proxenos-mesh/src/ssh.rs`, `wait_heard`), but the request ends there and nothing is dialed.
- Beside it, in the log only, on the agent leg: the warning for that request says "a second cached agent connection did
  not answer" (`crates/proxenos-mesh/src/ssh_agent.rs`, `reuse`). It does not say why: silence, a stream that did not
  open, or a connection that failed or closed before the decision. Found by the second review of #1015.

## Candidate fix

None settled. The open question: what is a connection worth that was heard again after it was judged silent? Its receive
count could be kept from that moment and compared at the registration. But a dead path can also receive datagrams
(t13/12), so the count alone does not prove that the connection works.
