# owed/release-readiness/t9/59 — the relay door serves one address family per config

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0 (the arbiter's default; not an operator ruling, and the operator may set it).
> **Filed:** 2026-11-17 — rr-join-r2b, from the relay door build, on the arbiter's provisional ruling; number assigned by proxenos-cf

## The gap

The snapshot door binds exactly the one address its config names
(`[relay.entitlement.door] bind`, required, no default). iroh sets
`IPV6_V6ONLY` on every IPv6 socket (netwatch 0.19.3, `udp.rs`, "Avoid
dualstack"; read, not run), so `[::]:443` is not dual-stack. A door therefore
serves one address family. Over IPv4, a joining machine on an IPv6-only
network cannot reach it and falls back to the by-hand copy; over IPv6, the
reverse.

A related obligation on the dialing side: when a relay's name resolves to both
families and its door binds one, the join step must reach the door on the
family it serves (try every resolved address, or only that family), or a
dual-stack joiner that picks the other family first fails although the door
is reachable. That is the join step's to meet (J2b) and the live leg's to
check (R3).

## What is owed

A door that can serve both families: the table takes a list of bind addresses
(each its own socket under `BindAddr`), with a pin that a door bound on both
answers a submitter on each.

## Related

- The relay door build (join-ceremony R2b), its PR's stated limits.
