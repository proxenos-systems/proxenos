// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// One signed epoch's persisted, always-exportable artifacts (the
/// `future/0044` fix): PUBLIC material only (root pub + signed snapshot).
struct SignedExport: Identifiable, Equatable {
    let epoch: UInt64
    let urls: [URL]
    var id: UInt64 { epoch }
}

/// The folders of signed files: the export list, and the place where a
/// signing's files wait until its record is saved. It only moves files:
/// `CeremonyEngine` holds the order of the steps and says what becomes of
/// files that still wait. A test passes folders of its own.
struct SignedFiles {
    /// `Documents/SignedArtifacts/` — durable app storage; the pre-5.2
    /// tmp-dir export was purgeable AND its UI affordance died on the next
    /// import (the epoch-7 phantom's mechanism).
    let listed: URL
    /// Outside the export list, so no build shows what lies here.
    let waiting: URL

    static let onThisPhone = SignedFiles(
        listed: FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("SignedArtifacts", isDirectory: true),
        waiting: FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("WaitingArtifacts", isDirectory: true))

    private var fm: FileManager { .default }

    func folder(epoch: UInt64) -> URL {
        listed.appendingPathComponent("epoch-\(epoch)", isDirectory: true)
    }

    /// The name holds what the replay ledger records of a signing, so the
    /// record alone tells whether it was saved.
    func waitingFolder(epoch: UInt64, requestDigest: String) -> URL {
        waiting.appendingPathComponent("epoch-\(epoch)-\(requestDigest)", isDirectory: true)
    }

    private static func epoch(ofListed folder: URL) -> UInt64? {
        let name = folder.lastPathComponent
        return name.hasPrefix("epoch-") ? UInt64(name.dropFirst("epoch-".count)) : nil
    }

    /// Every persisted export, newest first — rebuilt by scanning the
    /// directory, so the list survives restarts and needs no second ledger.
    /// For the screen: what cannot be read is left out.
    func exports() -> [SignedExport] {
        guard
            let entries = try? fm.contentsOfDirectory(
                at: listed, includingPropertiesForKeys: nil)
        else { return [] }
        return
            entries
            .compactMap { dir -> SignedExport? in
                guard let epoch = Self.epoch(ofListed: dir),
                    let files = try? fm.contentsOfDirectory(
                        at: dir, includingPropertiesForKeys: nil),
                    !files.isEmpty
                else { return nil }
                return SignedExport(
                    epoch: epoch,
                    urls: files.sorted { $0.lastPathComponent < $1.lastPathComponent })
            }
            .sorted { $0.epoch > $1.epoch }
    }

    /// Each epoch with a folder in the list, and the root key beside its files:
    /// `nil` where they do not say which root signed them, or cannot be read.
    /// Only a folder known to be empty is left out. For the check of a
    /// signing, so a list that cannot be read is an error.
    func signers() throws -> [(epoch: UInt64, root: Data?)] {
        let folders: [URL]
        do {
            folders = try fm.contentsOfDirectory(at: listed, includingPropertiesForKeys: nil)
        } catch CocoaError.fileReadNoSuchFile {
            return []
        } catch {
            throw SignedFilesError.listUnreadable
        }
        return folders.compactMap { folder in
            guard let epoch = Self.epoch(ofListed: folder) else { return nil }
            if let files = try? fm.contentsOfDirectory(atPath: folder.path), files.isEmpty {
                return nil
            }
            return (epoch, Self.rootKey(in: folder))
        }
    }

    /// Writes every file of one signing to its waiting folder. A folder that
    /// an earlier signing of the same request left there is replaced whole.
    func write(_ files: [String: Data], epoch: UInt64, requestDigest: String) throws {
        let written = try writeAside(files)
        let folder = waitingFolder(epoch: epoch, requestDigest: requestDigest)
        if fm.fileExists(atPath: folder.path) {
            _ = try fm.replaceItemAt(folder, withItemAt: written)
        } else {
            try fm.moveItem(at: written, to: folder)
        }
    }

