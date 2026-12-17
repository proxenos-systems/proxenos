// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The request's canonical digest: the replay ledger's key.
//!
//! The iOS app's `CeremonyRequest.canonicalDigest`, byte for byte, so a
//! ledger either app wrote refuses the same replays: SHA-256 over a
//! domain-separated, order-independent, length-prefixed encoding. A request
//! with any keyless member folds under the `-framed-v1` domain with every
//! capability slot length-prefixed; a fully keyed one keeps the original
//! domain and raw slots. Phone-internal: never on a wire.

use proxenos_grants::Binding;
use sha2::{Digest, Sha256};

use crate::request::{CeremonyRequest, GrantRecord, Grants};
use crate::text;

fn length_prefixed(data: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&(data.len() as u64).to_be_bytes());
    out.extend_from_slice(data);
}

fn count(n: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(&(n as u64).to_be_bytes());
}

/// `Data(hexString: value.lowercased()) ?? Data()`.
fn hex_or_empty(value: &str) -> Vec<u8> {
    text::hex_decode(&value.to_lowercase()).unwrap_or_default()
}

/// Sorted entries, appended: order-independent within a block.
fn sorted_block(mut entries: Vec<Vec<u8>>, out: &mut Vec<u8>) {
    entries.sort();
    for entry in entries {
        out.extend_from_slice(&entry);
    }
}

fn key_slot(capability: Option<&str>, framed: bool, entry: &mut Vec<u8>) {
    let slot = hex_or_empty(capability.unwrap_or_default());
    if framed {
        length_prefixed(&slot, entry);
    } else {
        entry.extend_from_slice(&slot);
    }
}

/// The digest as lowercase hex.
pub fn canonical_digest(request: &CeremonyRequest) -> String {
    let keyless = |key: &Option<String>| key.as_deref().unwrap_or_default().is_empty();
    let framed = request
        .existing
        .iter()
        .any(|member| keyless(&member.capability_pubkey_hex))
        || request
            .new
            .iter()
            .any(|member| keyless(&member.capability_pubkey_hex));
    let domain = if framed {
        format!("proxenos-ceremony-request-v{}-framed-v1\0", request.version)
    } else {
        format!("proxenos-ceremony-request-v{}\0", request.version)
    };
    let mut bytes = domain.into_bytes();
    length_prefixed(request.ceremony_id.as_bytes(), &mut bytes);
    bytes.extend_from_slice(&request.installed_epoch.to_be_bytes());

    count(request.existing.len(), &mut bytes);
    let existing = request
        .existing
        .iter()
        .map(|member| {
            let mut entry = Vec::new();
            length_prefixed(member.uuid.as_bytes(), &mut entry);
            entry.extend_from_slice(&hex_or_empty(&member.endpoint_id_hex));
            key_slot(member.capability_pubkey_hex.as_deref(), framed, &mut entry);
            entry
        })
        .collect();
    sorted_block(existing, &mut bytes);

    count(request.new.len(), &mut bytes);
    let new = request
        .new
        .iter()
        .map(|member| {
            let mut entry = Vec::new();
            length_prefixed(
                member
                    .proposed_petname
                    .as_deref()
                    .unwrap_or_default()
                    .as_bytes(),
                &mut entry,
            );
            entry.extend_from_slice(&hex_or_empty(&member.endpoint_id_hex));
            key_slot(member.capability_pubkey_hex.as_deref(), framed, &mut entry);
            entry
        })
        .collect();
    sorted_block(new, &mut bytes);

    count(request.relays.len(), &mut bytes);
    let relays = request
        .relays
        .iter()
        .map(|relay| {
            let mut entry = Vec::new();
            for field in [
                relay.name.as_str(),
                relay.url.as_str(),
                relay.region.as_deref().unwrap_or_default(),
            ] {
                length_prefixed(field.as_bytes(), &mut entry);
            }
            entry
        })
        .collect();
    sorted_block(relays, &mut bytes);

    match &request.grants {
        Grants::None => length_prefixed(b"none", &mut bytes),
        Grants::Replace(replace) => {
            length_prefixed(b"replace", &mut bytes);
            bytes.extend_from_slice(&replace.installed_seq.to_be_bytes());
            match replace.refresh_interval_secs {
                None => bytes.push(0),
                Some(refresh) => {
                    bytes.push(1);
                    bytes.extend_from_slice(&refresh.to_be_bytes());
                }
            }
            count(replace.records.len(), &mut bytes);
            sorted_block(
                replace.records.iter().map(record_entry).collect(),
                &mut bytes,
            );
        }
    }
    text::hex_encode(&Sha256::digest(&bytes))
}

/// One record: the identity fields length-prefixed (the id leads, so the
/// sorted block orders by id), the scalars fixed-width with presence bytes,
/// then the binding's fold.
fn record_entry(record: &GrantRecord) -> Vec<u8> {
    let mut entry = Vec::new();
    for field in [
        record.grant_id.as_str(),
        record.subject_user.as_str(),
        record.seat_device_uuid.as_str(),
        record.grant_class.as_str(),
    ] {
        length_prefixed(field.as_bytes(), &mut entry);
    }
    entry.extend_from_slice(&record.not_before_unix.to_be_bytes());
    entry.extend_from_slice(&record.expires_at_unix.to_be_bytes());
    match record.use_count {
        None => entry.push(0),
        Some(uses) => {
            entry.push(1);
            entry.extend_from_slice(&uses.to_be_bytes());
        }
    }
    entry.push(u8::from(record.human_in_loop));
    length_prefixed(&binding_fold(&record.binding), &mut entry);
    entry
}

/// Every dimension in prost-tag order; sets as counted, length-prefixed
/// blocks; flags as single bytes.
fn binding_fold(binding: &Binding) -> Vec<u8> {
    let mut fold = Vec::new();
    let block = |items: &[String], fold: &mut Vec<u8>| {
        count(items.len(), fold);
        for item in items {
            length_prefixed(item.as_bytes(), fold);
        }
    };
    match binding {
        Binding::SshAdmissionV1(b) => {
            block(&b.dialer_device_uuids, &mut fold);
            block(&b.target_services, &mut fold);
        }
        Binding::SshSigningV1(b) => {
            fold.push(u8::from(b.allow_self_requester));
            block(&b.requester_device_uuids, &mut fold);
            block(&b.key_fingerprints, &mut fold);
            block(&b.kinds, &mut fold);
            fold.push(u8::from(b.any_user));
            block(&b.users, &mut fold);
            fold.push(u8::from(b.any_destination));
            block(&b.dest_hostkey_fingerprints, &mut fold);
            fold.push(u8::from(b.allow_unbound_destination));
            block(&b.sshsig_namespaces, &mut fold);
        }
        Binding::InferenceEgressV1(b) => {
            count(b.provider_scopes.len(), &mut fold);
            for scope in &b.provider_scopes {
                length_prefixed(scope.provider.as_bytes(), &mut fold);
                fold.push(u8::from(scope.any_endpoint_host));
                length_prefixed(scope.endpoint_host.as_bytes(), &mut fold);
                fold.push(u8::from(scope.any_model));
                block(&scope.models, &mut fold);
            }
            fold.push(u8::from(b.any_request_class));
            block(&b.request_classes, &mut fold);
        }
    }
    fold
}
