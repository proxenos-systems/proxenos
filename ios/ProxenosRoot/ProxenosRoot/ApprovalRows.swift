// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The approval screen's rows: the diff a person approves from (refusals,
/// membership, relays, the grant plane) and the sign button. ContentView
/// shows them in its Ceremony section, below the baseline status. They are
/// a view of their own, taking the screen's model, so a test can render
/// them with a fixture request.
struct ApprovalRows: View {
    @Bindable var model: CeremonyModel

    /// The typesetting language of every row: "zxx", "no linguistic
    /// content". When a line wraps, the text system hyphenates by the
    /// language's rules, and the hyphen it adds looks like part of the
    /// value: an address, a name, a confirmation word. No row a person
    /// approves from may show a glyph that is not in its value, so the rows
    /// are set in a language with no hyphenation rules, and a long word
    /// breaks between characters, with nothing added. This rests on the
    /// OS having no hyphenation rules for "zxx" ("und" is not enough: it
    /// still hyphenates); ApprovalScreenGlyphs counts the glyphs and fails
    /// if one is ever added.
    static let typesettingLanguageIdentifier = "zxx"

    var body: some View {
        Group {
            diffRows
            iconGuideLink
            signButton
        }
        .typesettingLanguage(Locale.Language(identifier: Self.typesettingLanguageIdentifier))
    }

    /// The operator's local display name for an identity: the petname
    /// map's entry, else the trailing uuid fragment. Naming comes from
    /// THIS side, never the wire.
    private func displayName(_ uuid: String) -> String {
        model.baseline?.petnames?[uuid] ?? "…\(uuid.suffix(12))"
    }

