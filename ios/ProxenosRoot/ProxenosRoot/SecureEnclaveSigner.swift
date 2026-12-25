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

    /// Load the persisted root, or create it on first use. `context` is the
    /// batch's shared `LAContext` — one presence evaluation per batch.
    static func loadOrCreate(context: LAContext) throws -> SecureEnclaveSigner {
        if let blob = try loadBlob() {
            let key = try SecureEnclave.P256.Signing.PrivateKey(
                dataRepresentation: blob, authenticationContext: context)
            return SecureEnclaveSigner(key: key)
        }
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
    /// What earlier builds stored under. This, `moveItems` and `holds` go
    /// once every device that used it has moved (owed/release-readiness/t13/98).
    private static let oldService = "systems.proxenos.ProxenosRoot"
    private static let account = "mesh-root-se-key"

    /// The stored root blob. While no key is under the current name, every
    /// call first moves what an earlier build left under the old one.
    private static func loadBlob() throws -> Data? {
        if let blob = try readBlob() { return blob }
        try moveItems(from: oldService, to: service)
        return try readBlob()
    }

    /// Rename the root key and its three records in place, one by one;
    /// nothing is copied or deleted. The key goes LAST: a move cut short
    /// leaves it under the old name, so the next call starts again, and the
    /// key never stands under the new name without its records. An item held
    /// under both names stops the move: neither is overwritten, and no root
    /// is loaded or created. Its callers are on the main actor and it never
    /// awaits, so two moves cannot overlap.
    static func moveItems(from old: String, to new: String) throws {
        for item in [
            "ceremony-baseline", "ceremony-baseline-anchor", "ceremony-restore-witness", account,
        ] where try holds(item, under: old) {
            guard try !holds(item, under: new) else {
                throw SecureEnclaveSignerError.underBothNames(item)
            }
            let query: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: old,
                kSecAttrAccount as String: item,
            ]
            let rename: [String: Any] = [kSecAttrService as String: new]
            let status = SecItemUpdate(query as CFDictionary, rename as CFDictionary)
            guard status == errSecSuccess else { throw SecureEnclaveSignerError.keychain(status) }
        }
    }

    private static func holds(_ item: String, under name: String) throws -> Bool {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: name,
            kSecAttrAccount as String: item,
        ]
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        switch status {
        case errSecSuccess: return true
        case errSecItemNotFound: return false
        default: throw SecureEnclaveSignerError.keychain(status)
        }
    }

    private static func readBlob() throws -> Data? {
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
    case underBothNames(String)

    var errorDescription: String? {
        switch self {
        case .accessControl(let detail):
            return "Could not create the Secure Enclave access control: \(detail)"
        case .keychain(let status):
            return "Keychain operation failed (OSStatus \(status))"
        case .underBothNames(let item):
            return "“\(item)” is stored under this app's old and new keychain names. "
                + "Nothing was overwritten, and no root was loaded or created."
        }
    }
}
