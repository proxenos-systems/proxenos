// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// "Add the managed relay" from the first screen to the machines that use it:
// what the request holds, what is refused, and what a machine is given
// afterwards. The suite runs the production app, which offers no relay, so each
// test brings one of its own.

import CryptoKit
import Foundation
import SwiftUI
import Testing

@testable import ProxenosRoot

private func publicKey(_ seed: UInt8) -> String {
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

extension ProxenosRelay {
    static let madeUp = ProxenosRelay(
        relay: .init(name: "test-1", url: "https://test-1.relay.example.net", region: "nowhere"),
        coordinatorIDHex: publicKey(31))

    /// Its coordinator as the record holds it.
    var member: CeremonyRequest.Member {
        .init(name: fixtureUUID("coord"), endpointIDHex: coordinatorIDHex)
    }
}

private let made = ProxenosRelay.madeUp
private let desk = fixtureUUID("desk")
private let deskMember = CeremonyRequest.Member(
    name: desk, endpointIDHex: publicKey(11), capabilityPubkeyHex: publicKey(12))
private let home = CeremonyRequest.Relay(name: "home", url: "https://relay.example.net")

private func record(
    epoch: UInt64 = 3, members: [CeremonyRequest.Member] = [deskMember],
    relays: [CeremonyRequest.Relay]? = [home]
) -> Baseline {
    Baseline(
        lastSignedEpoch: epoch, members: members, signedRequestDigests: [:], relays: relays,
        petnames: [desk: "desk"], keyHistory: .init(sinceEpoch: 1, entries: []))
}

private let newRoot = Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:])

private func records(_ baseline: Baseline?) throws -> CeremonyEngine.StoredRecords {
    try CeremonyEngine.StoredRecords(
        in: baseline.map { AnchorBackedBaselineStore.healthy($0) } ?? AnchorBackedBaselineStore())
}

@MainActor
struct RelayRequestTests {
    @Test func itAddsTheRelayAndItsCoordinatorAndKeepsTheRest() throws {
        let request = try made.request(from: records(record()), rootExists: true)
        #expect(request.existing.map(\.uuid) == [desk])
        #expect(request.existing.map(\.endpointIDHex) == [publicKey(11)])
        #expect(request.existing.map(\.capabilityPubkeyHex) == [publicKey(12)])
        #expect(request.relays == [home, made.relay])
        #expect(
            request.new == [
                .init(endpointIDHex: made.coordinatorIDHex, proposedPetname: "Managed relay")
            ])
        #expect(request.grants == .none && request.installedEpoch == 3)
    }

    @Test func aNewRootTakesTheRelayBeforeAnyMachine() throws {
        let request = try made.request(from: records(newRoot), rootExists: true)
        #expect(request.existing.isEmpty && request.new.count == 1)
        #expect(request.relays == [made.relay])
    }

    @Test func onlyWhatIsMissingIsAdded() throws {
        let noCoordinator = try made.request(
            from: records(record(relays: [home, made.relay])), rootExists: true)
        #expect(noCoordinator.relays == [home, made.relay] && noCoordinator.new.count == 1)
        // The relay under another name is the same relay.
        let renamed = CeremonyRequest.Relay(name: "mine", url: made.relay.url)
        let underAnotherName = try made.request(
            from: records(record(relays: [renamed])), rootExists: true)
        #expect(underAnotherName.relays == [renamed])
        let noRelay = try made.request(
            from: records(record(members: [deskMember, made.member])), rootExists: true)
        #expect(noRelay.relays == [home, made.relay] && noRelay.new.isEmpty)
        #expect(noRelay.existing.map(\.uuid) == [desk, made.member.name])
    }

    /// A request file can spell the address with a final "/". The decode takes it.
    @Test func theRelayIsTheSameWithAFinalSlash() throws {
        let slashed = CeremonyRequest.Relay(name: made.relay.name, url: made.relay.url + "/")
        #expect(made.isIn(record(members: [made.member], relays: [slashed])))
        let request = try made.request(
            from: records(record(relays: [slashed])), rootExists: true)
        #expect(request.relays == [slashed] && request.new.count == 1)
    }

    @Test func itRefusesWhatItCannotAdd() throws {
        func refusal(_ baseline: Baseline?, rootExists: Bool = true) throws
            -> ProxenosRelay.Refusal?
        {
            let stored = try records(baseline)
            do {
                _ = try made.request(from: stored, rootExists: rootExists)
            } catch let refusal as ProxenosRelay.Refusal {
                return refusal
            } catch {
                Issue.record(error)
            }
            return nil
        }
        #expect(try refusal(record()) == nil)
        #expect(try refusal(newRoot, rootExists: false) == .noRoot)
        #expect(try refusal(nil) == .noMemberList)
        #expect(try refusal(record(relays: nil)) == .noRelayList)
        #expect(
            try refusal(record(members: [deskMember, made.member], relays: [made.relay]))
                == .inTheMesh)
        let other = CeremonyRequest.Relay(name: made.relay.name, url: home.url)
        #expect(try refusal(record(relays: [other])) == .nameTaken("test-1"))
    }

    /// A member with the coordinator's id and a capability key is a machine.
    @Test func aCoordinatorHoldsNoCapabilityKey() {
        let machine = CeremonyRequest.Member(
            name: made.member.name, endpointIDHex: made.coordinatorIDHex,
            capabilityPubkeyHex: publicKey(12))
        #expect(!made.isIn(record(members: [machine], relays: [made.relay])))
        #expect(made.isIn(record(members: [made.member], relays: [made.relay])))
        #expect(!made.isIn(record(members: [made.member])))
        #expect(!made.isIn(nil))
    }
}

