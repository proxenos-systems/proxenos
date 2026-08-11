// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation
import Security

/// The phone's OWN record of what its root has signed (byzantion/2.3): the
/// last-signed epoch, the membership it signed, and the replay ledger. The
/// monotonic guard and the diff screen read exactly this — never
/// request-supplied context. Since gortyn/1.1 (ADR 0030) it also carries
/// the petname map and the tombstone set — the phone-side naming layer and
/// the retired-identity memory that makes G5's revival DETECTABLE, not
/// merely forbidden.
struct Baseline: Codable, Equatable {
    /// One retired identity: the device_uuid that must never be presented
    /// or allocated again, plus the last petname it bore (so a later
    /// petname collision can NAME the prior bearer — ADR 0030 decision 9 +
    /// the d17 collision flag). Transition-era tombstones hold the retired
    /// NAME-shaped identifiers; their `lastPetname` records the name
    /// itself (it was the human handle).
    struct Tombstone: Codable, Equatable {
        let uuid: String
        let lastPetname: String?
    }

    var lastSignedEpoch: UInt64
    /// The signed membership. `name` holds each cert's `device_uuid` — a
    /// canonical UUID once the fleet re-enrolls under format v3 (the
    /// stored JSON key stays `name`; the VALUE moved exactly as the wire's
    /// `device_uuid` did).
    var members: [CeremonyRequest.Member]
    /// The replay ledger: canonical request digest → the epoch it produced.
    /// An exact replay of ANY previously-signed request is refused
    /// mechanically, naming that epoch. Restarts empty on baseline loss —
    /// the phone genuinely lost its records; the loss path warns for this
    /// reason.
    var signedRequestDigests: [String: UInt64]
    /// The relay ceiling this phone last signed (byzantion/5.2) —
    /// Codable-OPTIONAL so a pre-phase-5 stored baseline decodes: `nil` =
    /// never-recorded, so the first v3 diff shows every relay as an
    /// ADDITION (correct and loud), never as "unchanged".
    var relays: [CeremonyRequest.Relay]? = nil
    /// The petname map (ADR 0030 decision 6): device_uuid → the operator's
    /// local name. Phone-side only, never signed, never distributed —
    /// naming comes from the approver's side, structurally.
    /// Codable-OPTIONAL (the `relays` precedent): a pre-gortyn baseline
    /// decodes with `nil`.
    var petnames: [String: String]? = nil
    /// Retired identities (ADR 0030 decision 9). Grows monotonically —
    /// a ceremony request presenting a tombstoned uuid as `existing`, and
    /// any allocation colliding with one, refuses by name.
    /// Codable-OPTIONAL, same precedent.
    var tombstones: [Tombstone]? = nil
}

/// The store's high-water anchor (gortyn/1.1, session-B decision 16): the
/// monotonic quantities a legitimate baseline can never take backwards —
/// the last-signed epoch, the FULL replay-ledger key set, and the FULL
/// tombstone uuid set (full sets, not counts: a substituted ledger of the
/// same size re-arms specific replays and must trip the guard too). Kept
/// as a SECOND keychain item so a partial/selective restore — the baseline
/// blob replaced while the anchor survives — is caught at load and routed
/// LOUD. A full same-device restore moves both items together and passes;
/// that case is the `installed_epoch` floor's, by design (the fleet is the
/// one anchor a phone-side restore does not restore).
struct BaselineAnchor: Codable, Equatable {
    var lastSignedEpoch: UInt64
    var signedRequestDigestKeys: Set<String>
    var tombstoneUUIDs: Set<String>

    /// Why `baseline` regresses against this anchor, or `nil` when it
    /// doesn't. Pure — the store calls it at load; the tests drive each
    /// quantity independently.
    func regression(of baseline: Baseline) -> String? {
        if baseline.lastSignedEpoch < lastSignedEpoch {
            return "last-signed epoch went backwards (\(baseline.lastSignedEpoch) < "
                + "the recorded high-water \(lastSignedEpoch))"
        }
        let digests = Set(baseline.signedRequestDigests.keys)
        if !signedRequestDigestKeys.isSubset(of: digests) {
            return "the replay ledger lost "
                + "\(signedRequestDigestKeys.subtracting(digests).count) recorded "
                + "entr(ies) — a rolled-back ledger re-arms replay"
        }
        let uuids = Set((baseline.tombstones ?? []).map(\.uuid))
        if !tombstoneUUIDs.isSubset(of: uuids) {
            return "the tombstone set lost "
                + "\(tombstoneUUIDs.subtracting(uuids).count) retired identit(ies) — "
                + "a shrunken tombstone set re-arms identity reuse"
        }
        return nil
    }

