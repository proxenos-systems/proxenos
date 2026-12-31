// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The approval screen's rule: no row a person approves from shows a glyph
// that is not in its value. When a line wraps, the text system may add a
// hyphen at the break, and that hyphen looks like part of an address, a
// name or a confirmation word. ApprovalRows sets every row in a language
// with no hyphenation rules; these tests count what is drawn.

import CoreFoundation
import CryptoKit
import SwiftUI
import Testing

@testable import ProxenosRoot

/// Counts, for every Text drawn, the glyphs against the distinct source
/// characters they come from, over the whole layout. A hyphen the text
/// system adds at a break takes the index of the next line's first
/// character, so it shows as one glyph more than the characters drawn.
/// Validated against the eye on the relay renders before this rule: it
/// counted exactly the hyphens read there, render by render.
private final class GlyphTally: @unchecked Sendable {
    var draws = 0
    var added = 0
    /// Texts whose layout was cut (a line limit, a fixed height): the
    /// text system drew an ellipsis and dropped characters.
    var truncated = 0
    /// The characters each of those drew, to tell which line it was.
    var cut: [Int] = []
}

private struct GlyphCounting: TextRenderer {
    let tally: GlyphTally

    func draw(layout: Text.Layout, in ctx: inout GraphicsContext) {
        var glyphs = 0
        var indices: [Text.Layout.CharacterIndex] = []
        for line in layout {
            for run in line {
                glyphs += run.count
                indices += run.characterIndices
            }
            ctx.draw(line)
        }
        tally.draws += 1
        tally.added += glyphs - Set(indices).count
        if layout.isTruncated {
            tally.truncated += 1
            tally.cut.append(Set(indices).count)
        }
    }
}

/// Counts as `GlyphCounting` does, and paints nothing: for a test that draws
/// hundreds of whole screens in windows. The counts come from the layout, which
/// is there whether or not its lines are painted. With the tall reviews drawn one
/// width at a time, that test took 143 s on a local Mac when it painted, and 95
/// and 90 s when it did not (t13/206).
private struct LayoutCounting: TextRenderer {
    let tally: GlyphTally

    func draw(layout: Text.Layout, in _: inout GraphicsContext) {
        var glyphs = 0
        var indices: [Text.Layout.CharacterIndex] = []
        for line in layout {
            for run in line {
                glyphs += run.count
                indices += run.characterIndices
            }
        }
        tally.draws += 1
        tally.added += glyphs - Set(indices).count
        if layout.isTruncated {
            tally.truncated += 1
            tally.cut.append(Set(indices).count)
        }
    }
}

/// The Form row's text column (the phone's width less the row's insets, as
/// the other layout checks), on the narrowest phone this screen is laid out
/// for and on a common wide one, at the default text size and the two large
/// ones, where lines break inside words.
private let phoneWidths: [CGFloat] = [320, 393]
private let sizes: [DynamicTypeSize] = [.large, .accessibility1, .accessibility5]

@MainActor
private func counted(
    _ rows: some View, _ size: DynamicTypeSize, phoneWidth: CGFloat
) -> GlyphTally {
    let columnWidth = phoneWidth - 64
    let tally = GlyphTally()
    let renderer = ImageRenderer(
        content: VStack(alignment: .leading) { rows }
            .textRenderer(GlyphCounting(tally: tally))
            .environment(\.dynamicTypeSize, size)
            .environment(\.colorScheme, .light)
            .frame(width: columnWidth, alignment: .leading)
            // Height fixed to the content: with an open height the renderer
            // first lays each Text out on one line to measure it, and that
            // pass reads as truncated though the drawn text is whole
            // (measured: same image size either way).
            .fixedSize(horizontal: false, vertical: true))
    renderer.scale = 1
    _ = renderer.uiImage
    return tally
}

// MARK: - Fixtures

/// A valid Ed25519 public key, as lowercase hex, from a one-byte seed.
private func key(_ seed: UInt8) -> String {
    let privateKey = try! Curve25519.Signing.PrivateKey(
        rawRepresentation: Data(repeating: seed, count: 32))
    return privateKey.publicKey.rawRepresentation.map { String(format: "%02x", $0) }.joined()
}

private func endpoint(_ seed: UInt8) -> String { key(seed &+ 100) }

/// Of 400 fixture uuids, the one whose four confirmation words are
/// longest, so the words line breaks inside a word at these sizes.
private let longWordsUUID: String = (0..<400)
    .map { fixtureUUID("w\($0)") }
    .max { (DeviceIdentity.confirmationWords($0) ?? "").count
        < (DeviceIdentity.confirmationWords($1) ?? "").count }!

private let longName = "superconductivity-laboratory"
/// The longest name a request may propose, 64 bytes, with no space to
/// break at.
private let longestName = longName + "-" + longName + "-annex2"
private let seat = fixtureUUID("seat")
private let fsn1 = CeremonyRequest.Relay(
    name: "fsn1", url: "https://fsn1.relay.proxenos.systems", region: "eu-fsn1")
private let beta = CeremonyRequest.Relay(
    name: longName, url: "https://usw1-1.relay.beta.proxenos.systems", region: "us-west")

private let seatMember = CeremonyRequest.Member(
    name: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))
private let wordsMember = CeremonyRequest.Member(
    name: longWordsUUID, endpointIDHex: endpoint(2), capabilityPubkeyHex: key(2))
private let keylessWordsMember = CeremonyRequest.Member(
    name: longWordsUUID, endpointIDHex: endpoint(2))

/// What a new entry on wordsMember's endpoint re-adds.
private typealias Readd = (holder: MembershipDiff.Holder, change: ReaddKeyChange)
private func readd(_ change: ReaddKeyChange, earlier: Bool = false) -> Readd {
    (
        .init(
            uuid: longWordsUUID, lastPetname: earlier ? longName : nil,
            standing: earlier ? .removedEarlier : .removedHere, slot: .endpoint),
        change
    )
}

extension MembershipDiff.NewRow {
    fileprivate init(
        index: Int, proposedPetname: String?, endpointIDHex: String,
        capabilityPubkeyHex: String?, continuityOfUUID: String?, readd: Readd?,
        petnameCollision: MembershipDiff.PriorBearer?
    ) {
        self.init(
            index: index, proposedPetname: proposedPetname, endpointIDHex: endpointIDHex,
            capabilityPubkeyHex: capabilityPubkeyHex, continuityOfUUID: continuityOfUUID,
            endpointHolders: readd.map { [$0.holder] } ?? [], keyChange: readd?.change,
            capabilityKeyHolders: [],
            petnameCollision: petnameCollision)
    }
}

private func emptyDiff(
    newMembers: [MembershipDiff.NewRow] = [],
    removed: [CeremonyRequest.Member] = [],
    unchanged: [CeremonyRequest.Member] = [],
    keyChanged: [MembershipDiff.KeyChange] = [],
    capabilityKeyChanged: [MembershipDiff.CapabilityKeyChange] = [],
    relaysAdded: [CeremonyRequest.Relay] = [],
    relaysRemoved: [CeremonyRequest.Relay] = [],
    relayChanged: [MembershipDiff.RelayChange] = [],
    recordGap: MembershipDiff.RecordGap? = nil
) -> MembershipDiff {
    MembershipDiff(
        newMembers: newMembers, removed: removed, unchanged: unchanged,
        keyChanged: keyChanged, capabilityKeyChanged: capabilityKeyChanged,
        relaysAdded: relaysAdded, relaysRemoved: relaysRemoved,
        relayChanged: relayChanged, recordGap: recordGap)
}

/// A model at epoch 3 with a stored baseline (so the sign button shows),
/// the long name as a petname, and the given request and diff.
@MainActor
private func model(
    members: [CeremonyRequest.Member] = [seatMember],
    existing: [CeremonyRequest.Existing]? = nil,
    new: [CeremonyRequest.New] = [],
    relays: [CeremonyRequest.Relay] = [fsn1],
    baselineRelays: [CeremonyRequest.Relay]? = [fsn1],
    grants: CeremonyRequest.Grants = .none,
    baselineGrants: GrantPlaneBaseline? = nil,
    diff: MembershipDiff
) -> CeremonyModel {
    let model = CeremonyModel()
    model.baseline = Baseline(
        lastSignedEpoch: 3, members: members, signedRequestDigests: [:],
        relays: baselineRelays,
        petnames: Dictionary(uniqueKeysWithValues: members.map { ($0.name, longName) }),
        keyHistory: .whole, grants: baselineGrants)
    model.request = CeremonyRequest(
        version: 5, ceremonyID: "glyphs", installedEpoch: 3,
        existing: existing
            ?? members.map {
                .init(
                    uuid: $0.name, endpointIDHex: $0.endpointIDHex,
                    capabilityPubkeyHex: $0.capabilityPubkeyHex)
            },
        new: new, relays: relays, grants: grants)
    model.diff = diff
    return model
}

private let subject = "123e4567-e89b-12d3-a456-426614174000"
private let t0: UInt64 = 1_800_000_000

private func egressRecord(
    _ id: String, host: String, expiresAt: UInt64 = t0 + 86_400
) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .inferenceEgress,
        binding: .inferenceEgress(
            .init(
                providerScopes: [
                    .init(
                        provider: "openai_compatible", anyEndpointHost: false,
                        endpointHost: host, anyModel: false,
                        models: ["superconductivity-laboratory-instruct"])
                ],
                anyRequestClass: false, requestClasses: ["internationalization"])),
        notBeforeUnix: t0, expiresAtUnix: expiresAt, useCount: nil, humanInLoop: false)
}

/// An ssh-admission record: a reissue pairs when the revoked and the added
/// record differ only in id and window (`GrantDiff.reissueKey`).
private func admissionRecord(_ id: String) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .sshAdmission,
        binding: .sshAdmission(.init(dialerDeviceUUIDs: [seat], targetServices: ["ssh"])),
        notBeforeUnix: t0, expiresAtUnix: t0 + 86_400, useCount: nil, humanInLoop: false)
}

