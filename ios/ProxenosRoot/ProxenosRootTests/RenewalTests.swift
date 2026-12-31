// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// "Renew certificates": the request this phone prepares from its own record,
// when it refuses to, and what the review of it says.

import CryptoKit
import Foundation
import SwiftUI
import Testing

@testable import ProxenosRoot

private let seat = fixtureUUID("seat")
private let coordinator = fixtureUUID("coord")
private let fsn1 = CeremonyRequest.Relay(
    name: "fsn1", url: "https://fsn1.relay.proxenos.systems", region: "eu-fsn1")
private let usw1 = CeremonyRequest.Relay(name: "usw1", url: "https://usw1.relay.proxenos.systems")

private func hex(_ fill: String) -> String { String(repeating: fill, count: 32) }

/// A capability key the certificate crate accepts.
private let seatKey = try! Curve25519.Signing.PrivateKey(
    rawRepresentation: Data(repeating: 1, count: 32)
).publicKey.rawRepresentation.hexString

/// A phone at epoch 3: a seat, a coordinator without a capability key, two
/// relays and one standing grant.
private func record(
    members: [CeremonyRequest.Member]? = nil, relays: [CeremonyRequest.Relay]? = [fsn1, usw1]
) -> Baseline {
    Baseline(
        lastSignedEpoch: 3,
        members: members ?? [
            .init(name: seat, endpointIDHex: hex("11"), capabilityPubkeyHex: seatKey),
            .init(name: coordinator, endpointIDHex: hex("22")),
        ],
        signedRequestDigests: ["earlier": 3], relays: relays, petnames: [seat: "studio"],
        keyHistory: .init(sinceEpoch: 1, entries: []),
        grants: GrantPlaneBaseline(
            lastSignedSeq: 6,
            records: [
                GrantBaselineRecord(
                    grantID: "g-standing", subjectUser: "123e4567-e89b-12d3-a456-426614174000",
                    seatDeviceUUID: seat, grantClass: "ssh-admission",
                    binding: .sshAdmission(dialerDeviceUUIDs: [seat], targetServices: ["ssh"]),
                    notBeforeUnix: 1_800_000_000, expiresAtUnix: 1_900_000_000, useCount: nil,
                    humanInLoop: false)
            ]))
}

@MainActor
private func phone(
    _ store: BaselineStore, files: SignedFiles = .temporary(), signer: RootSigner = SoftwareSigner()
) -> CeremonyModel {
    let model = CeremonyModel(
        store: store, files: files,
        root: RootKey(stored: { _ in signer }, loadOrCreate: { _ in signer }))
    model.rootExists = true
    return model
}

/// What `createRoot` saves: a root that has signed nothing.
private let nothingSigned = Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:])

/// A healthy phone whose record cannot be read any more after some reads.
private final class FailingStore: BaselineStore {
    private let healthy = AnchorBackedBaselineStore.healthy(record())
    var loadsLeft = Int.max

    func load() throws -> Baseline? {
        guard loadsLeft > 0 else { throw BaselineStoreError.regressed("made up") }
        loadsLeft -= 1
        return try healthy.load()
    }

    func save(_ baseline: Baseline) throws { try healthy.save(baseline) }
    func recoveryAnchor() -> BaselineAnchor? { healthy.recoveryAnchor() }
    func restoreWitnessPresent() -> Bool { healthy.restoreWitnessPresent() }
}

/// A request that a computer sent: the seat alone, so the coordinator goes.
private let fromAComputer = CeremonyRequest(
    version: 5, ceremonyID: "from-a-computer", installedEpoch: 3,
    existing: [
        .init(uuid: seat, endpointIDHex: hex("11"), capabilityPubkeyHex: seatKey)
    ],
    new: [], relays: [fsn1, usw1])

