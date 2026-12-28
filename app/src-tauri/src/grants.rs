// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Installed-grants command (gortyn/1.1) — the grant-plane read (tag 99,
//! ADR 0029) projected to the Grants pane's DTOs.
//!
//! Read-only, and deliberately `session_cap`-free on the `fleet.rs` precedent:
//! `QueryInstalledGrantsRequest` is empty — the daemon gates on the session
//! HOLDING `SystemMetadata` (dispatch-side `require_grant_read` →
//! `require_session_grant`), so there is no capability id to thread and a
//! missing grant surfaces as the wire's own `permission_denied`.
//!
//! Attribution, precisely: this read appends no `grant.*` audit kind — reads
//! are not consequential operations (the tag-97/98 rule) — but the capability
//! gate appends its own `capability.checked` / `capability.denied` for every
//! call, exactly as for any gated RPC. "No audit kind of this subsystem's" is
//! not "no attribution".
//!
//! Three properties this module exists to hold, each a pure total fn with a
//! `#[test]`. That covers the projection's meaning, and NOT the pane's
//! session lifecycle, rendering or DOM behaviour, which no test covers. The
//! words about other machines are pinned in `app/tests/seatStates.test.ts`.
//!
//! 1. **Sentinels die here.** Every `""` / `0` the wire uses to mean "absent"
//!    becomes an explicit `Option`/enum, so the frontend never re-interprets a
//!    sentinel — and never has to know, for instance, that an empty
//!    `local_device_uuid` means "zero OR MORE THAN ONE binding resolved".
//! 2. **Contradictions are represented, never resolved.** Binding bytes ride
//!    only when `within_validity_window` — but NOT the converse: an in-window
//!    record with empty bytes is a signed-empty binding and renders MALFORMED,
//!    because the flag is the discriminator and emptiness is not. A response
//!    whose flag disagrees with its own signed timestamps, or that carries
//!    bytes on a record it says it withheld, is a protocol defect; rendering
//!    either as a legitimate state would hide the fault class this surface
//!    exists to expose.
//! 3. **One clock.** Every read-time value derives from the response's single
//!    `evaluated_at_unix` sample. The projection never reads a clock.
//!
//! Bindings are decoded with the SAME codecs the enforcement path uses
//! (`proxenos_grants::decode_binding` behind
//! `proxenos_mesh_cert::resolve_grant_profile`); a second decoder here would be
//! the fork `proxenos_grants::verify` exists as a single path to prevent.
//! Decoding confers no authority — the app stays an ordinary IPC client.

use crate::daemon::DaemonState;
use crate::types::{
    AppError, BindingView, CeilingBound, IdentityMatch, InstalledGrantRecordView,
    InstalledGrantSetView, InstalledGrantsView, MemberSignedStateView, ProviderScopeView,
    SignedArtifactStateView, WindowState,
};
use proxenos_grants::{Binding, GrantClass, GrantsError};
use proxenos_proto::ipc as proto;

