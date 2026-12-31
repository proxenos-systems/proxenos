// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// "Add a machine" from the first tap to the join code: what each screen's
// button does, what is kept when a signing fails or the app stops, and the
// question about a machine that has not shown its code.

import CryptoKit
import Foundation
import SwiftUI
import Testing

@testable import ProxenosRoot

private func publicKey(_ seed: UInt8) -> String {
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

private func line(_ seed: UInt8, name: String) -> String {
    #"{"endpoint_id":"\#(publicKey(seed))","capability_pubkey":"\#(publicKey(seed + 1))","#
        + #""proposed_petname":"\#(name)"}"#
}

private let desk = fixtureUUID("desk")
private let relay = CeremonyRequest.Relay(name: "home", url: "https://relay.example.net")

private func record(
    epoch: UInt64 = 3, members: Bool = true, relays: [CeremonyRequest.Relay] = [relay]
) -> Baseline {
    Baseline(
        lastSignedEpoch: epoch,
        members: members
            ? [.init(name: desk, endpointIDHex: publicKey(11), capabilityPubkeyHex: publicKey(12))]
            : [],
        signedRequestDigests: [:], relays: relays, petnames: members ? [desk: "desk"] : [:],
        keyHistory: .init(sinceEpoch: 1, entries: []))
}

/// A software key that runs `before` each signature, which may throw.
final class WatchedSigner: RootSigner {
    private let key = SoftwareSigner()
    var before: () throws -> Void = {}
    private(set) var signatures = 0

    var publicKeyX963: Data { key.publicKeyX963 }

    func sign(_ message: Data) throws -> Data {
        try before()
        signatures += 1
        return try key.sign(message)
    }
}

/// A healthy store that runs `beforeLoad` ahead of each read, which may throw,
/// and `aroundSave` with the save itself.
final class PhoneStore: BaselineStore {
    private let healthy: AnchorBackedBaselineStore
    var beforeLoad: () throws -> Void = {}
    var aroundSave: (() throws -> Void) throws -> Void = { try $0() }

    init(_ baseline: Baseline) { healthy = .healthy(baseline) }

    func load() throws -> Baseline? {
        try beforeLoad()
        return try healthy.load()
    }
    func save(_ baseline: Baseline) throws { try aroundSave { try healthy.save(baseline) } }
    func recoveryAnchor() -> BaselineAnchor? { healthy.recoveryAnchor() }
    func restoreWitnessPresent() -> Bool { healthy.restoreWitnessPresent() }
}

private struct MadeUp: Error {}

/// One phone: a new `start()` is the app started again on it.
@MainActor
struct Phone {
    let store: PhoneStore
    let files = SignedFiles.temporary()
    let signer = WatchedSigner()
    let adds = PendingAdds(
        file: FileManager.default.temporaryDirectory
            .appendingPathComponent("adds-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("PendingAdds.json"))

    init(_ baseline: Baseline = record()) { store = PhoneStore(baseline) }

    func start(relay: ProxenosRelay? = nil, readsKey: Bool = true) -> CeremonyModel {
        let root = RootKey(
            stored: { _ in
                guard readsKey else { throw MadeUp() }
                return signer
            }, loadOrCreate: { _ in signer })
        let model = CeremonyModel(
            store: store, files: files, root: root, adds: adds, relay: relay)
        model.rootExists = true
        return model
    }

    /// Up to the open review of the machine.
    func review(_ seed: UInt8, name: String, on model: CeremonyModel) throws {
        model.start(.newMachine(nil))
        model.takeIdentity(line(seed, name: name))
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.addMachine()
        try #require(model.lastError == nil && model.screens.last == .review)
    }

    /// Signed in, its code not entered.
    func add(_ seed: UInt8, name: String, on model: CeremonyModel) throws -> WaitingMachine {
        try review(seed, name: name, on: model)
        model.approveAndSign()
        try #require(model.lastError == nil)
        return try #require(model.waiting.last)
    }

    /// What the machine shows after it joined with the list of `epoch`.
    func code(_ seed: UInt8, epoch: UInt64) throws -> String {
        let export = try #require(files.exports().first { $0.epoch == epoch })
        let list = try #require(JoinFiles(export)).list
        return JoinCode.code(
            list: list, endpointID: try #require(Data(hexString: publicKey(seed))))
    }

    func identityFile(_ text: String) throws -> URL {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(UUID().uuidString).proxid")
        try Data(text.utf8).write(to: file)
        return file
    }
}

@MainActor
struct NewMachineTests {
    @Test func aMachineIsAddedFromItsLineToItsCode() throws {
        let phone = Phone()
        let model = phone.start()
        model.start(.newMachine(nil))
        #expect(model.screens == [.newMachine])
        model.takeIdentity(line(1, name: "studio") + "\n")
        let words = try #require(model.newMachine.identity).words
        #expect(model.newMachine.name == "studio")

        // Seven words, or one wrong one, open no review.
        for word in words.dropLast() { model.newMachine.enter(word) }
        #expect(!model.newMachine.doesNotMatch)
        model.addMachine()
        #expect(model.request == nil && model.screens == [.newMachine])
        model.newMachine.enter(words[7] == "zulu" ? "ack" : "zulu")
        #expect(model.newMachine.doesNotMatch)
        model.addMachine()
        #expect(model.request == nil && model.screens == [.newMachine])

        model.newMachine.enterAgain()
        for word in words { model.newMachine.enter(word) }
        // There is no ninth.
        model.newMachine.enter("ack")
        #expect(model.newMachine.compared?.identity.words == words)
        model.newMachine.name = "atelier"
        model.addMachine()
        #expect(model.screens == [.newMachine, .review] && model.origin == .thisPhone)
        #expect(model.editedPetnames == ["atelier"])
        #expect(model.request?.existing.map(\.uuid) == [desk])

        model.approveAndSign()
        #expect(model.lastError == nil)
        let machine = try #require(model.waiting.first)
        #expect(model.waiting.count == 1 && model.screens == [.finish(machine)])
        #expect(machine.name == "atelier" && machine.meshHasOthers && machine.meshHasRelay)
        #expect(model.newMachine == NewMachine())
        let files = try #require(machine.files)
        #expect(files.urls.map(\.lastPathComponent) == ["root-pub.sec1", "snapshot-4.bin"])
        #expect(files.listName == "snapshot-4.bin")
        #expect(files.fingerprint == RootFingerprint.short(x963: phone.signer.publicKeyX963))
        #expect(!files.text.contains(files.fingerprint))

        #expect(model.enterCode("0000 0000", for: machine) == .wrong)
        #expect(model.waiting == [machine])
        let shown = try phone.code(1, epoch: 4)
        #expect(model.enterCode(shown.lowercased(), for: machine) == .joined)
        #expect(model.waiting.isEmpty && model.lastError == nil)
        #expect(try phone.adds.all().isEmpty)
        #expect(phone.start().waiting.isEmpty)
    }

    /// Written before the first signature and there until the record is saved:
    /// nothing brings the list in line while a signing is open.
    @Test func theEntryStandsFromBeforeTheSigningToItsRecord() throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        let uuid = try #require(model.allocatedNewUUIDs.first)
        var seen: [[String]] = []
        phone.signer.before = { seen.append(try phone.adds.all().map(\.uuid)) }
        phone.store.aroundSave = { save in
            seen.append(try phone.adds.all().map(\.uuid))
            try save()
            seen.append(try phone.adds.all().map(\.uuid))
        }
        #expect(try phone.adds.all().isEmpty)
        model.approveAndSign()
        #expect(model.lastError == nil)
        // Two certificates, the list, and both sides of the save.
        #expect(seen == Array(repeating: [uuid], count: 5))
    }

    @Test func aRefusedSigningLeavesNoEntryAndTheReviewOpen() throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        phone.signer.before = { throw MadeUp() }
        model.approveAndSign()
        #expect(model.lastError != nil && model.request != nil)
        #expect(model.screens.last == .review)
        #expect(model.waiting.isEmpty)
        #expect(try phone.adds.all().isEmpty)
        // The second try is an ordinary one.
        phone.signer.before = {}
        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError == nil && model.waiting.map(\.name) == ["studio"])
    }

    /// The save can fail after the record is there: the machine is signed.
    @Test func anErrorAfterTheRecordForgetsNoMachine() throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        phone.store.aroundSave = { save in
            try save()
            throw MadeUp()
        }
        model.approveAndSign()
        #expect(model.lastError != nil)
        #expect(try phone.store.load()?.lastSignedEpoch == 4)
        #expect(model.waiting.map(\.name) == ["studio"])
    }

    @Test(arguments: [PendingAdds.Failure.unreadable, .notSaved])
    func aMachineThatCannotBeNotedIsNotSigned(_ failure: PendingAdds.Failure) throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        let files = FileManager.default
        let folder = phone.adds.file.deletingLastPathComponent()
        try files.createDirectory(at: folder, withIntermediateDirectories: true)
        switch failure {
        case .unreadable: try Data("{ not a list".utf8).write(to: phone.adds.file)
        case .notSaved:
            try files.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
        }
        defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path) }
        model.approveAndSign()
        #expect(model.lastError?.message == failure.errorDescription)
        #expect(phone.signer.signatures == 0)
        #expect(try phone.store.load()?.lastSignedEpoch == 3)
        #expect(model.request != nil && phone.files.exports().isEmpty)
    }

    /// Only a machine added here waits: one from a request file is set up by
    /// whoever made that file, and a relay's coordinator has no code to show.
    @Test func aRequestFromAFileNotesNothing() throws {
        let phone = Phone(record(members: false, relays: []))
        let model = phone.start()
        model.openFromFile(
            CeremonyRequest(
                version: 5, ceremonyID: "from-a-computer", installedEpoch: 3, existing: [],
                new: [.init(endpointIDHex: publicKey(1), capabilityPubkeyHex: publicKey(2))],
                relays: []))
        #expect(model.screens == [.review])
        model.approveAndSign()
        #expect(model.lastError == nil && model.screens.isEmpty && model.waiting.isEmpty)
        #expect(try phone.adds.all().isEmpty)
    }

    @Test func aStartBringsTheListInLine() throws {
        let phone = Phone()
        let studio = try phone.add(1, name: "studio", on: phone.start())
        // The app stopped between the entry and the signing.
        try phone.adds.add(
            PendingAdd(
                uuid: fixtureUUID("never"), name: "never", endpointIDHex: publicKey(5), epoch: 5))
        let model = phone.start()
        #expect(model.waiting == [studio])
        #expect(try phone.adds.all().map(\.uuid) == [studio.uuid])
    }

    @Test func theNameIsTheRecords() throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        // Emptied in the review: no name.
        model.editedPetnames = [" "]
        model.approveAndSign()
        let machine = try #require(model.waiting.first)
        #expect(machine.name == "…\(machine.uuid.suffix(12))")
        // Two of one name are told apart.
        let second = try phone.add(3, name: "desk", on: model)
        #expect(second.name == "desk (…\(second.uuid.suffix(12)))")
    }

    @Test func aFirstMachineHasNoOthersAndNoRelay() throws {
        let phone = Phone(record(epoch: 0, members: false, relays: []))
        let model = phone.start()
        let machine = try phone.add(1, name: "studio", on: model)
        #expect(!machine.meshHasOthers && !machine.meshHasRelay)
        #expect(
            FinishRows.Step.list(for: machine) == [.send, .run, .characters, .config, .code])
        let next = try phone.add(3, name: "laptop", on: model)
        #expect(next.meshHasOthers && next.files?.listName == "snapshot-2.bin")
        #expect(
            FinishRows.Step.list(for: next)
                == [.send, .run, .characters, .config, .listOnOthers, .code])
    }

    /// The machine only proposes: what the person left in the field counts, so
    /// the warning about a name in use speaks of that one.
    @Test(arguments: [("desk", "atelier", nil), ("studio", "desk", "desk"), ("desk", " ", nil)])
    func theChosenNameIsTheRequests(_ proposed: String, _ chosen: String, _ used: String?) throws {
        let model = Phone().start()
        model.start(.newMachine(nil))
        model.takeIdentity(line(1, name: proposed))
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.newMachine.name = chosen
        model.addMachine()
        let row = try #require(model.diff?.newMembers.first)
        #expect(row.proposedPetname == (chosen == " " ? nil : chosen))
        #expect(row.petnameCollision?.petname == used)
    }

    /// A relay's coordinator is a member without a capability key. Nobody can
    /// copy a list onto it by hand.
    @Test func aCoordinatorIsNoOtherMachine() throws {
        let phone = Phone(
            Baseline(
                lastSignedEpoch: 3, members: [.init(name: desk, endpointIDHex: publicKey(11))],
                signedRequestDigests: [:], relays: [relay], petnames: [desk: "coordinator"],
                keyHistory: .init(sinceEpoch: 1, entries: [])))
        let machine = try phone.add(1, name: "studio", on: phone.start())
        #expect(!machine.meshHasOthers && machine.meshHasRelay)
    }

    /// The files are there, but not known as this root's own.
    @Test func anUnreadableKeyIsNotCalledMissingFiles() throws {
        let phone = Phone()
        _ = try phone.add(1, name: "studio", on: phone.start())
        let machine = try #require(phone.start(readsKey: false).waiting.first)
        #expect(machine.files == nil && machine.withoutFiles == RootCopy.unreadableKey)
    }

    /// A phone from a backup holds lists that another root signed, and one of
    /// them can be the newest.
    @Test func onlyThisRootsFilesAreOffered() throws {
        let phone = Phone()
        let model = phone.start()
        let machine = try phone.add(1, name: "studio", on: model)
        let folder = phone.files.folder(epoch: 9)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for (name, bytes) in [
            ("root-pub.sec1", SoftwareSigner().publicKeyX963), ("snapshot-9.bin", Data("x".utf8)),
        ] {
            try bytes.write(to: folder.appendingPathComponent(name))
        }
        #expect(phone.start().waiting == [machine])
        // Without the own files only the code is left to do, and it still counts.
        let code = try phone.code(1, epoch: 4)
        try FileManager.default.removeItem(at: phone.files.folder(epoch: 4))
        let later = phone.start()
        let left = try #require(later.waiting.first)
        #expect(left.files == nil && FinishRows.Step.list(for: left) == [.code])
        #expect(left.withoutFiles == AddMachineCopy.noFiles("studio"))
        #expect(later.enterCode(code, for: left) == .joined)
    }

    /// A list from before the machine does not name it: `proxd join` would
    /// refuse it.
    @Test func anOlderListIsNotOffered() throws {
        let phone = Phone()
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        _ = try phone.add(3, name: "laptop", on: model)
        try FileManager.default.removeItem(at: phone.files.folder(epoch: 5))
        let later = phone.start()
        #expect(later.waiting.map(\.uuid).first == studio.uuid)
        #expect(later.waiting.map { $0.files?.listName } == ["snapshot-4.bin", nil])
    }

    @Test func aCodeThatCannotBeJudgedIsNotCalledWrong() throws {
        let phone = Phone()
        try phone.adds.add(
            PendingAdd(uuid: desk, name: "desk", endpointIDHex: publicKey(11), epoch: 3))
        let model = phone.start()
        let machine = try #require(model.waiting.first)
        #expect(model.enterCode("0000 0000", for: machine) == nil)
        #expect(model.lastError?.message == AddMachineCopy.noFiles("desk"))
        #expect(model.waiting == [machine])
    }

    /// The machine joined with a newer list than the one whose code is noted, and
    /// the newer one's code could not be noted.
    @Test func aCodeThatCouldNotBeNotedIsNotCalledWrong() throws {
        let phone = Phone()
        let model = phone.start()
        let machine = try phone.add(1, name: "studio", on: model)
        let files = FileManager.default
        let folder = phone.adds.file.deletingLastPathComponent().path
        try files.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder)
        defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder) }
        model.renew()
        model.approveAndSign()
        let code = try phone.code(1, epoch: 5)
        model.lastError = nil
        #expect(model.enterCode(code, for: machine) == nil)
        // The real reason, not that the files cannot be read: they can.
        let said = try #require(model.lastError?.message)
        #expect(said != AddMachineCopy.cannotCheck("studio"))
        #expect(said != AddMachineCopy.noFiles("studio"))
        #expect(model.waiting.map(\.uuid) == [machine.uuid])

        try files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder)
        let withoutKey = phone.start(readsKey: false)
        #expect(withoutKey.enterCode(code, for: machine) == nil)
        #expect(withoutKey.lastError?.message == RootCopy.unreadableKey)

        #expect(model.enterCode(code, for: machine) == .joined)
    }

    /// The newest list's code is noted. An older list's files can be read again,
    /// but the code from them cannot be noted: the machine can have joined with
    /// that list.
    @Test func aCodeOfAnOlderListThatCannotBeNotedIsNotCalledWrong() throws {
        let phone = Phone()
        let model = phone.start()
        let files = FileManager.default
        func allow(_ mode: Int, _ folder: URL) throws {
            try files.setAttributes([.posixPermissions: mode], ofItemAtPath: folder.path)
        }
        let noted = phone.adds.file.deletingLastPathComponent()
        let older = phone.files.folder(epoch: 4)
        defer {
            try? allow(0o700, noted)
            try? allow(0o700, older)
        }
        try phone.review(1, name: "studio", on: model)
        phone.store.aroundSave = { save in
            try save()
            try allow(0o500, noted)
        }
        model.approveAndSign()
        phone.store.aroundSave = { try $0() }
        let machine = try #require(model.waiting.first)
        let code = try phone.code(1, epoch: 4)
        try allow(0o700, noted)
        try allow(0, older)
        model.lastError = nil
        model.renew()
        model.approveAndSign()
        #expect(try phone.adds.all().first?.codes.keys.map { $0 } == [5])

        try allow(0o700, older)
        try allow(0o500, noted)
        #expect(model.enterCode(code, for: machine) == nil)
        #expect(model.lastError != nil && model.waiting.map(\.uuid) == [machine.uuid])
        try allow(0o700, noted)
        #expect(model.enterCode(code, for: machine) == .joined)
    }

    /// As above, and the newer list's files, or the whole list of signed files,
    /// cannot be read when the code is entered.
    @Test(arguments: [false, true])
    func aCodeOfAListThatCannotBeReadIsNotCalledWrong(_ wholeList: Bool) throws {
        let phone = Phone()
        let model = phone.start()
        let machine = try phone.add(1, name: "studio", on: model)
        let files = FileManager.default
        func allow(_ mode: Int, _ folder: URL) throws {
            try files.setAttributes([.posixPermissions: mode], ofItemAtPath: folder.path)
        }
        let noted = phone.adds.file.deletingLastPathComponent()
        try allow(0o500, noted)
        defer { try? allow(0o700, noted) }
        model.renew()
        model.approveAndSign()
        let code = try phone.code(1, epoch: 5)
        try allow(0o700, noted)

        let unread = wholeList ? phone.files.listed : phone.files.folder(epoch: 5)
        try allow(0, unread)
        defer { try? allow(0o700, unread) }
        model.lastError = nil
        #expect(model.enterCode(code, for: machine) == nil)
        let said =
            wholeList ? AddMachineCopy.noFiles("studio") : AddMachineCopy.cannotCheck("studio")
        #expect(model.lastError?.message == said)
        #expect(model.waiting.map(\.uuid) == [machine.uuid])
        try allow(0o700, unread)
        #expect(model.enterCode("0000 0000", for: machine) == .wrong)
        #expect(model.enterCode(code, for: machine) == .joined)
    }

    /// The join files name no coordinator: only the relay's operator can.
    @Test func onlyAMeshWithARelayNeedsItsOperatorsLines() throws {
        for (relays, step) in [
            ([relay], AddMachineCopy.configWithRelay("studio")),
            ([], AddMachineCopy.config("studio")),
        ] {
            let phone = Phone(record(relays: relays))
            let machine = try phone.add(1, name: "studio", on: phone.start())
            #expect(machine.configStep == step)
        }
    }

    @Test func aRecordThatCannotBeReadIsNotCalledMissingFiles() throws {
        let phone = Phone()
        let model = phone.start()
        let machine = try phone.add(1, name: "studio", on: model)
        try phone.adds.add(
            PendingAdd(uuid: machine.uuid, name: "studio", endpointIDHex: publicKey(1), epoch: 4))
        let code = try phone.code(1, epoch: 4)
        phone.store.beforeLoad = { throw MadeUp() }
        #expect(model.enterCode(code, for: machine) == nil)
        #expect(model.lastError?.message == PresentedError(MadeUp()).message)
        phone.store.beforeLoad = {}
        #expect(model.enterCode(code, for: machine) == .joined)
    }

    @Test func aListThatCannotBeReadStopsOnlyTheAdd() throws {
        let phone = Phone()
        _ = try phone.add(1, name: "studio", on: phone.start())
        try Data("{ not a list".utf8).write(to: phone.adds.file)
        let model = phone.start()
        #expect(model.waitingUnreadable && model.waiting.isEmpty)
        #expect(model.lastError == nil)
        model.start(.newMachine(nil))
        #expect(model.screens.isEmpty)
        #expect(model.lastError?.message == AddMachineCopy.waitingUnreadable)
        model.lastError = nil
        model.start(.renewal)
        #expect(model.screens == [.review] && model.lastError == nil)
        model.startNewWaitingList()
        #expect(!model.waitingUnreadable && model.lastError == nil)
        model.start(.newMachine(nil))
        #expect(model.screens == [.newMachine])
    }

    /// An error on the way to the review leaves an open request to sign.
    @Test func aMachineThatIsRefusedLeavesTheOpenRequest() throws {
        let phone = Phone()
        let model = phone.start()
        model.renew()
        let open = model.request
        model.start(.newMachine(nil))
        model.takeIdentity(line(11, name: "desk"))
        #expect(model.lastError?.message == "This machine is in your mesh already, as desk.")
        #expect(model.newMachine.identity == nil && model.request == open)
    }

    @Test func aTappedFileOpensTheComparison() throws {
        let phone = Phone()
        let model = phone.start()
        model.openIdentity(try phone.identityFile(line(1, name: "studio")))
        #expect(model.screens == [.newMachine] && model.lastError == nil)
        #expect(model.newMachine.identity?.entry.endpointIDHex == publicKey(1))
        #expect(model.newMachine.entered.isEmpty)

        let other = phone.start()
        other.openIdentity(try phone.identityFile("hello"))
        #expect(other.screens.isEmpty)
        #expect(
            other.lastError?.message
                == AddMachineRefusal.notAnIdentity.errorDescription)
        other.openIdentity(FileManager.default.temporaryDirectory.appendingPathComponent("none"))
        #expect(other.lastError?.message == AddMachineCopy.fileUnreadable)
    }

    @Test func wordsAreFoundByTheirFirstLetters() {
        #expect(NewMachine.words(startingWith: "ten") == ["ten", "tennessee", "tennis"])
        #expect(NewMachine.words(startingWith: " Zu ") == ["zulu"])
        #expect(NewMachine.words(startingWith: " ").isEmpty)
        #expect(NewMachine.words(startingWith: "ack-alabama").isEmpty)
    }

    @Test func anotherIdentityStartsTheWordsAnew() throws {
        var machine = NewMachine(without: [desk])
        machine.take(try MachineIdentity(Data(line(1, name: "studio").utf8)))
        machine.enter("ack")
        machine.enter("alabama")
        machine.deleteLast()
        #expect(machine.entered == ["ack"])
        machine.take(try MachineIdentity(Data(line(3, name: "laptop").utf8)))
        #expect(machine.entered.isEmpty && machine.name == "laptop" && machine.without == [desk])
        machine.useAnother()
        #expect(machine == NewMachine(without: [desk]))
    }
}

