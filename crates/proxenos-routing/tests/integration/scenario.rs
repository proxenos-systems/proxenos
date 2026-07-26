// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The 6.2 scenario table — the milestone's center of mass. Every filter
//! dimension (local-only, hosted-flagged, class-floor, exact-model,
//! unclassified-exclusion, context-fit, headroom-exhausted, paged-out-penalty,
//! no-eligible-with-near-misses), swept across the presets where the preset can
//! change the outcome.
//!
//! Hard filtering is preset-independent (it runs before scoring), so the
//! filter-dimension tests assert the *survivor set* is identical under every
//! preset; the scoring-dependent dimensions assert the *ranking*.

use crate::common::*;
use proxenos_pools::{BackendKind, CapabilityClass, Modality, Residency, SovereigntyClass};
use proxenos_routing::{
    AliasTarget, ApiFlavor, DefaultScorer, FilterStage, PolicyPreset, RegistrySnapshot,
    ResolvedKind, RouteAlias, RouteOutcome, RouteRequest, RouterState, decide, flavor_admits_kind,
};
use proxenos_types::PoolId;

fn route(snapshot: &RegistrySnapshot, req: &RouteRequest, preset: PolicyPreset) -> RouteOutcome {
    decide(req, snapshot, &RouterState::new(), &DefaultScorer, preset)
}

fn chain_ids(outcome: &RouteOutcome) -> Vec<PoolId> {
    match outcome {
        RouteOutcome::Decided(d) => d.chain.iter().map(|c| c.pool_id).collect(),
        other => panic!("expected Decided, got {other:?}"),
    }
}

fn contains(outcome: &RouteOutcome, id: PoolId) -> bool {
    chain_ids(outcome).contains(&id)
}

// =============================================================================
// local-only / hosted-flagged: the fail-closed gate
// =============================================================================

/// A local + a hosted pool of the same class. Gate closed ⇒ every preset routes
/// to the local pool only; the hosted pool is silently excluded (no near-miss
/// report on a successful decision).
#[test]
fn local_only_excludes_hosted_under_every_preset() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("claude-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/mid"), preset);
        assert_eq!(chain_ids(&out), vec![pid(1)], "preset {preset:?}");
    }
}

/// The same registry with the request's `allow_hosted` flag set admits the
/// hosted pool into the chain under every preset.
#[test]
fn hosted_flag_admits_hosted_under_every_preset() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("claude-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let mut req = request("proxenos/mid");
    req.allow_hosted = true;

    for preset in PRESETS {
        let out = route(&snap, &req, preset);
        assert!(contains(&out, pid(2)), "hosted missing under {preset:?}");
        assert_eq!(chain_ids(&out).len(), 2, "preset {preset:?}");
    }
}

/// `allow_hosted` may also come from the alias, not just the request (decision
/// 1's per-alias opt-in). The request keeps the flag default-false.
#[test]
fn alias_allow_hosted_opens_the_gate() {
    let hosted_alias = RouteAlias {
        name: "mid-any".to_string(),
        target: AliasTarget::Class(CapabilityClass::Mid),
        policy: None,
        allow_hosted: true,
    };
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("claude-mid", CapabilityClass::Mid)
        .alias(hosted_alias)
        .build();

    let out = route(&snap, &request("mid-any"), PolicyPreset::PreferLocal);
    assert_eq!(chain_ids(&out), vec![pid(2)]);
}

// =============================================================================
// class-floor / exact-model / unclassified-exclusion
// =============================================================================

/// A class-floor admits the floor class and above; lower classes are excluded.
#[test]
fn class_floor_admits_at_or_above_under_every_preset() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "small").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "mid").build())
        .pool(PoolBuilder::new(pid(3), bid(1), "large").build())
        .pool(PoolBuilder::new(pid(4), bid(1), "frontier").build())
        .class("small", CapabilityClass::Small)
        .class("mid", CapabilityClass::Mid)
        .class("large", CapabilityClass::Large)
        .class("frontier", CapabilityClass::Frontier)
        .alias(class_alias("proxenos/large", CapabilityClass::Large))
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/large"), preset);
        let mut ids = chain_ids(&out);
        ids.sort_by_key(|p| p.to_string());
        assert_eq!(ids, vec![pid(3), pid(4)], "preset {preset:?}");
    }
}

