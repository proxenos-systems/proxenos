# future/0060 — `AllowedDestination`'s empty `ports` is read two ways, and the attenuation reading is the unsound one

> **Status:** Resolved
> **Kind:** defect
> **Severity:** moderate
> **Resolved:** repo-correctness-hardening M4 (2026-08-19) — Direction A,
> full per-protocol: `AllowedDestination::effective_ports` added and
> `is_subset_of` rewritten to compare effective port sets per protocol, so
> the lattice agrees with `admits`. Both mirror cases corrected together.
> **Blocking:** Not blocking any release. **Reachability was assessed wrongly
> when this was filed** — see the Reachability section: the empty form is
> what the app's Recipes pane emits for every destination an operator adds,
> and it is the proto3 zero-value, so this was reachable on the ordinary
> authoring path rather than only via an operator-authored grant.

`crates/proxenos-capabilities/src/policy.rs` gave the same field two different
meanings, and the two disagreed in the direction that ADMITS rather than
refuses.

**Enforcement** (`AllowedDestination::admits`) reads an empty `ports` as *"the
protocol's default port, and nothing else"*:

```rust
if self.ports.is_empty() {
    default_port(protocol) == Some(port)   // Https => 443, Http => 80, Ssh => 22
} else {
    self.ports.contains(&port)
}
```

`Protocol::Tcp` has no default, so an empty-ports Tcp destination admits
**nothing** — which the doc comment states deliberately.

**The partial order** (`AllowedDestination::is_subset_of`) read a PARENT's
empty `ports` as *"every port"* — the port comparison was skipped entirely:

```rust
if !parent.ports.is_empty() {
    // ...child ports must be a subset...
}
```

So a child could be judged `<= parent` while admitting concrete triples the
parent refuses. That breaks the invariant CLAUDE.md names canonical: *"the
`Attenuable` partial order is canonical … `attenuate` is bounded child ≤
parent."*

**Confirmed empirically** (2026-08-04), not by reading alone:

```rust
let parent = dest(exact("api.github.com"), &[],     &[Protocol::Https]);
let child  = dest(exact("api.github.com"), &[8080], &[Protocol::Https]);

assert!(!parent.admits("api.github.com", 8080, Protocol::Https)); // holds
assert!( child.admits("api.github.com", 8080, Protocol::Https));  // holds
assert!(!child.is_subset_of(&parent));                            // FAILS
```

This note originally added that the mirror direction — a child with empty
`ports` under a parent with a non-empty list, refused by `&& !self.ports
.is_empty()` — was over-restrictive but SAFE, and warned against "fixing" it
casually. That warning is **withdrawn**: it is safe, but it is not correct,
and the per-protocol formulation that fixes the admitting direction fixes it
by construction. Leaving the two halves on different readings would have kept
the same class of divergence alive on the other side of the comparison. Both
mirror cases now hold the `admits` reading, and both are pinned.

## Reachability

**The original assessment here was wrong, and so was the identical claim in
`docs/prds/repo-correctness-hardening.md`'s M4 entry.** It read:

> What keeps it latent today is that every shipped policy names its ports
> explicitly, so no parent reaches the skipped branch. That is a property of
> the current seeds, not of the type.

The premise verifies — `crates/proxenos-recipes/src/defaults.rs`'s
`harness_egress_destinations()` does use `vec![443]` throughout — but the
conclusion does not follow, because seeded recipes are not the only producer:

- `app/src/lib/panes/RecipesPane.svelte` hard-codes `ports: []` in both the
  new-recipe template (`:186`) and the "Add host" row (`:806`), and the pane
  has **no ports input at all**. Every destination an operator authors through
  the app therefore carries the empty form, and `:789` renders that row to the
  operator as `"443"` — i.e. the UI already commits to the `admits` reading in
  front of the user.
- `repeated uint32 ports` is a proto3 field, so empty is the zero-value: any
  IPC client that omits it produces the empty form.
- `recipe_launch` mints a `NetworkPolicy` capability with exactly that policy
  and returns its id to the caller in
  `LaunchRecipeResponse.network_policy_capability_id`, which the caller can
  then `attenuate` or hand to `SandboxCreate` with a widened requested policy.

So this was reachable on the ordinary authoring path, not only through an
operator-issued grant. `NetworkPolicy::is_subset_of` sits on live authority
paths — `proxenos-kernel/src/dispatch/capabilities.rs` (the attenuate RPC),
`recipe_launch.rs` and `sandbox_create.rs` — and the egress proxy's
per-connection re-check cannot catch the widening, because it passes the
already-widened child policy back through the same comparison.

The mesh was never a vector: `enforce_envelope_grant` uses the same canonical
order, but no a2a op requires a `NetworkPolicy` grant and cross-variant grants
are never comparable. **Adding a `NetworkPolicy`-requiring a2a op would have
turned this from a single-seat defect into a cross-machine one.**

## Resolution

Ruled **Direction A, full per-protocol** (repo-correctness-hardening M4): the
lattice is made to agree with `admits`, not the reverse. `admits` is the
function that decides a live connection, and four of the five doc artefacts
(the field doc, the phase-3 PRD's field comment, `architecture/network-policy.md`,
and the app's DTO plus UI) already stated that reading. The single dissent was
one pseudocode line in `docs/prds/v1.0/phase-3-network-policy.md`, whose own
header additionally had parent and child transposed; both are corrected.

`AllowedDestination::effective_ports(&self, protocol) -> Vec<u16>` lifts the
resolution `admits` performs, and `is_subset_of` compares the two sides'
effective sets **per protocol**, with a protocol the parent does not declare
contributing the empty set. The expansion is deliberately not a union across
protocols: child `{ports: [22], protocols: [Https]}` under parent
`{ports: [], protocols: [Https, Ssh]}` stays refused, because the parent's
`admits` resolves `Https` to 443 alone.

The candidate patch this note recorded as "a sketch, not a design" was never
applied; the shipped fix was written, reviewed and run against a shared
agreement table (`policy.rs::lattice_and_enforcement_agree_on_a_shared_table`)
that enumerates concrete triples and asserts the lattice verdict equals
containment under `admits`.

Behaviour-preserving in practice: `recipe_launch` issues a grant equal to the
recipe's own policy and `sandbox_create` checks the identical value, so the
comparison is reflexive and every app-authored empty-ports recipe still
launches and still egresses on 443, exactly as the pane displays.

Four existing tests inverted, and the inversions are the regression evidence —
two in `policy.rs` and their two grant-level twins in `attenuation_table.rs`.
The three `attenuation_proptest.rs` network properties stayed green throughout,
which is the lockstep the fix had to preserve.

## Provenance

Surfaced as the "M4 candidate" hunk in the untracked
`phase-10-audit-repro-tests.patch`, explicitly excluded from every tranche of the
byzantion/10 audit fixes ("do not apply it"). Recorded here at the tranche-C
close so it survives that file's deletion; it is foundation scope
(`proxenos-capabilities`), not phase-10 scope, which is why it was never in the
audit's worklist. The same defect was independently filed three days earlier as
M4 of `docs/prds/repo-correctness-hardening.md`; the two are duplicates and both
carried the same mistaken reachability assessment.
