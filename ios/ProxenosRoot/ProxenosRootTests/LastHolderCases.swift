// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Whose endpoint or capability key a request's entry carries (owed t9/51):
// the review names the member that last held it in each of the two roles,
// whether that member gives it up in this request or gave it up in one signed
// earlier.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

/// A key the certificate crate accepts, from a one-byte seed.
private func key(_ seed: UInt8) -> String {
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

private let seat = fixtureUUID("seat")
private let odin = fixtureUUID("laptop")
private let thor = fixtureUUID("tower")
private let coordinator = fixtureUUID("relay")
/// A detail names a holder with the end of its id.
private let odinName = "odin (…\(odin.suffix(12)))"
private let thorName = "thor (…\(thor.suffix(12)))"
/// This phone has no name for it.
private let coordinatorName = "…\(coordinator.suffix(12))"
private let odinEndpoint = key(102)
private let thorEndpoint = key(103)
private let coordinatorEndpoint = key(104)

/// One request, against what the phone holds when it comes.
struct RequestStep {
    var remove: [String] = []
    var endpoints: [String: String] = [:]
    var keys: [String: String] = [:]
    var add: [CeremonyRequest.New] = []

    /// The request as the app reads it from a file: one that its own rules
    /// refuse is no case.
    func request(_ baseline: Baseline, reversed: Bool) throws -> CeremonyRequest {
        let existing = baseline.members.filter { !remove.contains($0.name) }.map {
            CeremonyRequest.Existing(
                uuid: $0.name, endpointIDHex: endpoints[$0.name] ?? $0.endpointIDHex,
                capabilityPubkeyHex: keys[$0.name] ?? $0.capabilityPubkeyHex)
        }
        let made = CeremonyRequest(
            version: 5, ceremonyID: "epoch-\(baseline.lastSignedEpoch + 1)",
            installedEpoch: baseline.lastSignedEpoch,
            existing: reversed ? existing.reversed() : existing,
            new: reversed ? add.reversed() : add, relays: [])
        return try JSONDecoder().decode(
            CeremonyRequest.self, from: try JSONEncoder().encode(made))
    }
}

/// Which change of the review a case looks at.
enum Looked {
    case new(endpoint: String), endpoint(of: String), key(of: String)

    func matches(_ change: ApprovalChange) -> Bool {
        switch (self, change) {
        case (.new(let endpoint), .newMember(let row)): return row.endpointIDHex == endpoint
        case (.endpoint(let uuid), .endpoint(let change)): return change.uuid == uuid
        case (.key(let uuid), .capabilityKey(let change)): return change.uuid == uuid
        default: return false
        }
    }
}

enum Opening {
    case add, readdOdin, reenrollOdin

    var action: String {
        switch self {
        case .add: return "Add machine"
        case .readdOdin: return "Re-add machine · endpoint matches odin"
        case .reenrollOdin: return "Re-enroll odin · same keys, new identity"
        }
    }
    var sentence: String {
        switch self {
        case .add: return "New machine — a key matches a current or earlier member"
        case .readdOdin: return "Re-added machine — endpoint matches a removed member"
        case .reenrollOdin: return "Re-enrollment of odin — same keys, fresh identity"
        }
    }
}

struct HolderCase: CustomTestStringConvertible {
    let name: String
    var signed: [RequestStep] = []
    let reviewed: RequestStep
    let look: Looked
    let line: String
    /// What the detail says after it: the holder in the other role, or that
    /// earlier keys are not on record.
    var more: [String] = []
    /// What the detail calls a new machine.
    var opens = Opening.add
    var testDescription: String { name }
}

private func new(_ endpoint: String, _ key: String?) -> CeremonyRequest.New {
    .init(endpointIDHex: endpoint, capabilityPubkeyHex: key)
}

private let sameKey = " Compared with what that member held, the capability key has not changed."
private let keyAdded = " That member held no capability key with this endpoint. This machine holds "
    + "one, so a key is added."
/// The history starts at the first signing, and some value has no holder.
private let startsLate = "Keys that members gave up before epoch 4 are not in this phone's record, "
    + "so one of those would not be named here."
private let moveOdin = RequestStep(endpoints: [odin: key(110)], keys: [odin: key(10)])

/// Leaves odin on endpoint 122 with key 120, which was its endpoint before.
private let keyWasEndpoint: [RequestStep] = [
    .init(endpoints: [odin: key(120)]),
    .init(endpoints: [odin: key(122)], keys: [odin: key(120)]),
]

private let holderCases: [HolderCase] = [
    .init(
        name: "1 a move and its old pair as a new machine, in one request",
        reviewed: .init(
            endpoints: moveOdin.endpoints, keys: moveOdin.keys, add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gives it up in this request." + sameKey),
    .init(
        name: "2 the same in two requests",
        signed: [moveOdin], reviewed: .init(add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey),
    .init(
        name: "3 a staying member on the endpoint of one removed earlier",
        signed: [.init(remove: [odin])], reviewed: .init(endpoints: [thor: odinEndpoint]),
        look: .endpoint(of: thor),
        line: "Same endpoint as \(odinName), which an earlier request removed."),
    .init(
        name: "3 a staying member on the endpoint of one removed here",
        reviewed: .init(remove: [odin], endpoints: [thor: odinEndpoint]),
        look: .endpoint(of: thor),
        line: "Same endpoint as \(odinName), which this request removes."),
    .init(
        name: "4 the last of two holders, which moves in this request",
        signed: [.init(remove: [odin]), .init(endpoints: [thor: odinEndpoint])],
        reviewed: .init(endpoints: [thor: key(113)], add: [new(odinEndpoint, key(12))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(thorName), which gives it up in this request. That member held a "
            + "different capability key, so the key is replaced.",
        more: [startsLate]),
    .init(
        name: "4 the last of two holders, which moved earlier",
        signed: [
            .init(remove: [odin]), .init(endpoints: [thor: odinEndpoint]),
            .init(endpoints: [thor: key(113)]),
        ],
        reviewed: .init(add: [new(odinEndpoint, nil)]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(thorName), which gave it up in an earlier request. That member held "
            + "a capability key; this one holds none, so the key is dropped."),
    .init(
        name: "5 a new machine with a key changed here",
        reviewed: .init(keys: [odin: key(10)], add: [new(key(114), key(2))]),
        look: .new(endpoint: key(114)),
        line: "Same capability key as \(odinName), which gives it up in this request.",
        more: [startsLate]),
    .init(
        name: "5 a new machine with the key of one removed here",
        reviewed: .init(remove: [odin], add: [new(key(114), key(2))]),
        look: .new(endpoint: key(114)),
        line: "Same capability key as \(odinName), which this request removes.",
        more: [startsLate]),
    .init(
        name: "5 a new machine with a key changed earlier",
        signed: [.init(keys: [odin: key(10)])],
        reviewed: .init(add: [new(key(114), key(2).uppercased())]),
        look: .new(endpoint: key(114)),
        line: "Same capability key as \(odinName), which gave it up in an earlier request.",
        more: [startsLate]),
    .init(
        name: "5 a new machine with the key of one removed earlier",
        signed: [.init(remove: [odin])], reviewed: .init(add: [new(key(114), key(2))]),
        look: .new(endpoint: key(114)),
        line: "Same capability key as \(odinName), which an earlier request removed.",
        more: [startsLate]),
    .init(
        name: "6 a staying member with the key of one removed earlier",
        signed: [.init(remove: [odin])], reviewed: .init(keys: [thor: key(2)]),
        look: .key(of: thor),
        line: "Same capability key as \(odinName), which an earlier request removed."),
    .init(
        name: "7 a new machine whose key was a member's endpoint",
        reviewed: .init(endpoints: [thor: key(113)], add: [new(key(114), thorEndpoint)]),
        look: .new(endpoint: key(114)),
        line: "Capability key is the endpoint of \(thorName), which gives it up in this "
            + "request.",
        more: [startsLate]),
    .init(
        name: "7 a new machine whose endpoint was a removed member's key",
        signed: [.init(remove: [odin])], reviewed: .init(add: [new(key(2), key(14))]),
        look: .new(endpoint: key(2)),
        line: "Endpoint is the capability key of \(odinName), which an earlier request removed.",
        more: [startsLate]),
    .init(
        name: "a swap of endpoints in one request",
        reviewed: .init(endpoints: [odin: thorEndpoint, thor: odinEndpoint]),
        look: .endpoint(of: odin),
        line: "Same endpoint as \(thorName), which gives it up in this request."),
    .init(
        name: "a swap of keys in one request",
        reviewed: .init(keys: [odin: key(3), thor: key(2)]),
        look: .key(of: thor),
        line: "Same capability key as \(odinName), which gives it up in this request."),
    .init(
        name: "a member's own earlier endpoint",
        signed: [moveOdin], reviewed: .init(endpoints: [odin: odinEndpoint]),
        look: .endpoint(of: odin),
        line: "This member held this endpoint before. No other member has held it since."),
    .init(
        name: "a member's own earlier key",
        signed: [moveOdin], reviewed: .init(keys: [odin: key(2)]),
        look: .key(of: odin),
        line: "This member held this capability key before. No other member has held it since."),
    .init(
        name: "a member's own key as its endpoint",
        reviewed: .init(endpoints: [odin: key(2)], keys: [odin: key(10)]),
        look: .endpoint(of: odin),
        line: "This endpoint was this member's capability key before. No other member has held "
            + "it since."),
    .init(
        name: "a member's own endpoint as its key",
        reviewed: .init(endpoints: [odin: key(110)], keys: [odin: odinEndpoint]),
        look: .key(of: odin),
        line: "This capability key was this member's endpoint before. No other member has held "
            + "it since."),
    .init(
        name: "a member's earlier endpoint that another held since",
        signed: [
            moveOdin, .init(endpoints: [thor: odinEndpoint]), .init(endpoints: [thor: key(113)]),
        ],
        reviewed: .init(endpoints: [odin: odinEndpoint]),
        look: .endpoint(of: odin),
        line: "Same endpoint as \(thorName), which gave it up in an earlier request."),
    .init(
        name: "a removed member's endpoint that was another's key since",
        signed: [
            .init(remove: [odin], keys: [thor: odinEndpoint]), .init(keys: [thor: key(13)]),
        ],
        reviewed: .init(add: [new(odinEndpoint, nil)]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which an earlier request removed. That member held "
            + "a capability key; this one holds none, so the key is dropped.",
        more: ["Endpoint is the capability key of \(thorName), which gave it up in an earlier "
            + "request."],
        opens: .readdOdin),
    .init(
        name: "a member's own earlier endpoint that was another's key since",
        signed: [
            .init(endpoints: [odin: key(110)], keys: [thor: odinEndpoint]),
            .init(remove: [thor]),
        ],
        reviewed: .init(endpoints: [odin: odinEndpoint]),
        look: .endpoint(of: odin),
        line: "This member held this endpoint before.",
        more: ["Endpoint is the capability key of \(thorName), which an earlier request "
            + "removed."]),
    .init(
        name: "the old pair of a member that moved and was removed later",
        signed: [moveOdin, .init(remove: [odin])],
        reviewed: .init(add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey),
    .init(
        name: "the old endpoint of a member that moved and is removed here",
        signed: [.init(endpoints: [odin: key(110)])],
        reviewed: .init(remove: [odin], add: [new(odinEndpoint, key(14))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request. That member "
            + "held a different capability key, so the key is replaced.",
        more: [startsLate]),
    .init(
        name: "the pair of one member whose key another held since",
        signed: [.init(remove: [odin]), .init(keys: [thor: key(2)])],
        reviewed: .init(remove: [thor], add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which an earlier request removed.",
        more: ["Same capability key as \(thorName), which this request removes."],
        opens: .readdOdin),
    .init(
        name: "the pair of a member removed here, whose endpoint was another's key before",
        signed: [
            .init(keys: [thor: key(120)]), .init(keys: [thor: key(13)]),
            .init(endpoints: [odin: key(120)]),
        ],
        reviewed: .init(remove: [odin], add: [new(key(120), key(2))]),
        look: .new(endpoint: key(120)),
        line: "Same endpoint as \(odinName), which this request removes. Its capability key has "
            + "not changed.",
        more: [
            "Endpoint is the capability key of \(thorName), which gave it up in an earlier request."
        ],
        opens: .readdOdin),
    .init(
        name: "the pair of a member whose endpoint is that key now, which moves here",
        signed: [.init(endpoints: [odin: key(2)], keys: [odin: key(10)])],
        reviewed: .init(endpoints: [odin: key(110)], add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey,
        more: [
            "Capability key is the endpoint of \(odinName), which gives it up in this request."
        ]),
    .init(
        name: "the same, and the member is removed here",
        signed: [.init(endpoints: [odin: key(2)], keys: [odin: key(10)])],
        reviewed: .init(remove: [odin], add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey,
        more: ["Capability key is the endpoint of \(odinName), which this request removes."]),
    .init(
        name: "a pair given up here, whose key was the member's endpoint before",
        signed: keyWasEndpoint,
        reviewed: .init(
            endpoints: [odin: key(110)], keys: [odin: key(10)], add: [new(key(122), key(120))]),
        look: .new(endpoint: key(122)),
        line: "Same endpoint as \(odinName), which gives it up in this request." + sameKey,
        more: [
            "Capability key is the endpoint of \(odinName), which gave it up in an earlier request."
        ]),
    .init(
        name: "a re-enrollment whose key was the member's endpoint before",
        signed: keyWasEndpoint, reviewed: .init(remove: [odin], add: [new(key(122), key(120))]),
        look: .new(endpoint: key(122)),
        line: "Capability key is the endpoint of \(odinName), which gave it up in an earlier "
            + "request.",
        opens: .reenrollOdin),
    .init(
        name: "a re-enrollment whose endpoint was the member's key before",
        signed: [
            .init(keys: [odin: key(122)]),
            .init(endpoints: [odin: key(122)], keys: [odin: key(21)]),
        ],
        reviewed: .init(remove: [odin], add: [new(key(122), key(21))]),
        look: .new(endpoint: key(122)),
        line: "Endpoint is the capability key of \(odinName), which gave it up in an earlier "
            + "request.",
        opens: .reenrollOdin),
    .init(
        name: "the old pair of a member that kept the key, which it changes here",
        signed: [.init(endpoints: [odin: key(110)])],
        reviewed: .init(keys: [odin: key(10)], add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey,
        more: ["Same capability key as \(odinName), which gives it up in this request."]),
    .init(
        name: "the same, and the member is removed here with the key",
        signed: [.init(endpoints: [odin: key(110)])],
        reviewed: .init(remove: [odin], add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey,
        more: ["Same capability key as \(odinName), which this request removes."]),
    .init(
        name: "the same, and the member was removed earlier with the key",
        signed: [.init(endpoints: [odin: key(110)]), .init(remove: [odin])],
        reviewed: .init(add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request." + sameKey,
        more: ["Same capability key as \(odinName), which an earlier request removed."]),
    .init(
        name: "a member's endpoint from before its first key, with that key",
        signed: [.init(endpoints: [coordinator: key(110)], keys: [coordinator: key(15)])],
        reviewed: .init(remove: [coordinator], add: [new(coordinatorEndpoint, key(15))]),
        look: .new(endpoint: coordinatorEndpoint),
        line: "Same endpoint as \(coordinatorName), which gave it up in an earlier request.",
        more: ["Same capability key as \(coordinatorName), which this request removes."]),
    .init(
        name: "the endpoint of a removed member with the key it had before its last one",
        signed: [.init(keys: [odin: key(10)]), .init(remove: [odin])],
        reviewed: .init(add: [new(odinEndpoint, key(2))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which an earlier request removed.",
        more: ["Same capability key as \(odinName), which gave it up in an earlier request."],
        opens: .readdOdin),
    .init(
        name: "a member's old endpoint with the key it took when it moved",
        signed: [moveOdin],
        reviewed: .init(endpoints: [odin: key(111)], keys: [odin: key(11)],
            add: [new(odinEndpoint, key(10))]),
        look: .new(endpoint: odinEndpoint),
        line: "Same endpoint as \(odinName), which gave it up in an earlier request.",
        more: ["Same capability key as \(odinName), which gives it up in this request."]),
    .init(
        name: "a member's old endpoint with a key that was its endpoint only",
        signed: [
            .init(endpoints: [coordinator: key(110)]), .init(endpoints: [coordinator: key(111)]),
        ],
        reviewed: .init(add: [new(coordinatorEndpoint, key(110))]),
        look: .new(endpoint: coordinatorEndpoint),
        line: "Same endpoint as \(coordinatorName), which gave it up in an earlier request." + keyAdded,
        more: [
            "Capability key is the endpoint of \(coordinatorName), which gave it up in an earlier "
                + "request."
        ]),
    .init(
        name: "a member's endpoint from before its first key, which that endpoint became",
        signed: [
            .init(endpoints: [coordinator: key(110)], keys: [coordinator: coordinatorEndpoint])
        ],
        reviewed: .init(remove: [coordinator], add: [new(coordinatorEndpoint, key(16))]),
        look: .new(endpoint: coordinatorEndpoint),
        line: "Same endpoint as \(coordinatorName), which gave it up in an earlier request." + keyAdded,
        more: [
            "Endpoint is the capability key of \(coordinatorName), which this request removes.",
            startsLate,
        ]),
    .init(
        name: "a first key that a removed member held",
        signed: [.init(remove: [odin])], reviewed: .init(keys: [coordinator: key(2)]),
        look: .key(of: coordinator),
        line: "Same capability key as \(odinName), which an earlier request removed."),
    .init(
        name: "a member's earlier endpoint that was its own key since",
        signed: [
            .init(endpoints: [odin: key(110)]), .init(keys: [odin: odinEndpoint]),
            .init(keys: [odin: key(10)]),
        ],
        reviewed: .init(endpoints: [odin: odinEndpoint]),
        look: .endpoint(of: odin),
        line: "This member held this endpoint before.",
        more: ["This endpoint was this member's capability key before."]),
    .init(
        name: "the same, and another member held it in between",
        signed: [
            .init(keys: [odin: key(120)]), .init(keys: [odin: key(10)]),
            .init(endpoints: [thor: key(120)]), .init(endpoints: [thor: key(113)]),
            .init(endpoints: [odin: key(120)]), .init(endpoints: [odin: key(110)]),
        ],
        reviewed: .init(endpoints: [odin: key(120)]),
        look: .endpoint(of: odin),
        line: "This member held this endpoint before.",
        more: ["This endpoint was this member's capability key before."]),
    .init(
        name: "a staying member on an endpoint that nobody is known to have held",
        reviewed: .init(endpoints: [thor: key(113)]), look: .endpoint(of: thor),
        line: startsLate),
    .init(
        name: "a staying member with a key that nobody is known to have held",
        reviewed: .init(keys: [thor: key(13)]), look: .key(of: thor), line: startsLate),
]

/// What a detail says beside its holder lines.
private let otherTexts = [
    ChangeDetail.endpointExplanation, ChangeDetail.capabilityKeyAddedExplanation,
    NewMemberCopy.noCapabilityKey,
]

@MainActor
struct LastHolderCases {
    /// A member's own earlier value has the warning sign only when it comes
    /// back in the other role.
    @Test(arguments: [false, true], [false, true])
    func anOwnValueWarnsInTheOtherRole(heldAsKey: Bool, nowAsKey: Bool) {
        let own = MembershipDiff.Holder(
            uuid: odin, lastPetname: nil, standing: .changedEarlier,
            slot: heldAsKey ? .capabilityKey : .endpoint)
        #expect(
            HolderLine.warnsOfOwn(own, in: nowAsKey ? .capabilityKey : .endpoint)
                == (heldAsKey != nowAsKey))
    }

    /// The row's short lines, written out: the drawn rows are compared by
    /// length, and "changed" is as long as "removed".
    @Test func theShortLinesReadAsApproved() {
        let slots: [(MembershipDiff.KeySlot, MembershipDiff.KeySlot, String)] = [
            (.endpoint, .endpoint, "Same endpoint as odin"),
            (.capabilityKey, .capabilityKey, "Same capability key as odin"),
            (.endpoint, .capabilityKey, "Endpoint is the capability key of odin"),
            (.capabilityKey, .endpoint, "Capability key is the endpoint of odin"),
        ]
        let standings: [(MembershipDiff.Holder.Standing, String)] = [
            (.removedHere, "removed here"), (.changedHere, "changed here"),
            (.removedEarlier, "removed earlier"), (.changedEarlier, "changed earlier"),
        ]
        for (slot, held, words) in slots {
            for (standing, end) in standings {
                let holder = MembershipDiff.Holder(
                    uuid: odin, lastPetname: nil, standing: standing, slot: held)
                #expect(
                    ApprovalShortCopy.holderLine("odin", holder, in: slot) == "\(words), \(end)")
            }
        }
    }

    /// Each case with its entries as listed and in the other order: the
    /// change names each last holder in full and says nothing else of its
    /// keys, and the review says to check with the sender: on the change
    /// itself, or, for what a new machine takes from a member in this request,
    /// on that member's own change.
    @Test(arguments: holderCases, [false, true])
    func theLastHolderIsNamed(_ holder: HolderCase, reversed: Bool) throws {
        let store = InMemoryBaselineStore(
            baseline: Baseline(
                lastSignedEpoch: 3,
                members: [
                    .init(name: seat, endpointIDHex: key(101), capabilityPubkeyHex: key(1)),
                    .init(name: odin, endpointIDHex: odinEndpoint, capabilityPubkeyHex: key(2)),
                    .init(name: thor, endpointIDHex: thorEndpoint, capabilityPubkeyHex: key(3)),
                    .init(name: coordinator, endpointIDHex: key(104)),
                ],
                signedRequestDigests: [:],
                petnames: [seat: "studio", odin: "odin", thor: "thor"]))
        let signer = SoftwareSigner()
        for step in holder.signed {
            _ = try CeremonyEngine.sign(
                request: step.request(store.baseline!, reversed: reversed), signer: signer,
                store: store)
        }
        let model = CeremonyModel(
            store: store, files: SignedFiles.temporary(),
            root: RootKey(stored: { _ in signer }, loadOrCreate: { _ in signer }))
        try model.review(holder.reviewed.request(store.baseline!, reversed: reversed))
        #expect(model.preflightRefusals.isEmpty)

        let changes = ApprovalChange.list(model.diff, model.grantDiff)
        let change = try #require(changes.first(where: holder.look.matches))
        let detail = try #require(ChangeDetail(change, model: model))
        var opening: [String] = []
        if case .newMember = change {
            #expect(detail.action == holder.opens.action)
            opening = [holder.opens.sentence]
        }
        #expect(
            detail.explanations.filter { !otherTexts.contains($0) }
                == opening + [holder.line] + holder.more)
        let earlier = ([holder.line] + holder.more).contains { $0.contains("an earlier request") }
        if case .newMember = change {
            #expect(change.checkWithSender == earlier)
        } else {
            #expect(change.checkWithSender)
        }
        #expect(changes.map(\.checkWithSender).contains(true))
    }
}
