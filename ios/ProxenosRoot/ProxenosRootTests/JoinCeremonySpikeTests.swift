// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The join-ceremony host spike (J1), cases 5 and 6: demonstrations of the
// UNCHANGED app, run and cited as run (spikes/join-ceremony/RESULTS.md).
// None is a pin. Each refusal sits beside a positive control.
//
// - Case 5: the eight key-binding words for a pair the spike's case 4 made
//   on a joining machine with no root installed
//   (spikes/join-ceremony/vectors/join-pair.json) equal the words the Rust
//   side and the daemon rendered for it. The committed key-binding vectors
//   themselves are IdentityTests' (this run includes them).
// - Case 6: both grant shapes through the unchanged engine. (a) A grant on
//   an EXISTING seat that names a just-allocated new machine as a dialer
//   signs in the same ceremony; (b) a grant whose SEAT is the new machine is
//   refused at both engine sites, import-time preflight and signing.
//
// Reaching the pair file: simulator-tests.sh arms only PROXENOS_VECTORS_DIR
// (crates/proxenos-mesh-cert/tests/vectors), so the path is derived four
// directories up (the phone-compose spike's idiom).

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

private let t0: UInt64 = 1_800_000_000
private let subject = "123e4567-e89b-12d3-a456-426614174000"

private func keyHex(_ fill: String) -> String {
    let unit = Array(fill.lowercased().utf8)
    var seed = Data()
    while seed.count < 32 { seed.append(unit[seed.count % unit.count]) }
    let key = try! Curve25519.Signing.PrivateKey(rawRepresentation: seed)
    return key.publicKey.rawRepresentation.map { String(format: "%02x", $0) }.joined()
}

private func hexData(_ hex: String) -> Data {
    var out = Data()
    var i = hex.startIndex
    while i < hex.endIndex {
        let j = hex.index(i, offsetBy: 2)
        out.append(UInt8(hex[i..<j], radix: 16)!)
        i = j
    }
    return out
}

private let seatA = fixtureUUID("seat-a")

private func existingA() -> CeremonyRequest.Existing {
    .init(
        uuid: seatA, endpointIDHex: String(repeating: "11", count: 32),
        capabilityPubkeyHex: keyHex("c1"))
}

private func memberA() -> CeremonyRequest.Member {
    .init(
        name: seatA, endpointIDHex: String(repeating: "11", count: 32),
        capabilityPubkeyHex: keyHex("c1"))
}

/// The joining machine, as the request's own new-member entry.
private func joiner() -> CeremonyRequest.New {
    .init(
        endpointIDHex: String(repeating: "33", count: 32),
        capabilityPubkeyHex: keyHex("c3"), proposedPetname: "joiner")
}

private func admission(id: String, seat: String, dialers: [String]) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .sshAdmission,
        binding: .sshAdmission(.init(dialerDeviceUUIDs: dialers, targetServices: ["ssh"])),
        notBeforeUnix: t0, expiresAtUnix: t0 + 3_600, useCount: nil, humanInLoop: false)
}

private func request(_ records: [CeremonyRequest.GrantRecord]) -> CeremonyRequest {
    CeremonyRequest(
        version: 5, ceremonyID: "join-j1", installedEpoch: 3,
        existing: [existingA()], new: [joiner()], relays: [],
        grants: .replace(.init(installedSeq: 0, refreshIntervalSecs: nil, records: records)))
}

private func store() -> InMemoryBaselineStore {
    InMemoryBaselineStore(
        baseline: Baseline(
            lastSignedEpoch: 3, members: [memberA()], signedRequestDigests: [:],
            tombstones: nil, grants: nil, knownUserIDs: nil))
}

private func sign(
    _ req: CeremonyRequest, _ s: InMemoryBaselineStore, allocated: [String]
) throws -> CeremonyEngine.Artifacts {
    try CeremonyEngine.sign(
        request: req, signer: SoftwareSigner(), store: s,
        allocatedNewUUIDs: allocated,
        now: Date(timeIntervalSince1970: TimeInterval(t0)))
}

