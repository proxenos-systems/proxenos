// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Differential tests: each SMT encoding in `proxenos-prover` is an
//! independent second implementation of a hand-written order, checked
//! against the Rust original on every generated input.
//!
//! Two orders are covered (one test binary on purpose — macOS test-binary
//! count is the dev-loop bottleneck, docs/future/0024):
//!
//! - the capability host-pattern lattice: `HostPattern::is_subset_of` vs
//!   `lattice_smt::host_leq`;
//! - the grant launch-class orders (gortyn/1.1; ADR 0029 decision 7):
//!   `Binding::is_at_most_as_permissive_as` vs
//!   `grant_lattice_smt::{admission_leq, signing_leq, egress_leq}`.
//!
//! For every generated `(child, parent)` pair we compare the Rust verdict (a
//! `bool`) against a one-step ground solve: assert the predicate, `check()`,
//! and read `Sat` as "the order holds". Agreement on every input means a bug
//! in the Rust `match` and a bug in the SMT encoding cannot share a blind
//! spot — the same spirit as the `compile_fail` doctests that pin
//! `CapabilityCheckPass` / `Secret`.
//!
//! Grant strategies are deliberately UNFILTERED: both sides are total
//! functions of the same fields (the Rust order never validates), so
//! wire-inexpressible combinations still have to agree. The bridge
//! functions below are the only place Rust binding types meet Z3 values.
//!
//! Sibling to `proxenos-capabilities/tests/attenuation_proptest.rs`, which
//! checks the Rust impl against hand-written table expectations; this checks
//! it against an independent formalization. Default 1024 cases; override with
//! `PROPTEST_CASES` (the nightly lane runs `PROPTEST_CASES=10000`).
//!
//! Behind the `smt` feature, as the whole crate is; `smt_feature_guard.rs`
//! fails a gate or CI run that drops it.

#![cfg(feature = "smt")]

use proptest::prelude::*;
use proxenos_capabilities::HostPattern;
use proxenos_grants::binding::{SIGN_KIND_USERAUTH, SIGN_KINDS};
use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_prover::grant_lattice_smt::{
    AdmissionSmt, EGRESS_SCOPE_BOUND, EgressSmt, ProviderScopeSmt, SigningSmt, admission_leq,
    egress_leq, signing_leq, solver as grant_solver,
};
use proxenos_prover::lattice_smt::host_leq;
use z3::ast::{Bool, Int, Set, String as Z3String};
use z3::{SatResult, Solver, Sort};

/// Default case count, matching the repo convention in
/// `attenuation_proptest.rs`. Override via `PROPTEST_CASES`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// Fixed alphabet of host patterns, in the spirit of the `dns_host_strategy`
/// in `attenuation_proptest.rs`: a small, hand-picked set that exercises
/// apex/subdomain/suffix/exact relationships and keeps Z3's string theory
/// tractable. Includes a no-leading-dot `SuffixMatch` (apex-inclusive under
/// `ends_with`) to cover that corner.
fn host_pattern_strategy() -> impl Strategy<Value = HostPattern> {
    prop_oneof![
        Just(HostPattern::Any),
        Just(HostPattern::Exact("github.com".to_string())),
        Just(HostPattern::Exact("api.github.com".to_string())),
        Just(HostPattern::Exact("gitlab.com".to_string())),
        Just(HostPattern::SuffixMatch(".github.com".to_string())),
        Just(HostPattern::SuffixMatch(".com".to_string())),
        Just(HostPattern::SuffixMatch("github.com".to_string())),
        Just(HostPattern::SuffixMatch(".openai.com".to_string())),
    ]
}

