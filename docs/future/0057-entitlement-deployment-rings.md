# future/0057 — entitlement deployment rings: pre-release, beta, and production

> **Status:** Resolved
> **Kind:** design-input
> **Blocking:** **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking (one entitlement deployment, one house comp row, no pipeline),
> becoming blocking at the FIRST of: a pre-release entitlementd, an automated
> relay/entitlementd deploy, or a TestFlight build; the beta is a TestFlight
> build. Decision = a RING is `{issuer keypair, entitlementd, relay set, app
> build}`, and separation between rings is structural at every layer rather than
> policy-enforced: a ring's voucher cannot verify on another ring's relays (they
> never pinned that issuer), and its rows cannot redeem on another ring's
> service (byzantion/10 P6's environment scoping). CI fixtures ride a ring's
> issuer with NO store rows; TestFlight testers ride it with real ones. The
> reason to record it now is that the obvious shortcut — `comp add` from CI —
> hands automation a credential granting entitlement to arbitrary roots, which
> is the admin surface ADR 0028 declined, arriving as "CI has SSH".
> **Resolved:** release-readiness W2b (2026-11-15) — the beta ring, built at W2,
> runs apart from production, and production refused a beta-issued voucher at its
> issuer check; close text in the PRD, §Close texts, 2026-12-12 block.

## Background

The `comp` rail (ADR 0028) is the operator's granting mechanism: an on-box CLI
writing the subscription store directly, with no admin HTTP surface, because
"a network admin surface for the granting mechanism would be an attack surface
for the granting mechanism". Its security property is that writing a grant
requires shell on the entitlement host — and anyone with shell there already
holds the issuer signing key and can mint vouchers for any root without
touching the store. The CLI therefore confers nothing a host compromise does
not already confer.

The ADR also chose the comp rail over a relay-side allowlist for the operator's
OWN fleet, so decision 7's "no exempt path and no universal key" is literally
true rather than true-with-an-asterisk: the house fleet's access is a visible,
revocable table row rather than a second admission branch.

Both hold. What neither anticipated is a **second deployment** — and the two
forms that takes (a CI pipeline, and a beta ring) pull in the same direction.

## The problem

Under pipeline pressure, `comp` stops being one mechanism and becomes three
wearing one name:

1. **A grant** — goodwill, beta invite, a support make-good. A *commercial*
   decision: named recipient, human sign-off, long-lived, rare, reviewed.
2. **A fixture** — a test mesh standing up against a pre-release deployment. An
   *operational* artifact: machine-created, short-lived, high-volume, wants to
   be auto-reaped and invisible.
3. **House infrastructure access** — the standing production fleet. Long-lived
   like a grant, but with no recipient and no commercial decision; it is us.

(1) and (2) have opposite lifecycle requirements, and one table cannot hold
both postures: the weaker one wins, because "trivial to create" is what a
pipeline needs. Three consequences, in increasing order of cost:

- **`comp list` stops being visibility.** It is already only nominally visible
  — a manual CLI invocation, with no startup log and no periodic assertion
  behind it. Fill it with machine-generated fixtures and the grants that matter
  are buried.
- **The granting lever becomes an automation dependency.** CI that can run
  `comp add` holds a credential granting entitlement to arbitrary roots. The
  on-box property is gone in practice even though the CLI never moved.
- **Comp rows are the one environment-blind row class.** byzantion/10 (audit
  P6) scoped `app_store` rows to the deployment's configured Apple environment
  and exempted comp rows, correctly — they carry no environment and are the
  operator's record, not Apple's. In a multi-deployment world that exemption is
  the hole: restore a production store into staging, or promote a staging store
  to production, and comp rows redeem identically in both. The `app_store` rail
  is structurally protected from exactly this; the comp rail is not.

## The decision: rings

**A ring is `{issuer keypair, entitlementd, relay set, app build}`.** Separation
between rings is structural at every layer, not policy-enforced:

- **Voucher layer.** `[relay.entitlement] issuer_pubs` is plural and pins
  WHATEVER issuer the operator trusts — the property that makes a self-hosted
  relay the sovereign twin of the managed tier (`invariants.md`,
  byzantion/10.2). A ring's relays pin that ring's issuer; production is never
  told a pre-release key. A pre-release voucher is therefore *structurally
  incapable* of entitling on production — not blocked by a check on a row that
  a restore or a promotion can carry across, but unverifiable, because
  production has never heard of the key that signed it.
- **Row layer.** A ring's entitlementd runs its own Apple environment. Since
  P6, `environment` is enforced at redemption and not merely recorded, so a
  ring's rows cannot redeem on another ring's service even if the stores are
  ever merged, restored across, or promoted.

Two different riders use a ring, and the distinction matters:

**CI fixtures ride the issuer with no store rows.** Testing entitlementd's own
decision logic wants a disposable store, not shared grants — already how
`tests/entitlementd.rs` works (a `TempDir` per harness). Testing mesh/relay
behaviour against a real gate wants a *voucher*, and the local twin already
injects one directly (`relay_auth.set(Some(voucher))`). Neither wants a row in
a long-lived table, and vouchers reap themselves — 7 days issued against a
30-day format ceiling — so there is no cleanup job to forget and nothing to
leak into a promoted store.

**TestFlight testers ride it with real rows, and that is the point.** They make
genuine purchases against the beta ring's entitlementd, so they exercise
`/v1/subscribe`, the JWS chain verification, the notification fold, the rebind
bookkeeping and the environment scope — continuously, on every build, before
production sees any of it. **This closes a gap the house comp row cannot**: a
comp-backed fetch canaries the voucher→relay half (issuer pin, mint, fetch,
verify, slot admission — which is the half most likely to break at a flip) and
is blind to the Apple rail entirely, because its row never came from a
purchase. It also needs no grants at all: TestFlight IAP is Sandbox, so it is
free, and sandbox renewals are accelerated (a month ≈ 5 minutes), which turns
the lapse/renew/refund arms from a hand-driven rehearsal into something that
runs in minutes.

That leaves `comp` as ONE mechanism — commercial grants — plus one standing
exception for the house fleet, which is roughly what ADR 0028 already says, now
with a stated reason the pipeline will not erode it.

## Two prerequisites already landed, and two decisions still open

byzantion/10's audit fixes turn out to be load-bearing for this, which is a
reasonable sign they had the right shape:

- **P6 is the Apple half of the ring boundary.** TestFlight transactions carry
  `environment: "Sandbox"`. Before P6 that was recorded and unenforced at
  redemption, so a sandbox row reaching a production store kept minting
  paid-tier vouchers indefinitely — off a free subscription renewing every five
  minutes.
- **P7 is the phone half.** With a distinct bundle id (below), the TestFlight
  app has its own keychain and therefore no SE root. Without P7's guard the
  first StoreKit delivery on that install would MINT one and bind the tester's
  subscription to a root nobody performed a ceremony for. With it, the bind
  refuses and the tester is told to create a root — the correct onboarding.

Still open, and both want deciding before the first beta build:

**The bundle id is load-bearing, and the wrong choice is a silent footgun.**
Same bundle id means TestFlight *replaces* the App Store build and inherits its
keychain — so installing the beta silently moves a tester's PRODUCTION mesh root
onto the pre-release ring, with their real mesh's transit following it. A
distinct bundle id gives a separate keychain, a separate SE root, a separate
ASC record and its own sandbox Server-Notifications URL, so the beta mesh is
genuinely separate. Recommended: distinct. This lands next to
[`future/0041`](0041-phone-app-packaging-and-third-party-surfacing.md)'s open
"one phone app or two" question and the two probably want deciding together.

**The app's entitlement origin needs two BUILDS, never a toggle.**
`ios/tools/assert-bounded-egress.sh` check 4 asserts exactly one `https://`
literal and no `var baseURL`, and that invariant is correct — a
runtime-settable entitlement origin is a phishing primitive. Two rings
therefore means two builds, each with one immutable constant (a build
configuration or a value injected at build time). That requires teaching check
4 about per-configuration constants — and that is precisely the change class
that produced audit finding P23, where an assert was adjusted and quietly
stopped being able to fire. Any edit there needs the same both-directions
verification P23's fix carried: prove the check FAILS on an injected violation,
not merely that it passes.

## What this implies for work already planned

- **It upgrades the audit's P15 from hardening to prerequisite.** Once relay
  deploys are automated, a malformed `issuer_pubs` pin is something a pipeline
  PUSHES; today an unparseable pin denies every voucher fleet-wide while
  startup logs success. Automating relay config without load-time pin
  validation is automating a silent fleet-wide outage.
- **Multi-issuer needs a test.** `verify_voucher` already walks the pinned set,
  but nothing exercises the property every ring boundary rests on: two issuers,
  each pinned on a different relay, and a voucher minted by one refused by the
  other. Landing with P15.

## Revisit triggers

- The first pre-release entitlementd, the first automated entitlementd/relay
  deploy, or the first TestFlight build — whichever comes first. That is when
  the ring model has to be executed rather than recorded.
- A real customer comp beyond the house row: at that point `comp list`'s
  signal-to-noise matters, and whether grants want a recipient/reason field
  becomes live rather than hypothetical.
- The deploy-on-merge ring (the "pre-release" ring above, run as ring 0 of the
  operator's three-ring direction of 2026-10-12): see
  [`future/0219`](0219-relays-and-entitlement-services-need-a-ring-that-takes-every-merge.md).
- Any proposal to add an admin HTTP surface to the comp rail. This note is the
  standing counter-argument: whatever wanted it is probably a fixture, and
  fixtures do not belong in the store.
