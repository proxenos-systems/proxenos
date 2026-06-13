// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Credential commands (v1.0/8.5) — enroll/rotate/revoke/list over the
//! existing broker RPCs (tags 30–33), plus the per-credential usage
//! history as a read-only `QueryAuditLog` join (tag 13, the feed's
//! pattern) over the four existing kinds. No handle issuance here:
//! handles are launch-issued (v1.0/5.4); the pane only *observes* them.
//!
//! Secret posture: an inbound secret is moved into `Zeroizing`
//! immediately (the test-client's convention) and lives exactly as
//! long as the enroll/rotate call; it never enters a DTO, a log line,
//! or app state. The daemon's dispatch boundary re-zeroizes its own
//! copy — the normative gate is daemon-side; this is the client-side
//! mirror of it. The `sk-ant-oat*` subscription-token refusal is also
//! daemon-side (the broker, naming the runbook); the pane's pre-submit
//! check is a courtesy, never the gate.

use crate::daemon::DaemonState;
use crate::types::{AppError, CredentialUsageEvent, CredentialView};
use prost::Message;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use std::collections::HashMap;
use zeroize::Zeroizing;

/// Empty wire string → `None` (the proto sentinel convention).
fn opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn credential_view(m: &proto::CredentialMetadata) -> CredentialView {
    CredentialView {
        id: m.id.clone(),
        provider: m.provider.clone(),
        kind: m.kind.clone(),
        label: m.label.clone(),
        scopes: m.scopes.clone(),
        created_at: m.created_at.clone(),
        last_used_at: opt(&m.last_used_at),
        expires_at: opt(&m.expires_at),
        revoked: m.revoked,
    }
}

/// Every active credential owned by the session's user. Self-listing
/// needs no capability (the `ListCapabilities` convention).
#[tauri::command]
pub async fn credentials_list(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<CredentialView>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        ))
        .await?;
    let proto::server_frame::Body::ListCredentials(r) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to ListCredentials",
        ));
    };
    Ok(r.credentials.iter().map(credential_view).collect())
}

/// Enroll a new credential; returns the credential id. The broker
/// refuses `sk-ant-oat*` subscription tokens here with `bad_request`
/// naming the mount-pattern runbook — the pane surfaces that kindly.
#[tauri::command]
pub async fn credential_enroll(
    state: tauri::State<'_, DaemonState>,
    provider: String,
    kind: String,
    label: String,
    scopes: Vec<String>,
    secret: String,
    expires_at: Option<String>,
) -> Result<String, AppError> {
    // Into Zeroizing before anything else; `to_vec` below hands prost
    // its own copy and this one zeroizes at function exit.
    let secret = Zeroizing::new(secret.into_bytes());
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("credential_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::EnrollCredential(
            proto::EnrollCredentialRequest {
                provider,
                kind,
                label,
                scopes,
                secret: secret.to_vec(),
                expires_at: expires_at.unwrap_or_default(),
                manage_capability_id: cap,
            },
        ))
        .await?;
    let proto::server_frame::Body::EnrollCredential(r) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to EnrollCredential",
        ));
    };
    Ok(r.credential_id)
}

/// Replace a credential's secret bytes; metadata unchanged. The same
/// `sk-ant-oat*` refusal applies (rotation is the other door into the
/// store).
#[tauri::command]
pub async fn credential_rotate(
    state: tauri::State<'_, DaemonState>,
    credential_id: String,
    new_secret: String,
) -> Result<(), AppError> {
    let new_secret = Zeroizing::new(new_secret.into_bytes());
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("credential_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::RotateCredential(
            proto::RotateCredentialRequest {
                credential_id,
                new_secret: new_secret.to_vec(),
                manage_capability_id: cap,
            },
        ))
        .await?;
    let proto::server_frame::Body::RotateCredential(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to RotateCredential",
        ));
    };
    Ok(())
}