@MainActor
struct JoinQuestionTests {
    /// A mesh with a desk, and two machines that have not shown their codes.
    private func twoWaiting() throws -> (Phone, CeremonyModel, WaitingMachine, WaitingMachine) {
        let phone = Phone()
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.newMachine(nil))
        #expect(model.screens == [.question])
        model.keepIt()
        #expect(model.screens == [.newMachine])
        model.takeIdentity(line(3, name: "laptop"))
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.addMachine()
        model.approveAndSign()
        try #require(model.lastError == nil)
        #expect(model.waiting.map(\.uuid).first == studio.uuid)
        return (phone, model, try #require(model.waiting.first), try #require(model.waiting.last))
    }

    @Test func eachMachineIsAskedAboutBeforeARenewal() throws {
        let (phone, model, studio, laptop) = try twoWaiting()
        #expect(studio.name == "studio" && laptop.name == "laptop")
        model.start(.renewal)
        #expect(model.screens == [.question] && model.question?.open == [studio, laptop])
        model.keepIt()
        #expect(model.screens == [.question] && model.question?.open == [laptop])
        model.takeItOut()
        #expect(model.screens == [.review] && model.question == nil)
        #expect(model.request?.existing.map(\.uuid) == [desk, studio.uuid])
        // Nothing has happened yet: only the signing takes it out.
        #expect(try phone.adds.all().count == 2)
        #expect(model.diff?.removed.map(\.name) == [laptop.uuid])
        let removal = try #require(ApprovalChange.list(model.diff, nil).first)
        #expect(removal.checkWithSender && !model.warnsOfSender(removal))
        #expect(!model.closeStandsOut)
        model.approveAndSign()
        #expect(model.lastError == nil && model.waiting.map(\.uuid) == [studio.uuid])
        #expect(try phone.store.load()?.members.map(\.name) == [desk, studio.uuid])
    }

