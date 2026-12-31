// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// A new machine's identity, as `proxd identity` shows it: the `new` entry of
/// a request on one line, and the same in the file it saves. It arrives by any
/// way a person picks, so nothing in it counts before the machine's eight
/// words were entered (`Compared`).
struct MachineIdentity: Equatable {
    /// Far above an identity (two keys of 64 characters and a name of 64
    /// bytes): only a bound on what a mistaken paste or file costs.
    static let maxBytes = 4096

    let entry: CeremonyRequest.New
    /// The words the machine shows under it.
    let words: [String]

    /// Both keys must be there and differ: the words cover the pair, and a
    /// machine without a capability key could sign nothing. The name is judged
    /// here too, before anyone enters words. `proxd` prints none that fails.
    init(_ text: Data) throws {
        guard text.count <= Self.maxBytes,
            let entry = try? JSONDecoder().decode(CeremonyRequest.New.self, from: text)
        else { throw AddMachineRefusal.notAnIdentity }
        guard let endpoint = try? entry.endpointID(), let key = try? entry.capabilityPubkey(),
            endpoint != key,
            entry.proposedPetname.flatMap(DeviceIdentity.petnameError) == nil,
            let words = DeviceIdentity.keyBindingWords(
                endpointID: endpoint, capabilityPubkey: key)
        else { throw AddMachineRefusal.damaged }
        self.entry = entry
        self.words = words.split(separator: "-").map(String.init)
    }

    /// Reads a file up to the bound and one byte more, so a larger one is
    /// refused without being read whole. For a file from the system's picker the
    /// caller opens the access first (`startAccessingSecurityScopedResource`).
    init(file: URL) throws {
        guard let handle = try? FileHandle(forReadingFrom: file),
            // `nil` at the end of an empty file.
            let text = try? handle.read(upToCount: Self.maxBytes + 1) ?? Data()
        else { throw AddMachineRefusal.unreadableFile }
        try self.init(text)
    }

    /// An identity whose eight words a person has entered. Only `compare`
    /// makes one, so a match can never stand for another identity.
    struct Compared: Equatable {
        let identity: MachineIdentity

        fileprivate init(_ identity: MachineIdentity) { self.identity = identity }
    }

    /// `nil` unless `entered` is all eight words, in order.
    func compare(entered: [String]) -> Compared? {
        entered == words ? Compared(self) : nil
    }
}

enum AddMachineRefusal: Error, LocalizedError, Equatable {
    case notAnIdentity, unreadableFile, damaged
    case inTheMesh(String)
    case noRoot, noMemberList, noRelayList

    var errorDescription: String? {
        switch self {
        case .notAnIdentity:
            return "This is not a machine's identity. Copy the whole line that proxd identity "
                + "prints, or choose its file."
        case .unreadableFile:
            return AddMachineCopy.fileUnreadable
        case .damaged:
            return "This identity is damaged. Run proxd identity on the machine again."
        case .inTheMesh(let name):
            return "This machine is in your mesh already, as \(name)."
        case .noRoot:
            return "Create your root first. It signs every machine into your mesh."
        case .noMemberList:
            return "This phone has no record of your machines, or can't read it, so it can't add "
                + "one to it. Only an all-new request (an identity reset) can sign."
        case .noRelayList:
            return Renewal.Refusal.noRelayList.errorDescription
        }
    }
}

extension MachineIdentity {
    /// Whether this machine can be added to the mesh on record, before anyone
    /// enters its words.
    func check(
        against records: CeremonyEngine.StoredRecords, rootExists: Bool, without: Set<String> = []
    ) throws {
        _ = try Self.standing(records, rootExists: rootExists, adding: self, without: without)
    }

    fileprivate static func standing(
        _ records: CeremonyEngine.StoredRecords, rootExists: Bool, adding machine: Self,
        without: Set<String>
    ) throws -> (baseline: Baseline, relays: [CeremonyRequest.Relay]) {
        guard rootExists else { throw AddMachineRefusal.noRoot }
        guard let baseline = records.baseline else { throw AddMachineRefusal.noMemberList }
        let keys = [machine.entry.endpointIDHex, machine.entry.capabilityPubkeyHex].compactMap {
            $0?.lowercased()
        }
        // In either place: a member's key never serves a second machine. One that
        // the same request leaves out may come back.
        if let member = baseline.members.first(where: { member in
            !without.contains(member.name)
                && [member.endpointIDHex, member.capabilityPubkeyHex].contains {
                    $0.map { keys.contains($0.lowercased()) } ?? false
                }
        }) {
            throw AddMachineRefusal.inTheMesh(
                baseline.petnames?[member.name] ?? MemberRow.identityDetail(member.name))
        }
        // A new root has no list of relays because it has signed nothing.
        // Any other record without one is from before relays.
        let nothingSigned = baseline.lastSignedEpoch == 0 && baseline.members.isEmpty
        guard let relays = baseline.relays ?? (nothingSigned ? [] : nil) else {
            throw AddMachineRefusal.noRelayList
        }
        return (baseline, relays)
    }
}

extension MachineIdentity.Compared {
    /// The record as it stands, with this machine under the name that the
    /// person left it: an emptied one is none. `without` as in a renewal.
    func request(
        named name: String, from records: CeremonyEngine.StoredRecords, rootExists: Bool,
        without: Set<String> = []
    ) throws -> CeremonyRequest {
        let (baseline, relays) = try MachineIdentity.standing(
            records, rootExists: rootExists, adding: identity, without: without)
        let empty = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let new = CeremonyRequest.New(
            endpointIDHex: identity.entry.endpointIDHex,
            capabilityPubkeyHex: identity.entry.capabilityPubkeyHex,
            proposedPetname: empty ? nil : name)
        return try Renewal.prepared(
            from: baseline, relays: relays, new: [new], without: without)
    }
}