@MainActor
struct RelayAddTests {
    /// From the first screen to the open review.
    private func review(_ model: CeremonyModel) throws {
        model.start(.relay)
        try #require(model.screens == [.relay(without: [])] && model.request == nil)
        model.addRelay(without: [])
        try #require(model.screens == [.relay(without: []), .review] && model.lastError == nil)
    }

    private func add(_ model: CeremonyModel) throws {
        try review(model)
        model.approveAndSign()
        try #require(model.lastError == nil)
    }

    /// The taught way: the relay, then the first machine, which gets one file
    /// that names the coordinator.
    @Test func aNewRootGetsTheRelayAndThenItsFirstMachine() throws {
        let phone = Phone(newRoot)
        let model = phone.start(relay: made)
        #expect(!model.usesRelay)
        try review(model)
        #expect(model.origin == .thisPhone && !model.closeStandsOut)
        #expect(!ApprovalChange.list(model.diff, nil).contains(where: model.warnsOfSender))
        model.approveAndSign()
        #expect(model.lastError == nil && model.screens == [.connect])
        #expect(model.usesRelay && model.toConnect == nil)
        // The coordinator never shows a code.
        #expect(model.waiting.isEmpty)
        #expect(try phone.adds.all().isEmpty)

        let studio = try phone.add(1, name: "studio", on: model)
        #expect(model.screens == [.finish(studio)])
        #expect(!studio.meshHasOthers && studio.meshHasRelay)
        #expect(
            FinishRows.Step.list(for: studio) == [.send, .run, .characters, .start, .code])
        let files = try #require(studio.files)
        let file = try #require(files.joinFile)
        #expect(file.text == files.text)
        #expect(
            file.text.hasSuffix("\ncoordinator \(made.coordinatorIDHex) \(made.relay.url)\n"))
        #expect(file.name.hasPrefix("mesh-join-2-"))
        let export = try #require(phone.files.exports().first { $0.epoch == 2 })
        #expect(file.text == (try #require(JoinFiles(export))).text(naming: made))
    }

    /// Whoever takes the relay first has no machine to connect by hand, also once
    /// the first one has joined.
    @Test func aMachineAddedAfterTheRelayIsNotConnectedByHand() throws {
        let phone = Phone(newRoot)
        let model = phone.start(relay: made)
        try add(model)
        #expect(!model.meshHasMachines)
        let studio = try phone.add(1, name: "studio", on: model)
        #expect(model.toConnect == nil && model.meshHasMachines)
        let code = try phone.code(1, epoch: 2)
        #expect(model.enterCode(code, for: studio) == .joined)
        #expect(model.waiting.isEmpty && model.toConnect == nil)
        #expect(phone.start(relay: made).toConnect == nil)
    }

    /// The 16 characters vouch for one file here, and for two with any other relay.
    @Test func theCharactersVouchForTheFilesThatThereAre() throws {
        for (before, one) in [(newRoot, true), (record(), false)] {
            let phone = Phone(before)
            let model = phone.start(relay: made)
            if one { try add(model) }
            let studio = try phone.add(1, name: "studio", on: model)
            #expect((studio.files?.joinFile != nil) == one)
            let drawn = drawnTexts(
                of: FinishRows(
                    machine: studio, othersToConnect: false, check: { _ in nil }, later: {}))
            for (sentence, shown) in [
                (RelayCopy.neverSend, one), (AddMachineCopy.neverSend, !one),
            ] {
                let line = try #require(drawnTexts(of: Note(sentence).copiedByHand()).first)
                #expect(drawn.contains(line) == shown)
            }
        }
    }

    /// Machines from before the relay do not find it by themselves.
    @Test func machinesFromBeforeTheRelayAreConnectedByHand() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        try add(model)
        #expect(model.screens == [.connect] && model.waiting.isEmpty)
        let files = try #require(model.toConnect?.files)
        #expect(files.listName == "snapshot-4.bin")
        #expect(files.joinFile?.text.contains("coordinator \(made.coordinatorIDHex)") == true)
        // The way back to it, after a new start too.
        #expect(phone.start(relay: made).toConnect == model.toConnect)
        let unreadable = phone.start(relay: made, readsKey: false)
        #expect(unreadable.toConnect == .init(files: nil))
        // A renewal keeps the relay and the note.
        model.start(.renewal)
        model.approveAndSign()
        #expect(model.lastError == nil && model.toConnect != nil)
    }

    /// Its own last steps are the right ones while it waits, and the page asks for
    /// no first machine beside it. Its code can be that of a list from before the
    /// relay, so it counts once it has joined.
    @Test func aMachineThatWaitsIsConnectedByItsOwnSteps() throws {
        let phone = Phone(record(members: [], relays: []))
        let model = phone.start(relay: made)
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.relay)
        model.keepIt()
        model.addRelay(without: [])
        model.approveAndSign()
        #expect(model.lastError == nil && model.screens == [.connect])
        #expect(model.waiting.map(\.uuid) == [studio.uuid])
        #expect(model.toConnect == nil && model.meshHasMachines)
        let code = try phone.code(1, epoch: 4)
        #expect(model.enterCode(code, for: studio) == .joined)
        #expect(model.toConnect != nil)
    }

    /// Whether the page points to the older machine that waits.
    private func pointsToIt(_ model: CeremonyModel) throws -> Bool {
        let line = try #require(
            drawnTexts(of: Text(verbatim: RelayCopy.olderWaits).copiedByHand()).first)
        let page = ConnectRows(
            toConnect: model.toConnect, olderWaits: model.olderWaits, addFirst: nil)
        return drawnTexts(of: page).contains(line)
    }

    /// The page has no steps for a machine from before the relay that waits, and
    /// says where they are: alone, and beside the steps for another machine.
    @Test func thePagePointsToAnOlderMachineThatWaits() throws {
        for (before, others) in [(record(members: [], relays: []), false), (record(), true)] {
            let phone = Phone(before)
            let model = phone.start(relay: made)
            let studio = try phone.add(1, name: "studio", on: model)
            model.start(.relay)
            model.keepIt()
            model.addRelay(without: [])
            model.approveAndSign()
            #expect(model.lastError == nil && model.screens == [.connect])
            #expect((model.toConnect != nil) == others)
            #expect(try model.olderWaits && pointsToIt(model))
            #expect(phone.start(relay: made).olderWaits)
            let code = try phone.code(1, epoch: 4)
            #expect(model.enterCode(code, for: studio) == .joined)
            #expect(try !model.olderWaits && !pointsToIt(model))
        }
    }

    /// One that was added after the relay gets the relay with its first file. When
    /// the note cannot be read, it may be older.
    @Test func thePageDoesNotPointToAMachineFromAfterTheRelay() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        try add(model)
        _ = try phone.add(1, name: "studio", on: model)
        #expect(model.waiting.count == 1 && model.toConnect != nil)
        #expect(try !model.olderWaits && !pointsToIt(model))
        try Data("{ not a list".utf8).write(to: BeforeTheRelay(beside: phone.adds).file)
        #expect(phone.start(relay: made).olderWaits)
    }

    /// The note is that of the signing that brought the relay, not of one before it
    /// that was given up.
    @Test func aSigningMadeAgainNotesTheMachinesAnew() throws {
        struct GivenUp: Error {}
        let phone = Phone(newRoot)
        let model = phone.start(relay: made)
        try review(model)
        phone.signer.before = { throw GivenUp() }
        model.approveAndSign()
        #expect(model.lastError != nil && !model.usesRelay)
        let note = BeforeTheRelay(beside: phone.adds)
        #expect(try note.ids() == [])
        phone.signer.before = {}
        model.lastError = nil
        model.screens = []
        let studio = try phone.add(1, name: "studio", on: model)
        let code = try phone.code(1, epoch: 1)
        #expect(model.enterCode(code, for: studio) == .joined)
        try add(model)
        #expect(try note.ids() == [studio.uuid])
        #expect(model.toConnect != nil)
    }

    /// A mesh that had no machine before the relay, and one that joined after it.
    private func joinedAfterTheRelay(_ phone: Phone) throws -> CeremonyModel {
        let model = phone.start(relay: made)
        try add(model)
        let studio = try phone.add(1, name: "studio", on: model)
        let code = try phone.code(1, epoch: 2)
        try #require(model.enterCode(code, for: studio) == .joined)
        return model
    }

    /// An iPad can show two windows. The one from before the relay opens a file
    /// that keeps everything: its signing brings no relay.
    @Test func anOlderWindowLeavesTheNoteAlone() throws {
        let phone = Phone(newRoot)
        let older = phone.start(relay: made)
        let model = try joinedAfterTheRelay(phone)
        model.start(.renewal)
        let file = try #require(model.request)
        #expect(!older.usesRelay)
        older.openFromFile(file)
        older.approveAndSign()
        #expect(older.lastError == nil && older.usesRelay)
        #expect(older.screens.isEmpty && older.toConnect == nil)
        #expect(try BeforeTheRelay(beside: phone.adds).ids() == [])
    }

    @Test func aRecordThatCannotBeReadLeavesTheNoteAlone() throws {
        let phone = Phone(newRoot)
        let model = try joinedAfterTheRelay(phone)
        model.start(.renewal)
        try #require(model.request != nil && model.lastError == nil)
        phone.store.beforeLoad = { throw BaselineStoreError.corrupt }
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordsChangedSinceReview")
        #expect(try BeforeTheRelay(beside: phone.adds).ids() == [])
    }

    @Test func withoutTheNoteNothingIsSigned() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        try review(model)
        // A folder in the note's place.
        let note = BeforeTheRelay(beside: phone.adds)
        try FileManager.default.createDirectory(at: note.file, withIntermediateDirectories: true)
        model.approveAndSign()
        #expect(model.lastError?.message == RelayCopy.notNoted)
        #expect(phone.signer.signatures == 0 && model.request != nil)
        #expect(try phone.store.load()?.lastSignedEpoch == 3)
    }

    /// Better steps that are not needed than none that are. Without a note there is
    /// nothing to go by.
    @Test func aNoteThatCannotBeReadCountsEveryMachine() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        try add(model)
        let note = BeforeTheRelay(beside: phone.adds)
        try Data("{ not a list".utf8).write(to: note.file)
        #expect(phone.start(relay: made).toConnect != nil)
        try FileManager.default.removeItem(at: note.file)
        #expect(phone.start(relay: made).toConnect == nil)
    }

    /// The step of another machine goes: the coordinator hands the list on.
    @Test func aFurtherMachineNeedsNoListCarriedByHand() throws {
        let phone = Phone(newRoot)
        let model = phone.start(relay: made)
        try add(model)
        _ = try phone.add(1, name: "studio", on: model)
        model.start(.newMachine(nil))
        model.keepIt()
        let line =
            #"{"endpoint_id":"\#(publicKey(3))","capability_pubkey":"\#(publicKey(4))","#
            + #""proposed_petname":"laptop"}"#
        model.takeIdentity(line)
        for word in try #require(model.newMachine.identity).words { model.newMachine.enter(word) }
        model.addMachine()
        model.approveAndSign()
        #expect(model.lastError == nil)
        let laptop = try #require(model.waiting.last)
        #expect(laptop.meshHasOthers)
        #expect(!FinishRows.Step.list(for: laptop).contains(.listOnOthers))
        #expect(laptop.files?.joinFile?.name.hasPrefix("mesh-join-3-") == true)
        let hint = try #require(
            drawnTexts(of: Note(RelayCopy.others).copiedByHand()).first)
        for others in [true, false] {
            let drawn = drawnTexts(
                of: FinishRows(
                    machine: laptop, othersToConnect: others, check: { _ in nil }, later: {}))
            #expect(drawn.contains(hint) == others)
        }
    }

    /// With any other relay everything stays as it was: two files, and the
    /// values from that relay's operator.
    @Test(arguments: [
        record(relays: [home]),
        record(relays: [made.relay]),
        record(members: [deskMember, made.member], relays: [home]),
    ])
    func noCoordinatorIsNamedUnlessBothAreInTheMesh(_ before: Baseline) throws {
        let phone = Phone(before)
        let studio = try phone.add(1, name: "studio", on: phone.start(relay: made))
        let files = try #require(studio.files)
        #expect(files.joinFile == nil && !files.text.contains("coordinator"))
        #expect(studio.configStep == AddMachineCopy.configWithRelay("studio"))
        #expect(
            FinishRows.Step.list(for: studio)
                == [.send, .run, .characters, .config, .listOnOthers, .code])
    }

    /// The record speaks for the newest list alone: an older one can be from
    /// before the relay, and `proxd join` would write no settings from it.
    @Test func anOlderListNamesNoCoordinator() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        let studio = try phone.add(1, name: "studio", on: model)
        #expect(studio.files?.joinFile == nil)
        model.start(.relay)
        model.keepIt()
        model.addRelay(without: [])
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(model.waiting.first?.files?.joinFile != nil)
        try FileManager.default.removeItem(at: phone.files.folder(epoch: 5))
        let left = try #require(phone.start(relay: made).waiting.first?.files)
        #expect(left.listName == "snapshot-4.bin" && left.joinFile == nil)
        #expect(!left.text.contains("coordinator"))
    }

    @Test func aMachineThatWaitsIsAskedAboutFirst() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.relay)
        #expect(model.screens == [.question])
        model.takeItOut()
        #expect(model.screens == [.relay(without: [studio.uuid])])
        model.addRelay(without: [studio.uuid])
        #expect(model.request?.existing.map(\.uuid) == [desk])

        // It joined since the answer: it stays.
        model.screens = [.relay(without: [studio.uuid])]
        let shown = try phone.code(1, epoch: 4)
        #expect(phone.start().enterCode(shown, for: studio) == .joined)
        model.addRelay(without: [studio.uuid])
        #expect(model.request?.existing.map(\.uuid) == [desk, studio.uuid])
    }

    /// Nobody can be left out while it cannot be told who has joined.
    @Test func aWaitingListThatCannotBeReadLeavesNobodyOut() throws {
        let phone = Phone()
        let model = phone.start(relay: made)
        let studio = try phone.add(1, name: "studio", on: model)
        model.start(.relay)
        model.takeItOut()
        try Data("{ not a list".utf8).write(to: phone.adds.file)
        model.addRelay(without: [studio.uuid])
        #expect(model.request == nil)
        #expect(model.lastError?.message == AddMachineCopy.waitingUnreadable)
    }

    @Test func aRefusalOpensNothingAndLeavesTheOpenRequest() throws {
        let phone = Phone(record(relays: [.init(name: made.relay.name, url: home.url)]))
        let model = phone.start(relay: made)
        model.renew()
        let open = model.request
        model.start(.relay)
        #expect(model.screens.isEmpty && model.request == open)
        #expect(model.lastError?.message == RelayCopy.nameTaken("test-1"))
    }

    @Test func aRenewalKeepsTheRelayAndSaysNothingOfIt() throws {
        let phone = Phone(newRoot)
        let model = phone.start(relay: made)
        try add(model)
        model.start(.renewal)
        #expect(model.request?.relays == [made.relay] && model.request?.existing.count == 1)
        model.approveAndSign()
        #expect(model.lastError == nil && model.screens.isEmpty)
    }

    /// The app without a relay of its own shows nothing of it.
    @Test func productionShowsNoWayToTheRelay() {
        #expect(ProxenosRelay.offered == nil)
        #expect(drawnTexts(of: RelayRows(model: Phone().start(relay: .offered))).isEmpty)
        #expect(!drawnTexts(of: RelayRows(model: Phone().start(relay: made))).isEmpty)
    }

    /// The review names the coordinator for what it is, wherever the request
    /// came from, and asks for no name.
    @Test func theReviewKnowsTheCoordinator() throws {
        let model = Phone().start(relay: made)
        try review(model)
        let drawn = drawnTexts(of: ApprovalRows(model: model))
        for text in [RelayCopy.coordinatorMeans, RelayCopy.coordinatorIsKnown] {
            let whole = try #require(drawnTexts(of: Text(verbatim: text).font(.footnote)).first)
            #expect(drawn.contains(whole))
        }
        let groups = RelayCopy.grouped(made.coordinatorIDHex)
        #expect(groups.split(separator: " ").map(\.count) == Array(repeating: 4, count: 16))
        #expect(groups.replacingOccurrences(of: " ", with: "") == made.coordinatorIDHex)
        let idLine = try #require(
            drawnTexts(of: Text(verbatim: groups).font(.footnote.monospaced())).first)
        #expect(drawn.contains(idLine))
        let name = try #require(ApprovalShortCopy.localName(RelayCopy.coordinatorName))
        let nameLine = try #require(
            drawnTexts(of: Text(verbatim: name).font(.footnote.monospaced())).first)
        #expect(!drawn.contains(nameLine))
        let change = try #require(ApprovalChange.list(model.diff, nil).first)
        let detail = try #require(ChangeDetail(change, model: model))
        #expect(detail.action == RelayCopy.coordinator)
        #expect(
            detail.explanations == [
                RelayCopy.coordinatorMeans, RelayCopy.coordinatorIsKnown,
                NewMemberCopy.noCapabilityKey,
            ])
        #expect(detail.facts.contains { $0.value == made.coordinatorIDHex })
        // Without the relay built in, the same member is an ordinary one.
        let row = try #require(model.diff?.newMembers.first)
        #expect(!Phone().start().isRelayCoordinator(row))
    }

    /// Its name can be taken. The review has no field to change it, so the detail
    /// sends nobody there.
    @Test func aTakenNameOfTheCoordinatorCannotBeEdited() throws {
        var before = record()
        before.petnames = [desk: RelayCopy.coordinatorName]
        let phone = Phone(before)
        let model = phone.start(relay: made)
        try review(model)
        func collision(_ model: CeremonyModel) throws -> String {
            let change = try #require(ApprovalChange.list(model.diff, nil).first)
            let detail = try #require(ChangeDetail(change, model: model))
            return try #require(detail.explanations.first { $0.hasPrefix("Proposed name") })
        }
        #expect(try collision(model).hasSuffix(MemberRow.identityDetail(desk) + "."))
        let other = Phone(before).start(relay: made)
        try phone.review(1, name: RelayCopy.coordinatorName, on: other)
        #expect(try collision(other).hasSuffix("edit the name in the review otherwise."))
    }

    /// On a phone without its member list a file can still bring the coordinator.
    /// Nobody would see the name that the file has for it.
    @Test func aFileCannotNameTheCoordinator() {
        let request = CeremonyRequest(
            version: 5, ceremonyID: "from-a-computer", installedEpoch: 3, existing: [],
            new: [
                .init(endpointIDHex: made.coordinatorIDHex, proposedPetname: "studio"),
                .init(
                    endpointIDHex: publicKey(1), capabilityPubkeyHex: publicKey(2),
                    proposedPetname: "laptop"),
            ],
            relays: [made.relay])
        func names(_ relay: ProxenosRelay?) -> [String] {
            let model = CeremonyModel(
                store: AnchorBackedBaselineStore(), files: .temporary(), adds: Phone().adds,
                relay: relay)
            model.openFromFile(request)
            return model.editedPetnames
        }
        #expect(names(made) == ["Managed relay", "laptop"])
        // Without the relay built in, the review shows the name and lets it be edited.
        #expect(names(nil) == ["studio", "laptop"])
    }
}

