// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SMT models of the grant launch-class orders (ADR 0029 decision 7).
//!
//! Each predicate here is a faithful, arm-for-arm rendering of one class arm
//! of `Binding::is_at_most_as_permissive_as` in `proxenos_grants::binding`.
//! They are intentionally *independent* of the Rust implementation — the
//! differential test (`tests/lattice_differential.rs`) is what keeps the two
//! in lockstep, and its value depends on this being a genuinely separate
//! encoding rather than a thin wrapper over the Rust code. Where the shapes
//! differ (the Rust three-arm wildcard ladder collapses to one disjunction
//! here), that is the independence working as intended: the same relation,
//! derived a second way.
//!
//! # Encoding table
//!
//! | Rust | SMT |
//! |------|-----|
//! | `Vec<String>` set dimension | [`Set`] over the `String` sort, native subset |
//! | wildcard dim (`any_*` bit + set) | `(Bool, Set)`; [`dim_leq`] = `p_any ∨ (¬c_any ∧ c ⊆ p)` |
//! | bool grant bit (`allow_*`) | `c ⇒ p` |
//! | scalar string (`provider`, `endpoint_host`) | `String` term, equality only |
//! | egress `provider_scopes` (variable length) | [`EGRESS_SCOPE_BOUND`] fixed slots + presence bits |
//!
//! Membership is by equality only — the orders never inspect string
//! structure (no `suffixof`, no concatenation) — so every query stays in a
//! decidable fragment, and the closure theorems in this module's tests hold
//! over **unbounded** sets: strictly stronger than a bounded Bool-vector
//! universe at the same code size. The closure proofs (reflexivity +
//! transitivity, per class) are what make the mint gate's ONE-STEP
//! comparison sufficient forever: any chain of legal narrowings stays under
//! the root grant.
//!
//! Every grant-order query runs on [`solver`], not `Solver::new()`: Z3
//! 4.16.0's *default tactic pipeline* pathologically times out (≈45 s →
//! `unknown`) refuting ground conjunctions of set subsets — e.g.
//! `(and (subset {a} {d}) (subset {b,c} {c}))` — while the plain `smt`
//! tactic decides the identical instance in milliseconds. Reproduced on the
//! system CLI, so it is the solver default, not this crate's bindings.
//!
//! # Bounded egress grounding (finding F2)
//!
//! The egress arm's ∀∃ (every child scope admitted by some parent scope) is
//! grounded at [`EGRESS_SCOPE_BOUND`] fixed slots with presence bits — no
//! real quantifiers anywhere (a `forall_const` encoding risks `Unknown`,
//! which the safety discipline forbids reading as success). The egress
//! closure theorem is therefore BOUNDED, unlike the unbounded
//! admission/signing ones — inherent to grounding a variable-length field —
//! and is kept honest by the N-independent `scope_match_is_transitive`
//! lemma plus the lift argument documented on it.
//!
//! # Preorder, not partial order (finding F1)
//!
//! The egress order is a PREORDER: antisymmetry fails when an any-host
//! scope absorbs a pinned-host sibling of the same provider (`A ≤ B ∧
//! B ≤ A` with `A ≠ B` — pinned by `egress_leq_is_not_antisymmetric`).
//! Harmless for the mint gate (soundness + reflexivity + transitivity
//! suffice); never build a "grants equal?" comparison from `≤ ∧ ≥`.
//! Antisymmetry is deliberately NOT claimed for any class.
//!
//! # Model boundary (finding F3)
//!
//! Cross-class incomparability is deliberately OUTSIDE the model: the
//! predicates are per-class and there is no class-tag sort. The Rust-side
//! guard is `cross_class_bindings_are_never_comparable` in
//! `proxenos-grants`' order tests.

use z3::ast::{Bool, Set, String as Z3String};
use z3::{Solver, Sort, Tactic};

/// A solver for grant-order queries — the plain `smt` tactic, pinned.
///
/// Z3 4.16.0's default tactic pipeline times out refuting ground
/// conjunctions of set subsets (see the module docs); the `smt` tactic
/// decides the same instances in milliseconds. Every query over these
/// predicates — the closure proofs and the differential's ground checks —
/// goes through this constructor so the discipline cannot drift.
pub fn solver() -> Solver {
    Tactic::new("smt").solver()
}

