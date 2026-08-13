// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Golden vectors for the binding codecs.
//!
//! The binding bytes sit inside a root-signed record, so **the signature
//! freezes the encoding** even though `proxenos-mesh-cert` never interprets it.
//! These files are that encoding's contract: change them and every grant ever
//! signed stops meaning what it meant.
//!
//! They are also the cross-language contract. The signing device encodes a
//! binding from the fields it rendered to a human; the verifier decodes those
//! same bytes. If the two encoders disagree by a byte, the human approved
//! something the fleet did not enforce — so one side's output is pinned here and
//! the other is checked against it.

use prost::Message;
use proxenos_grants::binding::{
    SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_grants::{Binding, GrantClass, GrantsError, decode_binding, encode_binding};

use crate::fixtures::*;

/// The vectored bindings — one per launch profile, deterministic and stable.
fn vector_bindings() -> Vec<(&'static str, Binding)> {
    vec![
        (
            "binding-ssh-admission.bin",
            admission_binding(&[PEER, OTHER]),
        ),
        (
            "binding-ssh-signing.bin",
            signing_binding_userauth(&["git"], &[HOST_FP]),
        ),
        (
            // Deliberately MULTI-SCOPE with one endpoint-pinned aggregator: this
            // is the shape that pins the canonical scope ordering AND the
            // affirmative any_endpoint_host bit. A single any-endpoint scope —
            // what this vector used to be — pinned neither.
            "binding-inference-egress.bin",
            Binding::InferenceEgressV1(proxenos_grants::InferenceEgressBindingV1 {
                // Two scopes SHARING a provider and differing only in the
                // any_endpoint_host bit — the one shape in which that bit is
                // the ordering key's tie-breaker. Without it the bit's role in
                // the canonical order is pinned by nothing and freezes unpinned.
                provider_scopes: vec![
                    provider_scope("anthropic", None, &["claude-x"]),
                    provider_scope("openai_compatible", Some("api.groq.com"), &["gpt-oss"]),
                    provider_scope("openai_compatible", None, &["llama"]),
                ],
                any_request_class: false,
                request_classes: vec!["large".into()],
            }),
        ),
        // The three vectors above leave every affirmative wildcard bit in the
        // signing class, the whole SSHSIG arm, and the requester set at their
        // absent-on-the-wire defaults, which pins nothing about them — the same
        // argument the record plane makes for `human_in_loop` and `use_count`.
        // The two signing vectors below carry them, and carry the destination
        // pair with DIFFERENT values on purpose: `any_destination` and
        // `allow_unbound_destination` are both bare bools, so a second
        // implementation that transposes their field numbers encodes
        // identically whenever the two agree. Only a vector where they differ
        // catches it, and the widening direction (unbound reading as "any") is
        // the one that matters.
        (
            "binding-ssh-signing-wildcards.bin",
            Binding::SshSigningV1(SshSigningBindingV1 {
                allow_self_requester: true,
                requester_device_uuids: vec![],
                key_fingerprints: vec![KEY_FP.into()],
                // Both kinds: the only shape in which the SSHSIG vocabulary
                // value and the namespace set appear at all.
                kinds: sorted(&[SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH]),
                any_user: true,
                users: vec![],
                any_destination: true,
                dest_hostkey_fingerprints: vec![],
                allow_unbound_destination: false,
                sshsig_namespaces: sorted(&["file", "git"]),
            }),
        ),
        (
            "binding-ssh-signing-unbound.bin",
            Binding::SshSigningV1(SshSigningBindingV1 {
                // The requester dimension satisfied by the SET rather than by
                // the self bit — the shape in which requester_device_uuids has
                // any bytes, and in which the self bit's false case is load
                // bearing rather than merely default.
                allow_self_requester: false,
                requester_device_uuids: sorted(&[PEER, OTHER]),
                key_fingerprints: vec![KEY_FP.into()],
                kinds: vec![SIGN_KIND_USERAUTH.into()],
                any_user: false,
                users: vec!["git".into()],
                // Identified destinations AND unbound ones — the inverse of the
                // vector above on both bits.
                any_destination: false,
                dest_hostkey_fingerprints: vec![HOST_FP.into()],
                allow_unbound_destination: true,
                sshsig_namespaces: vec![],
            }),
        ),
        (
            // The egress class's two remaining wildcard bits. The multi-scope
            // vector above pins `any_endpoint_host` in both states but every one
            // of its scopes names models and its request class is explicit, so
            // `any_model` and `any_request_class` freeze unpinned without this.
            "binding-inference-egress-any.bin",
            Binding::InferenceEgressV1(proxenos_grants::InferenceEgressBindingV1 {
                provider_scopes: vec![provider_scope("anthropic", Some("api.anthropic.com"), &[])],
                any_request_class: true,
                request_classes: vec![],
            }),
        ),
    ]
}

#[test]
fn golden_vectors_pin_the_binding_encoding() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    for (name, binding) in vector_bindings() {
        let committed = std::fs::read(dir.join(name))
            .unwrap_or_else(|e| panic!("{name} must be committed: {e}"));

        // 1. The encoder still produces exactly these bytes.
        assert_eq!(
            encode_binding(&binding).expect("vector binding must be legal"),
            committed,
            "{name}: the encoding changed — this breaks every signed grant"
        );

        // 2. The committed bytes still decode, from the FILE rather than the
        //    rebuild, and still mean the same thing.
        let decoded = decode_binding(binding.profile(), &committed)
            .unwrap_or_else(|e| panic!("{name} must decode: {e}"));
        assert_eq!(
            decoded, binding,
            "{name}: the committed bytes changed meaning"
        );

        // 3. They are canonical, which is what the verifier requires of any
        //    binding it will honour.
        assert_eq!(encode_binding(&decoded).expect("round trip"), committed);
    }
}

