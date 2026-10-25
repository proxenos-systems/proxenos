# future/0219 — Relays and entitlement services need a ring that takes every merge

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** none. It shapes the T8 free-tier PRD and every later relay
> deployment; the beta ring (release-readiness R3, one separate relay box,
> the operator's Q1 ruling B0a of 2026-10-12) ships without it.
> **Related:** [`0057`](0057-entitlement-deployment-rings.md) (the ring
> model this extends: a ring is `{issuer keypair, entitlementd, relay set, app
> build}`, separated structurally; its "pre-release" ring is ring 0 below);
> [`0190`](0190-a-free-relay-tier-design-input.md) (the free tier ring 1
> becomes); [ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> (the comp rail and no admin HTTP surface);
> [`0188`](0188-the-relays-default-journal-records-client-addresses.md) and
> [`0189`](0189-the-entitlement-service-logs-each-roots-voucher-fetches.md)
> (the privacy items that apply once outsiders use a ring);
> `docs/beta/README.md` on `release-readiness/beta-2` (the tester ring);
> `docs/prds/release-readiness/README.md` §Rings and §T8.

## The operator's direction (2026-10-12)

Three fully separate rings of hosted services (relays and the entitlement
service), each with its own box, mesh root and entitlement database:

1. **Ring 0, integration.** Every merge to `main` deploys here, and
   integration tests run against a real mesh. Nobody outside depends on it,
   so breaking it is the point.
2. **Ring 1, testers.** Only builds that passed ring 0 are promoted here.
   Ring 1 later becomes the free tier: free relays are testing-grade, with a hard
   bandwidth budget and a lower SLA (the 2026-10-01 direction).
3. **Ring 2, paid production.** Waits until the public release.

## What exists today

The beta ring from release-readiness R3 (`docs/beta/`, on the beta branch) is the first piece of
ring 1: a beta relay on its own box (B0a, not a second address on the house
relay) and a beta entitlement project. There is no ring 0: no deploy-on-merge
job, no ring-0 box and no mesh-level integration suite that runs against
hosted services.

## What this needs (hypotheses until built)

- `0057`'s rules hold for every ring, ring 0 included: each ring pins only its
  own issuer, so a ring-0 voucher is structurally unverifiable elsewhere; CI
  fixtures ride ring 0's issuer with NO store rows, so a pipeline never holds
  a `comp add` credential (ADR 0028's declined admin surface, arriving as "CI
  has SSH"); and `0057`'s P15 is a prerequisite: automating relay deploys
  without load-time `issuer_pubs` validation automates a silent fleet-wide
  outage.

- A ring-0 box contract: what Proxenos asserts about the host (ports, TLS,
  the unit), stated in-repo, with the infrastructure itself kept out of this
  repo.
- A deploy-on-merge job and a promotion step from ring 0 to ring 1, gated on
  ring 0's integration results.
- A real-mesh integration suite that runs against ring 0 and reports to the
  merge (which seats, which test mesh, and how long it may take are open).
- Turning ring 1 into the free tier is a migration, not a rename: today's
  beta relay is a full agora (snapshot and coordinator), while the free tier
  as ruled (decision 12, 2026-10-02) is stateless relay-only boxes. And once
  outsiders depend on ring 1 it carries production duties: change control
  and the privacy items above.

## The house fleet: PROD now, ring 1 later

The operator ruled 2026-10-12 that the release-readiness PRD stands for the
beta: the house fleet rides PROD (W3 re-roots it there), and the tester ring
keeps its own test mesh. Once ring 1 is real, the house fleet moves to it, so
the operator runs what testers run. That move is a later re-root the operator
is comfortable with; it gets its own ceremony plan and never rides W2 or W3.

## Close

This closes when ring 0 exists and a merge to `main` has deployed there and
passed its integration suite, with the run recorded.