/// An ssh-signing record: its key and destination fingerprints draw as
/// fingerprint chunks, and "any user" as an ANY badge.
private func signingRecord(_ id: String) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .sshSigning,
        binding: .sshSigning(
            .init(
                allowSelfRequester: true, requesterDeviceUUIDs: [],
                keyFingerprints: ["SHA256:superconductivityLaboratoryInternationalization0"],
                kinds: ["userauth"], anyUser: true, users: [], anyDestination: false,
                destHostkeyFingerprints: ["SHA256:internationalizationSuperconductivityLaboratory1"],
                allowUnboundDestination: false, sshsigNamespaces: [])),
        notBeforeUnix: t0, expiresAtUnix: t0 + 86_400, useCount: nil, humanInLoop: false)
}

/// An inference-egress record with ANY host and models chosen by request
/// class: an ANY badge and the dynamic-pointer row.
private func dynamicEgressRecord(_ id: String) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .inferenceEgress,
        binding: .inferenceEgress(
            .init(
                providerScopes: [
                    .init(
                        provider: "openai_compatible", anyEndpointHost: true,
                        endpointHost: "", anyModel: true, models: [])
                ],
                anyRequestClass: false, requestClasses: ["internationalization"])),
        notBeforeUnix: t0, expiresAtUnix: t0 + 86_400, useCount: nil, humanInLoop: false)
}

/// One case per row type a person approves from, each a model that shows
/// that row. `shows` is the fixture's own check that the row is there.
@MainActor
private func cases() -> [(String, CeremonyModel, (CeremonyModel) -> Bool)] {
    let relayHost = "api.superconductivity-laboratory.example"
    let standing = [
        egressRecord("egr-revoked", host: relayHost),
        egressRecord("egr-changed", host: relayHost),
        admissionRecord("adm-superconductivity-old"),
        egressRecord("egr-unchanged", host: relayHost),
    ].map { GrantBaselineRecord($0) }
    let replacement: [CeremonyRequest.GrantRecord] = [
        egressRecord("egr-changed", host: relayHost, expiresAt: t0 + 172_800),
        admissionRecord("adm-superconductivity-new"),
        egressRecord("egr-unchanged", host: relayHost),
        egressRecord("egr-added", host: "added." + relayHost),
        // A non-ASCII host (invented, like every host here under
        // .example): the alarm-coloured row (an AttributedString) and its
        // warning row.
        egressRecord("egr-nonascii", host: "api.supercönductivity-laboratory.example"),
        signingRecord("sign-superconductivity"),
        dynamicEgressRecord("egr-dynamic-internationalization"),
    ]
    return [
        ("re-mint, nothing changed",
         model(diff: emptyDiff(unchanged: [seatMember])),
         { !($0.diff?.hasChanges ?? true) }),
        ("a renewal prepared here",
         {
             let m = CeremonyModel(
                store: InMemoryBaselineStore(
                    baseline: Baseline(
                        lastSignedEpoch: 3, members: [seatMember, wordsMember],
                        signedRequestDigests: [:], relays: [fsn1, beta],
                        petnames: [seat: longName], keyHistory: .whole)),
                files: .temporary(),
                root: RootKey(stored: { _ in nil }, loadOrCreate: { _ in SoftwareSigner() }))
             m.renew()
             return m
         }(),
         { $0.origin == .thisPhone && $0.diff?.unchanged.count == 2 }),
        ("the relay, added here",
         {
             let m = CeremonyModel(
                store: InMemoryBaselineStore(
                    baseline: Baseline(
                        lastSignedEpoch: 3, members: [seatMember], signedRequestDigests: [:],
                        relays: [fsn1], petnames: [seat: longName], keyHistory: .whole)),
                files: .temporary(),
                root: RootKey(stored: { _ in nil }, loadOrCreate: { _ in SoftwareSigner() }),
                adds: PendingAdds(
                    file: FileManager.default.temporaryDirectory
                        .appendingPathComponent("\(UUID().uuidString).json")),
                relay: .madeUp)
             m.rootExists = true
             m.addRelay(without: [])
             return m
         }(),
         {
             $0.origin == .thisPhone && $0.diff?.relaysAdded == [ProxenosRelay.madeUp.relay]
                 && $0.diff?.newMembers.first.map($0.isRelayCoordinator) == true
         }),
        ("refusal banner",
         model(
            existing: [.init(uuid: fixtureUUID("ghost"), endpointIDHex: endpoint(9))],
            diff: emptyDiff()),
         { !$0.preflightRefusals.isEmpty }),
        ("new member, keyed",
         {
             let m = model(
                new: [.init(endpointIDHex: endpoint(3), capabilityPubkeyHex: key(3))],
                diff: emptyDiff(newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(3),
                        capabilityPubkeyHex: key(3), continuityOfUUID: nil,
                        readd: nil, petnameCollision: nil)
                ]))
             m.allocatedNewUUIDs = [longWordsUUID]
             return m
         }(),
         { $0.diff?.newMembers.first?.capabilityPubkeyHex != nil }),
        ("new member, keyless",
         model(
            new: [.init(endpointIDHex: endpoint(4))],
            diff: emptyDiff(newMembers: [
                .init(
                    index: 0, proposedPetname: nil, endpointIDHex: endpoint(4),
                    capabilityPubkeyHex: nil, continuityOfUUID: nil, readd: nil,
                    petnameCollision: nil)
            ])),
         { $0.diff?.newMembers.first?.capabilityPubkeyHex == nil }),
        ("keyless re-add of a removed keyed member",
         model(
            members: [seatMember, wordsMember],
            existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
            new: [.init(endpointIDHex: endpoint(2))],
            diff: emptyDiff(
                newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                        capabilityPubkeyHex: nil, continuityOfUUID: nil,
                        readd: readd(.dropped), petnameCollision: nil)
                ],
                removed: [wordsMember])),
         { $0.diff?.newMembers.first?.keyChange == .dropped }),
        ("re-add of a removed keyed member with another key",
         model(
            members: [seatMember, wordsMember],
            existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
            new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: key(7))],
            diff: emptyDiff(
                newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                        capabilityPubkeyHex: key(7), continuityOfUUID: nil,
                        readd: readd(.replaced), petnameCollision: nil)
                ],
                removed: [wordsMember])),
         { $0.diff?.newMembers.first?.keyChange == .replaced }),
        ("keyed re-add of a removed keyless member",
         model(
            members: [seatMember, keylessWordsMember],
            existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
            new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: key(7))],
            diff: emptyDiff(
                newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                        capabilityPubkeyHex: key(7), continuityOfUUID: nil,
                        readd: readd(.added), petnameCollision: nil)
                ],
                removed: [keylessWordsMember])),
         { $0.diff?.newMembers.first?.keyChange == .added }),
        ("a machine removed earlier, back with its key",
         {
             let m = model(
                new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: key(2))],
                diff: emptyDiff(newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                        capabilityPubkeyHex: key(2), continuityOfUUID: nil,
                        readd: readd(.unchanged, earlier: true), petnameCollision: nil)
                ]))
             m.allocatedNewUUIDs = [longWordsUUID]
             return m
         }(),
         { $0.diff?.newMembers.first?.readd?.standing == .removedEarlier }),
        ("an endpoint and a key that others held, and a late history",
         model(
            members: [wordsMember],
            existing: [
                .init(
                    uuid: longWordsUUID, endpointIDHex: endpoint(6), capabilityPubkeyHex: key(8))
            ],
            diff: emptyDiff(
                keyChanged: [
                    .init(
                        uuid: longWordsUUID, oldEndpointIDHex: endpoint(2),
                        newEndpointIDHex: endpoint(6),
                        holders: [
                            .init(
                                uuid: seat, lastPetname: longestName, standing: .removedEarlier,
                                slot: .capabilityKey)
                        ])
                ],
                capabilityKeyChanged: [
                    .init(
                        uuid: longWordsUUID, oldCapabilityPubkeyHex: key(2),
                        newCapabilityPubkeyHex: key(8),
                        holders: [
                            .init(
                                uuid: longWordsUUID, lastPetname: nil, standing: .changedEarlier,
                                slot: .capabilityKey)
                        ])
                ], recordGap: .before(1234))),
         { $0.diff?.keyChanged.first?.holders.isEmpty == false && $0.diff?.recordGap != nil }),
        ("re-enrollment of a removed member",
         model(
            members: [seatMember, wordsMember],
            existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
            new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: key(2))],
            diff: emptyDiff(
                newMembers: [
                    .init(
                        index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                        capabilityPubkeyHex: key(2), continuityOfUUID: longWordsUUID, readd: nil,
                        petnameCollision: nil)
                ],
                removed: [wordsMember])),
         { $0.diff?.newMembers.first?.continuityOfUUID != nil }),
        ("petname collision",
         model(
            new: [.init(endpointIDHex: endpoint(5), capabilityPubkeyHex: key(5))],
            diff: emptyDiff(newMembers: [
                .init(
                    index: 0, proposedPetname: longName, endpointIDHex: endpoint(5),
                    capabilityPubkeyHex: key(5), continuityOfUUID: nil, readd: nil,
                    petnameCollision: .init(
                        petname: longName, uuid: longWordsUUID, isTombstone: false))
            ])),
         { $0.diff?.newMembers.first?.petnameCollision != nil }),
        ("new member, a long local name typed",
         {
             let m = model(
                new: [.init(endpointIDHex: endpoint(3), capabilityPubkeyHex: key(3))],
                diff: emptyDiff(
                    newMembers: [
                        .init(
                            index: 0, proposedPetname: nil, endpointIDHex: endpoint(3),
                            capabilityPubkeyHex: key(3), continuityOfUUID: nil,
                            readd: nil, petnameCollision: nil)
                    ],
                    unchanged: [seatMember, keylessWordsMember]))
             m.editedPetnames = [longestName]
             return m
         }(),
         { $0.editedPetnames == [longestName] }),
        ("removed member",
         model(
            members: [seatMember, wordsMember],
            existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
            diff: emptyDiff(removed: [wordsMember])),
         { !($0.diff?.removed.isEmpty ?? true) }),
        ("endpoint change, with the key-binding words",
         model(
            members: [wordsMember],
            existing: [
                .init(
                    uuid: longWordsUUID, endpointIDHex: endpoint(6),
                    capabilityPubkeyHex: key(2))
            ],
            diff: emptyDiff(keyChanged: [
                .init(
                    uuid: longWordsUUID, oldEndpointIDHex: endpoint(2),
                    newEndpointIDHex: endpoint(6))
            ])),
         { !($0.diff?.keyChanged.isEmpty ?? true) }),
        ("capability key added",
         model(
            members: [
                .init(name: longWordsUUID, endpointIDHex: endpoint(2), capabilityPubkeyHex: nil)
            ],
            existing: [
                .init(uuid: longWordsUUID, endpointIDHex: endpoint(2), capabilityPubkeyHex: key(7))
            ],
            diff: emptyDiff(capabilityKeyChanged: [
                .init(uuid: longWordsUUID, oldCapabilityPubkeyHex: nil, newCapabilityPubkeyHex: key(7))
            ])),
         { $0.diff?.capabilityKeyChanged.first?.isAddition == true }),
        ("capability key changed",
         model(
            members: [wordsMember],
            existing: [
                .init(uuid: longWordsUUID, endpointIDHex: endpoint(2), capabilityPubkeyHex: key(8))
            ],
            diff: emptyDiff(capabilityKeyChanged: [
                .init(uuid: longWordsUUID, oldCapabilityPubkeyHex: key(2), newCapabilityPubkeyHex: key(8))
            ])),
         { $0.diff?.capabilityKeyChanged.first?.isAddition == false }),
        ("relay authorized",
         model(relays: [fsn1, beta], diff: emptyDiff(relaysAdded: [beta])),
         { !($0.diff?.relaysAdded.isEmpty ?? true) }),
        ("relay de-authorized",
         model(
            relays: [fsn1], baselineRelays: [fsn1, beta],
            diff: emptyDiff(relaysRemoved: [beta])),
         { !($0.diff?.relaysRemoved.isEmpty ?? true) }),
        ("relay changed",
         {
             let moved = CeremonyRequest.Relay(
                name: longName, url: "https://fsn1.relay.proxenos.systems/internationalization",
                region: "eu-fsn1")
             return model(
                relays: [fsn1, moved], baselineRelays: [fsn1, beta],
                diff: emptyDiff(relayChanged: [.init(name: longName, old: beta, new: moved)]))
         }(),
         { !($0.diff?.relayChanged.isEmpty ?? true) }),
        ("LAN-only banner",
         model(relays: [], baselineRelays: nil, diff: emptyDiff(unchanged: [seatMember])),
         { $0.request?.relays.isEmpty == true }),
        ("grant plane: revoked, reissued, added, changed",
         model(
            grants: .replace(
                .init(installedSeq: 3, refreshIntervalSecs: 604_800, records: replacement)),
            baselineGrants: GrantPlaneBaseline(lastSignedSeq: 3, records: standing),
            diff: emptyDiff(unchanged: [seatMember])),
         {
             guard let change = $0.grantDiff?.change else { return false }
             return !change.revoked.isEmpty && !change.reissued.isEmpty
                 && !change.added.isEmpty && !change.changed.isEmpty
         }),
        ("grant plane: rebuilt inventory, revoking everything",
         model(
            grants: .replace(.init(installedSeq: 3, refreshIntervalSecs: nil, records: [])),
            baselineGrants: GrantPlaneBaseline(
                lastSignedSeq: 3, records: standing, rebuiltFromAnchorAtSeq: 3),
            diff: emptyDiff(unchanged: [seatMember])),
         {
             $0.grantDiff?.inventoryRebuilt == true
                 && $0.grantDiff?.change?.revokesEverything == true
         }),
    ]
}

