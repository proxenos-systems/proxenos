// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SMT transliterations of the `proxenos-capabilities` lattice predicates.
//!
//! Each function here is a faithful, arm-for-arm rendering of a hand-written
//! lattice rule in `proxenos_capabilities::grant`. They are intentionally
//! *independent* of the Rust implementation: the differential test
//! (`tests/lattice_differential.rs`) is what keeps the two in lockstep, and
//! its value depends on these being a genuinely separate encoding rather
//! than a thin wrapper over the Rust code.
//!
//! # Host-pattern tag encoding
//!
//! [`HostPattern`](proxenos_capabilities::HostPattern) is modelled as an
//! `(Int tag, String val)` pair, matching the runnable `chain.smt2` model:
//!
//! | tag | variant            | `val`                       |
//! |-----|--------------------|-----------------------------|
//! | 0   | `Exact(s)`         | `s`                         |
//! | 1   | `SuffixMatch(s)`   | `s` (e.g. `".example.com"`) |
//! | 2   | `Any`              | unused                      |
//!
//! The Z3 string method `a.suffix(b)` is `str.suffixof(a, b)` — "`a` is a
//! suffix of `b`" — which is exactly the `b.ends_with(a)` semantics the Rust
//! `HostPattern::is_subset_of` uses. Apex-exclusion for `SuffixMatch` is
//! carried by the leading dot in `val` (`".example.com"`), not by special
//! casing here.

use z3::ast::{Bool, Int, String as Z3String};

/// `HostPattern::Exact` discriminant.
pub const TAG_EXACT: i64 = 0;
/// `HostPattern::SuffixMatch` discriminant.
pub const TAG_SUFFIX: i64 = 1;
/// `HostPattern::Any` discriminant.
pub const TAG_ANY: i64 = 2;

/// Does the host pattern `(tag, val)` admit the concrete host `host`?
///
/// Transliteration of the reachability half of `HostPattern`:
/// `Any` admits everything; `Exact(v)` admits exactly `v`; `SuffixMatch(v)`
/// admits any host of which `v` is a suffix.
pub fn reaches(tag: &Int, val: &Z3String, host: &Z3String) -> Bool {
    let is_any = tag.eq(Int::from_i64(TAG_ANY));
    let is_exact = Bool::and(&[tag.eq(Int::from_i64(TAG_EXACT)), val.eq(host.clone())]);
    let is_suffix = Bool::and(&[tag.eq(Int::from_i64(TAG_SUFFIX)), val.suffix(host.clone())]);
    Bool::or(&[is_any, is_exact, is_suffix])
}

/// Is the child host pattern `(ct, cv)` a subset of the parent `(pt, pv)`?
///
/// Arm-for-arm transliteration of `HostPattern::is_subset_of`:
///
/// - `(_, Any)` → true            (parent admits everything)
/// - `(Exact c, Exact p)` → `c == p`
/// - `(Exact c, Suffix p)` → `c.ends_with(p)` i.e. `p` is a suffix of `c`
/// - `(Suffix c, Suffix p)` → `c.ends_with(p)`
/// - everything else (incl. `(Any, _)` and `(Suffix, Exact)`) → false
///
/// The "false" arms are simply absent disjuncts.
pub fn host_leq(ct: &Int, cv: &Z3String, pt: &Int, pv: &Z3String) -> Bool {
    let parent_any = pt.eq(Int::from_i64(TAG_ANY));
    let exact_exact = Bool::and(&[
        ct.eq(Int::from_i64(TAG_EXACT)),
        pt.eq(Int::from_i64(TAG_EXACT)),
        cv.eq(pv.clone()),
    ]);
    let exact_suffix = Bool::and(&[
        ct.eq(Int::from_i64(TAG_EXACT)),
        pt.eq(Int::from_i64(TAG_SUFFIX)),
        pv.suffix(cv.clone()),
    ]);
    let suffix_suffix = Bool::and(&[
        ct.eq(Int::from_i64(TAG_SUFFIX)),
        pt.eq(Int::from_i64(TAG_SUFFIX)),
        pv.suffix(cv.clone()),
    ]);
    Bool::or(&[parent_any, exact_exact, exact_suffix, suffix_suffix])
}

#[cfg(test)]
mod tests {
    use super::*;
    use z3::{SatResult, Solver};

    /// A ground predicate is satisfiable iff it folds to `true`.
    fn holds(pred: &Bool) -> bool {
        let s = Solver::new();
        s.assert(pred);
        matches!(s.check(), SatResult::Sat)
    }

    #[test]
    fn suffix_direction_matches_ends_with() {
        // `str.suffixof(".example.com", "api.example.com")` must be true:
        // ".example.com" is a suffix of "api.example.com", mirroring
        // "api.example.com".ends_with(".example.com").
        let dot = Z3String::from(".example.com");
        let host = Z3String::from("api.example.com");
        assert!(holds(&dot.suffix(host.clone())));
        // Reverse must not hold.
        assert!(!holds(&host.suffix(dot)));
    }

    #[test]
    fn reaches_apex_excluded_for_suffix() {
        let tag = Int::from_i64(TAG_SUFFIX);
        let val = Z3String::from(".example.com");
        // Subdomain reached.
        assert!(holds(&reaches(
            &tag,
            &val,
            &Z3String::from("api.example.com")
        )));
        // Apex NOT reached (leading dot excludes it).
        assert!(!holds(&reaches(&tag, &val, &Z3String::from("example.com"))));
    }
}