    /// A renewal cannot leave a mesh without a machine; the refusal names the way
    /// that can, and it does.
    @Test func theOnlyMachineIsTakenOutWithTheOneThatReplacesIt() throws {
        let phone = Phone(record(epoch: 0, members: false, relays: []))
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.renewal)
        model.takeItOut()
        #expect(model.request == nil && model.screens.isEmpty)
        #expect(
            model.lastError?.message
                == "A mesh needs at least one machine, so a renewal can't take out all of them. Tap \"Add a machine\" and choose \"Take it out\" there."
        )
        #expect(model.waiting == [studio])

        model.lastError = nil
        model.start(.newMachine(nil))
        model.takeItOut()
        model.takeIdentity(line(3, name: "laptop"))
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.addMachine()
        model.approveAndSign()
        #expect(model.lastError == nil && model.waiting.map(\.name) == ["laptop"])
        #expect(try phone.store.load()?.members.map(\.name) == model.waiting.map(\.uuid))
    }

    @Test func keepingBothRenewsThemAndAsksAgain() throws {
        let (_, model, studio, laptop) = try twoWaiting()
        model.start(.renewal)
        model.keepIt()
        model.keepIt()
        #expect(model.request?.existing.map(\.uuid) == [desk, studio.uuid, laptop.uuid])
        model.approveAndSign()
        #expect(model.lastError == nil && model.waiting.count == 2)
        model.start(.renewal)
        #expect(model.screens == [.question])
    }

    @Test func enteringTheCodeLeavesTheRequest() throws {
        let (phone, model, studio, laptop) = try twoWaiting()
        model.start(.renewal)
        model.enterItsCode()
        #expect(model.screens == [.finish(studio)] && model.question == nil)
        #expect(model.request == nil)
        // Its first list or the one signed since: it can have joined with either.
        let first = try phone.code(1, epoch: 4)
        #expect(model.enterCode(first, for: studio) == .joined)
        model.start(.renewal)
        #expect(model.question?.open == [laptop])
    }

    /// An iPad can show two windows, each with a model of its own on one list.
    @Test func whatAnotherWindowDidCounts() throws {
        let phone = Phone()
        let here = phone.start()
        let there = phone.start()
        let studio = try phone.add(1, name: "studio", on: there)
        #expect(here.waiting.isEmpty)
        here.start(.renewal)
        #expect(here.question?.open == [studio])

        let later = phone.start()
        #expect(later.waiting == [studio])
        let shown = try phone.code(1, epoch: 4)
        #expect(there.enterCode(shown, for: studio) == .joined)
        later.start(.renewal)
        #expect(later.screens == [.review])

        try Data("{ not a list".utf8).write(to: phone.adds.file)
        later.start(.newMachine(nil))
        #expect(later.lastError?.message == AddMachineCopy.waitingUnreadable)
    }

    /// The answer was for the machine on the screen, so it counts for nobody.
    @Test func anAnswerAboutAMachineThatJoinedMeanwhileCountsForNobody() throws {
        let (phone, model, studio, laptop) = try twoWaiting()
        model.start(.renewal)
        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.takeItOut()
        #expect(model.screens == [.question] && model.question?.open == [laptop])
        #expect(model.question?.without == [])
    }

    @Test func aMachineThatJoinedAfterItsAnswerStaysInTheMesh() throws {
        let (phone, model, studio, laptop) = try twoWaiting()
        model.start(.renewal)
        model.takeItOut()
        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.keepIt()
        #expect(model.screens == [.review])
        #expect(model.request?.existing.map(\.uuid) == [desk, studio.uuid, laptop.uuid])
    }

    @Test func aListThatBreaksLeavesTheQuestionAsItIs() throws {
        let (phone, model, _, _) = try twoWaiting()
        model.start(.renewal)
        model.takeItOut()
        let asked = try #require(model.question)
        try Data("{ not a list".utf8).write(to: phone.adds.file)
        model.keepIt()
        #expect(model.question == asked && model.screens == [.question])
        #expect(model.lastError?.message == AddMachineCopy.waitingUnreadable)
    }

    /// Up to the entered words of a new machine, with "studio" to be taken out.
    private func compared(_ identity: String) throws -> (Phone, CeremonyModel, WaitingMachine) {
        let phone = Phone()
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.newMachine(nil))
        model.takeItOut()
        model.takeIdentity(identity)
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        try #require(model.newMachine.without == [studio.uuid] && model.lastError == nil)
        return (phone, model, studio)
    }

    @Test func aMachineThatJoinedDuringTheComparisonStaysInTheMesh() throws {
        let (phone, model, studio) = try compared(line(3, name: "laptop"))
        let list = try Data(contentsOf: phone.adds.file)
        try Data("{ not a list".utf8).write(to: phone.adds.file)
        model.addMachine()
        #expect(model.request == nil && model.newMachine.without == [studio.uuid])
        #expect(model.lastError?.message == AddMachineCopy.waitingUnreadable)
        try list.write(to: phone.adds.file)

        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.addMachine()
        #expect(model.screens == [.newMachine, .review])
        #expect(model.request?.existing.map(\.uuid) == [desk, studio.uuid])
    }

    /// Its keys were free only as long as it was to be taken out.
    @Test func aKeyOfAMachineThatJoinedDuringTheComparisonIsRefused() throws {
        let (phone, model, studio) = try compared(
            line(1, name: "laptop").replacingOccurrences(of: publicKey(2), with: publicKey(9)))
        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.addMachine()
        #expect(model.request == nil && model.screens == [.newMachine])
        #expect(model.lastError?.message == "This machine is in your mesh already, as studio.")
    }

    /// A phone with "studio" waiting, and the open review of a renewal without it.
    private func leavingOutStudio() throws -> (Phone, CeremonyModel, WaitingMachine) {
        let phone = Phone()
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.renewal)
        model.takeItOut()
        try #require(model.screens == [.review] && model.request?.existing.map(\.uuid) == [desk])
        return (phone, model, studio)
    }

    /// The review was closed without signing, and the request stayed open.
    @Test func aMachineThatJoinedSinceTheReviewIsNotSignedOut() throws {
        let (phone, model, studio) = try leavingOutStudio()
        model.screens = [.finish(studio)]
        let shown = try phone.code(1, epoch: 4)
        #expect(model.enterCode(shown, for: studio) == .joined)
        model.screens = [.review]
        let signatures = phone.signer.signatures
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordsChangedSinceReview")
        #expect(phone.signer.signatures == signatures)
        #expect(try phone.store.load()?.members.map(\.name) == [desk, studio.uuid])
    }

    @Test func aMachineThatJoinedInAnotherWindowIsNotSignedOut() throws {
        let (phone, model, studio) = try leavingOutStudio()
        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordsChangedSinceReview")
        #expect(try phone.store.load()?.members.map(\.name) == [desk, studio.uuid])
    }

    /// Whether it joined cannot be told then.
    @Test func nobodyIsSignedOutWhileTheListCannotBeRead() throws {
        let (phone, model, studio) = try leavingOutStudio()
        try Data("{ not a list".utf8).write(to: phone.adds.file)
        model.approveAndSign()
        #expect(model.lastError?.message == AddMachineCopy.waitingUnreadable)
        #expect(try phone.store.load()?.members.map(\.name) == [desk, studio.uuid])
    }

    /// Its keys are free again in the same request. The review names it as their
    /// last holder, and closing without a signature is the prominent button.
    @Test(arguments: [publicKey(2), publicKey(9)])
    func aMachineTakenOutCanComeBackAtOnce(_ key: String) throws {
        let phone = Phone()
        let model = phone.start()
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.newMachine(nil))
        model.takeItOut()
        model.takeIdentity(
            line(1, name: "studio").replacingOccurrences(of: publicKey(2), with: key))
        #expect(model.lastError == nil && model.newMachine.identity != nil)
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.addMachine()
        #expect(model.request?.existing.map(\.uuid) == [desk] && model.request?.new.count == 1)
        let row = try #require(model.diff?.newMembers.first)
        if key == publicKey(2) {
            #expect(row.continuityOfUUID == studio.uuid)
        } else {
            #expect(row.readd?.uuid == studio.uuid && row.readd?.standing == .removedHere)
        }
        #expect(!ApprovalChange.list(model.diff, nil).contains(where: model.warnsOfSender))
        #expect(model.closeStandsOut)
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(model.waiting.count == 1 && model.waiting.first?.uuid != studio.uuid)
    }

    /// It may have been taken out because it was lost: the review names its
    /// last holder, and closing without a signature is the prominent button,
    /// though the request has no sender to ask.
    @Test func aMachineTakenOutEarlierStillBringsTheCaution() throws {
        let phone = Phone()
        let model = phone.start()
        try phone.review(1, name: "studio", on: model)
        #expect(!model.closeStandsOut)
        model.approveAndSign()
        try #require(model.lastError == nil)
        model.start(.renewal)
        model.takeItOut()
        model.approveAndSign()
        try #require(model.lastError == nil && model.waiting.isEmpty)

        try phone.review(1, name: "studio", on: model)
        #expect(model.origin == .thisPhone)
        let change = try #require(ApprovalChange.list(model.diff, nil).first)
        let row = try #require(model.diff?.newMembers.first)
        let holder = try #require(row.readd)
        #expect(change == .newMember(row) && holder.standing == .removedEarlier)
        #expect(
            ApprovalShortCopy.holderLine(
                model.displayName(holder), holder, in: .endpoint, key: row.keyChange)
                == "Same endpoint as studio, removed earlier · key unchanged")
        #expect(!model.warnsOfSender(change))
        #expect(model.closeStandsOut)
    }
}