/// Map a `HostPattern` to the `(tag, val)` SMT encoding used by `host_leq`.
fn host_to_smt(h: &HostPattern) -> (Int, Z3String) {
    use proxenos_prover::lattice_smt::{TAG_ANY, TAG_EXACT, TAG_SUFFIX};
    match h {
        HostPattern::Exact(s) => (Int::from_i64(TAG_EXACT), Z3String::from(s.as_str())),
        HostPattern::SuffixMatch(s) => (Int::from_i64(TAG_SUFFIX), Z3String::from(s.as_str())),
        HostPattern::Any => (Int::from_i64(TAG_ANY), Z3String::from("")),
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// The hand-written `match` and the SMT encoding must agree on every pair.
    #[test]
    fn host_leq_matches_is_subset_of(
        child in host_pattern_strategy(),
        parent in host_pattern_strategy(),
    ) {
        let rust_says = child.is_subset_of(&parent);

        let (ct, cv) = host_to_smt(&child);
        let (pt, pv) = host_to_smt(&parent);
        let solver = Solver::new();
        solver.assert(host_leq(&ct, &cv, &pt, &pv));
        let smt_says = matches!(solver.check(), SatResult::Sat);

        prop_assert_eq!(
            rust_says,
            smt_says,
            "lattice disagreement: child={:?} parent={:?} (rust={}, smt={})",
            child,
            parent,
            rust_says,
            smt_says
        );
    }
}

// ---------------------------------------------------------------------------
// Grant launch-class orders (gortyn/1.1; ADR 0029 decision 7).
// ---------------------------------------------------------------------------

/// Bounded alphabets, the `subset_of` idiom from grants'
/// `order_proptest.rs` — duplicated on purpose (test helpers don't cross
/// crates). The coverage that matters is the shape of the subset relation,
/// not the variety of the strings.
const DIALERS: &[&str] = &["a", "b", "c"];
const SERVICES: &[&str] = &["ssh", "sftp"];
const USERS: &[&str] = &["root", "git", "deploy"];
const KEY_FPS: &[&str] = &["SHA256:kA", "SHA256:kB"];
const HOST_FPS: &[&str] = &["SHA256:hA", "SHA256:hB"];
const NAMESPACES: &[&str] = &["git", "file"];

fn subset_of(alphabet: &'static [&'static str]) -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(0..alphabet.len(), 0..=alphabet.len()).prop_map(move |idxs| {
        let mut v: Vec<String> = idxs.into_iter().map(|i| alphabet[i].to_owned()).collect();
        v.sort();
        v.dedup();
        v
    })
}

fn admission_strategy() -> impl Strategy<Value = SshAdmissionBindingV1> {
    (subset_of(DIALERS), subset_of(SERVICES)).prop_map(|(dialers, services)| {
        SshAdmissionBindingV1 {
            dialer_device_uuids: dialers,
            target_services: services,
        }
    })
}

fn signing_strategy() -> impl Strategy<Value = SshSigningBindingV1> {
    (
        any::<bool>(),
        subset_of(DIALERS),
        subset_of(KEY_FPS),
        subset_of(SIGN_KINDS),
        any::<bool>(),
        subset_of(USERS),
        any::<bool>(),
        subset_of(HOST_FPS),
        any::<bool>(),
        subset_of(NAMESPACES),
    )
        .prop_map(
            |(self_req, requesters, kfps, kinds, any_user, users, any_dest, dfps, unbound, ns)| {
                SshSigningBindingV1 {
                    allow_self_requester: self_req,
                    requester_device_uuids: requesters,
                    key_fingerprints: kfps,
                    kinds,
                    any_user,
                    users,
                    any_destination: any_dest,
                    dest_hostkey_fingerprints: dfps,
                    allow_unbound_destination: unbound,
                    sshsig_namespaces: ns,
                }
            },
        )
}

const PROVIDERS: &[&str] = &["openai_compatible", "anthropic"];
const HOSTS: &[&str] = &["api.groq.com", "api.together.xyz"];
const MODELS: &[&str] = &["m1", "m2"];
const CLASSES: &[&str] = &["small", "mid"];

/// Unfiltered like the rest: wire-invalid shapes (e.g. `any_endpoint_host`
/// with a non-empty host) still have to agree, since both orders are total.
fn scope_strategy() -> impl Strategy<Value = ProviderScopeV1> {
    (
        0..PROVIDERS.len(),
        any::<bool>(),
        0..HOSTS.len(),
        any::<bool>(),
        subset_of(MODELS),
    )
        .prop_map(
            |(provider, any_host, host, any_model, models)| ProviderScopeV1 {
                provider: PROVIDERS[provider].to_owned(),
                any_endpoint_host: any_host,
                endpoint_host: HOSTS[host].to_owned(),
                any_model,
                models,
            },
        )
}

