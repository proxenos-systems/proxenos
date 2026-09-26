// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fleet status command (byzantion/6.2) — the mesh-status read (tag
//! 98, ADR 0021) projected to the Fleet pane's DTOs.
//!
//! Read-only, and deliberately `session_cap`-free: `QueryMeshStatusRequest`
//! is empty — the daemon gates on the session HOLDING `PoolManage`
//! (dispatch-side `require_session_grant`, the tag-97 twin), so there
//! is no capability id to thread and a missing grant surfaces as the
//! wire's own `permission_denied`. Projection follows the test-client's
//! `mesh_status_json` precedent: endpoint ids render lowercase hex,
//! empty wire strings and `rtt_ms = 0` become explicit `None`s, and the
//! wire's `selection_present` marker folds into an `Option` so the
//! frontend never re-interprets a sentinel.

use crate::daemon::DaemonState;
use crate::types::{
    AppError, FleetMergeRefusalsView, HostResumeView, MeshCoordinatorConnView, MeshCoordinatorView,
    MeshMemberView, MeshPeerView, MeshRelayAuthorizedView, MeshRelayBootstrapView,
    MeshRelayEffectiveView, MeshRelaysView, MeshStatusView, RelayGateClass,
};
use proxenos_proto::ipc as proto;
use proxenos_types::hex;