/// Plain subset dimension: child set ⊆ parent set.
///
/// Mirrors `set_leq` in `proxenos_grants::binding` (there: sorted-dedup'd
/// `Vec<String>` containment; here: native `Set` subset over unbounded
/// strings).
pub fn set_leq(child: &Set, parent: &Set) -> Bool {
    child.set_subset(parent)
}

/// Wildcard dimension: `(any bit, set)` under the affirmative-wildcard
/// encoding.
///
/// The Rust `dim_leq` is a three-arm ladder (parent-any → true; child-any →
/// false; else subset). Collapsed here to the single disjunction
/// `p_any ∨ (¬c_any ∧ c ⊆ p)` — the same relation, honestly re-derived.
pub fn dim_leq(child_any: &Bool, child: &Set, parent_any: &Bool, parent: &Set) -> Bool {
    Bool::or(&[
        parent_any.clone(),
        Bool::and(&[child_any.not(), child.set_subset(parent)]),
    ])
}

/// The admission-class binding as SMT terms — free constants from
/// [`AdmissionSmt::fresh`] for the closure proofs, or ground values built
/// field-by-field by the differential's bridge.
pub struct AdmissionSmt {
    /// `SshAdmissionBindingV1::dialer_device_uuids` as a string set.
    pub dialer_device_uuids: Set,
    /// `SshAdmissionBindingV1::target_services` as a string set.
    pub target_services: Set,
}

impl AdmissionSmt {
    /// A fully symbolic binding; `prefix` keeps distinct bindings distinct.
    pub fn fresh(prefix: &str) -> Self {
        Self {
            dialer_device_uuids: Set::new_const(
                format!("{prefix}_dialer_device_uuids"),
                &Sort::string(),
            ),
            target_services: Set::new_const(format!("{prefix}_target_services"), &Sort::string()),
        }
    }
}

/// The signing-class binding as SMT terms (the [`AdmissionSmt`] shape; a
/// bare-argument `signing_leq` would take twenty parameters).
pub struct SigningSmt {
    /// `allow_self_requester` — a bool grant bit, NOT a wildcard.
    pub allow_self_requester: Bool,
    /// `requester_device_uuids` — plain subset, never a wildcard dimension
    /// (the requester-widening counterexample in grants' order tests).
    pub requester_device_uuids: Set,
    /// `key_fingerprints` — plain subset.
    pub key_fingerprints: Set,
    /// `kinds` — plain subset.
    pub kinds: Set,
    /// `any_user` — the user dimension's wildcard bit.
    pub any_user: Bool,
    /// `users` — the user dimension's set half.
    pub users: Set,
    /// `any_destination` — the destination dimension's wildcard bit.
    pub any_destination: Bool,
    /// `dest_hostkey_fingerprints` — the destination dimension's set half.
    pub dest_hostkey_fingerprints: Set,
    /// `allow_unbound_destination` — a bool grant bit; NOT implied by
    /// `any_destination` (the second decisive counterexample).
    pub allow_unbound_destination: Bool,
    /// `sshsig_namespaces` — plain subset.
    pub sshsig_namespaces: Set,
}

impl SigningSmt {
    /// A fully symbolic binding; `prefix` keeps distinct bindings distinct.
    pub fn fresh(prefix: &str) -> Self {
        let set = |field: &str| Set::new_const(format!("{prefix}_{field}"), &Sort::string());
        Self {
            allow_self_requester: Bool::new_const(format!("{prefix}_allow_self_requester")),
            requester_device_uuids: set("requester_device_uuids"),
            key_fingerprints: set("key_fingerprints"),
            kinds: set("kinds"),
            any_user: Bool::new_const(format!("{prefix}_any_user")),
            users: set("users"),
            any_destination: Bool::new_const(format!("{prefix}_any_destination")),
            dest_hostkey_fingerprints: set("dest_hostkey_fingerprints"),
            allow_unbound_destination: Bool::new_const(format!(
                "{prefix}_allow_unbound_destination"
            )),
            sshsig_namespaces: set("sshsig_namespaces"),
        }
    }
}

/// The admission arm of `is_at_most_as_permissive_as`: both set dimensions
/// under plain subset.
pub fn admission_leq(child: &AdmissionSmt, parent: &AdmissionSmt) -> Bool {
    Bool::and(&[
        set_leq(&child.dialer_device_uuids, &parent.dialer_device_uuids),
        set_leq(&child.target_services, &parent.target_services),
    ])
}