/// Empty wire string → `None`, else the string.
fn nullable(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// A `u64` as a decimal string.
///
/// See the `types.rs` note: these values are signer- or operator-supplied and
/// unbounded, and a JSON number would round past 2^53 — making two distinct
/// records render identically. Classification stays on the `u64` in Rust.
fn dec(v: u64) -> String {
    v.to_string()
}

/// Compare a signed identity against this seat's own resolution.
///
/// `None` locally is never a match: a seat that cannot say which seat it is
/// cannot claim a record names it.
fn identity_match(signed: &str, local: Option<&str>) -> IdentityMatch {
    match local {
        None => IdentityMatch::LocalUnresolved,
        Some(l) if l == signed => IdentityMatch::Matches,
        Some(_) => IdentityMatch::Different,
    }
}

/// Where `now` falls in `[not_before, expires_at)` — the same half-open window
/// `valid_at` applies.
fn window_state(not_before: u64, expires_at: u64, now: u64) -> WindowState {
    if now < not_before {
        WindowState::Scheduled
    } else if now < expires_at {
        WindowState::InWindow
    } else {
        WindowState::Expired
    }
}

/// Which half of `min(signer, configured)` binds.
fn ceiling_bound(declared: Option<u64>, configured: u64) -> CeilingBound {
    match declared {
        // No declared cadence: the configured ceiling is the whole answer.
        None => CeilingBound::Local,
        Some(d) if d < configured => CeilingBound::Signer,
        Some(d) if d > configured => CeilingBound::Local,
        // Equal — both bind. This arm is why the wire carries two numbers
        // instead of a "from_signer" bool, which could not answer truthfully.
        Some(_) => CeilingBound::Both,
    }
}

/// Whether the signed window exceeds what this record's class will ever honour.
///
/// `class_max_validity_secs` is enforced at `verify`, NOT at the cert layer, so
/// an over-long record is legitimately signed, installed, current and decodable
/// while every enforcement attempt refuses it — a mis-scoped grant that looks
/// perfectly correct until the moment it is needed.
///
/// `None` — no claim — in the two cases where there is nothing to compare
/// against: a class this build cannot resolve, and a class whose ceiling is
/// ZERO. The zero case is `privileged-command`, and comparing arithmetically
/// would flag EVERY such record as over its limit, which reads as an operator
/// error in the validity window. It is not one: the class has no
/// `ClassOperation` variant at all, so no enforcement point can reach it and no
/// window would ever clear the comparison. `BindingView::NoCodec` is where that
/// class's story belongs.
fn class_window_exceeded(
    class_discriminant: u32,
    not_before: u64,
    expires_at: u64,
) -> Option<bool> {
    let class = GrantClass::from_discriminant(class_discriminant).ok()?;
    let ceiling = proxenos_grants::class_max_validity_secs(class);
    if ceiling == 0 {
        return None;
    }
    Some(expires_at.saturating_sub(not_before) > ceiling)
}

/// The wire's self-consistency rules for one record, or the detail of the first
/// violation found.
///
/// Two independent cross-checks, because they catch different faults: the flag
/// against the signed timestamps (a daemon that computed the window against a
/// different instant than it stamped), and bytes present on a record the same
/// response says it withheld.
///
/// **The byte check is deliberately ONE-DIRECTIONAL, and must stay that way.**
/// Bytes ride only when `within_validity_window` — but the converse does NOT
/// hold: an in-window record with EMPTY bytes is a signed-empty binding, which
/// is legal at the cert layer (which cannot interpret a binding) and which the
/// proto requires be rendered MALFORMED. Adding the reverse clause here would
/// reclassify every one of those as an inconsistency and silently lose the one
/// rendering the wire mandates — `within_validity_window`, not emptiness, is
/// the discriminator.
///
/// Neither side of a genuine disagreement is authoritative enough to win
/// silently, so both are reported rather than resolved.
fn inconsistency(record: &proto::InstalledGrantRecordProto, now: u64) -> Option<String> {
    let derived = window_state(record.not_before_unix, record.expires_at_unix, now);
    let derived_in_window = matches!(derived, WindowState::InWindow);
    if derived_in_window != record.within_validity_window {
        return Some(format!(
            "the response reports within_validity_window = {} for a record whose signed window \
             [{}, {}) puts it {} at the evaluation instant {}",
            record.within_validity_window,
            record.not_before_unix,
            record.expires_at_unix,
            match derived {
                WindowState::Scheduled => "not yet started",
                WindowState::InWindow => "inside",
                WindowState::Expired => "expired",
            },
            now,
        ));
    }
    if !record.within_validity_window && !record.binding.is_empty() {
        return Some(format!(
            "the response withheld this record's binding (within_validity_window = false) but \
             carried {} bytes anyway",
            record.binding.len(),
        ));
    }
    None
}

fn scope_view(s: &proxenos_grants::ProviderScopeV1) -> ProviderScopeView {
    ProviderScopeView {
        provider: s.provider.clone(),
        any_endpoint_host: s.any_endpoint_host,
        // The scalar twin of the wildcard rule: the host is set XOR the bit is.
        endpoint_host: nullable(&s.endpoint_host),
        any_model: s.any_model,
        models: s.models.clone(),
    }
}

fn decoded_view(b: Binding) -> BindingView {
    match b {
        Binding::SshAdmissionV1(b) => BindingView::SshAdmission {
            dialer_device_uuids: b.dialer_device_uuids,
            target_services: b.target_services,
        },
        Binding::SshSigningV1(b) => BindingView::SshSigning {
            allow_self_requester: b.allow_self_requester,
            requester_device_uuids: b.requester_device_uuids,
            key_fingerprints: b.key_fingerprints,
            kinds: b.kinds,
            any_user: b.any_user,
            users: b.users,
            any_destination: b.any_destination,
            dest_hostkey_fingerprints: b.dest_hostkey_fingerprints,
            allow_unbound_destination: b.allow_unbound_destination,
            sshsig_namespaces: b.sshsig_namespaces,
        },
        Binding::InferenceEgressV1(b) => BindingView::InferenceEgress {
            scopes: b.provider_scopes.iter().map(scope_view).collect(),
            any_request_class: b.any_request_class,
            request_classes: b.request_classes,
        },
    }
}

/// Interpret one record's binding.
///
/// Order is load-bearing: consistency first (a contradictory record is never
/// decoded and never rendered as a legitimate withholding), then the window,
/// then the profile, then the codec.
fn binding_view(record: &proto::InstalledGrantRecordProto, now: u64) -> BindingView {
    if let Some(detail) = inconsistency(record, now) {
        return BindingView::Inconsistent { detail };
    }
    if !record.within_validity_window {
        return BindingView::Withheld;
    }
    // Codec selection is from the AUTHORITATIVE (class, version) pair, never
    // from the display string. Resolution is version-first, so a newer signer's
    // format version is refused before its class is even consulted.
    let profile = match proxenos_mesh_cert::resolve_grant_profile(
        record.class_discriminant,
        record.record_format_version,
    ) {
        Ok(p) => p,
        Err(e) => {
            return BindingView::Unsupported {
                error: e.to_string(),
            };
        }
    };
    match proxenos_grants::decode_binding(profile, &record.binding) {
        Ok(b) => decoded_view(b),
        // Registered, designed-only: no codec AND no consumer. The arm matches
        // before any decode, so byte content is irrelevant.
        Err(GrantsError::ClassHasNoCodec) => BindingView::NoCodec,
        // mesh-cert recognized the profile, this grants build has no dispatch
        // for it: a build-capability statement, not a malformed binding.
        Err(e @ GrantsError::UnsupportedProfile) | Err(e @ GrantsError::UnknownClass) => {
            BindingView::Unsupported {
                error: e.to_string(),
            }
        }
        // Every remaining variant is a statement about the BYTES. Matched
        // exhaustively rather than with a wildcard, so a future `GrantsError`
        // cannot silently land here.
        Err(
            e @ (GrantsError::MalformedBinding
            | GrantsError::NonCanonicalBinding
            | GrantsError::EmptyRequiredDimension
            | GrantsError::SetTooLarge
            | GrantsError::MalformedFingerprint
            | GrantsError::UnknownVocabularyValue),
        ) => BindingView::Malformed {
            error: e.to_string(),
        },
    }
}

fn record_view(
    record: &proto::InstalledGrantRecordProto,
    local_device_uuid: Option<&str>,
    latched_subject_user: Option<&str>,
    now: u64,
) -> InstalledGrantRecordView {
    InstalledGrantRecordView {
        grant_id: record.grant_id.clone(),
        class_discriminant: record.class_discriminant,
        record_format_version: record.record_format_version,
        // The daemon renders "" rather than guessing a name for a discriminant
        // it cannot resolve; the pane shows the number instead.
        grant_class: nullable(&record.grant_class),
        subject_user: record.subject_user.clone(),
        seat_device_uuid: record.seat_device_uuid.clone(),
        seat_match: identity_match(&record.seat_device_uuid, local_device_uuid),
        subject_match: identity_match(&record.subject_user, latched_subject_user),
        not_before_unix: dec(record.not_before_unix),
        expires_at_unix: dec(record.expires_at_unix),
        window_state: window_state(record.not_before_unix, record.expires_at_unix, now),
        within_validity_window: record.within_validity_window,
        // 0 = UNCOUNTED (unbounded within the window), never exhausted —
        // unambiguous because a zero-use record never verifies.
        use_limit: (record.use_count != 0).then_some(record.use_count),
        human_in_loop: record.human_in_loop,
        class_window_exceeded: class_window_exceeded(
            record.class_discriminant,
            record.not_before_unix,
            record.expires_at_unix,
        ),
        binding: binding_view(record, now),
    }
}

fn installed_set_view(
    set: &proto::InstalledGrantSetProto,
    configured_staleness_secs: u64,
    local_device_uuid: Option<&str>,
    latched_subject_user: Option<&str>,
    now: u64,
) -> InstalledGrantSetView {
    // 0 = no declared cadence, unambiguous because a zero cadence never
    // verifies (ZeroRefreshInterval).
    let declared = (set.refresh_interval_secs != 0).then_some(set.refresh_interval_secs);
    InstalledGrantSetView {
        seq: set.seq,
        set_format_version: set.set_format_version,
        issued_at_unix: dec(set.issued_at_unix),
        age_secs: dec(set.age_secs),
        stale: set.stale,
        // The honest reading of the one pair that cannot arise any other way:
        // age saturates to 0 only for a set dated at or after `now`, and a
        // zero age can never exceed a ceiling, so `stale` alongside it means
        // the forward-dating cleared the skew allowance. NOT a claim that a
        // false value means "not forward-dated" — within-allowance
        // forward-dating is indistinguishable, by design, from composed-now.
        forward_dated_beyond_skew: set.age_secs == 0 && set.stale,
        refresh_interval_secs: declared.map(dec),
        effective_staleness_secs: dec(set.effective_staleness_secs),
        ceiling_bound: ceiling_bound(declared, configured_staleness_secs),
        scope_device_uuid: nullable(&set.scope_device_uuid),
        dropped_unverifiable: set.dropped_unverifiable,
        dropped_duplicate_ids: set.dropped_duplicate_ids.clone(),
        // Signed order, verbatim: never sorted (the ordering is part of what
        // was signed) and never filtered (filtering would hide exactly the
        // mis-scoped record an operator opened this pane to find).
        records: set
            .records
            .iter()
            .map(|r| record_view(r, local_device_uuid, latched_subject_user, now))
            .collect(),
    }
}

fn artifact_view(state: &proto::SignedArtifactStateProto) -> SignedArtifactStateView {
    SignedArtifactStateView {
        state: state.state.clone(),
        seq: state.seq.map(dec),
        reason: nullable(&state.reason),
    }
}

/// The other machines, one to one: what a word means is the pane's.
fn members_view(resp: &proto::QueryInstalledGrantsResponse) -> Vec<MemberSignedStateView> {
    // With this seat's own: a machine that shares its words is told apart.
    let words = crate::fleet::seat_words(
        resp.members
            .iter()
            .map(|member| member.device_uuid.as_str())
            .chain((!resp.local_device_uuid.is_empty()).then_some(resp.local_device_uuid.as_str())),
    );
    resp.members
        .iter()
        .map(|member| MemberSignedStateView {
            device_uuid: member.device_uuid.clone(),
            words: words.get(&member.device_uuid).cloned(),
            connected: member.connected,
            last_exchange_at_unix: member.last_exchange_at_unix.map(dec),
            serves_signed_state: member.serves_signed_state,
            older_build_suspected: member.older_build_suspected,
            posture: nullable(&member.posture),
            list: member.list.as_ref().map(artifact_view),
            set: member.set.as_ref().map(artifact_view),
        })
        .collect()
}

/// The whole projection — total, pure, and the only place this surface's
/// meaning is decided.
fn installed_grants_view(resp: &proto::QueryInstalledGrantsResponse) -> InstalledGrantsView {
    let now = resp.evaluated_at_unix;
    let local_device_uuid = nullable(&resp.local_device_uuid);
    let latched_subject_user = nullable(&resp.latched_subject_user);
    InstalledGrantsView {
        evaluated_at_unix: dec(now),
        posture: resp.posture.clone(),
        configured_staleness_secs: dec(resp.configured_staleness_secs),
        installed_set: resp.installed_set.as_ref().map(|s| {
            installed_set_view(
                s,
                resp.configured_staleness_secs,
                local_device_uuid.as_deref(),
                latched_subject_user.as_deref(),
                now,
            )
        }),
        members: members_view(resp),
        local_device_uuid,
        latched_subject_user,
    }
}

/// The seat's installed grant set (tag 99, RAM-only and strictly local).
///
/// An absent `installed_set` means nothing is installed — never delivered,
/// parked for want of a membership snapshot, or every candidate refused. A
/// state, not an error.
#[tauri::command]
pub async fn installed_grants(
    state: tauri::State<'_, DaemonState>,
) -> Result<InstalledGrantsView, AppError> {
    // The lock is held across the round trip ONLY. Projection decodes up to
    // 1024 bindings, and holding the session mutex through that would block
    // every other app command for the duration.
    let resp = {
        let mut slot = state.lock().await;
        let session = slot
            .as_mut()
            .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
        session
            .round_trip(proto::client_frame::Body::QueryInstalledGrants(
                proto::QueryInstalledGrantsRequest {},
            ))
            .await?
    };
    let proto::server_frame::Body::QueryInstalledGrants(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to QueryInstalledGrants",
        ));
    };
    Ok(installed_grants_view(&resp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    const NOW: u64 = 1_760_000_000;
    const SEAT: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER_SEAT: &str = "22222222-2222-4222-8222-222222222222";
    const USER: &str = "33333333-3333-4333-8333-333333333333";
    const FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    /// A record inside its window at [`NOW`], with no binding bytes.
    fn record() -> proto::InstalledGrantRecordProto {
        proto::InstalledGrantRecordProto {
            grant_id: "g-1".into(),
            class_discriminant: 1,
            record_format_version: 1,
            grant_class: "ssh-admission".into(),
            subject_user: USER.into(),
            seat_device_uuid: SEAT.into(),
            not_before_unix: NOW - 100,
            expires_at_unix: NOW + 100,
            use_count: 0,
            human_in_loop: false,
            within_validity_window: true,
            binding: Vec::new(),
        }
    }

    fn admission_bytes() -> Vec<u8> {
        proxenos_grants::SshAdmissionBindingV1 {
            dialer_device_uuids: vec![OTHER_SEAT.into()],
            target_services: vec!["ssh".into()],
        }
        .encode_to_vec()
    }

    fn signing_bytes() -> Vec<u8> {
        proxenos_grants::SshSigningBindingV1 {
            allow_self_requester: true,
            requester_device_uuids: Vec::new(),
            key_fingerprints: vec![FP.into()],
            kinds: vec!["userauth".into()],
            any_user: true,
            users: Vec::new(),
            any_destination: true,
            dest_hostkey_fingerprints: Vec::new(),
            allow_unbound_destination: false,
            sshsig_namespaces: Vec::new(),
        }
        .encode_to_vec()
    }

    fn egress_bytes() -> Vec<u8> {
        proxenos_grants::InferenceEgressBindingV1 {
            provider_scopes: vec![proxenos_grants::ProviderScopeV1 {
                provider: "anthropic".into(),
                any_endpoint_host: false,
                endpoint_host: "api.anthropic.com".into(),
                any_model: true,
                models: Vec::new(),
            }],
            any_request_class: false,
            // Sets are strictly increasing in the canonical form, so this is
            // lexical order, not the class ladder's.
            request_classes: vec!["mid".into(), "small".into()],
        }
        .encode_to_vec()
    }

    fn set_of(records: Vec<proto::InstalledGrantRecordProto>) -> proto::InstalledGrantSetProto {
        proto::InstalledGrantSetProto {
            seq: 7,
            set_format_version: 1,
            issued_at_unix: NOW - 3600,
            age_secs: 3600,
            stale: false,
            refresh_interval_secs: 0,
            effective_staleness_secs: 90 * 24 * 3600,
            scope_device_uuid: String::new(),
            dropped_unverifiable: 0,
            dropped_duplicate_ids: Vec::new(),
            records,
        }
    }

    fn response(set: Option<proto::InstalledGrantSetProto>) -> proto::QueryInstalledGrantsResponse {
        proto::QueryInstalledGrantsResponse {
            evaluated_at_unix: NOW,
            posture: "off".into(),
            configured_staleness_secs: 90 * 24 * 3600,
            local_device_uuid: SEAT.into(),
            latched_subject_user: USER.into(),
            installed_set: set,
            members: vec![],
        }
    }

    /// One record's binding as projected at [`NOW`].
    fn view_of(r: proto::InstalledGrantRecordProto) -> BindingView {
        binding_view(&r, NOW)
    }

    #[test]
    fn nothing_installed_still_carries_the_plane_facts() {
        // The absent set is a STATE: posture, ceiling and identity are facts
        // about the plane, which exists on every seat including a mesh-less one.
        let v = installed_grants_view(&response(None));
        assert!(v.installed_set.is_none());
        assert_eq!(v.posture, "off");
        assert_eq!(v.local_device_uuid.as_deref(), Some(SEAT));
        assert_eq!(v.latched_subject_user.as_deref(), Some(USER));
        assert_eq!(v.configured_staleness_secs, "7776000");
    }

    #[test]
    fn the_default_response_projects_without_panicking() {
        let v = installed_grants_view(&proto::QueryInstalledGrantsResponse::default());
        assert!(v.installed_set.is_none());
        assert_eq!(v.local_device_uuid, None);
        assert_eq!(v.latched_subject_user, None);
        assert_eq!(v.evaluated_at_unix, "0");
    }

    /// future/0102: each field of another machine as proxd said it, not known apart from
    /// known, and a number that JavaScript could not hold.
    #[test]
    fn another_machines_state_rides_one_to_one() {
        let full = proto::MemberSignedStateProto {
            device_uuid: OTHER_SEAT.into(),
            connected: true,
            last_exchange_at_unix: Some(NOW - 180),
            serves_signed_state: Some(false),
            older_build_suspected: true,
            posture: "audit".into(),
            // Not shown.
            serves_ssh: Some(false),
            serves_ssh_agent: Some(true),
            list: Some(proto::SignedArtifactStateProto {
                state: "in_force".into(),
                seq: Some(u64::MAX),
                reason: String::new(),
            }),
            set: Some(proto::SignedArtifactStateProto {
                state: "a_word_of_later".into(),
                seq: None,
                reason: "expired".into(),
            }),
        };
        let empty = proto::MemberSignedStateProto {
            device_uuid: "not-a-uuid".into(),
            ..Default::default()
        };
        let mut resp = response(None);
        resp.members = vec![full, empty];
        let words = proxenos_mesh_cert::confirmation_words(OTHER_SEAT).unwrap();
        let expected = [
            MemberSignedStateView {
                device_uuid: OTHER_SEAT.into(),
                words: Some(crate::types::SeatWordsView {
                    words,
                    suffix: None,
                }),
                connected: true,
                last_exchange_at_unix: Some((NOW - 180).to_string()),
                serves_signed_state: Some(false),
                older_build_suspected: true,
                posture: Some("audit".into()),
                list: Some(SignedArtifactStateView {
                    state: "in_force".into(),
                    seq: Some("18446744073709551615".into()),
                    reason: None,
                }),
                set: Some(SignedArtifactStateView {
                    state: "a_word_of_later".into(),
                    seq: None,
                    reason: Some("expired".into()),
                }),
            },
            MemberSignedStateView {
                device_uuid: "not-a-uuid".into(),
                words: None,
                connected: false,
                last_exchange_at_unix: None,
                serves_signed_state: None,
                older_build_suspected: false,
                posture: None,
                list: None,
                set: None,
            },
        ];
        assert_eq!(installed_grants_view(&resp).members, expected);
        assert_eq!(installed_grants_view(&response(None)).members, []);
    }

    #[test]
    fn records_are_neither_filtered_nor_sorted() {
        // Anti-sorted on purpose: ids descend and the OTHER seat's record comes
        // first, so a sort splice or a "this seat only" filter both change the
        // observable output.
        let mut a = record();
        a.grant_id = "g-9".into();
        a.seat_device_uuid = OTHER_SEAT.into();
        let mut b = record();
        b.grant_id = "g-5".into();
        let mut c = record();
        c.grant_id = "g-1".into();
        let v = installed_grants_view(&response(Some(set_of(vec![a, b, c]))));
        let set = v.installed_set.unwrap();
        let ids: Vec<&str> = set.records.iter().map(|r| r.grant_id.as_str()).collect();
        assert_eq!(ids, vec!["g-9", "g-5", "g-1"]);
        assert_eq!(set.records[0].seat_match, IdentityMatch::Different);
    }

    #[test]
    fn empty_string_and_zero_sentinels_become_none() {
        let mut r = record();
        r.grant_class = String::new(); // an unresolvable discriminant
        r.use_count = 0; // uncounted, NOT exhausted
        let mut s = set_of(vec![r]);
        s.refresh_interval_secs = 0; // no declared cadence
        s.scope_device_uuid = String::new(); // fleet-wide
        let mut resp = response(Some(s));
        resp.local_device_uuid = String::new(); // zero OR >1 binding resolved
        resp.latched_subject_user = String::new(); // no sole seat owner
        let v = installed_grants_view(&resp);
        assert_eq!(v.local_device_uuid, None);
        assert_eq!(v.latched_subject_user, None);
        let set = v.installed_set.unwrap();
        assert_eq!(set.refresh_interval_secs, None);
        assert_eq!(set.scope_device_uuid, None);
        assert_eq!(set.records[0].grant_class, None);
        assert_eq!(set.records[0].use_limit, None);
        // An unresolved local value can never match anything.
        assert_eq!(set.records[0].seat_match, IdentityMatch::LocalUnresolved);
        assert_eq!(set.records[0].subject_match, IdentityMatch::LocalUnresolved);
    }

    #[test]
    fn a_nonzero_use_count_is_a_limit_not_a_spend() {
        let mut r = record();
        r.use_count = 500;
        let v = installed_grants_view(&response(Some(set_of(vec![r]))));
        assert_eq!(v.installed_set.unwrap().records[0].use_limit, Some(500));
    }

    #[test]
    fn adjacent_timestamps_past_2_53_stay_distinct() {
        // The reason these ride as decimal strings: as JSON numbers both would
        // parse to 9007199254740992.0 and render identically, silently merging
        // two different records.
        const BIG: u64 = (1u64 << 53) + 1;
        let mut a = record();
        a.grant_id = "a".into();
        a.expires_at_unix = BIG;
        let mut b = record();
        b.grant_id = "b".into();
        b.expires_at_unix = BIG + 1;
        let v = installed_grants_view(&response(Some(set_of(vec![a, b]))));
        let set = v.installed_set.unwrap();
        assert_eq!(set.records[0].expires_at_unix, "9007199254740993");
        assert_eq!(set.records[1].expires_at_unix, "9007199254740994");
        assert_ne!(
            set.records[0].expires_at_unix,
            set.records[1].expires_at_unix
        );
    }

    #[test]
    fn identity_matches_are_tri_state() {
        assert_eq!(identity_match(SEAT, Some(SEAT)), IdentityMatch::Matches);
        assert_eq!(
            identity_match(SEAT, Some(OTHER_SEAT)),
            IdentityMatch::Different
        );
        // The case a bool would collapse into `Different`.
        assert_eq!(identity_match(SEAT, None), IdentityMatch::LocalUnresolved);
    }

    #[test]
    fn window_state_uses_the_half_open_window() {
        // [not_before, expires_at) — both boundaries, both sides.
        assert_eq!(window_state(10, 20, 9), WindowState::Scheduled);
        assert_eq!(window_state(10, 20, 10), WindowState::InWindow);
        assert_eq!(window_state(10, 20, 19), WindowState::InWindow);
        assert_eq!(window_state(10, 20, 20), WindowState::Expired);
    }

    #[test]
    fn the_ceiling_bound_reports_equality_as_both() {
        assert_eq!(ceiling_bound(Some(3600), 7200), CeilingBound::Signer);
        assert_eq!(ceiling_bound(Some(7200), 3600), CeilingBound::Local);
        // The arm a "from_signer" bool could not answer truthfully.
        assert_eq!(ceiling_bound(Some(3600), 3600), CeilingBound::Both);
        assert_eq!(ceiling_bound(None, 3600), CeilingBound::Local);
    }

    #[test]
    fn forward_dating_beyond_the_skew_is_the_zero_age_stale_pair() {
        let mut s = set_of(vec![]);
        s.age_secs = 0;
        s.stale = true;
        let v = installed_grants_view(&response(Some(s)));
        assert!(v.installed_set.unwrap().forward_dated_beyond_skew);
        // A fresh set composed this second reports the same zero age and must
        // NOT be flagged: within-allowance forward-dating is indistinguishable
        // from it by design.
        let mut s = set_of(vec![]);
        s.age_secs = 0;
        s.stale = false;
        let v = installed_grants_view(&response(Some(s)));
        assert!(!v.installed_set.unwrap().forward_dated_beyond_skew);
        // An ordinary stale set is stale without being impossible.
        let mut s = set_of(vec![]);
        s.age_secs = 99_999_999;
        s.stale = true;
        let v = installed_grants_view(&response(Some(s)));
        assert!(!v.installed_set.unwrap().forward_dated_beyond_skew);
    }

    #[test]
    fn an_over_long_window_is_flagged_against_the_class_ceiling() {
        const DAY: u64 = 24 * 3600;
        // ssh-signing's ceiling is 90 days, and it is enforced at `verify` —
        // NOT at the cert layer — so a 91-day record is signed, installed,
        // current and decodable while every enforcement attempt refuses it.
        let mut r = record();
        r.class_discriminant = 2;
        r.not_before_unix = NOW;
        r.expires_at_unix = NOW + 91 * DAY;
        assert_eq!(
            class_window_exceeded(2, r.not_before_unix, r.expires_at_unix),
            Some(true)
        );
        assert_eq!(class_window_exceeded(2, NOW, NOW + 90 * DAY), Some(false));
        // ssh-admission's ceiling is 180 days, so the same window is fine.
        assert_eq!(class_window_exceeded(1, NOW, NOW + 91 * DAY), Some(false));
        // No class, no ceiling to compare against.
        assert_eq!(class_window_exceeded(99, NOW, NOW + 91 * DAY), None);
        // privileged-command's ceiling is ZERO, which must be read as "no
        // honoured window" rather than "every window is too long". Comparing
        // arithmetically would badge every such record as an operator error in
        // a window that no value could fix — the class simply has no
        // enforcement point.
        assert_eq!(class_window_exceeded(4, NOW, NOW + 1), None);
        assert_eq!(class_window_exceeded(4, NOW, NOW + 365 * DAY), None);
    }

    #[test]
    fn the_ceiling_bound_is_computed_against_the_configured_limit() {
        // End-to-end, not against the helper: the helper is only correct if the
        // projection hands it the CONFIGURED ceiling. Handing it the effective
        // one instead — the plausible slip, since both are in scope — would
        // report `Both` for every signer-tighter set (because effective ==
        // min(declared, configured) == declared), telling the operator that
        // both halves bind in exactly the case the wire carries two numbers to
        // disambiguate.
        let mut s = set_of(vec![]);
        s.refresh_interval_secs = 3600;
        s.effective_staleness_secs = 3600;
        let mut resp = response(Some(s));
        resp.configured_staleness_secs = 7200;
        let set = installed_grants_view(&resp).installed_set.unwrap();
        assert_eq!(set.ceiling_bound, CeilingBound::Signer);
        assert_eq!(set.refresh_interval_secs.as_deref(), Some("3600"));
        assert_eq!(set.effective_staleness_secs, "3600");
    }

    #[test]
    fn a_contradictory_window_flag_is_reported_not_resolved() {
        // Flag true, timestamps expired.
        let mut r = record();
        r.expires_at_unix = NOW - 1;
        r.within_validity_window = true;
        assert!(matches!(view_of(r), BindingView::Inconsistent { .. }));
        // Flag false, timestamps inside the window — the other direction, which
        // a "trust the flag" projection would render as an honest withholding.
        let mut r = record();
        r.within_validity_window = false;
        assert!(matches!(view_of(r), BindingView::Inconsistent { .. }));
        // Flag false with bytes anyway: bytes ride only when in-window, so
        // carrying them on a withheld record is the producer contradicting
        // itself. (The converse is NOT a contradiction — see the
        // signed-empty test below.)
        let mut r = record();
        r.not_before_unix = NOW + 10;
        r.expires_at_unix = NOW + 20;
        r.within_validity_window = false;
        r.binding = admission_bytes();
        assert!(matches!(view_of(r), BindingView::Inconsistent { .. }));
    }

    #[test]
    fn a_consistently_out_of_window_record_is_withheld() {
        let mut r = record();
        r.not_before_unix = NOW + 10;
        r.expires_at_unix = NOW + 20;
        r.within_validity_window = false;
        assert!(matches!(view_of(r), BindingView::Withheld));
    }

    #[test]
    fn a_signed_empty_binding_is_malformed_never_absent() {
        // Legal at the cert layer (which cannot interpret a binding) and
        // refused by every launch class: wildcards are affirmative bits, so an
        // empty binding authorizes nothing rather than everything.
        let mut r = record();
        r.binding = Vec::new();
        assert!(matches!(view_of(r), BindingView::Malformed { .. }));
    }

    #[test]
    fn undecodable_bytes_are_malformed() {
        let mut r = record();
        r.binding = vec![0xFF, 0xFF, 0xFF, 0xFF];
        assert!(matches!(view_of(r), BindingView::Malformed { .. }));
    }

    #[test]
    fn the_designed_only_class_reports_no_codec() {
        // The arm matches before any decode, so byte content cannot change it.
        let mut r = record();
        r.class_discriminant = 4;
        r.grant_class = "privileged-command".into();
        assert!(matches!(view_of(r), BindingView::NoCodec));
        let mut r = record();
        r.class_discriminant = 4;
        r.binding = admission_bytes();
        assert!(matches!(view_of(r), BindingView::NoCodec));
    }

    #[test]
    fn unknown_versions_and_classes_are_unsupported_separately() {
        // Profile resolution is VERSION-first, so these are two distinct
        // refusals and a class-only dispatch would pass the first. Assert on
        // the carried error text, not just the variant: mapping every
        // resolution failure to `Unsupported` means the variant alone cannot
        // tell the two apart, so a class-before-version implementation would
        // satisfy a variant-only assertion.
        let mut r = record();
        r.record_format_version = 2; // a known class at an unknown version
        r.binding = admission_bytes();
        let BindingView::Unsupported { error } = view_of(r) else {
            panic!("expected unsupported");
        };
        assert!(error.contains("format_version"), "got {error}");
        let mut r = record();
        r.class_discriminant = 99; // an unknown class at a known version
        r.binding = admission_bytes();
        let BindingView::Unsupported { error } = view_of(r) else {
            panic!("expected unsupported");
        };
        assert!(error.contains("class"), "got {error}");
        // BOTH unknown — the only input whose ANSWER depends on the lookup
        // order, and therefore the only one that pins it. Version-first says
        // "unsupported version"; a class-first implementation would say
        // "unknown class" here while agreeing on the two cases above.
        let mut r = record();
        r.class_discriminant = 99;
        r.record_format_version = 2;
        r.binding = admission_bytes();
        let BindingView::Unsupported { error } = view_of(r) else {
            panic!("expected unsupported");
        };
        assert!(
            error.contains("format_version"),
            "version-first resolution must report the VERSION for (99, 2); got {error}"
        );
    }

    #[test]
    fn the_display_string_never_selects_the_codec() {
        // A mismatched display string must not reach the codec: the
        // (discriminant, version) pair is authoritative.
        let mut r = record();
        r.class_discriminant = 3;
        r.grant_class = "ssh-admission".into();
        r.binding = egress_bytes();
        assert!(matches!(view_of(r), BindingView::InferenceEgress { .. }));
    }

    #[test]
    fn ssh_admission_decodes_with_no_wildcard_bits() {
        let mut r = record();
        r.binding = admission_bytes();
        let BindingView::SshAdmission {
            dialer_device_uuids,
            target_services,
        } = view_of(r)
        else {
            panic!("expected ssh-admission");
        };
        assert_eq!(dialer_device_uuids, vec![OTHER_SEAT.to_string()]);
        assert_eq!(target_services, vec!["ssh".to_string()]);
    }

    #[test]
    fn ssh_signing_carries_its_wildcards_and_its_distinct_authorizations() {
        let mut r = record();
        r.class_discriminant = 2;
        r.binding = signing_bytes();
        let BindingView::SshSigning {
            allow_self_requester,
            key_fingerprints,
            kinds,
            any_user,
            users,
            any_destination,
            allow_unbound_destination,
            ..
        } = view_of(r)
        else {
            panic!("expected ssh-signing");
        };
        // Wildcards ride as affirmative bits, with their sets empty.
        assert!(any_user);
        assert!(users.is_empty());
        assert!(any_destination);
        // Not wildcards: distinct authorizations that must render as such.
        assert!(allow_self_requester);
        assert!(!allow_unbound_destination);
        assert_eq!(key_fingerprints, vec![FP.to_string()]);
        assert_eq!(kinds, vec!["userauth".to_string()]);
    }

    #[test]
    fn inference_egress_decodes_its_scopes() {
        let mut r = record();
        r.class_discriminant = 3;
        r.binding = egress_bytes();
        let BindingView::InferenceEgress {
            scopes,
            any_request_class,
            request_classes,
        } = view_of(r)
        else {
            panic!("expected inference-egress");
        };
        assert!(!any_request_class);
        assert_eq!(
            request_classes,
            vec!["mid".to_string(), "small".to_string()]
        );
        assert_eq!(scopes.len(), 1);
        assert_eq!(scopes[0].provider, "anthropic");
        assert!(!scopes[0].any_endpoint_host);
        assert_eq!(
            scopes[0].endpoint_host.as_deref(),
            Some("api.anthropic.com")
        );
        // The wildcard is the BIT; the empty list is its consequence, never its
        // cause.
        assert!(scopes[0].any_model);
        assert!(scopes[0].models.is_empty());
    }

    #[test]
    fn drop_diagnostics_are_carried_verbatim() {
        let mut s = set_of(vec![]);
        s.dropped_unverifiable = 3;
        s.dropped_duplicate_ids = vec!["g-dup".into()];
        let set = installed_grants_view(&response(Some(s)))
            .installed_set
            .unwrap();
        assert_eq!(set.dropped_unverifiable, 3);
        assert_eq!(set.dropped_duplicate_ids, vec!["g-dup".to_string()]);
    }
}
