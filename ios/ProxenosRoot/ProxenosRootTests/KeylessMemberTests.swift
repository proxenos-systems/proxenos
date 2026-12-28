// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The keyless change (a member may hold no capability key): absent and the
// empty string are one value from construction on, a keyless member signs
// with an empty certificate slot, and a key the phone's record holds cannot
// be dropped by a request, at import or at signing.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

struct KeylessMemberTests {
    private static let uuidA = fixtureUUID("dev-a")
    private static let endpointA = String(repeating: "11", count: 32)
    private static let endpointB = String(repeating: "44", count: 32)
    private static let keyA = String(repeating: "c1", count: 32)
    /// A key the certificate crate accepts at mint (a real Ed25519 point);
    /// `keyA` is only 32 bytes of hex, enough for decode and the diff.
    private static let signableKey = try! Curve25519.Signing.PrivateKey(
        rawRepresentation: Data(repeating: 7, count: 32)
    ).publicKey.rawRepresentation.hexString
    private static let removalText =
        "Refused: this request would remove odin's capability key. This phone's "
        + "record has a key for it, and the request has none."

    // MARK: - One spelling

    /// Both spellings of "no key" decode to the same request, for
    /// `existing` and for `new`, and the accessor reports no key.
    @Test func bothSpellingsDecodeToOne() throws {
        func request(_ capability: String) throws -> CeremonyRequest {
            let json =
                #"{"version": 5, "ceremony_id": "c-k", "installed_epoch": 7, "#
                + #""grants": {"op": "none"}, "relays": [], "existing": ["#
                + #"{"uuid": ""# + Self.uuidA + #"", "endpoint_id": ""# + Self.endpointA
                + "\"" + capability + #"}], "new": [{"endpoint_id": ""#
                + String(repeating: "22", count: 32) + "\"" + capability
                + #", "proposed_petname": "relay"}]}"#
            return try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
        }
        let absent = try request("")
        let empty = try request(#", "capability_pubkey": """#)
        #expect(absent == empty)
        #expect(absent.existing[0].capabilityPubkeyHex == nil)
        #expect(absent.new[0].capabilityPubkeyHex == nil)
        #expect(try empty.existing[0].capabilityPubkey() == nil)
        #expect(try empty.new[0].capabilityPubkey() == nil)
        #expect(absent.canonicalDigest == empty.canonicalDigest)
    }

    /// The three initializers and the stored record's decode fold "" to
    /// nil and keep a present key verbatim, case included.
    @Test func everyConstructionPathFoldsTheEmptyString() throws {
        let upper = String(repeating: "C1", count: 32)
        #expect(CeremonyRequest.Member(name: "m", endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: "").capabilityPubkeyHex == nil)
        #expect(CeremonyRequest.Existing(uuid: Self.uuidA, endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: "").capabilityPubkeyHex == nil)
        #expect(CeremonyRequest.New(endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: "").capabilityPubkeyHex == nil)
        #expect(CeremonyRequest.Member(name: "m", endpointIDHex: Self.endpointA)
            .capabilityPubkeyHex == nil)
        #expect(CeremonyRequest.Member(name: "m", endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: upper).capabilityPubkeyHex == upper)
        #expect(CeremonyRequest.Existing(uuid: Self.uuidA, endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: upper).capabilityPubkeyHex == upper)
        #expect(CeremonyRequest.New(endpointIDHex: Self.endpointA,
            capabilityPubkeyHex: upper).capabilityPubkeyHex == upper)

        let reloaded = try Self.reloadedBaseline(storedKey: "")
        #expect(reloaded.members[0].capabilityPubkeyHex == nil)
        #expect(try Self.reloadedBaseline(storedKey: upper).members[0].capabilityPubkeyHex
            == upper)
    }

    // MARK: - The diff

    /// A keyless member carried keyless is unchanged; the same member
    /// later given a key reads "capability key added". Both hold for a
    /// record that spelled the member "" and was reloaded from storage.
    @Test func aKeylessCarryIsUnchangedAndALaterKeyIsAdded() throws {
        let stored = try Self.reloadedBaseline(storedKey: "")
        let carried = Self.diff(stored, existing: [
            .init(uuid: Self.uuidA, endpointIDHex: Self.endpointA)
        ])
        #expect(carried.unchanged.map(\.name) == [Self.uuidA])
        #expect(carried.capabilityKeyChanged.isEmpty)

        let keyed = Self.diff(stored, existing: [
            .init(uuid: Self.uuidA, endpointIDHex: Self.endpointA, capabilityPubkeyHex: Self.keyA)
        ])
        #expect(keyed.unchanged.isEmpty)
        let change = try #require(keyed.capabilityKeyChanged.first)
        #expect(change.isAddition)
        #expect(change.newCapabilityPubkeyHex == Self.keyA)
    }

    /// A keyless machine that left and returns with the same (keyless)
    /// endpoint is marked as the re-enrollment of the removed member.
    @Test func keylessReenrollmentKeepsContinuity() {
        let base = [CeremonyRequest.Member(name: Self.uuidA, endpointIDHex: Self.endpointA)]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [], keys: .whole, existing: [],
            new: [.init(endpointIDHex: Self.endpointA, proposedPetname: "back")],
            requestedRelays: [])
        #expect(diff.newMembers.first?.continuityOfUUID == Self.uuidA)
    }

    /// An imported keyed member and an imported keyless member, otherwise
    /// alike, review differently on the new-member row.
    @Test func anImportedKeyedAndKeylessPairReviewDifferently() throws {
        func row(_ capability: String) throws -> MembershipDiff.NewRow {
            let json =
                #"{"version": 5, "ceremony_id": "c-pair", "installed_epoch": 0, "#
                + #""grants": {"op": "none"}, "existing": [], "relays": [], "new": ["#
                + #"{"endpoint_id": ""# + Self.endpointA + "\"" + capability + #"}]}"#
            let request = try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
            return try #require(Self.diff(nil, new: request.new).newMembers.first)
        }
        let keyed = try row(#", "capability_pubkey": ""# + Self.keyA + "\"")
        let keyless = try row("")
        #expect(NewMemberCopy.capabilityLine(keyed.capabilityPubkeyHex)
            == "Capability key c1c1c1c1c1c1c1c1…")
        #expect(NewMemberCopy.capabilityLine(keyless.capabilityPubkeyHex)
            == NewMemberCopy.noCapabilityKey)
        #expect(NewMemberCopy.endpointLine(keyed.endpointIDHex)
            == NewMemberCopy.endpointLine(keyless.endpointIDHex))
    }

    // MARK: - Uniqueness

    /// Several keyless members coexist (an empty slot never collides),
    /// while two members sharing one real key still refuse.
    @Test func keylessMembersCoexistAndARealKeyStillCannotRepeat() throws {
        func decode(_ members: String) throws -> CeremonyRequest {
            let json =
                #"{"version": 5, "ceremony_id": "c-u", "installed_epoch": 7, "#
                + #""grants": {"op": "none"}, "relays": [], "existing": [], "new": ["#
                + members + "]}"
            return try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
        }
        func member(_ endpoint: String, _ capability: String?) -> String {
            #"{"endpoint_id": ""# + String(repeating: endpoint, count: 32) + "\""
                + (capability.map { #", "capability_pubkey": ""# + $0 + "\"" } ?? "") + "}"
        }
        let keyless = try decode(
            [member("21", nil), member("22", ""), member("23", nil)].joined(separator: ","))
        #expect(keyless.new.count == 3)
        #expect(throws: CeremonyRequestError.duplicateCapabilityKey("23232323…")) {
            _ = try decode(
                [member("21", nil), member("22", Self.keyA), member("23", Self.keyA)]
                    .joined(separator: ","))
        }
    }

    /// One member's endpoint as another's capability key refuses and names
    /// both, whichever list each is in and in either case and order. A new one
    /// is named by its proposed name, else by the start of its endpoint.
    @Test(arguments: [(false, false), (false, true), (true, false)])
    func anEndpointIsNoOtherMembersKey(upperEndpoint: Bool, upperKey: Bool) throws {
        typealias Entry = (uuid: String?, name: String?, endpoint: String, key: String?)
        func decode(_ entries: [Entry]) throws {
            func json(_ entry: Entry) -> String {
                "{" + (entry.uuid.map { #""uuid": "\#($0)", "# } ?? "")
                    + (entry.name.map { #""proposed_petname": "\#($0)", "# } ?? "")
                    + #""endpoint_id": "\#(entry.endpoint)""#
                    + (entry.key.map { #", "capability_pubkey": "\#($0)""# } ?? "") + "}"
            }
            func list(_ entries: [Entry]) -> String { entries.map(json).joined(separator: ",") }
            let request =
                #"{"version": 5, "ceremony_id": "c-x", "installed_epoch": 7, "#
                + #""grants": {"op": "none"}, "relays": [], "existing": ["#
                + list(entries.filter { $0.uuid != nil }) + #"], "new": ["#
                + list(entries.filter { $0.uuid == nil }) + "]}"
            _ = try JSONDecoder().decode(CeremonyRequest.self, from: Data(request.utf8))
        }
        let shared = Self.keyA
        let other = String(repeating: "22", count: 32)
        let endpoint = upperEndpoint ? shared.uppercased() : shared
        let written = upperKey ? shared.uppercased() : shared
        for (first, second, names) in [
            (nil, nil, false), (nil, nil, true), (Self.uuidA, nil, false), (nil, Self.uuidA, false),
            (Self.uuidA, fixtureUUID("dev-b"), false),
        ] as [(String?, String?, Bool)] {
            let holder: Entry = (first, names ? "odin" : nil, endpoint, nil)
            let user: Entry = (second, names ? "thor" : nil, other, written)
            let expected = CeremonyRequestError.capabilityIsEndpoint(
                second ?? (names ? "thor" : "22222222…"),
                of: first ?? (names ? "odin" : "\(endpoint.prefix(8))…"))
            for entries in [[holder, user], [user, holder]] {
                #expect(throws: expected) { try decode(entries) }
            }
            // Each of the two alone is fine.
            try decode([holder])
            try decode([user])
        }
        #expect(
            CeremonyRequestError.capabilityIsEndpoint("thor", of: "odin").errorDescription
                == "Member “thor” has the endpoint_id of member “odin” as its "
                + "capability_pubkey — one key cannot serve two members.")
    }

    /// The same rule in the `existing` loop, which has its own guard: two
    /// keyless existing members decode, while two existing members sharing
    /// one real key still refuse.
    @Test func keylessExistingMembersCoexistAndAnExistingKeyCannotRepeat() throws {
        let uuidB = fixtureUUID("dev-b")
        func decode(_ members: String) throws -> CeremonyRequest {
            let json =
                #"{"version": 5, "ceremony_id": "c-ue", "installed_epoch": 7, "#
                + #""grants": {"op": "none"}, "relays": [], "new": [], "existing": ["#
                + members + "]}"
            return try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
        }
        func member(_ uuid: String, _ endpoint: String, _ capability: String?) -> String {
            #"{"uuid": ""# + uuid + #"", "endpoint_id": ""#
                + String(repeating: endpoint, count: 32) + "\""
                + (capability.map { #", "capability_pubkey": ""# + $0 + "\"" } ?? "") + "}"
        }
        let keyless = try decode(
            [member(Self.uuidA, "31", nil), member(uuidB, "32", "")].joined(separator: ","))
        #expect(keyless.existing.count == 2)
        #expect(throws: CeremonyRequestError.duplicateCapabilityKey(uuidB)) {
            _ = try decode(
                [member(Self.uuidA, "31", Self.keyA), member(uuidB, "32", Self.keyA)]
                    .joined(separator: ","))
        }
    }

    /// A new entry on the endpoint of a member the same request removes,
    /// with a different key, is flagged on its row, by how the key changes:
    /// dropped, replaced or added (endpoints compared case-folded). The
    /// same key, or none on both sides, reads as a re-enrollment, and
    /// another endpoint as neither.
    @Test func aReaddWithADifferentKeyIsFlagged() throws {
        let endpoint = String(repeating: "ab", count: 32)
        let otherKey = String(repeating: "c2", count: 32)
        /// The row of a request that removes `prior` and adds one entry.
        func row(
            _ endpointIDHex: String, _ key: String?, _ prior: CeremonyRequest.Member
        ) throws -> MembershipDiff.NewRow {
            let removing = Baseline(
                lastSignedEpoch: 3, members: [prior], signedRequestDigests: [:])
            let row = try #require(
                Self.diff(
                    removing, new: [.init(endpointIDHex: endpointIDHex, capabilityPubkeyHex: key)]
                ).newMembers.first)
            #expect(row.readd == nil || row.readd?.uuid == prior.name)
            #expect(row.readd?.standing != .removedEarlier)
            #expect(row.readd == nil || row.continuityOfUUID == nil)
            return row
        }
        let keyed = CeremonyRequest.Member(
            name: Self.uuidA, endpointIDHex: endpoint, capabilityPubkeyHex: Self.keyA)
        let keyless = CeremonyRequest.Member(name: Self.uuidA, endpointIDHex: endpoint)
        // The removed member's side, given in upper case: its endpoint still
        // matches, and the same key in another case is still the same key.
        let upper = CeremonyRequest.Member(
            name: Self.uuidA, endpointIDHex: endpoint.uppercased(),
            capabilityPubkeyHex: Self.keyA.uppercased())
        #expect(try row(endpoint.uppercased(), nil, keyed).keyChange == .dropped)
        #expect(try row(endpoint.uppercased(), otherKey, keyed).keyChange == .replaced)
        #expect(try row(endpoint.uppercased(), Self.keyA, keyless).keyChange == .added)
        #expect(try row(endpoint, nil, upper).keyChange == .dropped)
        // "" is no key: it drops a removed member's key and adds nothing to
        // a keyless one.
        #expect(try row(endpoint, "", keyed).keyChange == .dropped)
        for same in [
            try row(endpoint, Self.keyA.uppercased(), keyed), try row(endpoint, Self.keyA, upper),
            try row(endpoint, nil, keyless), try row(endpoint, "", keyless),
        ] {
            #expect(same.readd == nil)
            #expect(same.continuityOfUUID == Self.uuidA)
        }
        let elsewhere = try row(String(repeating: "cd", count: 32), nil, keyed)
        #expect(elsewhere.readd == nil)
        #expect(elsewhere.continuityOfUUID == nil)
    }

    /// What the row and the detail say of a re-added machine, written out.
    @Test func theReaddWordsReadAsRuled() {
        let odin = MembershipDiff.Holder(
            uuid: Self.uuidA, lastPetname: nil, standing: .removedHere, slot: .endpoint)
        #expect(
            NewMemberSummary.heading(reenrollmentOf: nil, readdOf: "odin")
                == "Re-add machine · endpoint matches odin")
        #expect(NewMemberSummary.heading(reenrollmentOf: nil, readdOf: nil) == "Add machine")
        let words: [(ReaddKeyChange, short: String, full: String)] = [
            (.dropped, "key dropped",
             "That member held a capability key; this one holds none, so the key is dropped."),
            (.replaced, "key replaced",
             "That member held a different capability key, so the key is replaced."),
            (.added, "key added",
             "That member held no capability key with this endpoint. This machine holds one, so "
                + "a key is added."),
        ]
        for (change, short, full) in words {
            #expect(
                ApprovalShortCopy.holderLine("odin", odin, in: .endpoint, key: change)
                    == "Same endpoint as odin, removed here · \(short)")
            #expect(
                NewMemberCopy.holderLine("odin", odin, in: .endpoint, key: change)
                    == "Same endpoint as odin, which this request removes. \(full)")
        }
    }

    // MARK: - A key removal is refused

    /// The refusal reads as the operator ruled.
    @Test func theRemovalRefusalReadsAsRuled() {
        #expect(CeremonyError.capabilityKeyRemoved("odin").errorDescription == Self.removalText)
    }

    /// A request that drops a key the record holds is refused at import
    /// (preflight) and again at signing, in both spellings and whether or
    /// not the endpoint changes too, and the record does not move.
    @Test(arguments: [nil, ""] as [String?], [false, true])
    func aKeyRemovalIsRefusedAtBothStages(spelling: String?, rotateEndpoint: Bool) throws {
        let request = Self.removal(
            spelling: spelling, endpoint: rotateEndpoint ? Self.endpointB : Self.endpointA)
        let baseline = Self.keyedBaseline(petnames: [Self.uuidA: "odin"])
        #expect(
            CeremonyEngine.preflight(request: request, baseline: baseline)
                .contains(Self.removalText))
        let store = InMemoryBaselineStore(baseline: baseline)
        #expect(throws: CeremonyError.capabilityKeyRemoved("odin")) {
            _ = try CeremonyEngine.sign(request: request, signer: SoftwareSigner(), store: store)
        }
        #expect(store.baseline == baseline)
    }

    /// With no local name recorded (none, empty or blank), the refusal
    /// names the member by its long id, at both stages.
    @Test(arguments: [nil, "", "  "] as [String?])
    func anUnnamedMemberIsNamedByItsID(petname: String?) throws {
        let request = Self.removal(spelling: nil, endpoint: Self.endpointA)
        let baseline = Self.keyedBaseline(petnames: petname.map { [Self.uuidA: $0] })
        let text = CeremonyError.capabilityKeyRemoved(Self.uuidA).errorDescription ?? ""
        #expect(text.contains(Self.uuidA))
        #expect(CeremonyEngine.preflight(request: request, baseline: baseline).contains(text))
        #expect(throws: CeremonyError.capabilityKeyRemoved(Self.uuidA)) {
            _ = try CeremonyEngine.sign(
                request: request, signer: SoftwareSigner(),
                store: InMemoryBaselineStore(baseline: baseline))
        }
    }

    /// The controls: a member keyless in the record and in the request,
    /// and a keyed member carried with its key, both sign.
    @Test func keylessToKeylessAndKeyedToKeyedBothSign() throws {
        let keyless = Baseline(
            lastSignedEpoch: 3,
            members: [.init(name: Self.uuidA, endpointIDHex: Self.endpointA)],
            signedRequestDigests: [:])
        let carried = Self.removal(spelling: nil, endpoint: Self.endpointB)
        #expect(CeremonyEngine.preflight(request: carried, baseline: keyless).isEmpty)
        _ = try CeremonyEngine.sign(
            request: carried, signer: SoftwareSigner(),
            store: InMemoryBaselineStore(baseline: keyless))

        let keyed = Self.keyedBaseline(petnames: nil)
        let kept = Self.removal(spelling: Self.signableKey, endpoint: Self.endpointA)
        #expect(CeremonyEngine.preflight(request: kept, baseline: keyed).isEmpty)
        _ = try CeremonyEngine.sign(
            request: kept, signer: SoftwareSigner(), store: InMemoryBaselineStore(baseline: keyed))
    }

    // MARK: - The empty slot

    /// The engine's certificate for a keyless member carries an empty
    /// capability slot: its exact signing bytes, rebuilt through the shim
    /// with no key, are in the signed snapshot. The keyed member beside it
    /// is the method's control: its bytes, with its key, are there too.
    @Test func aKeylessMemberIsMintedWithAnEmptySlot() throws {
        let signer = SoftwareSigner()
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let keylessEndpoint = String(repeating: "22", count: 32)
        let keyedEndpoint = String(repeating: "33", count: 32)
        let keyedKey = try #require(Data(hexString: Self.signableKey))
        let request = CeremonyRequest(
            version: 5, ceremonyID: "c-slot", installedEpoch: 0, existing: [],
            new: [
                .init(endpointIDHex: keylessEndpoint, proposedPetname: "relay"),
                .init(endpointIDHex: keyedEndpoint, capabilityPubkeyHex: Self.signableKey),
            ],
            relays: [])
        let uuids = [fixtureUUID("relay"), fixtureUUID("keyed")]
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
        let artifacts = try CeremonyEngine.sign(
            request: request, signer: signer, store: store, allocatedNewUUIDs: uuids, now: now)

        // The shim's signing bytes are the cert domain label, then the
        // payload; the cert carries the payload alone, so the snapshot is
        // searched for that.
        let label = Data("proxenos-device-cert-v3\u{0}".utf8)
        func payload(_ endpointHex: String, _ uuid: String, _ key: Data) throws -> Data {
            let signing = try MeshCertFFI.certSigningBytesSE(
                endpointID: try #require(Data(hexString: endpointHex)),
                deviceUUID: uuid, userID: "operator", role: "member", chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: UInt64(now.timeIntervalSince1970)
                    + CeremonyEngine.defaultValiditySeconds,
                capabilityPubkey: key, issuerPublicKeyX963: signer.publicKeyX963)
            try #require(signing.starts(with: label))
            return signing.dropFirst(label.count)
        }
        let keyless = try payload(keylessEndpoint, uuids[0], Data())
        let keyed = try payload(keyedEndpoint, uuids[1], keyedKey)
        #expect(artifacts.snapshot.range(of: keyed) != nil)
        #expect(artifacts.snapshot.range(of: keyless) != nil)
        #expect(store.baseline?.members.map(\.capabilityPubkeyHex) == [nil, Self.signableKey])
    }

    /// The members a request keeps are minted with the slot the REQUEST
    /// carries: a keyed member with its key, a keyless one with an empty
    /// slot, and one keyless in the record but keyed in the request (a
    /// re-key) with the request's key. Each one's exact signing payload is
    /// in the snapshot, and the record stores each key as requested. The
    /// test above covers new members; this covers the existing loop's own
    /// call.
    @Test func existingMembersAreMintedWithTheirSlots() throws {
        let signer = SoftwareSigner()
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let uuidB = fixtureUUID("dev-b")
        let uuidC = fixtureUUID("dev-c")
        let endpointC = String(repeating: "55", count: 32)
        // A second key the certificate crate accepts, for the re-key.
        let rekey = try Curve25519.Signing.PrivateKey(
            rawRepresentation: Data(repeating: 8, count: 32)
        ).publicKey.rawRepresentation.hexString
        let baseline = Baseline(
            lastSignedEpoch: 3,
            members: [
                .init(name: Self.uuidA, endpointIDHex: Self.endpointA,
                    capabilityPubkeyHex: Self.signableKey),
                .init(name: uuidB, endpointIDHex: Self.endpointB),
                .init(name: uuidC, endpointIDHex: endpointC),
            ],
            signedRequestDigests: [:])
        let request = CeremonyRequest(
            version: 5, ceremonyID: "c-existing-slots", installedEpoch: 3,
            existing: [
                .init(uuid: Self.uuidA, endpointIDHex: Self.endpointA,
                    capabilityPubkeyHex: Self.signableKey),
                .init(uuid: uuidB, endpointIDHex: Self.endpointB),
                .init(uuid: uuidC, endpointIDHex: endpointC, capabilityPubkeyHex: rekey),
            ],
            new: [], relays: [])
        #expect(CeremonyEngine.preflight(request: request, baseline: baseline).isEmpty)
        let store = InMemoryBaselineStore(baseline: baseline)
        let artifacts = try CeremonyEngine.sign(
            request: request, signer: signer, store: store, now: now)

        for (endpointHex, uuid, keyHex) in [
            (Self.endpointA, Self.uuidA, Self.signableKey), (Self.endpointB, uuidB, nil),
            (endpointC, uuidC, rekey),
        ] as [(String, String, String?)] {
            let key = try keyHex.map { try #require(Data(hexString: $0)) } ?? Data()
            let payload = try Self.certPayload(
                endpointHex: endpointHex, uuid: uuid, key: key, signer: signer, now: now)
            #expect(artifacts.snapshot.range(of: payload) != nil, "\(uuid)'s certificate")
        }
        #expect(
            store.baseline?.members.map(\.capabilityPubkeyHex) == [Self.signableKey, nil, rekey])
    }

    // MARK: - Fixtures

    /// A member certificate's payload as the engine mints it: the shim's
    /// signing bytes less the certificate domain label, which the
    /// certificate does not carry.
    private static func certPayload(
        endpointHex: String, uuid: String, key: Data, signer: SoftwareSigner, now: Date
    ) throws -> Data {
        let label = Data("proxenos-device-cert-v3\u{0}".utf8)
        let signing = try MeshCertFFI.certSigningBytesSE(
            endpointID: try #require(Data(hexString: endpointHex)),
            deviceUUID: uuid, userID: "operator", role: "member", chainDepth: 1,
            notBeforeUnix: 0,
            notAfterUnix: UInt64(now.timeIntervalSince1970)
                + CeremonyEngine.defaultValiditySeconds,
            capabilityPubkey: key, issuerPublicKeyX963: signer.publicKeyX963)
        try #require(signing.starts(with: label))
        return signing.dropFirst(label.count)
    }

    private static func removal(spelling: String?, endpoint: String) -> CeremonyRequest {
        CeremonyRequest(
            version: 5, ceremonyID: "c-removal", installedEpoch: 3,
            existing: [
                .init(uuid: uuidA, endpointIDHex: endpoint, capabilityPubkeyHex: spelling)
            ],
            new: [], relays: [])
    }

    private static func keyedBaseline(petnames: [String: String]?) -> Baseline {
        Baseline(
            lastSignedEpoch: 3,
            members: [
                .init(name: uuidA, endpointIDHex: endpointA, capabilityPubkeyHex: signableKey)
            ],
            signedRequestDigests: [:], petnames: petnames)
    }

    /// A one-member record written to storage with `storedKey` in its
    /// capability field, then read back through the stored record's decode.
    private static func reloadedBaseline(storedKey: String) throws -> Baseline {
        let placeholder = String(repeating: "ab", count: 32)
        let written = Baseline(
            lastSignedEpoch: 3,
            members: [.init(name: uuidA, endpointIDHex: endpointA, capabilityPubkeyHex: placeholder)],
            signedRequestDigests: [:])
        let json = try #require(String(data: try JSONEncoder().encode(written), encoding: .utf8))
        #expect(json.contains(placeholder))
        let stored = json.replacingOccurrences(of: placeholder, with: storedKey)
        return try JSONDecoder().decode(Baseline.self, from: Data(stored.utf8))
    }

    private static func diff(
        _ baseline: Baseline?, existing: [CeremonyRequest.Existing] = [],
        new: [CeremonyRequest.New] = []
    ) -> MembershipDiff {
        MembershipDiff.compute(
            baseline: baseline?.members ?? [], baselinePetnames: baseline?.petnames,
            baselineTombstones: baseline?.tombstones, baselineRelays: baseline?.relays,
            keys: baseline?.keys, existing: existing, new: new, requestedRelays: [])
    }
}
