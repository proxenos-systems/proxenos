// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// What the app reads from the real keychain; the ceremony tests use a store in
// memory. The signer finds the root key and the store finds its three records
// under one name, which stands in two files. And an import looks for the root
// again: it may turn the screen's "root is there" on, never off.
//
// The bytes are dummies: no simulator can make the real key. Simulator only,
// at compile time: the tests run inside the app and clear the name it stores
// under, so on a phone they would delete the real root.

import Foundation
import Security
import Testing

@testable import ProxenosRoot

#if targetEnvironment(simulator)

/// Every body runs on the main actor, on a keychain it clears first, and does
/// not wait between that and its last use of the keychain, so no other suite's
/// use falls between its steps.
@MainActor
@Suite(.serialized)
struct KeychainNamesTests {
    private static func query(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "systems.proxenos.Root",
            kSecAttrAccount as String: account,
        ]
    }

    private static func add(_ account: String, _ data: Data) {
        var item = query(account)
        item[kSecValueData as String] = data
        #expect(SecItemAdd(item as CFDictionary, nil) == errSecSuccess)
    }

    private static func clear() {
        for account in [
            "ceremony-baseline", "ceremony-baseline-anchor", "ceremony-restore-witness",
            "mesh-root-se-key",
        ] { SecItemDelete(query(account) as CFDictionary) }
    }

    @Test
    func theKeyAndItsRecordsAreFoundUnderOneName() throws {
        Self.clear()
        defer { Self.clear() }
        let store = KeychainBaselineStore()
        #expect(!SecureEnclaveSigner.rootExists)
        #expect(try store.load() == nil)

        let record = Baseline(lastSignedEpoch: 7, members: [], signedRequestDigests: [:])
        Self.add("ceremony-baseline", try JSONEncoder().encode(record))
        Self.add(
            "ceremony-baseline-anchor",
            try JSONEncoder().encode(BaselineAnchor.empty.advanced(by: record)))
        Self.add("ceremony-restore-witness", Data("witness-v1".utf8))
        Self.add("mesh-root-se-key", Data("the key".utf8))

        #expect(SecureEnclaveSigner.rootExists)
        #expect(try store.load()?.lastSignedEpoch == 7)
        #expect(store.recoveryAnchor()?.lastSignedEpoch == 7)
        #expect(store.restoreWitnessPresent())
    }

    /// The look at launch found no key, as it does when the keychain gives an
    /// error. The import gets a failed file pick, so its own error shows that
    /// it went past its look.
    @Test
    func anImportFindsARootThatTheLaunchDidNot() {
        Self.clear()
        defer { Self.clear() }
        let model = CeremonyModel()
        #expect(!model.rootExists)
        Self.add("mesh-root-se-key", Data("the key".utf8))

        model.importRequest(.failure(CeremonyRequestError.unreadable))

        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
        #expect(model.rootExists)
    }

    /// The other direction: the import's look finds no key, and what the
    /// screen already knew stays.
    @Test
    func anImportNeverTurnsRootExistsOff() {
        Self.clear()
        defer { Self.clear() }
        let model = CeremonyModel()
        model.rootExists = true

        model.importRequest(.failure(CeremonyRequestError.unreadable))

        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
        #expect(model.rootExists)
    }

    /// And with no key there, an import turns nothing on.
    @Test
    func anImportFindsNoRootWhereThereIsNone() {
        Self.clear()
        defer { Self.clear() }
        let model = CeremonyModel()

        model.importRequest(.failure(CeremonyRequestError.unreadable))

        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
        #expect(!model.rootExists)
    }

    /// The age check looks for the root under the same name, before its first
    /// wait. The dummy key cannot be read, as a real one after a fault, and that
    /// opens the app without a question.
    @Test
    func theAgeCheckAsksOnlyWhereNoRootIsStored() async {
        Self.clear()
        let empty = AgeCheck(isRequired: { true })
        await empty.run { .declined }
        #expect(empty.door == .closed)

        Self.clear()
        Self.add("mesh-root-se-key", Data("the key".utf8))
        defer { Self.clear() }
        let stored = AgeCheck(isRequired: { true })
        await stored.run { .declined }
        #expect(stored.door == .open)
    }
}

#endif