@MainActor
struct JoinFileTests {
    @Test func theNameHoldsTheNumberAndTheTimeOfTheSigning() throws {
        let zone = try #require(TimeZone(secondsFromGMT: -8 * 3600))
        let signed = Date(timeIntervalSince1970: 1_798_580_520)
        #expect(
            JoinFile.name(epoch: 6, signed: signed, in: zone)
                == "mesh-join-6-20261229-1342.txt")
        #expect(JoinFile.name(epoch: 6, signed: nil) == "mesh-join-6.txt")
    }

    @Test func itIsWrittenUnderItsNameWithItsText() throws {
        let name = "mesh-join-\(UUID().uuidString).txt"
        for text in ["one\n", "two\n"] {
            let url = try JoinFile(name: name, text: text).write()
            #expect(url.lastPathComponent == name)
            #expect(try String(contentsOf: url, encoding: .utf8) == text)
        }
    }

    /// The line's form is `proxd`'s (`join/intake.rs`): one space between three
    /// words, the last line of the block.
    @Test func theCoordinatorIsTheLastLine() {
        let files = JoinFiles(rootPublicKey: Data([4]), list: Data("list".utf8))
        #expect(
            files.text(naming: made)
                == files.text() + "coordinator \(publicKey(31)) https://test-1.relay.example.net\n")
    }
}

