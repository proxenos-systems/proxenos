// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// What a signing does with the state around it: the records its review was
// made from, the files it writes, and the root key the screen shows. The
// model runs on a software key, a store and folders of the test's own.

import CryptoKit
import Foundation
import LocalAuthentication
import Testing

@testable import ProxenosRoot

private let seatA = fixtureUUID("seat-a")
private let seatB = fixtureUUID("seat-b")

private func hex(_ fill: String) -> String { String(repeating: fill, count: 32) }

private func record(_ id: String) -> CeremonyRequest.GrantRecord {
    let now = UInt64(Date().timeIntervalSince1970)
    return CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: "123e4567-e89b-12d3-a456-426614174000",
        seatDeviceUUID: seatA, grantClass: .sshAdmission,
        binding: .sshAdmission(.init(dialerDeviceUUIDs: [seatA], targetServices: ["ssh"])),
        notBeforeUnix: now, expiresAtUnix: now + 3_600, useCount: nil, humanInLoop: false)
}

/// Counts what it is asked to sign: 0 is "before any key prompt".
private final class CountingSigner: RootSigner {
    private let inner = SoftwareSigner()
    private(set) var asked = 0
    var publicKeyX963: Data { inner.publicKeyX963 }
    func sign(_ message: Data) throws -> Data {
        asked += 1
        return try inner.sign(message)
    }
}

/// The three stored items as bytes, with a look at the moment of the save.
private final class WatchedStore: BaselineStore {
    var inner = AnchorBackedBaselineStore()
    var onSave: (() throws -> Void)?
    /// How many of the three items, in the store's order, a save writes
    /// before it fails; `nil`: it does not fail.
    var itemsSavedBeforeError: Int?
    var unreadableAfterError = false
    private var failed = false

    func load() throws -> Baseline? {
        if failed && unreadableAfterError { throw BaselineStoreError.keychain(-2) }
        return try inner.load()
    }
    func recoveryAnchor() -> BaselineAnchor? { inner.recoveryAnchor() }
    func restoreWitnessPresent() -> Bool { inner.restoreWitnessPresent() }
    func save(_ baseline: Baseline) throws {
        try onSave?()
        let before = items
        try inner.save(baseline)
        guard let saved = itemsSavedBeforeError else { return }
        if saved < 1 { inner.baselineData = before[0] }
        if saved < 2 { inner.anchorData = before[1] }
        inner.witnessData = before[2]
        failed = true
        throw BaselineStoreError.keychain(-1)
    }

    var items: [Data?] { [inner.baselineData, inner.anchorData, inner.witnessData] }
}

@MainActor
private final class Rig {
    let signer = CountingSigner()
    let store = WatchedStore()
    var files = SignedFiles.temporary()
    private(set) var made = 0

    init(epoch: UInt64? = 3) {
        guard let epoch else { return }
        store.inner = .healthy(
            Baseline(
                lastSignedEpoch: epoch,
                members: [
                    .init(name: seatA, endpointIDHex: hex("11")),
                    .init(name: seatB, endpointIDHex: hex("22")),
                ],
                signedRequestDigests: ["earlier": epoch],
                grants: GrantPlaneBaseline(
                    lastSignedSeq: 6, records: [GrantBaselineRecord(record("g-old"))])))
    }

    var root: RootKey {
        RootKey(
            stored: { _ in self.signer },
            loadOrCreate: { _ in
                self.made += 1
                return self.signer
            })
    }

    func model() -> CeremonyModel {
        CeremonyModel(store: store, files: files, root: root)
    }

    /// Both seats stay, and the grant set is replaced: three files.
    static func request(id: String = "ceremony") -> CeremonyRequest {
        CeremonyRequest(
            version: 5, ceremonyID: id, installedEpoch: 3,
            existing: [
                .init(uuid: seatA, endpointIDHex: hex("11")),
                .init(uuid: seatB, endpointIDHex: hex("22")),
            ],
            new: [], relays: [],
            grants: .replace(
                .init(installedSeq: 6, refreshIntervalSecs: nil, records: [record("g-new")])))
    }

    static func allNew(grants: CeremonyRequest.Grants = .none) -> CeremonyRequest {
        CeremonyRequest(
            version: 5, ceremonyID: "all-new", installedEpoch: 0, existing: [],
            new: [.init(endpointIDHex: hex("33"), capabilityPubkeyHex: nil, proposedPetname: nil)],
            relays: [], grants: grants)
    }

