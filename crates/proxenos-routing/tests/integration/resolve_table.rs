// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic tests for alias resolution (v1.0/6.1, decision 2): the
//! total-ordered **registered alias name ▸ exact known model ▸ NotFound**, and
//! the documented alias-shadows-model behavior.

use proxenos_pools::CapabilityClass;
use proxenos_routing::{AliasTarget, PolicyPreset, Resolution, RouteAlias, resolve};
use std::collections::{BTreeMap, BTreeSet};

fn alias(name: &str, target: AliasTarget) -> RouteAlias {
    RouteAlias {
        name: name.to_string(),
        target,
        policy: None,
        allow_hosted: false,
    }
}

fn alias_map(aliases: Vec<RouteAlias>) -> BTreeMap<String, RouteAlias> {
    aliases.into_iter().map(|a| (a.name.clone(), a)).collect()
}

fn models(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

#[test]
fn resolves_registered_alias_first() {
    let aliases = alias_map(vec![alias(
        "proxenos/small",
        AliasTarget::Class(CapabilityClass::Small),
    )]);
    let known = models(&["qwen3-7b", "gpt-oss-120b"]);
    assert_eq!(
        resolve(&aliases, "proxenos/small", &known),
        Resolution::Alias(alias(
            "proxenos/small",
            AliasTarget::Class(CapabilityClass::Small)
        ))
    );
}

#[test]
fn resolves_exact_known_model_when_not_an_alias() {
    let aliases = alias_map(vec![]);
    let known = models(&["qwen3-7b", "gpt-oss-120b"]);
    assert_eq!(
        resolve(&aliases, "qwen3-7b", &known),
        Resolution::ExactModel("qwen3-7b".to_string())
    );
}

#[test]
fn unknown_string_is_not_found() {
    let aliases = alias_map(vec![alias(
        "proxenos/small",
        AliasTarget::Class(CapabilityClass::Small),
    )]);
    let known = models(&["qwen3-7b"]);
    assert_eq!(
        resolve(&aliases, "does-not-exist", &known),
        Resolution::NotFound
    );
}

#[test]
fn alias_shadows_a_colliding_model_id() {
    // An alias named exactly like a real model id wins — the operator's
    // explicit choice (decision 2). Here `gpt-oss-120b` is BOTH a known model
    // and an alias pointing at a different model; resolution returns the alias.
    let shadow = alias(
        "gpt-oss-120b",
        AliasTarget::Model("some-other-model".to_string()),
    );
    let aliases = alias_map(vec![shadow.clone()]);
    let known = models(&["gpt-oss-120b"]);
    assert_eq!(
        resolve(&aliases, "gpt-oss-120b", &known),
        Resolution::Alias(shadow)
    );
}

#[test]
fn model_alias_target_round_trips_its_policy_and_flag() {
    // A non-default alias carries its preset + hosted opt-in through resolution.
    let a = RouteAlias {
        name: "fast-local".to_string(),
        target: AliasTarget::Class(CapabilityClass::Mid),
        policy: Some(PolicyPreset::PreferFastest),
        allow_hosted: true,
    };
    let aliases = alias_map(vec![a.clone()]);
    let known = BTreeSet::new();
    match resolve(&aliases, "fast-local", &known) {
        Resolution::Alias(got) => {
            assert_eq!(got.policy, Some(PolicyPreset::PreferFastest));
            assert!(got.allow_hosted);
            assert_eq!(got.target, AliasTarget::Class(CapabilityClass::Mid));
        }
        other => panic!("expected Alias, got {other:?}"),
    }
}
