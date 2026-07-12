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
    AppError, MeshCoordinatorConnView, MeshCoordinatorView, MeshMemberView, MeshPeerView,
    MeshRelayAuthorizedView, MeshRelayEffectiveView, MeshRelaysView, MeshStatusView,
};
use proxenos_proto::ipc as proto;

/// Lowercase-hex render of a wire byte field (endpoint ids, capability
/// pubkeys) — the supervisor's log convention.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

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
        effective: r
            .effective
            .iter()
            .map(|e| MeshRelayEffectiveView {
                name: e.name.clone(),
                url: e.url.clone(),
            })
            .collect(),
        bootstrap_active: r.bootstrap_active,
        staged_rebind: r.staged_rebind,
    }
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
