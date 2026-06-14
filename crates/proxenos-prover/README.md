# proxenos-prover

A formal model of the Proxenos capability **attenuation lattice**, built on
the [Z3](https://github.com/Z3Prover/z3) SMT solver. It reads the lattice
from `proxenos-capabilities`; it persists nothing and changes no shipped code
path.

Two jobs:

1. **Differential checking** — `lattice_smt` transliterates each lattice
   predicate into SMT. The differential test (`tests/lattice_differential.rs`)
   asserts the hand-written `match` in `proxenos_capabilities::grant` and the
   SMT encoding agree on every generated input, making the encoding an
   independent *second* implementation of the lattice. Same spirit as the
   `compile_fail` doctests pinning `CapabilityCheckPass` / `Secret`: a bug in
   the `match` and a bug in the encoding can't share a blind spot.

2. **Bounded reachability** — `chain` strings the one-step predicates into
   delegation chains whose narrowing choices are *free variables*, then asks
   Z3 whether a bad recombination (e.g. one task retaining both a filesystem
   read and an over-broad egress host) is reachable within a depth bound.
   `Unsat` is a theorem ("no chain ≤ k reaches the target"); `Sat` returns a
   witness chain.

## Build prerequisite: system Z3

This crate links the **system** `libz3` (the `z3` crate's `bundled` feature
is deliberately *not* enabled). Install Z3 before building this crate or the
workspace — this is a deliberate, documented exception to the project's
"zero further setup" rule, parallel to the existing `protoc` requirement:

| Platform              | Install                       |
|-----------------------|-------------------------------|
| macOS (Homebrew)      | `brew install z3`             |
| Debian / Ubuntu       | `apt install libz3-dev`       |
| Fedora                | `dnf install z3-devel`        |
| Fedora Atomic / Aurora| `brew install z3`             |

If Z3 is missing, the build fails at link time with an unresolved `libz3`.

## Safety-query discipline

For a safety question, `Reachability::Reachable` is the unsafe verdict and
`Reachability::Unreachable` is the theorem. Z3's string theory can return
`Unknown` on hard instances; this crate maps `Unknown` to `Reachable`
(potentially reachable). **Never read `Unknown` as "safe."**

## Tests

```
cargo test -p proxenos-prover                  # default 1024 proptest cases
PROPTEST_CASES=10000 cargo test -p proxenos-prover   # nightly dial-up
```

The two reference queries (`any_root_makes_exfil_reachable`,
`exact_root_proves_safe`) reproduce the `sat` / `unsat` outcomes of the
runnable `chain.smt2` model the design brief shipped with.

## Scope (v1) and follow-ons

Shipped: the host-pattern slice (`HostPattern` exact/suffix/any) — the
component the reachability query exercises — plus the differential test over
it. The reachability query (`check_exfil_recombination`) bounds the
host-pattern recombination shape **only**, not all exfiltration: it does not
model L7-bypass / same-host-tunnel exfil (a policy-allowed binary tunnelling a
credential out through a policy-allowed, in-scope host), which is a runtime
property of the CONNECT-passthrough egress proxy, not a lattice component — see
the "Deliberate non-goals" list in `ARCHITECTURE.md` and the egress threat model
in `docs/architecture/network-policy.md`.

Deferred follow-ons (see `ARCHITECTURE.md`): extend the differential test to
the other lattice components (`PathGlob`, `HttpMethodSet` bitmask,
`CredentialUse` sets, namespace prefixes, `DnsHostPattern` / `NetworkPolicy`),
ingest authored capability templates / `NetworkPolicy` grants from disk, a
CLI entry point, and the unbounded (Horn / fixedpoint) reachability variant.