/// Every state of the rows of "Add a machine", with the longest name a machine
/// may propose. Its button is drawn with the two under it.
@MainActor
func newMachineRows() throws -> [(String, AnyView)] {
    let adds = PendingAdds(
        file: FileManager.default.temporaryDirectory
            .appendingPathComponent("rows-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("PendingAdds.json"))
    try adds.add(PendingAdd(uuid: seat, name: "", endpointIDHex: endpoint(1), epoch: 3))
    func phone(
        relay: ProxenosRelay? = nil, members: [CeremonyRequest.Member] = [seatMember],
        relays: [CeremonyRequest.Relay] = [fsn1]
    ) -> CeremonyModel {
        CeremonyModel(
            store: AnchorBackedBaselineStore.healthy(
                Baseline(
                    lastSignedEpoch: 3, members: members, signedRequestDigests: [:],
                    relays: relays, petnames: [seat: longestName])),
            files: .temporary(), adds: adds, relay: relay)
    }
    let identity = try MachineIdentity(
        Data(
            (#"{"endpoint_id":"\#(endpoint(2))","capability_pubkey":"\#(key(2))","#
                + #""proposed_petname":"\#(longestName)"}"#).utf8))
    func adding(_ words: [String]?) -> AnyView {
        let model = phone()
        if let words {
            model.newMachine.take(identity)
            for word in words { model.newMachine.enter(word) }
        }
        return AnyView(NewMachineRows(model: model, chooseFile: {}))
    }
    let files = WaitingMachine.Files(
        urls: [], listName: "snapshot-18446744073709551615.bin", text: "",
        fingerprint: RootFingerprint.short(x963: Data([4])), joinFile: nil)
    let withJoinFile = WaitingMachine.Files(
        urls: [URL(fileURLWithPath: files.listName)], listName: files.listName, text: "",
        fingerprint: files.fingerprint,
        joinFile: JoinFile(name: JoinFile.name(epoch: .max, signed: Date()), text: ""))
    func finish(
        _ files: WaitingMachine.Files?, others: Bool = true, relay: Bool = false,
        unreadable: Bool = false,
        _ answer: CeremonyModel.CodeAnswer? = nil
    ) -> AnyView {
        AnyView(
            FinishRows(
                machine: WaitingMachine(
                    uuid: seat, name: longestName, files: files, rootUnreadable: unreadable,
                    meshHasOthers: others, meshHasRelay: relay),
                othersToConnect: true, check: { _ in nil }, later: {}, answer: answer))
    }
    let older = CeremonyRequest.Member(
        name: fixtureUUID("older"), endpointIDHex: endpoint(3), capabilityPubkeyHex: key(3))
    try BeforeTheRelay(beside: adds).replace(with: [older.name])
    let withRelay = phone(
        relay: .madeUp, members: [seatMember, older, ProxenosRelay.madeUp.member],
        relays: [ProxenosRelay.madeUp.relay])
    try #require(withRelay.toConnect != nil)
    let first = phone()
    let waiting = try #require(first.waiting.first)
    var rows = [
        ("first screen", AnyView(CeremonyRows(model: first, importRequest: {}))),
        ("identity", adding(nil)),
        ("no word", adding([])),
        ("seven words", adding(Array(repeating: "massachusetts", count: 7))),
        ("no match", adding(Array(repeating: "massachusetts", count: 8))),
        ("the name", adding(identity.words)),
        ("finish, no relay", finish(files)),
        ("finish, relay, first machine", finish(files, others: false, relay: true)),
        ("finish, wrong code", finish(files, .wrong)),
        ("finish, joined", finish(files, .joined)),
        ("finish, no files", finish(nil)),
        ("finish, no key", finish(nil, unreadable: true)),
        ("the question", AnyView(JoinQuestionRows(model: first, machine: waiting))),
        ("finish, the join file", finish(withJoinFile, relay: true)),
        ("first screen, no managed relay", AnyView(RelayRows(model: phone(relay: .madeUp)))),
        ("first screen, the managed relay", AnyView(RelayRows(model: withRelay))),
        ("before the relay's review", AnyView(AddRelayRows {})),
        (
            "connect the first machine",
            AnyView(ConnectRows(toConnect: nil, olderWaits: false, addFirst: {}))
        ),
        (
            "connect the others",
            AnyView(
                ConnectRows(
                    toConnect: .init(files: withJoinFile), olderWaits: true, addFirst: nil))
        ),
        (
            "connect the others, no files",
            AnyView(ConnectRows(toConnect: .init(files: nil), olderWaits: false, addFirst: nil))
        ),
    ]
    try Data("{ not a list".utf8).write(to: adds.file)
    let unreadable = phone()
    try #require(unreadable.waitingUnreadable)
    rows.append(
        ("list unreadable", AnyView(CeremonyRows(model: unreadable, importRequest: {}))))
    return rows
}

@MainActor
private func detailRows(_ model: CeremonyModel, _ index: Int) -> ChangeDetailRows {
    ChangeDetailRows(model: model, index: .constant(index), back: {})
}

struct ApprovalScreenGlyphs {
    /// THE RULE: on every row type, at 320 and 393 pt and at the default
    /// and the largest text sizes, no glyph is ADDED to the text (no drawn
    /// glyph without a character of its own), and no text is CUT (no layout
    /// truncated: a cut draws an ellipsis and drops characters). Every case
    /// also shows the sign button, the validity line and the grant plane's
    /// own rows. The detail of each change in each case is held to the same
    /// rule: the explanations and the whole values are there.
    /// So are the icon guide, the unchanged members and the review's header.
    @MainActor
    @Test func noRowShowsAGlyphItsValueDoesNotHold() throws {
        let addMachine = try newMachineRows()
        for width in phoneWidths {
            for size in sizes {
                let at = "\(Int(width)) pt, \(size)"
                expectWhole(counted(IconGuideRows(), size, phoneWidth: width), "icon guide, \(at)")
                for origin in [RequestOrigin.file, .thisPhone] {
                    expectWhole(
                        counted(
                            ReviewHeader(origin: origin, pendingEpoch: .max), size,
                            phoneWidth: width),
                        "header, \(origin), \(at)")
                }
                expectWhole(counted(RenewRows {}, size, phoneWidth: width), "renew, \(at)")
                for (name, rows) in addMachine {
                    expectWhole(counted(rows, size, phoneWidth: width), "\(name), \(at)")
                }
            }
        }
        for (name, model, shows) in cases() {
            #expect(shows(model), "\(name): the fixture does not show its row")
            for width in phoneWidths {
                for size in sizes {
                    let at = "\(name), \(Int(width)) pt, \(size)"
                    expectWhole(
                        counted(ApprovalRows(model: model), size, phoneWidth: width), at)
                    if model.diff?.unchanged.isEmpty == false {
                        expectWhole(
                            counted(UnchangedMembersRows(model: model), size, phoneWidth: width),
                            "\(at), unchanged members")
                    }
                    // The same rule for the full text: every change's detail.
                    for index in ApprovalChange.list(model.diff, model.grantDiff).indices {
                        expectWhole(
                            counted(detailRows(model, index), size, phoneWidth: width),
                            "\(at), detail \(index + 1)")
                    }
                }
            }
        }
    }

    private func expectWhole(_ drawn: GlyphTally, _ at: String) {
        #expect(drawn.draws > 0, "\(at): nothing was drawn")
        #expect(
            drawn.added == 0, "\(at): \(drawn.added) glyph(s) added over \(drawn.draws) texts")
        #expect(
            drawn.truncated == 0, "\(at): \(drawn.truncated) of \(drawn.draws) texts cut")
    }

    /// The premise the rule rests on: the OS reports no hyphenation rules
    /// for the rows' language. This alone is NOT evidence the setting
    /// works: it also reads false for "und", which still hyphenates. It is
    /// here to fail if the OS ever reports hyphenation rules for the
    /// chosen language; the glyph count above is the check of record.
    @Test func theRowsLanguageHasNoHyphenationRules() {
        let locale = Locale(identifier: ApprovalRows.typesettingLanguageIdentifier)
        #expect(!CFStringIsHyphenationAvailableForLocale(locale as CFLocale))
    }
}

// MARK: - The re-add warning, on the screen

/// The character count of every Text drawn, in drawing order.
final class DrawnLengths: @unchecked Sendable {
    var texts: [DrawnText] = []
}

/// What identifies a drawn Text: its characters, and its width on one line,
/// which also tells apart two texts of one length.
struct DrawnText: Hashable {
    let length: Int
    let width: CGFloat
}

struct LengthRecording: TextRenderer {
    let record: DrawnLengths

    func draw(layout: Text.Layout, in ctx: inout GraphicsContext) {
        var indices = Set<Text.Layout.CharacterIndex>()
        var width: CGFloat = 0
        for line in layout {
            for run in line {
                indices.formUnion(run.characterIndices)
            }
            width += line.typographicBounds.width
            ctx.draw(line)
        }
        record.texts.append(.init(length: indices.count, width: (width * 10).rounded() / 10))
    }
}

/// The length of every Text the real approval screen draws for `model`,
/// sorted. Laid out wide enough that no line wraps: what is drawn, not how
/// it breaks, is the question here.
@MainActor
private func drawnLengths(_ model: CeremonyModel) -> [Int] {
    drawnLengths(of: ApprovalRows(model: model))
}

@MainActor
func drawnLengths(of rows: some View) -> [Int] {
    drawnTexts(of: rows).map(\.length).sorted()
}

@MainActor
func drawnTexts(of rows: some View) -> [DrawnText] {
    let record = DrawnLengths()
    let renderer = ImageRenderer(
        content: VStack(alignment: .leading) { rows }
            .textRenderer(LengthRecording(record: record))
            .environment(\.dynamicTypeSize, .large)
            .environment(\.colorScheme, .light)
            .frame(width: 2000, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true))
    renderer.scale = 1
    _ = renderer.uiImage
    return record.texts
}

/// `a` less `b`, as multisets of lengths, sorted.
private func lengthsLess(_ a: [Int], _ b: [Int]) -> [Int] {
    var rest = a
    for length in b {
        if let at = rest.firstIndex(of: length) { rest.remove(at: at) }
    }
    return rest.sorted()
}

/// A model whose request adds a new member at endpoint(2) holding `newKey`,
/// after two members were removed: by the same request, or by an `earlier`
/// one. The first removed member is unrelated (endpoint(6)). The second,
/// `removedKey` its recorded key, sat at `removedEndpoint`: at endpoint(2)
/// the new entry re-adds it, elsewhere it does not. Every member has its own
/// name, each of a different length, so a warning naming the wrong member is
/// a line of another length.
@MainActor
private func readdModel(
    earlier: Bool, removedEndpoint: String, removedKey: String?, newKey: String?
) -> CeremonyModel {
    let unrelated = CeremonyRequest.Member(
        name: fixtureUUID("other"), endpointIDHex: endpoint(6), capabilityPubkeyHex: key(6))
    let removed = CeremonyRequest.Member(
        name: longWordsUUID, endpointIDHex: removedEndpoint, capabilityPubkeyHex: removedKey)
    let readdModel = model(
        members: earlier ? [seatMember] : [seatMember, unrelated, removed],
        existing: [.init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))],
        new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: newKey)],
        diff: emptyDiff())
    // The seat keeps model()'s petname (longName, 28 characters).
    if earlier {
        readdModel.baseline?.tombstones = zip([unrelated, removed], readdNames).map {
            .init(uuid: $0.name, lastPetname: $1)
        }
        readdModel.baseline?.keyHistory?.record(epoch: 3, before: [unrelated, removed], after: [])
    } else {
        readdModel.baseline?.petnames?[unrelated.name] = readdNames[0]
        readdModel.baseline?.petnames?[removed.name] = readdNames[1]
    }
    // The diff the import makes, so the row is the matcher's own.
    if let baseline = readdModel.baseline, let request = readdModel.request {
        readdModel.diff = MembershipDiff.compute(
            baseline: baseline.members, baselinePetnames: baseline.petnames,
            baselineTombstones: baseline.tombstones, baselineRelays: baseline.relays,
            keys: baseline.keys, existing: request.existing, new: request.new, requestedRelays: request.relays)
    }
    return readdModel
}

