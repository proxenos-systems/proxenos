// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The connection driver's deterministic twin (P3-7): the borrow-guard
//! Send/Sync pins, the two append-only vocabularies (reasons and details) as
//! literal sets, and one row per driver decision — every one asserting the
//! typed `Record` and, where the fake is involved, that it saw exactly what it
//! should (and nothing, on a refusal). Ordering rows pin that the taint is
//! judged before the type is classified.

use proxenos_grants::DenyReason;
use proxenos_ssh_agent_broker::connection::{
    Connection, Forward, IdentitiesPending, Outcome, Record, SignPending, Step, UpstreamFailure,
};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::generators::{
    FakeUpstream, Fault, KeyAlgorithm, Rig, ScriptedVerdict, TestKey, UserauthSpec,
    encode_sign_request,
};
use proxenos_ssh_agent_broker::hostkey::{HostKeyError, VerifyError};
use proxenos_ssh_agent_broker::identities::IdentitiesError;
use proxenos_ssh_agent_broker::message::{
    ExtensionRefusal, ForbiddenKind, kind, request_identities,
};
use proxenos_ssh_agent_broker::session_bind::{BindRefusal, BoundBy, DestinationRefusal};
use proxenos_ssh_agent_broker::tbs::TbsError;
use proxenos_ssh_agent_broker::verdict::SignContext;
use proxenos_ssh_agent_broker::wire::WireError;
use static_assertions::assert_impl_all;

