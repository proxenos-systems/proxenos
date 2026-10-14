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
    /// rendered from the semantic fields (booleans as "true"/"false";
    /// an absent budget as "unbounded"). Free-form members carrying
    /// separators are quoted, and non-ASCII scalars are escaped, so two
    /// different signed values cannot collapse to the same comparison text.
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

    /// A REISSUE (gortyn/phase-6 decision 11): a record this ceremony
    /// revokes and one it adds whose signed payloads differ in nothing but
    /// id, window and budget, shown as ONE card — the new record's card plus
    /// `grant_id` and whichever of `not_before`, `expires_at` and `use_count`
    /// moved, as `old → new` sub-rows. Paired on this phone from the
    /// records' own canonical bytes (`reissueKey`), never from the
    /// composer's mapping, and only where the match is one-to-one.
    struct ReissuedRow: Equatable, Identifiable {
        let old: GrantBaselineRecord
        let new: GrantBaselineRecord
        /// The added id's own revocation history, kept on the paired card.
        let previouslyRevokedAtSeq: UInt64?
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
        /// REVOKED — first, always expanded, full former card per row. A
        /// revoked record that pairs into `reissued` is not listed here.
        let revoked: [GrantBaselineRecord]
        /// REISSUED — between REVOKED and the additions; each row is one
        /// revoked and one added record.
        let reissued: [ReissuedRow]
        /// ADDED, less the records that pair into `reissued`.
        let added: [AddedRow]
        let changed: [ChangedRow]
        /// Collapsed to a count by the view.
        let unchanged: [GrantBaselineRecord]
        /// `records: []` against a non-empty OR honestly-lost rebuilt
        /// inventory — the state whose approval needs the explicit
        /// revoke-everything acknowledgment (engine-enforced; the view
        /// surfaces the toggle on this flag).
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
            // Synthesized String equality folds Unicode canonical
            // equivalents; the signer and enforcer distinguish their bytes.
            // The field rows preserve those bytes and every list boundary.
            let changes = fieldChanges(old: prior, new: record)
            if changes.isEmpty {
                unchanged.append(record)
            } else {
                changed.append(
                    ChangedRow(
                        old: prior, new: record,
                        fieldChanges: changes))
            }
        }
        let pairing = pairReissues(
            revoked: priorRecords.filter { !requestedIDs.contains($0.grantID) },
            added: added)

        return GrantDiff(
            change: SetChange(
                oldSeq: baseline?.lastSignedSeq ?? 0,
                newSeq: (baseline?.lastSignedSeq ?? 0) + 1,
                refreshIntervalSecs: replace.refreshIntervalSecs,
                revoked: sortedByID(pairing.revoked),
                reissued: pairing.reissued.sorted { byteOrdered($0.id, $1.id) },
                added: pairing.added.sorted {
                    byteOrdered($0.record.grantID, $1.record.grantID)
                },
                changed: changed.sorted { byteOrdered($0.id, $1.id) },
                unchanged: sortedByID(unchanged),
                revokesEverything: requested.isEmpty
                    && (!priorRecords.isEmpty || inventoryRebuilt),
                newUserIdentifiers: Set(
                    requested.map(\.subjectUser).filter { known[$0] == nil })),
            inventoryRebuilt: inventoryRebuilt)
    }

    /// Decision 11 with Q09: pair the existing REVOKED and ADDED partitions
    /// (a carried id stays CHANGED or unchanged) where a revoked record and
    /// an added one have the same `reissueKey` and NO other record in either
    /// partition shares it. Every record of an ambiguous group stays
    /// unpaired, so a pairing never makes a change read as no change; a
    /// record whose key cannot be derived never pairs.
    private static func pairReissues(
        revoked: [GrantBaselineRecord], added: [AddedRow]
    ) -> (revoked: [GrantBaselineRecord], reissued: [ReissuedRow], added: [AddedRow]) {
        var revokedByKey: [Data: [Int]] = [:]
        for (index, record) in revoked.enumerated() {
            if let key = reissueKey(record) { revokedByKey[key, default: []].append(index) }
        }
        var addedByKey: [Data: [Int]] = [:]
        for (index, row) in added.enumerated() {
            if let key = reissueKey(row.record) { addedByKey[key, default: []].append(index) }
        }
        var pairedRevoked = Set<Int>()
        var pairedAdded = Set<Int>()
        var reissued: [ReissuedRow] = []
        for (key, revokedIndices) in revokedByKey {
            guard revokedIndices.count == 1, let addedIndices = addedByKey[key],
                addedIndices.count == 1
            else { continue }
            let old = revoked[revokedIndices[0]]
            let new = added[addedIndices[0]]
            reissued.append(
                ReissuedRow(
                    old: old, new: new.record,
                    previouslyRevokedAtSeq: new.previouslyRevokedAtSeq,
                    fieldChanges: [
                        FieldChange(field: "grant_id", old: old.grantID, new: new.record.grantID)
                    ] + fieldChanges(old: old, new: new.record)))
            pairedRevoked.insert(revokedIndices[0])
            pairedAdded.insert(addedIndices[0])
        }
        return (
            revoked.enumerated().filter { !pairedRevoked.contains($0.offset) }.map(\.element),
            reissued,
            added.enumerated().filter { !pairedAdded.contains($0.offset) }.map(\.element)
        )
    }

    /// The pairing key: the record's canonical signing bytes from the very
    /// builders the signer calls (`MeshCertFFI.grantRecordSigningBytes*`;
    /// the class's domain label, then every `GrantRecordPayload` field)
    /// with EXACTLY the fields a reissue may change — `grant_id`,
    /// `not_before_unix`, `expires_at_unix`, `use_count` — replaced by fixed
    /// placeholders the builders accept (`use_count` absent on both sides).
    /// Format, class, seat, subject, binding and `human_in_loop` are all in
    /// the bytes, rendered or not. `nil` — never pairs — for a class string
    /// this build does not know or that disagrees with the binding, and for
    /// any builder refusal; there is no fallback to comparing fields.
    static func reissueKey(_ record: GrantBaselineRecord) -> Data? {
        let header = MeshCertFFI.FFIGrantRecordHeader(
            grantID: "reissue-key", subjectUser: record.subjectUser,
            seatDeviceUUID: record.seatDeviceUUID, notBeforeUnix: 1, expiresAtUnix: 2,
            useCount: nil, humanInLoop: record.humanInLoop)
        switch (CeremonyRequest.GrantClass(rawValue: record.grantClass), record.binding) {
        case (.sshAdmission, .sshAdmission(let dialers, let services)):
            return try? MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: header, dialerDeviceUUIDs: dialers, targetServices: services)
        case (
            .sshSigning,
            .sshSigning(
                let allowSelfRequester, let requesterDeviceUUIDs, let keyFingerprints,
                let kinds, let anyUser, let users, let anyDestination,
                let destHostkeyFingerprints, let allowUnboundDestination,
                let sshsigNamespaces)
        ):
            return try? MeshCertFFI.grantRecordSigningBytesSSHSigning(
                header: header, allowSelfRequester: allowSelfRequester,
                requesterDeviceUUIDs: requesterDeviceUUIDs, keyFingerprints: keyFingerprints,
                kinds: kinds, anyUser: anyUser, users: users, anyDestination: anyDestination,
                destHostkeyFingerprints: destHostkeyFingerprints,
                allowUnboundDestination: allowUnboundDestination,
                sshsigNamespaces: sshsigNamespaces)
        case (.inferenceEgress, .inferenceEgress(let scopes, let anyRequestClass, let classes)):
            return try? MeshCertFFI.grantRecordSigningBytesInferenceEgress(
                header: header,
                providerScopes: scopes.map {
                    MeshCertFFI.FFIProviderScope(
                        provider: $0.provider, anyEndpointHost: $0.anyEndpointHost,
                        endpointHost: $0.endpointHost, anyModel: $0.anyModel,
                        models: $0.models)
                },
                anyRequestClass: anyRequestClass, requestClasses: classes)
        default:
            return nil
        }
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
            if !oldValue.utf8.elementsEqual(newValue.utf8) {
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
        list.map(describeMember).joined(separator: ", ")
    }

    /// A reversible spelling inside a list or scope. Keep ordinary ASCII
    /// identifiers readable; quote syntax-bearing values and escape every
    /// non-ASCII scalar (including canonically equivalent spellings). The
    /// full new card still shows the verbatim value and its scalar warning.
    private static func describeMember(_ value: String) -> String {
        let syntax = "\\\",;=[]"
        guard !value.isEmpty,
            value.unicodeScalars.allSatisfy({
                (0x21...0x7E).contains($0.value) && !syntax.unicodeScalars.contains($0)
            })
        else {
            var escaped = "\""
            for scalar in value.unicodeScalars {
                switch scalar.value {
                case 0x22: escaped += "\\\""
                case 0x5C: escaped += "\\\\"
                case 0x20...0x7E: escaped.unicodeScalars.append(scalar)
                default: escaped += "\\u{\(String(scalar.value, radix: 16, uppercase: true))}"
                }
            }
            return escaped + "\""
        }
        return value
    }

    private static func describe(_ useCount: UInt32?) -> String {
        useCount.map(String.init) ?? "unbounded"
    }

    private static func describe(scopes: [GrantBaselineRecord.ProviderScope]) -> String {
        scopes.map { scope in
            "\(describeMember(scope.provider)) any_endpoint_host=\(scope.anyEndpointHost)"
                + " endpoint_host=\(describeMember(scope.endpointHost))"
                + " any_model=\(scope.anyModel) models=[\(describe(scope.models))]"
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

// MARK: - The approval surface's canonical row strings (M5d)

/// Approver-side naming context for grant rows: the petname map from the
/// phone's OWN baseline. Naming comes from THIS side, structurally — no
/// composer label field exists anywhere in the format.
struct GrantNaming {
    let petnames: [String: String]

    /// The seat line: petname (when the operator has one) + uuid fragment
    /// + the 4-word confirmation words — the baseline-held identity, all
    /// three read from this side.
    func seatLine(_ uuid: String) -> String {
        let fragment = "…\(uuid.suffix(12))"
        let words = DeviceIdentity.confirmationWords(uuid).map { " · \($0)" } ?? ""
        if let petname = petnames[uuid] {
            return "\(petname) · \(fragment)\(words)"
        }
        return "\(fragment)\(words)"
    }
}

/// The canonical rows of ONE grant card — the exact strings the approver
/// reads, produced from the semantic record (never composer display
/// text). The view styles by `emphasis`; the render fixture (M6) pins the
/// strings.
struct GrantCard: Equatable {
    /// The human approvals proxd serves today, in the order the allowance
    /// row names them: ONE list, so the row never names a factor proxd cannot
    /// use. A factor kind appended to `proxenos_grants::approval::FACTOR_KINDS`
    /// is reviewed against this list (the `FACTOR-COPY-REVIEWED` markers on
    /// the row), and its name joins it in the milestone that makes proxd serve
    /// it: "a YubiKey PIN+touch" at gortyn/7.2a and 7.2b (the operator's
    /// ruling, 2026-10-13).
    static let approvalFactors = ["Touch ID"]

    /// "A", "A or B", "A, B, or C" — the serial comma from three on.
    static func factorList(_ names: [String]) -> String {
        switch names.count {
        case 0: return ""
        case 1: return names[0]
        case 2: return "\(names[0]) or \(names[1])"
        default:
            return names.dropLast().joined(separator: ", ") + ", or " + names[names.count - 1]
        }
    }

    struct Row: Equatable {
        enum Emphasis: Equatable {
            case plain
            /// Verbatim free-form value — monospace, no normalization.
            case monospace
            /// A verbatim free-form value CARRYING non-ASCII scalars: the
            /// view renders it monospace with every non-ASCII scalar in
            /// the alarm color, and the exact-scalars WARNING row follows
            /// directly beneath it.
            case monospaceNonASCII
            case badge
            /// An affirmative wildcard bit — the amber `ANY …` badge
            /// (never rendered as an empty list).
            case anyBadge
            /// THE dynamic-pointer row — visually distinct by contract:
            /// coverage rides the seat's live model-class table, so this
            /// must never read like a plain model list.
            case dynamicPointer
            case warning
            /// An OpenSSH fingerprint (a key, or a destination's host key),
            /// the field a human compares character by character. The view
            /// lays `GrantCard.fingerprintChunks(value)` out as separate
            /// unbreakable segments, so a line breaks only BETWEEN chunks
            /// and nothing is drawn that the value does not hold (iOS once
            /// hyphenated inside one, future/0131).
            case fingerprint
        }
        let label: String
        let value: String
        let emphasis: Emphasis
    }

    let rows: [Row]

    /// The LONG-LIVED badge threshold for one class: MORE THAN HALF the
    /// class's validity ceiling (the repo's half-of-bound convention —
    /// the staleness advisory's shape, applied to authorization
    /// duration). Class-aware, so a modest window stays quiet while the
    /// upper half of a class's allowed range — ceiling-maxed grants
    /// included — reads as the standing authorization it is. `nil` for a
    /// class this build cannot judge (a restored-forward baseline's
    /// unknown class string): no badge, the card's raw class string
    /// still renders.
    static func longLivedThresholdSeconds(grantClass: String) -> UInt64? {
        CeremonyRequest.GrantClass(rawValue: grantClass)
            .map { $0.maxValiditySeconds / 2 }
    }

    init(
        record: GrantBaselineRecord,
        naming: GrantNaming,
        isNewUser: Bool,
        previouslyRevokedAtSeq: UInt64?
    ) {
        var rows: [Row] = []
        rows.append(Row(label: "grant", value: record.grantID, emphasis: .monospace))
        rows.append(Row(label: "class", value: record.grantClass, emphasis: .badge))
        rows.append(
            Row(
                label: "seat", value: naming.seatLine(record.seatDeviceUUID),
                emphasis: .monospace))
        rows.append(
            Row(
                label: "subject",
                value: "user \(record.subjectUser) — any principal, including agents",
                emphasis: .plain))
        if isNewUser {
            rows.append(
                Row(
                    label: "subject",
                    value: "NEW user identifier — first appearance on this phone",
                    emphasis: .warning))
        }
        rows.append(
            Row(
                label: "window",
                value: Self.windowText(
                    notBefore: record.notBeforeUnix, expiresAt: record.expiresAtUnix),
                emphasis: .plain))
        if let threshold = Self.longLivedThresholdSeconds(grantClass: record.grantClass),
            record.expiresAtUnix - record.notBeforeUnix > threshold
        {
            rows.append(
                Row(
                    label: "window",
                    value: "LONG-LIVED — over half the \(record.grantClass) ceiling "
                        + "(\(Self.durationText(threshold * 2)))",
                    emphasis: .warning))
        }
        // An ALLOWANCE is an ssh-signing record marked human-in-loop: the one
        // class a human approval can satisfy (gortyn/phase-6 decision 7).
        // Admission and egress keep `prompt_unavailable`, so a marked record
        // of either class keeps the deny copy below, which stays true for it.
        let isAllowance: Bool = {
            guard record.humanInLoop, case .sshSigning = record.binding else { return false }
            return true
        }()
        rows.append(
            Row(
                label: "budget",
                value: record.useCount.map {
                    "\($0) uses — spent per ATTEMPT, not per request"
                }
                    ?? (isAllowance
                        ? "Unbounded — asks are not capped; unanswered asks slow down"
                        : "Unbounded"),
                emphasis: .plain))
        if isAllowance {
            // The operator's words (2026-10-05: W1, X1, X4; 2026-10-13 for
            // gortyn/7.1: the factors are their own sentence, from
            // `approvalFactors`); every claim is one the verifier enforces
            // (decision 8). A finite allowance's asks each spend a use; an
            // unlimited one's spend nothing, so its copy drops that clause
            // (X1). "Approval works with …" names only what proxd serves: a
            // kind appended to `proxenos_grants::approval::FACTOR_KINDS` fails
            // the Rust tripwire until this copy is reviewed for it and marked
            // here. `yubikey_piv` was reviewed 2026-10-13: it joins
            // `approvalFactors` at 7.2a / 7.2b, when proxd first serves it.
            // FACTOR-COPY-REVIEWED: macos_secure_enclave
            // FACTOR-COPY-REVIEWED: yubikey_piv
            let spend = record.useCount == nil ? "" : "; each ask spends a use, answered or not"
            let factors = Self.factorList(Self.approvalFactors)
            rows.append(
                Row(
                    label: "human in loop",
                    value: "An allowance: each use needs a user-verified human approval "
                        + "at this seat, asked only for sandboxes the owner allowed to "
                        + "ask\(spend). Approval works with \(factors). Unanswered or "
                        + "declined → refused. Other seats' requests → refused. At audit "
                        + "posture: proceeds without asking, logged.",
                    emphasis: .warning))
        } else if record.humanInLoop {
            rows.append(
                Row(
                    label: "human in loop",
                    value: "Requires a live human decision per use — no channel exists "
                        + "yet, so this grant DENIES until one does",
                    emphasis: .warning))
        } else {
            rows.append(
                Row(
                    label: "human in loop",
                    value: "No per-use human decision required",
                    emphasis: .plain))
        }
        if let seq = previouslyRevokedAtSeq {
            rows.append(
                Row(
                    label: "history",
                    value: "Previously revoked at set sequence \(seq) — re-approving "
                        + "re-arms it",
                    emphasis: .warning))
        }
        rows.append(contentsOf: Self.bindingRows(record.binding, naming: naming))
        self.rows = rows
    }

    // MARK: Binding rows — every dimension renders; `any_*` is a badge,
    // never an empty list.

    private static func bindingRows(
        _ binding: GrantBaselineRecord.Binding, naming: GrantNaming
    ) -> [Row] {
        var rows: [Row] = []
        switch binding {
        case .sshAdmission(let dialerDeviceUUIDs, let targetServices):
            for dialer in dialerDeviceUUIDs {
                rows.append(
                    Row(label: "dialer", value: naming.seatLine(dialer),
                        emphasis: .monospace))
            }
            rows.append(
                contentsOf: verbatimListRows(label: "target service", targetServices))
        case .sshSigning(
            let allowSelfRequester, let requesterDeviceUUIDs, let keyFingerprints,
            let kinds, let anyUser, let users, let anyDestination,
            let destHostkeyFingerprints, let allowUnboundDestination,
            let sshsigNamespaces):
            if allowSelfRequester {
                rows.append(
                    Row(label: "requester", value: "the seat itself (self-requester)",
                        emphasis: .plain))
            }
            for requester in requesterDeviceUUIDs {
                rows.append(
                    Row(label: "requester", value: naming.seatLine(requester),
                        emphasis: .monospace))
            }
            for fingerprint in keyFingerprints {
                rows.append(Row(label: "key", value: fingerprint, emphasis: .fingerprint))
            }
            rows.append(contentsOf: verbatimListRows(label: "kind", kinds))
            if anyUser {
                rows.append(Row(label: "users", value: "ANY user", emphasis: .anyBadge))
            } else {
                rows.append(contentsOf: verbatimListRows(label: "user", users))
            }
            if anyDestination {
                rows.append(
                    Row(label: "destination", value: "ANY destination",
                        emphasis: .anyBadge))
            }
            for fingerprint in destHostkeyFingerprints {
                rows.append(
                    Row(label: "destination", value: fingerprint, emphasis: .fingerprint))
            }
            if allowUnboundDestination {
                rows.append(
                    Row(
                        label: "destination",
                        value: "UNBOUND destination allowed — no host-key binding",
                        emphasis: .anyBadge))
            }
            rows.append(
                contentsOf: verbatimListRows(label: "sshsig namespace", sshsigNamespaces))
        case .inferenceEgress(let providerScopes, let anyRequestClass, let requestClasses):
            let providers = providerScopes.map(\.provider)
            let endpointHosts = providerScopes.filter { !$0.anyEndpointHost }
                .map(\.endpointHost)
            for scope in providerScopes {
                rows.append(
                    contentsOf: verbatimValueRows(
                        label: "provider", value: scope.provider, peers: providers))
                if scope.anyEndpointHost {
                    rows.append(
                        Row(label: "endpoint host", value: "ANY endpoint host",
                            emphasis: .anyBadge))
                } else {
                    rows.append(
                        contentsOf: verbatimValueRows(
                            label: "endpoint host", value: scope.endpointHost,
                            peers: endpointHosts))
                }
                if scope.anyModel {
                    if anyRequestClass {
                        rows.append(
                            Row(label: "models", value: "ANY model", emphasis: .anyBadge))
                    } else {
                        // THE dynamic-pointer contract: any_model bounded by
                        // the class dimension = coverage rides whatever the
                        // seat's live table labels with these classes — never
                        // a plain model list.
                        let classes = requestClasses.map { "*\($0)*" }
                            .joined(separator: " or ")
                        rows.append(
                            Row(
                                label: "models",
                                value: "▶ MODELS: DYNAMIC — whatever models this seat "
                                    + "now or later labels \(classes)",
                                emphasis: .dynamicPointer))
                    }
                } else {
                    rows.append(contentsOf: verbatimListRows(label: "model", scope.models))
                }
            }
            if anyRequestClass {
                rows.append(
                    Row(label: "request classes", value: "ANY request class",
                        emphasis: .anyBadge))
            } else if !requestClasses.isEmpty {
                rows.append(
                    contentsOf: verbatimListRows(label: "request class", requestClasses))
            }
        }
        return rows
    }

    /// One verbatim row per free-form set member. A member carrying
    /// non-ASCII scalars renders on the flagged emphasis (the view
    /// paints those scalars in the alarm color) with the exact-scalars
    /// WARNING row directly beneath it; same-set confusable pairs get
    /// the `looks like:` flag.
    private static func verbatimListRows(label: String, _ values: [String]) -> [Row] {
        values.flatMap { verbatimValueRows(label: label, value: $0, peers: values) }
    }

    /// The scalar twin of `verbatimListRows`: providers and endpoint hosts
    /// are individual fields rather than list members, but carry exactly the
    /// same non-ASCII and cross-scope confusable duties.
    private static func verbatimValueRows(
        label: String, value: String, peers: [String]
    ) -> [Row] {
        var rows: [Row] = []
        if let twin = escapedTwin(value) {
            rows.append(Row(label: label, value: value, emphasis: .monospaceNonASCII))
            rows.append(
                Row(
                    label: label,
                    value: "contains non-ASCII characters — exact scalars: \(twin)",
                    emphasis: .warning))
        } else {
            rows.append(Row(label: label, value: value, emphasis: .monospace))
        }
        if let lookalike = confusablePeer(of: value, in: peers) {
            rows.append(
                Row(
                    label: label,
                    value: "“\(value)” looks like: “\(lookalike)”",
                    emphasis: .warning))
        }
        return rows
    }

    /// The fully-escaped twin of a free-form value — every scalar outside
    /// printable ASCII as visible `\u{…}` — or `nil` when the value is
    /// pure printable ASCII (no twin needed). The verbatim row stays; the
    /// twin makes the EXACT scalars readable beside it, so a CJK model
    /// name renders as itself AND as its code points.
    static func escapedTwin(_ value: String) -> String? {
        var escaped = ""
        var hasNonASCII = false
        for scalar in value.unicodeScalars {
            if (0x20...0x7E).contains(scalar.value) {
                escaped.unicodeScalars.append(scalar)
            } else {
                hasNonASCII = true
                escaped += "\\u{\(String(scalar.value, radix: 16, uppercase: true))}"
            }
        }
        return hasNonASCII ? escaped : nil
    }

    /// A DIFFERENT member of the same set whose confusability skeleton
    /// matches `value`'s — the `looks like:` flag's target. Best-effort
    /// tripwire (NFKC + casefold + a curated homoglyph map), not a
    /// completeness claim: the frozen scalar rule already refuses the
    /// invisible ranges; this catches the readable lookalikes.
    static func confusablePeer(of value: String, in set: [String]) -> String? {
        let skeleton = confusableSkeleton(value)
        return set.first { $0 != value && confusableSkeleton($0) == skeleton }
    }

    private static let confusableMap: [Character: Character] = [
        // Cyrillic lowercase lookalikes → Latin.
        "а": "a", "е": "e", "о": "o", "р": "p", "с": "c", "х": "x",
        "у": "y", "і": "i", "ѕ": "s", "ј": "j", "ԁ": "d", "ь": "b",
        // Greek lowercase lookalikes → Latin.
        "ο": "o", "α": "a", "ν": "v", "ι": "i", "κ": "k", "τ": "t",
        "ρ": "p", "η": "n",
        // Same-script classics.
        "0": "o", "1": "l",
    ]

    private static func confusableSkeleton(_ value: String) -> String {
        String(
            value.precomposedStringWithCompatibilityMapping.lowercased().map {
                confusableMap[$0] ?? $0
            })
    }

    /// A fingerprint's display segments (gortyn/6.3, P6-12): the algorithm
    /// prefix through the first ":" as its own segment (`SHA256:`), then
    /// fixed chunks of four characters, the last one shorter when the
    /// length runs out. The segments concatenate to exactly `value`: the
    /// view puts space between them, never a character.
    static func fingerprintChunks(_ value: String) -> [String] {
        var segments: [String] = []
        var rest = Substring(value)
        if let colon = rest.firstIndex(of: ":") {
            segments.append(String(rest[...colon]))
            rest = rest[rest.index(after: colon)...]
        }
        while !rest.isEmpty {
            let end = rest.index(rest.startIndex, offsetBy: 4, limitedBy: rest.endIndex)
                ?? rest.endIndex
            segments.append(String(rest[..<end]))
            rest = rest[end...]
        }
        return segments
    }

    /// `2027-01-15 12:00 UTC → 2027-01-15 13:00 UTC (1 hour)` — a fixed
    /// UTC rendering, deliberately formatter-deterministic (the render
    /// fixture pins these strings).
    static func windowText(notBefore: UInt64, expiresAt: UInt64) -> String {
        "\(dateText(notBefore)) → \(dateText(expiresAt)) "
            + "(\(durationText(expiresAt - notBefore)))"
    }

    static func dateText(_ unix: UInt64) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(identifier: "UTC")
        formatter.dateFormat = "yyyy-MM-dd HH:mm 'UTC'"
        return formatter.string(from: Date(timeIntervalSince1970: TimeInterval(unix)))
    }

    /// The two largest units, rounded down — `87 days 22 hours`,
    /// `4 hours 50 min` — prefixed `about` when the rounding dropped a
    /// remainder, so a window of 75 days and 293 s never reads as a
    /// whole-day `75 days` (T3, W9; it used to print `(6480293 s)`). The
    /// window's endpoints beside it are exact to the minute.
    static func durationText(_ seconds: UInt64) -> String {
        let units: [(size: UInt64, one: String, many: String)] = [
            (86_400, "day", "days"), (3_600, "hour", "hours"), (60, "min", "min"),
            (1, "s", "s"),
        ]
        guard let first = units.firstIndex(where: { seconds >= $0.size }) else {
            return "0 s"
        }
        var parts: [String] = []
        var rest = seconds
        for unit in units[first..<min(first + 2, units.count)] {
            let count = rest / unit.size
            rest %= unit.size
            if count > 0 { parts.append("\(count) \(count == 1 ? unit.one : unit.many)") }
        }
        return (rest > 0 ? "about " : "") + parts.joined(separator: " ")
    }
}

extension GrantDiff {
    /// `Grant set: sequence 7 → 8` — both from the phone's baseline.
    static func seqRow(oldSeq: UInt64, newSeq: UInt64) -> String {
        "Grant set: sequence \(oldSeq) → \(newSeq)"
    }

    /// The cadence duty (PRD, the resolved refresh-cadence decision):
    /// "this set declares a refresh cadence of N" — or its explicit
    /// absence, stated, never a silent missing row.
    static func cadenceRow(_ refreshIntervalSecs: UInt64?) -> String {
        guard let secs = refreshIntervalSecs else {
            return "No declared refresh cadence"
        }
        return "This set declares a refresh cadence of "
            + "\(GrantCard.durationText(secs))"
    }

    /// The scope row, stated AFFIRMATIVELY so a future scoped set is a
    /// visible change, never a default nobody reads.
    static let scopeRow = "Complete for: the whole fleet (every seat)"

    /// The op-`none` line.
    static let untouchedRow = "Grant plane: not touched by this ceremony"

    /// The anchor-seeded recovery banner (persistent while
    /// `inventoryRebuilt`).
    static let rebuiltBanner =
        "This phone's grant inventory was rebuilt — removals cannot be shown. "
        + "Every requested grant reads as an addition; compare against the "
        + "fleet's installed set before approving."

    /// The REVOKED section header — first, always expanded. All four
    /// headers share "… by this ceremony (N)" (T3, W4: the operator's
    /// option C), which keeps W6b's ruled REISSUED name verbatim.
    static func revokedHeader(_ count: Int) -> String {
        "Revoked by this ceremony (\(count))"
    }

    /// The REISSUED section header (the operator's words, 2026-10-05: W6b),
    /// between REVOKED and the additions.
    static func reissuedHeader(_ count: Int) -> String {
        "Reissued by this ceremony (\(count))"
    }

    static func addedHeader(_ count: Int) -> String {
        "Added by this ceremony (\(count))"
    }

    static func changedHeader(_ count: Int) -> String {
        "Changed by this ceremony (\(count))"
    }

    /// The approve button's title carries the counts — the second leg of
    /// the revocation triple-loudness (REVOKED-first sections, THIS, and
    /// the revoke-everything acknowledgment). A reissue counts once, as
    /// "N reissued", never as an addition and a revocation (W6b).
    static func approveTitle(epoch: UInt64, diff: GrantDiff?) -> String {
        let base = "Approve & sign epoch \(epoch)"
        guard let change = diff?.change else { return base }
        var counts: [String] = []
        if !change.added.isEmpty { counts.append("\(change.added.count) added") }
        if !change.revoked.isEmpty { counts.append("\(change.revoked.count) REVOKED") }
        if change.revokesEverything && change.revoked.isEmpty {
            counts.append("ALL grants REVOKED (prior count unknown)")
        }
        if !change.reissued.isEmpty { counts.append("\(change.reissued.count) reissued") }
        if !change.changed.isEmpty { counts.append("\(change.changed.count) changed") }
        let summary = counts.isEmpty ? "inventory unchanged" : counts.joined(separator: ", ")
        return "\(base) · grant set sequence \(change.newSeq) — \(summary)"
    }
}