/// The unrelated member's name, then the re-added one's.
private let readdNames = ["unrelated-removed-node", "removed-machine"]

struct ApprovalScreenReadd {
    /// The screen's new-member row shows the re-add warning the matcher
    /// finds, for each kind of key change, for a member that this request
    /// removes and for one that an earlier request removed. The screen draws
    /// one Text per line and Text.Layout gives no characters, so each line
    /// is found by its length: the screen re-adding a removed member draws,
    /// beyond its twin whose removed member had another endpoint, exactly
    /// the warning line of that kind and the re-add heading in each drawing
    /// pass, and the twin draws only the plain heading in their place. A
    /// member removed earlier also brings "check with the sender", which
    /// one removed here has on its removal, in the twin too. The warning
    /// names the re-added member: every name has its own length, so another
    /// member's name is caught. This pins that the screen hands the
    /// matcher's result, its member and its change, to the row; the full
    /// sentence is pinned in the detail, below.
    @MainActor
    @Test(arguments: [false, true])
    func theScreenDrawsTheReaddWarning(earlier: Bool) throws {
        let plainHeading = ApprovalShortCopy.addMachine.count
        let name = readdNames[1]
        // Each change: the removed member's key and the new entry's. The
        // same key again is a re-enrollment when this request removes the
        // member, so it is told here only of an earlier removal.
        var kinds: [(ReaddKeyChange, String?, String?)] = [
            (.dropped, key(2), nil), (.replaced, key(2), key(7)), (.added, nil, key(7)),
        ]
        if earlier { kinds.append((.unchanged, key(2), key(2))) }
        func line(_ name: String, _ change: ReaddKeyChange) -> Int {
            ApprovalShortCopy.holderLine(
                name, readd(change, earlier: earlier).holder, in: .endpoint, key: change
            ).count
        }
        // Lengths identify the lines only if they differ: the kinds for the
        // re-added member's name, every name from every other, and any
        // kind's line naming another member from every kind's line naming
        // the re-added one.
        let lineLengths = kinds.map { line(name, $0.0) }
        try #require(Set(lineLengths).count == kinds.count, "warning lengths \(lineLengths)")
        let names = readdNames + [longName]
        try #require(Set(names.map(\.count)).count == names.count)
        for other in names where other != name {
            let otherLengths = kinds.map { line(other, $0.0) }
            try #require(
                Set(otherLengths).isDisjoint(with: lineLengths),
                "\(other)'s warning lengths \(otherLengths) meet \(lineLengths)")
        }
        for (change, removedKey, newKey) in kinds {
            let back = readdModel(
                earlier: earlier, removedEndpoint: endpoint(2), removedKey: removedKey,
                newKey: newKey)
            let twin = readdModel(
                // Another key where the new entry brings the removed one's
                // back: the twin's row would name its holder.
                earlier: earlier, removedEndpoint: endpoint(5),
                removedKey: change == .unchanged ? key(8) : removedKey, newKey: newKey)
            #expect(back.preflightRefusals.isEmpty, "\(change): refused")
            #expect(twin.preflightRefusals.isEmpty, "\(change): twin refused")
            let drawn = drawnLengths(back)
            let twinDrawn = drawnLengths(twin)
            let beyond = lengthsLess(drawn, twinDrawn)
            let twinBeyond = lengthsLess(twinDrawn, drawn)
            // The renderer draws the screen more than once (measured:
            // twice), so each line counts once per pass. In every pass
            // where the twin draws its plain heading, the screen draws
            // the re-add heading and this change's warning instead.
            let passes = twinBeyond.count
            #expect(passes > 0, "\(change): no heading differs from the twin's")
            #expect(
                twinBeyond == Array(repeating: plainHeading, count: passes),
                "\(change): the twin drew beyond it \(twinBeyond)")
            let once = [line(name, change), ApprovalShortCopy.readdMachine(name).count]
                + (earlier ? [ApprovalShortCopy.checkWithSender.count] : [])
            #expect(
                beyond == Array(repeating: once, count: passes).flatMap { $0 }.sorted(),
                "\(change): drawn beyond the twin \(beyond)")
        }
    }
}

