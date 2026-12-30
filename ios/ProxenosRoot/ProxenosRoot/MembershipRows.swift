// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

extension View {
    /// For a stack of lines beside a glyph: it takes the height its lines
    /// need. Given a fixed height, as in a Form's row, a stack may cut one
    /// line and leave room under another, and these lines are what a
    /// person approves.
    func ownHeight() -> some View { fixedSize(horizontal: false, vertical: true) }
}

/// The review's labels: the icon beside its text at every text size. The
/// system's style in a Form wraps large text around the icon.
struct ReviewRowLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(alignment: .firstTextBaseline) {
            configuration.icon
            configuration.title.ownHeight()
        }
    }
}

extension LabelStyle where Self == ReviewRowLabelStyle {
    static var reviewRow: ReviewRowLabelStyle { .init() }
}

/// A membership row the approval screen shows for an existing member: a
/// marker, the action line (the member's name and what happens to it), and
/// one detail line (a removed member's identity detail, an endpoint change,
/// a capability key). Plain values in, so a test can render it without the
/// screen's model.
struct MemberRow: View {
    let marker: ApprovalMarker
    let title: String
    let detail: String
    let color: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: marker.character)
                .font(.body.monospaced().bold())
                .foregroundStyle(color)
            VStack(alignment: .leading) {
                Text(title)
                Text(detail)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
            .ownHeight()
        }
    }

    /// The identity detail line: uuid fragment + confirmation words (the
    /// human cross-surface check; absent for a transition-era name-shaped
    /// identifier, which has no canonical words).
    static func identityDetail(_ uuid: String) -> String {
        let words = DeviceIdentity.confirmationWords(uuid).map { " · \($0)" } ?? ""
        return "…\(uuid.suffix(12))\(words)"
    }
}

/// The line that names the last holder of a key an entry carries.
struct HolderLine: View {
    let text: String
    var warns = true

    /// A member that takes back its own earlier value is told plainly. One that
    /// moves its key into the other role is not: the two roles stay apart.
    static func warnsOfOwn(
        _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot
    ) -> Bool { holder.slot != slot }

    var body: some View {
        if warns {
            Label {
                Text(verbatim: text)
            } icon: {
                ApprovalGlyph.checkThisChange.image.foregroundStyle(.orange)
            }
            .font(.footnote.bold())
        } else {
            Text(verbatim: text)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }
}

/// The head of a new member's row: the marker, whether it is a new machine
/// or the re-enrollment of a removed member, the identity it will enroll
/// as, its endpoint and capability-key lines, and the eight words that the
/// machine shows for the two keys. The petname field and
/// the collision flag beneath it stay with the screen, which owns their
/// state. Plain values in, so a test can render it without the model.
struct NewMemberSummary: View {
    /// The display name of the member this request removes, when this entry
    /// carries its keys.
    let reenrollmentOf: String?
    /// The identity detail of the uuid this phone allocated, once known.
    let enrollsAs: String?
    let endpointIDHex: String
    let capabilityPubkeyHex: String?
    /// The removed member whose endpoint this entry brings back.
    var readdOf: String? = nil
    /// The members that last held its endpoint and its capability key.
    var holderLines: [String] = []
    /// The coordinator of the relay that this app has built in.
    var isRelayCoordinator = false

    /// A re-enrollment when the keys are those of a member this request
    /// removes and no other member is named for them; else a re-added machine
    /// when the last holder of the endpoint gave it up by its removal, here or
    /// earlier, whatever the key; else a new machine, whose holder lines name
    /// any other member. The full sentence for each is in the change's detail.
    static func heading(
        reenrollmentOf prior: String?, readdOf removed: String?, isRelayCoordinator: Bool = false
    ) -> String {
        if isRelayCoordinator { return RelayCopy.coordinator }
        if let prior { return ApprovalShortCopy.reenroll(prior) }
        return removed.map(ApprovalShortCopy.readdMachine) ?? ApprovalShortCopy.addMachine
    }

    var heading: String {
        Self.heading(
            reenrollmentOf: reenrollmentOf, readdOf: readdOf,
            isRelayCoordinator: isRelayCoordinator)
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: ApprovalMarker.added.character)
                .font(.body.monospaced().bold())
                .foregroundStyle(reenrollmentOf == nil ? Color.green : Color.blue)
            VStack(alignment: .leading) {
                Label {
                    Text(verbatim: heading)
                } icon: {
                    (reenrollmentOf == nil ? ApprovalGlyph.added : .reenrolled).image
                }
                .font(reenrollmentOf == nil ? .callout.bold() : .callout)
                if isRelayCoordinator {
                    Text(verbatim: RelayCopy.coordinatorMeans).font(.footnote)
                    Text(verbatim: RelayCopy.coordinatorIsKnown).font(.footnote)
                }
                if let enrollsAs {
                    Text(verbatim: "Will enroll as \(enrollsAs)")
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
                Text(
                    verbatim: isRelayCoordinator
                        ? RelayCopy.grouped(endpointIDHex)
                        : NewMemberCopy.endpointLine(endpointIDHex)
                )
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
                // "" is no key, as in NewMemberCopy.capabilityLine: the
                // request's initializers fold it to nil, but this view takes
                // plain values, so it folds too.
                if let key = capabilityPubkeyHex, !key.isEmpty {
                    // The key's short form, monospaced like the "capability
                    // key added" row.
                    Text(NewMemberCopy.capabilityLine(key))
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                } else {
                    // Prominent, not a warning (the operator, 2026-11-15): a
                    // relay's coordinator is keyless by design, so a caution
                    // colour would show on every add-the-relay ceremony.
                    Label {
                        Text(verbatim: ApprovalShortCopy.noCapabilityKey)
                    } icon: {
                        ApprovalGlyph.noCapabilityKey.image
                    }
                    .font(.footnote)
                    .foregroundStyle(.primary)
                }
                if let words = CeremonyModel.pairWords(
                    endpointHex: endpointIDHex, capabilityHex: capabilityPubkeyHex)
                {
                    Text(verbatim: AddMachineCopy.words(words))
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
                ForEach(holderLines, id: \.self) { HolderLine(text: $0) }
            }
            .ownHeight()
        }
    }
}

/// A relay-ceiling event on the approval screen — its own visual
/// vocabulary (antenna, worded title), deliberately unlike the member rows.
/// Plain values in, so a test can render it without the screen's model.
struct RelayRow: View {
    let title: String
    let detail: String
    let color: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            ApprovalGlyph.relay.image
                .foregroundStyle(color)
            VStack(alignment: .leading) {
                Text(title)
                Text(detail)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
            .ownHeight()
        }
    }
}