// The one-outstanding-effect guard rests on `&mut Connection`, and the daemon
// runs each connection in its own tokio task, so the driver's types must cross
// an await and a task boundary.
assert_impl_all!(Connection: Send, Sync);
assert_impl_all!(Step<'static>: Send);
assert_impl_all!(IdentitiesPending<'static>: Send);
assert_impl_all!(SignPending<'static>: Send);
assert_impl_all!(Forward<'static>: Send);
assert_impl_all!(Record: Send);
assert_impl_all!(SignContext: Send);

/// Every reason `Outcome::Refused.reason` can carry — the append-only reason
/// vocabulary, frozen at PR-1's merge. A new reason is a new entry here.
const REASONS: &[&str] = &[
    "forbidden_type",
    "unknown_type",
    "unsupported_extension",
    "malformed",
    "tainted",
    // S1 bind refusals.
    "bind_malformed",
    "bind_forwarding",
    "bind_session_id_empty",
    "bind_session_id_too_long",
    "already_bound",
    "bind_signature_invalid",
    "bind_signature_unsupported",
    // the four HostKeyError strings (bind host key).
    "hostkey_certificate_unsupported",
    "unsupported_hostkey_algorithm",
    "hostkey_invalid",
    "hostkey_weak",
    // S1 destination refusals.
    "bind_session_mismatch",
    "destination_disagreement",
    "bound_connection_non_userauth",
    // coverage.
    "key_not_covered",
    // the eighteen grant-plane deny reasons: gortyn/1.1's twelve, then
    // future/0284's one, coordinator-roles part 1's one, and gortyn/phase-6's
    // four approval outcomes below.
    "subject_user_unknown",
    "no_grant_set",
    "grant_set_stale",
    "no_matching_grant",
    "grant_expired",
    "peer_not_member",
    "subject_seat_not_member",
    "class_window_exceeded",
    "budget_exhausted",
    "ledger_unavailable",
    "prompt_unavailable",
    "grant_set_scope_mismatch",
    "target_service_unverified",
    "no_capability_key",
    // gortyn/phase-6: the four approval outcomes, also DenyReason strings the
    // core relays verbatim (local-only: no relay accepts one from a peer).
    "approval_timeout",
    "approval_declined",
    "approval_failed",
    "approval_withdrawn",
    // upstream.
    "upstream_unavailable",
    "upstream_failed",
];

/// Every detail `Outcome::Refused.detail` can carry — the append-only detail
/// vocabulary.
const DETAILS: &[&str] = &[
    // the ten ForbiddenKind names.
    "remove_all_rsa_identities",
    "add_identity",
    "remove_identity",
    "remove_all_identities",
    "add_smartcard_key",
    "remove_smartcard_key",
    "lock",
    "unlock",
    "add_id_constrained",
    "add_smartcard_key_constrained",
    // TbsError names.
    "wire",
    "certificate_key",
    "unsupported_flags",
    "session_id_empty",
    "session_id_too_long",
    "not_userauth_request",
    "invalid_user",
    "user_too_long",
    "service_not_ssh_connection",
    "unknown_method",
    "signature_flag_not_one",
    "invalid_algorithm",
    "algorithm_key_mismatch",
    "public_key_mismatch",
    "invalid_namespace",
    "namespace_too_long",
    "reserved_not_empty",
    "unknown_hash_algorithm",
    "digest_length",
    // the four HostKeyError strings (a hostbound blob's host key).
    "hostkey_certificate_unsupported",
    "unsupported_hostkey_algorithm",
    "hostkey_invalid",
    "hostkey_weak",
    // ExtensionRefusal names.
    "extension_malformed",
    "unsupported_name",
    // UpstreamFailure names.
    "not_identities_answer",
    "not_sign_response",
    "upstream_refused",
    "reply_not_framed",
    // IdentitiesError names.
    "identities_malformed",
    "too_many_identities",
    "answer_over_ceiling",
];

fn set(items: &[&'static str]) -> std::collections::BTreeSet<&'static str> {
    items.iter().copied().collect()
}

// The match must stay exhaustive when an enum grows. Its pattern set must
// also equal the variants actually sampled, so adding a pattern alone cannot
// hide a missing row. Payload values are exercised separately below.
macro_rules! covers_variants {
    ($rows:expr, $ty:ty, [$($pattern:pat),+ $(,)?]) => {{
        let variant = |value: $ty| match value {
            $($pattern => stringify!($pattern),)+
        };
        let seen: std::collections::BTreeSet<_> =
            $rows.iter().map(|(value, _)| variant(*value)).collect();
        let expected = [$(stringify!($pattern)),+].into_iter().collect();
        assert_eq!(seen, expected, "{} samples omit a variant", stringify!($ty));
    }};
}

#[test]
fn the_two_vocabularies_are_exhaustive_distinct_and_meet_only_at_the_host_key_strings() {
    // Each set is internally distinct.
    assert_eq!(set(REASONS).len(), REASONS.len(), "a reason is duplicated");
    assert_eq!(set(DETAILS).len(), DETAILS.len(), "a detail is duplicated");
    // All snake_case.
    for s in REASONS.iter().chain(DETAILS) {
        assert!(
            !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{s:?} is not snake_case"
        );
    }
    // Reason ∩ detail is EXACTLY the four HostKeyError strings.
    let intersection: std::collections::BTreeSet<&str> =
        set(REASONS).intersection(&set(DETAILS)).copied().collect();
    assert_eq!(
        intersection,
        set(&[
            "hostkey_certificate_unsupported",
            "unsupported_hostkey_algorithm",
            "hostkey_invalid",
            "hostkey_weak",
        ])
    );
}

/// Every `as_str` arm in the crate, read off its enum — so a renamed or
/// swapped string is caught by the code's own output, not by the two literal
/// lists agreeing with themselves. The lists are then pinned as EXACTLY the
/// union of what the enums emit (plus the driver's own literals), with their
/// cardinalities, which is what makes them the append-only vocabularies.
/// Exhaustive matches couple the sample lists to the enum declarations;
/// delegated errors are checked across every inner variant as well.
#[test]
fn every_as_str_string_is_read_from_its_enum_and_the_lists_are_their_union() {
    let wire = WireError::TrailingBytes(1);
    let wires = [
        (
            WireError::Truncated {
                needed: 4,
                remaining: 1,
            },
            "wire",
        ),
        (
            WireError::StringOverrun {
                len: 4,
                remaining: 1,
            },
            "wire",
        ),
        (wire, "wire"),
    ];
    covers_variants!(
        wires,
        WireError,
        [
            WireError::Truncated { .. },
            WireError::StringOverrun { .. },
            WireError::TrailingBytes(_),
        ]
    );
    for (e, want) in wires {
        assert_eq!(TbsError::Wire(e).as_str(), want);
        assert_eq!(HostKeyError::Malformed(e).as_str(), "hostkey_invalid");
        assert_eq!(BindRefusal::Malformed(e).as_str(), "bind_malformed");
        assert_eq!(
            ExtensionRefusal::Malformed(e).as_str(),
            "extension_malformed"
        );
        assert_eq!(
            ExtensionRefusal::MalformedBody(e).as_str(),
            "extension_malformed"
        );
        assert_eq!(IdentitiesError::Wire(e).as_str(), "identities_malformed");
    }
    let forbidden: [(ForbiddenKind, &str); 10] = [
        (
            ForbiddenKind::RemoveAllRsaIdentities,
            "remove_all_rsa_identities",
        ),
        (ForbiddenKind::AddIdentity, "add_identity"),
        (ForbiddenKind::RemoveIdentity, "remove_identity"),
        (ForbiddenKind::RemoveAllIdentities, "remove_all_identities"),
        (ForbiddenKind::AddSmartcardKey, "add_smartcard_key"),
        (ForbiddenKind::RemoveSmartcardKey, "remove_smartcard_key"),
        (ForbiddenKind::Lock, "lock"),
        (ForbiddenKind::Unlock, "unlock"),
        (ForbiddenKind::AddIdConstrained, "add_id_constrained"),
        (
            ForbiddenKind::AddSmartcardKeyConstrained,
            "add_smartcard_key_constrained",
        ),
    ];
    let host_key: [(HostKeyError, &str); 5] = [
        (HostKeyError::Malformed(wire), "hostkey_invalid"),
        (HostKeyError::Certificate, "hostkey_certificate_unsupported"),
        (
            HostKeyError::UnsupportedAlgorithm,
            "unsupported_hostkey_algorithm",
        ),
        (HostKeyError::InvalidKey, "hostkey_invalid"),
        (HostKeyError::WeakKey, "hostkey_weak"),
    ];
    let tbs: [(TbsError, &str); 20] = [
        (TbsError::Wire(wire), "wire"),
        (TbsError::CertificateKey, "certificate_key"),
        (TbsError::UnsupportedFlags { flags: 8 }, "unsupported_flags"),
        (TbsError::SessionIdEmpty, "session_id_empty"),
        (
            TbsError::SessionIdTooLong { len: 129 },
            "session_id_too_long",
        ),
        (
            TbsError::NotUserauthRequest { msg: 51 },
            "not_userauth_request",
        ),
        (TbsError::InvalidUser, "invalid_user"),
        (TbsError::UserTooLong { len: 129 }, "user_too_long"),
        (
            TbsError::ServiceNotSshConnection,
            "service_not_ssh_connection",
        ),
        (TbsError::UnknownMethod, "unknown_method"),
        (
            TbsError::SignatureFlagNotOne { byte: 0 },
            "signature_flag_not_one",
        ),
        (TbsError::InvalidAlgorithm, "invalid_algorithm"),
        (TbsError::AlgorithmKeyMismatch, "algorithm_key_mismatch"),
        (TbsError::PublicKeyMismatch, "public_key_mismatch"),
        (TbsError::HostKey(HostKeyError::WeakKey), "hostkey_weak"),
        (TbsError::InvalidNamespace, "invalid_namespace"),
        (
            TbsError::NamespaceTooLong { len: 129 },
            "namespace_too_long",
        ),
        (TbsError::ReservedNotEmpty { len: 1 }, "reserved_not_empty"),
        (TbsError::UnknownHashAlgorithm, "unknown_hash_algorithm"),
        (
            TbsError::DigestLength {
                expected: 32,
                got: 31,
            },
            "digest_length",
        ),
    ];
    let extension: [(ExtensionRefusal, &str); 3] = [
        (ExtensionRefusal::Malformed(wire), "extension_malformed"),
        (ExtensionRefusal::MalformedBody(wire), "extension_malformed"),
        (
            ExtensionRefusal::UnsupportedName { name_len: 3 },
            "unsupported_name",
        ),
    ];
    let identities: [(IdentitiesError, &str); 3] = [
        (IdentitiesError::Wire(wire), "identities_malformed"),
        (
            IdentitiesError::TooManyIdentities { n: 3000 },
            "too_many_identities",
        ),
        (IdentitiesError::AnswerOverCeiling, "answer_over_ceiling"),
    ];
    let upstream: [(UpstreamFailure, &str); 5] = [
        (
            UpstreamFailure::NotIdentitiesAnswer,
            "not_identities_answer",
        ),
        (UpstreamFailure::NotSignResponse, "not_sign_response"),
        (UpstreamFailure::UpstreamRefused, "upstream_refused"),
        (
            UpstreamFailure::Identities(IdentitiesError::AnswerOverCeiling),
            "answer_over_ceiling",
        ),
        (UpstreamFailure::ReplyNotFramed, "reply_not_framed"),
    ];
    let bind: [(BindRefusal, &str); 11] = [
        (BindRefusal::Tainted, "tainted"),
        (BindRefusal::Malformed(wire), "bind_malformed"),
        (BindRefusal::Forwarding, "bind_forwarding"),
        (BindRefusal::SessionIdEmpty, "bind_session_id_empty"),
        (
            BindRefusal::SessionIdTooLong { len: 129 },
            "bind_session_id_too_long",
        ),
        (BindRefusal::HostKey(HostKeyError::WeakKey), "hostkey_weak"),
        (
            BindRefusal::Signature(VerifyError::Invalid),
            "bind_signature_invalid",
        ),
        (
            BindRefusal::Signature(VerifyError::MalformedSignature),
            "bind_signature_unsupported",
        ),
        (
            BindRefusal::Signature(VerifyError::AlgorithmMismatch),
            "bind_signature_unsupported",
        ),
        (
            BindRefusal::Signature(VerifyError::UnsupportedSignatureAlgorithm),
            "bind_signature_unsupported",
        ),
        (BindRefusal::AlreadyBound, "already_bound"),
    ];
    let destination: [(DestinationRefusal, &str); 4] = [
        (DestinationRefusal::Tainted, "tainted"),
        (
            DestinationRefusal::BindSessionMismatch,
            "bind_session_mismatch",
        ),
        (
            DestinationRefusal::DestinationDisagreement,
            "destination_disagreement",
        ),
        (
            DestinationRefusal::BoundConnectionNonUserauth,
            "bound_connection_non_userauth",
        ),
    ];
    let bound_by: [(BoundBy, &str); 4] = [
        (BoundBy::Both, "both"),
        (BoundBy::SessionBind, "session_bind"),
        (BoundBy::Hostbound, "hostbound"),
        (BoundBy::None, "none"),
    ];
    let deny: [(DenyReason, &str); 18] = [
        (DenyReason::SubjectUserUnknown, "subject_user_unknown"),
        (DenyReason::NoGrantSet, "no_grant_set"),
        (DenyReason::GrantSetStale, "grant_set_stale"),
        (DenyReason::NoMatchingGrant, "no_matching_grant"),
        (DenyReason::GrantExpired, "grant_expired"),
        (DenyReason::PeerNotMember, "peer_not_member"),
        (DenyReason::SubjectSeatNotMember, "subject_seat_not_member"),
        (DenyReason::ClassWindowExceeded, "class_window_exceeded"),
        (DenyReason::BudgetExhausted, "budget_exhausted"),
        (DenyReason::LedgerUnavailable, "ledger_unavailable"),
        (DenyReason::PromptUnavailable, "prompt_unavailable"),
        (
            DenyReason::GrantSetScopeMismatch,
            "grant_set_scope_mismatch",
        ),
        (
            DenyReason::TargetServiceUnverified,
            "target_service_unverified",
        ),
        (DenyReason::NoCapabilityKey, "no_capability_key"),
        (DenyReason::ApprovalTimeout, "approval_timeout"),
        (DenyReason::ApprovalDeclined, "approval_declined"),
        (DenyReason::ApprovalFailed, "approval_failed"),
        (DenyReason::ApprovalWithdrawn, "approval_withdrawn"),
    ];
    covers_variants!(
        forbidden,
        ForbiddenKind,
        [
            ForbiddenKind::RemoveAllRsaIdentities,
            ForbiddenKind::AddIdentity,
            ForbiddenKind::RemoveIdentity,
            ForbiddenKind::RemoveAllIdentities,
            ForbiddenKind::AddSmartcardKey,
            ForbiddenKind::RemoveSmartcardKey,
            ForbiddenKind::Lock,
            ForbiddenKind::Unlock,
            ForbiddenKind::AddIdConstrained,
            ForbiddenKind::AddSmartcardKeyConstrained,
        ]
    );
    covers_variants!(
        host_key,
        HostKeyError,
        [
            HostKeyError::Malformed(_),
            HostKeyError::Certificate,
            HostKeyError::UnsupportedAlgorithm,
            HostKeyError::InvalidKey,
            HostKeyError::WeakKey,
        ]
    );
    covers_variants!(
        tbs,
        TbsError,
        [
            TbsError::Wire(_),
            TbsError::CertificateKey,
            TbsError::UnsupportedFlags { .. },
            TbsError::SessionIdEmpty,
            TbsError::SessionIdTooLong { .. },
            TbsError::NotUserauthRequest { .. },
            TbsError::InvalidUser,
            TbsError::UserTooLong { .. },
            TbsError::ServiceNotSshConnection,
            TbsError::UnknownMethod,
            TbsError::SignatureFlagNotOne { .. },
            TbsError::InvalidAlgorithm,
            TbsError::AlgorithmKeyMismatch,
            TbsError::PublicKeyMismatch,
            TbsError::HostKey(_),
            TbsError::InvalidNamespace,
            TbsError::NamespaceTooLong { .. },
            TbsError::ReservedNotEmpty { .. },
            TbsError::UnknownHashAlgorithm,
            TbsError::DigestLength { .. },
        ]
    );
    covers_variants!(
        extension,
        ExtensionRefusal,
        [
            ExtensionRefusal::Malformed(_),
            ExtensionRefusal::MalformedBody(_),
            ExtensionRefusal::UnsupportedName { .. },
        ]
    );
    covers_variants!(
        identities,
        IdentitiesError,
        [
            IdentitiesError::Wire(_),
            IdentitiesError::TooManyIdentities { .. },
            IdentitiesError::AnswerOverCeiling,
        ]
    );
    covers_variants!(
        upstream,
        UpstreamFailure,
        [
            UpstreamFailure::NotIdentitiesAnswer,
            UpstreamFailure::NotSignResponse,
            UpstreamFailure::UpstreamRefused,
            UpstreamFailure::Identities(_),
            UpstreamFailure::ReplyNotFramed,
        ]
    );
    covers_variants!(
        bind,
        BindRefusal,
        [
            BindRefusal::Tainted,
            BindRefusal::Malformed(_),
            BindRefusal::Forwarding,
            BindRefusal::SessionIdEmpty,
            BindRefusal::SessionIdTooLong { .. },
            BindRefusal::HostKey(_),
            BindRefusal::Signature(VerifyError::Invalid),
            BindRefusal::Signature(VerifyError::MalformedSignature),
            BindRefusal::Signature(VerifyError::AlgorithmMismatch),
            BindRefusal::Signature(VerifyError::UnsupportedSignatureAlgorithm),
            BindRefusal::AlreadyBound,
        ]
    );
    covers_variants!(
        destination,
        DestinationRefusal,
        [
            DestinationRefusal::Tainted,
            DestinationRefusal::BindSessionMismatch,
            DestinationRefusal::DestinationDisagreement,
            DestinationRefusal::BoundConnectionNonUserauth,
        ]
    );
    covers_variants!(
        bound_by,
        BoundBy,
        [
            BoundBy::Both,
            BoundBy::SessionBind,
            BoundBy::Hostbound,
            BoundBy::None,
        ]
    );
    covers_variants!(
        deny,
        DenyReason,
        [
            DenyReason::SubjectUserUnknown,
            DenyReason::NoGrantSet,
            DenyReason::GrantSetStale,
            DenyReason::NoMatchingGrant,
            DenyReason::GrantExpired,
            DenyReason::PeerNotMember,
            DenyReason::SubjectSeatNotMember,
            DenyReason::ClassWindowExceeded,
            DenyReason::BudgetExhausted,
            DenyReason::LedgerUnavailable,
            DenyReason::PromptUnavailable,
            DenyReason::GrantSetScopeMismatch,
            DenyReason::TargetServiceUnverified,
            DenyReason::NoCapabilityKey,
            DenyReason::ApprovalTimeout,
            DenyReason::ApprovalDeclined,
            DenyReason::ApprovalFailed,
            DenyReason::ApprovalWithdrawn,
        ]
    );
    for (e, want) in host_key {
        assert_eq!(
            TbsError::HostKey(e).as_str(),
            want,
            "TbsError::HostKey({e:?})"
        );
        assert_eq!(
            BindRefusal::HostKey(e).as_str(),
            want,
            "BindRefusal::HostKey({e:?})"
        );
    }
    for (e, want) in identities {
        assert_eq!(
            UpstreamFailure::Identities(e).as_str(),
            want,
            "UpstreamFailure::Identities({e:?})"
        );
    }
    for (k, want) in forbidden {
        assert_eq!(k.as_str(), want, "{k:?}");
    }
    for (e, want) in host_key {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in tbs {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in extension {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in identities {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in upstream {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in bind {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (e, want) in destination {
        assert_eq!(e.as_str(), want, "{e:?}");
    }
    for (b, want) in bound_by {
        assert_eq!(b.as_str(), want, "{b:?}");
    }
    for (r, want) in deny {
        assert_eq!(r.as_str(), want, "{r:?}");
    }
    // The lists ARE the unions — nothing in a list the code cannot emit,
    // nothing emitted that a list lacks.
    let mut reasons = set(&[
        "forbidden_type",
        "unknown_type",
        "unsupported_extension",
        "malformed",
        "key_not_covered",
        "upstream_unavailable",
        "upstream_failed",
    ]);
    reasons.extend(bind.iter().map(|(_, s)| *s));
    // `BindRefusal::HostKey(e)` relays every HostKeyError string as a reason.
    reasons.extend(host_key.iter().map(|(_, s)| *s));
    reasons.extend(destination.iter().map(|(_, s)| *s));
    reasons.extend(deny.iter().map(|(_, s)| *s));
    assert_eq!(reasons, set(REASONS));
    let mut details = std::collections::BTreeSet::new();
    details.extend(forbidden.iter().map(|(_, s)| *s));
    details.extend(tbs.iter().map(|(_, s)| *s));
    details.extend(host_key.iter().map(|(_, s)| *s));
    details.extend(extension.iter().map(|(_, s)| *s));
    details.extend(upstream.iter().map(|(_, s)| *s));
    details.extend(identities.iter().map(|(_, s)| *s));
    assert_eq!(details, set(DETAILS));
    // The cardinalities the close text and the invariants cite.
    assert_eq!(REASONS.len(), 40);
    assert_eq!(DETAILS.len(), 42);
}

#[test]
fn ssh_add_delete_all_sends_19_then_9_and_both_are_named_remove_all() {
    // `ssh-add -D` (`delete_all` in ssh-add.c) sends the modern wipe and then,
    // unconditionally, the SSH1-era one; OpenSSH's agent serves both. Here
    // both refuse `forbidden_type` with their own detail, and the fake sees
    // nothing.
    let mut stream = encode_frame(kind::REMOVE_ALL_IDENTITIES, &[]).unwrap();
    stream.extend(encode_frame(kind::REMOVE_ALL_RSA_IDENTITIES, &[]).unwrap());
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&stream);
    assert_eq!(reason(&r[0]), Some("forbidden_type"));
    assert_eq!(detail(&r[0]), Some("remove_all_identities"));
    assert_eq!(reason(&r[1]), Some("forbidden_type"));
    assert_eq!(detail(&r[1]), Some("remove_all_rsa_identities"));
    assert_eq!(rig.sent, [[0, 0, 0, 1, 5], [0, 0, 0, 1, 5]]);
    assert!(rig.fake().seen().is_empty());
}

#[test]
fn every_grant_deny_reason_is_in_the_reason_vocabulary() {
    // The eighteen DenyReason strings are relayed verbatim — so each must be a
    // registered reason (drift between grants and this crate is caught here).
    for r in [
        DenyReason::SubjectUserUnknown,
        DenyReason::NoGrantSet,
        DenyReason::GrantSetStale,
        DenyReason::NoMatchingGrant,
        DenyReason::GrantExpired,
        DenyReason::PeerNotMember,
        DenyReason::SubjectSeatNotMember,
        DenyReason::ClassWindowExceeded,
        DenyReason::BudgetExhausted,
        DenyReason::LedgerUnavailable,
        DenyReason::PromptUnavailable,
        DenyReason::GrantSetScopeMismatch,
        DenyReason::TargetServiceUnverified,
        DenyReason::NoCapabilityKey,
        DenyReason::ApprovalTimeout,
        DenyReason::ApprovalDeclined,
        DenyReason::ApprovalFailed,
        DenyReason::ApprovalWithdrawn,
    ] {
        assert!(set(REASONS).contains(r.as_str()), "{}", r.as_str());
    }
}

// ---- helpers ----

fn user_key() -> Vec<u8> {
    use proxenos_ssh_agent_broker::generators::UserKeyBlob;
    UserKeyBlob {
        rsa: false,
        body: vec![7u8; 36],
    }
    .encode()
}

/// A SIGN_REQUEST frame for `key` (classic userauth), session `sid`.
fn sign_frame(key: &[u8], sid: &[u8]) -> Vec<u8> {
    let data = UserauthSpec {
        session_id: sid.to_vec(),
        user: "git".to_owned(),
        hostbound: false,
    }
    .encode(key, "ssh-ed25519", &[])
    .bytes;
    encode_frame(
        kind::SIGN_REQUEST,
        &encode_sign_request(key, &data, 0).bytes,
    )
    .unwrap()
}

fn reason(r: &Record) -> Option<&'static str> {
    match r.outcome {
        Outcome::Refused { reason, .. } => Some(reason),
        Outcome::Served => None,
    }
}

fn detail(r: &Record) -> Option<&'static str> {
    match r.outcome {
        Outcome::Refused { detail, .. } => detail,
        Outcome::Served => None,
    }
}

fn covered_rig(fake_keys: Vec<TestKey>) -> Rig {
    let covered: Vec<Fingerprint> = fake_keys
        .iter()
        .map(|k| Fingerprint::of_blob(&k.public_blob()))
        .collect();
    Rig::new(FakeUpstream::new(fake_keys), covered)
}

#[test]
fn the_forbidden_and_unknown_types_refuse_and_the_fake_is_never_touched() {
    let mut rig = covered_rig(vec![]);
    let records = rig.drive(&encode_frame(kind::ADD_IDENTITY, &[0u8; 4]).unwrap());
    assert_eq!(reason(&records[0]), Some("forbidden_type"));
    assert_eq!(detail(&records[0]), Some("add_identity"));
    let mut rig = covered_rig(vec![]);
    let records = rig.drive(&encode_frame(200, &[]).unwrap());
    assert_eq!(reason(&records[0]), Some("unknown_type"));
    assert!(rig.fake().seen().is_empty());
}

#[test]
fn request_identities_bytes_are_the_one_loop_frame() {
    assert_eq!(request_identities(), [0, 0, 0, 1, 0x0b]);
}

#[test]
fn a_query_is_answered_locally_in_one_frame_and_the_fake_is_never_touched() {
    use proxenos_ssh_agent_broker::message::query_response;
    use proxenos_ssh_agent_broker::wire::Writer;
    let mut w = Writer::new();
    w.put_string(b"query");
    let mut rig = covered_rig(vec![]);
    let records = rig.drive(&encode_frame(kind::EXTENSION, &w.into_bytes()).unwrap());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].outcome, Outcome::Served);
    assert_eq!(rig.sent[0], query_response());
    assert!(rig.fake().seen().is_empty());
}

#[test]
fn a_malformed_supported_query_answers_28_but_invalid_names_still_answer_five() {
    use proxenos_ssh_agent_broker::message::query_response;
    use proxenos_ssh_agent_broker::wire::Writer;

    let mut query = Writer::new();
    query.put_string(b"query");
    let query = query.into_bytes();
    let mut rows = Vec::new();
    for tail in [&[0][..], &[0, 0, 0, 0][..], &b"query"[..]] {
        let mut payload = query.clone();
        payload.extend_from_slice(tail);
        rows.push((payload, 28, "malformed", "extension_malformed"));
    }
    // Neither a truncated length nor a truncated name has identified a
    // supported extension. Both remain ordinary FAILUREs.
    for payload in [
        vec![],
        vec![0, 0, 0],
        vec![0, 0, 0, 6, b'q', b'u', b'e', b'r', b'y'],
    ] {
        rows.push((payload, 5, "malformed", "extension_malformed"));
    }
    for name in [&b"query\0"[..], &b"queryx"[..], &b""[..]] {
        let mut payload = Writer::new();
        payload.put_string(name);
        payload.put_u8(0);
        rows.push((
            payload.into_bytes(),
            5,
            "unsupported_extension",
            "unsupported_name",
        ));
    }
    for (payload, code, expected_reason, expected_detail) in rows {
        // A following valid query must still be served, in order, exactly
        // once: a body refusal does not taint or poison the connection.
        let mut stream = encode_frame(kind::EXTENSION, &payload).unwrap();
        stream.extend(encode_frame(kind::EXTENSION, &query).unwrap());
        let mut rig = covered_rig(vec![]);
        let records = rig.drive(&stream);
        assert_eq!(records.len(), 2);
        assert_eq!(rig.sent, [vec![0, 0, 0, 1, code], query_response()]);
        assert_eq!(reason(&records[0]), Some(expected_reason));
        assert_eq!(detail(&records[0]), Some(expected_detail));
        assert_eq!(records[1].outcome, Outcome::Served);
        assert!(rig.fake().seen().is_empty());
    }
}

#[test]
fn an_unsupported_extension_name_and_a_malformed_one_refuse_distinctly() {
    use proxenos_ssh_agent_broker::wire::Writer;
    let mut w = Writer::new();
    w.put_string(b"no-such-extension@example.com");
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&encode_frame(kind::EXTENSION, &w.into_bytes()).unwrap());
    assert_eq!(reason(&r[0]), Some("unsupported_extension"));
    assert_eq!(detail(&r[0]), Some("unsupported_name"));
    // An extension whose name string does not even parse.
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&encode_frame(kind::EXTENSION, &[0, 0, 0, 9, b'x']).unwrap());
    assert_eq!(reason(&r[0]), Some("malformed"));
    assert_eq!(detail(&r[0]), Some("extension_malformed"));
}

#[test]
fn a_forwarding_bind_answers_28_then_taints_and_every_later_request_is_five() {
    let server = TestKey::generate(KeyAlgorithm::Ed25519);
    let sid = vec![0x11; 32];
    let sig = server.sign(&sid);
    use proxenos_ssh_agent_broker::generators::encode_session_bind;
    let fwd = encode_session_bind(&server.public_blob(), &sid, &sig, 1).bytes;
    let mut stream = encode_frame(kind::EXTENSION, &fwd).unwrap();
    // A later identities request and a forbidden type — both must read tainted.
    stream.extend(request_identities());
    stream.extend(encode_frame(kind::ADD_IDENTITY, &[0u8; 4]).unwrap());
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&stream);
    assert_eq!(reason(&r[0]), Some("bind_forwarding"));
    assert_eq!(rig.sent[0], [0, 0, 0, 1, 28]); // EXTENSION_FAILURE
    assert_eq!(reason(&r[1]), Some("tainted"));
    assert_eq!(reason(&r[2]), Some("tainted")); // NOT forbidden_type
    assert!(rig.fake().seen().is_empty());
}

#[test]
fn taint_is_judged_before_classify_and_before_the_grammars() {
    use proxenos_ssh_agent_broker::generators::encode_session_bind;
    let server = TestKey::generate(KeyAlgorithm::Ed25519);
    let sid = vec![0x11; 32];
    let fwd = encode_session_bind(&server.public_blob(), &sid, &server.sign(&sid), 1).bytes;
    let taint = encode_frame(kind::EXTENSION, &fwd).unwrap();
    use proxenos_ssh_agent_broker::wire::Writer;
    // tainted + forbidden byte 17 → tainted, not forbidden_type.
    let mut s = taint.clone();
    s.extend(encode_frame(17, &[0u8; 4]).unwrap());
    let mut rig = covered_rig(vec![]);
    assert_eq!(reason(&rig.drive(&s)[1]), Some("tainted"));
    // tainted + unknown byte 200 → tainted, not unknown_type.
    let mut s = taint.clone();
    s.extend(encode_frame(200, &[]).unwrap());
    let mut rig = covered_rig(vec![]);
    assert_eq!(reason(&rig.drive(&s)[1]), Some("tainted"));
    // tainted + an unsupported extension name → tainted, not unsupported_extension.
    let mut w = Writer::new();
    w.put_string(b"no-such@example.com");
    let mut s = taint.clone();
    s.extend(encode_frame(kind::EXTENSION, &w.into_bytes()).unwrap());
    let mut rig = covered_rig(vec![]);
    assert_eq!(reason(&rig.drive(&s)[1]), Some("tainted"));
    // tainted + a malformed SIGN → tainted, not malformed.
    let mut s = taint;
    s.extend(encode_frame(kind::SIGN_REQUEST, &[0, 0, 0, 1]).unwrap());
    let mut rig = covered_rig(vec![]);
    assert_eq!(reason(&rig.drive(&s)[1]), Some("tainted"));
}

#[test]
fn a_malformed_sign_names_the_tbs_detail_and_carries_the_key_once_it_is_known() {
    let key = user_key();
    // A split failure — not even three fields: key_fp None.
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&encode_frame(kind::SIGN_REQUEST, &[0, 0, 0, 1]).unwrap());
    assert_eq!(reason(&r[0]), Some("malformed"));
    assert_eq!(detail(&r[0]), Some("wire"));
    assert_eq!(r[0].key_fp, None);
    // A parse_tbs failure — the key is known, so the row carries it; context None.
    let data = vec![0u8; 3]; // not a userauth or sshsig blob
    let bad = encode_frame(
        kind::SIGN_REQUEST,
        &encode_sign_request(&key, &data, 0).bytes,
    )
    .unwrap();
    let mut rig = covered_rig(vec![]);
    let r = rig.drive(&bad);
    assert_eq!(reason(&r[0]), Some("malformed"));
    assert_eq!(r[0].key_fp, Some(Fingerprint::of_blob(&key)));
    assert!(r[0].context.is_none());
}

#[test]
fn an_uncovered_key_is_refused_before_any_verdict_and_the_fake_saw_nothing() {
    // Enforcing, key not in the covered set: key_not_covered, ZERO fake calls.
    let key = user_key();
    let mut rig = Rig::new(FakeUpstream::new(vec![]), vec![]); // covers nothing
    let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
    assert_eq!(reason(&r[0]), Some("key_not_covered"));
    assert_eq!(r[0].key_fp, Some(Fingerprint::of_blob(&key)));
    assert!(r[0].context.is_some());
    assert!(!r[0].context.as_ref().unwrap().key_covered);
    assert!(rig.fake().seen().is_empty());
}

#[test]
fn advisory_offers_an_uncovered_key_to_the_verdict_and_records_it_uncovered() {
    // The fake HOLDS the user key so the allowed sign relays; coverage is
    // empty, posture advisory: the effect is still reached.
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let mut rig = Rig::new(FakeUpstream::new(vec![user]), vec![]).advisory();
    let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
    assert_eq!(r[0].outcome, Outcome::Served);
    assert!(!r[0].context.as_ref().unwrap().key_covered);
    assert_eq!(rig.fake().seen(), &[kind::SIGN_REQUEST]);
}

#[test]
fn every_grant_deny_relays_its_string_and_the_fake_is_never_touched() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    for r in [
        DenyReason::SubjectUserUnknown,
        DenyReason::NoGrantSet,
        DenyReason::GrantSetStale,
        DenyReason::NoMatchingGrant,
        DenyReason::GrantExpired,
        DenyReason::PeerNotMember,
        DenyReason::SubjectSeatNotMember,
        DenyReason::ClassWindowExceeded,
        DenyReason::BudgetExhausted,
        DenyReason::LedgerUnavailable,
        DenyReason::PromptUnavailable,
        DenyReason::GrantSetScopeMismatch,
        DenyReason::TargetServiceUnverified,
        DenyReason::NoCapabilityKey,
        DenyReason::ApprovalTimeout,
        DenyReason::ApprovalDeclined,
        DenyReason::ApprovalFailed,
        DenyReason::ApprovalWithdrawn,
    ] {
        let mut rig = Rig::new(FakeUpstream::new(vec![user.clone()]), covered.clone())
            .with_script([ScriptedVerdict::Deny(r)]);
        let records = rig.drive(&sign_frame(&key, &[0x11; 32]));
        assert_eq!(reason(&records[0]), Some(r.as_str()));
        assert!(records[0].context.is_some());
        assert!(
            rig.fake().seen().is_empty(),
            "deny reached the fake for {}",
            r.as_str()
        );
    }
}

#[test]
fn an_allowed_sign_forwards_verbatim_and_relays_the_upstream_response() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    let frame = sign_frame(&key, &[0x11; 32]);
    let mut rig = Rig::new(FakeUpstream::new(vec![user]), covered);
    let r = rig.drive(&frame);
    assert_eq!(r[0].outcome, Outcome::Served);
    // The fake saw the request byte-identical to the client's frame.
    assert_eq!(rig.fake().seen(), &[kind::SIGN_REQUEST]);
    // The reply is a SIGN_RESPONSE (14).
    assert_eq!(rig.sent[0][4], 14);
}

#[test]
fn upstream_faults_map_to_their_reasons() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    let cases: [(Fault, &str, Option<&str>); 5] = [
        (Fault::Unavailable, "upstream_unavailable", None),
        (Fault::Reply(5), "upstream_failed", Some("upstream_refused")),
        (
            Fault::Reply(28),
            "upstream_failed",
            Some("upstream_refused"),
        ),
        (
            Fault::Reply(12),
            "upstream_failed",
            Some("not_sign_response"),
        ),
        (
            Fault::Garbage(vec![0xff, 0xff]),
            "upstream_failed",
            Some("reply_not_framed"),
        ),
    ];
    for (fault, want_reason, want_detail) in cases {
        let fake = FakeUpstream::with_fault(vec![user.clone()], fault);
        let mut rig = Rig::new(fake, covered.clone());
        let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
        assert_eq!(reason(&r[0]), Some(want_reason));
        assert_eq!(detail(&r[0]), want_detail);
    }
}

