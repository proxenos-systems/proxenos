# owed/release-readiness/t13/107 — two beta steps of the US move are not shown

> **Status:** Accepted
> **Kind:** deferred-feature
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate BETA, outside distribution: before the first distribution outside the PBC (the operator's pick of 2026-11-27)
> **Filed:** 2026-11-27 — docs-lane-j, from the operator's pick of that date; number assigned by the orchestrator
> **Accepted:** rr-operator-177-180, and this item's notes of 2026-12-26 — the first step is dropped by the operator, since the app has no built-in set of managed relays; the second is a relay's live setting, shown by reads on the hosts

## The gap

`owed/release-readiness/t13/64`'s 2026-11-27 note records two of its beta
steps as not shown:

- **The app's default managed-relay set names the US relays.** The daemon's
  built-in default suffix is production's
  (`crates/proxenos-daemon/src/entitlement.rs:48`). The beta seat-config
  template sets the beta suffix (`docs/beta/seat-config.toml:17`) and the US
  relay (`:24`). No built-in default naming the US beta relay was found.
- **The US relays carry the entitlement host's voucher-issuer pin.** No record
  states the pin.

## What is owed

Before the first distribution outside the PBC, each of the two steps is shown,
built, or dropped by the operator.

*2026-12-26: the first step is dropped (rr-operator-177-180). The app has no built-in set of managed
relays, and none is planned for the beta: a seat's relays come from the member list that the phone
signs, and relay names are never compiled in (`crates/proxenos-daemon/src/config.rs:211-217`). A
tester's seat gets the beta's entitlement address, relay suffix and coordinator from
`docs/beta/seat-config.toml`, which the setup session adds by hand (`docs/beta/operator-runbook.md`,
Part E, step 6) and a test keeps loadable (`beta_ring_seat_template_parses`). Whether a build should
bring these values itself is a question for when testers join without a guide.*

*2026-12-26: the second step is shown. The beta relay pins one issuer, and the public key file on the
beta entitlement host has the same key id; both were read on the hosts that day. That the service
signs with the matching key is shown by the seats that the relay admits.*

*2026-12-29: `proxd join` knows the beta relays now (rr-operator-3511). It saves their entitlement
address and suffix, or prints them. The template keeps the same values. This answers the question at
the end of the first note.*

*2026-12-29: still true of the first note: the app has no built-in set of managed relays, and a seat's relays
come from the member list that the phone signs. No longer true: that a tester's seat gets the entitlement
address and the relay suffix from the template. `proxd` has them built in, and `proxd join` saves or prints them.
The coordinator still comes from the template.*

*2026-12-30: LLM Root Beta's join file names the coordinator, so a mesh that took the managed relay on the
phone needs nothing from the template, and Part E has no lines to add by hand any more. That app has
the relay and its coordinator built in; proxd and the desktop app still have no managed relay's name
built in.*
