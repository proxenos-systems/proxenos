# proxenos-prover — architecture

## Why a separate formal model

The attenuation lattice is the security keystone (Principle 16): every
consequential operation is gated by a capability that can only ever be
*narrowed* on delegation. The lattice's correctness is therefore the
correctness of the whole authority model. `proxenos-capabilities` enforces it
with a hand-written `match` (`Attenuable::is_at_most_as_permissive_as`) and
guards it with table-driven and property tests that compare the impl against
*expected values written by the same author*. That leaves one gap: a wrong
mental model can produce both a wrong `match` arm and a matching wrong test
expectation.

This crate closes that gap by re-deriving the lattice as SMT formulae — an
*independent* encoding — and asserting the two agree. It is the lattice's
equivalent of the `compile_fail` doctests that structurally pin
`CapabilityCheckPass` and `Secret`: a second, differently-shaped statement of
the same invariant.

## Two layers

### `lattice_smt` — one-step predicates

Pure functions from Z3 ASTs to a Z3 `Bool`, each a transliteration of a
single lattice rule. `host_leq` mirrors `HostPattern::is_subset_of` arm for
arm; `reaches` mirrors the host-admission relation. They take and return only
Z3 values — they hold no solver and assert nothing — so they compose freely
into either a ground check (the differential test) or a symbolic search (the
chain builder).

Host patterns are modelled as an `(Int tag, String val)` pair (tag 0/1/2 =
Exact/SuffixMatch/Any). The Z3 method `a.suffix(b)` is `str.suffixof(a, b)`
("`a` is a suffix of `b`"), which is exactly the `b.ends_with(a)` semantics
the Rust code uses; `SuffixMatch` apex-exclusion rides on the leading dot in
`val` rather than on a special-case arm.

### `grant_lattice_smt` — the grant launch-class orders (gortyn/1.1)

The same one-step-predicate discipline applied to the grant orders in
`proxenos-grants` (`Binding::is_at_most_as_permissive_as`, one predicate per
launch class): structs-of-ASTs (`AdmissionSmt`, `SigningSmt`, `EgressSmt`)
with `fresh(prefix)` constructors, shared `set_leq` / `dim_leq` helpers, and
in-module closure proofs — reflexivity and transitivity per class, each with
a `Sat` vacuity guard before the `Unsat` assertion so a broken encoding can
neither prove vacuously nor pass on `Unknown`. String sets use the Z3 `Set`
sort with membership by equality only, so the admission/signing theorems hold
over unbounded sets; the egress scope list is grounded at
`EGRESS_SCOPE_BOUND` slots (no quantifiers — `forall_const` risks `Unknown`),
with the `scope_match_is_transitive` lemma carrying the closure argument to
arbitrary N. The module's pinned `smt`-tactic solver works around a Z3 4.16.0
default-tactic pathology on ground set-subset conjunctions (documented in the
module docs). The differential half lives in the same
`tests/lattice_differential.rs` binary as the host-pattern test.

### `chain` — bounded reachability

The reachability query allocates fresh Z3 constants for each delegation step
`0..=depth`, pins the roots to seeded-template scopes, and constrains each
step to be `≤` its predecessor via the `lattice_smt` predicates. The
narrowing choices in between are *free*, so `check-sat` searches the whole
space of legal attenuation chains rather than testing one concrete chain.

- `Unsat` ⇒ no chain of length ≤ `depth` reaches the target — a theorem.
- `Sat`   ⇒ a witness chain, read out of the model.
- `Unknown` ⇒ treated as `Reachable` (fail-closed for a safety query).

The modelled slice (read capability × HTTP-egress capability, recombined on
one task) is the data-exfiltration shape: a tail that still reads a secret and
still has an egress pattern reaching an attacker host.

## Context model

The `z3` 0.20 API is context-free (a thread-local/implicit Z3 context), so no
`Context` is threaded through the predicate builders or the chain. `Solver`,
`ast::{Bool, Int, String}` carry no lifetime parameter.

## Bounded vs. unbounded

The depth bound gives "no bad chain of length ≤ depth." The attenuation
relation is naturally Horn (`reachable(g') :- reachable(g), leq(g', g)`), so
Z3's fixedpoint engine (Spacer/μZ) could remove the bound at the cost of a
more specialized API. v1 starts bounded — depth 4–5 covers any realistic
delegation chain — and treats the unbounded variant as a follow-on. Strings
are the expensive sort; at real verification time the resource set is finite,
so `String` + `str.suffixof` can be lowered to an enumerated `Int` domain with
precomputed subset bits if performance ever demands it.

## Deliberate non-goals (v1)

- No ingestion of authored capability templates / `NetworkPolicy` grants from
  disk — the queries are constructed in code.
- No CLI entry point.
- Differential coverage starts at `HostPattern`; the other components
  (`PathGlob`, `HttpMethodSet`, `CredentialUse`, namespace prefixes,
  `DnsHostPattern`, `NetworkPolicy`) are follow-ons that extend the same
  `lattice_smt` + differential-test pattern.
- **L7-bypass / same-host-tunnel exfil is out of model.** The reachability query
  (`check_exfil_recombination`) models destination-host-*pattern* reachability
  only — it proves a tail cannot reach a *disallowed* host. It does **not** model
  the case where a policy-allowed binary (`git-remote-https`, `ssh`, `nc`)
  tunnels a credential out through a connection to a host that *is* in policy and
  for which the credential *is* in scope (there `reaches(host)` is legitimately
  true, which the query treats as safe). That is a runtime property of
  `proxenos-sandbox`'s CONNECT-passthrough egress proxy — which splices the TLS
  tunnel blind to protocol/payload — not a lattice component, and it is accepted
  as a v1.0 trust-boundary non-goal in `docs/architecture/network-policy.md` (the
  recipe author / capability grant vouch for the in-sandbox binaries). A
  binary/protocol-capability prover dimension is a v1.x follow-on, weighed
  against the MITM TLS-termination decision in `docs/future/0013` (the
  enforcement counterpart, refused in v1.0).

## What it depends on

`proxenos-capabilities` (the `HostPattern` / lattice it mirrors) and
`proxenos-types`. Under its `smt` feature (off by default) it links the system
`libz3` (see `README.md`). It pulls in no daemon/runtime crate and is reachable
from nothing on the request path.
`proxenos-grants` is a **dev-dependency only** — the differential's Rust
side. `src/` never touches grants types, which structurally enforces the
two-implementations independence rule (`grant_lattice_smt` cannot become a
wrapper over the code it checks).