/// An exact-model target bypasses class entirely — even an unclassified model
/// routes when named exactly.
#[test]
fn exact_model_bypasses_class() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        // "mystery" has no override and no params ⇒ unclassified.
        .pool(PoolBuilder::new(pid(1), bid(1), "mystery").build())
        .build();

    let out = route(&snap, &request("mystery"), PolicyPreset::PreferLocal);
    match &out {
        RouteOutcome::Decided(d) => {
            assert_eq!(
                d.resolution,
                ResolvedKind::ExactModel("mystery".to_string())
            );
            assert_eq!(chain_ids(&out), vec![pid(1)]);
        }
        other => panic!("expected Decided, got {other:?}"),
    }
}

/// Under a class floor, an unclassified pool is excluded while a classified peer
/// survives (the Amendment 07 filtering contract — distinct from the capability
/// scoring floor).
#[test]
fn unclassified_excluded_from_class_floor() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "classified-large").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "unclassified").build())
        .class("classified-large", CapabilityClass::Large)
        .alias(class_alias("proxenos/large", CapabilityClass::Large))
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/large"), preset);
        assert_eq!(chain_ids(&out), vec![pid(1)], "preset {preset:?}");
        assert!(
            !contains(&out, pid(2)),
            "unclassified routed under {preset:?}"
        );
    }
}

// =============================================================================
// the Any target (v1.0/7.4 — the fresh-install default)
// =============================================================================

/// The fresh-install row: a single unclassified local pool (no adapter
/// reports params; no override set yet) routes through the seeded
/// `proxenos/default` (`AliasTarget::Any`) with ZERO operator action, under
/// every preset — while the class-floored `proxenos/small` still excludes
/// it (the conservative floor rule is untouched; `Any` declares no floor).
#[test]
fn fresh_install_routes_through_the_any_default() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "fresh-unclassified").build())
        .alias(proxenos_routing::default_any_alias())
        .alias(class_alias("proxenos/small", CapabilityClass::Small))
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/default"), preset);
        match &out {
            RouteOutcome::Decided(d) => {
                assert_eq!(
                    d.resolution,
                    ResolvedKind::Alias("proxenos/default".to_string()),
                    "preset {preset:?}"
                );
                assert_eq!(chain_ids(&out), vec![pid(1)], "preset {preset:?}");
            }
            other => panic!("expected Decided under {preset:?}, got {other:?}"),
        }
        // The class floor stays conservative on the SAME registry.
        let floored = route(&snap, &request("proxenos/small"), preset);
        assert!(
            matches!(floored, RouteOutcome::NoEligible(_)),
            "the Small floor must still exclude the unclassified pool ({preset:?})"
        );
    }
}

/// The hosted gate is structural and survives `Any`: an Any alias with
/// `allow_hosted = false` (the seeded default) never admits a hosted pool,
/// even when it is the only pool — `Any` widens the TARGET match, never the
/// gate.
#[test]
fn any_target_keeps_the_hosted_gate_closed() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-unclassified").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("claude-mid", CapabilityClass::Mid)
        .alias(proxenos_routing::default_any_alias())
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/default"), preset);
        assert_eq!(
            chain_ids(&out),
            vec![pid(1)],
            "hosted must stay gated under Any ({preset:?})"
        );
    }

    // Hosted-only registry + the closed gate ⇒ no eligible, with the hosted
    // near-miss attributed to the gate (not the target match).
    let hosted_only = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("claude-mid", CapabilityClass::Mid)
        .alias(proxenos_routing::default_any_alias())
        .build();
    let out = route(
        &hosted_only,
        &request("proxenos/default"),
        PolicyPreset::PreferLocal,
    );
    match out {
        RouteOutcome::NoEligible(n) => {
            assert!(
                n.near_misses
                    .iter()
                    .any(|m| m.eliminated_by == FilterStage::HostedGate),
                "the hosted pool's near-miss must name the gate"
            );
        }
        other => panic!("expected NoEligible, got {other:?}"),
    }
}