@MainActor
struct JoinCeremonySpike {
    /// Case 5: the seat-made pair's words, Swift side.
    @Test(.enabled(if: vectorsDir != nil))
    func theSeatMadePairsWordsEqualTheRustAndDaemonWords() throws {
        let file = URL(fileURLWithPath: vectorsDir!)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("spikes/join-ceremony/vectors/join-pair.json")
        let handle = try FileHandle(forReadingFrom: file)
        let raw = try handle.readToEnd() ?? Data()
        let pair = try JSONSerialization.jsonObject(with: raw) as! [String: String]
        let words = DeviceIdentity.keyBindingWords(
            endpointID: hexData(pair["endpoint_id_hex"]!),
            capabilityPubkey: hexData(pair["capability_pubkey_hex"]!))
        print("J1 case 5: swift words \(words ?? "nil"); file words \(pair["words"]!)")
        #expect(words == pair["words"])
        // Control: the same pair with the two keys swapped renders other words.
        #expect(
            DeviceIdentity.keyBindingWords(
                endpointID: hexData(pair["capability_pubkey_hex"]!),
                capabilityPubkey: hexData(pair["endpoint_id_hex"]!)) != pair["words"])
    }

    /// Case 6 (a): a grant on an existing seat names the just-allocated new
    /// machine as a dialer, and signs in the same ceremony.
    @Test func aGrantNamingTheNewMachineAsADialerSignsInTheAddingCeremony() throws {
        let newUUID = fixtureUUID("joiner")
        let req = request([admission(id: "adm-join", seat: seatA, dialers: [seatA, newUUID])])
        #expect(CeremonyEngine.preflight(request: req, baseline: store().baseline).isEmpty)
        let s = store()
        let artifacts = try sign(req, s, allocated: [newUUID])
        #expect(artifacts.allocatedUUIDs == [newUUID])
        #expect(artifacts.certCount == 2)
        #expect(artifacts.grantSetSeq == 1)
        #expect(artifacts.grantSet != nil)
        let recorded = try #require(s.baseline?.grants?.records.first)
        #expect(
            recorded.binding
                == .sshAdmission(dialerDeviceUUIDs: [seatA, newUUID], targetServices: ["ssh"]))
        #expect(s.baseline?.members.map(\.name).contains(newUUID) == true)
        print("J1 case 6a: signed epoch \(artifacts.epoch), certs \(artifacts.certCount), grant seq \(artifacts.grantSetSeq ?? 0), dialers \(recorded.binding)")
    }

    /// Case 6 (a), by read: the dialer set carries no membership check, so a
    /// dialer that is in no ceremony at all signs too. Recorded, not judged.
    @Test func aDialerInNoCeremonyAlsoSigns() throws {
        let ghost = fixtureUUID("ghost")
        let req = request([admission(id: "adm-ghost", seat: seatA, dialers: [ghost])])
        let artifacts = try sign(req, store(), allocated: [fixtureUUID("joiner")])
        #expect(artifacts.grantSetSeq == 1)
    }

    /// Case 6 (b): a grant whose seat is the new machine is refused at both
    /// engine sites, even when the UI allocated that uuid at import and hands
    /// the same uuid to sign; the record (and the epoch) does not move.
    @Test func aGrantWhoseSeatIsTheNewMachineIsRefusedAtBothSites() throws {
        let newUUID = fixtureUUID("joiner")
        let req = request([admission(id: "adm-to-join", seat: newUUID, dialers: [seatA])])
        let refusals = CeremonyEngine.preflight(request: req, baseline: store().baseline)
        print("J1 case 6b preflight: \(refusals)")
        #expect(refusals.contains { $0.contains("not part of this ceremony's membership") })
        let s = store()
        #expect(throws: CeremonyError.grantSeatNotInCeremony(grantID: "adm-to-join", uuid: newUUID)) {
            _ = try sign(req, s, allocated: [newUUID])
        }
        #expect(s.baseline?.lastSignedEpoch == 3)
        #expect(s.baseline?.grants == nil)
    }
}