/// Empty wire string → `None` (tag 98's never-observed / never-sampled
/// / unspecified sentinel), else the string.
fn nullable(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn member_view(m: &proto::MeshMemberProto) -> MeshMemberView {
    MeshMemberView {
        device_uuid: m.device_uuid.clone(),
        endpoint_id: hex(&m.endpoint_id),
        capability_pubkey: hex(&m.capability_pubkey),
        user_id: m.user_id.clone(),
        not_after: m.not_after.clone(),
    }
}

fn relays_view(r: Option<&proto::MeshRelaysProto>) -> MeshRelaysView {
    let Some(r) = r else {
        // Absent sub-message (the mesh-off default body): the empty
        // posture, selection read as the all-authorized default.
        return MeshRelaysView {
            authorized: Vec::new(),
            selection: None,
            effective: Vec::new(),
            bootstrap_active: false,
            staged_rebind: false,
            bootstrap: Vec::new(),
        };
    };
    MeshRelaysView {
        authorized: r
            .authorized
            .iter()
            .map(|a| MeshRelayAuthorizedView {
                name: a.name.clone(),
                url: a.url.clone(),
                roles: a.roles,
                region: nullable(&a.region),
            })
            .collect(),
        // The explicit present/absent marker is authoritative — an
        // empty PRESENT selection is the opt-out-of-every-relay
        // posture, never inferred from emptiness.
        selection: r.selection_present.then(|| r.selection.clone()),
        effective: r.effective.iter().map(effective_view).collect(),
        bootstrap_active: r.bootstrap_active,
        staged_rebind: r.staged_rebind,
        bootstrap: r.bootstrap.iter().map(bootstrap_view).collect(),
    }
}

/// Hard cap on the relay-authored `gate_reason` this view carries
/// (hardening H8).
///
/// The daemon already bounds it once; this is the DISPLAY bound, and it is
/// much tighter for a layout reason rather than a safety one: an unbounded
/// reason reflows the Relays table and pushes the relay-selection editor —
/// the app's one config-write surface — off the screen. The pinned CSP and
/// Svelte's auto-escaping already stop script; what remains is text-level
/// social engineering, which is why the raw string is secondary detail and
/// never the headline.
const GATE_DETAIL_MAX: usize = 200;

/// One effective relay + its classified health (byzantion/10.5a).
fn effective_view(e: &proto::MeshRelayEffectiveProto) -> MeshRelayEffectiveView {
    let (gate_class, gate_label) = classify_gate(e.gated, &e.gate_reason);
    MeshRelayEffectiveView {
        name: e.name.clone(),
        url: e.url.clone(),
        gate_class,
        gate_label: gate_label.map(str::to_string),
        gate_detail: nullable(&truncate(&e.gate_reason)),
        // Tier 0 is the wire's "no voucher / not managed" sentinel; the view
        // folds it to None so the pane never re-interprets a zero.
        tier: (e.tier != 0).then_some(e.tier),
        tier_expiry: nullable(&e.tier_expiry),
    }
}

/// One bootstrap-window relay + its classified health (byzantion/10.5a
/// as-built) — the same classification pipeline as [`effective_view`], over
/// the activation-moment rows the ceiling cannot yet describe.
fn bootstrap_view(b: &proto::MeshRelayBootstrapProto) -> MeshRelayBootstrapView {
    let (gate_class, gate_label) = classify_gate(b.gated, &b.gate_reason);
    MeshRelayBootstrapView {
        url: b.url.clone(),
        gate_class,
        gate_label: gate_label.map(str::to_string),
        gate_detail: nullable(&truncate(&b.gate_reason)),
        tier: (b.tier != 0).then_some(b.tier),
        tier_expiry: nullable(&b.tier_expiry),
    }
}

/// Classify a relay's refusal into the closed enum + project-authored copy
/// (contract resolution 3).
///
/// `gated` is the daemon's own reading of the `entitlement:` prefix and is
/// authoritative for THAT class; the reason string is only consulted to tell
/// an `unauthorized:` deny from an unrecognized failure. Anything the seat
/// cannot classify is TRANSIENT — a rate-limit blip or a service outage must
/// never render as "you are not subscribed", because the seat has no evidence
/// for that claim and a paying customer would be the one reading it.
fn classify_gate(gated: bool, reason: &str) -> (RelayGateClass, Option<&'static str>) {
    if gated {
        return (
            RelayGateClass::Entitlement,
            Some("This mesh has no active subscription for this relay."),
        );
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return (RelayGateClass::None, None);
    }
    if reason.starts_with("unauthorized:") {
        // Two known shapes behind the one prefix, and they mean different
        // things to an operator — a stale snapshot is fixed by publishing a
        // ceremony, contention by waiting.
        let label = if reason.contains("warming") {
            "The relay is at capacity for new meshes; retrying."
        } else {
            "This seat is not in the membership snapshot the relay holds."
        };
        return (RelayGateClass::Unauthorized, Some(label));
    }
    (
        RelayGateClass::Transient,
        Some("Could not reach this relay; the seat is retrying."),
    )
}

/// Truncate at a char boundary — the reason is remote-authored and need not
/// be ASCII, so a byte-index slice would panic.
fn truncate(s: &str) -> String {
    let s = s.trim();
    if s.len() <= GATE_DETAIL_MAX {
        return s.to_string();
    }
    let end = (0..=GATE_DETAIL_MAX)
        .rev()
        .find(|i| s.is_char_boundary(*i))
        .unwrap_or(0);
    format!("{}…", &s[..end])
}

fn peer_view(p: &proto::MeshPeerProto) -> MeshPeerView {
    MeshPeerView {
        device_uuid: p.device_uuid.clone(),
        endpoint_id: hex(&p.endpoint_id),
        presence: p.presence.clone(),
        gone_reason: nullable(&p.gone_reason),
        last_transition_at: nullable(&p.last_transition_at),
        rtt_ms: (p.rtt_ms != 0).then_some(p.rtt_ms),
        // Carried regardless of presence: a gone peer retains its
        // last-sampled path (the offline-demo datum).
        path_kind: nullable(&p.path_kind),
        relay_url: nullable(&p.relay_url),
        advertises_inference: p.advertises_inference,
    }
}

fn coordinator_view(c: Option<&proto::MeshCoordinatorProto>) -> MeshCoordinatorView {
    let Some(c) = c else {
        return MeshCoordinatorView {
            serving: false,
            served_epoch: 0,
            connections: Vec::new(),
        };
    };
    MeshCoordinatorView {
        serving: c.serving,
        served_epoch: c.served_epoch,
        connections: c
            .connections
            .iter()
            .map(|conn| MeshCoordinatorConnView {
                endpoint_id: hex(&conn.endpoint_id),
                origin: conn.origin.clone(),
                connected: conn.connected,
            })
            .collect(),
    }
}

/// The one pure projection entry — total over the wire shape: the
/// mesh-off default body flows through the same path and lands as
/// `enabled: false` + empty defaults (no special case).
fn mesh_status_view(s: &proto::QueryMeshStatusResponse) -> MeshStatusView {
    MeshStatusView {
        enabled: s.enabled,
        device_uuid: nullable(&s.device_uuid),
        endpoint_id: hex(&s.endpoint_id),
        installed_epoch: s.installed_epoch,
        members: s.members.iter().map(member_view).collect(),
        relays: relays_view(s.relays.as_ref()),
        peers: s.peers.iter().map(peer_view).collect(),
        coordinator: coordinator_view(s.coordinator.as_ref()),
        last_host_resume: s.last_host_resume.as_ref().map(|r| HostResumeView {
            resumed_at: r.resumed_at.clone(),
            slept_secs: r.slept_secs,
        }),
    }
}

/// The tag-98 round trip + projection for the CONNECTED session —
/// shared by the pane command and the 6.4 composer (which re-reads at
/// compose time so members go in verbatim from the daemon, never a
/// cached frame).
pub(crate) async fn fetch(
    state: &tauri::State<'_, DaemonState>,
) -> Result<MeshStatusView, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::QueryMeshStatus(
            proto::QueryMeshStatusRequest {},
        ))
        .await?;
    let proto::server_frame::Body::QueryMeshStatus(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to QueryMeshStatus",
        ));
    };
    Ok(mesh_status_view(&resp))
}