    /// This anchor advanced by `baseline` (monotonic union/max — the
    /// anchor only ever grows).
    func advanced(by baseline: Baseline) -> BaselineAnchor {
        BaselineAnchor(
            lastSignedEpoch: max(lastSignedEpoch, baseline.lastSignedEpoch),
            signedRequestDigestKeys: signedRequestDigestKeys.union(
                baseline.signedRequestDigests.keys),
            tombstoneUUIDs: tombstoneUUIDs.union((baseline.tombstones ?? []).map(\.uuid)))
    }

    static var empty: BaselineAnchor {
        BaselineAnchor(
            lastSignedEpoch: 0, signedRequestDigestKeys: [], tombstoneUUIDs: [])
    }
}

protocol BaselineStore {
    func load() throws -> Baseline?
    func save(_ baseline: Baseline) throws
    /// The decision-16 anchor's monotonic quantities, for seeding a
    /// recovery rebuild when the baseline blob is corrupt or absent —
    /// `nil` when the anchor is absent or undecodable (the guard's
    /// memory, not the record; its loss weakens the guard, never blocks).
    /// Recovery MUST seed from this rather than rebuild bare: `save()`
    /// advances the anchor by union, so a bare rebuild that drops
    /// tombstones or ledger keys the anchor remembers would regress on
    /// every later load, permanently.
    func recoveryAnchor() -> BaselineAnchor?
    /// Whether the restore witness is present. The witness is the one
    /// stored item that is NEVER backed up
    /// (`kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly` — "Aren't
    /// backed up", Apple Platform Security), so a same-device restore
    /// brings the baseline and anchor back WITHOUT it: absence beside
    /// present records is mechanical evidence of a restore (or of
    /// passcode removal, which system-deletes the class — rare, and a
    /// loud moment the fleet root deserves). The engine then refuses to
    /// sign until the operator confirms the fleet's installed epoch —
    /// the decision-16 anchor cannot see a full restore (both its items
    /// move together), and the composer's `installed_epoch` is untrusted
    /// (Principle 17), so in exactly that state the floor needs a value
    /// the composer does not control. `false` on a read error: failing
    /// toward demanding reconciliation is annoying, failing toward
    /// silencing the detector is unsafe.
    func restoreWitnessPresent() -> Bool
}

/// Keychain-backed baseline — deliberately the same service and
/// accessibility class as the SE root blob, so baseline and root share one
/// lifecycle: both survive an app reinstall, both die with the personal
/// team. Baseline loss without root loss stays the rare, loud event the
/// ceremony design treats it as.
///
/// The store also owns the decision-16 monotonic guard: `load()` checks
/// the decoded baseline against the high-water anchor (a second item,
/// account `ceremony-baseline-anchor`) and throws
/// [`BaselineStoreError.regressed`] on any backwards movement — an
/// IDENTITY EVENT surfaced loudly, never mapped to the loss path (a
/// present-but-regressed baseline is not absence). `save()` writes the
/// baseline first, then advances the anchor; an anchor-write failure after
/// a successful baseline write throws (the engine drops its artifacts, and
/// the retry is refused as already-signed — recovery is a fresh ceremony
/// id at the NEXT epoch; annoying, never unsafe). The reverse order would
/// false-positive a regression whenever the baseline write failed.
final class KeychainBaselineStore: BaselineStore {
    private static let service = "systems.proxenos.ProxenosRoot"
    private static let account = "ceremony-baseline"
    private static let anchorAccount = "ceremony-baseline-anchor"
    /// The restore witness (session H): constant bytes under
    /// `WhenPasscodeSetThisDeviceOnly`, the one accessibility class that
    /// is never included in ANY backup — unlike the baseline/anchor/root
    /// items, which ride encrypted and iCloud backups UID-wrapped and DO
    /// restore to the same device. Re-armed by every `save()`; its
    /// absence beside present records is how the engine detects a
    /// restore. Keychain survival across app reinstall (undocumented but
    /// stable) means a reinstall does NOT false-positive; if that ever
    /// changes, everything dies together and lands on the total-loss
    /// path — consistent, never a false alarm.
    private static let witnessAccount = "ceremony-restore-witness"
    private static let witnessValue = Data("witness-v1".utf8)