    /// Waiting files of an earlier signing of `request` as epoch 4, with a
    /// grant set of another sequence.
    @discardableResult
    func leaveWaiting(_ request: CeremonyRequest) throws -> URL {
        let folder = files.waitingFolder(epoch: 4, requestDigest: request.canonicalDigest)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in ["root-pub.sec1", "snapshot-4.bin", "grant-set-9.bin"] {
            try Data("waiting".utf8).write(to: folder.appendingPathComponent(name))
        }
        return folder
    }

    /// A folder of signed files, as an earlier signing left it.
    func leaveFolder(epoch: UInt64, rootKey: Data?) throws {
        let folder = files.folder(epoch: epoch)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Data("old snapshot".utf8).write(
            to: folder.appendingPathComponent("snapshot-\(epoch).bin"))
        try Data("old grants".utf8).write(to: folder.appendingPathComponent("grant-set-1.bin"))
        try rootKey?.write(to: folder.appendingPathComponent("root-pub.sec1"))
    }

    func names(epoch: UInt64) -> [String]? {
        files.exports().first { $0.epoch == epoch }?.urls.map(\.lastPathComponent)
    }

    var waitingCount: Int {
        ((try? FileManager.default.contentsOfDirectory(atPath: files.waiting.path)) ?? []).count
    }
}

private let threeFiles = ["grant-set-7.bin", "root-pub.sec1", "snapshot-4.bin"]

@MainActor
struct ReviewedRecords {
    enum Change: CaseIterable {
        case anotherSigning, memberAdded, historyAlone, grantRevoked, anchorAlone, witnessAlone, recordGone
    }

    @Test func anUnchangedStoreSigns() throws {
        let rig = Rig()
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(model.signedExports.map(\.epoch) == [4])
        #expect(try rig.store.load()?.lastSignedEpoch == 4)
        #expect(model.request == nil)
    }

    /// Whatever moved in the store, the review on the screen is not of it.
    @Test(arguments: Change.allCases)
    func aReviewOfOtherRecordsIsNotSigned(change: Change) throws {
        let rig = Rig()
        let model = rig.model()
        try model.review(Rig.request())

        var stored = try #require(try rig.store.load())
        switch change {
        case .anotherSigning:
            stored.lastSignedEpoch = 4
            stored.signedRequestDigests["other"] = 4
            try rig.store.save(stored)
        case .memberAdded:
            // The request does not name it: signing would retire it unseen.
            stored.members.append(.init(name: fixtureUUID("seat-c"), endpointIDHex: hex("44")))
            try rig.store.save(stored)
        case .historyAlone:
            // The review would name a holder that it did not.
            stored.keyHistory = .init(
                sinceEpoch: 1,
                entries: [
                    .init(
                        epoch: 2, uuid: fixtureUUID("seat-d"), endpointIDHex: hex("55"),
                        capabilityPubkeyHex: nil)
                ])
            try rig.store.save(stored)
        case .grantRevoked:
            stored.grants?.records = []
            try rig.store.save(stored)
        case .anchorAlone:
            rig.store.inner.anchorData = nil
        case .witnessAlone:
            rig.store.inner.witnessData = nil
        case .recordGone:
            rig.store.inner.baselineData = nil
        }
        let before = rig.store.items

        model.approveAndSign()

        #expect(model.lastError?.code == "CeremonyError.recordsChangedSinceReview")
        #expect(rig.signer.asked == 0)
        #expect(rig.store.items == before)
        #expect(rig.files.exports().isEmpty)
        #expect(model.request != nil)
    }

    /// Two windows, each with a request of its own: the signing in one
    /// changes the record that the other's review was made from.
    @Test func aSecondWindowsSigningIsSeen() throws {
        let rig = Rig()
        let first = rig.model()
        let second = rig.model()
        try first.review(Rig.request(id: "one"))
        try second.review(Rig.request(id: "two"))
        second.approveAndSign()
        #expect(second.lastError == nil)

        first.approveAndSign()
        #expect(first.lastError?.code == "CeremonyError.recordsChangedSinceReview")
        #expect(rig.files.exports().map(\.epoch) == [4])

        // A new import is reviewed against the new record, and signs.
        try first.review(
            CeremonyRequest(
                version: 5, ceremonyID: "one", installedEpoch: 3,
                existing: Rig.request().existing, new: [], relays: [], grants: .none))
        #expect(first.pendingEpoch == 5)
        first.lastError = nil
        first.approveAndSign()
        #expect(first.lastError == nil)
        #expect(rig.files.exports().map(\.epoch) == [5, 4])
    }

