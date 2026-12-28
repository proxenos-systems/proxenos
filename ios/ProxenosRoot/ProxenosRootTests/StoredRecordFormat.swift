// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The stored records as earlier builds wrote them. A phone keeps them across
// an update, so every build must read them, and write them back the same.

import Foundation
import Testing

@testable import ProxenosRoot

struct StoredRecordFormat {
    /// Written by the app at 13a632b096d7 from made-up data, keys sorted.
    private static let record = #"""
        {"grants":{"lastIssuedAtUnix":1800000000,"lastSignedSeq":3,"records":[{"binding":{"sshAdmission":{"dialerDeviceUUIDs":["00000000-0000-4000-8000-736561742d62"],"targetServices":["ssh"]}},"expiresAtUnix":1800003600,"grantClass":"ssh-admission","grantID":"adm","humanInLoop":false,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000","useCount":5},{"binding":{"inferenceEgress":{"anyRequestClass":true,"providerScopes":[{"anyEndpointHost":false,"anyModel":false,"endpointHost":"h.example","models":["m"],"provider":"p"}],"requestClasses":[]}},"expiresAtUnix":1800003600,"grantClass":"inference-egress","grantID":"inf","humanInLoop":true,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000"},{"binding":{"sshSigning":{"allowSelfRequester":true,"allowUnboundDestination":false,"anyDestination":true,"anyUser":false,"destHostkeyFingerprints":[],"keyFingerprints":["SHA256:k"],"kinds":["userauth"],"requesterDeviceUUIDs":[],"sshsigNamespaces":["git"],"users":["u"]}},"expiresAtUnix":1800003600,"grantClass":"ssh-signing","grantID":"sig","humanInLoop":false,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000"}],"refreshIntervalSecs":604800,"revokedIDs":{"was":2}},"knownUserIDs":{"123e4567-e89b-12d3-a456-426614174000":"1"},"lastSignedEpoch":5,"members":[{"capability_pubkey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","endpoint_id":"1111111111111111111111111111111111111111111111111111111111111111","name":"00000000-0000-4000-8000-736561742d61"},{"endpoint_id":"2222222222222222222222222222222222222222222222222222222222222222","name":"00000000-0000-4000-8000-736561742d62"}],"petnames":{"00000000-0000-4000-8000-736561742d61":"odin"},"relays":[{"name":"fsn1","region":"eu","url":"https:\/\/fsn1.relay.example"},{"name":"lan","url":"https:\/\/lan.relay.example"}],"signedRequestDigests":{"d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1":4,"d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2":5},"tombstones":[{"lastPetname":"old","uuid":"00000000-0000-4000-8000-676f6e652d31"},{"uuid":"00000000-0000-4000-8000-676f6e652d32"}]}
        """#
    private static let anchor = #"""
        {"lastSignedEpoch":5,"lastSignedGrantSeq":3,"signedRequestDigestKeys":["d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1","d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2"],"tombstoneUUIDs":["00000000-0000-4000-8000-676f6e652d32","00000000-0000-4000-8000-676f6e652d31"]}
        """#

    private static let user = "123e4567-e89b-12d3-a456-426614174000"
    private static func hex(_ fill: String) -> String { String(repeating: fill, count: 32) }
    private static func grant(
        _ id: String, _ binding: GrantBaselineRecord.Binding, _ grantClass: String,
        useCount: UInt32? = nil, humanInLoop: Bool = false
    ) -> GrantBaselineRecord {
        .init(
            grantID: id, subjectUser: user, seatDeviceUUID: fixtureUUID("seat-a"),
            grantClass: grantClass, binding: binding, notBeforeUnix: 1_800_000_000,
            expiresAtUnix: 1_800_003_600, useCount: useCount, humanInLoop: humanInLoop)
    }

    private static let expected = Baseline(
        lastSignedEpoch: 5,
        members: [
            .init(
                name: fixtureUUID("seat-a"), endpointIDHex: hex("11"),
                capabilityPubkeyHex: hex("aa")),
            .init(name: fixtureUUID("seat-b"), endpointIDHex: hex("22")),
        ],
        signedRequestDigests: [hex("d1"): 4, hex("d2"): 5],
        relays: [
            .init(name: "fsn1", url: "https://fsn1.relay.example", region: "eu"),
            .init(name: "lan", url: "https://lan.relay.example"),
        ],
        petnames: [fixtureUUID("seat-a"): "odin"],
        tombstones: [
            .init(uuid: fixtureUUID("gone-1"), lastPetname: "old"),
            .init(uuid: fixtureUUID("gone-2"), lastPetname: nil),
        ],
        grants: GrantPlaneBaseline(
            lastSignedSeq: 3,
            records: [
                grant(
                    "adm",
                    .sshAdmission(
                        dialerDeviceUUIDs: [fixtureUUID("seat-b")], targetServices: ["ssh"]),
                    "ssh-admission", useCount: 5),
                grant(
                    "inf",
                    .inferenceEgress(
                        providerScopes: [
                            .init(
                                provider: "p", anyEndpointHost: false,
                                endpointHost: "h.example", anyModel: false, models: ["m"])
                        ], anyRequestClass: true, requestClasses: []),
                    "inference-egress", humanInLoop: true),
                grant(
                    "sig",
                    .sshSigning(
                        allowSelfRequester: true, requesterDeviceUUIDs: [],
                        keyFingerprints: ["SHA256:k"], kinds: ["userauth"], anyUser: false,
                        users: ["u"], anyDestination: true, destHostkeyFingerprints: [],
                        allowUnboundDestination: false, sshsigNamespaces: ["git"]),
                    "ssh-signing"),
            ],
            refreshIntervalSecs: 604_800, lastIssuedAtUnix: 1_800_000_000,
            rebuiltFromAnchorAtSeq: nil, revokedIDs: ["was": 2]),
        knownUserIDs: [user: "1"])

    @Test func anEarlierBuildsRecordsAreReadAndWrittenBackTheSame() throws {
        let store = AnchorBackedBaselineStore()
        store.baselineData = Data(Self.record.utf8)
        store.anchorData = Data(Self.anchor.utf8)
        let loaded = try #require(try store.load())
        #expect(loaded == Self.expected)
        let anchor = try #require(store.recoveryAnchor())
        #expect(anchor == BaselineAnchor.empty.advanced(by: Self.expected))

        try store.save(loaded)
        #expect(try store.load() == Self.expected)
        #expect(store.recoveryAnchor() == anchor)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        #expect(try encoder.encode(loaded) == Data(Self.record.utf8))
    }

    /// The key history as a signing writes it, keys sorted: a member that
    /// held a key, and one that held none.
    private static let history = #"""
        {"entries":[{"capabilityPubkeyHex":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","endpointIDHex":"3333333333333333333333333333333333333333333333333333333333333333","epoch":6,"uuid":"00000000-0000-4000-8000-676f6e652d31"},{"endpointIDHex":"4444444444444444444444444444444444444444444444444444444444444444","epoch":7,"uuid":"00000000-0000-4000-8000-676f6e652d32"}],"sinceEpoch":6}
        """#

    /// The names the key history is stored under stay as they are: a phone
    /// that updates must find it again.
    @Test func theKeyHistoryKeepsItsStoredNames() throws {
        let expected = Baseline.KeyHistory(
            sinceEpoch: 6,
            entries: [
                .init(
                    epoch: 6, uuid: fixtureUUID("gone-1"), endpointIDHex: Self.hex("33"),
                    capabilityPubkeyHex: Self.hex("aa")),
                .init(
                    epoch: 7, uuid: fixtureUUID("gone-2"), endpointIDHex: Self.hex("44"),
                    capabilityPubkeyHex: nil),
            ])
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        #expect(try encoder.encode(expected) == Data(Self.history.utf8))
        let stored = Self.record.dropFirst()
        let whole = Data(("{\"keyHistory\":" + Self.history + "," + stored).utf8)
        #expect(try JSONDecoder().decode(Baseline.self, from: whole).keyHistory == expected)
    }

    /// A history of another shape makes the record one that cannot be read, as
    /// any other field does: it never passes for a record without one.
    @Test(arguments: [#"{"entries":5,"sinceEpoch":6}"#, #"{"entries":[]}"#, "7"])
    func aDamagedHistoryIsADamagedRecord(history: String) throws {
        let stored = Self.record.dropFirst()
        let bytes = Data(("{\"keyHistory\":" + history + "," + stored).utf8)
        #expect(throws: BaselineStoreError.corrupt) {
            try KeychainBaselineStore.decodeGuarded(baselineData: bytes, anchorData: nil)
        }
    }

    /// Two stored shapes without a history: tombstones of an id and a name,
    /// as every released build writes them, and tombstones that also hold an
    /// endpoint and a key, which no build that was installed ever wrote.
    /// Both are read with their names, and the review of a machine on that
    /// endpoint says from which epoch on the phone holds earlier keys.
    @Test(arguments: [
        "",
        #""capabilityPubkeyHex":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","endpointIDHex":"3333333333333333333333333333333333333333333333333333333333333333","#,
    ])
    func aRecordWithoutAHistorySaysSo(fields: String) throws {
        let bytes = Self.record.replacingOccurrences(
            of: #"{"lastPetname":"old""#, with: "{" + fields + #""lastPetname":"old""#)
        #expect((bytes == Self.record) == fields.isEmpty)
        let loaded = try JSONDecoder().decode(Baseline.self, from: Data(bytes.utf8))
        #expect(loaded == Self.expected)
        #expect(loaded.keys == .init(sinceEpoch: 6, entries: []))
        let diff = MembershipDiff.compute(
            baseline: loaded.members, baselinePetnames: loaded.petnames,
            baselineTombstones: loaded.tombstones, baselineRelays: loaded.relays,
            keys: loaded.keys, existing: [], new: [.init(endpointIDHex: Self.hex("33"))],
            requestedRelays: [])
        #expect(diff.newMembers.first?.endpointHolders == [])
        #expect(
            diff.recordGap.map(ApprovalShortCopy.gapLine)
                == "Keys given up before epoch 6 are not on record")
    }
}

extension Baseline.KeyHistory {
    /// A history that nothing is missing from: the phone signed every epoch.
    static let whole = Self(sinceEpoch: 1, entries: [])
}