struct ApprovalScreenHolders {
    /// The screen draws who last held a changed endpoint or key and a new
    /// machine's key, a member's own earlier endpoint, and from which epoch
    /// on this phone holds earlier keys. Found by length, as above: each line
    /// is drawn when the diff holds its fact and not when it does not.
    @MainActor
    @Test func theScreenDrawsTheHolderLines() throws {
        func holder(
            _ uuid: String, _ standing: MembershipDiff.Holder.Standing,
            in slot: MembershipDiff.KeySlot = .capabilityKey
        ) -> MembershipDiff.Holder {
            .init(uuid: uuid, lastPetname: "loki", standing: standing, slot: slot)
        }
        func drawn(
            endpoint endpointHolder: MembershipDiff.Holder? = nil,
            key keyHolder: MembershipDiff.Holder? = nil,
            new newHolder: MembershipDiff.Holder? = nil,
            newEndpoint: [MembershipDiff.Holder] = [], change: ReaddKeyChange? = nil,
            gap: MembershipDiff.RecordGap? = nil
        ) -> [Int] {
            drawnLengths(
                model(
                    existing: [
                        .init(uuid: seat, endpointIDHex: endpoint(6), capabilityPubkeyHex: key(8))
                    ],
                    new: [.init(endpointIDHex: endpoint(3), capabilityPubkeyHex: key(3))],
                    diff: emptyDiff(
                        newMembers: [
                            .init(
                                index: 0, proposedPetname: nil, endpointIDHex: endpoint(3),
                                capabilityPubkeyHex: key(3), continuityOfUUID: nil,
                                endpointHolders: newEndpoint, keyChange: change,
                                capabilityKeyHolders: newHolder.map { [$0] } ?? [],
                                petnameCollision: nil)
                        ],
                        keyChanged: [
                            .init(
                                uuid: seat, oldEndpointIDHex: endpoint(1),
                                newEndpointIDHex: endpoint(6),
                                holders: endpointHolder.map { [$0] } ?? [])
                        ],
                        capabilityKeyChanged: [
                            .init(
                                uuid: seat, oldCapabilityPubkeyHex: key(1),
                                newCapabilityPubkeyHex: key(8),
                                holders: keyHolder.map { [$0] } ?? [])
                        ], recordGap: gap)))
        }
        let plain = drawn()
        let other = longWordsUUID
        var cases: [([Int], String)] = [
            (
                drawn(endpoint: holder(other, .removedEarlier)),
                "Endpoint is the capability key of loki, removed earlier"
            ),
            (
                drawn(endpoint: holder(seat, .changedEarlier, in: .endpoint)),
                "This member held this endpoint before"
            ),
            (
                drawn(endpoint: holder(seat, .changedEarlier)),
                "This endpoint was this member's capability key before"
            ),
            (
                drawn(key: holder(other, .changedEarlier)),
                "Same capability key as loki, changed earlier"
            ),
            (
                drawn(key: holder(seat, .changedEarlier)),
                "This member held this capability key before"
            ),
            (drawn(new: holder(other, .changedHere)), "Same capability key as loki, changed here"),
            (drawn(gap: .before(1234)), "Keys given up before epoch 1234 are not on record"),
            (drawn(gap: .noMemberList), "No member list on this phone to compare keys with"),
        ]
        // Two holders of a new machine's endpoint: what became of the key
        // stands on the first line alone.
        let first = "Same endpoint as loki, changed here · key dropped"
        let one = drawn(newEndpoint: [holder(other, .changedHere, in: .endpoint)], change: .dropped)
        let two = drawn(
            newEndpoint: [
                holder(other, .changedHere, in: .endpoint), holder(other, .changedHere),
            ], change: .dropped)
        cases.append((one, first))
        for (lengths, line) in cases {
            let beyond = lengthsLess(lengths, plain)
            #expect(!beyond.isEmpty && Set(beyond) == [line.count], "\(line): \(beyond)")
            #expect(lengthsLess(plain, lengths).isEmpty, "\(line)")
        }
        let second = "Endpoint is the capability key of loki, changed here"
        #expect(Set(lengthsLess(two, one)) == [second.count] && lengthsLess(one, two).isEmpty)
    }

    /// The heading of a re-enrollment has the end of the id when another
    /// member bears the name, and only then.
    @MainActor
    @Test func theScreenSaysWhichOfOneNameReEnrolls() {
        func drawn(_ seatName: String) -> [Int] {
            let shown = model(
                members: [seatMember, wordsMember],
                existing: [
                    .init(uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))
                ],
                new: [.init(endpointIDHex: endpoint(2), capabilityPubkeyHex: key(2))],
                diff: emptyDiff(
                    newMembers: [
                        .init(
                            index: 0, proposedPetname: nil, endpointIDHex: endpoint(2),
                            capabilityPubkeyHex: key(2), continuityOfUUID: longWordsUUID,
                            readd: nil, petnameCollision: nil)
                    ], removed: [wordsMember]))
            shown.baseline?.petnames?[seat] = seatName
            return drawnLengths(shown)
        }
        // The seat has no row here, so its name shows only through the heading.
        let (alone, shared) = (drawn("studio"), drawn(longName))
        let plain = "Re-enroll \(longName) · same keys, new identity"
        let told = "Re-enroll \(longName) (…\(longWordsUUID.suffix(12))) · same keys, new identity"
        #expect(Set(lengthsLess(alone, shared)) == [plain.count])
        #expect(Set(lengthsLess(shared, alone)) == [told.count])
    }
}

