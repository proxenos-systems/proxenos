// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The screens that open over the first one.
enum Screen: Hashable {
    case question, newMachine, review
    case finish(WaitingMachine)
    /// `without`: machines that the request leaves out (`JoinQuestion`).
    case relay(without: Set<String>)
    case connect
}

/// "Add a machine" while a person fills it in: the identity, the words as they
/// are entered, and the name.
struct NewMachine: Equatable {
    /// Machines that the request leaves out (`JoinQuestion`).
    var without: Set<String> = []
    private(set) var identity: MachineIdentity?
    private(set) var entered: [String] = []
    var name = ""

    mutating func take(_ identity: MachineIdentity) {
        self = NewMachine(without: without)
        self.identity = identity
        name = identity.entry.proposedPetname ?? ""
    }

    mutating func useAnother() { self = NewMachine(without: without) }

    mutating func enter(_ word: String) {
        guard let identity, entered.count < identity.words.count else { return }
        entered.append(word)
    }

    mutating func deleteLast() { _ = entered.popLast() }

    mutating func enterAgain() { entered = [] }

    var compared: MachineIdentity.Compared? { identity?.compare(entered: entered) }

    /// All words are in and they are not this identity's. Nothing says which
    /// one is wrong.
    var doesNotMatch: Bool {
        identity.map { entered.count == $0.words.count } == true && compared == nil
    }

    /// The words of the whole list that start with the letters typed. The
    /// identity has no part in it, so they give nothing away.
    static func words(startingWith typed: String) -> [String] {
        let letters = typed.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !letters.isEmpty else { return [] }
        return DeviceIdentity.confirmationWordList.filter { $0.hasPrefix(letters) }
    }
}

/// A machine that waits for its join code, with what its screen needs.
struct WaitingMachine: Hashable, Identifiable {
    /// What the person takes to the machine. The fingerprint stands beside the
    /// files on the screen and is in neither form that is shared.
    struct Files: Hashable {
        let urls: [URL]
        let listName: String
        let text: String
        let fingerprint: String
        /// The text as one file, when it names the relay's coordinator.
        let joinFile: JoinFile?
    }

    let uuid: String
    /// The record's name for it, as everywhere else on this phone.
    let name: String
    /// `nil` when this phone has no signed list any more that names it, or
    /// cannot read its own root key.
    let files: Files?
    let rootUnreadable: Bool
    /// Other machines that a person can copy a list onto.
    let meshHasOthers: Bool
    let meshHasRelay: Bool

    var id: String { uuid }

    /// What stands in the place of the files.
    var withoutFiles: String? {
        guard files == nil else { return nil }
        return rootUnreadable ? RootCopy.unreadableKey : AddMachineCopy.noFiles(name)
    }

    /// For files that name no coordinator: only the relay's operator can give the
    /// machine those lines.
    var configStep: String {
        meshHasRelay ? AddMachineCopy.configWithRelay(name) : AddMachineCopy.config(name)
    }

    init(
        uuid: String, name: String, files: Files?, rootUnreadable: Bool = false,
        meshHasOthers: Bool, meshHasRelay: Bool
    ) {
        self.uuid = uuid
        self.name = name
        self.files = files
        self.rootUnreadable = rootUnreadable
        self.meshHasOthers = meshHasOthers
        self.meshHasRelay = meshHasRelay
    }

    init(
        _ add: PendingAdd, record: Baseline?, root: Data?, exports: [SignedExport],
        relay: ProxenosRelay?
    ) {
        let tail = "…\(add.uuid.suffix(12))"
        self.init(
            uuid: add.uuid,
            // An emptied name is no name, and a record that cannot be read
            // names nobody.
            name: record.map { CeremonyModel.distinctName(add.uuid, in: $0) }
                ?? (add.name.isEmpty ? tail : add.name),
            files: Files(
                since: add.epoch, record: record, root: root, exports: exports, relay: relay),
            rootUnreadable: root == nil,
            meshHasOthers: record?.machines.contains { $0 != add.uuid } ?? false,
            meshHasRelay: !(record?.relays ?? []).isEmpty)
    }
}

extension Baseline {
    /// Their ids. Without a capability key a member is a relay's coordinator, no
    /// machine.
    var machines: [String] {
        members.filter { !($0.capabilityPubkeyHex ?? "").isEmpty }.map(\.name)
    }
}

