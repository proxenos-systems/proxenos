// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// One change a person approves. The detail steps through this list, which
/// repeats by hand the order `ApprovalRows` draws its rows in: change the
/// two together.
enum ApprovalChange: Equatable {
    case newMember(MembershipDiff.NewRow)
    case removedMember(CeremonyRequest.Member)
    case endpoint(MembershipDiff.KeyChange)
    case capabilityKey(MembershipDiff.CapabilityKeyChange)
    case relayAdded(CeremonyRequest.Relay)
    case relayRemoved(CeremonyRequest.Relay)
    case relayMoved(MembershipDiff.RelayChange)
    case grantRevoked(GrantBaselineRecord)
    case grantReissued(GrantDiff.ReissuedRow)
    case grantAdded(GrantDiff.AddedRow)
    case grantChanged(GrantDiff.ChangedRow)

    static func list(_ diff: MembershipDiff?, _ grantDiff: GrantDiff?) -> [ApprovalChange] {
        var changes: [ApprovalChange] = []
        if let diff {
            changes += diff.newMembers.map(Self.newMember)
            changes += diff.removed.map(Self.removedMember)
            changes += diff.keyChanged.map(Self.endpoint)
            changes += diff.capabilityKeyChanged.map(Self.capabilityKey)
            changes += diff.relaysAdded.map(Self.relayAdded)
            changes += diff.relaysRemoved.map(Self.relayRemoved)
            changes += diff.relayChanged.map(Self.relayMoved)
        }
        if let change = grantDiff?.change {
            changes += change.revoked.map(Self.grantRevoked)
            changes += change.reissued.map(Self.grantReissued)
            changes += change.added.map(Self.grantAdded)
            changes += change.changed.map(Self.grantChanged)
        }
        return changes
    }

    var section: String {
        switch self {
        case .newMember, .removedMember, .endpoint, .capabilityKey: return "Members"
        case .relayAdded, .relayRemoved, .relayMoved: return "Relays"
        case .grantRevoked, .grantReissued, .grantAdded, .grantChanged: return "Grants"
        }
    }

    /// A change a plain renewal would not carry. A new member is not one:
    /// adding a machine is what most file requests are for. One with a key
    /// that a member gave up earlier is; where this request takes the key from
    /// its holder, that change has the warning.
    var checkWithSender: Bool {
        switch self {
        case .removedMember, .endpoint, .capabilityKey, .relayAdded, .relayRemoved, .relayMoved:
            return true
        case .newMember(let row):
            return (row.endpointHolders + row.capabilityKeyHolders).contains {
                switch $0.standing {
                case .removedEarlier, .changedEarlier: return true
                case .removedHere, .changedHere: return false
                }
            }
        case .grantRevoked, .grantReissued, .grantAdded, .grantChanged:
            return false
        }
    }
}

/// What a member's or a relay's change says in full: the action line the
/// review shows, every value whole, and the explanation the short line
/// leaves out. Plain values, so a test reads them. A grant has none: its
/// detail is its card.
struct ChangeDetail: Equatable {
    struct Fact: Equatable {
        let label: String
        let value: String
    }

    var action: String
    var facts: [Fact] = []
    /// Set together, for a value that moved from one to the other.
    var before: [Fact] = []
    var after: [Fact] = []
    var explanations: [String] = []

    static let relayExplanation =
        "A relay address controls which infrastructure may see connection metadata."
    static let removedExplanation = "This member is left out of the signed list."
    static let endpointExplanation =
        "This member keeps its ID. After this ceremony, every standing grant for that "
        + "ID works for the new keys and no longer for the old ones."
    static let capabilityKeyAddedExplanation =
        "Without a capability key this member could only use the coordinator. After this "
        + "ceremony, other machines also accept its connections."