/// One of every change, in the order the review shows them.
@MainActor
private func everyChange() throws -> (CeremonyModel, [ApprovalChange]) {
    let standing = [
        egressRecord("egr-revoked", host: "a.example"),
        egressRecord("egr-changed", host: "a.example"), admissionRecord("adm-old"),
    ].map { GrantBaselineRecord($0) }
    let added = MembershipDiff.NewRow(
        index: 0, proposedPetname: longName, endpointIDHex: endpoint(2),
        capabilityPubkeyHex: nil, continuityOfUUID: nil, readd: readd(.dropped),
        petnameCollision: .init(petname: longName, uuid: seat, isTombstone: false))
    let moved = MembershipDiff.KeyChange(
        uuid: seat, oldEndpointIDHex: endpoint(1), newEndpointIDHex: endpoint(6))
    let rekeyed = MembershipDiff.CapabilityKeyChange(
        uuid: seat, oldCapabilityPubkeyHex: key(1), newCapabilityPubkeyHex: key(8))
    let rezoned = MembershipDiff.RelayChange(
        name: "fsn1", old: fsn1, new: .init(name: "fsn1", url: fsn1.url, region: "eu-hel1"))
    let model = model(
        members: [seatMember, wordsMember],
        existing: [.init(uuid: seat, endpointIDHex: endpoint(6), capabilityPubkeyHex: key(8))],
        new: [.init(endpointIDHex: endpoint(2))],
        grants: .replace(
            .init(
                installedSeq: 3, refreshIntervalSecs: 604_800,
                records: [
                    egressRecord("egr-changed", host: "a.example", expiresAt: t0 + 172_800),
                    admissionRecord("adm-new"), egressRecord("egr-added", host: "b.example"),
                ])),
        baselineGrants: GrantPlaneBaseline(lastSignedSeq: 3, records: standing),
        diff: emptyDiff(
            newMembers: [added], removed: [wordsMember], keyChanged: [moved],
            capabilityKeyChanged: [rekeyed], relaysAdded: [beta], relaysRemoved: [beta],
            relayChanged: [rezoned]))
    model.allocatedNewUUIDs = [longWordsUUID]
    let grants = try #require(model.grantDiff?.change)
    return (
        model,
        [
            .newMember(added), .removedMember(wordsMember), .endpoint(moved),
            .capabilityKey(rekeyed), .relayAdded(beta), .relayRemoved(beta),
            .relayMoved(rezoned),
            .grantRevoked(try #require(grants.revoked.first)),
            .grantReissued(try #require(grants.reissued.first)),
            .grantAdded(try #require(grants.added.first)),
            .grantChanged(try #require(grants.changed.first)),
        ]
    )
}

/// The Form's list under `view`.
@MainActor
private func scrollView(in view: UIView) -> UIScrollView? {
    if let found = view as? UIScrollView { return found }
    return view.subviews.lazy.compactMap { scrollView(in: $0) }.first
}

struct ApprovalFormLayout {
    /// The same rule in the screens themselves. A row's stacks divide a
    /// fixed height between their lines, and can cut one while room is left
    /// under another (seen in a window: a removed member's confirmation
    /// words, a changed member's new endpoint). The renderer above leaves
    /// the height open and cannot see that, so this hosts each screen in a
    /// window, at four phone widths and an iPad's, and at four text sizes:
    /// the default, the largest ordinary one, and the smallest and the
    /// largest accessibility ones. A line may wrap whole at a narrow width
    /// and be cut at a wider one, so the widths span the phones' range; the
    /// ones between are not judged, nor is an iPad's own row layout.
    ///
    /// A failure names the screen, the request (the LAN-only banner is one),
    /// the width and the size.
    @MainActor
    @Test func noFormRowCutsItsText() async throws {
        let scene = try #require(
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let widths: [CGFloat] = [320, 375, 402, 440, 834]
        let windows = widths.map { _ in UIWindow(windowScene: scene) }
        defer { windows.forEach { $0.isHidden = true } }
        func settle(_ tallies: [GlyphTally]) async throws {
            var last: [Int] = []
            for _ in 0..<100 where tallies.contains { $0.draws == 0 } || tallies.map(\.draws) != last {
                last = tallies.map(\.draws)
                try await Task.sleep(for: .milliseconds(40))
            }
            #expect(tallies.map(\.draws) == last, "still drawing after 4 s")
        }
        /// The screen at each of `widths`, each in its own window; the windows
        /// left over are empty.
        func drawn(
            _ screen: some View, _ size: DynamicTypeSize, _ widths: [CGFloat]
        ) async throws -> [GlyphTally] {
            for window in windows.dropFirst(widths.count) {
                window.isHidden = true
                window.rootViewController = nil
            }
            let windows = windows.prefix(widths.count)
            let tallies = widths.map { _ in GlyphTally() }
            for (index, window) in windows.enumerated() {
                window.overrideUserInterfaceStyle = .light
                // Tall enough for every row: a Form draws only the rows
                // inside the window.
                window.frame = CGRect(
                    x: 0, y: 0, width: widths[index],
                    height: size == .accessibility5 ? 60_000 : 20_000)
                window.rootViewController = UIHostingController(
                    rootView: NavigationStack { screen }
                        .textRenderer(LayoutCounting(tally: tallies[index]))
                        .environment(\.dynamicTypeSize, size))
                window.isHidden = false
            }
            try await settle(tallies)
            // A row may draw before its height is final. Judge only what is
            // drawn once the layout rests: a change of appearance draws
            // every text again, in place.
            for tally in tallies {
                (tally.draws, tally.added, tally.truncated, tally.cut) = (0, 0, 0, [])
            }
            for window in windows { window.overrideUserInterfaceStyle = .dark }
            try await settle(tallies)
            return tallies
        }
        /// `tall` draws one width at a time: five windows of a review many
        /// screens long take several times as long together as one by one
        /// (t13/206). For the short screens it is the other way round.
        func expectWhole(_ name: String, _ screen: some View, tall: Bool = false) async throws {
            for size in [DynamicTypeSize.large, .xxxLarge, .accessibility1, .accessibility5] {
                for shown in tall ? widths.map({ [$0] }) : [widths] {
                    for (window, tally) in zip(windows, try await drawn(screen, size, shown)) {
                        let at = "\(name), \(Int(window.frame.width)) pt, \(size)"
                        #expect(tally.draws > 0, "\(at): nothing was drawn")
                        #expect(
                            tally.truncated == 0,
                            "\(at): of \(tally.draws) texts, cut to these lengths: \(tally.cut)")
                        #expect(tally.added == 0, "\(at): \(tally.added) glyphs not in the text")
                        // A Form draws only the rows inside the window: one
                        // that does not fit has rows this never judged.
                        let list = try #require(scrollView(in: window), "\(at): no list")
                        let needed = list.contentSize.height + list.adjustedContentInset.top
                            + list.adjustedContentInset.bottom
                        #expect(
                            needed <= window.frame.height,
                            "\(at): needs \(needed) pt of \(window.frame.height), rows not drawn")
                    }
                }
            }
        }
        let every = try everyChange().0
        every.baseline?.petnames = [seat: "studio", longWordsUUID: "laptop"]
        for index in ApprovalChange.list(every.diff, every.grantDiff).indices {
            try await expectWhole(
                "detail \(index + 1)", ChangeDetailView(model: every, index: index))
        }
        // Between them the cases show every kind of row ApprovalRows has.
        // The states of this phone's own records follow them.
        for (name, model, _) in cases() {
            // A review that lists grants is the tall one.
            try await expectWhole(
                name, ReviewView(model: model, close: {}), tall: model.grantDiff?.change != nil)
            if model.diff?.unchanged.isEmpty == false {
                try await expectWhole(
                    "\(name), unchanged members", UnchangedMembersView(model: model))
            }
        }
        let states: [(String, (CeremonyModel) -> Void)] = [
            ("restored phone", { $0.witnessIntact = false }),
            ("records recovered", { $0.recoveredBaseline = $0.baseline; $0.baseline = nil }),
            ("records lost", { $0.baseline = nil }),
            ("records unreadable", { $0.baseline = nil; $0.baselineCorrupt = true; $0.witnessIntact = false }),
        ]
        for (name, enter) in states {
            let model = model(diff: emptyDiff(unchanged: [seatMember]))
            enter(model)
            try await expectWhole(name, ReviewView(model: model, close: {}))
        }
        try await expectWhole("icon guide", IconGuideView())
        for (name, rows) in try newMachineRows() {
            try await expectWhole(name, Form { rows })
        }
    }

    /// Signing clears the request and reloads the records while the review is
    /// still on screen, sliding away. It must not show the next epoch there,
    /// with a sign button (future/0066).
    @MainActor
    @Test func theReviewIsEmptyOnceItsRequestIsGone() async throws {
        let scene = try #require(
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        let model = model(diff: emptyDiff(unchanged: [seatMember]))
        let tally = GlyphTally()
        window.overrideUserInterfaceStyle = .light
        window.frame = CGRect(x: 0, y: 0, width: 393, height: 12_000)
        window.rootViewController = UIHostingController(
            rootView: NavigationStack { ReviewView(model: model, close: {}) }
                .textRenderer(GlyphCounting(tally: tally)))
        window.isHidden = false
        for _ in 0..<100 where tally.draws == 0 { try await Task.sleep(for: .milliseconds(40)) }
        try #require(tally.draws > 0, "the review was never drawn")

        model.request = nil
        model.diff = nil
        // Let the change land, then have whatever is left drawn again.
        try await Task.sleep(for: .milliseconds(500))
        tally.draws = 0
        window.overrideUserInterfaceStyle = .dark
        try await Task.sleep(for: .milliseconds(1_000))
        #expect(tally.draws == 0, "\(tally.draws) texts drawn with no request")
        #expect(model.pendingEpoch != nil, "the records would still offer an epoch")
    }
}

struct ApprovalUnchangedAndReadback {
    /// The list holds every unchanged member's name and identity line, says
    /// which one holds no capability key, and nothing else. Texts are found
    /// by length, as above.
    @MainActor
    @Test func theListDrawsEveryUnchangedMember() throws {
        let model = model(
            members: [seatMember, keylessWordsMember],
            diff: emptyDiff(unchanged: [seatMember, keylessWordsMember]))
        model.baseline?.petnames = [seat: "studio"]
        let once = [
            "studio", MemberRow.identityDetail(seat),
            // No local name: the end of the member id stands in for it.
            "…\(longWordsUUID.suffix(12))", MemberRow.identityDetail(longWordsUUID),
            "No capability key",
        ].map(\.count)
        let drawn = drawnLengths(of: UnchangedMembersRows(model: model))
        let passes = drawn.count / once.count
        #expect(passes > 0, "drew \(drawn)")
        #expect(
            drawn == Array(repeating: once, count: passes).flatMap { $0 }.sorted(),
            "drew \(drawn), expected \(once.sorted()) per pass")
    }

    /// The review offers the list exactly when something is unchanged: the
    /// count and the link, beyond a twin with nothing unchanged.
    @MainActor
    @Test func theReviewLinksTheListWhenSomethingIsUnchanged() {
        func texts(_ unchanged: [CeremonyRequest.Member]) -> [Int] {
            drawnLengths(
                model(
                    members: [seatMember, wordsMember],
                    diff: emptyDiff(removed: [wordsMember], unchanged: unchanged)))
        }
        let (with, without) = (texts([seatMember]), texts([]))
        let beyond = lengthsLess(with, without)
        let once = ["1 unchanged", ApprovalShortCopy.viewUnchanged].map(\.count)
        let passes = beyond.count / once.count
        #expect(passes > 0, "no count and no link")
        #expect(beyond == Array(repeating: once, count: passes).flatMap { $0 }.sorted())
        #expect(lengthsLess(without, with).isEmpty)
    }

    /// The typed name stands under its field in full, exactly as signing
    /// records it, and a blank one, which records no name, shows no line.
    @MainActor
    @Test func theReviewReadsTheTypedNameBack() throws {
        #expect(longestName.utf8.count == 64)
        #expect(ApprovalShortCopy.localName("lab-2") == "Local name: lab-2")
        #expect(ApprovalShortCopy.localName(" lab-2 ") == "Local name:  lab-2 ")
        #expect(ApprovalShortCopy.localName("") == nil)
        #expect(ApprovalShortCopy.localName(" \n") == nil)

        let (_, typed, _) = try #require(
            cases().first { $0.0 == "new member, a long local name typed" })
        let with = drawnLengths(typed)
        typed.editedPetnames = [" "]
        let without = drawnLengths(typed)
        let beyond = lengthsLess(with, without)
        #expect(!beyond.isEmpty, "the name is not drawn")
        #expect(beyond.allSatisfy { $0 == "Local name: ".count + 64 }, "drew beyond it \(beyond)")
        #expect(lengthsLess(without, with).isEmpty)
    }
}

struct ApprovalChangeDetail {
    /// What VoiceOver reads on a Details control. Only the wording: a test
    /// process has no accessibility tree to find the controls in.
    @Test func theDetailsControlSaysWhichChangeItOpens() {
        #expect(ApprovalShortCopy.details(index: 0, count: 7) == "Details, change 1 of 7")
        #expect(ApprovalShortCopy.details(index: 6, count: 7) == "Details, change 7 of 7")
    }

