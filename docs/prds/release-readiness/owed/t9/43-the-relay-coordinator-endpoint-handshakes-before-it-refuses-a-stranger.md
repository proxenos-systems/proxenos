# owed/release-readiness/t9/43 — the relay's coordinator endpoint completes a stranger's handshake before it refuses it

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it).
> Its fix is the per-source connection cap in the transport the operator ruled for the relay's
> submission door (rr-join-r2-flood-1), which covers this endpoint too.
> **Filed:** 2026-11-16 — rr-docs-lane-f, from the relay-door builder's reading of the transport
> at `184dd739`, routed by the arbiter; number assigned by proxenos-cf

Anchors: origin/main `79b62f7e`.

## The gap

The coordinator endpoint that relay boxes run today (the hosted agora binds it through
`bind_endpoint_view`, `crates/proxenos-agora/src/lib.rs:444`, which installs
`AdmissionHook::with_view`, `crates/proxenos-mesh/src/endpoint.rs:75`) refuses a stranger only
after the handshake: the hook's `after_handshake` (`crates/proxenos-ipc/src/transport.rs:425-446`;
the membership lookup at :434 and the `Reject` at :439-442) is where an endpoint not in the
membership view is rejected. The accept loop (`:845-855`) takes each incoming connection straight
into a handshake, and the only bound ahead of the refusal is `MAX_INFLIGHT_HANDSHAKES = 64`
(`:452`), concurrent handshakes across all sources.

So a stranger costs the relay a full handshake before it is turned away, and nothing in this code
limits one source's share of the 64 handshake slots. This is the relay-door builder's reading of
the code, not a measurement on this endpoint; that builder measured a slot-holding flood at the
submission door, which is a different bound (the door's own connection slots). The free relay
tier's design (`t8-free-relay-tier.md` §threat 2) bounds connection floods at that tier's relay
with a per-IP nftables rate meter (N13b, in that tier's box contract, its rate still a hypothesis):
a limit on a source's connection rate at the relay, designed for the free box, not for this
endpoint. Nothing here establishes a meter on this endpoint's port on the relay boxes running
today.

## What is owed

The per-source cap of rr-join-r2-flood-1 applied to this endpoint: refusal before the handshake
by validated source address, counting live connections only, with a test that proves one source
cannot take every handshake slot.

The ruling names its own limits, and closing this item states them as residuals: the cap applies
to direct paths only, so a stranger reaching the endpoint over a relayed path is not covered, and a
flood from many source addresses still defeats it.

## Related

- Operator ruling rr-join-r2-flood-1 (the rulings ledger).
