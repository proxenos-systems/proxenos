// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The one-time move of the root key and its three records from the app's old
// keychain name to the new one (owed/release-readiness/t13/98). This file
// goes with the moving code.
//
// The bytes are dummies: no simulator can make the real key. So nothing here
// shows that a moved key still signs, and the simulator stores the witness's
// passcode class without enforcing it. Both are a device's to show.
//
// Simulator only, at compile time: the tests run inside the app and clear the
// names it stores under, so on a phone they would delete its real root.

import Foundation
import Security
import Testing

@testable import ProxenosRoot

#if targetEnvironment(simulator)

/// Every body runs on the main actor without awaiting, on a keychain it
/// clears first, so no other suite's keychain use falls between its steps.
@MainActor
@Suite(.serialized)
struct KeychainMoveTests {
    private static let old = "systems.proxenos.ProxenosRoot"
    private static let new = "systems.proxenos.Root"
    private static let baseline = "ceremony-baseline"
    private static let anchor = "ceremony-baseline-anchor"
    private static let witness = "ceremony-restore-witness"
    private static let key = "mesh-root-se-key"
    private static let all = [baseline, anchor, witness, key]

    private static func query(_ service: String, _ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    private static func add(
        _ service: String, _ account: String, _ data: Data,
        _ accessibility: CFString = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    ) {
        var item = query(service, account)
        item[kSecValueData as String] = data
        item[kSecAttrAccessible as String] = accessibility
        #expect(SecItemAdd(item as CFDictionary, nil) == errSecSuccess)
    }

    /// The item's bytes and accessibility class, or `nil` when there is none.
    private static func read(_ service: String, _ account: String) -> (data: Data?, class: String?)? {
        var search = query(service, account)
        search[kSecReturnData as String] = true
        search[kSecReturnAttributes as String] = true
        var out: CFTypeRef?
        guard SecItemCopyMatching(search as CFDictionary, &out) == errSecSuccess,
            let item = out as? [String: Any]
        else { return nil }
        return (item[kSecValueData as String] as? Data, item[kSecAttrAccessible as String] as? String)
    }

    private static func clear() {
        for service in [old, new] {
            for account in all { SecItemDelete(query(service, account) as CFDictionary) }
        }
    }

    /// What a build with the old name leaves after signing epoch 7.
    private static func seedTheOldName() throws {
        let record = Baseline(lastSignedEpoch: 7, members: [], signedRequestDigests: [:])
        add(old, baseline, try JSONEncoder().encode(record))
        add(old, anchor, try JSONEncoder().encode(BaselineAnchor.empty.advanced(by: record)))
        add(
            old, witness, Data("witness-v1".utf8),
            kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly)
        add(old, key, Data("the old key".utf8))
    }

    @Test
    func allFourItemsMoveAndTheStoreFindsThem() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()

        #expect(SecureEnclaveSigner.rootExists)

        for account in Self.all { #expect(Self.read(Self.old, account) == nil) }
        #expect(Self.read(Self.new, Self.key)?.data == Data("the old key".utf8))
        #expect(
            Self.read(Self.new, Self.witness)?.class
                == kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly as String)
        let store = KeychainBaselineStore()
        #expect(try store.load()?.lastSignedEpoch == 7)
        #expect(store.recoveryAnchor()?.lastSignedEpoch == 7)
        #expect(store.restoreWitnessPresent())
    }

    @Test
    func aMoveCutShortIsFinished() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()
        let renamed = SecItemUpdate(
            Self.query(Self.old, Self.baseline) as CFDictionary,
            [kSecAttrService as String: Self.new] as CFDictionary)
        #expect(renamed == errSecSuccess)

        #expect(SecureEnclaveSigner.rootExists)

        for account in Self.all {
            #expect(Self.read(Self.old, account) == nil)
            #expect(Self.read(Self.new, account) != nil)
        }
    }

    /// The witness is the last record before the key, so a key still under
    /// the old name shows the order too. The error is the app's own check:
    /// the keychain refuses such a rename as well, with another error.
    @Test
    func aRecordUnderBothNamesStopsTheMoveBeforeTheKey() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()
        Self.add(Self.new, Self.witness, Data("another".utf8))

        var stoppedAt: String?
        do {
            try SecureEnclaveSigner.moveItems(from: Self.old, to: Self.new)
        } catch SecureEnclaveSignerError.underBothNames(let item) {
            stoppedAt = item
        }

        #expect(stoppedAt == Self.witness)
        #expect(Self.read(Self.old, Self.witness)?.data == Data("witness-v1".utf8))
        #expect(Self.read(Self.new, Self.witness)?.data == Data("another".utf8))
        #expect(Self.read(Self.old, Self.key) != nil)
        #expect(Self.read(Self.new, Self.key) == nil)
        #expect(!SecureEnclaveSigner.rootExists)
    }

    @Test
    func aKeyUnderTheNewNameIsUsedAndNothingMoves() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()
        Self.add(Self.new, Self.key, Data("the moved key".utf8))

        #expect(SecureEnclaveSigner.rootExists)

        #expect(Self.read(Self.new, Self.key)?.data == Data("the moved key".utf8))
        for account in Self.all { #expect(Self.read(Self.old, account) != nil) }
    }

    @Test
    func anEmptyPhoneStaysEmpty() throws {
        Self.clear()
        defer { Self.clear() }

        #expect(!SecureEnclaveSigner.rootExists)
        try SecureEnclaveSigner.moveItems(from: Self.old, to: Self.new)

        for account in Self.all {
            #expect(Self.read(Self.old, account) == nil)
            #expect(Self.read(Self.new, account) == nil)
        }
    }

    /// The import gets a failed file pick, so its own error shows that it
    /// went past the move.
    @Test
    func anImportStopsUntilTheRecordsHaveMoved() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()
        Self.add(Self.new, Self.witness, Data("another".utf8))
        let model = CeremonyModel()
        #expect(!model.rootExists)

        model.importRequest(.failure(CeremonyRequestError.unreadable))
        #expect(model.lastError?.code == "SecureEnclaveSignerError.underBothNames")

        SecItemDelete(Self.query(Self.new, Self.witness) as CFDictionary)
        model.importRequest(.failure(CeremonyRequestError.unreadable))
        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
        #expect(model.rootExists)
        for account in Self.all { #expect(Self.read(Self.old, account) == nil) }
    }

    /// The other direction: once a key is under the new name, an import does
    /// not try the move.
    @Test
    func anImportWithAKeyUnderTheNewNameMovesNothing() throws {
        Self.clear()
        defer { Self.clear() }
        try Self.seedTheOldName()
        Self.add(Self.new, Self.key, Data("the moved key".utf8))
        let model = CeremonyModel()

        model.importRequest(.failure(CeremonyRequestError.unreadable))

        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
        #expect(model.rootExists)
        for account in Self.all { #expect(Self.read(Self.old, account) != nil) }
    }

    /// The look finds no key here, as it does when the keychain gives an
    /// error, and what the screen already knew stays.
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
}

#endif