/// Under `Any`, an unclassified pool is admitted but ranks at the scorer's
/// capability floor: with `PreferLargestModel`, a classified Frontier peer
/// outranks it while both stay in the chain (admission ≠ preference).
#[test]
fn any_target_ranks_unclassified_at_the_capability_floor() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "unclassified").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "big-frontier").build())
        .class("big-frontier", CapabilityClass::Frontier)
        .alias(proxenos_routing::default_any_alias())
        .build();

    let out = route(
        &snap,
        &request("proxenos/default"),
        PolicyPreset::PreferLargestModel,
    );
    assert_eq!(
        chain_ids(&out),
        vec![pid(2), pid(1)],
        "the classified Frontier pool must outrank the unclassified one"
    );
}

// =============================================================================
// context-fit
// =============================================================================

/// `min_context` admits only pools whose stated window is large enough; an
/// unknown window is a conservative miss.
#[test]
fn context_fit_filters_small_and_unknown_windows() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "big-ctx")
                .context_window(200_000)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "small-ctx")
                .context_window(32_768)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(3), bid(1), "no-ctx")
                .no_context_window()
                .build(),
        )
        .class("big-ctx", CapabilityClass::Mid)
        .class("small-ctx", CapabilityClass::Mid)
        .class("no-ctx", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let mut req = request("proxenos/mid");
    req.min_context = Some(100_000);

    for preset in PRESETS {
        let out = route(&snap, &req, preset);
        assert_eq!(chain_ids(&out), vec![pid(1)], "preset {preset:?}");
    }
}

/// A required modality is enforced.
#[test]
fn modality_filter_excludes_text_only_pool() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "vision")
                .modality(vec![Modality::Text, Modality::Vision])
                .build(),
        )
        .pool(PoolBuilder::new(pid(2), bid(1), "text-only").build())
        .class("vision", CapabilityClass::Mid)
        .class("text-only", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let mut req = request("proxenos/mid");
    req.required_modality = Some(Modality::Vision);

    let out = route(&snap, &req, PolicyPreset::PreferLocal);
    assert_eq!(chain_ids(&out), vec![pid(1)]);
}

// =============================================================================
// headroom-exhausted / paged-out-penalty (scoring dimensions)
// =============================================================================

/// Two all-else-equal local pools on different backends; the saturated backend's
/// pool ranks below the idle one under every preset (all weight headroom > 0).
#[test]
fn headroom_exhausted_ranks_last_under_every_preset() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).budget(4).build())
        .backend(BackendBuilder::local(bid(2)).budget(4).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "idle").build())
        .pool(PoolBuilder::new(pid(2), bid(2), "saturated").build())
        .class("idle", CapabilityClass::Mid)
        .class("saturated", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let state = RouterState::new();
    state.set_in_flight(bid(2), 4); // backend 2 fully saturated.

    for preset in PRESETS {
        let out = decide(
            &request("proxenos/mid"),
            &snap,
            &state,
            &DefaultScorer,
            preset,
        );
        assert_eq!(chain_ids(&out), vec![pid(1), pid(2)], "preset {preset:?}");
    }
}

/// Two all-else-equal local pools, one paged out; the resident one ranks first
/// under every preset (all weight residency > 0).
#[test]
fn paged_out_ranks_below_resident_under_every_preset() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(
            PoolBuilder::new(pid(1), bid(1), "resident")
                .residency(Residency::Resident)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(2), bid(1), "cold")
                .residency(Residency::PagedOut)
                .build(),
        )
        .class("resident", CapabilityClass::Mid)
        .class("cold", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    for preset in PRESETS {
        let out = route(&snap, &request("proxenos/mid"), preset);
        assert_eq!(chain_ids(&out), vec![pid(1), pid(2)], "preset {preset:?}");
    }
}

// =============================================================================
// no-eligible-with-near-misses (the fail-closed gate report)
// =============================================================================

/// Nothing survives a frontier floor with the gate closed: the two local pools
/// miss on `TargetMatch`, the hosted frontier on `HostedGate`. The near-miss
/// report names each, and the hosted miss names the gate.
#[test]
fn no_eligible_reports_target_and_hosted_gate_near_misses() {
    let snap = no_frontier_locally_snapshot();

    let out = route(
        &snap,
        &request("proxenos/frontier"),
        PolicyPreset::PreferLocal,
    );
    let report = match out {
        RouteOutcome::NoEligible(r) => r,
        other => panic!("expected NoEligible, got {other:?}"),
    };
    assert_eq!(
        report.resolution,
        ResolvedKind::Alias("proxenos/frontier".to_string())
    );

    let stage = |id: PoolId| {
        report
            .near_misses
            .iter()
            .find(|m| m.pool_id == id)
            .unwrap_or_else(|| panic!("no near-miss for {id}"))
            .eliminated_by
    };
    assert_eq!(stage(pid(1)), FilterStage::TargetMatch); // local small
    assert_eq!(stage(pid(2)), FilterStage::TargetMatch); // local mid
    assert_eq!(stage(pid(3)), FilterStage::HostedGate); // hosted frontier
}

