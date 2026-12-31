# owed/release-readiness/t13/83 — adding a mesh member needs that member's private keys on the composing machine

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Tester onboarding beyond the operator and the first testers the operator sets up by
> hand (rr-compose-path-1). No longer provisional: rr-compose-q8-1 (2026-11-13) held it with no end
> date until the join design had a size, and rr-compose-q8-3 then set an end (phone-side compose's
> first slice, adding a Proxenos relay and its coordinator from the phone, and a phone-driven add
> on a managed relay with no by-hand file or config step, both shipped), which rr-hold-3 reopened
> and rr-hold-4 then settled (below). Grants, meshes with no relay and a Windows install path
> (rr-windows-join-1) are not conditions. The hold stays in force until the phone's first slice and
> the join path with its by-hand copy have both shipped; it ends without the relay's submission
> door (where a mesh member submits a new member list to the relay), which continues as its own
> track and does not gate onboarding (rr-hold-4, 2026-11-15, which supersedes rr-hold-3's deferral
> to the door's first-run report and the end point rr-join-q3-1 restated on 2026-11-14). Not a Gate
> BETA criterion; does not gate W3. The separate gate on outside testers (DIST-13) is not changed
> by rr-hold-4.
> *2026-12-31: both halves of the hold are on main: the phone's first slice (#1196) and the join path
> (#856, #1165, #1172, #1176, #1186). The hold ends with the first builds of LLM Root Beta and of
> proxd that hold them.*
> **Filed:** 2026-11-11 — proxenos-cf, from the operator's ruling rr-compose-path-1 of 2026-11-11
> and the arbiter's reading of the code at beta-2 `bcd2b08d`; number assigned by proxenos-cf

## The requirement

A member can be added to a mesh snapshot without that member's private keys on any composing
machine: the composer takes the member's public identity (transport endpoint id, and a
capability public key where the member needs one) and nothing secret.

## The gap

- **A mesh that uses a paid relay must list the relay's coordinator as a member of its own
  snapshot.** Membership is symmetric admission: the seat's own hook must admit agora, so a
  tenant snapshot names the coordinator as an ordinary member. A voucher alone is not enough
  (`docs/prds/byzantion/phase-10-billing-and-subscription.md:1382-1385`; the test
  `two_meshes_fill_isolated_slots_and_cross_slot_is_refused` states it). Hosted mode refuses to
  start without a coordinator (`crates/proxenos-agora/src/lib.rs:106-117`).
- **The only composer of new members needs their secret files.** `mesh-root compose-request
  --new <name>` demands `--mint` (generate fresh keys on the composing machine) or `--adopt`
  (use keys already copied there) (`spikes/iroh-mesh/src/compose_keys.rs:85-91`, `:144-160`, at
  beta-2 `bcd2b08d`). No path takes public values alone.
- **No other composer adds members.** The desktop app's composer
  (`app/src-tauri/src/ceremony.rs`) never emits a new member. The phone composes nothing, by a
  search of the iOS sources, not a full read; the design session confirms it first.

So an outside tester's mesh cannot name the beta relay's coordinator (agora-beta) without a
private key that lives only on the relay; and adding any running seat copies its private keys to
the composing machine.

*2026-12-31: several statements above are no longer true of a tester's mesh. LLM Root takes a new
machine by the public values that `proxd identity` prints (#1176), and LLM Root Beta adds the
managed relay's coordinator with no capability key (#1196). So neither needs a private key on
another machine. Still true: the desktop app's composer adds no member, and `mesh-root
compose-request --new` makes the new member's secret files or needs them there. That tool is used
for our own meshes and ships in no download.*

## What is owed

1. **End state: phone-side compose** — add a member by its public identity (the relay's
   coordinator included), create a first mesh, and default grants; iOS first, the Android root
   app kept in step. A design session after W3, plan first (rr-compose-path-1, item 1).
   *2026-11-11: the design runs in parallel with W2 and W3 and produces a PRD (operator ruling
   rr-compose-path-2). 2026-11-13: adding a machine moves to the join design (rr-compose-scope-1),
   where a new machine makes its own capability key (rr-compose-q10-1).*
   *2026-12-31: built: adding a machine and the managed relay's coordinator by public identity, and
   a first mesh made on the phone. Not built: default grants, now `owed/release-readiness/t13/232`.
   A request made on the phone changes no grant. There is no Android app yet.*
2. **Interim, conditional:** a `mesh-root` compose option that takes public values, built ONLY if
   the design plan's size says onboarding would otherwise wait too long (item 4).
   *2026-11-13: not built (operator ruling rr-compose-q8-2): a hand-held outside tester's key
   step is done by hand on their own machine in that session.*

## Related

- `owed/release-readiness/t13/64` (PRD DIST-2): the beta relays this dependency is tracked
  against.
- Operator rulings rr-compose-path-1, -path-2, -q8-1, -q8-2, -q8-3, -scope-1, -q10-1, rr-windows-join-1, rr-hold-3 and rr-hold-4 (the rulings ledger and its fragments).
