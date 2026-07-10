// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation
import Security

/// The phone's OWN record of what its root has signed (byzantion/2.3): the
/// last-signed epoch, the membership it signed, and the replay ledger. The
/// monotonic guard and the diff screen read exactly this — never
/// request-supplied context.
struct Baseline: Codable, Equatable {
    var lastSignedEpoch: UInt64
    var members: [CeremonyRequest.Member]
    /// The replay ledger: canonical request digest → the epoch it produced.
    /// An exact replay of ANY previously-signed request is refused
    /// mechanically, naming that epoch. Restarts empty on baseline loss —
    /// the phone genuinely lost its records; the loss path warns for this
    /// reason.
    var signedRequestDigests: [String: UInt64]
    /// The relay ceiling this phone last signed (byzantion/5.2) —
    /// Codable-OPTIONAL so a pre-phase-5 stored baseline decodes: `nil` =
    /// never-recorded, so the first v3 diff shows every relay as an
    /// ADDITION (correct and loud), never as "unchanged".
    var relays: [CeremonyRequest.Relay]? = nil
}

protocol BaselineStore {
    func load() throws -> Baseline?
    func save(_ baseline: Baseline) throws
}

/// Keychain-backed baseline — deliberately the same service and
/// accessibility class as the SE root blob, so baseline and root share one
/// lifecycle: both survive an app reinstall, both die with the personal
/// team. Baseline loss without root loss stays the rare, loud event the
/// ceremony design treats it as.
final class KeychainBaselineStore: BaselineStore {
    private static let service = "systems.proxenos.ProxenosRoot"
    private static let account = "ceremony-baseline"

    func load() throws -> Baseline? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.service,
            kSecAttrAccount as String: Self.account,
            kSecReturnData as String: true,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let data = item as? Data else { throw BaselineStoreError.corrupt }
            do {
                return try JSONDecoder().decode(Baseline.self, from: data)
            } catch {
                // A present-but-undecodable baseline is corruption, not
                // absence — surface it; the UI routes it to the loss path
                // WITH the corruption named, never silently.
                throw BaselineStoreError.corrupt
            }
        case errSecItemNotFound:
            return nil
        default:
            throw BaselineStoreError.keychain(status)
        }
    }

    func save(_ baseline: Baseline) throws {
        let data = try JSONEncoder().encode(baseline)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.service,
            kSecAttrAccount as String: Self.account,
        ]
        let update: [String: Any] = [kSecValueData as String: data]
        let status = SecItemUpdate(query as CFDictionary, update as CFDictionary)
        switch status {
        case errSecSuccess:
            return
        case errSecItemNotFound:
            var add = query
            add[kSecAttrAccessible as String] =
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            add[kSecValueData as String] = data
            let addStatus = SecItemAdd(add as CFDictionary, nil)
            guard addStatus == errSecSuccess else {
                throw BaselineStoreError.keychain(addStatus)
            }
        default:
            throw BaselineStoreError.keychain(status)
        }
    }
}

enum BaselineStoreError: Error, LocalizedError, Equatable {
    case corrupt
    case keychain(OSStatus)

    var errorDescription: String? {
        switch self {
        case .corrupt:
            return "The stored ceremony baseline exists but cannot be read — treat this "
                + "as baseline loss and confirm the last-signed epoch manually."
        case .keychain(let status):
            return "Keychain operation failed (OSStatus \(status))"
        }
    }
}