/// One upstream `IDENTITIES_ANSWER` frame listing `keys`.
fn identities_frame(keys: &[TestKey]) -> proxenos_ssh_agent_broker::framing::Frame {
    let mut dec = proxenos_ssh_agent_broker::framing::FrameDecoder::new();
    dec.push(&FakeUpstream::new(keys.to_vec()).identities_blob())
        .unwrap();
    dec.next_frame().unwrap().expect("one frame")
}

#[test]
fn answer_filters_with_the_coverage_passed_at_answer_not_at_next() {
    use proxenos_ssh_agent_broker::identities::{Coverage, parse_identities_answer};
    // The effect is yielded under an ADVISORY coverage naming A; the upstream
    // lists A and B; the answer is filtered under an ENFORCING coverage
    // naming B. Only a filter that reads both the keys and the posture at
    // answer() lists B alone, withholds A, and records enforcing — a capture
    // of either at next() lists A, or lists both.
    let a = TestKey::generate(KeyAlgorithm::Ed25519);
    let b = TestKey::generate(KeyAlgorithm::EcdsaP256);
    let (blob_a, blob_b) = (a.public_blob(), b.public_blob());
    let (fp_a, fp_b) = (Fingerprint::of_blob(&blob_a), Fingerprint::of_blob(&blob_b));
    let at_next = Coverage {
        keys: std::slice::from_ref(&fp_a),
        advisory: true,
        approval: None,
    };
    let at_answer = Coverage {
        keys: std::slice::from_ref(&fp_b),
        advisory: false,
        approval: None,
    };
    let mut conn = Connection::new();
    conn.push(&request_identities()).unwrap();
    let (frame, record) = match conn.next(&at_next).unwrap().expect("the effect") {
        Step::Identities(p) => p.answer(&identities_frame(&[a, b]), &at_answer),
        other => panic!("{other:?}"),
    };
    let listed = parse_identities_answer(&frame[5..]).expect("the filtered answer");
    let listed: Vec<&[u8]> = listed.iter().map(|i| i.blob).collect();
    assert_eq!(listed, [blob_b.as_slice()]);
    let counts = record.identities.expect("identities record");
    assert_eq!(
        (counts.listed, counts.withheld, counts.would_withhold),
        (1, 1, 0)
    );
    assert!(!record.advisory, "the posture handed to answer()");
}

