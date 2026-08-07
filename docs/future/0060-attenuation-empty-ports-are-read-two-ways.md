# future/0060 — `AllowedDestination`'s empty `ports` is read two ways, and the attenuation reading is the unsound one

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking any release. Reachable only where a caller
> attenuates a NetworkPolicy whose parent destination carries an EMPTY `ports`
> list, which no shipped seed or recipe does (every one names its ports). It
> becomes urgent the moment a policy with empty `ports` is granted to anything
> that may attenuate it — an operator-authored grant, a new seeded recipe, or
> any future delegation surface.

`crates/proxenos-capabilities/src/policy.rs` gives the same field two different
meanings, and the two disagree in the direction that ADMITS rather than refuses.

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

**The partial order** (`AllowedDestination::is_subset_of`) reads a PARENT's
empty `ports` as *"every port"* — the port comparison is skipped entirely:

```rust
if !parent.ports.is_empty() {
    // ...child ports must be a subset...
}
```

So a child may be judged `<= parent` while admitting concrete triples the parent
refuses. That breaks the invariant CLAUDE.md names canonical: *"the `Attenuable`
partial order is canonical … `attenuate` is bounded child ≤ parent."*

**Confirmed empirically** (2026-08-04), not by reading alone:

```rust
let parent = dest(exact("api.github.com"), &[],     &[Protocol::Https]);
let child  = dest(exact("api.github.com"), &[8080], &[Protocol::Https]);

assert!(!parent.admits("api.github.com", 8080, Protocol::Https)); // holds
assert!( child.admits("api.github.com", 8080, Protocol::Https));  // holds
assert!(!child.is_subset_of(&parent));                            // FAILS
```

The mirror direction is over-restrictive but SAFE and should not be "fixed"
casually: a child with empty `ports` under a parent with a non-empty list is
refused (`&& !self.ports.is_empty()`) even when the parent's list contains the
default port. Refusing too much is the correct direction for a lattice; only the
admitting direction is a defect.

## Reachability

`NetworkPolicy::is_subset_of` is on live authority paths —
`proxenos-kernel/src/dispatch/capabilities.rs` (the attenuate RPC),
`recipe_launch.rs` and `sandbox_create.rs`. What keeps it latent today is that
every shipped policy names its ports explicitly, so no parent reaches the
skipped branch. That is a property of the current seeds, not of the type.

## Why this is a note and not a fix

The partial order is normative, and CLAUDE.md's rule is to stop and ask before
changing a normative spec. It also has a proptest and table tests held "in
lockstep", so the fix has to move three things together and decide the real
question first: **does empty `ports` mean "the default port" or "every port"?**
Enforcement already answers "the default port", and the fix should make the
lattice agree with enforcement rather than the reverse — widening `admits` to
"every port" would silently grant more than any existing policy intends.

A candidate patch exists (normalize both sides through an `effective_ports`
helper, then compare per-protocol) and looked plausible, but it was written
during the byzantion/10 audit, never reviewed, and never run. Treat it as a
sketch, not a design — the same class of unvetted prescription
`phase-10-audit-findings.md`'s errata record.

## Provenance

Surfaced as the "M4 candidate" hunk in the untracked
`phase-10-audit-repro-tests.patch`, explicitly excluded from every tranche of the
byzantion/10 audit fixes ("do not apply it"). Recorded here at the tranche-C
close so it survives that file's deletion; it is foundation scope
(`proxenos-capabilities`), not phase-10 scope, which is why it was never in the
audit's worklist.