/// Revoke a credential: metadata marked revoked, the keychain entry
/// deleted. In-flight handles die with it (`use_handle` re-checks).
#[tauri::command]
pub async fn credential_revoke(
    state: tauri::State<'_, DaemonState>,
    credential_id: String,
    reason: String,
) -> Result<(), AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("credential_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::RevokeCredential(
            proto::RevokeCredentialRequest {
                credential_id,
                reason,
                manage_capability_id: cap,
            },
        ))
        .await?;
    let proto::server_frame::Body::RevokeCredential(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to RevokeCredential",
        ));
    };
    Ok(())
}

/// Audit page size for the usage catch-up loop (the feed's ceiling).
const MAX_PAGE: u32 = 1000;

/// All entries of one kind, paged from the chain's start. Local logs
/// are session-scale; four of these per pane refresh is cheap.
async fn query_all_of_kind(
    session: &mut crate::daemon::DaemonSession,
    kind: &str,
) -> Result<Vec<proto::AuditEntry>, AppError> {
    let mut entries = Vec::new();
    let mut since = 0u64;
    loop {
        let resp = session
            .round_trip(proto::client_frame::Body::QueryAudit(
                proto::QueryAuditLogRequest {
                    since_sequence: since,
                    limit: MAX_PAGE,
                    event_kind_filter: kind.into(),
                },
            ))
            .await?;
        let proto::server_frame::Body::QueryAudit(r) = resp else {
            return Err(AppError::local("io", "unexpected response to QueryAudit"));
        };
        let page_len = r.entries.len();
        if let Some(last) = r.entries.last() {
            since = last.sequence;
        }
        entries.extend(r.entries);
        if page_len < MAX_PAGE as usize {
            return Ok(entries);
        }
    }
}

/// The pure join: four kind-streams of audit entries → one
/// sequence-ordered usage list. Denials carry only a handle id on the
/// wire; they attribute through the issued events' handle→credential
/// map. A denial whose handle was never issued (`not_found` against a
/// garbage id) references no real credential and is dropped.
fn usage_from_entries(
    issued: &[proto::AuditEntry],
    used: &[proto::AuditEntry],
    denied: &[proto::AuditEntry],
    resolved: &[proto::AuditEntry],
) -> Vec<CredentialUsageEvent> {
    let mut handle_credential: HashMap<String, String> = HashMap::new();
    let mut events = Vec::new();

    for e in issued {
        let Ok(p) = audit_proto::HandleIssuedPayload::decode(e.payload.as_slice()) else {
            continue;
        };
        handle_credential.insert(p.handle_id.clone(), p.credential_id.clone());
        events.push(CredentialUsageEvent {
            sequence: e.sequence,
            timestamp: e.timestamp.clone(),
            credential_id: p.credential_id,
            event_kind: e.event_kind.clone(),
            operation: Some(p.allowed_operations.join(", ")),
            calling_sandbox: None,
            reason: None,
        });
    }
    for e in used {
        let Ok(p) = audit_proto::HandleUsedPayload::decode(e.payload.as_slice()) else {
            continue;
        };
        events.push(CredentialUsageEvent {
            sequence: e.sequence,
            timestamp: e.timestamp.clone(),
            credential_id: p.credential_id,
            event_kind: e.event_kind.clone(),
            operation: opt(&p.operation),
            calling_sandbox: opt(&p.calling_sandbox),
            reason: None,
        });
    }
    for e in denied {
        let Ok(p) = audit_proto::HandleUseDeniedPayload::decode(e.payload.as_slice()) else {
            continue;
        };
        let Some(credential_id) = handle_credential.get(&p.handle_id) else {
            continue;
        };
        events.push(CredentialUsageEvent {
            sequence: e.sequence,
            timestamp: e.timestamp.clone(),
            credential_id: credential_id.clone(),
            event_kind: e.event_kind.clone(),
            operation: None,
            calling_sandbox: opt(&p.calling_sandbox),
            reason: opt(&p.reason),
        });
    }
    for e in resolved {
        let Ok(p) = audit_proto::CredentialResolvedPayload::decode(e.payload.as_slice()) else {
            continue;
        };
        events.push(CredentialUsageEvent {
            sequence: e.sequence,
            timestamp: e.timestamp.clone(),
            credential_id: p.credential_id,
            event_kind: e.event_kind.clone(),
            operation: opt(&p.consumer),
            calling_sandbox: None,
            reason: None,
        });
    }

    events.sort_by_key(|e| e.sequence);
    events
}

