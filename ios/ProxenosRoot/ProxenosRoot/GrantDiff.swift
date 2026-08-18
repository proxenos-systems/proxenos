// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The grant-plane diff the operator approves (gortyn/1.1 Chunk E, ADR
/// 0029): the requested standing set vs the phone's OWN baseline — never
/// composer display text. Pure and UI-independent, the `MembershipDiff`
/// mould; keyed by `grant_id`.
///
/// A DIFF, never an inventory: revocation is by omission, so the rows that
/// matter most are the ones the request does NOT carry — the REVOKED
/// section leads with the full former card per row (the triple-loudness
/// duty's model half; the section ordering and the approve-button counts
/// are the view's). The one inventory-shaped state is anchor-seeded
/// recovery (`inventoryRebuilt`): the baseline's records were honestly
/// lost, every requested row reads as ADDED, and the view keeps the
/// "removals cannot be shown" banner up for exactly that reason.
struct GrantDiff: Equatable {
    /// One field-level `old → new` sub-row of a CHANGED card. Values are
    /// rendered verbatim from the semantic fields (lists joined with
    /// ", "; booleans as "true"/"false"; an absent budget as
    /// "unbounded") — comparison strings, byte-faithful to what the
    /// crate signs.
    struct FieldChange: Equatable {
        let field: String
        let old: String
        let new: String
    }

    /// One grant the request adds. `previouslyRevokedAtSeq` names the set
    /// seq that revoked this id when the baseline remembers one — a
    /// re-appearing id (a budget re-arm) must render as a SEEN decision,
    /// never a plain addition.
    struct AddedRow: Equatable, Identifiable {
        let record: GrantBaselineRecord
        let previouslyRevokedAtSeq: UInt64?
        var id: String { record.grantID }
    }

    /// One grant present in both sets with any field moved — the card
    /// renders field-level `old → new` sub-rows, so a hostile composer's
    /// widened re-issue under a kept id is still visible field by field.
    struct ChangedRow: Equatable, Identifiable {
        let old: GrantBaselineRecord
        let new: GrantBaselineRecord
        let fieldChanges: [FieldChange]
        var id: String { new.grantID }
    }

    /// The `replace` op's computed change. `nil` on the whole diff = op
    /// `none` (the plane untouched by this ceremony — one line, no
    /// sections).
    struct SetChange: Equatable {
        /// The phone-baseline seq pair the set-level row renders
        /// (`Grant set: seq 7 → 8`) — both from THIS side, never the
        /// composer's.
        let oldSeq: UInt64
        let newSeq: UInt64
        /// The requested declared cadence (the cadence row's value; `nil`
        /// renders as "No declared refresh cadence").
        let refreshIntervalSecs: UInt64?
        /// REVOKED — first, always expanded, full former card per row.
        let revoked: [GrantBaselineRecord]
        let added: [AddedRow]
        let changed: [ChangedRow]
        /// Collapsed to a count by the view.
        let unchanged: [GrantBaselineRecord]
        /// `records: []` against a non-empty baseline — the state whose
        /// approval needs the explicit revoke-everything acknowledgment
        /// (engine-enforced; the view surfaces the toggle on this flag).
        let revokesEverything: Bool
        /// Subject identifiers the phone has never pinned — the `NEW user
        /// identifier` badge's membership set (pinned in `knownUserIDs`
        /// only after approval).
        let newUserIdentifiers: Set<String>
    }

    let change: SetChange?
    /// The baseline's grant inventory was rebuilt from the anchor after
    /// blob loss: seq continuity survived, removals cannot be shown.
    let inventoryRebuilt: Bool

    static func compute(
        baseline: GrantPlaneBaseline?,
        knownUserIDs: [String: String]?,
        grants: CeremonyRequest.Grants
    ) -> GrantDiff {
        let inventoryRebuilt = baseline?.rebuiltFromAnchorAtSeq != nil
        guard case .replace(let replace) = grants else {
            return GrantDiff(change: nil, inventoryRebuilt: inventoryRebuilt)
        }

        let requested = replace.records.map(GrantBaselineRecord.init)
        let priorRecords = baseline?.records ?? []
        let priorByID = Dictionary(
            priorRecords.map { ($0.grantID, $0) },
            uniquingKeysWith: { _, last in last })
        let requestedIDs = Set(requested.map(\.grantID))
        let known = knownUserIDs ?? [:]
        let revokedAt = baseline?.revokedIDs ?? [:]

        var added: [AddedRow] = []
        var changed: [ChangedRow] = []
        var unchanged: [GrantBaselineRecord] = []
        for record in requested {
            guard let prior = priorByID[record.grantID] else {
                added.append(
                    AddedRow(
                        record: record,
                        previouslyRevokedAtSeq: revokedAt[record.grantID]))
                continue
            }
            if prior == record {
                unchanged.append(record)
            } else {
                changed.append(
                    ChangedRow(
                        old: prior, new: record,
                        fieldChanges: fieldChanges(old: prior, new: record)))
            }
        }
        let revoked = priorRecords.filter { !requestedIDs.contains($0.grantID) }

        return GrantDiff(
            change: SetChange(
                oldSeq: baseline?.lastSignedSeq ?? 0,
                newSeq: (baseline?.lastSignedSeq ?? 0) + 1,
                refreshIntervalSecs: replace.refreshIntervalSecs,
                revoked: sortedByID(revoked),
                added: added.sorted {
                    byteOrdered($0.record.grantID, $1.record.grantID)
                },
                changed: changed.sorted { byteOrdered($0.id, $1.id) },
                unchanged: sortedByID(unchanged),
                revokesEverything: requested.isEmpty && !priorRecords.isEmpty,
                newUserIdentifiers: Set(
                    requested.map(\.subjectUser).filter { known[$0] == nil })),
            inventoryRebuilt: inventoryRebuilt)
    }