@MainActor
struct RenewalTests {
    @Test func itNamesEveryMemberAndRelayOnRecordAndNoGrant() throws {
        let records = try CeremonyEngine.StoredRecords(
            in: AnchorBackedBaselineStore.healthy(record()))
        let request = try Renewal.request(from: records, rootExists: true)
        #expect(
            request
                == CeremonyRequest(
                    version: 5, ceremonyID: request.ceremonyID, installedEpoch: 3,
                    existing: [
                        .init(
                            uuid: seat, endpointIDHex: hex("11"),
                            capabilityPubkeyHex: seatKey),
                        .init(uuid: coordinator, endpointIDHex: hex("22")),
                    ],
                    new: [], relays: [fsn1, usw1], grants: .none))
        let again = try Renewal.request(from: records, rootExists: true)
        #expect(again.ceremonyID != request.ceremonyID)
    }

    /// Each renewal signs, and takes the members, the relays, the names and
    /// the standing grants along as they were. No grant set is written.
    @Test func twoInARowSignAndLeaveTheRestAsItWas() throws {
        let store = AnchorBackedBaselineStore.healthy(record())
        let files = SignedFiles.temporary()
        let model = phone(store, files: files)
        for epoch in UInt64(4)...5 {
            model.renew()
            #expect(model.screens == [.review])
            #expect(model.lastError == nil)
            #expect(model.pendingEpoch == epoch)
            #expect(model.preflightRefusals.isEmpty)
            model.approveAndSign()
            #expect(model.lastError == nil)
            #expect(model.screens.isEmpty)
            let after = try #require(try store.load())
            #expect(after.lastSignedEpoch == epoch)
            #expect(after.members == record().members)
            #expect(after.relays == record().relays)
            #expect(after.petnames == record().petnames)
            #expect(after.grants == record().grants)
            #expect(after.tombstones ?? [] == [])
            #expect(
                files.exports().first?.urls.map(\.lastPathComponent)
                    == ["root-pub.sec1", "snapshot-\(epoch).bin"])
        }
    }

    enum Record: CaseIterable {
        case noMembersYet, lost, unreadable, anchorAlone, withoutRelays
        case nameForAnID, oneKeyInTwoRoles, wentBackwards

        var store: AnchorBackedBaselineStore {
            let store = AnchorBackedBaselineStore.healthy(record())
            switch self {
            case .noMembersYet: return .healthy(record(members: [], relays: nil))
            case .lost: return AnchorBackedBaselineStore()
            case .unreadable: store.corruptBaselineBlob()
            case .anchorAlone: store.baselineData = nil
            case .withoutRelays: return .healthy(record(relays: nil))
            case .nameForAnID:
                return .healthy(record(members: [.init(name: "odin", endpointIDHex: hex("11"))]))
            case .oneKeyInTwoRoles:
                return .healthy(
                    record(members: [
                        .init(name: seat, endpointIDHex: seatKey),
                        .init(
                            name: coordinator, endpointIDHex: hex("22"),
                            capabilityPubkeyHex: seatKey),
                    ]))
            case .wentBackwards:
                var older = record()
                older.lastSignedEpoch = 2
                store.baselineData = try? JSONEncoder().encode(older)
            }
            return store
        }

        var refusal: String {
            switch self {
            case .noMembersYet: return "There are no machines to renew yet."
            case .lost, .unreadable, .anchorAlone:
                return "This phone has no record of your machines, or can't read it, so it "
                    + "can't renew them. Only an all-new request (an identity reset) can sign."
            case .withoutRelays:
                return "This phone's record is from before relays, so it can't tell which ones "
                    + "to keep. Import a request from a computer."
            // The app's own words for the same fault in a file.
            case .nameForAnID:
                return presentableDescription(CeremonyRequestError.nonCanonicalExistingUUID("odin"))
            case .oneKeyInTwoRoles:
                return presentableDescription(
                    CeremonyRequestError.capabilityIsEndpoint(coordinator, of: seat))
            case .wentBackwards:
                return presentableDescription(
                    BaselineStoreError.regressed(
                        "last-signed epoch went backwards (2 < the recorded high-water 3)"))
            }
        }
    }

    /// Where the record cannot be renewed, the tap says why, and a request
    /// that is open stays open. It signs nothing: the record is no longer the
    /// one that its review showed.
    @Test(arguments: Record.allCases)
    func itRefusesAndLeavesTheOpenRequestAsItWas(kind: Record) throws {
        let store = AnchorBackedBaselineStore.healthy(record())
        let model = phone(store)
        try model.review(fromAComputer)
        let diff = try #require(model.diff)
        let damaged = kind.store
        store.baselineData = damaged.baselineData
        store.anchorData = damaged.anchorData

        model.renew()

        #expect(model.screens.isEmpty, "the earlier request's review would open")
        #expect(model.lastError?.message == kind.refusal)
        #expect(model.request == fromAComputer)
        #expect(model.origin == .file)
        #expect(model.diff == diff)

        model.lastError = nil
        model.approveAndSign()
        #expect(
            model.lastError?.message
                == (kind == .wentBackwards
                    ? kind.refusal
                    : presentableDescription(CeremonyError.recordsChangedSinceReview)))
        #expect(store.baselineData == damaged.baselineData)
    }

    /// The first request of a new root, with a name typed into it: a renewal
    /// has nothing to renew yet, and the request then signs as it was.
    @Test func aRefusedRenewalLeavesTheFirstRequestToSign() throws {
        let store = AnchorBackedBaselineStore.healthy(nothingSigned)
        let model = phone(store)
        let first = CeremonyRequest(
            version: 5, ceremonyID: "the-first", installedEpoch: 0, existing: [],
            new: [.init(endpointIDHex: hex("11"), capabilityPubkeyHex: seatKey)],
            relays: [fsn1])
        try model.review(first)
        model.editedPetnames = ["studio"]
        let allocated = model.allocatedNewUUIDs

        model.renew()

        #expect(model.lastError?.message == "There are no machines to renew yet.")
        #expect(model.request == first)
        #expect(model.allocatedNewUUIDs == allocated)
        #expect(model.editedPetnames == ["studio"])
        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError == nil)
        let after = try #require(try store.load())
        #expect(after.lastSignedEpoch == 1)
        #expect(after.members.map(\.name) == allocated)
        #expect(after.petnames == [allocated[0]: "studio"])
    }

    /// An error after that, as the review reads the record again, leaves the
    /// open request as it is too, with a name typed into it, and it signs.
    @Test func anErrorWhileItsReviewOpensLeavesTheOpenRequest() throws {
        let store = FailingStore()
        let model = phone(store)
        let open = CeremonyRequest(
            version: 5, ceremonyID: "one-more", installedEpoch: 3,
            existing: [
                .init(uuid: seat, endpointIDHex: hex("11"), capabilityPubkeyHex: seatKey),
                .init(uuid: coordinator, endpointIDHex: hex("22")),
            ],
            new: [.init(endpointIDHex: hex("33"))], relays: [fsn1, usw1])
        try model.review(open, from: .file)
        model.editedPetnames = ["laptop"]
        let diff = try #require(model.diff)
        let added = try #require(model.allocatedNewUUIDs.first)
        // The renewal reads the record once, and its review once more.
        store.loadsLeft = 1
        model.renew()
        #expect(model.screens.isEmpty)
        #expect(model.lastError != nil)
        #expect(model.request == open)
        #expect(model.origin == .file)
        #expect(model.diff == diff)
        store.loadsLeft = .max
        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(try store.load()?.petnames?[added] == "laptop")
    }

    /// A phone that never had a root has lost nothing, nor has one whose new
    /// root has not signed yet: it has a record that says so. A root without
    /// any record has lost it.
    @Test func aNewPhoneHasNoMachinesYet() throws {
        let records = try CeremonyEngine.StoredRecords(in: AnchorBackedBaselineStore())
        #expect(throws: Renewal.Refusal.noMachines) {
            try Renewal.request(from: records, rootExists: false)
        }
        #expect(throws: Renewal.Refusal.noMemberList) {
            try Renewal.request(from: records, rootExists: true)
        }
        let newRoot = try CeremonyEngine.StoredRecords(
            in: AnchorBackedBaselineStore.healthy(nothingSigned))
        #expect(throws: Renewal.Refusal.noMachines) {
            try Renewal.request(from: newRoot, rootExists: true)
        }
    }

    /// The review of a renewal: no change, so no warning of a sender, and
    /// the line for certificates alone.
    @Test func itsReviewShowsARenewalAndNoWarning() {
        let model = phone(AnchorBackedBaselineStore.healthy(record()))
        model.renew()
        #expect(model.diff?.hasChanges == false)
        #expect(model.diff?.unchanged.count == 2)
        #expect(model.grantDiff?.change == nil)
        #expect(ApprovalChange.list(model.diff, model.grantDiff).isEmpty)
        #expect(
            ApprovalShortCopy.unchangedLine(model.grantDiff)
                == "Renew member certificates · members and relays stay the same")
    }

    /// The origin belongs to the request that is open, whichever came before.
    @Test func theReviewSaysWhereItsRequestCameFrom() async throws {
        let model = phone(AnchorBackedBaselineStore.healthy(record()))
        try model.review(fromAComputer)
        try await expectOrigin(model, "From a file", "Review this request · From a file")
        model.renew()
        try await expectOrigin(model, "Prepared here", "Review this request · Prepared here")
        try model.review(fromAComputer)
        try await expectOrigin(model, "From a file", "Review this request · From a file")
    }

    /// A change's detail names the origin too.
    @Test func theDetailSaysWhereItsRequestCameFrom() throws {
        let model = phone(AnchorBackedBaselineStore.healthy(record()))
        for (origin, words) in [(RequestOrigin.file, "From a file"), (.thisPhone, "Prepared here")] {
            try model.review(fromAComputer, from: origin)
            let line = try #require(
                drawnTexts(of: Text(verbatim: words).font(.footnote)).first)
            let drawn = drawnTexts(
                of: ChangeDetailRows(model: model, index: .constant(0), back: {}))
            #expect(drawn.contains(line), "\(words)")
        }
    }

    /// The main screen's button and the line under it, with the icon of the
    /// shared list (owed t14/02).
    @Test func theButtonSaysWhatItSignsWithTheListsIcon() throws {
        let texts = [
            "Renew certificates",
            "Signs this phone's last list again, with the same machines and relays. "
                + "Grants keep their own end dates.",
        ]
        let drawn = drawnLengths(of: RenewRows {})
        #expect(!drawn.isEmpty)
        #expect(Set(drawn) == Set(texts.map(\.count)))

        #expect(ApprovalGlyph.renew.meaning == "Renew certificates")
        #expect(ApprovalGlyph.renew.example == "the button on the main screen")
        let shown = try #require(image(of: RenewRows {}))
        let listed = try #require(
            image(
                of: Group {
                    Button {
                    } label: {
                        Label {
                            Text(verbatim: texts[0])
                        } icon: {
                            ApprovalGlyph.renew.image
                        }
                    }
                    Text(verbatim: texts[1]).font(.footnote).foregroundStyle(.secondary)
                }
                .typesettingLanguage(
                    Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))))
        #expect(shown == listed)
    }
}