    func load() throws -> Baseline? {
        guard let data = try Self.loadItem(account: Self.account) else { return nil }
        return try Self.decodeGuarded(
            baselineData: data,
            anchorData: try Self.loadItem(account: Self.anchorAccount))
    }

    /// The load path's decode + decision-16 guard, factored pure so the
    /// tests drive it with raw blobs: a present-but-undecodable baseline
    /// is CORRUPTION (routed to the loss path with the corruption named);
    /// a decodable baseline that regresses against the anchor is an
    /// IDENTITY EVENT (`regressed` — surfaced loudly, never mapped to
    /// loss); an undecodable ANCHOR never blocks the baseline (the anchor
    /// is the guard's memory, not the record — losing it weakens the
    /// guard toward the pre-gortyn posture rather than bricking the
    /// signer).
    static func decodeGuarded(baselineData: Data, anchorData: Data?) throws -> Baseline {
        let baseline: Baseline
        do {
            baseline = try JSONDecoder().decode(Baseline.self, from: baselineData)
        } catch {
            throw BaselineStoreError.corrupt
        }
        if let anchorData,
            let anchor = try? JSONDecoder().decode(BaselineAnchor.self, from: anchorData),
            let reason = anchor.regression(of: baseline)
        {
            throw BaselineStoreError.regressed(reason)
        }
        return baseline
    }

    func save(_ baseline: Baseline) throws {
        try Self.saveItem(
            account: Self.account, data: try JSONEncoder().encode(baseline))
        let anchor = recoveryAnchor() ?? .empty
        try Self.saveItem(
            account: Self.anchorAccount,
            data: try JSONEncoder().encode(anchor.advanced(by: baseline)))
        // Arm the witness LAST: a failure here throws after the records
        // moved, which drops the artifacts and refuses the retry as
        // already-signed — the anchor-write posture (annoying, never
        // unsafe). A device without a passcode cannot hold this class,
        // but cannot evaluate `.userPresence` for the SE root either, so
        // the failure is not a new constraint — just a loud one.
        try Self.saveItem(
            account: Self.witnessAccount, data: Self.witnessValue,
            accessibility: kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly)
    }

    func recoveryAnchor() -> BaselineAnchor? {
        (try? Self.loadItem(account: Self.anchorAccount))
            .flatMap { $0 }
            .flatMap { try? JSONDecoder().decode(BaselineAnchor.self, from: $0) }
    }

    func restoreWitnessPresent() -> Bool {
        ((try? Self.loadItem(account: Self.witnessAccount)) ?? nil) != nil
    }

    private static func loadItem(account: String) throws -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let data = item as? Data else { throw BaselineStoreError.corrupt }
            return data
        case errSecItemNotFound:
            return nil
        default:
            throw BaselineStoreError.keychain(status)
        }
    }

    private static func saveItem(
        account: String, data: Data,
        accessibility: CFString = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    ) throws {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        let update: [String: Any] = [kSecValueData as String: data]
        let status = SecItemUpdate(query as CFDictionary, update as CFDictionary)
        switch status {
        case errSecSuccess:
            return
        case errSecItemNotFound:
            var add = query
            add[kSecAttrAccessible as String] = accessibility
            add[kSecValueData as String] = data
            let addStatus = SecItemAdd(add as CFDictionary, nil)
            guard addStatus == errSecSuccess else {
                throw BaselineStoreError.keychain(addStatus)
            }
        default:
            throw BaselineStoreError.keychain(status)
        }
    }
}

enum BaselineStoreError: Error, LocalizedError, Equatable {
    case corrupt
    case regressed(String)
    case keychain(OSStatus)

    var errorDescription: String? {
        switch self {
        case .corrupt:
            return "The stored ceremony baseline exists but cannot be read — treat this "
                + "as baseline loss and confirm the last-signed epoch manually."
        case .regressed(let reason):
            return "The stored ceremony baseline went BACKWARDS: \(reason). This is an "
                + "identity event — a partial restore or a tampered record, never "
                + "normal operation. Signing is refused until the record is resolved; "
                + "restoring the matching backup pair or an explicit identity reset "
                + "are the only ways forward."
        case .keychain(let status):
            return "Keychain operation failed (OSStatus \(status))"
        }
    }
}
