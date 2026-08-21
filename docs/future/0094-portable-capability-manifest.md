# future/0094 — A portable capability manifest: emit ours, consume theirs narrowly

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. A recipe today has no export form: it is rows in
> a local store, seeded from compiled-in Rust. There is no file to review, diff
> in a pull request, or hand to a teammate — the only way to reproduce someone
> else's recipe is to rebuild their daemon. The proposal is a **resolved
> manifest**: a flat, composition-free document stating what a sandbox actually
> enforces. Emitting one is the valuable half and is largely independent of
> nono; consuming theirs is a narrow, lossy, explicitly-refusing import.
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment. The
> assessment's harness-operator judge put it plainly — "you cannot hand a
> teammate a recipe, only tell them to rebuild your daemon" — and scored
> embeddability 2/10 with all three judges unanimous. nono's *manifest* (not
> its profile) is the right interchange target and its schema says why.
> **Trigger:** the first time a recipe needs to leave the machine — a second
> operator, a fleet seat that should run the same harness config, a support
> request that needs the config attached, or recipe sharing in any form.

## Why the manifest and not the profile

nono has two layers and only one of them is a sensible target. Its profile
format composes, inherits via `extends`, carries legacy aliases, and is
actively churning — `deprecated_policy.rs`, `deprecated_schema.rs`,
`deprecation_warnings.rs`, `migration.rs`, `legacy_cleanup.rs`, and
`command_blocking_deprecation.rs` all exist in a six-month-old tree. Targeting
it means chasing a moving schema.

Its manifest is the layer below, and the schema's own description is the
argument:

> *"A fully-resolved, portable capability manifest describing what a nono
> sandbox enforces. Manifests are the machine-consumable contract for sandbox
> configuration — they contain no inheritance, no legacy aliases, and no
> composition. Profiles compile down to manifests."*

That is the correct shape for interchange regardless of who is on the other
end, and it is the shape Proxenos lacks entirely.

## Emit — the half worth building for our own sake

A `HarnessRecipe` plus the capability grants a launch actually pre-issues plus
the resolved network policy plus the tier floor is, together, a complete
statement of what a sandbox enforces. Serialising that is:

- **The missing review artifact.** A manifest can be attached to a pull
  request, diffed across versions, and read by someone who does not have the
  daemon.
- **A drift check on ourselves.** A manifest emitted from a *running* sandbox
  and one emitted from its recipe should agree; where they do not, something
  attenuated between launch and now, and that is worth being able to see.
- **Legible without being authoritative.** A manifest describes; it never
  authorizes. Nothing about emitting one touches the grant plane, and a
  manifest must never be an input to a capability decision — that stays the
  signed-grant path. Say this in the type's own documentation, because a
  descriptive document that later grows authority is exactly how a capability
  system rots.

## Consume — narrow, lossy, and refusing rather than dropping

Only two sections map. The honest table:

| section | maps? | why |
|---|---|---|
| `network.mode` / `allow_domains` / `ports` / `dns` | **yes** | `allow_domains` + `ports` → `AllowedDestination`; `mode: blocked` → the empty policy; `dns: false` is our default posture, not an option |
| `resources.memory_bytes` / `max_processes` | **yes** | both are already cgroup-enforced concepts on the container tier |
| `network.endpoints` (L7 method+path) | **no** | Proxenos egress is CONNECT-passthrough only and refuses `mitm_enabled` at sandbox-create; there is nowhere for a path rule to be enforced. See `future/0013` |
| `filesystem.grants` / `deny` | **no, structurally** | they grant host paths against a filesystem the workload can see; Proxenos mounts roles into a read-only-rootfs guest with **no host home to deny**. Their deny vocabulary has no referent here — this is not a missing feature, it is a different model |
| `process.allowed_commands` / `blocked_commands` | **no** | no command policy exists; and both are marked *"Deprecated in v0.33.0"* in their own schema |
| `process.signal_mode` / `process_info_mode` / `ipc_mode` / `exec_strategy` | **no** | no equivalents; our isolation posture is set by tier, not by per-axis modes |
| `rollback` | **no** | no undo store; content-addressable rollback is a nono-only surface |
| `credentials` | **no** | their model routes a credential through a reverse proxy by service name; ours attaches a handle daemon-side, and the brokered default is keyless |

**Refuse, do not drop.** An import that silently discards `filesystem.grants`
produces a sandbox that looks configured and is not — the failure mode the
house discipline exists to prevent. An unmapped populated section is a typed
error naming the section, not a warning.

## The compatibility line, and when it becomes an ADR

This entry proposes **best-effort, lossy, one-directional import** and a
manifest emitted on Proxenos's own terms. It does *not* propose conforming to
nono's schema. Two facts make that the right scope today: their schema declares
`additionalProperties: true` with only `version` required, and comments that it
should *"switch to false once the schema stabilizes (post-1.0)"*; and a section
of it is already deprecated.

The trigger for a real ADR is a commitment to **guaranteed round-trip
compatibility** — a promise that a manifest we emit validates against their
schema, or that any manifest they emit imports without loss. That is an
external compatibility obligation with a version treadmill attached, and it
should not be entered by accident through an import helper. Until then the
emitted document is ours, borrowing their shape because it is a good shape.

## Open questions if this is built

- Whether the emitted manifest is Proxenos-shaped (mount roles, tier floor,
  broker endpoint, pre-issued grants — none of which their schema can express)
  or deliberately reduced to their intersection. The first is more useful to
  us; the second is more useful to anyone else. Probably the first, with a
  reduced projection available.
- Whether a manifest carries the *grants a launch will pre-issue* or only the
  sandbox-shaped policy. The grants are the more interesting half and the more
  dangerous to render — see the approval-surface reasoning in ADR 0031.
- Signing. An unsigned manifest is fine as a review artifact and unacceptable
  as anything an installer trusts. If recipe *sharing* ever follows, the
  signer-pinning pattern is the one to copy — see `future/0099`.

## References

- `~/workspace/nono/crates/nono/schema/capability-manifest.schema.json` @
  `11fc2446`.
- `crates/proxenos-recipes/src/defaults.rs` — what a recipe holds today.
- `future/0013` — the MITM question that `network.endpoints` would require.
- `future/0099` — the nono adoption verdict: decline the library and the
  backend, keep the standalone-proxy sidecar open. The manifest is this
  entry's own question, not one of 0099's three assessed surfaces.
