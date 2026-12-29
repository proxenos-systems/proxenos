// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The screens that open over the first one.
enum Screen: Hashable {
    case question, newMachine, review
    case finish(WaitingMachine)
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

    /// The join files name no coordinator, so only the relay's operator can give
    /// the machine those lines.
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

    init(_ add: PendingAdd, record: Baseline?, root: Data?, exports: [SignedExport]) {
        let tail = "…\(add.uuid.suffix(12))"
        self.init(
            uuid: add.uuid,
            // An emptied name is no name, and a record that cannot be read
            // names nobody.
            name: record.map { CeremonyModel.distinctName(add.uuid, in: $0) }
                ?? (add.name.isEmpty ? tail : add.name),
            files: Files(add, root: root, exports: exports),
            rootUnreadable: root == nil,
            // Without a capability key it is a relay's coordinator.
            meshHasOthers: record?.members.contains {
                $0.name != add.uuid && !($0.capabilityPubkeyHex ?? "").isEmpty
            } ?? false,
            meshHasRelay: !(record?.relays ?? []).isEmpty)
    }
}

extension WaitingMachine.Files {
    /// The newest list since the add that this phone's own root signed: a new
    /// phone can hold those of the phone it was restored from.
    init?(_ add: PendingAdd, root: Data?, exports: [SignedExport]) {
        guard let root else { return nil }
        for export in exports.sorted(by: { $0.epoch > $1.epoch }) where export.epoch >= add.epoch {
            guard let files = JoinFiles(export), files.rootPublicKey == root else { continue }
            let listName = "snapshot-\(export.epoch).bin"
            self.init(
                urls: export.urls.filter {
                    ["root-pub.sec1", listName].contains($0.lastPathComponent)
                },
                listName: listName, text: files.text,
                fingerprint: RootFingerprint.short(x963: root))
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

/// The builds that testers install will take no request file that brings keys
/// which nobody compared with a machine (owed release-readiness/t14/10). Off
/// until the phone can add a relay itself: until then a first mesh with a relay
/// needs such a file.
enum RequestFileRule {
    static let refusesNewKeys = false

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

    /// Without a member list only an all-new request can sign, and this phone
    /// cannot make one: it is not refused.
    static func check(_ request: CeremonyRequest, against record: Baseline?) throws {
        guard let record else { return }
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