/// Scope counts range over the FULL grounded slot space (0..=bound); the
/// differential is exhaustive within the model bound by construction.
fn egress_strategy() -> impl Strategy<Value = InferenceEgressBindingV1> {
    (
        proptest::collection::vec(scope_strategy(), 0..=EGRESS_SCOPE_BOUND),
        any::<bool>(),
        subset_of(CLASSES),
    )
        .prop_map(|(provider_scopes, any_request_class, request_classes)| {
            InferenceEgressBindingV1 {
                provider_scopes,
                any_request_class,
                request_classes,
            }
        })
}

/// Ground bridge: a concrete string list as a ground Z3 `Set` term.
fn ground_set(items: &[String]) -> Set {
    let mut set = Set::empty(&Sort::string());
    for item in items {
        set = set.add(&Z3String::from(item.as_str()));
    }
    set
}

fn admission_to_smt(b: &SshAdmissionBindingV1) -> AdmissionSmt {
    AdmissionSmt {
        dialer_device_uuids: ground_set(&b.dialer_device_uuids),
        target_services: ground_set(&b.target_services),
    }
}

fn signing_to_smt(b: &SshSigningBindingV1) -> SigningSmt {
    SigningSmt {
        allow_self_requester: Bool::from_bool(b.allow_self_requester),
        requester_device_uuids: ground_set(&b.requester_device_uuids),
        key_fingerprints: ground_set(&b.key_fingerprints),
        kinds: ground_set(&b.kinds),
        any_user: Bool::from_bool(b.any_user),
        users: ground_set(&b.users),
        any_destination: Bool::from_bool(b.any_destination),
        dest_hostkey_fingerprints: ground_set(&b.dest_hostkey_fingerprints),
        allow_unbound_destination: Bool::from_bool(b.allow_unbound_destination),
        sshsig_namespaces: ground_set(&b.sshsig_namespaces),
    }
}

fn scope_to_smt(s: &ProviderScopeV1) -> ProviderScopeSmt {
    ProviderScopeSmt {
        provider: Z3String::from(s.provider.as_str()),
        any_endpoint_host: Bool::from_bool(s.any_endpoint_host),
        endpoint_host: Z3String::from(s.endpoint_host.as_str()),
        any_model: Bool::from_bool(s.any_model),
        models: ground_set(&s.models),
    }
}

fn egress_to_smt(b: &InferenceEgressBindingV1) -> EgressSmt {
    EgressSmt {
        scope_present: std::array::from_fn(|i| Bool::from_bool(i < b.provider_scopes.len())),
        scopes: std::array::from_fn(|i| {
            scope_to_smt(&b.provider_scopes.get(i).cloned().unwrap_or_default())
        }),
        any_request_class: Bool::from_bool(b.any_request_class),
        request_classes: ground_set(&b.request_classes),
    }
}

/// A ground grant-order predicate is satisfiable iff it folds to `true`.
/// Runs on the module's pinned-tactic [`grant_solver`] — Z3 4.16's default
/// tactic times out refuting ground subset conjunctions (see the module
/// docs of `grant_lattice_smt`).
fn grant_holds(pred: Bool) -> bool {
    let solver = grant_solver();
    solver.assert(pred);
    matches!(solver.check(), SatResult::Sat)
}

