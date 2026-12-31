# owed/release-readiness/t9/43 — the relay's coordinator endpoint completes a stranger's handshake before it refuses it

> **Status:** Accepted
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None. It was Gate RELEASE (REL-9), closed by the per-source connection cap
> (rr-owed-bulk-1117-1); the operator's ruling below puts a written rule in the cap's place.
> **Filed:** 2026-11-16 — rr-docs-lane-f, from the relay-door builder's reading of the transport
> at `184dd739`, routed by the arbiter; number assigned by proxenos-cf
> **Accepted:** "The close" below, with its bounds — the operator's decision, 2026-12-22
> (rr-t9-43-coordinator-cap-1): the coordinator's cap stays off, and the protection is that a
> hosted box's firewall keeps the coordinator's port closed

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

## Status at the relay door build (2026-11-17): still OPEN

- **Built:** the per-source cap applies to this endpoint, under its own key,
  `[transport] coordinator_per_source_live_conns`, counted apart from the door's
  (rr-door-cap-split-1). With the key absent the coordinator is uncapped (off), as ADR 0028's door
  amendment records, until this item's starvation run is done; the cap is switched on for the
  coordinator only with a measured basis.
- **Measured, not closed:** a starvation run on odin (x86_64, a container, `--network none`) is
  recorded INCONCLUSIVE by the reading frozen before it (rr-door-starvation-odin-result-1). Its
  validity step failed: the member loop waits for each fetch, so the cap-off arm made 24 attempts
  where the reading required 80. By the same frozen thresholds, the cap-off arm's own figures
  (1 failed of 24, p95 0.93 s) did not reach "reproduced" either. The raw figures are in the build's
  record; they are facts, not a verdict. An earlier mac-dev run and a mac-dev smoke did not close
  it either.
- **Owed next:** a run with a changed instrument: the member dials on a fixed cadence, and each
  arm's validity is judged by its duration. Its reading is written first, states that its
  thresholds were set knowing the odin figures, and goes to the arbiter by hash with the instrument.
- **Dialling by relay and directly at once:** Dialling the coordinator by relay and directly at once
  with its cap on is not pinned by a test or a recorded run. The starvation re-run's instrument must
  cover it before the cap is switched on for the coordinator, including the order in which a retried
  first packet arrives by relay before its direct copy.
- **A peer that vanishes, by reading:** with the cap on, a peer that vanishes without closing (a
  crash, a lost network) keeps its address's share until the coordinator's idle timeout ends the
  connection, so several such peers behind one address can hold that address's share for that
  long. The release on an orderly close and on a server-side drop is pinned (S4, S4b); the time a
  release takes after a peer vanishes is not, and the re-run's instrument measures it before the
  cap is switched on.
- **A note from #867's first review round, by reading:** with the coordinator's cap on, a dial that
  offers the coordinator both paths at once can leave a handshake attempt held, uncounted or
  counted, until the library's idle timeout ends it. Nothing leaks, but enough redials at once (after
  a coordinator restart, say) could fill the accept path's in-flight handshakes for that long. It is
  not measured, and it is one more thing the re-run's instrument looks for.
- This item does not claim the starvation fixed.

## The close (2026-12-22)

The run with the changed instrument is done, on odin and on a Mac, valid by the reading frozen
before it (`../../results/transcripts/T9d/starvation-2026-12-22.md`). It supports no share:

- a share of 16 starves members that dial by relay and directly at once, with no flood at all: 36 of
  100 fetches failed on both hosts, because each dial left one of the 64 handshake slots held;
- with the cap off, a flood from one address starves a member that dials directly, and a member that
  dials by relay is served (measured before #1111, see the note of 2026-12-27 below);
- a peer that vanishes keeps its address's share for 30 s.

So the cap is not switched on. A hosted relay box admits no inbound UDP to its coordinator, and that
is now a written rule (`crates/proxenos-agora/README.md`, "Keep the coordinator's port closed"; ADR
0028's door amendment, rule 7). Before that port is opened, or LAN discovery is turned on, the
coordinator needs a measured bound on direct dials.

What stays, and is accepted:

- a stranger's handshake is still completed before the coordinator refuses it, and nothing limits
  one source's share of the coordinator's 64 slots;
- a stranger that comes by relay is not covered by the closed port, nor would the cap have counted
  it;
- a flood from many source addresses was not run, and the cap would not have stopped it; only the
  closed port keeps its direct dials out;
- the rule holds only on a box that follows it.

### The relayed part (2026-12-26)

This part was opened again and is closed. The close above says that a dial by relay is not covered
by the closed port, and that nothing limits one source's share of the 64 slots. The second is now
right for direct dials only. A dial that comes by relay has a share: 4 slots for one endpoint id,
and on a hosted relay 16 for one mesh, with the last 16 kept for a mesh that holds none
(`COORDINATOR_RELAYED_PER_ID`, `COORDINATOR_RELAYED_PER_MESH` and `LAST_SLOTS_FOR_NEW_MESHES`,
`crates/proxenos-ipc/src/transport.rs`). Past it a dial is left unanswered. Pins, in
proxenos-ipc: `one_endpoint_id_holds_no_more_relayed_handshakes_than_its_share`,
`only_a_seats_endpoint_shares_out_its_handshake_slots`,
`one_mesh_holds_no_more_relayed_handshakes_than_its_share` and
`the_last_slots_go_to_meshes_that_hold_none`. In proxenos-agora, over a real relay, that together
they leave room for another mesh: `one_endpoint_over_the_relay_cannot_hold_every_slot` and
`one_mesh_over_the_relay_cannot_hold_every_slot`. For direct dials the close stands as written,
with the closed port.

*2026-12-27:* since #1111, once 48 slots are held, direct dials counted too, a mesh that comes by
relay gets one place at a time: a further dial of it is taken only when it holds none. That a
member that dials by relay is served under a direct flood (the close above) was measured before
this and not again. The rule stands, and the closed port keeps direct dials out.

*2026-12-27:* each of the six is red under a planted fault, by `panoptest run
discriminate-package` on `ce3f3265`, 1 run and 1 failed each (rr-t13-109-slots-2). In the order
above: `20261227-083107Z-95481-000000`, `20261227-083100Z-91032-000000`,
`20261227-083103Z-93481-000000`, `20261227-083110Z-98333-000000`; over a real relay
`20261227-083113Z-1475-000000` and `20261227-083141Z-16843-000000`, both with all three shares
off: they hold the shares together, not one alone.

*2026-12-29:* direct dials together hold at most 48 of the 64 slots there (rr-operator-3559). The
rule stands, and the closed port keeps direct dials out.

## Related

- Operator ruling rr-join-r2-flood-1 (the rulings ledger).
