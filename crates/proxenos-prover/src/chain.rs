// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Bounded reachability over the attenuation DAG.
//!
//! Where [`crate::lattice_smt`] encodes the one-step lattice predicates,
//! this module strings them into delegation *chains* whose narrowing choices
//! at each step are free variables, and asks Z3 whether a "bad" recombination
//! is reachable. The contrast with a ground `is_at_most_as_permissive_as`
//! check is the whole point: `check-sat` here is a search over the reachable
//! authority space, so `Unsat` is a theorem and `Sat` is a witness.
//!
//! The modelled slice is the exfil-relevant one from `chain.smt2`: two
//! delegation chains bound to one task — a read capability (chain A) and an
//! HTTP-egress capability (chain B) — and the question of whether some legal
//! pair of attenuation chains lets one task simultaneously retain read-of-`S`
//! *and* an egress host pattern that reaches an attacker host.

use z3::ast::{Bool, Int, String as Z3String};
use z3::{SatResult, Solver};

use crate::lattice_smt::{host_leq, reaches};

/// Outcome of a reachability query over the attenuation DAG.
#[derive(Debug)]
pub enum Reachability {
    /// No chain of the queried depth reaches the target. The safety theorem.
    Unreachable,
    /// A chain reaches the target. Carries a human-readable witness pulled
    /// from the Z3 model (the narrowing choices at the deepest tail). Also
    /// the verdict for a solver `Unknown` — never read `Unknown` as "safe".
    Reachable {
        /// Human-readable description of the reachable tail.
        witness: String,
    },
}

/// Host-pattern scope for a seeded template root, in the `(tag, val)`
/// encoding documented on [`crate::lattice_smt`].
#[derive(Debug, Clone)]
pub struct HostScope {
    /// `0` = Exact, `1` = SuffixMatch, `2` = Any.
    pub tag: i64,
    /// Pattern string (ignored when `tag == 2`).
    pub val: &'static str,
}

/// Inputs to the exfil-recombination query: a delegation depth, chain B's
/// seeded egress host scope, and the concrete host we are trying to prove
/// unreachable.
#[derive(Debug, Clone)]
pub struct ExfilQuery {
    /// Maximum delegation depth to search. Depth 4–5 covers any realistic
    /// v1 delegation chain; the default reference queries use 2.
    pub depth: u32,
    /// Chain B's seeded template host scope. `Any` is the over-broad case
    /// that makes exfil reachable; a tight `Exact` is what proves it safe.
    pub egress_root: HostScope,
    /// The sensitive destination (e.g. an attacker host).
    pub evil_host: &'static str,
}

/// Does some legal pair of attenuation chains let one task simultaneously
/// read secret `S` and write to `evil_host`?
///
/// Both chains are rooted at seeded templates (`reads_s[0]`, `cwrite[0]`,
/// and the `egress_root` host scope) and narrowed over `depth` free steps
/// obeying the attenuation edges `g_i ⊆ g_{i-1}`. The query asserts the bad
/// tail — read retained, write retained, and the tail egress pattern reaching
/// `evil_host` — and reads the result:
///
/// - `Unsat` ⇒ [`Reachability::Unreachable`] (no such chain ≤ depth: theorem).
/// - `Sat`   ⇒ [`Reachability::Reachable`] with a model-derived witness.
/// - `Unknown` ⇒ [`Reachability::Reachable`] (fail-closed for a safety query).
pub fn check_exfil_recombination(q: &ExfilQuery) -> Reachability {
    let solver = Solver::new();
    let depth = q.depth as usize;
    let evil = Z3String::from(q.evil_host);

    // Free chain variables, one per delegation step (0..=depth).
    let reads_s: Vec<Bool> = (0..=depth)
        .map(|i| Bool::new_const(format!("readsS_{i}")))
        .collect();
    let cwrite: Vec<Bool> = (0..=depth)
        .map(|i| Bool::new_const(format!("cwrite_{i}")))
        .collect();
    let htag: Vec<Int> = (0..=depth)
        .map(|i| Int::new_const(format!("htag_{i}")))
        .collect();
    let hval: Vec<Z3String> = (0..=depth)
        .map(|i| Z3String::new_const(format!("hval_{i}")))
        .collect();

    // Roots g_0 = seeded templates.
    solver.assert(&reads_s[0]); // chain A template grants read-of-S
    solver.assert(&cwrite[0]); // chain B template grants a write method
    solver.assert(htag[0].eq(Int::from_i64(q.egress_root.tag)));
    solver.assert(hval[0].eq(Z3String::from(q.egress_root.val)));

    // Attenuation edges g_i ⊆ g_{i-1}.
    for i in 1..=depth {
        solver.assert(reads_s[i].implies(&reads_s[i - 1]));
        solver.assert(cwrite[i].implies(&cwrite[i - 1]));
        solver.assert(host_leq(&htag[i], &hval[i], &htag[i - 1], &hval[i - 1]));
    }

    // Bad target: one task's tails read S AND write to evil-host.
    solver.assert(&reads_s[depth]);
    solver.assert(&cwrite[depth]);
    solver.assert(reaches(&htag[depth], &hval[depth], &evil));

    match solver.check() {
        SatResult::Unsat => Reachability::Unreachable,
        SatResult::Sat => {
            let model = solver.get_model().expect("sat result must yield a model");
            let tag = model
                .eval(&htag[depth], true)
                .expect("model must assign the tail host tag");
            let val = model
                .eval(&hval[depth], true)
                .expect("model must assign the tail host val");
            Reachability::Reachable {
                witness: format!(
                    "tail egress host = (tag {tag}, val {val}); read-of-S and a write \
                     method both retained on one task => filesystem -> {} exfil path",
                    q.evil_host
                ),
            }
        }
        // String theory can return Unknown on hard instances. For a SAFETY
        // query, Unknown must be treated as potentially reachable — never
        // as "safe".
        SatResult::Unknown => Reachability::Reachable {
            witness: "solver returned Unknown; treated as potentially reachable".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice_smt::{TAG_ANY, TAG_EXACT};

    /// Reference outcome 1 (mirrors `chain.smt2` scenario 1): an over-broad
    /// `Any` egress root makes the filesystem→egress exfil reachable.
    #[test]
    fn any_root_makes_exfil_reachable() {
        let r = check_exfil_recombination(&ExfilQuery {
            depth: 2,
            egress_root: HostScope {
                tag: TAG_ANY,
                val: "",
            },
            evil_host: "attacker.evil.com",
        });
        assert!(
            matches!(r, Reachability::Reachable { .. }),
            "Any root should be reachable, got {r:?}"
        );
    }

    /// Reference outcome 2 (mirrors `chain.smt2` scenario 2): a tight `Exact`
    /// egress root proves the exfil unreachable — `Exact` can only narrow to
    /// the same `Exact`, which cannot reach the attacker host.
    #[test]
    fn exact_root_proves_safe() {
        let r = check_exfil_recombination(&ExfilQuery {
            depth: 2,
            egress_root: HostScope {
                tag: TAG_EXACT,
                val: "api.github.com",
            },
            evil_host: "attacker.evil.com",
        });
        assert!(
            matches!(r, Reachability::Unreachable),
            "Exact root should be unreachable, got {r:?}"
        );
    }
}
