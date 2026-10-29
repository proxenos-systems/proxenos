// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The narrow platform-signer abstraction the byzantion/1.5 spec ratified
/// (a Swift protocol now, a Kotlin interface later): the platform
/// contributes EXACTLY a P-256 signature and its public key — every stamp,
/// guard, and assembly happens in the Rust core through the FFI.
///
/// The custody CLAIM is deliberately not a protocol member: it is the
/// choice of FFI entry point (closed structurally at the ABI), made where
/// the signer is chosen. The app's one signer is the Secure Enclave; the
/// test suite's software signer drives the same `se` builder — the Swift
/// twin of the Rust tests' RawRoot pattern.
protocol RootSigner {
    /// The 65-byte uncompressed SEC1 public key (`x963Representation`) —
    /// the byte-exact issuer/authority identity verifiers pin.
    var publicKeyX963: Data { get }

    /// P-256/ECDSA over SHA-256; the 64-byte `r||s` form
    /// (`rawRepresentation`).
    func sign(_ message: Data) throws -> Data
}
// t9/23 splice: one planted byte in a signing file
