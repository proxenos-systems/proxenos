// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

@testable import ProxenosRoot

/// Software P-256 signer for the simulator suite (no Secure Enclave there)
/// — the Swift twin of the Rust tests' RawRoot pattern: it drives the SAME
/// `se`-custody builder. Custody is self-attested (ADR 0016); a fixture
/// exercising the `se` path with a software key is a conformance artifact,
/// never a trust artifact.
final class SoftwareSigner: RootSigner {
    private let key = P256.Signing.PrivateKey()

    var publicKeyX963: Data { key.publicKey.x963Representation }

    func sign(_ message: Data) throws -> Data {
        try key.signature(for: message).rawRepresentation
    }
}
