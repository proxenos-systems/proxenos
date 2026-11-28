# owed/release-readiness/t13/107 — two beta steps of the US move are not shown

> **Status:** Owed
> **Kind:** deferred-feature
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Gate BETA, outside distribution: before the first distribution outside the PBC (the operator's pick of 2026-11-27)
> **Filed:** 2026-11-27 — docs-lane-j, from the operator's pick of that date; number assigned by the orchestrator

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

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
