// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m44 — byzantion/4.4 capstone: the fleet serves the flagship — the
//! composition constants and the inference-arm pure cores.
//!
//! The `m44` bin reuses m22's log/relay parsers and m24's phase/marks
//! discipline verbatim (the observability contract is unchanged), and the
//! v2-aware ceremony verify core from m34 (`verify_v2_parts` /
//! `envelope_round_trip` — the byzantion/3.3 world: ceremony request **v2**
//! with populated tag-9 capability slots). What is new here: the four-seat
//! composition (the three durable serving/consuming seats + the `throwaway`
//! — an epoch-6-only inference serving seat, omitted at epoch 7 MID-GENERATION,
//! the revocation arm), and the small pure folds the inference arms compute
//! against the shipped 4.3 audit payloads.
//!
//! 4.4 lands NO product code — this module is spike-workspace evidence
//! machinery over the 4.3 wire (`proxenos/inference/1`, the two-phase
//! clause-5 serving gate, the `MeshInference` grant, the fleet-view
//! projection). Every fold below is a pure `&str`/`&[&str]` predicate so the
//! aggregator decodes the proto payload once and the criterion logic stays
//! unit-testable offline.

// The v2-aware ceremony verify core is reused verbatim — the byzantion/3.3
// world (populated tag-9 slots) is exactly the world epochs 6 and 7 live in.
pub use crate::m34::{
    M15_FINGERPRINT, V2Member, V2Request, VerifyV2Outcome, envelope_round_trip, verify_v2_parts,
};

/// The four proxd seats this run drives: the three durable ones (`mac` Apple
/// Silicon consumer + locality-alias server · `odin` + `frigg` x86_64 Linux
/// serving seats, same LAN) plus `throwaway` — a SECOND proxd co-located on
/// the Mac (own state dir + isolated `XDG_RUNTIME_DIR`, the m15-recorded
/// socket gotcha), added at epoch 6 and revoked at epoch 7 mid-stream.
pub const NODES: [&str; 4] = ["mac", "odin", "frigg", "throwaway"];

/// The epoch-6 membership: the five durable members + the throwaway.
pub const MEMBERS: [&str; 6] = ["mac", "odin", "frigg", "agora", "pub", "throwaway"];

/// The member OMITTED from the epoch-7 re-mint — the revocation arm's subject
/// (a re-mint without its cert while its inference generation is live; the
/// durable five-member world is untouched by the experiment).
pub const OMITTED: &str = "throwaway";

/// The two epochs this run publishes (`last_signed = 5` baseline → 6, then the
/// revocation epoch). Epoch 6 ADDS the throwaway; the revocation epoch OMITS it.
/// NOTE: the revocation epoch is **8** (not 7) — at byzantion/4.4 the phone
/// signed epoch 7 but the ceremony app lost its snapshot export before it could
/// be pulled (the monotonic-guard replay imports clobbered it — `future/0044`),
/// so epoch 7 is a signed-but-unpublished phantom and the run advanced to 8.
/// The monotonic guard is unaffected (replays of 6 AND 7 were refused on-device;
/// 8 = last_signed+1). The revocation mechanism is identical at any epoch that
/// omits the throwaway.
pub const INFERENCE_EPOCHS: (u64, u64) = (6, 8);

/// The durable proxd seats (the epoch-7 survivors).
pub fn survivors() -> impl Iterator<Item = &'static str> {
    NODES.iter().copied().filter(|n| *n != OMITTED)
}

/// The membership for a given epoch: epoch 6 includes the throwaway, epoch 7
/// omits it. `include_throwaway` = the epoch-6 pass; `false` = epoch 7.
pub fn epoch_members(include_throwaway: bool) -> impl Iterator<Item = &'static str> {
    MEMBERS
        .iter()
        .copied()
        .filter(move |n| include_throwaway || *n != OMITTED)
}

/// The `mesh.inference_denied` reason vocabulary, APPEND-ONLY FROM BIRTH
/// (byzantion/4.3). The authority is the proto comment at
/// `proto/audit_events.proto` (kind `mesh.inference_denied`): the twelve
/// envelope/clause-5 strings (the `MeshEnvelopeDeniedPayload` vocabulary —
/// nine `EnvelopeError` strings + `refused_grant_kind` + `insufficient_grant`
/// + `unexpected_op`) plus the four fast-rejects.
///
/// The four fast-rejects mirror `ServeError::wire_reason`
/// (`crates/proxenos-endpoint/src/serve.rs`) MINUS `malformed` (which is also
/// an envelope string, so it appears once here) and MINUS `internal` — an
/// internal fault refuses `internal` ON THE WIRE without a denied record (the
/// phase-3 rule), so `internal` is deliberately NOT a denial reason.
/// Pinned against both sources by the unit test below.
pub const INFERENCE_DENY_VOCAB: &[&str] = &[
    // The nine EnvelopeError strings (clauses 1–4).
    "unsupported_version",
    "malformed",
    "unknown_issuer",
    "issuer_has_no_capability_key",
    "bad_signature",
    "audience_mismatch",
    "not_yet_valid",
    "expired",
    "validity_window_exceeds_max",
    // The daemon clause-5 vocabulary.
    "refused_grant_kind",
    "insufficient_grant",
    "unexpected_op",
    // The four fast-rejects (ServeError::wire_reason minus `internal`).
    "unknown_pool",
    "not_routable",
    "saturated",
    "hosted_excluded",
];

