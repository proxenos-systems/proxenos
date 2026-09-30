# proxenos-recipes

Harness-recipe domain types, prost codec, and (from milestone 4.2) the
durable recipe registry — v1.0/phase-4.

A `HarnessRecipe` is the declarative spec for launching an agentic harness
in a sandbox: the sandbox shape the foundation + phase-3 already made
launchable (kind, resource limits, mount *structure*, network policy,
credential references, lifetime) plus the harness-specific bits (setup
command, entrypoint, inference-endpoint config). The recipe stores
structure, never host paths — `recipe_launch` (in the daemon/kernel)
resolves a stored recipe + launch-time params into the existing
`SandboxCreateRequest`, pre-issuing the `SandboxLifecycle` and
`NetworkPolicy` capabilities the recipe declares before calling create.

The `agent_brokering` declaration defaults to false. Opting in makes launch
pre-issue the `AgentBrokering` capability (tag 28) and resolve an
`AgentSocket` directive beside the control socket. Linux realizes the
directive as `/run/proxenos/agent.sock`; unsupported VM backends refuse
explicitly. `SSH_AUTH_SOCK` cannot also come from `extra_env` or a
credential entry on an opted-in recipe. The declaration survives proto/app
round trips and is included in the canonical recipe hash persisted at
sandbox birth.

Tag 28 is presence plus, since gortyn/phase-6, the approval axis, pre-issued
at exactly the recipe's `agent_approval` rung (`deny` or `prompt`; `deny`
when absent). A `prompt` recipe's sandboxes may ask the seat's operator
(Touch ID on a Mac, posture `on`) for a signature only a human-in-loop
allowance covers, each ask spending one use; `prompt` requires
`agent_brokering` and is refused beside `agent_forward_target`.

## Shape

- `types.rs` — `HarnessRecipe` + sub-types (`RecipeMount`,
  `EndpointConfig`, `Lifetime`, `CredentialHandleRef`, `RecipeEnvEntry`)
  with `validate()` and the append-only discriminant strings
  (`api_flavor_str`, `lifetime_str`, `mount_role_str`).
- `codec.rs` — round-trip with `proto/recipes.proto`
  (`HarnessRecipeProto`); validate-before-encode, re-validate-after-decode.
  Reuses the capability crate's `NetworkPolicyProto` codec and the sandbox
  crate's `ResourceLimitsProto` / `SandboxKindRequestProto` codecs so the
  shared wire shapes can never drift.
- `error.rs` — `RecipeError` (`#[non_exhaustive]`; codec variants now,
  storage variants in 4.2).

Two deliberate type asymmetries vs the sandbox spec:

- `extra_env` is **literal-only** (`RecipeEnvEntry`), not the sandbox
  `EnvEntry`: a stored recipe cannot carry `EnvValue::Credential` because
  its `HandleId` is a per-issuance value that does not exist before
  launch. Credential-derived env comes exclusively from
  `credential_handles`, each of which names a credential + operation +
  target env var; launch issues the handle and injects the spec entry.
- `mount_spec` stores roles + guest paths only; the host path for each
  role (e.g. the project directory) is a launch argument.

The design contract lives in
[`docs/prds/v1.0/phase-4-design-notes.md`](../../docs/prds/v1.0/phase-4-design-notes.md);
the subsystem deep-dive lands at phase close as
`docs/architecture/harness-recipes.md`.