/// The refusal of the builds that can add the relay (owed release-readiness/t14/10).
@MainActor
struct RequestFileRuleTests {
    private func request(
        endpoint: String = publicKey(11), key: String? = publicKey(12), adds: Bool = false,
        relays: [CeremonyRequest.Relay] = [relay]
    ) -> CeremonyRequest {
        CeremonyRequest(
            version: 5, ceremonyID: "from-a-computer", installedEpoch: 3,
            existing: [.init(uuid: desk, endpointIDHex: endpoint, capabilityPubkeyHex: key)],
            new: adds
                ? [.init(endpointIDHex: publicKey(1), capabilityPubkeyHex: publicKey(2))] : [],
            relays: relays)
    }

    @Test func itRefusesKeysThatNobodyCompared() {
        let record = record()
        #expect(throws: RequestFileRule.Refusal.addsAMachine) {
            try RequestFileRule.check(request(adds: true), against: record)
        }
        for changed in [
            request(endpoint: publicKey(21)), request(key: publicKey(22)), request(key: nil),
        ] {
            #expect(throws: RequestFileRule.Refusal.changesKeys("desk")) {
                try RequestFileRule.check(changed, against: record)
            }
        }
        #expect(throws: Never.self) {
            try RequestFileRule.check(request(), against: record)
            try RequestFileRule.check(request(key: publicKey(12).uppercased()), against: record)
            try RequestFileRule.check(request(relays: []), against: record)
        }
    }

    /// An identity reset is the only way left to sign then. A file that names
    /// members cannot be signed there, and is told so at once.
    @Test func withoutAMemberListOnlyAnAllNewFileIsTaken() {
        let allNew = CeremonyRequest(
            version: 5, ceremonyID: "from-a-computer", installedEpoch: 3, existing: [],
            new: [.init(endpointIDHex: publicKey(1), capabilityPubkeyHex: publicKey(2))],
            relays: [])
        #expect(throws: Never.self) { try RequestFileRule.check(allNew, against: nil) }
        for named in [request(), request(adds: true)] {
            #expect(throws: CeremonyError.existingMembersWithoutBaseline) {
                try RequestFileRule.check(named, against: nil)
            }
        }
        // A new root is no such phone: its list is there and empty.
        #expect(throws: RequestFileRule.Refusal.addsAMachine) {
            try RequestFileRule.check(
                allNew, against: record(epoch: 0, members: false, relays: []))
        }
    }

    /// This suite runs the production app, which offers no relay.
    @Test func onlyABuildThatCanAddTheRelayRefuses() {
        #expect(ProxenosRelay.offered == nil)
        let production = Phone().start(relay: .offered)
        production.openFromFile(request(adds: true))
        #expect(production.screens == [.review] && production.lastError == nil)

        let beta = Phone().start(relay: .madeUp)
        beta.openFromFile(request(adds: true))
        #expect(beta.screens.isEmpty && beta.request == nil)
        #expect(
            beta.lastError?.message
                == RequestFileRule.Refusal.addsAMachine.errorDescription)
        beta.lastError = nil
        beta.openFromFile(request(relays: []))
        #expect(beta.screens == [.review] && beta.lastError == nil)
    }
}