    @Test func aSigningNeverMakesARoot() throws {
        let rig = Rig()
        var made = 0
        let model = CeremonyModel(
            store: rig.store, files: rig.files,
            root: RootKey(
                stored: { _ in nil },
                loadOrCreate: { _ in
                    made += 1
                    return rig.signer
                }))
        try model.review(Rig.request())
        let before = rig.store.items
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.noStoredRoot")
        #expect(made == 0)
        #expect(rig.signer.asked == 0)
        #expect(rig.store.items == before)
        #expect(rig.files.exports().isEmpty)
    }
}

@MainActor
struct SignedFilesAcrossAStop {
    /// Where the app stops. The record's save writes three items; the anchor
    /// and the witness follow the record itself.
    enum Stop: CaseIterable {
        case betweenTwoFiles, beforeTheSave, afterTheRecordAlone, afterTheSave, atTheEnd

        var recorded: Bool { self != .betweenTwoFiles && self != .beforeTheSave }
    }

    /// Signs once, then puts the folders and the stored items back to what
    /// they were at the stop, as a new start of the app finds them.
    private func stopped(_ stop: Stop) throws -> (rig: Rig, signed: [String: Data]) {
        let fm = FileManager.default
        let rig = Rig()
        let base = rig.files.listed.deletingLastPathComponent()
        let atSave = base.deletingLastPathComponent()
            .appendingPathComponent("at-save-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: base, withIntermediateDirectories: true)
        let before = rig.store.items
        rig.store.onSave = { try fm.copyItem(at: base, to: atSave) }

        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        rig.store.onSave = nil
        try #require(model.lastError == nil)
        var signed: [String: Data] = [:]
        for url in try #require(model.signedExports.first).urls {
            signed[url.lastPathComponent] = try Data(contentsOf: url)
        }

        if stop != .atTheEnd {
            rig.files = SignedFiles(
                listed: atSave.appendingPathComponent("listed", isDirectory: true),
                waiting: atSave.appendingPathComponent("waiting", isDirectory: true))
        }
        // The files were there at the stop: a start that finds none settled nothing.
        try #require(rig.waitingCount == (stop == .atTheEnd ? 0 : 1))
        switch stop {
        case .betweenTwoFiles, .beforeTheSave:
            rig.store.inner.baselineData = before[0]
            rig.store.inner.anchorData = before[1]
            rig.store.inner.witnessData = before[2]
        case .afterTheRecordAlone:
            rig.store.inner.anchorData = before[1]
            rig.store.inner.witnessData = before[2]
        case .afterTheSave, .atTheEnd:
            break
        }
        if stop == .betweenTwoFiles,
            let folder = try? fm.contentsOfDirectory(
                at: rig.files.waiting, includingPropertiesForKeys: nil
            ).first
        {
            try fm.removeItem(at: folder.appendingPathComponent("snapshot-4.bin"))
        }
        return (rig, signed)
    }

    /// A recorded epoch has all its files at the next start; one that was
    /// not recorded shows none, and is signed anew.
    @Test(arguments: Stop.allCases)
    func theNextStartHasEveryRecordedFileAndNoOther(stop: Stop) throws {
        let (rig, signed) = try stopped(stop)
        #expect(Set(signed.keys) == Set(threeFiles))

        let model = rig.model()
        #expect(model.lastError == nil)
        #expect(rig.waitingCount == 0)
        if stop.recorded {
            #expect(model.signedExports.map(\.epoch) == [4])
            for (name, data) in signed {
                let url = rig.files.folder(epoch: 4).appendingPathComponent(name)
                #expect((try? Data(contentsOf: url)) == data, "\(name)")
            }
            #expect(try rig.store.load()?.lastSignedEpoch == 4)
        } else {
            #expect(model.signedExports.isEmpty)
            try model.review(Rig.request())
            model.approveAndSign()
            #expect(model.lastError == nil)
            #expect(model.signedExports.map(\.epoch) == [4])
            #expect(rig.names(epoch: 4) == threeFiles)
        }
    }

