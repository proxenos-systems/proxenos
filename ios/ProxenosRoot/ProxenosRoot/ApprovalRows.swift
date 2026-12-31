// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The approval screen's rows: the diff a person approves from (refusals,
/// membership, relays, the grant plane), the way out and the sign button.
/// ReviewView shows them below the baseline status. They are a view of
/// their own, taking the screen's model, so a test can render them with a
/// fixture request.
struct ApprovalRows: View {
    @Bindable var model: CeremonyModel
    /// Opens a change's detail, by its place in `ApprovalChange.list`. The
    /// screen owns the navigation: a destination set inside a Form's rows is
    /// not reliable.
    var openDetails: (Int) -> Void = { _ in }
    /// Leaves the review. The request stays loaded; nothing is signed.
    var close: () -> Void = {}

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
        let grantDiff = model.grantDiff
        let changes = ApprovalChange.list(model.diff, grantDiff)
        Group {
            diffRows(grantDiff, changes)
            IconGuideLink()
            closeButton
            signButton
        }
        .labelStyle(.reviewRow)
        .typesettingLanguage(Locale.Language(identifier: Self.typesettingLanguageIdentifier))
    }

    /// A change's row with its Details control, and the warning when a
    /// renewal would not carry the change. VoiceOver reads the control with
    /// the number its detail shows: one index gives both.
    private func detailed(
        _ change: ApprovalChange, of changes: [ApprovalChange], @ViewBuilder row: () -> some View
    ) -> some View {
        let index = changes.firstIndex(of: change)
        return HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 4) {
                row()
                if model.warnsOfSender(change) { CheckWithSender() }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .ownHeight()
            Button {
                if let index { openDetails(index) }
            } label: {
                ApprovalGlyph.details.image
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(
                Text(verbatim: ApprovalShortCopy.details(index: index, count: changes.count)))
        }
    }

    @ViewBuilder
    private func diffRows(_ grantDiff: GrantDiff?, _ changes: [ApprovalChange]) -> some View {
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
            // Not on a refused request: the diff skips a member this phone
            // does not know, and counts a dropped key as unchanged.
            if !diff.hasChanges && model.preflightRefusals.isEmpty {
                Text(verbatim: ApprovalShortCopy.unchangedLine(grantDiff))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            ForEach(diff.newMembers) { row in
                detailed(.newMember(row), of: changes) { newMemberRow(row) }
            }
            ForEach(diff.removed) { member in
                detailed(.removedMember(member), of: changes) {
                    MemberRow(
                        marker: .removed,
                        title: ApprovalShortCopy.action(
                            model.displayName(member.name), ApprovalShortCopy.removeMember),
                        detail: MemberRow.identityDetail(member.name), color: .red)
                }
            }
            ForEach(diff.keyChanged, id: \.uuid) { change in
                detailed(.endpoint(change), of: changes) {
                    MemberRow(
                        marker: .changed,
                        title: ApprovalShortCopy.action(
                            model.displayName(change.uuid), ApprovalShortCopy.endpointChanged),
                        detail: NewMemberCopy.endpointChangeLine(
                            old: change.oldEndpointIDHex, new: change.newEndpointIDHex),
                        color: .orange)
                    holderRows(change.holders, in: .endpoint, of: change.uuid)
                    keyBindingWordsRows(uuid: change.uuid)
                }
            }
            ForEach(diff.capabilityKeyChanged, id: \.uuid) { change in
                detailed(.capabilityKey(change), of: changes) {
                    capabilityRow(change)
                    holderRows(change.holders, in: .capabilityKey, of: change.uuid)
                    keyBindingWordsRows(uuid: change.uuid)
                }
            }
            if let gap = diff.recordGap {
                Text(verbatim: ApprovalShortCopy.gapLine(gap))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            if !diff.unchanged.isEmpty {
                Text(verbatim: "\(diff.unchanged.count.formatted()) unchanged")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                NavigationLink {
                    UnchangedMembersView(model: model)
                } label: {
                    Text(verbatim: ApprovalShortCopy.viewUnchanged)
                }
            }
            // Relay-ceiling rows (byzantion/5.2) — rendered DISTINCTLY from
            // member rows: the first relay ceremony must read as "relay
            // authorized", never as member churn. The ceiling binds whose
            // infrastructure may observe connection metadata.
            ForEach(diff.relaysAdded) { relay in
                detailed(.relayAdded(relay), of: changes) {
                    RelayRow(
                        title: ApprovalShortCopy.action(
                            relay.name, ApprovalShortCopy.relayAuthorized),
                        detail: Self.addressAndRegion(relay), color: .green)
                }
            }
            ForEach(diff.relaysRemoved) { relay in
                detailed(.relayRemoved(relay), of: changes) {
                    RelayRow(
                        title: ApprovalShortCopy.action(
                            relay.name, ApprovalShortCopy.relayRemoved),
                        detail: relay.url, color: .red)
                }
            }
            ForEach(diff.relayChanged, id: \.name) { change in
                detailed(.relayMoved(change), of: changes) {
                    RelayRow(
                        title: ApprovalShortCopy.action(
                            change.name, ApprovalShortCopy.relayMoved(change)),
                        detail: Self.movedLine(change), color: .orange)
                }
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
                Text(verbatim: AddMachineCopy.withoutRelay)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        // The grant-plane block (Chunk E): third in the screen order —
        // Membership → Relays → Grant plane.
        if let grantDiff {
            grantPlaneRows(grantDiff, changes)
        }
    }

    /// The grant-plane approval sections: set-level rows (seq from the
    /// phone's baseline, cadence, the affirmative fleet-scope row), then
    /// REVOKED first and always expanded, REISSUED (a revoked and an added
    /// record paired, gortyn/6.3), ADDED, CHANGED with field-level old → new
    /// sub-rows, and the collapsed unchanged count. Op `none` renders the
    /// one untouched line.
    @ViewBuilder
    private func grantPlaneRows(_ grantDiff: GrantDiff, _ changes: [ApprovalChange]) -> some View {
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
            grantSection(change.revoked.map(ApprovalChange.grantRevoked), in: change, of: changes)
            grantSection(change.reissued.map(ApprovalChange.grantReissued), in: change, of: changes)
            grantSection(change.added.map(ApprovalChange.grantAdded), in: change, of: changes)
            grantSection(change.changed.map(ApprovalChange.grantChanged), in: change, of: changes)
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

    /// One section of the grant plane: its header and counts, then a card
    /// for each change. Empty when the set has none of that kind.
    @ViewBuilder
    private func grantSection(
        _ section: [ApprovalChange], in set: GrantDiff.SetChange, of changes: [ApprovalChange]
    ) -> some View {
        if let first = section.first {
            GrantChangeHeader(change: first, set: set)
            ForEach(Array(section.enumerated()), id: \.offset) { _, change in
                detailed(change, of: changes) { GrantChangeCard(model: model, change: change, set: set) }
            }
        }
    }

    /// "" is no region, as in the diff.
    private static func addressAndRegion(_ relay: CeremonyRequest.Relay) -> String {
        let region = relay.region ?? ""
        return region.isEmpty ? relay.url : "\(relay.url)  (\(region))"
    }

    /// The old and new address; with each side's region when that moved
    /// too, so a region-only change does not read as no change.
    static func movedLine(_ change: MembershipDiff.RelayChange) -> String {
        (change.old.region ?? "") == (change.new.region ?? "")
            ? "\(change.old.url) → \(change.new.url)"
            : "\(addressAndRegion(change.old)) → \(addressAndRegion(change.new))"
    }

    /// Who last held the endpoint or key a member changes to.
    private func holderRows(
        _ holders: [MembershipDiff.Holder], in slot: MembershipDiff.KeySlot, of uuid: String
    ) -> some View {
        ForEach(holders, id: \.slot) { holder in
            if holder.uuid == uuid {
                HolderLine(
                    text: ApprovalShortCopy.ownLine(holder, in: slot),
                    warns: HolderLine.warnsOfOwn(holder, in: slot))
            } else {
                HolderLine(
                    text: ApprovalShortCopy.holderLine(
                        model.displayName(holder), holder, in: slot))
            }
        }
    }

    /// The 8-word key-binding words on a key-change row (Chunk E): the
    /// old pair above the new — the operator compares the seat-side
    /// rendering against what this ceremony signs.
    @ViewBuilder
    private func keyBindingWordsRows(uuid: String) -> some View {
        let (old, new) = model.keyBindingWords(uuid)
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

    /// One enrolling member (gortyn/1.1): the identity THIS phone
    /// allocated (uuid + confirmation words — what approval binds), the
    /// key-continuity marker (a re-enrollment reads as one; foreign keys
    /// read as a LOUD genuine addition), the editable petname proposal
    /// (the composer's untrusted suggestion), and the collision flag
    /// naming a prior bearer when the proposal is already taken.
    private func newMemberRow(_ row: MembershipDiff.NewRow) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            NewMemberSummary(
                reenrollmentOf: row.continuityOfUUID.map { model.distinctName($0) },
                enrollsAs: row.index < model.allocatedNewUUIDs.count
                    ? MemberRow.identityDetail(model.allocatedNewUUIDs[row.index]) : nil,
                endpointIDHex: row.endpointIDHex,
                capabilityPubkeyHex: row.capabilityPubkeyHex,
                readdOf: row.readd.map { model.displayName($0) },
                holderLines: row.endpointHolders.map {
                    ApprovalShortCopy.holderLine(
                        model.displayName($0), $0, in: .endpoint,
                        key: $0.slot == .endpoint ? row.keyChange : nil)
                }
                    + row.capabilityKeyHolders.map {
                        ApprovalShortCopy.holderLine(
                            model.displayName($0), $0, in: .capabilityKey)
                    },
                isRelayCoordinator: model.isRelayCoordinator(row))
            if row.index < model.editedPetnames.count, !model.isRelayCoordinator(row) {
                TextField(
                    "Petname (your local name — optional)" as String,
                    text: $model.editedPetnames[row.index]
                )
                .font(.body.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                if let name = ApprovalShortCopy.localName(model.editedPetnames[row.index]) {
                    Text(verbatim: name)
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
            if let collision = row.petnameCollision {
                Label {
                    Text(verbatim: ApprovalShortCopy.nameInUse(collision))
                        .font(.footnote)
                } icon: {
                    ApprovalGlyph.nameAlreadyUsed.image
                        .foregroundStyle(.orange)
                }
            }
        }
    }

    /// A capability-key event, worded — never just a marker: the epoch-4
    /// re-key diff must read unmistakably as "key added" per member,
    /// distinct from membership change and from endpoint-key change.
    private func capabilityRow(_ change: MembershipDiff.CapabilityKeyChange) -> some View {
        MemberRow(
            marker: change.isAddition ? .added : .changed,
            title: ApprovalShortCopy.action(
                model.displayName(change.uuid),
                ApprovalShortCopy.capabilityKey(isAddition: change.isAddition)),
            detail: change.isAddition
                ? "\(change.newCapabilityPubkeyHex.prefix(16))…"
                : "\((change.oldCapabilityPubkeyHex ?? "").prefix(8))… → "
                    + "\(change.newCapabilityPubkeyHex.prefix(8))…",
            color: change.isAddition ? .blue : .orange)
    }

    /// The way out, above the sign button.
    @ViewBuilder
    private var closeButton: some View {
        let button = Button(action: close) { Text(verbatim: ApprovalShortCopy.close) }
        if model.closeStandsOut {
            button.buttonStyle(.borderedProminent)
        } else {
            button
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
            Text(verbatim: ApprovalShortCopy.oneApproval)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }
}

/// The review's first line: where the request came from, and the epoch it
/// takes the mesh from and to.
struct ReviewHeader: View {
    let origin: RequestOrigin
    let pendingEpoch: UInt64?

    var body: some View {
        Text(verbatim: ApprovalShortCopy.header(origin, pendingEpoch: pendingEpoch))
            .font(.callout.bold())
            .typesettingLanguage(
                Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }
}

/// What the review and a change's detail both read from the screen's model.
extension CeremonyModel {
    /// A request made on this phone has no sender to ask: the person took the
    /// machine out, or added it, a moment ago.
    func warnsOfSender(_ change: ApprovalChange) -> Bool {
        origin == .file && change.checkWithSender
    }

    /// Whether "Close without signing" is the prominent button: when the
    /// request carries a change a renewal would not. In a request made on this
    /// phone a removal or a relay is not one, the person just asked for it. A new machine
    /// with a key that a member gave up is, in this request too: that member may
    /// have been removed because it was lost. No grant change is one, so the
    /// grant diff, recomputed at each read, is left out.
    var closeStandsOut: Bool {
        ApprovalChange.list(diff, nil).contains { change in
            switch (origin, change) {
            case (.thisPhone, .removedMember), (.thisPhone, .relayAdded): return false
            case (.thisPhone, .newMember(let row)):
                return row.continuityOfUUID != nil
                    || !(row.endpointHolders + row.capabilityKeyHolders).isEmpty
            default: return change.checkWithSender
            }
        }
    }

    /// The coordinator that this app has built in, wherever the request came
    /// from.
    func isRelayCoordinator(_ row: MembershipDiff.NewRow) -> Bool {
        proxenosRelay?.isCoordinator(row.endpointIDHex, capabilityKey: row.capabilityPubkeyHex)
            == true
    }

    /// The operator's local display name for an identity: the petname
    /// map's entry, else the trailing uuid fragment. Naming comes from
    /// THIS side, never the wire.
    func displayName(_ uuid: String) -> String {
        baseline?.petnames?[uuid] ?? "…\(uuid.suffix(12))"
    }

    /// The same for the last holder of a key, whose name is in its tombstone
    /// when it was removed earlier.
    func displayName(_ holder: MembershipDiff.Holder, withID: Bool = false) -> String {
        distinctName(holder.uuid, lastPetname: holder.lastPetname, withID: withID)
    }

    /// The name of the member that an entry comes from. Two members can bear
    /// one name: then, or when `withID` asks for it, the end of the id is there
    /// too.
    func distinctName(
        _ uuid: String, lastPetname: String? = nil, withID: Bool = false
    ) -> String {
        Self.distinctName(uuid, lastPetname: lastPetname, withID: withID, in: baseline)
    }

    static func distinctName(
        _ uuid: String, lastPetname: String? = nil, withID: Bool = false, in record: Baseline?
    ) -> String {
        guard let name = lastPetname ?? record?.petnames?[uuid], name != uuid else {
            // A name from before the ids is its own id, and stands whole.
            return DeviceIdentity.isCanonicalDeviceUUID(uuid) ? "…\(uuid.suffix(12))" : uuid
        }
        let bearers =
            (record?.petnames ?? [:]).values.filter { $0 == name }.count
            + (record?.tombstones ?? []).filter { $0.lastPetname == name }.count
        return withID || bearers > 1 ? "\(name) (…\(uuid.suffix(12)))" : name
    }

    /// A member's key-binding words as this phone recorded them and as the
    /// request carries them; nil on a side with no capability key.
    func keyBindingWords(_ uuid: String) -> (old: String?, new: String?) {
        (
            (baseline?.members.first { $0.name == uuid }).flatMap {
                Self.pairWords(
                    endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
            },
            (request?.existing.first { $0.uuid == uuid }).flatMap {
                Self.pairWords(
                    endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
            }
        )
    }

    static func pairWords(endpointHex: String, capabilityHex: String?) -> String? {
        guard let capabilityHex,
            let endpoint = Data(hexString: endpointHex),
            let capability = Data(hexString: capabilityHex)
        else { return nil }
        return DeviceIdentity.keyBindingWords(
            endpointID: endpoint, capabilityPubkey: capability)
    }
}