#[test]
fn every_identities_answer_failure_records_the_posture_passed_at_answer() {
    use proxenos_ssh_agent_broker::framing::FrameDecoder;
    use proxenos_ssh_agent_broker::identities::Coverage;
    use proxenos_ssh_agent_broker::message::{failure, reply};
    use proxenos_ssh_agent_broker::wire::Writer;

    let key = TestKey::from_seed(KeyAlgorithm::EcdsaP256, [0x38; 32]).public_blob();
    let fp = Fingerprint::of_blob(&key);
    let mut large = Writer::new();
    large.put_u32(2048);
    for _ in 0..2048 {
        large.put_string(&key);
        large.put_string(b"");
    }
    let cases = [
        (failure(), "not_identities_answer"),
        (
            encode_frame(reply::IDENTITIES_ANSWER, &[]).unwrap(),
            "identities_malformed",
        ),
        (
            encode_frame(reply::IDENTITIES_ANSWER, &2049u32.to_be_bytes()).unwrap(),
            "too_many_identities",
        ),
        (
            encode_frame(reply::IDENTITIES_ANSWER, &large.into_bytes()).unwrap(),
            "answer_over_ceiling",
        ),
    ];
    for advisory_at_answer in [false, true] {
        let at_next = Coverage {
            keys: std::slice::from_ref(&fp),
            advisory: !advisory_at_answer,
            approval: None,
        };
        let at_answer = Coverage {
            keys: std::slice::from_ref(&fp),
            advisory: advisory_at_answer,
            approval: None,
        };
        for (bytes, detail) in &cases {
            let mut dec = FrameDecoder::new();
            dec.push(bytes).unwrap();
            let upstream = dec.next_frame().unwrap().unwrap();
            let mut conn = Connection::new();
            conn.push(&request_identities()).unwrap();
            let (reply, record) = match conn.next(&at_next).unwrap().unwrap() {
                Step::Identities(p) => p.answer(&upstream, &at_answer),
                other => panic!("{other:?}"),
            };
            assert_eq!(reply, failure());
            assert_eq!(
                record.outcome,
                Outcome::Refused {
                    reason: "upstream_failed",
                    detail: Some(detail)
                }
            );
            assert_eq!(
                record.advisory, advisory_at_answer,
                "{detail}: posture changed during the await"
            );
            assert!(conn.next(&at_answer).unwrap().is_none());
            conn.finish().unwrap();
        }
    }
}