    /// The list Previous and Next step through holds every change, none
    /// missing, and the warning sits on exactly the relay, removal and key
    /// changes. The taps themselves are not tested here.
    @MainActor
    @Test func theDetailStepsThroughEveryChange() throws {
        let (model, expected) = try everyChange()
        let changes = ApprovalChange.list(model.diff, model.grantDiff)
        #expect(changes == expected)
        #expect(
            changes.map(\.checkWithSender)
                == [false, true, true, true, true, true, true, false, false, false, false])
    }

    /// The text a short line leaves out is whole in the detail, with every
    /// value uncut.
    @MainActor
    @Test func theDetailHoldsTheFullTextAndValues() throws {
        let (model, changes) = try everyChange()
        let details = changes.map { ChangeDetail($0, model: model) }
        let added = try #require(details[0])
        // Two members bear the name here, so the end of the id is with it.
        let named = "\(longName) (…\(longWordsUUID.suffix(12)))"
        #expect(added.action == "Re-add machine · endpoint matches \(named)")
        #expect(
            added.explanations == [
                "Re-added machine — endpoint matches a removed member",
                NewMemberCopy.holderLine(
                    named, readd(.dropped).holder, in: .endpoint, key: .dropped),
                NewMemberCopy.noCapabilityKey,
                "Proposed name “\(longName)” is already borne by current member "
                    + MemberRow.identityDetail(seat)
                    + " — legitimate if intended (e.g. odin-old beside odin); "
                    + "edit the name in the review otherwise.",
            ])
        #expect(added.facts.first?.value.hasPrefix(longWordsUUID + " · ") == true)
        #expect(added.facts.contains(.init(label: "Endpoint", value: endpoint(2))))
        let removed = try #require(details[1])
        #expect(removed.facts.contains(.init(label: "Endpoint", value: endpoint(2))))
        #expect(removed.facts.contains(.init(label: "Capability key", value: key(2))))
        #expect(removed.explanations == [ChangeDetail.removedExplanation])
        let moved = try #require(details[2])
        #expect(moved.before.first == .init(label: "Endpoint", value: endpoint(1)))
        #expect(moved.after.first == .init(label: "Endpoint", value: endpoint(6)))
        let rekeyed = try #require(details[3])
        #expect(rekeyed.before.first == .init(label: "Capability key", value: key(1)))
        #expect(rekeyed.after.first == .init(label: "Capability key", value: key(8)))
        for relay in details[4...6] {
            #expect(relay?.explanations == [ChangeDetail.relayExplanation])
        }
        // The action lines, written out: two verbs swapped in the copy
        // would pass any check that takes its text from the copy.
        #expect(
            details[1...5].map { $0?.action } == [
                "\(longName) · Remove member", "\(longName) · Endpoint changed",
                "\(longName) · Capability key replaced", "\(longName) · Relay authorized",
                "\(longName) · Relay removed",
            ])
        #expect(ApprovalShortCopy.capabilityKey(isAddition: true) == "Capability key added")
        // A region that moved alone is never called an address change.
        let rezoned = try #require(details[6])
        #expect(rezoned.action == "fsn1 · Relay region changed")
        #expect(rezoned.before.last == .init(label: "Region", value: "eu-fsn1"))
        #expect(rezoned.after.last == .init(label: "Region", value: "eu-hel1"))
        #expect(details[7...].allSatisfy { $0 == nil }, "a grant's detail is its card")
    }

    /// The detail draws every text it holds, and the sender warning where
    /// the change carries one. Texts are found by length, as above.
    @MainActor
    @Test func theDetailDrawsEveryTextItHolds() throws {
        let (model, changes) = try everyChange()
        for (index, change) in changes.enumerated() {
            guard let detail = ChangeDetail(change, model: model) else { continue }
            let texts = [change.section, detail.action]
                + (detail.facts + detail.before + detail.after).flatMap { [$0.label, $0.value] }
                + (detail.before.isEmpty ? [] : ["Before", "After"])
                + detail.explanations
                + (change.checkWithSender ? [ApprovalShortCopy.checkWithSender] : [])
            // Compared whole, each text once per drawing pass: a Before and
            // an After value are equally long, so one of them missing shows
            // only in the count.
            let controls = [
                "Change \(index + 1) of \(changes.count)", "From a file", "Previous",
                "Next change", "Back to changes", "Icon guide",
            ]
            let drawn = drawnLengths(of: detailRows(model, index))
            let once = (texts + controls).map(\.count)
            let passes = (drawn.count + once.count - 1) / once.count
            let owed = Array(repeating: once, count: passes).flatMap { $0 }
            #expect(passes > 0, "\(detail.action): nothing was drawn")
            #expect(
                drawn == owed.sorted(),
                """
                \(detail.action), by length, in \(passes) passes: \
                not drawn \(lengthsLess(owed, drawn)), extra \(lengthsLess(drawn, owed))
                """)
        }
    }

    /// A region that moves alone is never called an address change; an
    /// address that moves is, with the regions under it when they moved
    /// too. A region on one side only is a move, and "" is no region.
    @Test func aRelayMoveNamesWhatMoved() {
        let (a, b) = ("https://a.example", "https://b.example")
        let cases: [(old: (String, String?), new: (String, String?), verb: String, line: String)] = [
            ((a, "r1"), (a, "r2"), "Relay region changed", "\(a)  (r1) → \(a)  (r2)"),
            ((a, nil), (a, "r2"), "Relay region changed", "\(a) → \(a)  (r2)"),
            ((a, ""), (a, "r2"), "Relay region changed", "\(a) → \(a)  (r2)"),
            ((a, "r1"), (a, nil), "Relay region changed", "\(a)  (r1) → \(a)"),
            ((a, "r1"), (a, ""), "Relay region changed", "\(a)  (r1) → \(a)"),
            ((a, "r1"), (b, "r1"), "Relay address changed", "\(a) → \(b)"),
            ((a, nil), (b, ""), "Relay address changed", "\(a) → \(b)"),
            ((a, "r1"), (b, "r2"), "Relay address changed", "\(a)  (r1) → \(b)  (r2)"),
            ((a, nil), (b, "r2"), "Relay address changed", "\(a) → \(b)  (r2)"),
        ]
        for (old, new, verb, line) in cases {
            let change = MembershipDiff.RelayChange(
                name: "relay", old: .init(name: "relay", url: old.0, region: old.1),
                new: .init(name: "relay", url: new.0, region: new.1))
            #expect(ApprovalShortCopy.relayMoved(change) == verb, "\(old) to \(new)")
            #expect(ApprovalRows.movedLine(change) == line, "\(old) to \(new)")
        }
    }

    /// The review itself shows the sender warning once beside each change
    /// that carries one, and nowhere else: a request made on this phone has
    /// no sender. The warning is found by its length and width: other lines of
    /// the review are exactly as long.
    @MainActor
    @Test func theReviewWarnsBesideTheChangesARenewalWouldNotCarry() throws {
        // Drawn alone: the warning's one text, once per drawing pass.
        let alone = drawnTexts(of: CheckWithSender())
        let warning = try #require(alone.first)
        try #require(Set(alone).count == 1, "\(alone)")
        try #require(warning.length == ApprovalShortCopy.checkWithSender.count)
        var warnings = 0
        for (name, model, _) in cases() {
            let warned = model.origin == .thisPhone ? 0
                : ApprovalChange.list(model.diff, model.grantDiff).filter(\.checkWithSender).count
            warnings += warned
            #expect(
                drawnTexts(of: ApprovalRows(model: model)).filter { $0 == warning }.count
                    == alone.count * warned,
                "\(name): \(warned) warning(s) expected")
        }
        #expect(warnings > 0, "no case carries a warning")
    }

    /// With members and relays unchanged, the review speaks of a renewal
    /// only when the grant set stays as it is too, and a refused request
    /// gets neither line: its diff can miss what the refusal names. Each
    /// line is found by its length and width, as the warning above.
    @MainActor
    @Test func theReviewCallsOnlyAPlainRenewalARenewal() throws {
        let renewal = "Renew member certificates · members and relays stay the same"
        let unchanged = "Members and relays stay the same"
        let host = "api.example"
        let first = egressRecord("egr-a", host: host)
        let second = egressRecord("egr-b", host: host)
        let longer = egressRecord("egr-a", host: host, expiresAt: t0 + 172_800)
        // A request that replaces the grant set. `standing` is nil for a
        // phone that has signed none.
        func replacing(
            _ standing: [CeremonyRequest.GrantRecord]?, by requested: [CeremonyRequest.GrantRecord],
            interval: UInt64? = nil, rebuilt: UInt64? = nil
        ) -> CeremonyModel {
            model(
                grants: .replace(
                    .init(
                        installedSeq: standing == nil ? 0 : 3, refreshIntervalSecs: interval,
                        records: requested)),
                baselineGrants: standing.map {
                    GrantPlaneBaseline(
                        lastSignedSeq: 3, records: $0.map { GrantBaselineRecord($0) },
                        rebuiltFromAnchorAtSeq: rebuilt)
                },
                diff: emptyDiff(unchanged: [seatMember]))
        }
        // A request the phone refuses, with the diff the import computes.
        func refused(
            _ existing: [CeremonyRequest.Existing], relays: [CeremonyRequest.Relay] = [fsn1],
            recordsLost: Bool = false
        ) -> CeremonyModel {
            let refused = model(
                existing: existing, relays: relays,
                diff: MembershipDiff.compute(
                    baseline: recordsLost ? [] : [seatMember], baselinePetnames: nil,
                    baselineTombstones: nil, baselineRelays: recordsLost ? nil : [fsn1],
                    keys: recordsLost ? nil : .whole, existing: existing, new: [], requestedRelays: relays))
            if recordsLost { refused.baseline = nil }
            return refused
        }
        let known = CeremonyRequest.Existing(
            uuid: seat, endpointIDHex: endpoint(1), capabilityPubkeyHex: key(1))
        let ghost = fixtureUUID("ghost")
        // `counts`: the grants added, changed and revoked, nil with no
        // grant block. `line`: the one of the two lines that shows.
        let cases: [(
            name: String, model: CeremonyModel, counts: [Int]?, refusal: CeremonyError?,
            line: String?
        )] = [
            ("grants untouched", model(diff: emptyDiff(unchanged: [seatMember])),
             nil, nil, renewal),
            ("a grant added", replacing([first], by: [first, second]), [1, 0, 0], nil, unchanged),
            ("a grant changed", replacing([first], by: [longer]), [0, 1, 0], nil, unchanged),
            ("a grant revoked", replacing([first, second], by: [first]),
             [0, 0, 1], nil, unchanged),
            ("the same grants signed again", replacing([first], by: [first]),
             [0, 0, 0], nil, unchanged),
            ("a refresh interval alone", replacing([first], by: [first], interval: 604_800),
             [0, 0, 0], nil, unchanged),
            ("a first grant set", replacing(nil, by: [first]), [1, 0, 0], nil, unchanged),
            ("an empty grant list", replacing([first], by: []), [0, 0, 1], nil, unchanged),
            ("a rebuilt inventory", replacing([], by: [first], rebuilt: 3),
             [1, 0, 0], nil, unchanged),
            ("a member this phone does not know",
             refused([known, .init(uuid: ghost, endpointIDHex: endpoint(9))]),
             nil, .existingNotInBaseline(ghost), nil),
            ("a dropped capability key",
             refused([.init(uuid: seat, endpointIDHex: endpoint(1))]),
             nil, .capabilityKeyRemoved(longName), nil),
            ("lost records", refused([known], relays: [], recordsLost: true),
             nil, .existingMembersWithoutBaseline, nil),
        ]
        for (name, model, counts, refusal, expected) in cases {
            try #require(model.diff?.hasChanges == false, "\(name)")
            try #require(
                model.preflightRefusals == (refusal.map { [$0.errorDescription ?? ""] } ?? []),
                "\(name): \(model.preflightRefusals)")
            let change = model.grantDiff?.change
            try #require(
                change.map { [$0.added.count, $0.changed.count, $0.revoked.count] } == counts,
                "\(name)")
            let drawn = drawnTexts(of: ApprovalRows(model: model))
            for line in [renewal, unchanged] {
                let alone = drawnTexts(of: Text(verbatim: line).font(.footnote))
                let text = try #require(alone.first)
                #expect(
                    drawn.filter { $0 == text }.count == (line == expected ? alone.count : 0),
                    "\(name): \(line)")
            }
        }
    }
}