    @ViewBuilder
    private var diffRows: some View {
        // The refusals the engine will enforce, shown at import — a loud
        // banner naming the rollback or the refused identity, never a
        // quietly-adjusted ceremony. Signing stays disabled.
        ForEach(model.preflightRefusals, id: \.self) { refusal in
            Label {
                Text(refusal).font(.callout.bold())
            } icon: {
                ApprovalGlyph.signingBlocked.image.foregroundStyle(.red)
            }
        }
        if let diff = model.diff {
            // Re-rendered every minute, so the date tracks the sign time
            // while the screen stays open (across midnight UTC too).
            TimelineView(.everyMinute) { context in
                Text(
                    memberCertValidityLine(
                        validitySeconds: CeremonyEngine.defaultValiditySeconds,
                        now: context.date))
            }
            .font(.footnote)
            if !diff.hasChanges {
                Text(
                    verbatim: "Membership and relay ceiling unchanged — a re-mint refreshing "
                        + "validity windows.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            ForEach(diff.newMembers) { row in
                newMemberRow(row, removed: diff.removed)
            }
            ForEach(diff.removed) { member in
                MemberRow(
                    marker: .removed, name: displayName(member.name),
                    detail: MemberRow.identityDetail(member.name), color: .red)
            }
            ForEach(diff.keyChanged, id: \.uuid) { change in
                VStack(alignment: .leading, spacing: 2) {
                    MemberRow(
                        marker: .changed, name: displayName(change.uuid),
                        detail: NewMemberCopy.endpointChangeLine(
                            old: change.oldEndpointIDHex, new: change.newEndpointIDHex),
                        color: .orange)
                    keyBindingWordsRows(uuid: change.uuid)
                }
            }
            ForEach(diff.capabilityKeyChanged, id: \.uuid) { change in
                VStack(alignment: .leading, spacing: 2) {
                    capabilityRow(change)
                    keyBindingWordsRows(uuid: change.uuid)
                }
            }
            if !diff.unchanged.isEmpty {
                Text(verbatim: "\(diff.unchanged.count.formatted()) unchanged")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            // Relay-ceiling rows (byzantion/5.2) — rendered DISTINCTLY from
            // member rows: the first relay ceremony must read as "relay
            // authorized", never as member churn. The ceiling binds whose
            // infrastructure may observe connection metadata.
            ForEach(diff.relaysAdded) { relay in
                RelayRow(
                    title: "Relay authorized — \(relay.name)",
                    detail: relay.url + (relay.region.map { "  (\($0))" } ?? ""),
                    color: .green)
            }
            ForEach(diff.relaysRemoved) { relay in
                RelayRow(
                    title: "Relay de-authorized — \(relay.name)", detail: relay.url, color: .red)
            }
            ForEach(diff.relayChanged, id: \.name) { change in
                RelayRow(
                    title: "Relay changed — \(change.name)",
                    detail: "\(change.old.url) → \(change.new.url)",
                    color: .orange)
            }
            if model.request?.relays.isEmpty == true {
                // The explicit LAN-only banner: an EMPTY requested ceiling
                // is a deliberate posture, stated in words — never a silent
                // absence.
                Label {
                    Text(verbatim: "LAN-only — no relays authorized by this ceremony")
                        .font(.callout.bold())
                } icon: {
                    ApprovalGlyph.lanOnly.image
                        .foregroundStyle(.orange)
                }
            }
        }
        // The grant-plane block (Chunk E): third in the screen order —
        // Membership → Relays → Grant plane.
        if let grantDiff = model.grantDiff {
            grantPlaneRows(grantDiff)
        }
    }

    /// The grant-plane approval sections: set-level rows (seq from the
    /// phone's baseline, cadence, the affirmative fleet-scope row), then
    /// REVOKED first and always expanded, REISSUED (a revoked and an added
    /// record paired, gortyn/6.3), ADDED, CHANGED with field-level old → new
    /// sub-rows, and the collapsed unchanged count. Op `none` renders the
    /// one untouched line.
    @ViewBuilder
    private func grantPlaneRows(_ grantDiff: GrantDiff) -> some View {
        if let change = grantDiff.change {
            Text(GrantDiff.seqRow(oldSeq: change.oldSeq, newSeq: change.newSeq))
                .font(.callout.bold())
            Text(GrantDiff.cadenceRow(change.refreshIntervalSecs))
                .font(.footnote)
                .foregroundStyle(.secondary)
            Text(GrantDiff.scopeRow)
                .font(.footnote)
                .foregroundStyle(.secondary)
            if grantDiff.inventoryRebuilt {
                Label {
                    Text(GrantDiff.rebuiltBanner).font(.callout.bold())
                } icon: {
                    ApprovalGlyph.checkThisChange.image
                        .foregroundStyle(.orange)
                }
            }
            if change.revokesEverything {
                // The third leg of the revocation triple-loudness — the
                // ENGINE refuses without it; this is its UI half.
                Toggle(isOn: $model.revokeAllAcknowledged) {
                    Text(
                        verbatim: grantDiff.inventoryRebuilt
                            ? "I understand this ceremony revokes EVERY standing grant "
                                + "(the rebuilt inventory cannot show the prior count) — "
                                + "fleet-wide revocation by omission"
                            : "I understand this ceremony revokes EVERY standing grant "
                                + "(\(change.revoked.count)) — fleet-wide revocation "
                                + "by omission")
                    .font(.footnote.bold())
                }
            }
            if !change.revoked.isEmpty {
                GrantSectionHeader(
                    text: GrantDiff.revokedHeader(change.revoked.count),
                    glyph: .grantsRevoked, tint: .red)
                ForEach(change.revoked) { record in
                    grantCard(
                        record, marker: .removed, color: .red,
                        newUsers: [], previouslyRevokedAtSeq: nil)
                }
            }
            if !change.reissued.isEmpty {
                // One card per pair (decision 11): the new record in full,
                // then the old → new id, window and budget.
                GrantSectionHeader(
                    text: GrantDiff.reissuedHeader(change.reissued.count),
                    glyph: .grantReissued, tint: .blue)
                ForEach(change.reissued) { row in
                    ReissuedCardView(
                        card: card(
                            row.new, newUsers: change.newUserIdentifiers,
                            previouslyRevokedAtSeq: row.previouslyRevokedAtSeq),
                        fieldChanges: row.fieldChanges)
                }
            }
            if !change.added.isEmpty {
                GrantSectionHeader(
                    text: GrantDiff.addedHeader(change.added.count), glyph: .added, tint: .green)
                ForEach(change.added) { row in
                    grantCard(
                        row.record, marker: .added, color: .green,
                        newUsers: change.newUserIdentifiers,
                        previouslyRevokedAtSeq: row.previouslyRevokedAtSeq)
                }
            }
            if !change.changed.isEmpty {
                GrantSectionHeader(
                    text: GrantDiff.changedHeader(change.changed.count),
                    glyph: .grantChanged, tint: .orange)
                ForEach(change.changed) { row in
                    VStack(alignment: .leading, spacing: 4) {
                        grantCard(
                            row.new, marker: .changed, color: .orange,
                            newUsers: change.newUserIdentifiers,
                            previouslyRevokedAtSeq: nil)
                        ForEach(row.fieldChanges, id: \.field) { fieldChange in
                            Text(
                                verbatim: "\(fieldChange.field): \(fieldChange.old) → "
                                    + "\(fieldChange.new)")
                            .font(.footnote.monospaced())
                            .foregroundStyle(.orange)
                        }
                    }
                }
            }
            if !change.unchanged.isEmpty {
                Text(verbatim: "\(change.unchanged.count.formatted()) grants unchanged")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        } else {
            Text(GrantDiff.untouchedRow)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    /// One grant card: the canonical rows from the view-model, styled by
    /// emphasis — the dynamic-pointer row deliberately unlike any list
    /// row, the `ANY …` badges amber.
    private func grantCard(
        _ record: GrantBaselineRecord, marker: ApprovalMarker, color: Color,
        newUsers: Set<String>, previouslyRevokedAtSeq: UInt64?
    ) -> some View {
        GrantCardView(
            card: card(
                record, newUsers: newUsers, previouslyRevokedAtSeq: previouslyRevokedAtSeq),
            marker: marker, color: color)
    }

    /// A record's canonical rows, named from this phone's baseline.
    private func card(
        _ record: GrantBaselineRecord, newUsers: Set<String>, previouslyRevokedAtSeq: UInt64?
    ) -> GrantCard {
        let effective = model.baseline ?? model.recoveredBaseline
        return GrantCard(
            record: record,
            naming: GrantNaming(petnames: effective?.petnames ?? [:]),
            isNewUser: newUsers.contains(record.subjectUser),
            previouslyRevokedAtSeq: previouslyRevokedAtSeq)
    }

    /// The 8-word key-binding words on a key-change row (Chunk E): the
    /// old pair above the new — the operator compares the seat-side
    /// rendering against what this ceremony signs.
    @ViewBuilder
    private func keyBindingWordsRows(uuid: String) -> some View {
        let old = (model.baseline?.members.first { $0.name == uuid }).flatMap {
            pairWords(endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
        }
        let new = (model.request?.existing.first { $0.uuid == uuid }).flatMap {
            pairWords(endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
        }
        if let old {
            Text(verbatim: "was: \(old)")
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
        }
        if let new {
            Text(verbatim: "now: \(new)")
                .font(.caption.monospaced())
        }
    }

    private func pairWords(endpointHex: String, capabilityHex: String?) -> String? {
        guard let capabilityHex,
            let endpoint = Data(hexString: endpointHex),
            let capability = Data(hexString: capabilityHex)
        else { return nil }
        return DeviceIdentity.keyBindingWords(
            endpointID: endpoint, capabilityPubkey: capability)
    }

    /// One enrolling member (gortyn/1.1): the identity THIS phone
    /// allocated (uuid + confirmation words — what approval binds), the
    /// key-continuity marker (a re-enrollment reads as one; foreign keys
    /// read as a LOUD genuine addition), the editable petname proposal
    /// (the composer's untrusted suggestion), and the collision flag
    /// naming a prior bearer when the proposal is already taken.
    private func newMemberRow(
        _ row: MembershipDiff.NewRow, removed: [CeremonyRequest.Member]
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            NewMemberSummary(
                reenrollmentOf: row.continuityOfUUID.map(displayName),
                enrollsAs: row.index < model.allocatedNewUUIDs.count
                    ? MemberRow.identityDetail(model.allocatedNewUUIDs[row.index]) : nil,
                endpointIDHex: row.endpointIDHex,
                capabilityPubkeyHex: row.capabilityPubkeyHex,
                readd: Self.endpointReadd(row, removed: removed)
                    .map { (displayName($0.member.name), $0.change) })
            if row.index < model.editedPetnames.count {
                TextField(
                    "Petname (your local name — optional)" as String,
                    text: $model.editedPetnames[row.index]
                )
                .font(.body.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            }
            if let collision = row.petnameCollision {
                Label {
                    Text(
                        verbatim: "Proposed name “\(collision.petname)” is already borne by "
                            + (collision.isTombstone
                                ? "RETIRED member " : "current member ")
                            + MemberRow.identityDetail(collision.uuid)
                            + " — legitimate if intended (e.g. odin-old beside odin); "
                            + "edit above otherwise.")
                    .font(.footnote)
                } icon: {
                    ApprovalGlyph.nameAlreadyUsed.image
                        .foregroundStyle(.orange)
                }
            }
        }
    }

    /// The removed member whose endpoint this new entry re-adds with a
    /// different capability key, and how the key changes. The engine refuses
    /// a key dropped from a member the request carries, not this path, and
    /// the continuity marker, which matches endpoint and key together, stays
    /// silent; the same key, or none on both sides, it shows as a
    /// re-enrollment.
    static func endpointReadd(
        _ row: MembershipDiff.NewRow, removed: [CeremonyRequest.Member]
    ) -> (member: CeremonyRequest.Member, change: ReaddKeyChange)? {
        let endpoint = row.endpointIDHex.lowercased()
        guard let prior = removed.first(where: { $0.endpointIDHex.lowercased() == endpoint })
        else { return nil }
        // "" is no key, as everywhere else. A removed member is a
        // CeremonyRequest.Member, whose initializers fold it to nil; a row
        // can be built from plain values, so its key folds here.
        let rowKey = row.capabilityPubkeyHex.flatMap { $0.isEmpty ? nil : $0.lowercased() }
        switch (prior.capabilityPubkeyHex?.lowercased(), rowKey) {
        case let (old?, new?) where old != new: return (prior, .replaced)
        case (.some, nil): return (prior, .dropped)
        case (nil, .some): return (prior, .added)
        default: return nil
        }
    }

    /// A capability-key event, worded — never just a marker: the epoch-4
    /// re-key diff must read unmistakably as "key added" per member,
    /// distinct from membership change and from endpoint-key change.
    private func capabilityRow(_ change: MembershipDiff.CapabilityKeyChange) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: (change.isAddition ? ApprovalMarker.added : .changed).character)
                .font(.body.monospaced().bold())
                .foregroundStyle(change.isAddition ? Color.blue : Color.orange)
            VStack(alignment: .leading) {
                Text(
                    verbatim: change.isAddition
                        ? "\(displayName(change.uuid)) — capability key added"
                        : "\(displayName(change.uuid)) — capability key changed")
                Text(
                    verbatim: change.isAddition
                        ? "\(change.newCapabilityPubkeyHex.prefix(16))…"
                        : "\((change.oldCapabilityPubkeyHex ?? "").prefix(8))… → "
                            + "\(change.newCapabilityPubkeyHex.prefix(8))…"
                )
                .font(.footnote.monospaced())
                .foregroundStyle(.secondary)
            }
        }
    }

    /// Above the sign button, so signing stays the last control.
    private var iconGuideLink: some View {
        NavigationLink {
            IconGuideView()
        } label: {
            Text(verbatim: "Icon guide")
        }
    }

    @ViewBuilder
    private var signButton: some View {
        if let epoch = model.pendingEpoch {
            Button {
                model.approveAndSign()
            } label: {
                // The counts ride the button (the revocation
                // triple-loudness's second leg).
                Label {
                    Text(verbatim: GrantDiff.approveTitle(epoch: epoch, diff: model.grantDiff))
                } icon: {
                    ApprovalGlyph.sign.image
                }
            }
            .disabled(
                model.busy || !model.rootExists || !model.lossPathSatisfied
                    || !model.reconciliationSatisfied
                    || !model.revokeAllSatisfied
                    || !model.preflightRefusals.isEmpty)
        }
    }
}
