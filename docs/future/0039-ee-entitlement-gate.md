# future/0039 — The `ee/` entitlement-gate mechanism

> **Status:** Open
> **Kind:** deferred-feature
> **Severity:** low
> **Blocking:** Demand-triggered stub: the `ee/` entitlement-gate mechanism
> (signed entitlement artifact + pinned issuer key, activation-time check
> inside `ee/` only, offline-grace/revocation posture, the `deny.toml`
> `LicenseRef` + CI license-job split). Stated as a rule in ADR 0010 /
> invariants / the licensing doc; this tracks building it. The zero-knowledge
> floor is never entitlement-gated. Entry: the first `ee/` code landing or the
> first commercial design partner. SPLIT at the byzantion/phase-10 kickoff
> (2026-07-22, ADR 0028 decision 4): the boundary-apparatus half (`deny.toml`
> `LicenseRef` + the CI license-job split) discharges at byzantion/10.3 with
> the first `ee/` crate; the ACTIVATION-GATE half stays open deliberately —
> self-gating the entitlement source is circular — re-entry: the SECOND `ee/`
> crate (the first customer-deployed `ee/` feature). The boundary half is
> DISCHARGED as of byzantion/10.3 (`proxenos-entitlementd` landed: both
> `deny.toml`s carry the `LicenseRef`, the CI `ee` job + the positive
> commercial-header check are live); only the activation half remains.
> **Note:** Deferred — demand-triggered, stub (no speculative build). Low —
> deferred feature (`ee/` activation mechanics).
> **Date:** 2026-07-03
> **Depends on:** [ADR 0010](../decisions/0010-coordinator-open-closed.md) (the
> in-repo `ee/` boundary; "activates only against a valid entitlement");
> [`future/0034`](0034-ee-tier-and-scale-storage.md) (the `ee/` tier itself).
> **Related:** `docs/architecture/licensing-and-contribution.md` (the license
> gates + one-way edge); `docs/architecture/invariants.md` "Licensing &
> contribution".

## Problem

"`ee/` activates only against a valid entitlement JWT" is stated as a *rule* in
three places (ADR 0010, invariants.md, licensing-and-contribution.md), but no
item tracks *building* the mechanism, and nothing is scaffolded today (no `ee/`
directory, no commercial `LicenseRef` in `deny.toml` — correct for now, since
`ee/` does not exist). It is the least-specified load-bearing piece of the `ee/`
story; this note is the tracking item so it isn't rediscovered mid-build.

## Sketch (decisions the `ee/` bring-up must make)

- **The entitlement artifact:** a signed claim set (JWT or equivalent) with a
  pinned issuer key — the same pinned-pubkey pattern the updater already uses.
  Claims to expect: tier, seat count, expiry.
- **Where the check runs:** inside `ee/` code at activation (startup / feature
  init), never per-request, and **never in an AGPL crate** — the one-way edge
  means the open core carries zero entitlement logic and builds/runs with `ee/`
  absent (already the invariant; the gate must not erode it).
- **Failure posture:** expiry/offline-grace behavior and revocation semantics —
  decide the grace window and what degrades (new `ee/` sessions vs live ones).
- **License-gate extension:** `deny.toml` accepts the commercial `LicenseRef`
  for `ee/` paths; the CI `license` job's header grep splits into the AGPL set
  and the `ee/` set (recorded in prose in invariants.md — this is the build
  item).
- **The floor stays free:** cert distribution, discovery, relay are never
  entitlement-gated (ADR 0010's zero-knowledge floor) — the gate applies only
  above it.

## Entry criteria

The first `ee/` code landing (whichever mesh phase creates the directory), or
the first commercial design partner — whichever comes first. No speculative
build.

> **Split (2026-07-22, the byzantion/phase-10 kickoff — ADR 0028 decision
> 4):** the entry fired (byzantion/10.3 lands `proxenos-entitlementd`), but
> only the boundary-apparatus half discharges there. The activation-gate
> half does NOT apply to that crate: the entitlement service IS the
> entitlement source, and self-gating it is circular — its "entitlement" is
> possession of the issuer key and rail credentials. This note stays Open
> for the activation-gate machinery; re-entry: the second `ee/` crate (the
> first customer-DEPLOYED `ee/` feature). The failure-posture sketch above
> (grace window, what degrades) remains the open design input for that
> re-entry.