    /// An error of the save is told. Before the record is written nothing of
    /// the signing stays, and it can be made again.
    @Test func aSaveErrorBeforeTheRecordLeavesNoFile() throws {
        let rig = Rig()
        let model = rig.model()
        try model.review(Rig.request())
        rig.store.itemsSavedBeforeError = 0
        model.approveAndSign()
        #expect(model.lastError?.code == "BaselineStoreError.keychain")
        #expect(rig.waitingCount == 0)
        #expect(rig.files.exports().isEmpty)

        rig.store.itemsSavedBeforeError = nil
        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == threeFiles)
    }

    /// After the record is written, on the anchor or on the witness, the
    /// epoch counts: its files are in the list at once, and the same request
    /// is not signed again.
    @Test(arguments: [1, 2])
    func aSaveErrorAfterTheRecordListsTheFiles(itemsSaved: Int) throws {
        let rig = Rig()
        let model = rig.model()
        let request = Rig.request()
        try model.review(request)
        rig.store.itemsSavedBeforeError = itemsSaved
        model.approveAndSign()
        #expect(model.lastError?.code == "BaselineStoreError.keychain")
        #expect(model.status == nil)
        #expect(model.signedExports.map(\.epoch) == [4])
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(rig.waitingCount == 0)

        rig.store.itemsSavedBeforeError = nil
        let asked = rig.signer.asked
        try model.review(request)
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.alreadySigned")
        #expect(rig.signer.asked == asked)
        #expect(model.signedExports.map(\.epoch) == [4])
    }

    /// Records that cannot be read after the error decide nothing either.
    @Test func aSaveErrorWithUnreadableRecordsLeavesTheFilesWaiting() throws {
        let rig = Rig()
        let model = rig.model()
        try model.review(Rig.request())
        rig.store.itemsSavedBeforeError = 1
        rig.store.unreadableAfterError = true
        model.approveAndSign()
        #expect(model.lastError?.code == "BaselineStoreError.keychain")
        #expect(rig.waitingCount == 1)
        #expect(model.signedExports.isEmpty)

        rig.store.unreadableAfterError = false
        #expect(rig.model().signedExports.map(\.epoch) == [4])
    }

    /// The waiting folder cannot be changed, or not even listed. The start and
    /// the import say so too, and the import still opens its review.
    @Test(arguments: [0o555, 0o300])
    func nothingIsSignedWhileEarlierFilesCannotBeRemoved(permissions: Int) throws {
        let fm = FileManager.default
        let rig = Rig()
        let left = rig.files.waiting.appendingPathComponent("epoch-4-unrecorded")
        try fm.createDirectory(at: left, withIntermediateDirectories: true)
        try fm.setAttributes(
            [.posixPermissions: permissions], ofItemAtPath: rig.files.waiting.path)
        defer {
            try? fm.setAttributes(
                [.posixPermissions: 0o755], ofItemAtPath: rig.files.waiting.path)
        }
        let model = rig.model()
        #expect(model.lastError?.code == "SignedFilesError.waitingFilesLeft", "at the start")

        model.lastError = nil
        try model.review(Rig.request())
        #expect(model.lastError?.code == "SignedFilesError.waitingFilesLeft", "at the import")
        #expect(model.request != nil)

        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError?.code == "SignedFilesError.waitingFilesLeft", "at the signing")
        #expect(rig.signer.asked == 0)
        #expect(rig.files.exports().isEmpty)
        #expect(try rig.store.load()?.lastSignedEpoch == 3)
    }

    /// A recorded epoch's files that cannot reach the list stop the next
    /// signing too, and it says that it signed nothing. The start and the
    /// import name the epoch before that.
    @Test func nothingIsSignedWhileEarlierFilesCannotBeListed() throws {
        let fm = FileManager.default
        let (rig, _) = try stopped(.afterTheSave)
        let asked = rig.signer.asked
        let listed = rig.files.listed
        try fm.createDirectory(at: listed, withIntermediateDirectories: true)
        try fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: listed.path)
        defer {
            try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path)
        }
        let told = presentableDescription(SignedFilesError.earlierNotListed(epoch: 4))
        let model = rig.model()
        #expect(model.lastError?.message == told, "at the start")

        model.lastError = nil
        try model.review(Rig.request(id: "the next one"))
        #expect(model.lastError?.message == told, "at the import")
        #expect(model.request != nil)

        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError?.message == told, "at the signing")
        #expect(rig.signer.asked == asked)
        #expect(try rig.store.load()?.lastSignedEpoch == 4)
        #expect(rig.waitingCount == 1)

        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path)
        #expect(rig.model().signedExports.map(\.epoch) == [4])
    }

    /// The error of the start is still up when an import fails: the import's
    /// own error is the one shown.
    @Test func aFailedImportShowsItsOwnError() throws {
        let fm = FileManager.default
        let (rig, _) = try stopped(.afterTheSave)
        let listed = rig.files.listed
        try fm.createDirectory(at: listed, withIntermediateDirectories: true)
        try fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: listed.path)
        defer {
            try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path)
        }
        let model = rig.model()
        try #require(model.lastError?.code == "SignedFilesError.earlierNotListed")
        model.importRequest(.failure(CeremonyRequestError.unreadable))
        #expect(model.lastError?.code == "CeremonyRequestError.unreadable")
    }

    /// Files that settle without an error say nothing about another one.
    @Test func aSettlingThatSucceedsClearsNoError() throws {
        let rig = Rig()
        let model = rig.model()
        model.lastError = PresentedError(message: "another error")
        try model.review(Rig.request())
        #expect(model.lastError?.message == "another error")
    }

    /// The signing counts once its record is saved: files that cannot reach
    /// the list are told, and the next start lists them.
    @Test func filesThatCannotReachTheListAreToldAndListedLater() throws {
        let fm = FileManager.default
        let rig = Rig()
        let listed = rig.files.listed
        try fm.createDirectory(at: listed, withIntermediateDirectories: true)
        try fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: listed.path)
        defer {
            try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path)
        }
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError?.code == "SignedFilesError.notListed")
        #expect(model.status == nil)
        #expect(try rig.store.load()?.lastSignedEpoch == 4)
        #expect(rig.waitingCount == 1)

        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path)
        #expect(rig.model().signedExports.map(\.epoch) == [4])
        #expect(rig.names(epoch: 4) == threeFiles)
    }

    /// Lost records say nothing about files that wait: they are kept, not
    /// shown, and no hindrance; the next recorded signing settles them.
    @Test func filesWaitBesideLostRecordsUntilTheNextSigning() throws {
        let (rig, _) = try stopped(.afterTheSave)
        rig.store.inner.baselineData = nil
        rig.store.inner.anchorData = nil
        let model = rig.model()
        #expect(rig.waitingCount == 1)
        #expect(model.signedExports.isEmpty)

        try model.review(Rig.allNew())
        model.confirmedEpochText = "3"
        model.confirmedLastGrantSeqText = "6"
        model.lossConfirmed = true
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == ["root-pub.sec1", "snapshot-4.bin"])
        #expect(rig.waitingCount == 1)

        #expect(rig.model().signedExports.map(\.epoch) == [4])
        #expect(rig.names(epoch: 4) == ["root-pub.sec1", "snapshot-4.bin"])
        #expect(rig.waitingCount == 0)
    }

    /// The same request, signed again beside its files that wait: only the
    /// new files are listed.
    @Test func theSameRequestSignedAgainReplacesItsWaitingFiles() throws {
        let rig = Rig(epoch: nil)
        let request = Rig.allNew(grants: .replace(
            .init(installedSeq: 0, refreshIntervalSecs: nil, records: [])))
        try rig.leaveWaiting(request)
        _ = try CeremonyEngine.sign(
            request: request, signer: rig.signer, store: rig.store,
            reviewed: .init(in: rig.store), files: rig.files, confirmedLastSignedEpoch: 3,
            confirmedLastSignedGrantSeq: 6, revokeAllAcknowledged: true)
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(
            try Data(
                contentsOf: rig.files.folder(epoch: 4).appendingPathComponent("snapshot-4.bin"))
                != Data("waiting".utf8))
        #expect(rig.waitingCount == 0)
    }

    /// A stop after the new files are written and before they replace the
    /// old ones: the old folder is whole, and the new files are gone.
    @Test func aStopBeforeTheReplacementKeepsTheOldFiles() throws {
        let rig = Rig(epoch: nil)
        let old = try rig.leaveWaiting(Rig.allNew())
        _ = try rig.files.writeAside(["snapshot-4.bin": Data("new".utf8)])
        #expect(rig.waitingCount == 2)
        _ = rig.model()
        #expect(rig.waitingCount == 1)
        #expect(
            try FileManager.default.contentsOfDirectory(atPath: old.path).sorted()
                == ["grant-set-9.bin", "root-pub.sec1", "snapshot-4.bin"])
        #expect(
            try Data(contentsOf: old.appendingPathComponent("snapshot-4.bin"))
                == Data("waiting".utf8))
    }

    /// Only a signing's folder waits for the records.
    @Test(arguments: [true, false])
    func aFolderThatIsNoSigningsIsRemoved(recordsReadable: Bool) throws {
        let rig = Rig()
        for name in ["other", "epoch-x-digest"] {
            try FileManager.default.createDirectory(
                at: rig.files.waiting.appendingPathComponent(name),
                withIntermediateDirectories: true)
        }
        #expect(rig.waitingCount == 2)
        try rig.files.settle(recordsReadable ? .init(in: rig.store) : nil)
        #expect(rig.waitingCount == 0)
        #expect(rig.files.exports().isEmpty)
    }

    /// The waiting files stay out of phone backups; the listed ones do not.
    @Test func onlyTheWaitingFolderIsKeptOutOfBackups() throws {
        let rig = Rig()
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError == nil)
        func excluded(_ url: URL) throws -> Bool? {
            var fresh = url
            fresh.removeAllCachedResourceValues()
            return try fresh.resourceValues(forKeys: [.isExcludedFromBackupKey])
                .isExcludedFromBackup
        }
        #expect(try excluded(rig.files.waiting) == true)
        #expect(try excluded(rig.files.folder(epoch: 4)) == false)
        #expect(try excluded(rig.files.listed) == false)
        for name in threeFiles {
            #expect(
                try excluded(rig.files.folder(epoch: 4).appendingPathComponent(name)) == false)
        }
    }

    /// Records that cannot be read now decide nothing; the next import that
    /// can read them settles the files.
    @Test func unreadableRecordsLeaveTheFilesWaitingUntilAnImportReadsThem() throws {
        let (rig, _) = try stopped(.afterTheSave)
        let good = rig.store.inner.anchorData
        rig.store.inner.anchorData = try JSONEncoder().encode(
            BaselineAnchor(lastSignedEpoch: 9, signedRequestDigestKeys: [], tombstoneUUIDs: []))
        let model = rig.model()
        #expect(model.signedExports.isEmpty)
        #expect(rig.waitingCount == 1)

        rig.store.inner.anchorData = good
        try model.review(Rig.request(id: "the next one"))
        #expect(model.signedExports.map(\.epoch) == [4])
        #expect(rig.waitingCount == 0)
    }
}