#[test]
fn the_session_id_cap_also_refuses_unbound_and_hostbound_only_requests() {
    use proxenos_ssh_agent_broker::identities::Coverage;
    use proxenos_ssh_agent_broker::message::failure;
    use proxenos_ssh_agent_broker::wire::Writer;

    let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [0x32; 32]).public_blob();
    let server = TestKey::from_seed(KeyAlgorithm::Ed25519, [0x33; 32]).public_blob();
    let fp = Fingerprint::of_blob(&key);
    let coverage = Coverage {
        keys: std::slice::from_ref(&fp),
        advisory: false,
        approval: None,
    };
    for hostbound in [false, true] {
        for len in [128, 129] {
            // Write the raw grammar: UserauthSpec intentionally clamps SIDs.
            let mut data = Writer::new();
            data.put_string(&vec![0x11; len]);
            data.put_u8(50);
            data.put_string(b"git");
            data.put_string(b"ssh-connection");
            data.put_string(if hostbound {
                b"publickey-hostbound-v00@openssh.com"
            } else {
                b"publickey"
            });
            data.put_u8(1);
            data.put_string(b"ssh-ed25519");
            data.put_string(&key);
            if hostbound {
                data.put_string(&server);
            }
            let bytes = encode_frame(
                kind::SIGN_REQUEST,
                &encode_sign_request(&key, &data.into_bytes(), 0).bytes,
            )
            .unwrap();
            let mut conn = Connection::new(); // no session-bind in either case
            conn.push(&bytes).unwrap();
            match conn.next(&coverage).unwrap().unwrap() {
                Step::Sign(p) if len == 128 => {
                    let ctx = p.context();
                    assert_eq!(
                        ctx.dest_hostkey_fp,
                        hostbound.then(|| Fingerprint::of_blob(&server))
                    );
                    assert_eq!(
                        ctx.bound_by,
                        Some(if hostbound {
                            BoundBy::Hostbound
                        } else {
                            BoundBy::None
                        })
                    );
                    p.deny(DenyReason::NoMatchingGrant);
                }
                Step::Reply { frame, record } if len == 129 => {
                    assert_eq!(frame, failure());
                    assert_eq!(
                        record.outcome,
                        Outcome::Refused {
                            reason: "malformed",
                            detail: Some("session_id_too_long")
                        }
                    );
                    assert_eq!(record.key_fp, Some(fp.clone()));
                }
                other => panic!("SID {len}, hostbound={hostbound}: {other:?}"),
            }
            conn.finish().unwrap();
        }
    }
}