/// The same registry with the gate open routes to the hosted frontier pool —
/// the gate, not the preset, is what excluded it.
#[test]
fn opening_the_gate_admits_the_hosted_frontier() {
    let snap = no_frontier_locally_snapshot();
    let mut req = request("proxenos/frontier");
    req.allow_hosted = true;

    let out = route(&snap, &req, PolicyPreset::PreferLocal);
    assert_eq!(chain_ids(&out), vec![pid(3)]);
}

/// A target that is neither a registered alias nor a known model is unresolved.
#[test]
fn unknown_target_is_unresolved() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "known").build())
        .build();

    assert_eq!(
        route(&snap, &request("nonsense"), PolicyPreset::PreferLocal),
        RouteOutcome::Unresolved
    );
}

// =============================================================================
// API-flavor filter (v1.0/7.2)
// =============================================================================

/// oMLX speaks both wire shapes; a hosted Anthropic backend speaks only
/// `/v1/messages`; a hosted OpenAI-compatible backend only
/// `/v1/chat/completions`. The flavor hard-filter admits the right subset under
/// each flavor (the gate is opened so flavor is the only differentiator).
#[test]
fn flavor_filter_admits_only_matching_backends() {
    let snap = three_flavor_snapshot();

    // OpenAI flavor: oMLX + the OpenAI-compatible pool survive; Anthropic misses.
    let mut req = request("proxenos/mid");
    req.allow_hosted = true; // isolate the flavor filter from the hosted gate
    req.api_flavor = Some(ApiFlavor::OpenAiCompatible);
    let out = route(&snap, &req, PolicyPreset::PreferLocal);
    assert!(contains(&out, pid(1)), "oMLX serves the OpenAI shape");
    assert!(
        contains(&out, pid(3)),
        "OpenAI-compatible backend serves it"
    );
    assert!(!contains(&out, pid(2)), "Anthropic backend filtered out");

    // Anthropic flavor: oMLX + the Anthropic pool survive; OpenAI-compatible misses.
    req.api_flavor = Some(ApiFlavor::Anthropic);
    let out = route(&snap, &req, PolicyPreset::PreferLocal);
    assert!(contains(&out, pid(1)), "oMLX serves the Anthropic shape");
    assert!(contains(&out, pid(2)), "Anthropic backend serves it");
    assert!(
        !contains(&out, pid(3)),
        "OpenAI-compatible backend filtered out"
    );
}

/// The load-bearing guard for v1.0/phase-9: `flavor_admits_kind` is a `matches!`
/// allow-list, NOT a compile-checked exhaustive match — adding `BackendKind::
/// LmStudio` does not error if it is omitted from an arm, and the omission would
/// *silently* sever Claude Code from every LM Studio backend. This DIRECT,
/// standalone assertion (not an incidental consequence of a routing row) makes
/// dropping either arm a red build instead of a three-months-later mystery.
/// LM Studio, like oMLX, speaks BOTH wire flavors natively.
#[test]
fn flavor_admits_lm_studio_on_both_flavors() {
    assert!(
        flavor_admits_kind(ApiFlavor::Anthropic, BackendKind::LmStudio),
        "LM Studio must serve the Anthropic /v1/messages flavor"
    );
    assert!(
        flavor_admits_kind(ApiFlavor::OpenAiCompatible, BackendKind::LmStudio),
        "LM Studio must serve the OpenAI /v1/chat/completions flavor"
    );
}

/// An LM Studio pool (Local, dual-flavor) survives the flavor hard-filter under
/// BOTH flavors — the routing-side proof of the `flavor_admits_kind` wiring.
#[test]
fn lm_studio_pool_admitted_under_both_flavors() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::lm_studio(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "lmstudio-mid").build())
        .class("lmstudio-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    for flavor in [ApiFlavor::OpenAiCompatible, ApiFlavor::Anthropic] {
        let mut req = request("proxenos/mid");
        req.api_flavor = Some(flavor);
        let out = route(&snap, &req, PolicyPreset::PreferLocal);
        assert!(
            contains(&out, pid(1)),
            "LM Studio pool admitted under {flavor:?}"
        );
    }
}

