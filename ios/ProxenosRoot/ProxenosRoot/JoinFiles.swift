// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CoreTransferable
import CryptoKit
import Foundation
import UniformTypeIdentifiers

/// What a new machine needs from this phone: the root's public key and the
/// signed list that names it. The root's fingerprint is never part of it: the
/// person reads that from this phone's screen, and typing it on the machine
/// proves something only while it does not travel with the files.
struct JoinFiles: Equatable {
    let rootPublicKey: Data
    let list: Data

    /// The two files of a signed epoch, byte for byte; `nil` when one of them
    /// cannot be read.
    init?(_ export: SignedExport) {
        func read(_ name: String) -> Data? {
            export.urls.first { $0.lastPathComponent == name }
                .flatMap { FileManager.default.contents(atPath: $0.path) }
        }
        guard let root = read("root-pub.sec1"), let list = read("snapshot-\(export.epoch).bin")
        else { return nil }
        self.init(rootPublicKey: root, list: list)
    }

    init(rootPublicKey: Data, list: Data) {
        self.rootPublicKey = rootPublicKey
        self.list = list
    }

    /// The block of text that `proxd join -` reads, in the form that its reader
    /// fixes (`crates/proxenos-daemon/src/join/intake.rs`) and
    /// `join-phone-v1.json` pins. With `relay` it names the coordinator too, so
    /// `proxd join` can write the machine's settings. The line is not signed:
    /// `proxd` takes it only where the signed list holds both.
    func text(naming relay: ProxenosRelay? = nil) -> String {
        """
        proxenos-join v1
        root-pub \(rootPublicKey.base64EncodedString())
        snapshot \(list.base64EncodedString())

        """ + (relay.map { "coordinator \($0.coordinatorIDHex) \($0.relay.url)\n" } ?? "")
    }
}

/// The same text as one file, for a machine whose settings `proxd join` can
/// write from it.
struct JoinFile: Hashable, Transferable {
    let name: String
    let text: String

    /// The list's number and the time of its signing: another root's lists have
    /// the same numbers, and a second download of one name gets a number of its
    /// own from the system. No machine's name and nothing of the root's
    /// fingerprint is in it.
    static func name(epoch: UInt64, signed: Date?, in zone: TimeZone = .current) -> String {
        let time = signed.map { date in
            let format = DateFormatter()
            format.locale = Locale(identifier: "en_US_POSIX")
            format.timeZone = zone
            format.dateFormat = "-yyyyMMdd-HHmm"
            return format.string(from: date)
        }
        return "mesh-join-\(epoch)\(time ?? "").txt"
    }

    /// Written only when it is shared, into a folder that the system clears.
    func write() throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("JoinFiles", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent(name)
        try Data(text.utf8).write(to: url, options: .atomic)
        return url
    }

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: .plainText) { SentTransferredFile(try $0.write()) }
            .suggestedFileName { $0.name }
    }
}

/// The code that a machine shows once it has installed a signed list: the same
/// as `crates/proxenos-daemon/src/join/code.rs`, pinned by its vectors. It says
/// which list that was. It is no proof against an attacker and need not be.
enum JoinCode {
    private static let label = Data("proxenos/join-code/v1".utf8)
    private static let alphabet = Array("0123456789ABCDEFGHJKMNPQRSTVWXYZ")

    static func code(list: Data, endpointID: Data) -> String {
        let bits = SHA256.hash(data: label + list + endpointID).prefix(5)
            .reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
        let characters = (0..<8).map { alphabet[Int(bits >> UInt64(35 - 5 * $0) & 0x1f)] }
        return String(characters[..<4]) + " " + String(characters[4...])
    }

    /// A typed code as the machine shows it: any case and spacing, and O, I and
    /// L read as the digits they look like.
    static func normalized(_ typed: String) -> String {
        let characters = typed.uppercased().compactMap { character -> Character? in
            switch character {
            case "O": return "0"
            case "I", "L": return "1"
            case let c where c.isWhitespace || c == "-": return nil
            default: return character
            }
        }
        return String(characters.prefix(4)) + " " + String(characters.dropFirst(4))
    }

    /// Whether as many characters are typed as a code has.
    static func isWhole(_ typed: String) -> Bool { normalized(typed).count == 9 }
}