/// The full credential-usage history, sequence-ascending. The pane
/// groups per credential and shows the recent tail; the whole list
/// rides over because the handle→credential join needs the complete
/// issued stream anyway.
#[tauri::command]
pub async fn credential_usage(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<CredentialUsageEvent>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let issued = query_all_of_kind(session, "handle.issued").await?;
    let used = query_all_of_kind(session, "handle.used").await?;
    let denied = query_all_of_kind(session, "handle.use_denied").await?;
    let resolved = query_all_of_kind(session, "credential.resolved").await?;
    Ok(usage_from_entries(&issued, &used, &denied, &resolved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(sequence: u64, kind: &str, payload: Vec<u8>) -> proto::AuditEntry {
        proto::AuditEntry {
            id: format!("e{sequence}"),
            sequence,
            timestamp: "2026-06-12T00:00:00Z".into(),
            event_kind: kind.into(),
            actor_user: String::new(),
            actor_session: String::new(),
            actor_task: String::new(),
            actor_sandbox: String::new(),
            payload,
        }
    }

    #[test]
    fn usage_joins_denials_through_the_issued_handle_map() {
        let issued = [entry(
            1,
            "handle.issued",
            audit_proto::HandleIssuedPayload {
                handle_id: "h1".into(),
                credential_id: "c1".into(),
                authorizing_capability: "cap".into(),
                granted_to_session: "s".into(),
                granted_to_task: String::new(),
                allowed_operations: vec!["http_authorization".into()],
                expires_at: String::new(),
                use_count_limit: 0,
            }
            .encode_to_vec(),
        )];
        let denied = [entry(
            5,
            "handle.use_denied",
            audit_proto::HandleUseDeniedPayload {
                handle_id: "h1".into(),
                reason: "expired".into(),
                calling_sandbox: "sb1".into(),
                calling_task: String::new(),
            }
            .encode_to_vec(),
        )];
        let events = usage_from_entries(&issued, &[], &denied, &[]);
        assert_eq!(events.len(), 2);
        let denial = &events[1];
        assert_eq!(denial.credential_id, "c1");
        assert_eq!(denial.event_kind, "handle.use_denied");
        assert_eq!(denial.reason.as_deref(), Some("expired"));
        assert_eq!(denial.calling_sandbox.as_deref(), Some("sb1"));
        assert_eq!(denial.operation, None);
    }

    #[test]
    fn usage_drops_denials_for_never_issued_handles() {
        let denied = [entry(
            3,
            "handle.use_denied",
            audit_proto::HandleUseDeniedPayload {
                handle_id: "garbage".into(),
                reason: "not_found".into(),
                calling_sandbox: String::new(),
                calling_task: String::new(),
            }
            .encode_to_vec(),
        )];
        assert!(usage_from_entries(&[], &[], &denied, &[]).is_empty());
    }

    #[test]
    fn usage_is_sequence_ordered_across_kinds() {
        let used = [entry(
            7,
            "handle.used",
            audit_proto::HandleUsedPayload {
                handle_id: "h1".into(),
                credential_id: "c1".into(),
                operation: "http_authorization".into(),
                calling_sandbox: String::new(),
                calling_task: String::new(),
            }
            .encode_to_vec(),
        )];
        let resolved = [entry(
            2,
            "credential.resolved",
            audit_proto::CredentialResolvedPayload {
                credential_id: "c2".into(),
                consumer: "endpoint_dispatch".into(),
                context: "backend-uuid".into(),
            }
            .encode_to_vec(),
        )];
        let events = usage_from_entries(&[], &used, &[], &resolved);
        assert_eq!(
            events.iter().map(|e| e.sequence).collect::<Vec<_>>(),
            vec![2, 7]
        );
        assert_eq!(events[0].operation.as_deref(), Some("endpoint_dispatch"));
        assert_eq!(events[0].calling_sandbox, None);
        assert_eq!(events[1].operation.as_deref(), Some("http_authorization"));
    }
}
