# proxenos-routing

The routing engine + policy — v1.0/phase-6. Given a `RouteRequest` and the live
pool registry, the engine (milestone 6.2) produces a ranked candidate chain with
per-candidate explanations, or a `NoEligiblePool` that says exactly why. This
crate is the decision layer phase-7's endpoint dispatches through.

Milestone **6.1** (shipped here) is the types, class derivation, and the
route-alias storage; the pure engine (`decide()`), the kernel/IPC surface, the
bench trigger, and `route.decided` land in 6.2–6.4.

## Shape

- `types.rs` — the request/decision/explanation types (`RouteRequest`,
  `RouteDecision`, `RouteCandidate`, `RouteExplanation`, `NoEligiblePool`,
  `NearMiss`), the `PolicyPreset` presets behind the scorer seam, the
  `RouteAlias` operator-config object (`AliasTarget` + `validate`), and the
  deterministic `resolve` function (registered alias ▸ exact known model ▸
  not-found; alias shadows a colliding model id). Append-only discriminant
  helpers (`policy_preset_str` / `_from_str`, `AliasTarget::{kind_str,
  value_str, from_storage}`).
- `derive.rs` — `derive_class`: capability-class derivation, **override ▸
  facts-thresholds ▸ unclassified** (decision 3). Thresholds are named
  constants (8B / 40B / 120B), defaults-not-doctrine.
- `error.rs` — `RoutingError` (`#[non_exhaustive]`).
- `store.rs` — `RouteAliasStore`: plain-column CRUD over the `0006` migration
  (the `model_class_overrides` small-store pattern, not the blob pattern).
- `registry.rs` / `registry_impl.rs` — the `RouteAliasRegistry` trait and its
  `SqliteRouteAliasRegistry` impl: audit-emitting `set_alias` / `remove_alias`
  (`route.alias_set` / `route.alias_removed`, attributed to the acting session),
  read methods, and the conflict-idempotent `seed_default_aliases` seeding the
  `proxenos/{small,mid,large,frontier}` class aliases (`default_aliases`).

The crate owns its alias storage exactly as `proxenos-pools` / `proxenos-recipes`
own theirs; the dependency arrow is **routing → pools** (a `RouteAlias` embeds
routing-domain types, so pools never depends on routing). The "no I/O" property
the PRD calls out is a property of the future `decide()` entry point (it takes
registry snapshots), not of the crate.

The design contract lives in
[`docs/prds/v1.0/phase-6-routing.md`](../../docs/prds/v1.0/phase-6-routing.md) and
its [design notes](../../docs/prds/v1.0/phase-6-design-notes.md); the subsystem
deep-dive lands at phase close as `docs/architecture/routing.md`.
