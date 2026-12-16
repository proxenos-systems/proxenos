// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The root phone's ceremony logic, pure.
//!
//! From a ceremony request's bytes and the phone's own baseline, this crate
//! computes what the iOS root app computes before any signature: the decoded
//! request or its refusal, the preflight refusals, the membership and relay
//! diff, the grant diff, and the approval rows. The Android root app uses it
//! from its first build (`docs/prds/android/README.md`); the iOS app keeps its
//! Swift until a later decision moves it.
//!
//! **Pure:** no I/O, no clock, no randomness, no `unsafe`, no FFI. The caller
//! passes the request bytes, the baseline, the time and the allocated ids.
//!
//! **Called, never copied:** the relay set rule, the device-uuid and grant-id
//! grammars and the frozen scalar rule come from `proxenos-mesh-cert`; the
//! binding types, codecs and class ceilings from `proxenos-grants`.

mod baseline;
mod diff;
mod digest;
mod engine;
mod grants;
mod json;
mod request;
mod request_error;
mod text;

pub use baseline::{
    Baseline, BaselineAnchor, GrantBaselineRecord, GrantPlaneBaseline, Member, StoredBinding,
    StoredProviderScope, StoredRelay, Tombstone, anchor_from_json, anchor_to_json,
    baseline_from_json, baseline_to_json,
};
pub use diff::{
    AddedRow, CapabilityKeyChange, ChangedRow, FieldChange, GrantDiff, KeyChange, MembershipDiff,
    NewRow, PriorBearer, ReissuedRow, RelayChange, SetChange, reissue_key,
};
pub use digest::canonical_digest;
pub use engine::{CeremonyError, DEFAULT_VALIDITY_SECONDS, preflight, recovery_baseline};
pub use grants::grant_id_error;
pub use json::MalformedKind;
pub use request::{
    CeremonyRequest, ExistingMember, GrantClass, GrantRecord, Grants, GrantsReplace, NewMember,
    Relay, SUPPORTED_VERSION, decode_request, petname_error,
};
pub use request_error::RequestError;