/// The signing arm of `is_at_most_as_permissive_as`: the requester gate
/// (bool bit + three plain subsets) and the kind-scoped gate (two wildcard
/// dims, one bool bit, one plain subset). The Rust arm early-returns between
/// the two gates; conjunction is order-free, so one flat `and` is the same
/// relation.
pub fn signing_leq(child: &SigningSmt, parent: &SigningSmt) -> Bool {
    Bool::and(&[
        child
            .allow_self_requester
            .implies(&parent.allow_self_requester),
        set_leq(
            &child.requester_device_uuids,
            &parent.requester_device_uuids,
        ),
        set_leq(&child.key_fingerprints, &parent.key_fingerprints),
        set_leq(&child.kinds, &parent.kinds),
        dim_leq(
            &child.any_user,
            &child.users,
            &parent.any_user,
            &parent.users,
        ),
        dim_leq(
            &child.any_destination,
            &child.dest_hostkey_fingerprints,
            &parent.any_destination,
            &parent.dest_hostkey_fingerprints,
        ),
        child
            .allow_unbound_destination
            .implies(&parent.allow_unbound_destination),
        set_leq(&child.sshsig_namespaces, &parent.sshsig_namespaces),
    ])
}

/// Fixed scope-slot count the egress ∀∃ is grounded at.
///
/// N=3 is where every alternation phenomenon first manifests: a child scope
/// matching a NON-POSITIONAL parent slot, and a redundant pinned-host scope
/// beside an any-host sibling. This is a MODEL bound, not the wire bound —
/// the Rust-side scope cap is `BINDING_MAX_SET_LEN` (64); the
/// `scope_match_is_transitive` lemma is what carries the closure argument
/// to arbitrary N (see its docs).
pub const EGRESS_SCOPE_BOUND: usize = 3;

/// One `ProviderScopeV1` as SMT terms.
pub struct ProviderScopeSmt {
    /// `provider` — open vocabulary, equality-matched (a scalar, not a set).
    pub provider: Z3String,
    /// `any_endpoint_host` — the endpoint dimension's wildcard bit.
    pub any_endpoint_host: Bool,
    /// `endpoint_host` — equality-matched when pinned.
    pub endpoint_host: Z3String,
    /// `any_model` — the model dimension's wildcard bit.
    pub any_model: Bool,
    /// `models` — the model dimension's set half.
    pub models: Set,
}

impl ProviderScopeSmt {
    /// A fully symbolic scope; `prefix` keeps distinct scopes distinct.
    pub fn fresh(prefix: &str) -> Self {
        Self {
            provider: Z3String::new_const(format!("{prefix}_provider")),
            any_endpoint_host: Bool::new_const(format!("{prefix}_any_endpoint_host")),
            endpoint_host: Z3String::new_const(format!("{prefix}_endpoint_host")),
            any_model: Bool::new_const(format!("{prefix}_any_model")),
            models: Set::new_const(format!("{prefix}_models"), &Sort::string()),
        }
    }
}

/// The egress-class binding as SMT terms: [`EGRESS_SCOPE_BOUND`] scope
/// slots with presence bits (an absent slot's contents are irrelevant —
/// every use is guarded by its presence bit) plus the request-class dim.
pub struct EgressSmt {
    /// Which slots hold a scope.
    pub scope_present: [Bool; EGRESS_SCOPE_BOUND],
    /// The slots themselves.
    pub scopes: [ProviderScopeSmt; EGRESS_SCOPE_BOUND],
    /// `any_request_class` — the request-class dimension's wildcard bit.
    pub any_request_class: Bool,
    /// `request_classes` — the request-class dimension's set half.
    pub request_classes: Set,
}

impl EgressSmt {
    /// A fully symbolic binding; `prefix` keeps distinct bindings distinct.
    pub fn fresh(prefix: &str) -> Self {
        Self {
            scope_present: std::array::from_fn(|i| {
                Bool::new_const(format!("{prefix}_scope{i}_present"))
            }),
            scopes: std::array::from_fn(|i| ProviderScopeSmt::fresh(&format!("{prefix}_scope{i}"))),
            any_request_class: Bool::new_const(format!("{prefix}_any_request_class")),
            request_classes: Set::new_const(format!("{prefix}_request_classes"), &Sort::string()),
        }
    }
}