/// The tag-97 sub-message projected on its own. An absent sub-message
/// (an older daemon, or one that has refused nothing) is all-zero.
fn merge_refusals_view(r: Option<&proto::FleetMergeRefusalsProto>) -> FleetMergeRefusalsView {
    FleetMergeRefusalsView {
        backend_id_collisions: r.map_or(0, |r| r.backend_id_collisions),
        pools_without_accepted_backend: r.map_or(0, |r| r.pools_without_accepted_backend),
        pool_id_collisions: r.map_or(0, |r| r.pool_id_collisions),
    }
}

/// This seat's cumulative per-decision fleet-merge refusal occurrences (tag
/// 97). A persistent conflict contributes again on later routing decisions.
///
/// The Fleet pane's one reason to read tag 97: a refusal makes a peer's
/// models silently un-routable, and "that machine's models disappeared"
/// is exactly what the operator brings to this pane. The peer slices the
/// response also carries are ignored here — the pane's picture comes from
/// tag 98. Same `PoolManage` session gate as `fleet_status`, so this adds
/// no authority.
#[tauri::command]
pub async fn fleet_merge_refusals(
    state: tauri::State<'_, DaemonState>,
) -> Result<FleetMergeRefusalsView, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::QueryFleetView(
            proto::QueryFleetViewRequest {},
        ))
        .await?;
    let proto::server_frame::Body::QueryFleetView(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to QueryFleetView",
        ));
    };
    Ok(merge_refusals_view(resp.merge_refusals.as_ref()))
}

