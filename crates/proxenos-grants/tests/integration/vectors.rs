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

use proxenos_grants::{Binding, GrantClass, decode_binding, encode_binding};

use crate::fixtures::*;

/// The vectored bindings — one per launch class, deterministic and stable.
fn vector_bindings() -> Vec<(&'static str, GrantClass, Binding)> {
    vec![
        (
            "binding-ssh-admission.bin",
            GrantClass::SshAdmission,
            admission_binding(&[PEER, OTHER]),
        ),
        (
            "binding-ssh-signing.bin",
            GrantClass::SshSigning,
            signing_binding_userauth(&["git"], &[HOST_FP]),
        ),
        (
            // Deliberately MULTI-SCOPE with one endpoint-pinned aggregator: this
            // is the shape that pins the canonical scope ordering AND the
            // affirmative any_endpoint_host bit. A single any-endpoint scope —
            // what this vector used to be — pinned neither.
            "binding-inference-egress.bin",
            GrantClass::InferenceEgress,
            Binding::InferenceEgress(proxenos_grants::InferenceEgressBinding {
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
    ]
}

#[test]
fn golden_vectors_pin_the_binding_encoding() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    for (name, class, binding) in vector_bindings() {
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
        let decoded =
            decode_binding(class, &committed).unwrap_or_else(|e| panic!("{name} must decode: {e}"));
        assert_eq!(
            decoded, binding,
            "{name}: the committed bytes changed meaning"
        );

        // 3. They are canonical, which is what the verifier requires of any
        //    binding it will honour.
        assert_eq!(encode_binding(&decoded).expect("round trip"), committed);
    }
}

#[test]
#[ignore = "regenerates tests/vectors/ — the committed bytes are the contract; run only on a deliberate encoding change"]
fn regenerate_binding_vectors() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, _, binding) in vector_bindings() {
        std::fs::write(dir.join(name), encode_binding(&binding).expect("legal")).unwrap();
    }
}
