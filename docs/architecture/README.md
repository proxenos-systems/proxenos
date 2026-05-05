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

Future phases will add documents here: `credentials.md` (Phase 3),
`sandbox.md` (Phase 4), `context.md` (Phase 5), and so on.

[identity.md]: ./identity.md
[capabilities.md]: ./capabilities.md