    init?(_ change: ApprovalChange, model: CeremonyModel) {
        let gap = model.diff?.recordGap
        switch change {
        case .newMember(let row):
            let prior = row.continuityOfUUID.map { model.distinctName($0) }
            let isCoordinator = model.isRelayCoordinator(row)
            action = NewMemberSummary.heading(
                reenrollmentOf: prior, readdOf: row.readd.map { model.displayName($0) },
                isRelayCoordinator: isCoordinator)
            if row.index < model.allocatedNewUUIDs.count {
                facts += Self.identity(model.allocatedNewUUIDs[row.index])
            }
            facts += Self.keys(endpoint: row.endpointIDHex, capability: row.capabilityPubkeyHex)
            if isCoordinator {
                explanations += [RelayCopy.coordinatorMeans, RelayCopy.coordinatorIsKnown]
            } else {
                explanations.append(
                    prior.map { "Re-enrollment of \($0) — same keys, fresh identity" }
                        ?? NewMemberCopy.newMachineHeading(row, gap: gap))
            }
            explanations += row.endpointHolders.map {
                NewMemberCopy.holderLine(
                    model.displayName($0, withID: true), $0, in: .endpoint,
                    key: $0.slot == .endpoint ? row.keyChange : nil)
            }
            explanations += row.capabilityKeyHolders.map {
                NewMemberCopy.holderLine(
                    model.displayName($0, withID: true), $0, in: .capabilityKey)
            }
            // Either value without a holder: the endpoint, or a key that the
            // endpoint's line does not call unchanged.
            let unnamed =
                row.endpointHolders.isEmpty
                || !(row.capabilityPubkeyHex ?? "").isEmpty && row.capabilityKeyHolders.isEmpty
                    && row.keyChange != .unchanged
            if row.continuityOfUUID == nil, unnamed, let gap,
                let late = NewMemberCopy.gapLine(gap)
            {
                explanations.append(late)
            }
            if (row.capabilityPubkeyHex ?? "").isEmpty {
                explanations.append(NewMemberCopy.noCapabilityKey)
            }
            if let bearer = row.petnameCollision {
                explanations.append(
                    "Proposed name “\(bearer.petname)” is already borne by "
                        + (bearer.isTombstone ? "RETIRED member " : "current member ")
                        + MemberRow.identityDetail(bearer.uuid)
                        // The review has no field for the coordinator's name.
                        + (isCoordinator
                            ? "."
                            : " — legitimate if intended (e.g. odin-old beside odin); "
                                + "edit the name in the review otherwise."))
            }
        case .removedMember(let member):
            action = ApprovalShortCopy.action(
                model.displayName(member.name), ApprovalShortCopy.removeMember)
            facts = Self.identity(member.name)
                + Self.keys(endpoint: member.endpointIDHex, capability: member.capabilityPubkeyHex)
            explanations = [Self.removedExplanation]
        case .endpoint(let change):
            let words = model.keyBindingWords(change.uuid)
            action = ApprovalShortCopy.action(
                model.displayName(change.uuid), ApprovalShortCopy.endpointChanged)
            facts = Self.identity(change.uuid)
            before = [Fact(label: "Endpoint", value: change.oldEndpointIDHex)]
                + Self.words(words.old)
            after = [Fact(label: "Endpoint", value: change.newEndpointIDHex)]
                + Self.words(words.new)
            explanations =
                [Self.endpointExplanation]
                + Self.holders(change.holders, in: .endpoint, of: change.uuid, gap, model)
        case .capabilityKey(let change):
            let words = model.keyBindingWords(change.uuid)
            action = ApprovalShortCopy.action(
                model.displayName(change.uuid),
                ApprovalShortCopy.capabilityKey(isAddition: change.isAddition))
            facts = Self.identity(change.uuid)
            before = [
                Fact(
                    label: "Capability key",
                    value: change.oldCapabilityPubkeyHex ?? ApprovalShortCopy.noCapabilityKey)
            ] + Self.words(words.old)
            after = [Fact(label: "Capability key", value: change.newCapabilityPubkeyHex)]
                + Self.words(words.new)
            if change.isAddition { explanations = [Self.capabilityKeyAddedExplanation] }
            explanations += Self.holders(
                change.holders, in: .capabilityKey, of: change.uuid, gap, model)
        case .relayAdded(let relay):
            action = ApprovalShortCopy.action(relay.name, ApprovalShortCopy.relayAuthorized)
            facts = Self.relay(relay)
            explanations = [Self.relayExplanation]
        case .relayRemoved(let relay):
            action = ApprovalShortCopy.action(relay.name, ApprovalShortCopy.relayRemoved)
            facts = Self.relay(relay)
            explanations = [Self.relayExplanation]
        case .relayMoved(let change):
            action = ApprovalShortCopy.action(change.name, ApprovalShortCopy.relayMoved(change))
            before = Self.relay(change.old)
            after = Self.relay(change.new)
            explanations = [Self.relayExplanation]
        case .grantRevoked, .grantReissued, .grantAdded, .grantChanged:
            return nil
        }
    }