    /// Writes the files down to the disk and reads each one back, in a folder
    /// whose name is no signing's: `settle` removes what a stop leaves here.
    func writeAside(_ files: [String: Data]) throws -> URL {
        try fm.createDirectory(at: waiting, withIntermediateDirectories: true)
        // The parent alone stays out of backups: on the waiting folder itself
        // the mark would move to the list with it.
        var parent = waiting
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try parent.setResourceValues(values)
        let folder = waiting.appendingPathComponent(
            "unfinished-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: folder, withIntermediateDirectories: false)
        for (name, data) in files {
            let url = folder.appendingPathComponent(name)
            try data.write(to: url)
            let handle = try FileHandle(forWritingTo: url)
            try handle.synchronize()
            try handle.close()
            guard fm.contents(atPath: url.path) == data else {
                throw CocoaError(.fileWriteUnknown)
            }
        }
        return folder
    }

    /// Moves a recorded signing's files to the list, all in one step. A
    /// folder that another root left there is renamed first; it stays on the
    /// phone and is not listed.
    func place(epoch: UInt64, requestDigest: String) throws {
        let source = waitingFolder(epoch: epoch, requestDigest: requestDigest)
        let target = folder(epoch: epoch)
        do {
            try fm.createDirectory(at: listed, withIntermediateDirectories: true)
            if fm.fileExists(atPath: target.path) {
                guard let root = Self.rootKey(in: source),
                    CeremonyEngine.barringEpoch(
                        epoch, root: root, listed: try signers().filter { $0.epoch == epoch })
                        == nil
                else { throw CocoaError(.fileWriteFileExists) }
                let time = Int(Date().timeIntervalSince1970)
                try fm.moveItem(
                    at: target,
                    to: listed.appendingPathComponent("earlier-epoch-\(epoch)-\(time)"))
            }
            try fm.moveItem(at: source, to: target)
        } catch {
            throw SignedFilesError.notListed(epoch: epoch)
        }
    }

    /// Settles every signing that a stop of the app or an error of the save
    /// cut short. With `nil` records every signing's files stay as they are.
    /// A folder whose name is not a signing's is removed.
    func settle(_ records: CeremonyEngine.StoredRecords?) throws {
        let folders: [URL]
        do {
            folders = try fm.contentsOfDirectory(at: waiting, includingPropertiesForKeys: nil)
        } catch CocoaError.fileReadNoSuchFile {
            return
        } catch {
            throw SignedFilesError.waitingFilesLeft
        }
        for folder in folders {
            let parts = folder.lastPathComponent.split(separator: "-", maxSplits: 2)
            let epoch = parts.count == 3 && parts[0] == "epoch" ? UInt64(parts[1]) : nil
            let decision = epoch.map {
                CeremonyEngine.waitingFiles(
                    epoch: $0, requestDigest: String(parts[2]), records: records)
            }
            switch decision {
            case .place:
                do { try place(epoch: epoch!, requestDigest: String(parts[2])) } catch {
                    throw SignedFilesError.earlierNotListed(epoch: epoch!)
                }
            case .leave:
                continue
            case .remove, nil:
                do { try fm.removeItem(at: folder) } catch {
                    throw SignedFilesError.waitingFilesLeft
                }
            }
        }
    }

    private static func rootKey(in folder: URL) -> Data? {
        let key = FileManager.default.contents(
            atPath: folder.appendingPathComponent("root-pub.sec1").path)
        return key?.count == 65 ? key : nil
    }
}

enum SignedFilesError: Error, LocalizedError, Equatable {
    case waitingFilesLeft
    case notListed(epoch: UInt64)
    case earlierNotListed(epoch: UInt64)
    case listUnreadable

    var errorDescription: String? {
        switch self {
        case .waitingFilesLeft:
            return "Nothing was signed now. Files of an earlier signing that was cut short "
                + "could not be removed. Restart this phone and try again."
        case .notListed(let epoch):
            return "Epoch \(epoch) was signed, but its files could not be moved to the list of "
                + "signed artifacts. Close the app and open it again: it tries again at "
                + "every start."
        case .earlierNotListed(let epoch):
            return "Nothing was signed now. Epoch \(epoch) was signed earlier, but its files "
                + "could not be moved to the list of signed artifacts. Close the app and open "
                + "it again: it tries again at every start."
        case .listUnreadable:
            return "Nothing was signed now. The list of signed artifacts could not be read. "
                + "Restart this phone and try again."
        }
    }
}
