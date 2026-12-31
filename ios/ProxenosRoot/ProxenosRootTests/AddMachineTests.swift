// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// "Add a machine", the parts without a screen: the identity and its words, the
// request made from it, what the machine gets back, its join code, and the list
// of the machines that have not shown one.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

/// A vector file that proxd's own tests read too.
private func shared<T: Decodable>(_ name: String, as type: T.Type) throws -> T {
    let dir = URL(fileURLWithPath: try #require(vectorsDir))
        .appendingPathComponent("../../../proxenos-daemon/tests/vectors")
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try decoder.decode(
        type, from: try Data(contentsOf: dir.appendingPathComponent(name).standardizedFileURL))
}

private struct PhoneVectors: Decodable {
    struct Identity: Decodable {
        let name, endpointIdHex, capabilityPubkeyHex, line, words: String
    }
    struct Block: Decodable {
        let rootPubHex, snapshotHex, text: String
        let coordinatorIdHex, coordinatorRelayUrl: String?
    }
    let identities: [Identity]
    let block, blockWithCoordinator: Block
}

private struct CodeVectors: Decodable {
    struct Vector: Decodable { let name, snapshotHex, endpointIdHex, code: String }
    let vectors: [Vector]
}

private func publicKey(_ seed: UInt8) -> String {
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

private func line(endpoint: String, key: String?, name: String = "studio") -> Data {
    let keyField = key.map { #","capability_pubkey":"\#($0)""# } ?? ""
    return Data(#"{"endpoint_id":"\#(endpoint)"\#(keyField),"proposed_petname":"\#(name)"}"#.utf8)
}

private func machine(_ seed: UInt8 = 1) throws -> MachineIdentity {
    try MachineIdentity(line(endpoint: publicKey(seed), key: publicKey(seed + 1)))
}

private func compared(_ machine: MachineIdentity) throws -> MachineIdentity.Compared {
    try #require(machine.compare(entered: machine.words))
}

private let desk = fixtureUUID("desk")
private let laptop = fixtureUUID("laptop")
private let relay = CeremonyRequest.Relay(name: "home", url: "https://relay.example.net")

private func record(
    epoch: UInt64 = 3, members: [CeremonyRequest.Member]? = nil,
    relays: [CeremonyRequest.Relay]? = [relay]
) -> Baseline {
    Baseline(
        lastSignedEpoch: epoch,
        members: members ?? [
            .init(name: desk, endpointIDHex: publicKey(11), capabilityPubkeyHex: publicKey(12)),
            .init(name: laptop, endpointIDHex: publicKey(13), capabilityPubkeyHex: publicKey(14)),
        ],
        signedRequestDigests: [:], relays: relays, petnames: [desk: "desk"])
}

private func records(_ baseline: Baseline?) throws -> CeremonyEngine.StoredRecords {
    try CeremonyEngine.StoredRecords(
        in: baseline.map { AnchorBackedBaselineStore.healthy($0) } ?? AnchorBackedBaselineStore())
}

@MainActor
struct MachineIdentityTests {
    @Test(.enabled(if: vectorsDir != nil))
    func theLineThatProxdPrintsIsTakenWithItsWords() throws {
        let identities = try shared("join-phone-v1.json", as: PhoneVectors.self).identities
        #expect(identities.count >= 2)
        for vector in identities {
            // As pasted from a terminal, with the end of the line.
            let identity = try MachineIdentity(Data((vector.line + "\n").utf8))
            #expect(identity.entry.endpointIDHex == vector.endpointIdHex)
            #expect(identity.entry.capabilityPubkeyHex == vector.capabilityPubkeyHex)
            #expect(identity.entry.proposedPetname == vector.name)
            #expect(identity.words.joined(separator: "-") == vector.words)
        }
    }

    @Test func whatIsNoIdentityIsRefused() {
        let good = line(endpoint: publicKey(1), key: publicKey(2))
        let long = good + Data(repeating: UInt8(ascii: " "), count: MachineIdentity.maxBytes)
        let member = Data(
            (#"{"uuid":"\#(desk)","endpoint_id":"\#(publicKey(1))","#
                + #""capability_pubkey":"\#(publicKey(2))"}"#).utf8)
        for text in [Data(), Data("hello".utf8), Data("[]".utf8), Data("{}".utf8), member, long] {
            #expect(throws: AddMachineRefusal.notAnIdentity) { try MachineIdentity(text) }
        }
        #expect(throws: Never.self) { try MachineIdentity(good) }
    }

    @Test func anIdentityWithoutTwoWholeKeysIsDamaged() {
        let key = publicKey(1)
        for text in [
            line(endpoint: key, key: nil), line(endpoint: key, key: ""),
            line(endpoint: key, key: key),
            line(endpoint: String(key.dropLast(2)), key: publicKey(2)),
            line(endpoint: key, key: String(publicKey(2).dropLast())),
        ] {
            #expect(throws: AddMachineRefusal.damaged) { try MachineIdentity(text) }
        }
    }

    /// Else the request would refuse it, after all eight words were entered.
    @Test func aNameThatNoRequestTakesIsRefusedAtOnce() {
        for name in ["", "  ", String(repeating: "x", count: 65), "stu\u{200B}dio"] {
            #expect(throws: AddMachineRefusal.damaged) {
                try MachineIdentity(line(endpoint: publicKey(1), key: publicKey(2), name: name))
            }
        }
        #expect(throws: Never.self) {
            try MachineIdentity(
                line(
                    endpoint: publicKey(1), key: publicKey(2),
                    name: String(repeating: "x", count: 64)))
        }
    }

    @Test func aFilePastTheBoundIsRefused() throws {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(UUID().uuidString).proxid")
        let good = line(endpoint: publicKey(1), key: publicKey(2))
        try good.write(to: file)
        #expect(try MachineIdentity(file: file) == MachineIdentity(good))
        // An identity at its start does not save a file that goes on.
        try (good + Data(repeating: UInt8(ascii: "\n"), count: MachineIdentity.maxBytes))
            .write(to: file)
        #expect(throws: AddMachineRefusal.notAnIdentity) { try MachineIdentity(file: file) }
        try Data().write(to: file)
        #expect(throws: AddMachineRefusal.notAnIdentity) { try MachineIdentity(file: file) }
        #expect(throws: AddMachineRefusal.unreadableFile) {
            try MachineIdentity(file: file.appendingPathExtension("absent"))
        }
    }

    @Test func onlyAllEightWordsInOrderMatch() throws {
        let studio = try machine()
        #expect(studio.words.count == 8)
        #expect(studio.compare(entered: studio.words)?.identity == studio)
        for position in studio.words.indices {
            var wrong = studio.words
            wrong[position] = wrong[position] == "zulu" ? "ack" : "zulu"
            #expect(studio.compare(entered: wrong) == nil)
        }
        #expect(studio.compare(entered: studio.words.dropLast()) == nil)
        #expect(studio.compare(entered: studio.words + ["ack"]) == nil)
        #expect(studio.compare(entered: studio.words.reversed()) == nil)
    }

    @Test func theWordsOfOneMachineDoNotMatchAnother() throws {
        let (one, other) = (try machine(1), try machine(3))
        #expect(other.compare(entered: one.words) == nil)
        // A swapped key alone changes the words.
        let swapped = try MachineIdentity(line(endpoint: publicKey(1), key: publicKey(4)))
        #expect(swapped.compare(entered: one.words) == nil)
    }
}

@MainActor
struct AddMachineRequestTests {
    @Test func itAddsTheOneMachineAndChangesNothingElse() throws {
        let new = try compared(machine())
        let request = try new.request(
            named: "studio", from: records(record()), rootExists: true)
        #expect(request.new == [new.identity.entry])
        #expect(request.existing.map(\.uuid) == [desk, laptop])
        #expect(request.existing.map(\.endpointIDHex) == [publicKey(11), publicKey(13)])
        #expect(request.existing.map(\.capabilityPubkeyHex) == [publicKey(12), publicKey(14)])
        #expect(request.relays == [relay])
        #expect(request.grants == .none)
        #expect(request.installedEpoch == 3)
        let again = try new.request(
            named: "studio", from: records(record()), rootExists: true)
        #expect(again.ceremonyID != request.ceremonyID)
    }

    @Test func aNewRootTakesItsFirstMachineWithoutARelay() throws {
        let fresh = Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:])
        let request = try compared(machine()).request(
            named: "studio", from: records(fresh), rootExists: true)
        #expect(request.existing.isEmpty && request.new.count == 1)
        #expect(request.relays == [])
    }

    @Test func aMachineThatNeverJoinedCanBeLeftOut() throws {
        let request = try compared(machine()).request(
            named: "studio", from: records(record()), rootExists: true, without: [laptop])
        #expect(request.existing.map(\.uuid) == [desk])
        let renewal = try Renewal.request(
            from: records(record()), rootExists: true, without: [laptop])
        #expect(renewal.existing.map(\.uuid) == [desk] && renewal.new.isEmpty)
        #expect(throws: Renewal.Refusal.takesOutAll) {
            try Renewal.request(
                from: records(record()), rootExists: true, without: [desk, laptop])
        }
    }

    @Test func itRefusesWhatThisPhoneCannotSign() throws {
        func refusal(
            _ baseline: Baseline?, rootExists: Bool = true, _ machine: MachineIdentity
        ) throws -> AddMachineRefusal? {
            let stored = try records(baseline)
            // Any other error is a failure of the test, never "no refusal".
            func refused(_ body: () throws -> Void) -> AddMachineRefusal? {
                do {
                    try body()
                } catch let refusal as AddMachineRefusal {
                    return refusal
                } catch {
                    Issue.record(error)
                }
                return nil
            }
            // The early check and the request itself say the same.
            let early = refused {
                try machine.check(against: stored, rootExists: rootExists)
            }
            let late = refused {
                _ = try compared(machine).request(
                    named: "studio", from: stored, rootExists: rootExists)
            }
            #expect(early == late)
            return early
        }
        let new = try machine()
        #expect(try refusal(record(), new) == nil)
        #expect(try refusal(record(), rootExists: false, new) == .noRoot)
        #expect(try refusal(nil, new) == .noMemberList)
        #expect(try refusal(record(relays: nil), new) == .noRelayList)
        // Any key of a member, in either place, with or without a name.
        for (endpoint, key, name) in [
            (publicKey(11), publicKey(2), "desk"), (publicKey(1), publicKey(12), "desk"),
            (publicKey(12), publicKey(2), "desk"),
            (publicKey(1), publicKey(11).uppercased(), "desk"),
            (publicKey(13), publicKey(14), MemberRow.identityDetail(laptop)),
        ] {
            let known = try MachineIdentity(line(endpoint: endpoint, key: key))
            #expect(try refusal(record(), known) == .inTheMesh(name))
        }
        let back = try MachineIdentity(line(endpoint: publicKey(13), key: publicKey(14)))
        #expect(throws: Never.self) {
            try back.check(against: records(record()), rootExists: true, without: [laptop])
        }
    }
}