    /// Who last held the value a member changes to, or what this phone cannot
    /// compare it with.
    private static func holders(
        _ holders: [MembershipDiff.Holder], in slot: MembershipDiff.KeySlot, of uuid: String,
        _ gap: MembershipDiff.RecordGap?, _ model: CeremonyModel
    ) -> [String] {
        guard !holders.isEmpty else {
            return gap.flatMap { NewMemberCopy.gapLine($0) }.map { [$0] } ?? []
        }
        // Of two lines on the member itself either can be the older one, and
        // another member can have held the value since that one.
        return holders.map {
            $0.uuid == uuid
                ? NewMemberCopy.ownLine($0, in: slot, alone: holders.count == 1)
                : NewMemberCopy.holderLine(
                    model.displayName($0, withID: true), $0, in: slot)
        }
    }

    private static func identity(_ uuid: String) -> [Fact] {
        let words = DeviceIdentity.confirmationWords(uuid).map { " · \($0)" } ?? ""
        return [Fact(label: "Member ID", value: uuid + words)]
    }

    /// "" is no key, as in the rows.
    private static func keys(endpoint: String, capability: String?) -> [Fact] {
        let key = capability.flatMap { $0.isEmpty ? nil : $0 }
        return [
            Fact(label: "Endpoint", value: endpoint),
            Fact(label: "Capability key", value: key ?? ApprovalShortCopy.noCapabilityKey),
        ] + words(CeremonyModel.pairWords(endpointHex: endpoint, capabilityHex: key))
    }

    private static func words(_ words: String?) -> [Fact] {
        words.map { [Fact(label: "Key-binding words", value: $0)] } ?? []
    }

    /// "" is no region, as in the diff.
    private static func relay(_ relay: CeremonyRequest.Relay) -> [Fact] {
        let region = relay.region ?? ""
        return [Fact(label: "Address", value: relay.url)]
            + (region.isEmpty ? [] : [Fact(label: "Region", value: region)])
    }
}

/// One change in full, on its own screen. Reading it, stepping to another
/// and closing it approve nothing: no control here signs.
struct ChangeDetailView: View {
    let model: CeremonyModel
    @State var index: Int
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Form {
            ChangeDetailRows(model: model, index: $index, back: { dismiss() })
        }
        // A new form per change: the old one would keep its scroll position,
        // and at the largest text size open the next change partway down.
        .id(index)
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The detail's rows, a view of their own so a test can render them without
/// the Form. They take the approval rows' typesetting language: the values
/// here are the ones a person compares.
struct ChangeDetailRows: View {
    let model: CeremonyModel
    @Binding var index: Int
    let back: () -> Void

    var body: some View {
        let changes = ApprovalChange.list(model.diff, model.grantDiff)
        Group {
            if changes.indices.contains(index) {
                let change = changes[index]
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: change.section).font(.headline)
                    Text(verbatim: "Change \(index + 1) of \(changes.count)")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                if let detail = ChangeDetail(change, model: model) {
                    Text(verbatim: detail.action).font(.callout.bold())
                    if model.warnsOfSender(change) { CheckWithSender() }
                    facts(detail.facts)
                    if !detail.before.isEmpty {
                        Text(verbatim: "Before").font(.callout.bold())
                        facts(detail.before)
                        Text(verbatim: "After").font(.callout.bold())
                        facts(detail.after)
                    }
                    ForEach(detail.explanations, id: \.self) { text in
                        Text(verbatim: text).font(.callout)
                    }
                } else if let set = model.grantDiff?.change {
                    GrantChangeHeader(change: change, set: set)
                    GrantChangeCard(model: model, change: change, set: set)
                }
                Text(verbatim: model.origin.words)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                step("Previous", to: index - 1, in: changes)
                step("Next change", to: index + 1, in: changes)
            }
            Button(action: back) { Text(verbatim: "Back to changes") }
            IconGuideLink()
        }
        .labelStyle(.reviewRow)
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }

    private func facts(_ facts: [ChangeDetail.Fact]) -> some View {
        ForEach(facts, id: \.label) { fact in
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: fact.label)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                Text(verbatim: fact.value).font(.footnote.monospaced())
            }
        }
    }

    private func step(_ title: String, to target: Int, in changes: [ApprovalChange]) -> some View {
        Button {
            index = target
        } label: {
            Text(verbatim: title)
        }
        .disabled(!changes.indices.contains(target))
    }
}