/// And gortyn/6.4c (P6-2): what the pending sign REPORTS as its request —
/// the key blob, the data and the flags an approval signs over — is the
/// frame it then forwards, RSA's flags 2 and 4 included. Splice: the
/// accessor re-deriving the flags (or the data) turns this red.
#[test]
fn an_allowed_sign_forwards_the_clients_frame_byte_identically() {
    use proxenos_ssh_agent_broker::generators::UserKeyBlob;
    use proxenos_ssh_agent_broker::identities::Coverage;
    // One non-RSA row and two RSA rows, so the trailing flags word is
    // nonzero in the bytes compared: the forwarded frame IS the client's.
    let rsa = UserKeyBlob {
        rsa: true,
        body: vec![9u8; 40],
    }
    .encode();
    let ed = user_key();
    for (key, pkalg, flags) in [
        (&ed, "ssh-ed25519", 0u32),
        (&rsa, "rsa-sha2-256", 2),
        (&rsa, "rsa-sha2-512", 4),
    ] {
        let data = UserauthSpec {
            session_id: vec![0x11; 32],
            user: "git".to_owned(),
            hostbound: false,
        }
        .encode(key, pkalg, &[])
        .bytes;
        let frame = encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(key, &data, flags).bytes,
        )
        .unwrap();
        let covered = vec![Fingerprint::of_blob(key)];
        let cov = Coverage {
            keys: &covered,
            advisory: false,
            approval: None,
        };
        let mut conn = Connection::new();
        conn.push(&frame).unwrap();
        let forward = match conn.next(&cov).unwrap().expect("the effect") {
            Step::Sign(p) => {
                let request = p.request();
                assert_eq!(
                    (request.key_blob, request.data, request.flags),
                    (key.as_slice(), data.as_slice(), flags),
                    "{pkalg} / {flags}: the request as the approval sees it"
                );
                let reframed = encode_frame(
                    kind::SIGN_REQUEST,
                    &encode_sign_request(request.key_blob, request.data, request.flags).bytes,
                )
                .unwrap();
                let forward = p.allow();
                assert_eq!(
                    *forward.upstream_frame, reframed,
                    "{pkalg} / {flags}: the approved request is the forwarded frame"
                );
                forward
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(*forward.upstream_frame, frame, "{pkalg} / {flags}");
        drop(forward.unavailable());
    }
}

#[test]
fn every_upstream_exit_row_carries_the_fingerprint_and_context() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let fp = Fingerprint::of_blob(&key);
    let covered = vec![fp.clone()];
    let cases: [(Fault, Option<&str>); 4] = [
        (Fault::Healthy, None),                             // Forward::relay
        (Fault::Unavailable, Some("upstream_unavailable")), // Forward::unavailable
        (Fault::Reply(5), Some("upstream_failed")),         // RelayPending::failed (refused)
        (Fault::Reply(12), Some("upstream_failed")), // RelayPending::failed (not a sign response)
    ];
    for (fault, want) in cases {
        let fake = FakeUpstream::with_fault(vec![user.clone()], fault.clone());
        let mut rig = Rig::new(fake, covered.clone());
        let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
        assert_eq!(reason(&r[0]), want, "{fault:?}");
        assert_eq!(r[0].key_fp, Some(fp.clone()), "{fault:?}: key_fp");
        let ctx = r[0]
            .context
            .as_ref()
            .expect("context on every upstream exit");
        assert!(ctx.key_covered, "{fault:?}");
        assert_eq!(ctx.key_fp, fp, "{fault:?}");
    }
}

#[test]
fn identities_upstream_faults_map_to_their_reasons() {
    use proxenos_ssh_agent_broker::message::failure;
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let covered = vec![Fingerprint::of_blob(&user.public_blob())];
    let cases: [(Fault, &str, Option<&str>); 6] = [
        (Fault::Unavailable, "upstream_unavailable", None),
        (
            Fault::Reply(5),
            "upstream_failed",
            Some("not_identities_answer"),
        ),
        (
            Fault::Reply(14),
            "upstream_failed",
            Some("not_identities_answer"),
        ),
        (
            Fault::Reply(28),
            "upstream_failed",
            Some("not_identities_answer"),
        ),
        (
            Fault::Garbage(vec![0xff, 0xff]),
            "upstream_failed",
            Some("reply_not_framed"),
        ),
        (
            Fault::Garbage(vec![0, 0, 0, 3, 12, 0, 0]),
            "upstream_failed",
            Some("identities_malformed"),
        ),
    ];
    for (fault, want_reason, want_detail) in cases {
        let fake = FakeUpstream::with_fault(vec![user.clone()], fault.clone());
        let mut rig = Rig::new(fake, covered.clone());
        let r = rig.drive(&request_identities());
        assert_eq!(reason(&r[0]), Some(want_reason), "{fault:?}");
        assert_eq!(detail(&r[0]), want_detail, "{fault:?}");
        assert_eq!(rig.sent[0], failure(), "{fault:?}");
        assert!(r[0].identities.is_none(), "{fault:?}");
        assert_eq!(rig.fake().seen(), &[kind::REQUEST_IDENTITIES], "{fault:?}");
    }
}