/// An LM Studio pool routes with the hosted gate CLOSED (`allow_hosted = false`)
/// — it is `SovereigntyClass::Local`, never gated by `FilterStage::HostedGate`.
/// This is the out-of-box path: the seeded `claude-code` recipe (anthropic flavor,
/// `proxenos/default` → `AliasTarget::Any`) reaches a local LM Studio backend with
/// no recipe edit and no opt-in to "hosted".
#[test]
fn lm_studio_routes_without_allow_hosted() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::lm_studio(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "lmstudio-any").build())
        .alias(proxenos_routing::default_any_alias())
        .build();

    for preset in PRESETS {
        let mut req = request("proxenos/default");
        req.api_flavor = Some(ApiFlavor::Anthropic);
        assert!(!req.allow_hosted, "the gate is closed by default");
        let out = route(&snap, &req, preset);
        assert_eq!(
            chain_ids(&out),
            vec![pid(1)],
            "LM Studio (Local) routes through the Any default with the gate closed, preset {preset:?}"
        );
    }
}

/// The same load-bearing guard for the vLLM backend (the byzantion-arc patch
/// item): `BackendKind::Vllm` was wire-reserved since v1.0/phase-1 but admitted
/// on NEITHER `flavor_admits_kind` arm — fully wired everywhere else and
/// *silently unroutable* (the exact phase-9 trap, one engine later). vLLM
/// serves the native Anthropic `/v1/messages` beside the OpenAI surface on the
/// default server since v0.11.1, so it speaks BOTH wire flavors natively.
#[test]
fn flavor_admits_vllm_on_both_flavors() {
    assert!(
        flavor_admits_kind(ApiFlavor::Anthropic, BackendKind::Vllm),
        "vLLM must serve the Anthropic /v1/messages flavor"
    );
    assert!(
        flavor_admits_kind(ApiFlavor::OpenAiCompatible, BackendKind::Vllm),
        "vLLM must serve the OpenAI /v1/chat/completions flavor"
    );
}

/// The same load-bearing guard for the llama.cpp backend. The Anthropic arm is
/// the one that matters: it is what lets the brokered `claude-code` recipe (an
/// Anthropic-flavor harness) route to a llama.cpp pool at all. Admitting it is
/// grounded in live probes of the server's `/v1/messages`, which returns the
/// genuine Anthropic wire shape — non-streaming, the full streaming SSE event
/// set (`message_start` / `content_block_start` / `content_block_delta` /
/// `content_block_stop` / `message_delta` / `message_stop`), and `tool_use`
/// content blocks with `stop_reason: "tool_use"`. Drop the Anthropic arm and
/// llama.cpp silently stops serving Claude Code while still looking healthy.
#[test]
fn flavor_admits_llama_cpp_on_both_flavors() {
    assert!(
        flavor_admits_kind(ApiFlavor::Anthropic, BackendKind::LlamaCpp),
        "llama.cpp must serve the Anthropic /v1/messages flavor"
    );
    assert!(
        flavor_admits_kind(ApiFlavor::OpenAiCompatible, BackendKind::LlamaCpp),
        "llama.cpp must serve the OpenAI /v1/chat/completions flavor"
    );
}

/// A vLLM pool (Local, dual-flavor, `Resident` under `Pinned`) survives the
/// flavor hard-filter under BOTH flavors — the routing-side proof of the
/// `flavor_admits_kind` wiring.
#[test]
fn vllm_pool_admitted_under_both_flavors() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::vllm(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "vllm-mid").build())
        .class("vllm-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    for flavor in [ApiFlavor::OpenAiCompatible, ApiFlavor::Anthropic] {
        let mut req = request("proxenos/mid");
        req.api_flavor = Some(flavor);
        let out = route(&snap, &req, PolicyPreset::PreferLocal);
        assert!(
            contains(&out, pid(1)),
            "vLLM pool admitted under {flavor:?}"
        );
    }
}

