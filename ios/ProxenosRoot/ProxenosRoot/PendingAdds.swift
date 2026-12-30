// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// A machine that this phone signed into the mesh and that has not shown its
/// join code here yet.
struct PendingAdd: Codable, Equatable, Identifiable {
    /// The member's id, which the phone gave it.
    let uuid: String
    let name: String
    var endpointIDHex: String
    /// The first signed list that names it.
    let epoch: UInt64
    /// The code for that list and for each later one: a machine can join with
    /// any of them that names its keys, and the code covers the list's exact
    /// bytes. After a change of the endpoint id, the lists from before it get a
    /// code for the new one too, whether they name it or not. That does no
    /// harm: `proxd join` shows a code only after it installed a list that names
    /// the machine's keys. After a change of the capability key alone, the codes
    /// from before it stay, and a machine that joined with such a list can still
    /// show its code. All stay here so that a code still counts when the files
    /// are gone.
    var codes: [UInt64: String] = [:]

    var id: String { uuid }

    func accepts(_ typed: String) -> Bool {
        codes.values.contains(JoinCode.normalized(typed))
    }
}

/// The machines that wait for their join code: one file on this phone, which
/// the app sends nowhere. A phone backup holds it, as it holds the record and
/// the signed lists: a phone restored with those and without this file would
/// forget a machine that it has signed. No secret is in it. Deleting the app
/// deletes this file, while the record in the keychain can outlive it: then
/// nothing here asks about a machine that still waits.
///
/// It holds what a person must not forget, so it is written before the signing:
/// an entry whose signing never happened goes when the record shows no such
/// member (`settle`), and no stop of the app in between loses a machine that was
/// signed.
struct PendingAdds {
    let file: URL

    static let onThisPhone = PendingAdds(
        file: FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("PendingAdds.json"))

    enum Failure: Error, Equatable {
        /// Thrown, never read as an empty list: that would drop a machine without
        /// a word. The file stays as it is until `startOver`.
        case unreadable
        /// The machine could not be noted before its signing, which then does not
        /// start.
        case notSaved
    }

    func all() throws -> [PendingAdd] {
        do {
            return try KeptFile.read([PendingAdd].self, at: file) ?? []
        } catch {
            throw Failure.unreadable
        }
    }

    /// Before the signing. A second try at the same signing replaces the first.
    func add(_ new: PendingAdd) throws {
        let adds = try all().filter { $0.uuid != new.uuid } + [new]
        do { try save(adds) } catch { throw Failure.notSaved }
    }

    /// Its code was entered.
    func remove(_ uuid: String) throws {
        try save(all().filter { $0.uuid != uuid })
    }

    /// Brings the list in line with what was signed: a machine that the record
    /// does not name was never signed in, or was taken out. With no readable
    /// record nothing goes. Then it notes the codes of the lists signed since,
    /// for the key that the record holds. A request can change that key: then
    /// the codes for the old one go, since a machine with it is a member no more.
    ///
    /// `root` is this phone's root key. A list beside another key counts for
    /// nothing: a new phone holds the lists of the one before it when it came
    /// from its backup, and they would take the places of its own. Without a
    /// key no code is noted, and the next call does it.
    ///
    /// Never call it while a signing is open, from `add` until the record is
    /// saved: it would drop the machine that is being signed.
    func settle(
        _ records: CeremonyEngine.StoredRecords, root: Data?, exports: [SignedExport]
    ) throws {
        let before = try all()
        guard !before.isEmpty else { return }
        var adds = before
        let members = records.baseline?.members
        if let members {
            adds.removeAll { add in !members.contains { $0.name == add.uuid } }
        }
        for index in adds.indices {
            if let onRecord = members?.first(where: { $0.name == adds[index].uuid }),
                onRecord.endpointIDHex != adds[index].endpointIDHex
            {
                adds[index].endpointIDHex = onRecord.endpointIDHex
                adds[index].codes = [:]
            }
            guard let endpoint = Data(hexString: adds[index].endpointIDHex) else { continue }
            for export in exports
            where export.epoch >= adds[index].epoch && adds[index].codes[export.epoch] == nil {
                guard let files = JoinFiles(export), files.rootPublicKey == root
                else { continue }
                adds[index].codes[export.epoch] = JoinCode.code(
                    list: files.list, endpointID: endpoint)
            }
        }
        if adds != before { try save(adds) }
    }

    /// After the person was told that the list cannot be read: a new one begins,
    /// and the old file stays beside it under another name. A list that reads by
    /// now stays where it is.
    func startOver() throws {
        guard (try? all()) == nil else { return }
        let time = Int(Date().timeIntervalSince1970)
        try FileManager.default.moveItem(
            at: file, to: file.appendingPathExtension("unreadable-\(time)"))
    }

    private func save(_ adds: [PendingAdd]) throws { try KeptFile.write(adds, to: file) }
}

/// The machines that were in the mesh when this phone signed the relay into it:
/// they do not find the relay by themselves. The record does not say when a
/// member came, so this is one more file beside the waiting list. It holds ids
/// alone, and a phone backup holds it too.
///
/// It is written before that signing and replaced each time. A signing that was
/// given up leaves a note that nobody reads: the relay is not in the record, and
/// the next signing that brings it writes the note anew.
struct BeforeTheRelay {
    struct NotSaved: Error {}

    let file: URL

    init(beside adds: PendingAdds) {
        file = adds.file.deletingLastPathComponent()
            .appendingPathComponent("BeforeTheRelay.json")
    }

    /// `nil` without a note. One that cannot be read is an error.
    func ids() throws -> [String]? { try KeptFile.read([String].self, at: file) }

    func replace(with ids: [String]) throws {
        do { try KeptFile.write(ids, to: file) } catch { throw NotSaved() }
    }
}

private enum KeptFile {
    /// `nil` only when there is no file.
    static func read<Value: Decodable>(_ type: Value.Type, at file: URL) throws -> Value? {
        // `fileExists` also says no when it could not look.
        do {
            _ = try FileManager.default.attributesOfItem(atPath: file.path)
        } catch CocoaError.fileReadNoSuchFile {
            return nil
        }
        guard let bytes = FileManager.default.contents(atPath: file.path) else {
            throw CocoaError(.fileReadUnknown)
        }
        return try JSONDecoder().decode(type, from: bytes)
    }

    static func write<Value: Encodable>(_ value: Value, to file: URL) throws {
        try FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(value).write(to: file, options: .atomic)
    }
}
