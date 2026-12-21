# proxenos-prover

A formal model of the Proxenos capability **attenuation lattice** and the
**grant launch-class orders**, built on the
[Z3](https://github.com/Z3Prover/z3) SMT solver. It reads the lattice from
`proxenos-capabilities` and the orders from `proxenos-grants` (dev-dependency
only); it persists nothing and changes no shipped code path.

Two jobs:

1. **Differential checking** — `lattice_smt` transliterates each lattice
   predicate into SMT, and `grant_lattice_smt` does the same for the three
   grant launch-class orders (admission / signing / egress arms of
   `Binding::is_at_most_as_permissive_as`; ADR 0029 decision 7). The
   differential test (`tests/lattice_differential.rs`) asserts the
   hand-written `match` and the SMT encoding agree on every generated input,
   making each encoding an independent *second* implementation. Same spirit
   as the `compile_fail` doctests pinning `CapabilityCheckPass` / `Secret`: a
   bug in the `match` and a bug in the encoding can't share a blind spot.
   The grant module additionally proves the closure theorems (reflexivity +
   transitivity per class — what makes the mint gate's one-step comparison
   sufficient) with `Sat` vacuity guards and `Unsat`-asserted proofs, so an
   `Unknown` verdict fails structurally.

2. **Bounded reachability** — `chain` strings the one-step predicates into
   delegation chains whose narrowing choices are *free variables*, then asks
   Z3 whether a bad recombination (e.g. one task retaining both a filesystem
   read and an over-broad egress host) is reachable within a depth bound.
   `Unsat` is a theorem ("no chain ≤ k reaches the target"); `Sat` returns a
   witness chain.

## The `smt` feature and system Z3

Every module here, and the tests, sit behind the `smt` feature, off by
default: without it the crate is empty and the workspace builds with no Z3.
With it, the crate links the **system** `libz3` (the `z3` crate's `bundled`
feature stays off):

| Platform              | Install                       |
|-----------------------|-------------------------------|
| macOS (Homebrew)      | `brew install z3`             |
| Debian / Ubuntu       | `apt install libz3-dev`       |
| Fedora                | `dnf install z3-devel`        |
| Fedora Atomic / Aurora| `brew install z3`             |

The floor is **Z3 4.13.3** (`z3-sys` 0.13's supported minimum, Ubuntu 26.04's
Z3). Ubuntu 22.04/24.04 ship 4.8.12; `z3-sys` warns and builds anyway, with no
guarantee — install a [Z3 release](https://github.com/Z3Prover/z3/releases) there.

If Z3 is missing, an `smt` build fails at link time with an unresolved `libz3`.

`scripts/gate.sh` and CI build it with `smt` and set `PROXENOS_REQUIRE_SMT=1`
(any value turns the check on), so a lane that drops the feature fails on
`smt_feature_is_on` (`tests/smt_feature_guard.rs`) instead of passing with the
SMT tests unrun.

## Safety-query discipline

For a safety question, `Reachability::Reachable` is the unsafe verdict and
`Reachability::Unreachable` is the theorem. Z3's string theory can return
`Unknown` on hard instances; this crate maps `Unknown` to `Reachable`
(potentially reachable). **Never read `Unknown` as "safe."**

## Tests

```
cargo nextest run -p proxenos-prover --features smt                       # default 1024 proptest cases
PROPTEST_CASES=10000 cargo nextest run -p proxenos-prover --features smt  # nightly dial-up
```

The two reference queries (`any_root_makes_exfil_reachable`,
`exact_root_proves_safe`) reproduce the `sat` / `unsat` outcomes of the
runnable `chain.smt2` model the design brief shipped with.

## Scope (v1) and follow-ons

Shipped: the host-pattern slice (`HostPattern` exact/suffix/any) — the
component the reachability query exercises — plus the differential test over
it.

Shipped (gortyn/1.1): the grant-order models in `grant_lattice_smt` — ADR
0029 decision 7 discharged per launch class. Admission and signing are
modelled over **unbounded** string sets (Z3 `Set` sort, membership by
equality only — a decidable fragment); the egress ∀∃ over provider scopes is
grounded at `EGRESS_SCOPE_BOUND = 3` slots with presence bits, kept honest by
the N-independent `scope_match_is_transitive` lemma (finding F2). The egress
order is a **preorder** — antisymmetry deliberately not claimed, pinned by
`egress_leq_is_not_antisymmetric` (finding F1). Cross-class incomparability
stays Rust-side (finding F3; per-class predicates, no class-tag sort). All
grant-order queries run on the module's pinned `smt`-tactic solver — Z3
4.16.0's default tactic times out refuting ground set-subset conjunctions
(reproduced on the CLI; see the module docs). The reachability query (`check_exfil_recombination`) bounds the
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
