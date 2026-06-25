# Architecture deep-dives

One document per major subsystem. Each captures the cross-crate
shape of a subsystem — schema, traits, lifecycles, invariants — in
prose, distinct from the per-crate `README.md` files (which describe
one crate at a time) and the `docs/phase-*.md` PRDs (which are
normative specs).

| Document             | Subsystem                                              | Phase |
| -------------------- | ------------------------------------------------------ | ----- |
| [identity.md]        | Users, sessions, auth, audit attribution               | 1     |
| [capabilities.md]    | Capability lattice, templates, lifecycle, IPC mapping  | 2     |
| [credentials.md]     | Credential broker, secret hygiene, handles, backends   | 3     |
| [sandboxing.md]      | Sandbox backends, isolation, control channel, RPCs     | 4     |
| [pool-registry.md]   | Backend instances, pools, residency/reachability axes, `PoolManage` | v1.0/1 |
| [backends.md]        | `BackendAdapter` trait, the three adapters (oMLX/Anthropic/OpenAI-compatible), the credential resolver, reconcile loop | v1.0/2+5 |
| [network-policy.md]  | Egress proxy, CONNECT-passthrough, allow-list enforcement, `network.*` audit | v1.0/3 |
| [harness-recipes.md] | `HarnessRecipe`, `recipe_launch` pre-issuance, the seeded Claude Code default, `RecipeManage` | v1.0/4 |
| [routing.md]         | Routing engine: pure `decide()`, six-factor scorer, presets, route aliases, the bench trigger | v1.0/6 |
| [endpoint.md]        | Unified inference endpoint: dispatch, flavor/alias routing, bind-time credential attach, the per-sandbox inference channel | v1.0/7 |
| [app.md]             | Control-plane app + distribution: the Tauri client, the launch surfaces, PTY/jobs, signing/notarization/updater/launchd | v1.0/8 |
| [invariants.md]      | Consolidated normative "do-not-break" rules (all subsystems) | — |
| [licensing-and-contribution.md] | Open-core/AGPL boundary, copyright-ownership shield, dual-license, CLA, the in-repo `ee/` boundary (ADR 0010) | — |

`invariants.md` is the complete normative-invariants reference; `CLAUDE.md`
carries a one-line checklist that points into it. See its "How to maintain this
file" preamble before adding or changing an invariant.

## Forward-looking & landscape

Not subsystem deep-dives, but they reason at the architecture level:

- [landscape.md] — external systems in Proxenos's design space (MXC,
  OpenShell) and what they validate or challenge. Reference, not normative.
- [strong-isolation-linux-microvm.md] — pre-ADR proposal for a
  separate-kernel (micro-VM) isolation tier on Linux.
- [strong-isolation-windows.md] — pre-ADR proposal for a Windows-native
  port, phased: Hyper-V Linux-UVM reuse first, native Windows spectrum
  (silo / Hyper-V container) second.

[identity.md]: ./identity.md
[capabilities.md]: ./capabilities.md
[credentials.md]: ./credentials.md
[sandboxing.md]: ./sandboxing.md
[pool-registry.md]: ./pool-registry.md
[backends.md]: ./backends.md
[network-policy.md]: ./network-policy.md
[harness-recipes.md]: ./harness-recipes.md
[routing.md]: ./routing.md
[endpoint.md]: ./endpoint.md
[app.md]: ./app.md
[invariants.md]: ./invariants.md
[licensing-and-contribution.md]: ./licensing-and-contribution.md
[landscape.md]: ./landscape.md
[strong-isolation-linux-microvm.md]: ./strong-isolation-linux-microvm.md
[strong-isolation-windows.md]: ./strong-isolation-windows.md
