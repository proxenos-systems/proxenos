// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// A membership row the approval screen shows for an existing member: a
/// marker, the member's name, and one detail line (a removed member's
/// identity detail, or an endpoint change). Plain values in, so a test can
/// render it without the screen's model.
struct MemberRow: View {
    let marker: ApprovalMarker
    let name: String
    let detail: String
    let color: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: marker.character)
                .font(.body.monospaced().bold())
                .foregroundStyle(color)
            VStack(alignment: .leading) {
                Text(name)
                Text(detail)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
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

/// The head of a new member's row: the marker, whether it is a new machine
/// or the re-enrollment of a removed member, the identity it will enroll
/// as, and its endpoint and capability-key lines. The petname field and
/// the collision flag beneath it stay with the screen, which owns their
/// state. Plain values in, so a test can render it without the model.
struct NewMemberSummary: View {
    /// The removed member's display name when this entry carries its keys.
    let reenrollmentOf: String?
    /// The identity detail of the uuid this phone allocated, once known.
    let enrollsAs: String?
    let endpointIDHex: String
    let capabilityPubkeyHex: String?
    /// The removed member whose endpoint this entry re-adds with a
    /// different capability key, and how the key changes.
    var readd: (name: String, change: ReaddKeyChange)? = nil

    /// The heading when the keys match no member: a re-added machine when
    /// this entry re-adds a removed member's endpoint, else a new one.
    var heading: String { NewMemberCopy.newMachineHeading(isReadd: readd != nil) }

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: ApprovalMarker.added.character)
                .font(.body.monospaced().bold())
                .foregroundStyle(reenrollmentOf == nil ? Color.green : Color.blue)
            VStack(alignment: .leading) {
                if let prior = reenrollmentOf {
                    Label {
                        Text(verbatim: "Re-enrollment of \(prior) — same keys, fresh identity")
                    } icon: {
                        ApprovalGlyph.reenrolled.image
                    }
                    .font(.callout)
                } else {
                    Label {
                        Text(verbatim: heading)
                    } icon: {
                        ApprovalGlyph.added.image
                    }
                    .font(.callout.bold())
                }
                if let enrollsAs {
                    Text(verbatim: "Will enroll as \(enrollsAs)")
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
                Text(NewMemberCopy.endpointLine(endpointIDHex))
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
                        Text(NewMemberCopy.capabilityLine(nil))
                    } icon: {
                        ApprovalGlyph.noCapabilityKey.image
                    }
                    .font(.footnote)
                    .foregroundStyle(.primary)
                }
                if let readd {
                    Label {
                        Text(verbatim: NewMemberCopy.readdLine(readd.name, readd.change))
                    } icon: {
                        ApprovalGlyph.checkThisChange.image
                            .foregroundStyle(.orange)
                    }
                    .font(.footnote.bold())
                }
            }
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
        }
    }
}
