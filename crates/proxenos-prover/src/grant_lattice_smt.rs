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
//! # Model boundary (finding F3)
//!
//! Cross-class incomparability is deliberately OUTSIDE the model: the
//! predicates are per-class and there is no class-tag sort. The Rust-side
//! guard is `cross_class_bindings_are_never_comparable` in
//! `proxenos-grants`' order tests.

use z3::ast::{Bool, Set};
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
}