/// A vLLM pool routes with the hosted gate CLOSED (`allow_hosted = false`) —
/// it is `SovereigntyClass::Local`, never gated by `FilterStage::HostedGate`.
/// This is the out-of-box path the seeded `claude-code` recipe takes (anthropic
/// flavor, `proxenos/default` → `AliasTarget::Any`): a dry-run resolves to a
/// local vLLM backend with no recipe edit and no opt-in to "hosted".
#[test]
fn vllm_routes_without_allow_hosted() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::vllm(bid(1)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "vllm-any").build())
        .alias(proxenos_routing::default_any_alias())
        .build();

    for preset in PRESETS {
        let mut req = request("proxenos/default");
        req.api_flavor = Some(ApiFlavor::Anthropic);
        assert!(!req.allow_hosted, "the gate is closed by default");
        let out = route(&snap, &req, preset);
        assert_eq!(
            chain_ids(&out),
            vec![pid(1)],
            "vLLM (Local) routes through the Any default with the gate closed, preset {preset:?}"
        );
    }
}

/// With only a wrong-flavor pool target-eligible, the result is NoEligible and
/// that pool is reported under `FilterStage::Flavor` (not the hosted gate — the
/// gate is open).
#[test]
fn wrong_flavor_only_is_a_flavor_near_miss() {
    let snap = SnapshotBuilder::new()
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .class("claude-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build();

    let mut req = request("proxenos/mid");
    req.allow_hosted = true;
    req.api_flavor = Some(ApiFlavor::OpenAiCompatible);
    let report = match route(&snap, &req, PolicyPreset::PreferLocal) {
        RouteOutcome::NoEligible(r) => r,
        other => panic!("expected NoEligible, got {other:?}"),
    };
    let miss = report
        .near_misses
        .iter()
        .find(|m| m.pool_id == pid(2))
        .expect("a near-miss for the Anthropic pool");
    assert_eq!(miss.eliminated_by, FilterStage::Flavor);
}

/// A dry-run-style request (no flavor constraint) routes across both shapes.
#[test]
fn no_flavor_constraint_admits_all_backends() {
    let snap = three_flavor_snapshot();
    let mut req = request("proxenos/mid");
    req.allow_hosted = true;
    // api_flavor stays None — the dry-run default.
    let out = route(&snap, &req, PolicyPreset::PreferLocal);
    for id in [pid(1), pid(2), pid(3)] {
        assert!(contains(&out, id), "no flavor constraint admits {id}");
    }
}

/// oMLX (pid 1) + a hosted Anthropic (pid 2) + a hosted OpenAI-compatible
/// (pid 3) pool, all Mid, all aliased by `proxenos/mid`.
fn three_flavor_snapshot() -> RegistrySnapshot {
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(BackendBuilder::anthropic(bid(2)).build())
        .backend(BackendBuilder::openrouter(bid(3)).build())
        .pool(PoolBuilder::new(pid(1), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(2), bid(2), "claude-mid")
                .cost(3.0, 15.0)
                .build(),
        )
        .pool(
            PoolBuilder::new(pid(3), bid(3), "or-mid")
                .cost(1.0, 2.0)
                .build(),
        )
        .class("local-mid", CapabilityClass::Mid)
        .class("claude-mid", CapabilityClass::Mid)
        .class("or-mid", CapabilityClass::Mid)
        .alias(class_alias("proxenos/mid", CapabilityClass::Mid))
        .build()
}

/// local small + local mid + a hosted (HostedTrusted) frontier; a frontier
/// floor leaves no local survivor.
fn no_frontier_locally_snapshot() -> RegistrySnapshot {
    SnapshotBuilder::new()
        .backend(BackendBuilder::local(bid(1)).build())
        .backend(
            BackendBuilder::anthropic(bid(2))
                .sovereignty(SovereigntyClass::HostedTrusted)
                .build(),
        )
        .pool(PoolBuilder::new(pid(1), bid(1), "local-small").build())
        .pool(PoolBuilder::new(pid(2), bid(1), "local-mid").build())
        .pool(
            PoolBuilder::new(pid(3), bid(2), "claude-frontier")
                .cost(15.0, 75.0)
                .build(),
        )
        .class("local-small", CapabilityClass::Small)
        .class("local-mid", CapabilityClass::Mid)
        .class("claude-frontier", CapabilityClass::Frontier)
        .alias(class_alias("proxenos/frontier", CapabilityClass::Frontier))
        .build()
}