extension CeremonyRequest.Relay {
    /// The decode takes an address with and without a final "/", and no other
    /// spelling of it.
    func isAt(_ address: String) -> Bool { url == address || url == address + "/" }
}

extension WaitingMachine.Files {
    /// The newest list from `epoch` on that this phone's own root signed: a new
    /// phone can hold those of the phone it was restored from.
    init?(
        since epoch: UInt64, record: Baseline?, root: Data?, exports: [SignedExport],
        relay: ProxenosRelay?
    ) {
        guard let root else { return nil }
        for export in exports.sorted(by: { $0.epoch > $1.epoch }) where export.epoch >= epoch {
            guard let files = JoinFiles(export), files.rootPublicKey == root else { continue }
            let listName = "snapshot-\(export.epoch).bin"
            // The record speaks for the list that it was saved with, no other.
            let named = export.epoch == record?.lastSignedEpoch && relay?.isIn(record) == true
                ? relay : nil
            let text = files.text(naming: named)
            let list = export.urls.first { $0.lastPathComponent == listName }
            let signed = list.flatMap {
                try? FileManager.default.attributesOfItem(atPath: $0.path)[.modificationDate]
                    as? Date
            }
            self.init(
                urls: export.urls.filter {
                    ["root-pub.sec1", listName].contains($0.lastPathComponent)
                },
                listName: listName, text: text,
                fingerprint: RootFingerprint.short(x963: root),
                joinFile: named.map { _ in
                    JoinFile(name: JoinFile.name(epoch: export.epoch, signed: signed), text: text)
                })
            return
        }
        return nil
    }
}

/// What is asked about each machine that has not shown its join code, before
/// the next request is made.
struct JoinQuestion: Equatable {
    enum Next: Equatable {
        case renewal
        /// With the identity from a file that a person tapped.
        case newMachine(MachineIdentity?)
        case relay
    }

    let next: Next
    private(set) var open: [WaitingMachine]
    private(set) var without: Set<String> = []

    init(next: Next, open: [WaitingMachine]) {
        self.next = next
        self.open = open
    }

    mutating func keep() { open.removeFirst() }

    mutating func takeOut() { without.insert(open.removeFirst().uuid) }

    /// A machine that waits no longer is neither asked about nor taken out.
    mutating func keepOnly(_ waiting: [WaitingMachine]) {
        let uuids = Set(waiting.map(\.uuid))
        open.removeAll { !uuids.contains($0.uuid) }
        without.formIntersection(uuids)
    }
}

/// A build that can add the relay itself takes no request file that brings keys
/// which nobody compared with a machine (`CeremonyModel.openFromFile`). In the
/// other builds a first mesh with a relay still needs such a file.
enum RequestFileRule {
    enum Refusal: Error, LocalizedError, Equatable {
        case addsAMachine
        case changesKeys(String)

        var errorDescription: String? {
            switch self {
            case .addsAMachine:
                return "This request adds a machine. Use \"Add a machine\" instead, so that you "
                    + "can compare its words."
            case .changesKeys(let name):
                return "This request changes the keys of \(name), and nobody has compared them "
                    + "with the machine."
            }
        }
    }

    /// Without a member list, a missing or a damaged one, only an all-new request
    /// can sign, and this phone cannot make one: it is not refused, or the phone
    /// could never sign again. Any other is refused as the signing would. A new
    /// root has a list, an empty one.
    static func check(_ request: CeremonyRequest, against record: Baseline?) throws {
        guard let record else {
            guard request.existing.isEmpty else {
                throw CeremonyError.existingMembersWithoutBaseline
            }
            return
        }
        guard request.new.isEmpty else { throw Refusal.addsAMachine }
        for entry in request.existing {
            guard let member = record.members.first(where: { $0.name == entry.uuid }) else {
                continue
            }
            // Hex of either case is one key.
            guard member.endpointIDHex.lowercased() == entry.endpointIDHex.lowercased(),
                member.capabilityPubkeyHex?.lowercased()
                    == entry.capabilityPubkeyHex?.lowercased()
            else {
                throw Refusal.changesKeys(CeremonyModel.distinctName(entry.uuid, in: record))
            }
        }
    }
}
