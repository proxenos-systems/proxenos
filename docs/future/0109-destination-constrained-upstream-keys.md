# future/0109 — destination-constrained keys in the operator's agent cannot sign through the broker

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A key added to the operator's agent with a
> destination constraint (`ssh-add -h user@host …`, OpenSSH ≥ 8.9) is
> LISTED by the broker (the identities answer filters by grant coverage,
> and OpenSSH's agent lists constrained keys to an unbound client) but
> its `SIGN_REQUEST` is refused by the operator's agent: `ssh-agent.c`'s
> `process_sign_request2` refuses "use of destination-constrained key to
> sign on unbound connection", because the broker never forwards the
> sandbox's `session-bind@openssh.com` upstream — it verifies the bind
> itself, answers the sandbox locally, and (in gortyn/3.2's door) holds one
> upstream connection per sandbox client connection on which no bind is
> ever forwarded. The sandbox sees
> `SSH_AGENT_FAILURE` (5); the broker records `upstream_failed` /
> `upstream_refused`; the operator's audit shows a covered key whose
> signature the operator's own agent declined. Fail-closed in every case,
> and no key the operator did NOT constrain is affected — but an operator
> who uses destination constraints as their own policy layer finds the
> brokered socket cannot use those keys at all.
> **Trigger:** an operator with `ssh-add -h` keys in the gortyn/3.4
> dogfood, or an `upstream_refused` row on a covered key from a real
> agent.

## Shape of the fix (documented, not built; its consumer, the 3.2 door, exists)

Replay the VERIFIED bind upstream on the same connection that carries
the sign request:

- `VerifiedBind` keeps the bind's host-key blob and signature bytes beside
  the fingerprint and session id it keeps today (both are already
  verified; nothing new is trusted).
- `Forward` gains a PREAMBLE: when the connection has a verified bind, the
  bytes the daemon writes upstream are the sandbox's own bind frame
  (re-encoded from the kept fields with `is_forwarding = 0`) followed by
  the `SIGN_REQUEST`; the upstream's reply to the bind (`SUCCESS`, or
  `EXTENSION_FAILURE` from an agent that predates session-bind) is
  consumed before the sign response is read — `RelayPending` grows a
  two-step state.
- The daemon door already keeps one upstream connection per SANDBOX
  connection rather than per request (as built at gortyn/3.2), so the
  bind's effect would persist for the sign that follows; the `identities`
  request needs no preamble (constrained keys list unbound).

What this does NOT change: the sandbox's bind is still verified by the
broker first (an unverified bind is never replayed), the forwarding
taint still refuses everything after a forwarding bind, and the
operator's agent still applies its own destination constraint on top —
the broker's grant check and the agent's constraint compose; neither
substitutes for the other.