/// The seat's own mesh report (tag 98, RAM-only advisory). `enabled =
/// false` = mesh isn't configured on this daemon — a state, not an
/// error.
#[tauri::command]
pub async fn fleet_status(
    state: tauri::State<'_, DaemonState>,
) -> Result<MeshStatusView, AppError> {
    fetch(&state).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_refusal_projection_preserves_counts_and_defaults_absence_to_zero() {
        let absent = merge_refusals_view(None);
        assert_eq!(absent.backend_id_collisions, 0);
        assert_eq!(absent.pools_without_accepted_backend, 0);
        assert_eq!(absent.pool_id_collisions, 0);

        let present = merge_refusals_view(Some(&proto::FleetMergeRefusalsProto {
            backend_id_collisions: 3,
            pools_without_accepted_backend: 5,
            pool_id_collisions: 7,
        }));
        assert_eq!(present.backend_id_collisions, 3);
        assert_eq!(present.pools_without_accepted_backend, 5);
        assert_eq!(present.pool_id_collisions, 7);
    }

    #[test]
    fn disabled_default_projects_to_the_empty_shape() {
        let v = mesh_status_view(&proto::QueryMeshStatusResponse::default());
        assert!(!v.enabled);
        assert_eq!(v.device_uuid, None);
        assert_eq!(v.endpoint_id, "");
        assert_eq!(v.installed_epoch, 0);
        assert!(v.members.is_empty());
        assert!(v.peers.is_empty());
        assert_eq!(v.relays.selection, None);
        assert!(v.relays.authorized.is_empty());
        assert!(v.relays.effective.is_empty());
        assert!(!v.relays.bootstrap_active);
        assert!(!v.relays.staged_rebind);
        assert!(!v.coordinator.serving);
        assert_eq!(v.coordinator.served_epoch, 0);
        assert!(v.coordinator.connections.is_empty());
        assert!(v.last_host_resume.is_none());
    }

    #[test]
    fn host_resume_projects_verbatim() {
        let v = mesh_status_view(&proto::QueryMeshStatusResponse {
            enabled: true,
            last_host_resume: Some(proto::HostResumeProto {
                resumed_at: "2026-09-26T18:33:51Z".to_string(),
                slept_secs: 34_200,
            }),
            ..Default::default()
        });
        let r = v.last_host_resume.expect("field 11 projects");
        assert_eq!(r.resumed_at, "2026-09-26T18:33:51Z");
        assert_eq!(r.slept_secs, 34_200);
    }

    #[test]
    fn endpoint_ids_and_pubkeys_render_lowercase_hex() {
        let v = mesh_status_view(&proto::QueryMeshStatusResponse {
            enabled: true,
            endpoint_id: vec![0xAB, 0x0F],
            members: vec![proto::MeshMemberProto {
                endpoint_id: vec![0x01],
                capability_pubkey: vec![0xDE, 0xAD],
                ..Default::default()
            }],
            peers: vec![proto::MeshPeerProto {
                endpoint_id: vec![0xC0, 0xDE],
                ..Default::default()
            }],
            coordinator: Some(proto::MeshCoordinatorProto {
                connections: vec![proto::MeshCoordinatorConnProto {
                    endpoint_id: vec![0xFF, 0x00],
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(v.endpoint_id, "ab0f");
        assert_eq!(v.members[0].endpoint_id, "01");
        assert_eq!(v.members[0].capability_pubkey, "dead");
        assert_eq!(v.peers[0].endpoint_id, "c0de");
        assert_eq!(v.coordinator.connections[0].endpoint_id, "ff00");
    }

    #[test]
    fn empty_string_sentinels_become_none() {
        // All-empty optional strings -> None across the board...
        let bare = peer_view(&proto::MeshPeerProto::default());
        assert_eq!(bare.gone_reason, None);
        assert_eq!(bare.last_transition_at, None);
        assert_eq!(bare.path_kind, None);
        assert_eq!(bare.relay_url, None);
        // ...and nonempty values are carried byte-exact, including a
        // parametrized GoneReason (presentation splits it, not here).
        let gone = peer_view(&proto::MeshPeerProto {
            presence: "gone".into(),
            gone_reason: "peer_closed(code=0, reason=\"bye\")".into(),
            last_transition_at: "2026-07-11T00:00:00Z".into(),
            ..Default::default()
        });
        assert_eq!(
            gone.gone_reason.as_deref(),
            Some("peer_closed(code=0, reason=\"bye\")")
        );
        assert_eq!(
            gone.last_transition_at.as_deref(),
            Some("2026-07-11T00:00:00Z")
        );
        let r = relays_view(Some(&proto::MeshRelaysProto {
            authorized: vec![
                proto::MeshRelayAuthorizedProto::default(),
                proto::MeshRelayAuthorizedProto {
                    region: "eu-central".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        assert_eq!(r.authorized[0].region, None);
        assert_eq!(r.authorized[1].region.as_deref(), Some("eu-central"));
    }

    /// byzantion/10.5a, contract resolution 3: the deny-class matrix. Each
    /// class surfaces in a DIFFERENT place in the pane, so misclassifying is
    /// not a cosmetic slip — it either tells a paying operator to go buy a
    /// subscription, or hides a real problem entirely.
    ///
    /// LINK 3 of the three-link wire→pane chain: link 1 is `proxenos-agora`'s
    /// `local_twin::typed_reason_prefix_stable` (a REAL gated relay's typed
    /// refusal survives the wire to the seat, live), link 2 is
    /// `proxenos-mesh`'s
    /// `relay_health_reaches_the_wire_and_an_old_writer_decodes_as_unknown`
    /// (that refusal ⇒ tag-98's `gated`/`gate_reason`). This test takes the
    /// wire fields to the pane's classes. The three share the frozen deny
    /// grammar — keep the citations in sync.
    #[test]
    fn the_deny_class_matrix_separates_billing_from_everything_else() {
        let relay = |gated: bool, reason: &str| {
            effective_view(&proto::MeshRelayEffectiveProto {
                name: "fsn1".into(),
                url: "https://fsn1.relay.proxenos.systems".into(),
                gated,
                gate_reason: reason.into(),
                ..Default::default()
            })
        };

        // Healthy: nothing to render.
        let ok = relay(false, "");
        assert_eq!(ok.gate_class, RelayGateClass::None);
        assert_eq!(ok.gate_label, None);
        assert_eq!(ok.gate_detail, None);

        // `entitlement:` ⇒ the ONE class that may suggest subscribing.
        let gated = relay(true, "entitlement: voucher expired");
        assert_eq!(gated.gate_class, RelayGateClass::Entitlement);
        assert!(gated.gate_label.is_some());
        assert_eq!(
            gated.gate_detail.as_deref(),
            Some("entitlement: voucher expired")
        );

        // `unauthorized:` ⇒ NOT billing. A stale snapshot is fixed by
        // publishing a ceremony; telling this operator to subscribe is a
        // wrong answer, not just an unhelpful one.
        let stale = relay(false, "unauthorized: endpoint not in mesh membership");
        assert_eq!(stale.gate_class, RelayGateClass::Unauthorized);
        assert!(
            stale
                .gate_label
                .as_deref()
                .is_some_and(|l| l.contains("membership snapshot"))
        );
        let warming = relay(false, "unauthorized: warming window at capacity");
        assert_eq!(warming.gate_class, RelayGateClass::Unauthorized);
        assert!(
            warming
                .gate_label
                .as_deref()
                .is_some_and(|l| l.contains("capacity"))
        );

        // Unrecognized ⇒ transient, and the copy is CAUSAL, never a claim
        // about subscription state the seat has no evidence for.
        let blip = relay(false, "connection refused (os error 61)");
        assert_eq!(blip.gate_class, RelayGateClass::Transient);
        let label = blip.gate_label.unwrap();
        assert!(label.contains("retrying"));
        assert!(
            !label.to_lowercase().contains("subscri"),
            "a transient failure must never read as an unsubscribed claim: {label}"
        );

        // `gated` is authoritative for its own class: a relay that sets it
        // without the prefix is still a billing deny (the daemon classified
        // it), and one that merely SAYS `entitlement:` without it is not.
        assert_eq!(relay(true, "").gate_class, RelayGateClass::Entitlement);
        assert_eq!(
            relay(false, "entitlement: pay me").gate_class,
            RelayGateClass::Transient,
            "a relay cannot promote itself into the billing class by text alone"
        );
    }

    /// Hardening H8: `gate_reason` is relay-authored. It is length-bounded
    /// here so an unbounded reason cannot reflow the Relays table and push the
    /// selection editor — the app's one config-write surface — off screen.
    #[test]
    fn a_relay_authored_reason_is_length_bounded_at_a_char_boundary() {
        let long = effective_view(&proto::MeshRelayEffectiveProto {
            gate_reason: "é".repeat(500),
            ..Default::default()
        });
        let detail = long.gate_detail.unwrap();
        // Bounded, with the ellipsis marking the truncation honestly.
        assert!(detail.len() <= GATE_DETAIL_MAX + "…".len());
        assert!(detail.ends_with('…'));
        // The multi-byte content survives as valid UTF-8 — a byte-index slice
        // here would have panicked rather than truncated.
        assert!(detail.starts_with('é'));
    }

    #[test]
    fn tier_zero_is_no_voucher() {
        let none = effective_view(&proto::MeshRelayEffectiveProto::default());
        assert_eq!(none.tier, None);
        assert_eq!(none.tier_expiry, None);
        let paid = effective_view(&proto::MeshRelayEffectiveProto {
            tier: 1,
            tier_expiry: "2026-08-01T00:00:00Z".into(),
            ..Default::default()
        });
        assert_eq!(paid.tier, Some(1));
        assert_eq!(paid.tier_expiry.as_deref(), Some("2026-08-01T00:00:00Z"));
    }

    /// byzantion/10.5a as-built: a bootstrap row rides the SAME
    /// classification pipeline as an effective row — same closed enum, same
    /// project-authored copy, same H8 truncation — so the subscribe banner's
    /// one trigger class means one thing on both lists.
    #[test]
    fn a_bootstrap_row_classifies_like_an_effective_row() {
        let gated = bootstrap_view(&proto::MeshRelayBootstrapProto {
            url: "http://127.0.0.1:4242".into(),
            gated: true,
            gate_reason: "entitlement: missing voucher".into(),
            ..Default::default()
        });
        assert_eq!(gated.gate_class, RelayGateClass::Entitlement);
        assert_eq!(
            gated.gate_label.as_deref(),
            Some("This mesh has no active subscription for this relay.")
        );
        assert_eq!(
            gated.gate_detail.as_deref(),
            Some("entitlement: missing voucher")
        );

        // The relay cannot promote itself into the billing class by text
        // alone on a bootstrap row either — `gated` is the daemon's own
        // classification, authoritative for that class.
        let liar = bootstrap_view(&proto::MeshRelayBootstrapProto {
            url: "http://127.0.0.1:4242".into(),
            gated: false,
            gate_reason: "entitlement: pay me".into(),
            ..Default::default()
        });
        assert_eq!(liar.gate_class, RelayGateClass::Transient);

        let healthy = bootstrap_view(&proto::MeshRelayBootstrapProto {
            url: "http://127.0.0.1:4242".into(),
            ..Default::default()
        });
        assert_eq!(healthy.gate_class, RelayGateClass::None);
        assert_eq!(healthy.tier, None);
    }

    #[test]
    fn rtt_zero_is_unmeasured() {
        let unmeasured = peer_view(&proto::MeshPeerProto::default());
        assert_eq!(unmeasured.rtt_ms, None);
        let measured = peer_view(&proto::MeshPeerProto {
            rtt_ms: 12,
            ..Default::default()
        });
        assert_eq!(measured.rtt_ms, Some(12));
    }

    #[test]
    fn selection_presence_is_the_marker_not_emptiness() {
        // Absent key: even a (hostile) nonempty array reads None.
        let absent = relays_view(Some(&proto::MeshRelaysProto {
            selection_present: false,
            selection: vec!["fsn1".into()],
            ..Default::default()
        }));
        assert_eq!(absent.selection, None);
        // Present + empty: the explicit opt-out-of-every-relay posture.
        let opt_out = relays_view(Some(&proto::MeshRelaysProto {
            selection_present: true,
            selection: vec![],
            ..Default::default()
        }));
        assert_eq!(opt_out.selection, Some(vec![]));
        // Present + names: carried.
        let named = relays_view(Some(&proto::MeshRelaysProto {
            selection_present: true,
            selection: vec!["fsn1".into()],
            ..Default::default()
        }));
        assert_eq!(named.selection, Some(vec!["fsn1".into()]));
    }

    #[test]
    fn gone_peer_retains_its_last_path() {
        let v = peer_view(&proto::MeshPeerProto {
            presence: "gone".into(),
            gone_reason: "keepalive_timeout".into(),
            path_kind: "relay".into(),
            relay_url: "https://fsn1.relay.proxenos.systems".into(),
            ..Default::default()
        });
        assert_eq!(v.presence, "gone");
        assert_eq!(v.path_kind.as_deref(), Some("relay"));
        assert_eq!(
            v.relay_url.as_deref(),
            Some("https://fsn1.relay.proxenos.systems")
        );
    }

    #[test]
    fn seat_uuid_empty_while_enabled_reads_not_installed() {
        let v = mesh_status_view(&proto::QueryMeshStatusResponse {
            enabled: true,
            device_uuid: String::new(),
            ..Default::default()
        });
        assert!(v.enabled);
        assert_eq!(v.device_uuid, None);
    }
}