@MainActor
struct AnEpochFolderThatExists {
    @Test func anotherRootsFilesAreSetAside() throws {
        let rig = Rig()
        try rig.leaveFolder(epoch: 4, rootKey: SoftwareSigner().publicKeyX963)
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(model.signedExports.map(\.epoch) == [4])

        let aside = try #require(
            try FileManager.default.contentsOfDirectory(
                at: rig.files.listed, includingPropertiesForKeys: nil
            ).first { $0.lastPathComponent.hasPrefix("earlier-epoch-4-") })
        #expect(
            try Data(contentsOf: aside.appendingPathComponent("snapshot-4.bin"))
                == Data("old snapshot".utf8))
        #expect(
            try Data(contentsOf: aside.appendingPathComponent("grant-set-1.bin"))
                == Data("old grants".utf8))
    }

    /// Lost records and an entered epoch that is too low: refused, and the
    /// highest listed epoch is the way on.
    @Test func anEnteredEpochBelowTheFilesIsRefusedUntilItIsRight() throws {
        let rig = Rig(epoch: nil)
        try rig.leaveFolder(epoch: 4, rootKey: rig.signer.publicKeyX963)
        let model = rig.model()
        try model.review(Rig.allNew())
        model.confirmedEpochText = "3"
        model.confirmedLastGrantSeqText = "6"
        model.lossConfirmed = true
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.enteredEpochTooLow")
        #expect(rig.signer.asked == 0)
        #expect(try rig.store.load() == nil)
        #expect(rig.names(epoch: 4) == ["grant-set-1.bin", "root-pub.sec1", "snapshot-4.bin"])

        model.lastError = nil
        model.confirmedEpochText = "4"
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(model.signedExports.map(\.epoch) == [5, 4])
        #expect(try rig.store.load()?.lastSignedEpoch == 5)
    }

    /// This root's files, or files that do not say whose they are, beside a
    /// record that has not signed their epoch.
    @Test(arguments: [true, false])
    func anEpochWithThisRootsFilesIsNotSignedAgain(keyFilePresent: Bool) throws {
        let rig = Rig()
        try rig.leaveFolder(epoch: 4, rootKey: keyFilePresent ? rig.signer.publicKeyX963 : nil)
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordOlderThanFiles")
        #expect(rig.signer.asked == 0)
        #expect(try rig.store.load()?.lastSignedEpoch == 3)
        let folder = rig.files.folder(epoch: 4)
        #expect(
            try Data(contentsOf: folder.appendingPathComponent("snapshot-4.bin"))
                == Data("old snapshot".utf8))
    }

    /// A folder that cannot be read may hold this root's files.
    @Test(arguments: [0o300, 0o000])
    func aFolderThatCannotBeReadBarsItsEpoch(permissions: Int) throws {
        let fm = FileManager.default
        let rig = Rig()
        try rig.leaveFolder(epoch: 4, rootKey: rig.signer.publicKeyX963)
        let folder = rig.files.folder(epoch: 4)
        try fm.setAttributes([.posixPermissions: permissions], ofItemAtPath: folder.path)
        defer { try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path) }
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordOlderThanFiles")
        #expect(rig.signer.asked == 0)
        #expect(try rig.store.load()?.lastSignedEpoch == 3)
        #expect(
            try fm.contentsOfDirectory(atPath: rig.files.listed.path) == ["epoch-4"])
    }

    @Test func nothingIsSignedWhileTheListCannotBeRead() throws {
        let fm = FileManager.default
        let rig = Rig()
        try rig.leaveFolder(epoch: 4, rootKey: rig.signer.publicKeyX963)
        let listed = rig.files.listed
        try fm.setAttributes([.posixPermissions: 0o300], ofItemAtPath: listed.path)
        defer { try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: listed.path) }
        let told =
            "Nothing was signed now. The list of signed artifacts could not be read. Restart this phone and try again."
        let model = rig.model()
        #expect(model.lastError?.message == told, "at the start")

        model.lastError = nil
        try model.review(Rig.request())
        #expect(model.lastError?.message == told, "at the import")
        #expect(model.request != nil)

        model.lastError = nil
        model.approveAndSign()
        #expect(model.lastError?.message == told, "at the signing")
        #expect(rig.signer.asked == 0)
        #expect(try rig.store.load()?.lastSignedEpoch == 3)
    }

    /// A folder without files holds no signing. The new files take its place.
    @Test func anEmptyFolderBarsNothing() throws {
        let rig = Rig()
        for epoch: UInt64 in [4, 6] {
            try FileManager.default.createDirectory(
                at: rig.files.folder(epoch: epoch), withIntermediateDirectories: true)
        }
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(model.signedExports.map(\.epoch) == [4])
    }

    /// The record is lost and its anchor is not: the screen asks for no
    /// epoch, so the refusal does not blame an entered one.
    @Test func filesBesideARecoveredRecordAreNotAnEntryError() throws {
        let rig = Rig()
        try rig.leaveFolder(epoch: 4, rootKey: rig.signer.publicKeyX963)
        rig.store.inner.baselineData = nil
        let model = rig.model()
        try model.review(Rig.allNew())
        model.lossConfirmed = true
        model.approveAndSign()
        #expect(model.lastError?.code == "CeremonyError.recordOlderThanFiles")
        #expect(rig.signer.asked == 0)
        #expect(try rig.store.load() == nil)
    }

    /// The list has no files of the epoch that would be signed, but later
    /// ones of this root, or later ones that do not say whose they are:
    /// refused, and the newest is named. Entering that one signs the next.
    @Test(arguments: [true, false])
    func laterFilesBarAnEarlierEpoch(keyFilePresent: Bool) throws {
        let kept = Rig()
        let lost = Rig(epoch: nil)
        for rig in [kept, lost] {
            for epoch: UInt64 in [6, 7] {
                try rig.leaveFolder(
                    epoch: epoch, rootKey: keyFilePresent ? rig.signer.publicKeyX963 : nil)
            }
        }
        #expect(throws: CeremonyError.recordOlderThanFiles(epoch: 7)) {
            _ = try CeremonyEngine.sign(
                request: Rig.request(), signer: kept.signer, store: kept.store,
                reviewed: .init(in: kept.store), files: kept.files)
        }
        #expect(throws: CeremonyError.enteredEpochTooLow(epoch: 7)) {
            _ = try CeremonyEngine.sign(
                request: Rig.allNew(), signer: lost.signer, store: lost.store,
                reviewed: .init(in: lost.store), files: lost.files,
                confirmedLastSignedEpoch: 3, confirmedLastSignedGrantSeq: 6)
        }
        #expect(kept.signer.asked == 0)
        #expect(lost.signer.asked == 0)
        #expect(try kept.store.load()?.lastSignedEpoch == 3)
        #expect(try lost.store.load() == nil)

        _ = try CeremonyEngine.sign(
            request: Rig.allNew(), signer: lost.signer, store: lost.store,
            reviewed: .init(in: lost.store), files: lost.files,
            confirmedLastSignedEpoch: 7, confirmedLastSignedGrantSeq: 6)
        #expect(try lost.store.load()?.lastSignedEpoch == 8)
        #expect(lost.files.exports().map(\.epoch) == [8, 7, 6])
    }

    @Test func laterFilesOfAnotherRootBarNothing() throws {
        let rig = Rig()
        try rig.leaveFolder(epoch: 6, rootKey: SoftwareSigner().publicKeyX963)
        let model = rig.model()
        try model.review(Rig.request())
        model.approveAndSign()
        #expect(model.lastError == nil)
        #expect(rig.names(epoch: 4) == threeFiles)
        #expect(model.signedExports.map(\.epoch) == [6, 4])
    }
}