/// The refusal vectors: hand-frozen mutations of the committed
/// `binding-ssh-admission.bin`, one per strict-decode rule the crate claims.
/// The acceptance vectors above cannot pin those rules: every one of them is,
/// by construction, bytes a permissive second implementation also accepts —
/// an implementation that skips the re-encode comparison or the set-order
/// check passes every mint-produced artifact and fails only on bytes its own
/// encoder would never emit. These files are the committed cross-language
/// evidence for the refusals. The record plane's dual is the
/// unknown-payload-field ACCEPTANCE fixture the A3 cut carries
/// (`proxenos-mesh-cert`); together the two make the two-regime asymmetry —
/// record payloads tolerate unknown fields, bindings refuse them — executable
/// from committed artifacts on both sides.
///
/// Frozen, never regenerated: `regenerate_binding_vectors` cannot produce
/// them (`encode_binding` canonicalizes — pinned by
/// `encode_binding_never_emits_bytes_decode_binding_would_refuse`), so each
/// arm re-derives its file from the committed acceptance bytes and
/// byte-compares first. A deliberate encoding change that regenerates the
/// acceptance vectors therefore fails loudly here, forcing these files to be
/// re-cut consciously instead of drifting.
#[test]
fn binding_refusal_vectors_are_executable() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let read = |name: &str| {
        std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name} must be committed: {e}"))
    };
    let base = read("binding-ssh-admission.bin");

    // 1. Unknown non-default tag: field 1000, wire type 2, 3-byte body — the
    //    exact bytes of the in-code pin (`an_appended_unknown_tag_is_refused`).
    //    prost accepts and silently drops the field, so the re-encode
    //    comparison is the only thing refusing.
    let unknown = read("binding-ssh-admission-unknown-tag.bin");
    let mut expected = base.clone();
    expected.extend_from_slice(&[0xC2, 0x3E, 3, b'x', b'y', b'z']);
    assert_eq!(
        unknown, expected,
        "unknown-tag file must be the acceptance bytes + the field-1000 idiom"
    );
    SshAdmissionBindingV1::decode(unknown.as_slice()).expect("prost accepts — the hazard");
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &unknown).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );

    // 2. Unsorted set: the two dialer entries swapped (OTHER before PEER) —
    //    real canonical UUIDs, so the grammar passes and ONLY the order
    //    refuses. These bytes re-encode to themselves (prost preserves
    //    repeated-field order), so the byte-compare PASSES; the refusal is
    //    `check_set`'s strictly-increasing arm. An implementation that skips
    //    that check would fully ACCEPT this file.
    let unsorted = read("binding-ssh-admission-unsorted-set.bin");
    let expected = SshAdmissionBindingV1 {
        dialer_device_uuids: vec![OTHER.into(), PEER.into()],
        target_services: vec!["ssh".into()],
    }
    .encode_to_vec();
    assert_eq!(
        unsorted, expected,
        "unsorted-set file must be the swapped-order raw encoding"
    );
    let permissive = SshAdmissionBindingV1::decode(unsorted.as_slice()).expect("valid message");
    assert_eq!(
        permissive.encode_to_vec(),
        unsorted,
        "passes the byte-compare — the refusal is the order check, nothing else"
    );
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &unsorted).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );

    // 3. Non-minimal varint: the `"ssh"` length 0x03 (offset 0x4D — the
    //    file's only 0x03 byte) re-spelled [0x83, 0x00]. prost's varint
    //    decoder does not enforce minimality, so the bytes decode to the same
    //    value as the acceptance vector; the minimal re-encoding differs and
    //    the byte-compare refuses. The crate claims this refusal in prose in
    //    three places (this directory's README, `GrantsError`,
    //    `decode_binding`); this file is its first executable evidence.
    let varint = read("binding-ssh-admission-nonminimal-varint.bin");
    let mut expected = base[..0x4D].to_vec();
    expected.extend_from_slice(&[0x83, 0x00]);
    expected.extend_from_slice(&base[0x4E..]);
    assert_eq!(
        varint, expected,
        "nonminimal-varint file must be the acceptance bytes with the length re-spelled"
    );
    let permissive = SshAdmissionBindingV1::decode(varint.as_slice())
        .expect("prost accepts non-minimal varints — the hazard");
    assert_eq!(
        permissive.encode_to_vec(),
        base,
        "decodes to the acceptance value; only the varint spelling differs"
    );
    assert_eq!(
        decode_binding(profile(GrantClass::SshAdmission), &varint).unwrap_err(),
        GrantsError::NonCanonicalBinding
    );
}

#[test]
#[ignore = "regenerates tests/vectors/ — the committed bytes are the contract; run only on a deliberate encoding change"]
fn regenerate_binding_vectors() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    std::fs::create_dir_all(&dir).unwrap();
    // Writes ONLY the acceptance vectors in `vector_bindings()`. The refusal
    // files are frozen — `encode_binding` cannot produce them — and are
    // re-derived executably by `binding_refusal_vectors_are_executable`.
    //
    // DOWNSTREAM COUPLING (A3, 2026-08-13): the six live grant stems in
    // `proxenos-mesh-cert/tests/vectors/` embed three of these acceptance
    // files inside SIGNED records, so regenerating them invalidates those
    // signatures — the mesh-cert freeze gate fails loudly until the grant
    // live stems are consciously re-cut (`regenerate_grant_vectors`).
    for (name, binding) in vector_bindings() {
        std::fs::write(dir.join(name), encode_binding(&binding).expect("legal")).unwrap();
    }
}