@MainActor
private func image(of rows: some View) -> Data? {
    let renderer = ImageRenderer(
        content: VStack(alignment: .leading) { rows }
            .environment(\.colorScheme, .light)
            .frame(width: 800, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true))
    renderer.scale = 2
    return renderer.uiImage?.pngData()
}

/// The open review draws the header with `words`, told apart by length and
/// width, and not the other origin's; the button back to it says `reopen`.
@MainActor
private func expectOrigin(
    _ model: CeremonyModel, _ words: String, _ reopen: String,
    sourceLocation: SourceLocation = #_sourceLocation
) async throws {
    #expect(ApprovalShortCopy.reopen(model.origin) == reopen, sourceLocation: sourceLocation)
    let scene = try #require(
        UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
    let window = UIWindow(windowScene: scene)
    defer { window.isHidden = true }
    window.frame = CGRect(x: 0, y: 0, width: 1200, height: 4000)
    let record = DrawnLengths()
    window.rootViewController = UIHostingController(
        rootView: NavigationStack { ReviewView(model: model, close: {}) }
            .textRenderer(LengthRecording(record: record))
            .environment(\.dynamicTypeSize, .large))
    window.isHidden = false
    var last = -1
    for _ in 0..<100 where record.texts.isEmpty || record.texts.count != last {
        last = record.texts.count
        try await Task.sleep(for: .milliseconds(40))
    }
    #expect(record.texts.count == last, "still drawing after 4 s", sourceLocation: sourceLocation)
    for origin in ["From a file", "Prepared here"] {
        let header = try #require(
            drawnTexts(
                of: Text(verbatim: "\(origin) · epoch 3 → 4").font(.callout.bold())
            ).first)
        #expect(
            record.texts.contains(header) == (origin == words), "\(origin)",
            sourceLocation: sourceLocation)
    }
    // Only a request made here says what it means for the list before it.
    let earlier = try #require(
        drawnTexts(of: Text(verbatim: ApprovalShortCopy.replaces(4)).font(.footnote)).first)
    #expect(
        record.texts.contains(earlier) == (words == "Prepared here"),
        sourceLocation: sourceLocation)
}