/// One child scope admitted by one parent scope — the transliteration of
/// the inline closure in the Rust egress arm: provider equal ∧
/// (`p_any_host` ∨ (`¬c_any_host` ∧ hosts equal)) ∧ [`dim_leq`] on models.
/// A parent scoped to "any endpoint of this provider" covers a child that
/// named one; the reverse widens.
pub fn scope_match(child: &ProviderScopeSmt, parent: &ProviderScopeSmt) -> Bool {
    Bool::and(&[
        child.provider.eq(parent.provider.clone()),
        Bool::or(&[
            parent.any_endpoint_host.clone(),
            Bool::and(&[
                child.any_endpoint_host.not(),
                parent.endpoint_host.eq(child.endpoint_host.clone()),
            ]),
        ]),
        dim_leq(
            &child.any_model,
            &child.models,
            &parent.any_model,
            &parent.models,
        ),
    ])
}

/// The egress arm of `is_at_most_as_permissive_as`: the ∀∃ over scopes —
/// every PRESENT child slot admitted ([`scope_match`]) by some PRESENT
/// parent slot — grounded at [`EGRESS_SCOPE_BOUND`], plus [`dim_leq`] on
/// request classes. No quantifiers: the ∀ is a conjunction over child
/// slots, the ∃ a disjunction over parent slots.
pub fn egress_leq(child: &EgressSmt, parent: &EgressSmt) -> Bool {
    let mut conjuncts: Vec<Bool> = Vec::with_capacity(EGRESS_SCOPE_BOUND + 1);
    for i in 0..EGRESS_SCOPE_BOUND {
        let admitted = Bool::or(
            &(0..EGRESS_SCOPE_BOUND)
                .map(|j| {
                    Bool::and(&[
                        parent.scope_present[j].clone(),
                        scope_match(&child.scopes[i], &parent.scopes[j]),
                    ])
                })
                .collect::<Vec<_>>(),
        );
        conjuncts.push(child.scope_present[i].implies(&admitted));
    }
    conjuncts.push(dim_leq(
        &child.any_request_class,
        &child.request_classes,
        &parent.any_request_class,
        &parent.request_classes,
    ));
    Bool::and(&conjuncts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use z3::SatResult;

    /// The closure-proof shape: a `Sat` vacuity guard on the antecedent
    /// FIRST (a buggy always-false encoding must not prove the theorem
    /// vacuously), then `antecedent ∧ ¬consequent` must be `Unsat` —
    /// asserted with `assert_eq!`, so an `Unknown` verdict FAILS
    /// structurally rather than reading as success.
    fn assert_proved(antecedent: &Bool, consequent: &Bool) {
        let vacuity = solver();
        vacuity.assert(antecedent);
        assert_eq!(
            vacuity.check(),
            SatResult::Sat,
            "vacuity guard: the antecedent must be satisfiable"
        );
        let proof = solver();
        proof.assert(antecedent);
        proof.assert(consequent.not());
        assert_eq!(proof.check(), SatResult::Unsat);
    }

    #[test]
    fn admission_leq_is_reflexive() {
        let a = AdmissionSmt::fresh("a");
        let leq = admission_leq(&a, &a);
        let vacuity = solver();
        vacuity.assert(&leq);
        assert_eq!(vacuity.check(), SatResult::Sat);
        let proof = solver();
        proof.assert(leq.not());
        assert_eq!(proof.check(), SatResult::Unsat);
    }

    #[test]
    fn admission_narrowing_composes() {
        let a = AdmissionSmt::fresh("a");
        let b = AdmissionSmt::fresh("b");
        let c = AdmissionSmt::fresh("c");
        let antecedent = Bool::and(&[admission_leq(&a, &b), admission_leq(&b, &c)]);
        assert_proved(&antecedent, &admission_leq(&a, &c));
    }

    #[test]
    fn signing_leq_is_reflexive() {
        let a = SigningSmt::fresh("a");
        let leq = signing_leq(&a, &a);
        let vacuity = solver();
        vacuity.assert(&leq);
        assert_eq!(vacuity.check(), SatResult::Sat);
        let proof = solver();
        proof.assert(leq.not());
        assert_eq!(proof.check(), SatResult::Unsat);
    }

    #[test]
    fn signing_narrowing_composes() {
        let a = SigningSmt::fresh("a");
        let b = SigningSmt::fresh("b");
        let c = SigningSmt::fresh("c");
        let antecedent = Bool::and(&[signing_leq(&a, &b), signing_leq(&b, &c)]);
        assert_proved(&antecedent, &signing_leq(&a, &c));
    }

    #[test]
    fn egress_leq_is_reflexive() {
        let a = EgressSmt::fresh("a");
        let leq = egress_leq(&a, &a);
        let vacuity = solver();
        vacuity.assert(&leq);
        assert_eq!(vacuity.check(), SatResult::Sat);
        let proof = solver();
        proof.assert(leq.not());
        assert_eq!(proof.check(), SatResult::Unsat);
    }

    /// The BOUNDED (N = [`EGRESS_SCOPE_BOUND`]) egress closure theorem
    /// (finding F2): transitivity over fully symbolic bindings within the
    /// grounded slot count. [`scope_match_is_transitive`] is what carries
    /// the argument to arbitrary N.
    #[test]
    fn egress_narrowing_composes() {
        let a = EgressSmt::fresh("a");
        let b = EgressSmt::fresh("b");
        let c = EgressSmt::fresh("c");
        let antecedent = Bool::and(&[egress_leq(&a, &b), egress_leq(&b, &c)]);
        assert_proved(&antecedent, &egress_leq(&a, &c));
    }

    /// The N-independent lemma behind the bounded theorem — the ∀∃-lift:
    /// for ANY scope counts, `egress_leq(A, B) ∧ egress_leq(B, C)` gives
    /// every present A-scope some present B-scope admitting it (the ∃),
    /// that B-scope some present C-scope admitting IT, and this lemma
    /// composes the two matches — so every present A-scope is admitted by a
    /// present C-scope. The request-class dimension composes by `dim_leq`
    /// transitivity, which the bounded theorem already exercises
    /// symbolically. Together they make the N=3 bound an honest proof
    /// device rather than a hope.
    #[test]
    fn scope_match_is_transitive() {
        let a = ProviderScopeSmt::fresh("a");
        let b = ProviderScopeSmt::fresh("b");
        let c = ProviderScopeSmt::fresh("c");
        let antecedent = Bool::and(&[scope_match(&a, &b), scope_match(&b, &c)]);
        assert_proved(&antecedent, &scope_match(&a, &c));
    }

    /// A ground predicate is satisfiable iff it folds to `true`.
    fn holds(pred: &Bool) -> bool {
        let s = solver();
        s.assert(pred);
        matches!(s.check(), SatResult::Sat)
    }

    fn ground_scope(provider: &str, any_host: bool, host: &str) -> ProviderScopeSmt {
        ProviderScopeSmt {
            provider: Z3String::from(provider),
            any_endpoint_host: Bool::from_bool(any_host),
            endpoint_host: Z3String::from(host),
            any_model: Bool::from_bool(true),
            models: Set::empty(&Sort::string()),
        }
    }

    /// Finding F1, pinned executable: the egress order is a PREORDER —
    /// `A ≤ B ∧ B ≤ A` with `A ≠ B` is reachable, because an any-host
    /// scope absorbs a pinned-host sibling of the same provider. So no
    /// future "grants equal?" comparison may be built from `≤ ∧ ≥`.
    #[test]
    fn egress_leq_is_not_antisymmetric() {
        let absent = || ground_scope("", false, "");
        // A: one any-host scope for the provider.
        let a = EgressSmt {
            scope_present: [true, false, false].map(Bool::from_bool),
            scopes: [
                ground_scope("openai_compatible", true, ""),
                absent(),
                absent(),
            ],
            any_request_class: Bool::from_bool(true),
            request_classes: Set::empty(&Sort::string()),
        };
        // B: the same scope PLUS a pinned-host sibling the any-host scope
        // absorbs. Structurally a different binding.
        let b = EgressSmt {
            scope_present: [true, true, false].map(Bool::from_bool),
            scopes: [
                ground_scope("openai_compatible", true, ""),
                ground_scope("openai_compatible", false, "api.groq.com"),
                absent(),
            ],
            any_request_class: Bool::from_bool(true),
            request_classes: Set::empty(&Sort::string()),
        };
        assert!(holds(&egress_leq(&a, &b)), "A ≤ B must hold");
        assert!(
            holds(&egress_leq(&b, &a)),
            "B ≤ A must hold too: a preorder"
        );
    }
}
