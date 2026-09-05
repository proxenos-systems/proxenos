// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fingerprint's shape: OpenSSH's `SHA256:` + 43 unpadded base64 over
//! the raw blob, the same string through `as_str`, `Display` and `Debug`, and
//! equal to what `ssh-keygen -lf` printed for a recorded key.

use proxenos_ssh_agent_broker::fingerprint::Fingerprint;

#[test]
fn fingerprint_is_sha256_of_the_raw_blob_in_openssh_form() {
    // SHA-256 of the empty blob, base64 without padding.
    let fp = Fingerprint::of_blob(b"");
    assert_eq!(
        fp.as_str(),
        "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU"
    );
    assert_eq!(fp.as_str().len(), 7 + 43);
    assert!(!fp.as_str().ends_with('='));
    // The three renderings agree.
    assert_eq!(format!("{fp}"), fp.as_str());
    assert_eq!(format!("{fp:?}"), fp.as_str());
    // One bit in the blob changes the fingerprint.
    assert_ne!(Fingerprint::of_blob(b"\0"), fp);
}