#[test]
fn a_locked_upstream_answers_empty_identities_and_refuses_a_signature() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    // Identities: 12 || 0.
    let fake = FakeUpstream::with_fault(vec![user.clone()], Fault::Locked);
    let mut rig = Rig::new(fake, covered.clone());
    let r = rig.drive(&request_identities());
    assert_eq!(r[0].outcome, Outcome::Served);
    assert_eq!(r[0].identities.unwrap().listed, 0);
    assert_eq!(rig.sent[0], [0, 0, 0, 5, 12, 0, 0, 0, 0]);
    // Signature: upstream refused.
    let fake = FakeUpstream::with_fault(vec![user], Fault::Locked);
    let mut rig = Rig::new(fake, covered);
    let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
    assert_eq!(reason(&r[0]), Some("upstream_failed"));
    assert_eq!(detail(&r[0]), Some("upstream_refused"));
}

#[test]
fn a_sign_for_a_key_the_fake_lacks_is_an_upstream_refusal() {
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    // The fake holds a DIFFERENT key, so it answers 5.
    let other = TestKey::generate(KeyAlgorithm::EcdsaP256);
    let mut rig = Rig::new(FakeUpstream::new(vec![other]), covered);
    let r = rig.drive(&sign_frame(&key, &[0x11; 32]));
    assert_eq!(reason(&r[0]), Some("upstream_failed"));
    assert_eq!(detail(&r[0]), Some("upstream_refused"));
}

#[test]
fn a_destination_disagreement_carries_the_parsed_context() {
    use proxenos_ssh_agent_broker::generators::encode_session_bind;
    // Bind to server A, then sign hostbound to server B on A's session: the
    // hostbound key disagrees with the bound key.
    let a = TestKey::generate(KeyAlgorithm::Ed25519);
    let b = TestKey::generate(KeyAlgorithm::Ed25519);
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let sid = vec![0x22; 32];
    let bind = encode_session_bind(&a.public_blob(), &sid, &a.sign(&sid), 0).bytes;
    let data = UserauthSpec {
        session_id: sid.clone(),
        user: "git".to_owned(),
        hostbound: true,
    }
    .encode(&key, "ssh-ed25519", &b.public_blob())
    .bytes;
    let mut stream = encode_frame(kind::EXTENSION, &bind).unwrap();
    stream.extend(
        encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(&key, &data, 0).bytes,
        )
        .unwrap(),
    );
    let mut rig = Rig::new(
        FakeUpstream::new(vec![user]),
        vec![Fingerprint::of_blob(&key)],
    );
    let r = rig.drive(&stream);
    // r[0] the bind (served), r[1] the sign (destination_disagreement).
    assert_eq!(reason(&r[1]), Some("destination_disagreement"));
    let ctx = r[1]
        .context
        .as_ref()
        .expect("context on a destination refusal");
    assert_eq!(
        ctx.hostbound_fp,
        Some(Fingerprint::of_blob(&b.public_blob()))
    );
    assert_eq!(ctx.dest_hostkey_fp, None);
    assert!(rig.fake().seen().is_empty());
}

/// A verified bind to `a` followed by a hostbound sign to `b` on `a`'s
/// session — the destination-disagreement stream, for `key`.
fn disagreement_stream(a: &TestKey, b: &TestKey, key: &[u8]) -> Vec<u8> {
    use proxenos_ssh_agent_broker::generators::encode_session_bind;
    let sid = vec![0x22; 32];
    let bind = encode_session_bind(&a.public_blob(), &sid, &a.sign(&sid), 0).bytes;
    let data = UserauthSpec {
        session_id: sid,
        user: "git".to_owned(),
        hostbound: true,
    }
    .encode(key, "ssh-ed25519", &b.public_blob())
    .bytes;
    let mut stream = encode_frame(kind::EXTENSION, &bind).unwrap();
    stream.extend(
        encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(key, &data, 0).bytes,
        )
        .unwrap(),
    );
    stream
}

#[test]
fn a_destination_refusal_records_whether_a_grant_covered_the_key() {
    // The coverage bit is read before step 3, so a destination refusal's row
    // never says "covered" of a key no grant names — and says so of one that
    // is.
    let a = TestKey::generate(KeyAlgorithm::Ed25519);
    let b = TestKey::generate(KeyAlgorithm::Ed25519);
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let stream = disagreement_stream(&a, &b, &key);
    for (covered, want) in [(vec![], false), (vec![Fingerprint::of_blob(&key)], true)] {
        let mut rig = Rig::new(FakeUpstream::new(vec![user.clone()]), covered);
        let r = rig.drive(&stream);
        assert_eq!(reason(&r[1]), Some("destination_disagreement"));
        let ctx = r[1]
            .context
            .as_ref()
            .expect("context on a destination refusal");
        assert_eq!(ctx.key_covered, want, "covered = {want}");
        assert!(rig.fake().seen().is_empty());
    }
}

#[test]
fn every_record_on_a_connection_carries_its_posture() {
    use proxenos_ssh_agent_broker::generators::encode_session_bind;
    use proxenos_ssh_agent_broker::wire::Writer;
    // One stream, every kind of row: a served bind, a query, an identities
    // answer, a sign the script denies, a malformed sign, an unknown type, a
    // forbidden type, and (last) a forwarding bind then a tainted request.
    let server = TestKey::generate(KeyAlgorithm::Ed25519);
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let sid = vec![0x11; 32];
    let mut stream = encode_frame(
        kind::EXTENSION,
        &encode_session_bind(&server.public_blob(), &sid, &server.sign(&sid), 0).bytes,
    )
    .unwrap();
    let mut q = Writer::new();
    q.put_string(b"query");
    stream.extend(encode_frame(kind::EXTENSION, &q.into_bytes()).unwrap());
    stream.extend(request_identities());
    stream.extend(sign_frame(&key, &sid));
    stream.extend(encode_frame(kind::SIGN_REQUEST, &[0, 0, 0, 1]).unwrap());
    stream.extend(encode_frame(200, &[]).unwrap());
    stream.extend(encode_frame(kind::ADD_IDENTITY, &[0u8; 4]).unwrap());
    let fwd = encode_session_bind(&server.public_blob(), &sid, &server.sign(&sid), 1).bytes;
    stream.extend(encode_frame(kind::EXTENSION, &fwd).unwrap());
    stream.extend(request_identities());
    for advisory in [false, true] {
        let mut rig = Rig::new(
            FakeUpstream::new(vec![user.clone()]),
            vec![Fingerprint::of_blob(&key)],
        )
        .with_script([ScriptedVerdict::Deny(DenyReason::NoMatchingGrant)]);
        if advisory {
            rig = rig.advisory();
        }
        let r = rig.drive(&stream);
        assert_eq!(r.len(), 9);
        let reasons: Vec<_> = r.iter().map(reason).collect();
        assert_eq!(
            reasons,
            [
                None,
                None,
                None,
                Some("no_matching_grant"),
                Some("malformed"),
                Some("unknown_type"),
                Some("forbidden_type"),
                Some("bind_forwarding"),
                Some("tainted"),
            ]
        );
        for rec in &r {
            assert_eq!(
                rec.advisory, advisory,
                "posture {advisory} on request {} ({:?})",
                rec.request, rec.outcome
            );
        }
    }
}