/// What the review of a request made here says of earlier signings. A drawn text is
/// known by its length and width, so the numbers in a test differ in length.
@MainActor
struct EarlierSigningTests {
    /// Files as an earlier signing left them in the list.
    private func leave(
        _ epoch: UInt64, grantSet: String? = nil, root: Data?, on phone: Phone
    ) throws {
        let folder = phone.files.folder(epoch: epoch)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in ["snapshot-\(epoch).bin", grantSet].compactMap({ $0 }) {
            try Data(name.utf8).write(to: folder.appendingPathComponent(name))
        }
        try root?.write(to: folder.appendingPathComponent("root-pub.sec1"))
    }

    /// The review of a renewal draws `lines` and nothing else about them. The
    /// renderer draws a text more than once and in an order of its own.
    private func expectReview(
        on phone: Phone, draws lines: [String], sourceLocation: SourceLocation = #_sourceLocation
    ) throws {
        let model = phone.start()
        model.start(.renewal)
        try #require(model.screens == [.review] && model.lastError == nil)
        let expected = lines.flatMap { drawnTexts(of: Text(verbatim: $0).font(.footnote)) }
        #expect(
            Set(drawnTexts(of: EarlierSigningRows(model: model))) == Set(expected),
            sourceLocation: sourceLocation)
    }

    private let list13 = ApprovalShortCopy.replaces(13)

    @Test func withoutAGrantSetThereIsNoLineAboutOne() throws {
        let phone = Phone(record(epoch: 12))
        try leave(12, root: phone.signer.publicKeyX963, on: phone)
        try expectReview(on: phone, draws: [list13])
    }

    @Test func aGrantSetIsNamedWithTheListItWasSignedWith() throws {
        let phone = Phone(record(epoch: 12))
        let root = phone.signer.publicKeyX963
        try leave(9, grantSet: "grant-set-7.bin", root: root, on: phone)
        try leave(12, root: root, on: phone)
        try expectReview(
            on: phone, draws: [list13, ApprovalShortCopy.grantSet("grant-set-7.bin", list: 9)])
    }

    /// A grant set replaces the whole set before it.
    @Test func onlyTheNewestGrantSetIsNamed() throws {
        let phone = Phone(record(epoch: 12))
        let root = phone.signer.publicKeyX963
        try leave(9, grantSet: "grant-set-7.bin", root: root, on: phone)
        try leave(11, grantSet: "grant-set-10.bin", root: root, on: phone)
        try expectReview(
            on: phone, draws: [list13, ApprovalShortCopy.grantSet("grant-set-10.bin", list: 11)])
    }

    /// A new phone can hold the files of the phone it was restored from.
    @Test func anotherRootsGrantSetIsNotNamed() throws {
        let phone = Phone(record(epoch: 12))
        try leave(12, grantSet: "grant-set-10.bin", root: SoftwareSigner().publicKeyX963, on: phone)
        try expectReview(on: phone, draws: [list13])
        try leave(9, grantSet: "grant-set-7.bin", root: phone.signer.publicKeyX963, on: phone)
        try expectReview(
            on: phone, draws: [list13, ApprovalShortCopy.grantSet("grant-set-7.bin", list: 9)])
    }

    @Test func aGrantSetWithoutAReadableRootKeyIsNotNamed() throws {
        let phone = Phone(record(epoch: 12))
        try leave(12, grantSet: "grant-set-10.bin", root: nil, on: phone)
        try expectReview(on: phone, draws: [list13])
    }

    /// A file from a computer can bring a grant set of its own.
    @Test func aRequestFromAFileHasNoLineAboutEarlierSignings() throws {
        let phone = Phone(record(epoch: 12))
        try leave(12, grantSet: "grant-set-10.bin", root: phone.signer.publicKeyX963, on: phone)
        let model = phone.start()
        model.start(.renewal)
        let request = try #require(model.request)
        #expect(!drawnTexts(of: EarlierSigningRows(model: model)).isEmpty)
        model.openFromFile(request)
        try #require(model.origin == .file && model.screens == [.review])
        #expect(drawnTexts(of: EarlierSigningRows(model: model)).isEmpty)
    }
}