/// The sentences as they were approved (rr-operator-3354, rr-operator-3476): a
/// quiet edit fails here.
@MainActor
struct AddMachineCopyTests {
    @Test func theSentencesAreTheApprovedOnes() {
        let copy = AddMachineCopy.self
        let list = "snapshot-3.bin"
        for (shown, approved) in [
            (copy.title, "Add a machine"),
            (
                copy.explanation,
                "Takes a new machine into your mesh. You compare eight words with it, then sign."
            ),
            (copy.waiting("studio"), "studio · waiting for its join code"),
            (
                copy.runIdentity.plain,
                "On the new machine, stop the Proxenos daemon and run proxd identity."
            ),
            (
                copy.whereProxdIs,
                "If the command isn't found, the guide \"Adding a machine\" shows where proxd is."
            ),
            (
                copy.bringIdentity,
                "It prints one line, the machine's identity, and saves it as the file identity.proxid. Bring one of them to this phone, for example by mail or as a message."
            ),
            (
                copy.identityIsPublic,
                "The identity holds two public keys and the machine's name, nothing secret."
            ),
            (copy.chooseFile, "Choose the file"),
            (copy.compareTitle, "Compare the words"),
            (
                copy.compare,
                "The machine shows eight words under its identity. Enter them here in the same order."
            ),
            (
                copy.readOnTheMachine,
                "Read them on the machine itself, not in the message that brought the identity."
            ),
            (copy.wordNumber(3, of: 8), "Word 3 of 8"),
            (copy.firstLetters, "First letters"),
            (copy.deleteLast, "Delete the last word"),
            (copy.match, "The words match."),
            (
                copy.noMatch,
                "The words don't match, so nothing was added. Either a word is wrong, or this identity is not the one your machine shows."
            ),
            (copy.enterAgain, "Enter the words again"),
            (copy.useAnother, "Use another identity"),
            (copy.name, "Name"),
            (
                copy.nameIsLocal,
                "The machine proposed this name. You can change it; it stays on this phone."
            ),
            (copy.review, "Review and sign"),
            (copy.words("ack-alabama"), "Words: ack-alabama"),
            (
                copy.withoutRelay,
                "Without a relay, your machines reach each other only on the same network."
            ),
            (copy.finish("studio"), "Finish on studio"),
            (copy.send("studio"), "Send the join files to studio."),
            (copy.shareFiles, "Share the files"),
            (copy.shareText, "Share as text"),
            (
                copy.filesArePublic,
                "They hold your root's public key and the list of your machines, no secret. A mail or message service can keep a copy."
            ),
            (
                copy.joinWithFiles("studio", listName: list).plain,
                "On studio, run proxd join root-pub.sec1 snapshot-3.bin with the two files."
            ),
            (copy.joinWithText.plain, "Or run proxd join - and paste the text."),
            (copy.typeCharacters, "It asks for 16 characters. Type these:"),
            (
                copy.neverSend,
                "Read them from this screen. Never send them: they prove to the machine that the files came from you."
            ),
            (
                copy.config("studio"),
                "If proxd join tells you to do something else first, do that. If studio prints lines for its config.toml, add them. Then start the Proxenos daemon."
            ),
            (
                copy.configWithRelay("studio"),
                "If proxd join tells you to do something else first, do that. If studio prints lines for its config.toml, add them. Take the values to fill in, and any subscription lines, from what your relay's operator gives you. Then start the Proxenos daemon."
            ),
            (
                copy.configOnOthers("studio"),
                "Your mesh has no relay: also add the entry that studio prints for itself to config.toml on each of your other machines. Then restart the Proxenos daemon there."
            ),
            (
                copy.listOnOthers("studio", listName: list),
                "Your other machines don't know studio yet. On one of them, copy snapshot-3.bin over the member list it uses now (snapshot.bin in the mesh folder). The others take it from there."
            ),
            (copy.enterCode("studio"), "studio also shows a join code. Enter it here."),
            (copy.joinCode, "Join code"),
            (copy.joined("studio"), "studio has joined."),
            (
                copy.wrongCode("studio"),
                "This is not the join code of studio. Check it on the machine."
            ),
            (copy.later, "Later"),
            (copy.question("studio"), "Did studio join?"),
            (
                copy.neverEntered("studio"),
                "You signed studio into your mesh, but its join code was never entered here."
            ),
            (copy.enterItsCode, "Enter its join code"),
            (copy.keepIt, "Keep it"),
            (
                copy.keepItMeans,
                "It stays in your mesh. You will be asked again before the next request."
            ),
            (copy.takeItOut, "Take it out"),
            (
                copy.takeItOutMeans,
                "The next list you sign leaves it out. If it did join, it loses its place in your mesh."
            ),
            (
                copy.waitingUnreadable,
                "The list of machines that wait for their join code can't be read, so no machine can be added. Start a new list: the old one stays on this phone, but nothing here asks about its machines any more."
            ),
            (copy.startNewList, "Start a new list"),
            (
                copy.waitingNotSaved,
                "Nothing was signed, because this phone could not save its list of waiting machines. If its storage is full, free some space, then try again."
            ),
            (
                copy.fileUnreadable,
                "This file could not be opened. Save it to Files on this phone and choose it there."
            ),
            (
                copy.cannotCheck("studio"),
                "This phone can't check the code now, because it can't read the files of the newest list it signed. Compare the code with the one on studio. If it is the same, close the app, open it again and type the code once more."
            ),
            (
                copy.noFiles("studio"),
                "The join files of studio are not on this phone any more. Tap \"Renew certificates\" and sign: that makes new ones. If the phone asks whether studio joined, tap \"Keep it\"."
            ),
            (
                RequestFileRule.Refusal.addsAMachine.errorDescription,
                "This request adds a machine. Use \"Add a machine\" instead, so that you can compare its words."
            ),
            (
                RequestFileRule.Refusal.changesKeys("studio").errorDescription,
                "This request changes the keys of studio, and nobody has compared them with the machine."
            ),
        ] as [(String?, String)] {
            #expect(shown == approved)
        }
    }