@MainActor
struct TheRootKeyOnTheScreen {
    /// The name under which builds before this one kept a copy of the key.
    private static let copy = "root-public-key-hex"

    @Test(arguments: [nil, "04beef"] as [String?])
    func itIsTheStoredKeysOwn(inPreferences: String?) {
        let kept = UserDefaults.standard.string(forKey: Self.copy)
        UserDefaults.standard.set(inPreferences, forKey: Self.copy)
        defer { UserDefaults.standard.set(kept, forKey: Self.copy) }
        let rig = Rig()
        #expect(rig.model().rootPublicKeyHex == rig.signer.publicKeyX963.hexString)
        #expect(rig.made == 0)
        #expect(rig.signer.asked == 0)
    }

    @Test func aKeyThatCannotBeReadIsNotShownAndIsReadAgainAtAnImport() throws {
        struct Unreadable: Error {}
        let rig = Rig()
        var readable = false
        let model = CeremonyModel(
            store: rig.store, files: rig.files,
            root: RootKey(
                stored: { _ in
                    if !readable { throw Unreadable() }
                    return rig.signer
                },
                loadOrCreate: { _ in rig.signer }))
        #expect(model.rootPublicKeyHex == nil)
        readable = true
        model.importRequest(.failure(Unreadable()))
        #expect(model.lastError != nil)
        #expect(model.rootPublicKeyHex == rig.signer.publicKeyX963.hexString)
    }
}