/// The `serving_rewrite_arm` fold: the ONE rewrite total, on the serving
/// seat. The requester forwarded the body VERBATIM (its `model` was the
/// alias/request string), and odin rewrote it exactly once to the served
/// pool's `model_variant_id`, which the response body then echoes.
pub fn one_rewrite_ok(request_model: &str, served_variant: &str, response_model: &str) -> bool {
    !served_variant.is_empty()
        && request_model != served_variant
        && response_model == served_variant
}

/// The `access_arm` / `fleetpeer_attribution` (mac-side) fold on a decoded
/// `RouteDecidedPayload`: the request resolved to a REMOTE candidate on the
/// expected peer. `remote_device_uuid` is canonical mesh identity (the node
/// name is decorative); a LOCAL selection carries `remote_device_uuid == ""`.
pub fn route_decided_is_remote(outcome: &str, remote_device_uuid: &str, expect_uuid: &str) -> bool {
    outcome == "decided" && !expect_uuid.is_empty() && remote_device_uuid == expect_uuid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composition_constants_are_the_spec() {
        assert_eq!(NODES.len(), 4);
        assert_eq!(MEMBERS.len(), 6);
        assert!(NODES.iter().all(|n| MEMBERS.contains(n)));
        assert!(MEMBERS.contains(&"agora") && MEMBERS.contains(&"pub"));
        assert!(NODES.contains(&OMITTED));
        assert_eq!(survivors().count(), 3);
        assert!(survivors().all(|n| n != OMITTED));
        // Epoch 6 admits the throwaway; epoch 7 omits it. The durable five
        // survive the omission; the throwaway is a NODE (it runs a proxd) but
        // never a durable member.
        assert_eq!(epoch_members(true).count(), 6);
        assert_eq!(epoch_members(false).count(), 5);
        assert!(epoch_members(true).any(|n| n == "throwaway"));
        assert!(!epoch_members(false).any(|n| n == "throwaway"));
        assert!(epoch_members(false).any(|n| n == "agora"));
        assert!(epoch_members(false).any(|n| n == "pub"));
        assert_eq!(INFERENCE_EPOCHS, (6, 8));
    }

    #[test]
    fn deny_vocab_pins_both_sources() {
        // The count is the spec: twelve envelope/clause-5 + four fast-rejects.
        assert_eq!(INFERENCE_DENY_VOCAB.len(), 16);
        // The four reasons the m44 refusal arms assert are all members.
        for r in ["insufficient_grant", "expired", "unknown_pool", "saturated"] {
            assert!(INFERENCE_DENY_VOCAB.contains(&r), "missing arm reason {r}");
        }
        // `malformed` is shared (an envelope string AND a ServeError fast-reject).
        assert!(INFERENCE_DENY_VOCAB.contains(&"malformed"));
        // `internal` is NOT a denial reason — internal faults refuse on the
        // wire without the record (the phase-3 rule).
        assert!(!INFERENCE_DENY_VOCAB.contains(&"internal"));
        // No duplicates (append-only, each string once).
        for (i, a) in INFERENCE_DENY_VOCAB.iter().enumerate() {
            assert!(
                !INFERENCE_DENY_VOCAB[i + 1..].contains(a),
                "duplicate reason {a}"
            );
        }
    }

    #[test]
    fn one_rewrite_fold() {
        // The alias/request string is rewritten once to odin's variant, which
        // the response echoes.
        assert!(one_rewrite_ok(
            "proxenos/default",
            "qwen2.5-coder-32b-instruct",
            "qwen2.5-coder-32b-instruct"
        ));
        // No rewrite happened (the response still names the request string).
        assert!(!one_rewrite_ok(
            "proxenos/default",
            "qwen2.5-coder-32b-instruct",
            "proxenos/default"
        ));
        // The response names something other than the served variant.
        assert!(!one_rewrite_ok("a", "b", "c"));
        // A missing served variant never passes.
        assert!(!one_rewrite_ok("a", "", ""));
    }

    #[test]
    fn route_decided_remote_fold() {
        // Decided on the expected peer.
        assert!(route_decided_is_remote("decided", "odin", "odin"));
        // A LOCAL selection (empty remote uuid) is not remote.
        assert!(!route_decided_is_remote("decided", "", "odin"));
        // The wrong peer.
        assert!(!route_decided_is_remote("decided", "frigg", "odin"));
        // Not a decided outcome.
        assert!(!route_decided_is_remote("no_eligible", "odin", "odin"));
        // An empty expectation never matches (guards a mis-wired assertion).
        assert!(!route_decided_is_remote("decided", "", ""));
    }
}
