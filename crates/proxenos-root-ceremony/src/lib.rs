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
mod rows;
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
pub use rows::{
    BaselineHealth, BlockKind, CardSection, Emphasis, GrantCard, NO_CAPABILITY_KEY, REBUILT_BANNER,
    RESTORE_BADGE_DETAILS, RESTORE_BADGE_LINE, RESTORE_BADGE_TITLE, ReaddKeyChange, Row, SCOPE_ROW,
    ScreenEmphasis, ScreenEntry, ScreenInput, ScreenRow, UNTOUCHED_ROW, added_header,
    approval_screen, approve_title, cadence_row, capability_line, changed_header, confusable_peer,
    date_text, duration_text, endpoint_change_line, endpoint_line, endpoint_readd, escaped_twin,
    fingerprint_chunks, identity_detail, long_lived_threshold_seconds, member_cert_validity_line,
    new_machine_heading, readd_line, reissued_header, revoke_all_toggle, revoked_header, seat_line,
    seq_row, window_text,
};