/// The words of the refusals and explanations, whole: a person acts on them.
struct SigningStateCopy {
    @Test func aFloorRefusalSaysWhatToCompareAndNeverToRestore() {
        #expect(
            presentableDescription(CeremonyError.epochBehindFleet(signing: 6, installed: 8))
                == "Nothing was signed. The mesh's installed epoch was given as 8, but this phone would sign epoch 6 next. The number may be wrong, or the request may be meant for another mesh. If you entered a number on this screen yourself, check that one first. Compare it with the Fleet pane of a machine you trust in this phone's mesh. If that shows a lower number, ask for a new request. If it shows 8 or a higher number, this phone's records are older than the mesh: keep the phone as it is and get help first. Do not restore it from a backup: the root key may not survive that.")
        #expect(
            presentableDescription(CeremonyError.grantSeqBehindFleet(signing: 3, installed: 5))
                == "Nothing was signed. The mesh's installed grant-set sequence was given as 5, but this phone would sign grant set 3 next. The number may be wrong, or the request may be meant for another mesh. If you entered a number on this screen yourself, check that one first. Compare it with the Grants pane of a machine you trust in this phone's mesh. If that shows a lower number, ask for a new request. If it shows 5 or a higher number, this phone's records are older than the mesh: keep the phone as it is and get help first. Do not restore it from a backup: the root key may not survive that.")
    }

    /// With the restore witness there and without it, the same refusal and
    /// the same words.
    @Test(arguments: [true, false])
    func theFloorRefusesWithAndWithoutTheWitness(witness: Bool) throws {
        let store = AnchorBackedBaselineStore.healthy(
            Baseline(lastSignedEpoch: 5, members: [], signedRequestDigests: [:]))
        if !witness { store.witnessData = nil }
        #expect(throws: CeremonyError.epochBehindFleet(signing: 6, installed: 8)) {
            _ = try CeremonyEngine.sign(
                request: CeremonyRequest(
                    version: 5, ceremonyID: "floor", installedEpoch: 8, existing: [], new: [],
                    relays: [], grants: .none),
                signer: SoftwareSigner(), store: store,
                confirmedInstalledEpoch: witness ? nil : 4,
                confirmedInstalledGrantSeq: witness ? nil : 0)
        }
    }

    @MainActor
    @Test func aKeyChangeSaysWhatItMeans() throws {
        let model = CeremonyModel(store: InMemoryBaselineStore(), files: .temporary())
        let endpoint = try #require(
            ChangeDetail(
                .endpoint(
                    .init(uuid: seatA, oldEndpointIDHex: hex("11"), newEndpointIDHex: hex("55"))),
                model: model))
        #expect(
            endpoint.explanations == [
                "This member keeps its ID. After this ceremony, every standing grant for that ID works for the new keys and no longer for the old ones."
            ])
        let added = try #require(
            ChangeDetail(
                .capabilityKey(
                    .init(
                        uuid: seatA, oldCapabilityPubkeyHex: nil,
                        newCapabilityPubkeyHex: hex("66"))),
                model: model))
        #expect(
            added.explanations == [
                "Without a capability key this member could only use the coordinator. After this ceremony, other machines also accept its connections."
            ])
        let replaced = try #require(
            ChangeDetail(
                .capabilityKey(
                    .init(
                        uuid: seatA, oldCapabilityPubkeyHex: hex("77"),
                        newCapabilityPubkeyHex: hex("66"))),
                model: model))
        #expect(replaced.explanations.isEmpty)
    }
}