    /// Grant ids sort by UTF-8 BYTES, matching the crate's canonical
    /// order (Swift's `String` `<` is Unicode order and would disagree on
    /// non-ASCII — ids are ASCII by grammar, the discipline is kept
    /// anyway).
    private static func byteOrdered(_ a: String, _ b: String) -> Bool {
        Array(a.utf8).lexicographicallyPrecedes(Array(b.utf8))
    }

    private static func sortedByID(_ records: [GrantBaselineRecord])
        -> [GrantBaselineRecord]
    {
        records.sorted { byteOrdered($0.grantID, $1.grantID) }
    }

    /// The CHANGED card's field-level sub-rows: every record field plus
    /// every binding dimension, compared semantically. A class move
    /// collapses the binding comparison to one `binding` row (the two
    /// bindings have no common dimensions to pair).
    private static func fieldChanges(
        old: GrantBaselineRecord, new: GrantBaselineRecord
    ) -> [FieldChange] {
        var changes: [FieldChange] = []
        func compare(_ field: String, _ oldValue: String, _ newValue: String) {
            if oldValue != newValue {
                changes.append(FieldChange(field: field, old: oldValue, new: newValue))
            }
        }
        compare("subject_user", old.subjectUser, new.subjectUser)
        compare("seat", old.seatDeviceUUID, new.seatDeviceUUID)
        compare("class", old.grantClass, new.grantClass)
        compare("not_before", String(old.notBeforeUnix), String(new.notBeforeUnix))
        compare("expires_at", String(old.expiresAtUnix), String(new.expiresAtUnix))
        compare("use_count", describe(old.useCount), describe(new.useCount))
        compare(
            "human_in_loop", String(old.humanInLoop), String(new.humanInLoop))
        switch (old.binding, new.binding) {
        case (
            .sshAdmission(let oldDialers, let oldServices),
            .sshAdmission(let newDialers, let newServices)
        ):
            compare("dialer_device_uuids", describe(oldDialers), describe(newDialers))
            compare("target_services", describe(oldServices), describe(newServices))
        case (.sshSigning, .sshSigning):
            let pairs = zip(
                sshSigningDimensions(old.binding), sshSigningDimensions(new.binding))
            for (oldDim, newDim) in pairs {
                compare(oldDim.0, oldDim.1, newDim.1)
            }
        case (
            .inferenceEgress(let oldScopes, let oldAny, let oldClasses),
            .inferenceEgress(let newScopes, let newAny, let newClasses)
        ):
            compare(
                "provider_scopes",
                describe(scopes: oldScopes), describe(scopes: newScopes))
            compare("any_request_class", String(oldAny), String(newAny))
            compare("request_classes", describe(oldClasses), describe(newClasses))
        default:
            compare("binding", describe(binding: old.binding), describe(binding: new.binding))
        }
        return changes
    }

    private static func sshSigningDimensions(_ binding: GrantBaselineRecord.Binding)
        -> [(String, String)]
    {
        guard
            case .sshSigning(
                let allowSelfRequester, let requesterDeviceUUIDs, let keyFingerprints,
                let kinds, let anyUser, let users, let anyDestination,
                let destHostkeyFingerprints, let allowUnboundDestination,
                let sshsigNamespaces) = binding
        else { return [] }
        return [
            ("allow_self_requester", String(allowSelfRequester)),
            ("requester_device_uuids", describe(requesterDeviceUUIDs)),
            ("key_fingerprints", describe(keyFingerprints)),
            ("kinds", describe(kinds)),
            ("any_user", String(anyUser)),
            ("users", describe(users)),
            ("any_destination", String(anyDestination)),
            ("dest_hostkey_fingerprints", describe(destHostkeyFingerprints)),
            ("allow_unbound_destination", String(allowUnboundDestination)),
            ("sshsig_namespaces", describe(sshsigNamespaces)),
        ]
    }

    private static func describe(_ list: [String]) -> String {
        list.joined(separator: ", ")
    }

    private static func describe(_ useCount: UInt32?) -> String {
        useCount.map(String.init) ?? "unbounded"
    }

    private static func describe(scopes: [GrantBaselineRecord.ProviderScope]) -> String {
        scopes.map { scope in
            "\(scope.provider) host="
                + (scope.anyEndpointHost ? "ANY" : scope.endpointHost)
                + " models="
                + (scope.anyModel ? "ANY" : "[\(describe(scope.models))]")
        }.joined(separator: "; ")
    }

    private static func describe(binding: GrantBaselineRecord.Binding) -> String {
        switch binding {
        case .sshAdmission(let dialers, let services):
            return "ssh-admission dialers=[\(describe(dialers))] "
                + "services=[\(describe(services))]"
        case .sshSigning:
            return "ssh-signing "
                + sshSigningDimensions(binding)
                .map { "\($0.0)=\($0.1)" }.joined(separator: " ")
        case .inferenceEgress(let scopes, let anyClass, let classes):
            return "inference-egress scopes=[\(describe(scopes: scopes))] "
                + "any_request_class=\(anyClass) classes=[\(describe(classes))]"
        }
    }
}