/// The sentences as the operator is asked for them: a quiet edit fails here.
@MainActor
struct RelayCopyTests {
    /// What the relay and the second service get is said before anything is signed:
    /// the page shows each sentence.
    @Test func thePageBeforeTheReviewSaysAll() throws {
        let drawn = drawnTexts(of: AddRelayRows {})
        for sentence in [
            RelayCopy.whoRunsIt, RelayCopy.whatItGets, RelayCopy.why, RelayCopy.whatItSees,
            RelayCopy.cannotRead, RelayCopy.secondService, RelayCopy.access,
        ] {
            let line = try #require(
                drawnTexts(of: Text(verbatim: sentence).copiedByHand()).first)
            #expect(drawn.contains(line), "\(sentence)")
        }
    }

    @Test func theSentences() {
        let copy = RelayCopy.self
        let file = "mesh-join-6-20261229-1342.txt"
        for (shown, written) in [
            (copy.add, "Add the managed relay"),
            (copy.addMeans, "Your machines can then reach each other from different networks."),
            (copy.inTheMesh, "Your mesh already uses the managed relay."),
            (copy.whoRunsIt, "Proxenos Systems PBC operates this relay."),
            (
                copy.whatItGets,
                "The relay gets the random ids and public keys of your machines, the end dates of their certificates, and your root's public key. It also gets the names and addresses of all relays in your mesh, and which kinds of service each machine offers to the others, for example that it serves AI models. It does not get the names of your machines or of your models."
            ),
            (
                copy.why,
                "The relay uses the ids, the keys and the end dates to check that you approved each machine of your mesh on this phone."
            ),
            (
                copy.whatItSees,
                "The relay also sees the network address of each machine, when the machine connects, and which machines send data to each other through the relay."
            ),
            (copy.cannotRead, "It cannot read what your machines send to each other."),
            (
                copy.secondService,
                "Each machine asks a second service of Proxenos Systems PBC for access to the relay. That service gets your root's public key and the network address of the machine."
            ),
            (
                copy.access,
                "Your mesh needs access to the relay. In the beta, we add the access after you sign. Connect your machines after that."
            ),
            (copy.coordinatorName, "Managed relay"),
            (copy.coordinator, "Add the relay's coordinator"),
            (
                copy.coordinatorMeans,
                "The coordinator helps your machines find each other and get the newest list. It can do nothing else in your mesh."
            ),
            (
                copy.coordinatorIsKnown,
                "This app has the coordinator's id built in. You do not need to compare it."
            ),
            (copy.connect, "Connect your machines"),
            (copy.added, "The relay is in your mesh."),
            (
                copy.waitForAccess,
                "Before you connect a machine, wait until we tell you that the access is there."
            ),
            (copy.addFirst, "Now add your first machine."),
            (
                copy.notYet,
                "The machines that you added before the relay do not use it yet. Do these steps for them."
            ),
            (
                copy.listOnOne("snapshot-6.bin"),
                "On one of these machines, copy snapshot-6.bin over the member list that it uses now (snapshot.bin in the mesh folder). The other machines get the new list from it."
            ),
            (copy.shareList, "Share the member list"),
            (copy.sendToEach, "Send the join file to each of these machines."),
            (copy.shareFile, "Share the join file"),
            (
                copy.joinOnEach(file).plain,
                "On each machine, stop the Proxenos daemon. Then run proxd join mesh-join-6-20261229-1342.txt."
            ),
            (
                copy.startOnEach,
                "If proxd join tells you to do something else first, do that. Then start the Proxenos daemon again. You do not need the join code that the machine shows."
            ),
            (
                copy.olderWaits,
                "A machine that still waits for its join code has its own steps. Tap it on the first screen."
            ),
            (
                copy.noFiles,
                "This phone cannot read its newest list or its root key. Close the app and open it again. If that does not help, tap \"Renew certificates\" and sign: that makes new files."
            ),
            (copy.send("studio"), "Send the join file to studio."),
            (
                copy.fileIsPublic,
                "The file holds your root's public key and the list of your machines. It holds no secret. A mail or message service can keep a copy."
            ),
            (
                copy.join("studio", file: file).plain,
                "On studio, run proxd join mesh-join-6-20261229-1342.txt."
            ),
            (
                copy.neverSend,
                "Read them from this screen. Never send them: they prove to the machine that the file came from you."
            ),
            (
                copy.start("studio"),
                "If proxd join tells you to do something else first, do that. Then start the Proxenos daemon on studio."
            ),
            (
                copy.others,
                "If one of your other machines does not use the relay yet, tap \"Connect your machines\" on the first screen."
            ),
            (
                copy.noRoot,
                "Create your root first. The root signs the relay into your mesh."
            ),
            (
                copy.noMemberList,
                "This phone cannot read its record of your machines, or has none. It cannot add the relay. This phone can sign only an all-new request (an identity reset)."
            ),
            (
                copy.notNoted,
                "Nothing was signed, because this phone could not save which machines were in your mesh before the relay. If its storage is full, free some space, then try again."
            ),
            (
                copy.nameTaken("usw1-1"),
                "Your mesh has another relay with the name usw1-1. Remove that relay first, with a request from a computer."
            ),
            (
                ApprovalShortCopy.replaces(6),
                "This makes list 6. Your machines need only the newest list. It does not matter if list 5 never reached them."
            ),
            (
                ApprovalShortCopy.grantSet("grant-set-3.bin", list: 4),
                "With list 4 you also signed a new grant set, grant-set-3.bin. The new list does not contain it. If your machines never got that file, put it on one of them too."
            ),
        ] {
            #expect(shown == written)
        }
    }
}
