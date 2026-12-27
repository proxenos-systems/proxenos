// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation
import LocalAuthentication
import Security

/// The Secure-Enclave mesh root — the project's first DURABLE root: the
/// software `MeshRoot` dies with its process; this key signs future epochs
/// without re-pairing. The private key is SE-resident; what the keychain
/// stores is the SE-encrypted `dataRepresentation` blob.
///
/// The ratified byzantion/1.5 custody mechanics:
/// - `kSecAttrAccessibleWhenUnlockedThisDeviceOnly` — this-device-only,
///   unavailable before unlock.
/// - Access control `.privateKeyUsage + .userPresence` — deliberately NOT
///   `.biometryCurrentSet`: a Face ID re-enroll must not brick the root.
/// - One user-presence evaluation authorizes a whole provision batch via
///   the shared `LAContext` handed to `loadOrCreate`.
/// - Signing is plain ECDSA with hardware-TRNG k: RFC 6979 is the
///   SOFTWARE-signer rule (ADR 0011); the Rust verify path is k-agnostic.
///
/// DISPOSABLE BY DESIGN (the named caveat, carried to the close text):
/// keychain access groups are team-prefixed, so migrating the app off the
/// personal team makes this key unreachable → re-root/re-pair, ADR 0014's
/// first-class outcome.
final class SecureEnclaveSigner: RootSigner {
    private let key: SecureEnclave.P256.Signing.PrivateKey

    /// Whether this device has a Secure Enclave (the simulator does not).
    static var isSupported: Bool { SecureEnclave.isAvailable }

    /// Whether a persisted root blob exists in the keychain.
    static var rootExists: Bool { ((try? loadBlob()) ?? nil) != nil }

    /// Load the persisted root, or `nil` when there is none; never makes one.
    /// `context` is the batch's shared `LAContext` — one presence evaluation
    /// per batch.
    static func load(context: LAContext) throws -> SecureEnclaveSigner? {
        guard let blob = try loadBlob() else { return nil }
        return SecureEnclaveSigner(
            key: try SecureEnclave.P256.Signing.PrivateKey(
                dataRepresentation: blob, authenticationContext: context))
    }

    /// Load the persisted root, or create it on first use.
    static func loadOrCreate(context: LAContext) throws -> SecureEnclaveSigner {
        if let stored = try load(context: context) { return stored }
        var accessError: Unmanaged<CFError>?
        guard
            let access = SecAccessControlCreateWithFlags(
                kCFAllocatorDefault,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
                [.privateKeyUsage, .userPresence],
                &accessError)
        else {
            let detail = (accessError?.takeRetainedValue()).map(String.init(describing:))
            throw SecureEnclaveSignerError.accessControl(detail ?? "unknown")
        }
        let key = try SecureEnclave.P256.Signing.PrivateKey(
            accessControl: access, authenticationContext: context)
        try storeBlob(key.dataRepresentation)
        return SecureEnclaveSigner(key: key)
    }

    private init(key: SecureEnclave.P256.Signing.PrivateKey) {
        self.key = key
    }

    var publicKeyX963: Data { key.publicKey.x963Representation }

    func sign(_ message: Data) throws -> Data {
        try key.signature(for: message).rawRepresentation
    }

    // MARK: - Keychain persistence of the SE-encrypted blob

    private static let service = "systems.proxenos.Root"
    private static let account = "mesh-root-se-key"

    private static func loadBlob() throws -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        switch status {
        case errSecSuccess: return item as? Data
        case errSecItemNotFound: return nil
        default: throw SecureEnclaveSignerError.keychain(status)
        }
    }

    private static func storeBlob(_ blob: Data) throws {
        let add: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            // The blob is SE-encrypted material usable only on this device;
            // the keychain item mirrors the same accessibility class.
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            kSecValueData as String: blob,
        ]
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw SecureEnclaveSignerError.keychain(status)
        }
    }
}

enum SecureEnclaveSignerError: Error, LocalizedError {
    case accessControl(String)
    case keychain(OSStatus)

    var errorDescription: String? {
        switch self {
        case .accessControl(let detail):
            return "Could not create the Secure Enclave access control: \(detail)"
        case .keychain(let status):
            return "Keychain operation failed (OSStatus \(status))"
        }
    }
}
