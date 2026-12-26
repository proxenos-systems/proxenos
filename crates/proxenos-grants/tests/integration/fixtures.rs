// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared fixtures: canonical bindings, a software-root grant set, and a
//! matching membership snapshot.

use proxenos_grants::binding::{
    SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_grants::{
    Binding, GrantClass, InferenceEgressBindingV1, ProviderScopeV1, encode_binding,
};
use proxenos_mesh_cert::{
    AuthorizedSet, CertPayload, GRANT_INFERENCE_EGRESS_PROFILE_V1,
    GRANT_PRIVILEGED_COMMAND_PROFILE_V1, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1, GrantProfile, GrantRecord, GrantRecordPayload, MeshRoot,
    VerifiedGrantSet, VerifierPolicy, verify_grant_set,
};

pub const NOW: u64 = 1_800_000_000;
// Canonical device UUIDs (the v3 grammar, ADR 0030) with mnemonic trailing
// bytes — the pre-v3 fixtures were the name-shaped "odin-dev" (seat),
// "mac-dev" (peer), "frigg-dev" (other). Note SEAT < PEER < OTHER in byte
// order now, where the old names ordered PEER < SEAT — mind any test that
// reasons about sorted-set order.
pub const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
pub const PEER: &str = "00000000-0000-4000-8000-00000000bee2";
pub const OTHER: &str = "00000000-0000-4000-8000-00000000cafe";
pub const USER: &str = "123e4567-e89b-12d3-a456-426614174000";

/// A well-formed OpenSSH SHA-256 fingerprint (43 unpadded base64 chars).
pub const KEY_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
pub const HOST_FP: &str = "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA";

pub fn profile(class: GrantClass) -> GrantProfile {
    match class {
        GrantClass::SshAdmission => GRANT_SSH_ADMISSION_PROFILE_V1,
        GrantClass::SshSigning => GRANT_SSH_SIGNING_PROFILE_V1,
        GrantClass::InferenceEgress => GRANT_INFERENCE_EGRESS_PROFILE_V1,
        GrantClass::PrivilegedCommand => GRANT_PRIVILEGED_COMMAND_PROFILE_V1,
    }
}

pub fn payload_profile(payload: &GrantRecordPayload) -> GrantProfile {
    profile(GrantClass::from_discriminant(payload.class).expect("fixture class"))
}

pub fn admission_binding(dialers: &[&str]) -> Binding {
    Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: sorted(dialers),
        target_services: vec!["ssh".into()],
    })
}

/// A userauth-only signing binding pinned to one destination host key.
pub fn signing_binding_userauth(users: &[&str], hosts: &[&str]) -> Binding {
    Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_USERAUTH.into()],
        any_user: users.is_empty(),
        users: sorted(users),
        any_destination: false,
        dest_hostkey_fingerprints: sorted(hosts),
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    })
}

pub fn signing_binding_sshsig(namespaces: &[&str]) -> Binding {
    Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![KEY_FP.into()],
        kinds: vec![SIGN_KIND_SSHSIG.into()],
        any_user: false,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: false,
        sshsig_namespaces: sorted(namespaces),
    })
}

/// An egress binding whose single scope covers ANY endpoint of `provider`.
pub fn egress_binding(provider: &str, models: &[&str], classes: &[&str]) -> Binding {
    egress_binding_scoped(provider, None, models, classes)
}

/// An egress binding pinned to one endpoint host (`Some`) or covering any
/// (`None`) — the distinction the affirmative `any_endpoint_host` bit encodes.
pub fn egress_binding_scoped(
    provider: &str,
    host: Option<&str>,
    models: &[&str],
    classes: &[&str],
) -> Binding {
    Binding::InferenceEgressV1(InferenceEgressBindingV1 {
        provider_scopes: vec![provider_scope(provider, host, models)],
        any_request_class: classes.is_empty(),
        request_classes: sorted(classes),
    })
}

pub fn provider_scope(provider: &str, host: Option<&str>, models: &[&str]) -> ProviderScopeV1 {
    ProviderScopeV1 {
        provider: provider.into(),
        any_endpoint_host: host.is_none(),
        endpoint_host: host.unwrap_or("").to_owned(),
        any_model: models.is_empty(),
        models: sorted(models),
    }
}

pub fn sorted(v: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = v.iter().map(|s| (*s).to_owned()).collect();
    out.sort();
    out.dedup();
    out
}

/// A grant record payload with the fixture defaults; callers mutate one field.
pub fn record_payload(id: &str, class: GrantClass, binding: &Binding) -> GrantRecordPayload {
    GrantRecordPayload {
        format_version: profile(class).format_version(),
        grant_id: id.into(),
        subject_user: USER.into(),
        seat_device_uuid: SEAT.into(),
        class: class.discriminant(),
        binding: encode_binding(binding).expect("fixture binding must be legal"),
        not_before_unix: NOW - 60,
        expires_at_unix: NOW + 3600,
        use_count: None,
        human_in_loop: false,
    }
}

/// A software-root rig: mint the records, sign a set, verify it back.
pub fn signed_set(root: &MeshRoot, payloads: Vec<GrantRecordPayload>) -> VerifiedGrantSet {
    signed_set_at(root, payloads, NOW)
}

/// The same, with an explicit `issued_at` — for the freshness cases.
pub fn signed_set_at(
    root: &MeshRoot,
    payloads: Vec<GrantRecordPayload>,
    issued_at: u64,
) -> VerifiedGrantSet {
    let records: Vec<GrantRecord> = payloads
        .into_iter()
        .map(|p| {
            root.mint_grant_record(payload_profile(&p), p)
                .expect("mint")
        })
        .collect();
    let set = root
        .sign_grant_set(GRANT_SET_PROFILE_V1, 1, issued_at, None, None, records)
        .expect("sign set");
    verify_grant_set(&set, &root.root_public_sec1(), SEAT).expect("verify set")
}

/// A snapshot in which `members` are current, each with a capability key — the
/// seat resolution source.
pub fn snapshot_with(root: &MeshRoot, members: &[&str]) -> AuthorizedSet {
    snapshot_keyless(root, members, &[])
}

/// The same, with the capability slot of each member in `keyless` empty.
pub fn snapshot_keyless(root: &MeshRoot, members: &[&str], keyless: &[&str]) -> AuthorizedSet {
    let members: Vec<_> = members
        .iter()
        .map(|dev| (*dev, !keyless.contains(dev), NOW + 86_400))
        .collect();
    snapshot_of(root, &members)
}

/// Each member as its device, whether it has a capability key, and the last
/// second of its certificate.
pub fn snapshot_of(root: &MeshRoot, members: &[(&str, bool, u64)]) -> AuthorizedSet {
    let certs: Vec<_> = members
        .iter()
        .enumerate()
        .map(|(i, (dev, keyed, not_after_unix))| {
            let mut id = [0u8; 32];
            id[0] = (i + 1) as u8;
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: id.to_vec(),
                device_uuid: (*dev).to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: *not_after_unix,
                capability_pubkey: if *keyed {
                    proxenos_mesh_cert::CapabilityKey::from_seed(&[i as u8 + 1; 32])
                        .public_bytes()
                        .to_vec()
                } else {
                    vec![]
                },
                transport_key_kind: 0,
                not_before_unix: NOW - 86_400,
                key_provenance: 0,
                issuer_key_sec1: vec![],
                user_id: String::new(),
            })
            .expect("mint cert")
        })
        .collect();
    AuthorizedSet::from_snapshot(
        &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
        &root.root_public_sec1(),
        NOW,
        VerifierPolicy::AllowDevSoftware,
    )
    .expect("snapshot")
}