struct ApprovalScreenIconGuide {
    /// Recovered records are no change to check: their status row takes its
    /// own entry of the guide, and the entry quotes that row.
    @Test func recoveredRecordsHaveTheirOwnEntry() {
        let status = BaselineHealth.recovered(lastSignedEpoch: 11)
        #expect(status.glyph == .recordsRecovered)
        #expect(status.glyph.meaning == "Records recovered")
        #expect(status.glyph.example == "Baseline recovered")
        #expect(status.glyph.example == status.title)
        #expect(status.glyph.symbolName == "exclamationmark.triangle.fill")
    }

    /// The guide draws an entry for every glyph and marker on the two lists
    /// the review's rows use: its meaning and its example (and a marker's
    /// own character), each once per drawing pass. Texts are found by
    /// length, as above, so the lists' texts are compared as a whole.
    @MainActor
    @Test func theGuideDrawsEveryGlyphAndMarker() {
        let glyphs = ApprovalGlyph.allCases.flatMap { [$0.meaning, "e.g. \($0.example)"] }
        let markers = ApprovalMarker.allCases.flatMap {
            [$0.character, $0.meaning, "e.g. \($0.example)"]
        }
        let once = (glyphs + markers).map(\.count)
        let drawn = drawnLengths(of: IconGuideRows())
        let passes = drawn.count / once.count
        #expect(passes > 0, "the guide drew \(drawn.count) texts, the lists hold \(once.count)")
        #expect(
            drawn == Array(repeating: once, count: passes).flatMap { $0 }.sorted(),
            "drawn \(drawn), the lists hold \(once.sorted())")
    }
}

/// The rule's second half, enforced at the source. A Text, a Label, or any
/// other view titled from a string LITERAL is localizable: the literal
/// carries the app's language and ignores ApprovalRows' typesetting
/// language, so it may still add a hyphen (measured: the LAN-only banner
/// did, with the setting on). In the approval screen's row files, a first
/// argument holding a literal outside any call (at its top level, or only
/// inside grouping parentheses) must be `Text(verbatim: …)` or end
/// `as String` (the view's String overload). Literals nested in a call (a
/// helper's argument) are not text and pass.
///
/// It reads the sources because the glyph count above sees only what its
/// fixtures show; this covers every site, present and future, in these
/// files. It fails closed: a file it cannot read (moved, or absent
/// where the tests run) throws, and the test fails. It does NOT cover:
/// a navigation link's or a screen title's own literal, neither being on
/// the `titled` list (owed/release-readiness/t14/03);
/// files outside this list (ApprovalCopy.swift's GrantSectionHeader
/// takes a String and is reached; that file's other views, the status
/// rows and the error sheet, are outside the rule); a localized key built
/// some other way (a LocalizedStringKey variable, or Text from a key
/// type; none exists in these files today); what a String value holds
/// (values are never localized); or the petname field's text, a one-line
/// UIKit field the glyph count cannot see, which never wraps.
struct ApprovalRowSources {
    static let files = [
        "ApprovalRows.swift", "MembershipRows.swift", "GrantCardView.swift",
        "ApprovalGlyph.swift", "ApprovalShortCopy.swift", "ChangeDetailView.swift",
        "IconGuideView.swift", "UnchangedMembersView.swift", "AddMachineCopy.swift",
        "AddMachineViews.swift", "RelayViews.swift",
    ]

    /// The views whose first argument may be a localizable title.
    static let titled = [
        "Text", "Label", "Button", "Toggle", "Section", "DisclosureGroup", "Link", "Menu",
        "Picker", "TextField", "SecureField", "LabeledContent", "Stepper", "GroupBox",
    ]

    /// Each titled view whose first argument holds a string literal outside
    /// any call (at its top level, or only inside grouping parentheses) and
    /// is neither `verbatim: …` nor `… as String`.
    static func localizedSites(in source: String) -> [String] {
        let chars = Array(source)
        func isIdentifier(_ c: Character) -> Bool { c.isLetter || c.isNumber || c == "_" }
        // The index just past the string literal starting at `start` (its
        // opening `#`s or quote), or nil when no literal starts there. It
        // reads the whole literal, so no quote inside one is taken for its
        // end: escapes (an escaped backslash included), raw strings `#"…"#`
        // with their own `\#` escapes, multi-line `"""` literals, and
        // interpolations holding literals of their own.
        func stringEnd(_ start: Int) -> Int? {
            var i = start
            var hashes = 0
            while i < chars.count, chars[i] == "#" {
                hashes += 1
                i += 1
            }
            guard i < chars.count, chars[i] == "\"" else { return nil }
            let multiLine = i + 2 < chars.count && chars[i + 1] == "\"" && chars[i + 2] == "\""
            let quotes = multiLine ? 3 : 1
            i += quotes
            while i < chars.count {
                if chars[i] == "\\" {
                    var j = i + 1
                    var escapeHashes = 0
                    while j < chars.count, chars[j] == "#", escapeHashes < hashes {
                        escapeHashes += 1
                        j += 1
                    }
                    guard escapeHashes == hashes, j < chars.count else {
                        i += 1
                        continue
                    }
                    if chars[j] == "(" {
                        var depth = 1
                        j += 1
                        while j < chars.count, depth > 0 {
                            if chars[j] == "\"" || chars[j] == "#", let end = stringEnd(j) {
                                j = end
                                continue
                            }
                            if chars[j] == "(" { depth += 1 } else if chars[j] == ")" { depth -= 1 }
                            j += 1
                        }
                        i = j
                    } else {
                        i = j + 1
                    }
                    continue
                }
                if chars[i] == "\"", i + quotes + hashes <= chars.count,
                    chars[i..<(i + quotes)].allSatisfy({ $0 == "\"" }),
                    chars[(i + quotes)..<(i + quotes + hashes)].allSatisfy({ $0 == "#" })
                {
                    return i + quotes + hashes
                }
                i += 1
            }
            return chars.count
        }
        var found: [String] = []
        var index = 0
        while index < chars.count {
            let isWordStart = index == 0 || !isIdentifier(chars[index - 1])
            var nameEnd = index
            while nameEnd < chars.count, isIdentifier(chars[nameEnd]) { nameEnd += 1 }
            let name = String(chars[index..<nameEnd])
            guard isWordStart, nameEnd < chars.count, chars[nameEnd] == "(",
                Self.titled.contains(name)
            else {
                index = max(nameEnd, index + 1)
                continue
            }
            let open = nameEnd + 1
            var cursor = open
            // One entry per open bracket: true when it shields a literal
            // (a call's parentheses, an array, a closure), false for
            // grouping parentheses.
            var frames: [Bool] = []
            var literalOutsideCalls = false
            while cursor < chars.count {
                let c = chars[cursor]
                if c == "\"" || c == "#", let end = stringEnd(cursor) {
                    if !frames.contains(true) { literalOutsideCalls = true }
                    cursor = end
                    continue
                }
                if c == "(" {
                    var back = cursor - 1
                    while back >= open, chars[back] == " " { back -= 1 }
                    let call = back >= open
                        && (isIdentifier(chars[back]) || ")]?!>".contains(chars[back]))
                    frames.append(call)
                } else if c == "[" || c == "{" {
                    frames.append(true)
                } else if ")]}".contains(c) {
                    if frames.isEmpty { break }
                    frames.removeLast()
                } else if c == "," && frames.isEmpty {
                    break
                }
                cursor += 1
            }
            let argument = String(chars[open..<cursor]).trimmingCharacters(in: .whitespacesAndNewlines)
            if literalOutsideCalls && !argument.hasPrefix("verbatim:")
                && !argument.hasSuffix("as String")
            {
                let line = chars[0..<index].filter { $0 == "\n" }.count + 1
                found.append("line \(line): \(String(chars[index..<min(cursor + 1, chars.count)]).prefix(80))")
            }
            index = open
        }
        return found
    }

    @Test func theRowFilesBuildNoLocalizedText() throws {
        let appSources = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("ProxenosRoot")
        for file in Self.files {
            // Throws, and so fails, when the file cannot be read.
            let source = try String(
                contentsOf: appSources.appendingPathComponent(file), encoding: .utf8)
            #expect(source.contains("import SwiftUI"), "\(file): not the source file")
            let sites = Self.localizedSites(in: source)
            #expect(sites.isEmpty, "\(file): localized text: \(sites.joined(separator: "; "))")
        }
    }

    /// The scanner itself: it must flag the shapes that localize and pass
    /// the ones that do not, so an empty result above means something.
    @Test func theScannerTellsLocalizedFromVerbatim() {
        let localized = [
            #"Text("LAN-only")"#, #"Text("was: \(old)")"#, #"Label("New machine", systemImage: "x")"#,
            #"Text(flag ? "+" : "~")"#, #"Text(("grouped"))"#, #"Button("Sign") { }"#,
            #"Toggle("Agree", isOn: $on)"#, #"Section("Ceremony") { }"#,
            #"TextField("Petname", text: $name)"#,
            // A literal at the top level after a string the old end test
            // misread: an escaped backslash at its end, a raw string with
            // a quote inside, a multi-line literal, and an interpolation
            // holding a literal.
            #"Text(f("C:\\") + "suffix")"#, ##"Text(f(#"a"b"#) + "suffix")"##,
            "Text(f(\"\"\"\n\"quoted\"\n\"\"\") + \"suffix\")",
            #"Text(f("\(g("x"))") + "suffix")"#,
        ]
        let verbatim = [
            #"Text(verbatim: "LAN-only")"#, #"Text(name)"#, #"Label("New" as String, systemImage: "x")"#,
            #"Text(helper(value, prefix: "\(label): "))"#, #"Label { Text(verbatim: "x") } icon: { }"#,
            #"Toggle(isOn: $on) { Text(verbatim: "Agree") }"#, #"Button { } label: { Text(verbatim: "x") }"#,
            #"TextField("Petname" as String, text: $name)"#, #"MyText("not a SwiftUI title")"#,
            // The same string shapes inside a call, with nothing after them.
            #"Text(verbatim: "C:\\")"#, ##"Text(verbatim: #"a"b"#)"##,
            "Text(verbatim: \"\"\"\n\"quoted\"\n\"\"\")", #"Text(verbatim: "\(g("x"))")"#,
        ]
        for sample in localized {
            #expect(Self.localizedSites(in: sample).count == 1, "should flag: \(sample)")
        }
        for sample in verbatim {
            #expect(Self.localizedSites(in: sample).isEmpty, "should pass: \(sample)")
        }
    }
}