@MainActor
struct JoinFilesTests {
    @Test(.enabled(if: vectorsDir != nil))
    func theTextIsTheOneThatProxdReads() throws {
        let block = try shared("join-phone-v1.json", as: PhoneVectors.self).block
        let files = JoinFiles(
            rootPublicKey: try #require(Data(hexString: block.rootPubHex)),
            list: try #require(Data(hexString: block.snapshotHex)))
        #expect(files.text() == block.text)
    }

    /// The join file of a mesh with the managed relay, byte for byte.
    @Test(.enabled(if: vectorsDir != nil))
    func theTextWithTheCoordinatorIsTheOneThatProxdReads() throws {
        let block = try shared("join-phone-v1.json", as: PhoneVectors.self).blockWithCoordinator
        let files = JoinFiles(
            rootPublicKey: try #require(Data(hexString: block.rootPubHex)),
            list: try #require(Data(hexString: block.snapshotHex)))
        let named = ProxenosRelay(
            relay: .init(name: "any", url: try #require(block.coordinatorRelayUrl)),
            coordinatorIDHex: try #require(block.coordinatorIdHex))
        #expect(files.text(naming: named) == block.text)
    }

    @Test func theFingerprintIsNotInWhatIsShared() {
        let root = Data([4] + (0..<64).map { UInt8($0) })
        let shown = RootFingerprint.short(x963: root)
        let text = JoinFiles(rootPublicKey: root, list: Data("list".utf8)).text()
        for form in [shown, shown.replacingOccurrences(of: " ", with: "")] {
            #expect(!text.lowercased().contains(form.lowercased()))
        }
    }

    @Test(.enabled(if: vectorsDir != nil))
    func theCodeIsTheOneThatTheMachineShows() throws {
        let vectors = try shared("join-code-v1.json", as: CodeVectors.self).vectors
        #expect(vectors.count >= 4)
        for vector in vectors {
            let code = JoinCode.code(
                list: try #require(Data(hexString: vector.snapshotHex)),
                endpointID: try #require(Data(hexString: vector.endpointIdHex)))
            #expect(code == vector.code, "\(vector.name)")
        }
    }

    @Test func aTypedCodeIsReadAsItIsShown() {
        for typed in ["0AB1 C2D3", " 0ab1c2d3 ", "OABI-C2D3", "oabl c2d3\n"] {
            #expect(JoinCode.normalized(typed) == "0AB1 C2D3")
        }
        #expect(JoinCode.normalized("0AB1 C2D") != "0AB1 C2D3")
        #expect(JoinCode.normalized("0AB1 C2D34") != "0AB1 C2D3")
    }
}

@MainActor
struct PendingAddsTests {
    private let folder = FileManager.default.temporaryDirectory
        .appendingPathComponent("pending-\(UUID().uuidString)", isDirectory: true)
    private var adds: PendingAdds {
        PendingAdds(file: folder.appendingPathComponent("PendingAdds.json"))
    }
    private var laptopAdd: PendingAdd {
        PendingAdd(uuid: laptop, name: "laptop", endpointIDHex: publicKey(13), epoch: 3)
    }

    private let ownRoot = Data([4])

    private func export(
        _ epoch: UInt64, list: String, root: Data = Data([4])
    ) throws -> SignedExport {
        let at = folder.appendingPathComponent("epoch-\(epoch)", isDirectory: true)
        try FileManager.default.createDirectory(at: at, withIntermediateDirectories: true)
        let files = [("root-pub.sec1", root), ("snapshot-\(epoch).bin", Data(list.utf8))]
        return SignedExport(
            epoch: epoch,
            urls: try files.map { name, bytes in
                let url = at.appendingPathComponent(name)
                try bytes.write(to: url)
                return url
            })
    }

    private func code(_ list: String, key: UInt8 = 13) throws -> String {
        JoinCode.code(
            list: Data(list.utf8), endpointID: try #require(Data(hexString: publicKey(key))))
    }

    @Test func anyListSignedSinceTheAddGivesACodeThatCounts() throws {
        #expect(try adds.all().isEmpty)
        try adds.add(laptopAdd)
        let exports = [
            try export(4, list: "four"), try export(3, list: "three"), try export(2, list: "two"),
        ]
        try adds.settle(records(record(epoch: 4)), root: ownRoot, exports: exports)
        let waiting = try #require(try adds.all().first)
        let (three, four, two) = (try code("three"), try code("four"), try code("two"))
        #expect(waiting.accepts(three) && waiting.accepts(four))
        #expect(waiting.accepts(four.lowercased()))
        // A list from before the add, and another machine's code.
        #expect(!waiting.accepts(two))
        #expect(
            !waiting.accepts(
                JoinCode.code(list: Data("four".utf8), endpointID: Data(repeating: 9, count: 32))))
        // They still count when the files are gone.
        try adds.settle(records(record(epoch: 4)), root: ownRoot, exports: [])
        #expect(try adds.all() == [waiting])
        try adds.remove(laptop)
        #expect(try adds.all().isEmpty)
    }

    /// A new phone that came from a backup holds the lists of the phone before
    /// it, signed by another root. They give no code, and their places are free
    /// when this root signs those epochs.
    @Test func anotherRootsListsGiveNoCode() throws {
        try adds.add(laptopAdd)
        let (three, four) = (try code("three"), try code("four"))
        let own = try export(3, list: "three")
        let old = try export(4, list: "old four", root: Data([5]))
        try adds.settle(records(record()), root: ownRoot, exports: [old, own])
        #expect(try adds.all().first?.codes == [3: three])
        let next = try export(4, list: "four")
        try adds.settle(records(record(epoch: 4)), root: ownRoot, exports: [next, own])
        #expect(try adds.all().first?.codes == [3: three, 4: four])
    }

    @Test func withoutTheRootsKeyTheCodesWait() throws {
        try adds.add(laptopAdd)
        let three = try code("three")
        let exports = [try export(3, list: "three")]
        try adds.settle(records(record()), root: nil, exports: exports)
        #expect(try adds.all() == [laptopAdd])
        try adds.settle(records(record()), root: ownRoot, exports: exports)
        #expect(try adds.all().first?.codes == [3: three])
    }

    /// A request from a file can give a machine a new key under the same id. The
    /// codes noted for the old key count no longer.
    @Test func theCodeIsForTheKeyOnRecord() throws {
        try adds.add(laptopAdd)
        let list3 = try export(3, list: "three")
        try adds.settle(records(record()), root: ownRoot, exports: [list3])
        let old = try code("three")
        #expect(try adds.all().first?.codes == [3: old])
        let changed = record(
            epoch: 4,
            members: [
                .init(
                    name: laptop, endpointIDHex: publicKey(21), capabilityPubkeyHex: publicKey(14))
            ])
        let (three, four) = (try code("three", key: 21), try code("four", key: 21))
        try adds.settle(
            records(changed), root: ownRoot, exports: [export(4, list: "four"), list3])
        let waiting = try #require(try adds.all().first)
        #expect(!waiting.accepts(old))
        #expect(waiting.codes == [3: three, 4: four])
    }

    /// A new capability key alone changes no code: the machine is the same member
    /// and shows its code only once.
    @Test func aNewCapabilityKeyAloneLeavesTheCodes() throws {
        try adds.add(laptopAdd)
        let list3 = try export(3, list: "three")
        try adds.settle(records(record()), root: ownRoot, exports: [list3])
        let changed = record(
            epoch: 4,
            members: [
                .init(
                    name: laptop, endpointIDHex: publicKey(13), capabilityPubkeyHex: publicKey(22))
            ])
        try adds.settle(
            records(changed), root: ownRoot, exports: [export(4, list: "four"), list3])
        let waiting = try #require(try adds.all().first)
        let (three, four) = (try code("three"), try code("four"))
        #expect(waiting.accepts(three) && waiting.accepts(four))
    }

    /// The folder takes no file: the machine is not noted, and that is no list
    /// that cannot be read.
    @Test func aMachineThatCannotBeNotedIsToldApart() throws {
        let files = FileManager.default
        try files.createDirectory(at: folder, withIntermediateDirectories: true)
        try files.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
        defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path) }
        #expect(throws: PendingAdds.Failure.notSaved) { try adds.add(laptopAdd) }
    }

    /// Written before the signing. A stop of the app before the record is saved
    /// leaves an entry that nothing was signed for; a stop after it, a machine
    /// that must not be forgotten.
    @Test func aStopOfTheAppLosesNoSignedMachine() throws {
        let unsigned = PendingAdd(
            uuid: fixtureUUID("never"), name: "never", endpointIDHex: publicKey(1), epoch: 4)
        try adds.add(unsigned)
        try adds.add(laptopAdd)
        try adds.settle(records(record()), root: ownRoot, exports: [])
        #expect(try adds.all().map(\.uuid) == [laptop])
    }

    @Test func aMachineThatWasTakenOutWaitsNoLonger() throws {
        try adds.add(laptopAdd)
        try adds.settle(records(record(members: [])), root: ownRoot, exports: [])
        #expect(try adds.all().isEmpty)
    }

    @Test func withoutARecordNothingGoes() throws {
        try adds.add(laptopAdd)
        let three = try code("three")
        try adds.settle(records(nil), root: ownRoot, exports: [export(3, list: "three")])
        #expect(try adds.all().map(\.codes) == [[3: three]])
    }

    /// The record comes back from a backup, so this has to as well.
    @Test func aBackupHoldsTheList() throws {
        try adds.add(laptopAdd)
        for var url in [adds.file, folder] {
            url.removeAllCachedResourceValues()
            #expect(
                try url.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup
                    == false)
        }
    }

    @Test func aSecondTryAtTheSameSigningReplacesTheFirst() throws {
        try adds.add(laptopAdd)
        let renamed = PendingAdd(
            uuid: laptop, name: "travel", endpointIDHex: publicKey(13), epoch: 3)
        try adds.add(renamed)
        #expect(try adds.all() == [renamed])
    }

    @Test func aListThatReadsAgainIsNotPutAside() throws {
        try adds.add(laptopAdd)
        try adds.startOver()
        #expect(try adds.all() == [laptopAdd])
    }

    /// The look at the file itself fails: that says nothing about the list.
    @Test func aListThatCannotBeLookedAtIsNotEmpty() throws {
        try adds.add(laptopAdd)
        let files = FileManager.default
        try files.setAttributes([.posixPermissions: 0], ofItemAtPath: folder.path)
        defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path) }
        #expect(throws: PendingAdds.Failure.unreadable) { try adds.all() }
    }

    /// A list that cannot be read is never an empty one, and nothing writes over
    /// it before the person was told.
    @Test func anUnreadableListIsToldAndKept() throws {
        try adds.add(laptopAdd)
        let damaged = Data("{ not a list".utf8)
        try damaged.write(to: adds.file)
        #expect(throws: PendingAdds.Failure.unreadable) { try adds.all() }
        #expect(throws: PendingAdds.Failure.unreadable) { try adds.add(laptopAdd) }
        #expect(throws: PendingAdds.Failure.unreadable) { try adds.remove(laptop) }
        #expect(throws: PendingAdds.Failure.unreadable) {
            try adds.settle(records(record()), root: ownRoot, exports: [])
        }
        #expect(FileManager.default.contents(atPath: adds.file.path) == damaged)
        try adds.startOver()
        #expect(try adds.all().isEmpty)
        let left = try FileManager.default.contentsOfDirectory(atPath: folder.path)
        let kept = try #require(left.first { $0.contains("unreadable-") })
        #expect(
            FileManager.default.contents(atPath: folder.appendingPathComponent(kept).path)
                == damaged)
    }
}