proptest! {
    #![proptest_config(cfg())]

    /// The admission arm and its SMT model must agree on every pair.
    #[test]
    fn admission_leq_matches_is_at_most_as_permissive_as(
        child in admission_strategy(),
        parent in admission_strategy(),
    ) {
        let rust_says = Binding::SshAdmissionV1(child.clone())
            .is_at_most_as_permissive_as(&Binding::SshAdmissionV1(parent.clone()));
        let smt_says = grant_holds(admission_leq(
            &admission_to_smt(&child),
            &admission_to_smt(&parent),
        ));
        prop_assert_eq!(
            rust_says,
            smt_says,
            "admission order disagreement: child={:?} parent={:?}",
            child,
            parent
        );
    }

    /// The signing arm and its SMT model must agree on every pair.
    #[test]
    fn signing_leq_matches_is_at_most_as_permissive_as(
        child in signing_strategy(),
        parent in signing_strategy(),
    ) {
        let rust_says = Binding::SshSigningV1(child.clone())
            .is_at_most_as_permissive_as(&Binding::SshSigningV1(parent.clone()));
        let smt_says = grant_holds(signing_leq(
            &signing_to_smt(&child),
            &signing_to_smt(&parent),
        ));
        prop_assert_eq!(
            rust_says,
            smt_says,
            "signing order disagreement: child={:?} parent={:?}",
            child,
            parent
        );
    }

    /// The egress arm and its SMT model must agree on every pair (within
    /// the grounded slot bound, which the strategy spans exhaustively).
    #[test]
    fn egress_leq_matches_is_at_most_as_permissive_as(
        child in egress_strategy(),
        parent in egress_strategy(),
    ) {
        let rust_says = Binding::InferenceEgressV1(child.clone())
            .is_at_most_as_permissive_as(&Binding::InferenceEgressV1(parent.clone()));
        let smt_says = grant_holds(egress_leq(
            &egress_to_smt(&child),
            &egress_to_smt(&parent),
        ));
        prop_assert_eq!(
            rust_says,
            smt_says,
            "egress order disagreement: child={:?} parent={:?}",
            child,
            parent
        );
    }
}

/// Grants' decisive requester-widening counterexample (order_proptest.rs's
/// `the_requester_dimension_is_plain_subset_not_a_wildcard`), re-run through
/// the SMT side: a child naming a peer the parent never named must not be ≤
/// it — a wildcard reading of the requester set would admit it.
#[test]
fn smt_refuses_the_requester_widening_counterexample() {
    let child = SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec!["peer".into()],
        key_fingerprints: vec!["SHA256:kA".into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    };
    let parent = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        ..child.clone()
    };
    assert!(!grant_holds(signing_leq(
        &signing_to_smt(&child),
        &signing_to_smt(&parent)
    )));
}

/// Grants' second decisive counterexample
/// (`unbound_destination_is_not_implied_by_any_destination`): "any
/// identified host" does not imply "a host I cannot identify". The
/// narrowing direction must still hold.
#[test]
fn smt_refuses_unbound_destination_under_any_destination() {
    let child = SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec!["SHA256:kA".into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: true,
        users: vec![],
        any_destination: true,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: true,
        sshsig_namespaces: vec![],
    };
    let parent = SshSigningBindingV1 {
        allow_unbound_destination: false,
        ..child.clone()
    };
    assert!(!grant_holds(signing_leq(
        &signing_to_smt(&child),
        &signing_to_smt(&parent)
    )));
    assert!(grant_holds(signing_leq(
        &signing_to_smt(&parent),
        &signing_to_smt(&child)
    )));
}

/// Grants' third decisive counterexample (the endpoint clause in
/// `an_endpoint_scoped_provider_is_under_an_endpoint_agnostic_one`): a
/// DIFFERENT pinned host is a sideways move, refused in both directions —
/// while pinning under an any-host parent is a legal narrowing.
#[test]
fn smt_refuses_the_endpoint_sideways_move() {
    let scoped = |host: Option<&str>| InferenceEgressBindingV1 {
        provider_scopes: vec![ProviderScopeV1 {
            provider: "openai_compatible".into(),
            any_endpoint_host: host.is_none(),
            endpoint_host: host.unwrap_or("").into(),
            any_model: false,
            models: vec!["m".into()],
        }],
        any_request_class: false,
        request_classes: vec!["mid".into()],
    };
    let narrow = scoped(Some("api.groq.com"));
    let other = scoped(Some("api.together.xyz"));
    let broad = scoped(None);
    assert!(!grant_holds(egress_leq(
        &egress_to_smt(&narrow),
        &egress_to_smt(&other)
    )));
    assert!(!grant_holds(egress_leq(
        &egress_to_smt(&other),
        &egress_to_smt(&narrow)
    )));
    assert!(grant_holds(egress_leq(
        &egress_to_smt(&narrow),
        &egress_to_smt(&broad)
    )));
    assert!(!grant_holds(egress_leq(
        &egress_to_smt(&broad),
        &egress_to_smt(&narrow)
    )));
}