    /// A name stands in sentences with commands in them: it is never markup.
    @Test func aNameIsNeverReadAsMarkup() {
        let name = "[studio](https://example.net) *a* `b`"
        let sentence = AddMachineCopy.joinWithFiles(name, listName: "snapshot-3.bin")
        // Once per drawing pass.
        #expect(Set(drawnLengths(of: sentence.text)) == [sentence.plain.count])
        #expect(sentence.plain.hasPrefix("On \(name), run "))
    }

    /// The review shows the eight words and, without a relay, what that means.
    @Test func theReviewShowsTheWordsAndWhatNoRelayMeans() throws {
        func review(_ relays: [CeremonyRequest.Relay]) throws -> ([DrawnText], CeremonyModel) {
            let phone = Phone(record(relays: relays))
            let model = phone.start()
            try phone.review(1, name: "studio", on: model)
            return (drawnTexts(of: ApprovalRows(model: model)), model)
        }
        let (alone, model) = try review([])
        let words = try #require(model.newMachine.identity).words.joined(separator: "-")
        let wordsLine = try #require(
            drawnTexts(of: Text(verbatim: "Words: \(words)").font(.footnote.monospaced())).first)
        let noRelay = try #require(
            drawnTexts(of: Text(verbatim: AddMachineCopy.withoutRelay).font(.footnote)).first)
        #expect(alone.contains(wordsLine) && alone.contains(noRelay))
        let (withRelay, _) = try review([relay])
        #expect(withRelay.contains(wordsLine) && !withRelay.contains(noRelay))
    }
}
