// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

/// The subscribe-bind proof-of-possession (byzantion/10.4, PRD item H5(b)):
/// the signed challenge proving that whoever binds an App Store transaction to
/// a mesh root actually **holds that root's private key**.
///
/// The entitlement service is handed a `root_pub_sec1` by an untrusted client,
/// and mesh root public keys are semi-public — they ride the QR ceremony and
/// this app renders their fingerprint. Without this proof anyone who learned a
/// mesh's root key could bind their own free trial to that mesh, or rebind a
/// paying mesh's transaction away from it. So the service issues a nonce and
/// requires a root signature over it before any row is written.
///
/// The signed message is
/// `LABEL || nonce || SHA-256(jws) || rootPubSec1`, matching
/// `proxenos-mesh-cert`'s `subscribe_bind_signing_bytes` byte for byte. That
/// parity is not assumed: `SubscribeBindTests` rebuilds the committed Rust
/// golden vector here and byte-compares, and verifies the committed Rust
/// signature over the bytes THIS file assembled.
///
/// **Why this assembly is native Swift rather than an FFI call.** byzantion/1.5
/// ratified that every stamp, guard, and assembly happens in the Rust core
/// through `mesh-cert-ffi` — and that rule is about ARTIFACTS: certificates and
/// snapshots, which are stamped, persisted, and re-verified by others later.
/// This is a challenge-response: no stamp, no guard, nothing persisted, and its
/// only validity window is the server nonce's own lifetime. Routing it through
/// the shim would mean editing and rebuilding the signing XCFramework — exactly
/// the diff this milestone must NOT have, since "the ceremony and signing paths
/// are untouched" is a claim the commit proves by diff. The committed vector is
/// what keeps the two implementations honest instead.
enum SubscribeBind {
    /// The domain-separation label, trailing NUL included — it is part of the
    /// label, not a terminator. Append-only-versioned: a v2 gets a NEW
    /// `…-v2\0` constant rather than an edit here.
    static let domainLabel = Data("proxenos-subscribe-bind-v1\u{0}".utf8)

    /// The exact server-nonce width. Fixed rather than caller-determined so the
    /// signed message parses unambiguously.
    static let nonceLength = 32

    /// The uncompressed SEC1 point width. Checked by LENGTH, not merely
    /// "parses": a 33-byte compressed key is a valid point that hashes to a
    /// DIFFERENT `root_pub_hash`, so accepting one would bind the signature to
    /// a different mesh than the caller means.
    static let rootKeyLength = 65

    enum Failure: Error, LocalizedError {
        case badNonceLength(Int)
        case badRootKey(Int)

        var errorDescription: String? {
            switch self {
            case .badNonceLength(let count):
                return "The entitlement service issued a \(count)-byte nonce; expected 32."
            case .badRootKey(let count):
                return "The mesh root key is \(count) bytes; expected 65 (uncompressed SEC1)."
            }
        }
    }

    /// Build the exact message the mesh root must sign.
    ///
    /// `jws` is hashed as its ASCII bytes exactly as StoreKit produced them —
    /// the compact serialization IS the canonical form, so there is no
    /// re-encoding step that could drift between signer and verifier. The full
    /// representation is kilobytes, which is why the digest rather than the
    /// artifact goes into the signed message; the digest is inside the
    /// signature, so this is a size choice and not a shortcut.
    static func signingBytes(nonce: Data, jws: String, rootPubSec1: Data) throws -> Data {
        guard nonce.count == nonceLength else {
            throw Failure.badNonceLength(nonce.count)
        }
        guard rootPubSec1.count == rootKeyLength else {
            throw Failure.badRootKey(rootPubSec1.count)
        }
        var message = domainLabel
        message.append(nonce)
        message.append(Data(SHA256.hash(data: Data(jws.utf8))))
        message.append(rootPubSec1)
        return message
    }

    /// Sign the challenge with the mesh root.
    ///
    /// `signer` is the app's ordinary `RootSigner` — the Secure Enclave on a
    /// device, a software key in tests. Nothing about custody or the signing
    /// surface changes to produce this: it is the same generic "P-256/ECDSA
    /// over SHA-256, 64-byte `r||s`" primitive the ceremony already uses.
    static func proof(
        nonce: Data, jws: String, signer: RootSigner
    ) throws -> (rootPubSec1: Data, signatureRS64: Data) {
        let rootPub = signer.publicKeyX963
        let message = try signingBytes(nonce: nonce, jws: jws, rootPubSec1: rootPub)
        return (rootPub, try signer.sign(message))
    }
}