#[test]
fn an_abandoned_effect_poisons_the_connection_and_a_resolved_one_does_not() {
    use proxenos_ssh_agent_broker::framing::FrameError;
    use proxenos_ssh_agent_broker::identities::Coverage;
    use proxenos_ssh_agent_broker::wire::Writer;
    let user = TestKey::generate(KeyAlgorithm::Ed25519);
    let key = user.public_blob();
    let covered = vec![Fingerprint::of_blob(&key)];
    let cov = Coverage {
        keys: &covered,
        advisory: false,
        approval: None,
    };
    let mut q = Writer::new();
    q.put_string(b"query");
    let query = encode_frame(kind::EXTENSION, &q.into_bytes()).unwrap();
    let sign = sign_frame(&key, &[0x11; 32]);
    // Each pending, dropped: the next call and the close both refuse.
    let mut sign_then_query = sign.clone();
    sign_then_query.extend(&query);
    let mut ident_then_query = request_identities();
    ident_then_query.extend(&query);
    type DropStep = for<'a> fn(Step<'a>);
    type ResolveStep = for<'a> fn(Step<'a>) -> Record;
    let abandon: [(&str, &[u8], DropStep); 3] = [
        ("a SignPending", &sign_then_query, |s| match s {
            Step::Sign(p) => drop(p),
            other => panic!("{other:?}"),
        }),
        ("a Forward", &sign_then_query, |s| match s {
            Step::Sign(p) => drop(p.allow()),
            other => panic!("{other:?}"),
        }),
        ("an IdentitiesPending", &ident_then_query, |s| match s {
            Step::Identities(p) => drop(p),
            other => panic!("{other:?}"),
        }),
    ];
    for (what, stream, drop_it) in abandon {
        let mut conn = Connection::new();
        conn.push(stream).unwrap();
        drop_it(conn.next(&cov).unwrap().expect("the effect"));
        assert_eq!(
            conn.next(&cov).map(|s| s.is_some()),
            Err(FrameError::EffectAbandoned),
            "{what} dropped"
        );
        assert_eq!(
            conn.finish(),
            Err(FrameError::EffectAbandoned),
            "{what} dropped"
        );
    }
    // Resolved — by deny, by an unavailable upstream after allow, by an
    // unavailable upstream for identities — the pipelined query is served.
    let resolve: [(&str, &[u8], ResolveStep); 3] = [
        ("deny", &sign_then_query, |s| match s {
            Step::Sign(p) => p.deny(DenyReason::NoMatchingGrant).1,
            other => panic!("{other:?}"),
        }),
        ("allow then unavailable", &sign_then_query, |s| match s {
            Step::Sign(p) => p.allow().unavailable().1,
            other => panic!("{other:?}"),
        }),
        ("identities unavailable", &ident_then_query, |s| match s {
            Step::Identities(p) => p.unavailable().1,
            other => panic!("{other:?}"),
        }),
    ];
    for (what, stream, resolve_it) in resolve {
        let mut conn = Connection::new();
        conn.push(stream).unwrap();
        let record = resolve_it(conn.next(&cov).unwrap().expect("the effect"));
        assert!(reason(&record).is_some(), "{what}");
        match conn.next(&cov).unwrap().expect("the query") {
            Step::Reply { record, .. } => assert_eq!(record.outcome, Outcome::Served, "{what}"),
            other => panic!("{what}: {other:?}"),
        }
        assert_eq!(conn.finish(), Ok(()), "{what}");
    }
}

// A trivially-true use of UpstreamFailure so the import is exercised in a row
// (the vocabulary test already pins its strings).
#[test]
fn upstream_failure_details_are_snake_case() {
    for f in [
        UpstreamFailure::NotIdentitiesAnswer,
        UpstreamFailure::NotSignResponse,
        UpstreamFailure::UpstreamRefused,
        UpstreamFailure::ReplyNotFramed,
    ] {
        assert!(DETAILS.contains(&f.as_str()));
    }
}

#[test]
fn debug_of_a_connection_and_its_steps_never_prints_the_buffer() {
    // A legal request pipelined with a partial ADD_IDENTITY: the private-key
    // bytes stay live in the decoder's buffer while the identities effect is
    // outstanding. Debug on the step, the pending and the connection names
    // lengths, never those bytes — a derived Debug would print them as
    // decimals, so the assertion is on that rendering, not on the text.
    const MARKER_DEC: &str = "80, 82, 73, 86, 65, 84, 69";
    let mut wire = request_identities();
    let add = encode_frame(kind::ADD_IDENTITY, b"PRIVATE-KEY-BYTES").unwrap();
    wire.extend_from_slice(&add[..add.len() - 2]);
    let mut conn = Connection::new();
    conn.push(&wire).unwrap();
    let coverage = proxenos_ssh_agent_broker::identities::Coverage {
        keys: &[],
        advisory: false,
        approval: None,
    };
    // (A block: the step's borrow — and its conditional drop, since a pending
    // has a destructor — ends here, before the connection is formatted.)
    {
        let step = conn.next(&coverage).unwrap().expect("the identities step");
        let shown = format!("{step:?}");
        assert!(shown.starts_with("Identities("), "{shown}");
        assert!(!shown.contains(MARKER_DEC), "{shown}");
        assert!(!shown.contains("PRIVATE"), "{shown}");
        assert!(shown.contains("buffered: 20"), "{shown}"); // the partial frame's 20 bytes
        match step {
            Step::Identities(pending) => {
                assert!(!format!("{pending:?}").contains(MARKER_DEC));
                drop(pending.unavailable());
            }
            other => panic!("{other:?}"),
        }
    }
    let shown = format!("{conn:?}");
    assert!(!shown.contains(MARKER_DEC), "{shown}");
    assert!(
        shown.contains("FrameDecoder { buffered: 20, consumed: 5, fatal: None }"),
        "{shown}"
    );
}

#[test]
fn finish_reports_a_truncated_partial_frame_and_a_clean_close() {
    // A clean close after a whole frame is Ok; a partial frame is Truncated.
    let mut conn = Connection::new();
    // Announce a 5-byte frame, deliver only 3.
    conn.push(&[0, 0, 0, 5, 11]).unwrap();
    assert_eq!(
        conn.finish(),
        Err(proxenos_ssh_agent_broker::framing::FrameError::Truncated { have: 5, need: 9 })
    );
    // A fresh connection with nothing buffered closes cleanly.
    let mut clean = Connection::new();
    assert_eq!(clean.finish(), Ok(()));
    // A whole frame not yet drained is also a clean close.
    let mut whole = Connection::new();
    whole
        .push(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
        .unwrap();
    assert_eq!(whole.finish(), Ok(()));
}

#[test]
fn the_detail_as_str_methods_return_their_exact_strings() {
    // ExtensionRefusal.
    assert_eq!(
        ExtensionRefusal::Malformed(WireError::TrailingBytes(1)).as_str(),
        "extension_malformed"
    );
    assert_eq!(
        ExtensionRefusal::UnsupportedName { name_len: 3 }.as_str(),
        "unsupported_name"
    );
    // IdentitiesError.
    assert_eq!(
        IdentitiesError::Wire(WireError::TrailingBytes(1)).as_str(),
        "identities_malformed"
    );
    assert_eq!(
        IdentitiesError::TooManyIdentities { n: 3000 }.as_str(),
        "too_many_identities"
    );
    assert_eq!(
        IdentitiesError::AnswerOverCeiling.as_str(),
        "answer_over_ceiling"
    );
    // UpstreamFailure (including the delegated IdentitiesError arm).
    assert_eq!(
        UpstreamFailure::NotIdentitiesAnswer.as_str(),
        "not_identities_answer"
    );
    assert_eq!(
        UpstreamFailure::NotSignResponse.as_str(),
        "not_sign_response"
    );
    assert_eq!(
        UpstreamFailure::UpstreamRefused.as_str(),
        "upstream_refused"
    );
    assert_eq!(UpstreamFailure::ReplyNotFramed.as_str(), "reply_not_framed");
    assert_eq!(
        UpstreamFailure::Identities(IdentitiesError::AnswerOverCeiling).as_str(),
        "answer_over_ceiling"
    );
    // Every one of these is in the DETAILS vocabulary.
    for d in [
        "extension_malformed",
        "unsupported_name",
        "identities_malformed",
        "too_many_identities",
        "answer_over_ceiling",
        "not_identities_answer",
        "not_sign_response",
        "upstream_refused",
        "reply_not_framed",
    ] {
        assert!(DETAILS.contains(&d), "{d}");
    }
}

#[test]
fn debug_of_an_allowed_forward_redacts_the_session_bytes() {
    let marker = b"PRIVATE-SESSION-MARKER";
    let key = user_key();
    let wire = sign_frame(&key, marker);
    let keys = [Fingerprint::of_blob(&key)];
    let coverage = proxenos_ssh_agent_broker::identities::Coverage {
        keys: &keys,
        advisory: false,
        approval: None,
    };
    let mut conn = Connection::new();
    conn.push(&wire).unwrap();
    let Step::Sign(pending) = conn.next(&coverage).unwrap().unwrap() else {
        panic!("the covered request must reach the verdict");
    };
    super::assert_debug_redacts(&pending, marker);
    let forward = pending.allow();
    assert_eq!(forward.upstream_frame.as_slice(), wire);
    super::assert_debug_redacts(&forward, marker);
    drop(forward.unavailable());
    assert!(conn.finish().is_ok());
}
