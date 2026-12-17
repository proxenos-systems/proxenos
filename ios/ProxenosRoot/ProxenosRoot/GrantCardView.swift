// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// One grant card: the canonical rows from the view-model, styled by
/// emphasis — the dynamic-pointer row deliberately unlike any list row,
/// the `ANY …` badges amber. A view of its own (gortyn/6.3) so the rows the
/// approver reads can be rendered outside the approval form, for the
/// record's screenshots; `GrantChangeCard` builds the `GrantCard`.
struct GrantCardView: View {
    let card: GrantCard
    let marker: ApprovalMarker
    let color: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: marker.character)
                .font(.body.monospaced().bold())
                .foregroundStyle(color)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(card.rows.enumerated()), id: \.offset) { _, row in
                    GrantCardRowView(row: row)
                }
            }
            .ownHeight()
        }
    }
}

/// A REISSUED pair (gortyn/phase-6 decision 11): the new record's card,
/// then its `old → new` id, window and budget rows.
struct ReissuedCardView: View {
    let card: GrantCard
    let fieldChanges: [GrantDiff.FieldChange]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            GrantCardView(card: card, marker: .reissued, color: .blue)
            ForEach(fieldChanges, id: \.field) { fieldChange in
                Text(verbatim: "\(fieldChange.field): \(fieldChange.old) → \(fieldChange.new)")
                    .font(.footnote.monospaced())
                    .foregroundStyle(.blue)
            }
        }
    }
}

/// One grant change as its card, the same on the review and in its detail:
/// the marker and colour of its section, and for a pair or an edit the
/// `old → new` rows under it. Named from this phone's baseline.
struct GrantChangeCard: View {
    let model: CeremonyModel
    let change: ApprovalChange
    let set: GrantDiff.SetChange

    var body: some View {
        switch change {
        case .grantRevoked(let record):
            GrantCardView(card: card(record, newUsers: []), marker: .removed, color: .red)
        case .grantReissued(let row):
            // One card per pair (decision 11): the new record in full,
            // then the old → new id, window and budget.
            ReissuedCardView(
                card: card(row.new, previouslyRevokedAtSeq: row.previouslyRevokedAtSeq),
                fieldChanges: row.fieldChanges)
        case .grantAdded(let row):
            GrantCardView(
                card: card(row.record, previouslyRevokedAtSeq: row.previouslyRevokedAtSeq),
                marker: .added, color: .green)
        case .grantChanged(let row):
            VStack(alignment: .leading, spacing: 4) {
                GrantCardView(card: card(row.new), marker: .changed, color: .orange)
                ForEach(row.fieldChanges, id: \.field) { fieldChange in
                    Text(
                        verbatim: "\(fieldChange.field): \(fieldChange.old) → "
                            + "\(fieldChange.new)")
                    .font(.footnote.monospaced())
                    .foregroundStyle(.orange)
                }
            }
        case .newMember, .removedMember, .endpoint, .capabilityKey, .relayAdded, .relayRemoved,
            .relayMoved:
            EmptyView()
        }
    }

    private func card(
        _ record: GrantBaselineRecord, newUsers: Set<String>? = nil,
        previouslyRevokedAtSeq: UInt64? = nil
    ) -> GrantCard {
        let effective = model.baseline ?? model.recoveredBaseline
        return GrantCard(
            record: record,
            naming: GrantNaming(petnames: effective?.petnames ?? [:]),
            isNewUser: (newUsers ?? set.newUserIdentifiers).contains(record.subjectUser),
            previouslyRevokedAtSeq: previouslyRevokedAtSeq)
    }
}

/// The section header a grant change stands under on the review, repeated
/// in its detail so the detail says in words what happens to the grant.
struct GrantChangeHeader: View {
    let change: ApprovalChange
    let set: GrantDiff.SetChange

    var body: some View {
        switch change {
        case .grantRevoked:
            GrantSectionHeader(
                text: GrantDiff.revokedHeader(set.revoked.count),
                glyph: .grantsRevoked, tint: .red)
        case .grantReissued:
            GrantSectionHeader(
                text: GrantDiff.reissuedHeader(set.reissued.count),
                glyph: .grantReissued, tint: .blue)
        case .grantAdded:
            GrantSectionHeader(
                text: GrantDiff.addedHeader(set.added.count), glyph: .added, tint: .green)
        case .grantChanged:
            GrantSectionHeader(
                text: GrantDiff.changedHeader(set.changed.count),
                glyph: .grantChanged, tint: .orange)
        case .newMember, .removedMember, .endpoint, .capabilityKey, .relayAdded, .relayRemoved,
            .relayMoved:
            EmptyView()
        }
    }
}

struct GrantCardRowView: View {
    let row: GrantCard.Row

    var body: some View {
        switch row.emphasis {
        case .plain:
            Text(verbatim: "\(row.label): \(row.value)").font(.footnote)
        case .monospace:
            Text(verbatim: "\(row.label): \(row.value)").font(.footnote.monospaced())
        case .monospaceNonASCII:
            // The verbatim value stays readable; every non-ASCII scalar
            // is painted the alarm color so the unusual characters are
            // visible IN PLACE (the exact-scalars warning row follows).
            Text(Self.highlightingNonASCII(row.value, prefix: "\(row.label): "))
                .font(.footnote.monospaced())
        case .badge:
            Text(row.value)
                .font(.caption.bold())
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.blue.opacity(0.15)))
        case .anyBadge:
            Text(row.value)
                .font(.caption.bold())
                .foregroundStyle(.orange)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.orange.opacity(0.15)))
        case .dynamicPointer:
            Text(row.value)
                .font(.footnote.bold())
                .foregroundStyle(.purple)
                .padding(6)
                .background(
                    RoundedRectangle(cornerRadius: 6).fill(Color.purple.opacity(0.12)))
        case .warning:
            Label {
                Text(row.value).font(.footnote.bold())
            } icon: {
                ApprovalGlyph.checkThisChange.image
                    .foregroundStyle(.orange)
            }
        case .fingerprint:
            // Each chunk is one unbreakable Text: the line wraps between
            // chunks, and the gaps are layout, never a drawn character.
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(verbatim: "\(row.label):").font(.footnote.monospaced())
                ChunkFlow(spacing: 5) {
                    ForEach(
                        Array(GrantCard.fingerprintChunks(row.value).enumerated()),
                        id: \.offset
                    ) { _, chunk in
                        Text(chunk)
                            .font(.footnote.monospaced())
                            .lineLimit(1)
                            .fixedSize()
                    }
                }
            }
        }
    }

    /// The verbatim value with every non-ASCII scalar in the alarm
    /// color — the characters stay in place, the color says exactly
    /// which ones are unusual.
    private static func highlightingNonASCII(_ value: String, prefix: String) -> AttributedString {
        var result = AttributedString(prefix)
        for scalar in value.unicodeScalars {
            var piece = AttributedString(String(scalar))
            if !(0x20...0x7E).contains(scalar.value) {
                piece.foregroundColor = .red
            }
            result += piece
        }
        return result
    }
}

/// Left-to-right flow that wraps only BETWEEN its children, each placed at
/// its own ideal size: a fingerprint chunk is never split, so no line break
/// (and no hyphen iOS would draw at one) can fall inside it.
struct ChunkFlow: Layout {
    var spacing: CGFloat = 5
    var lineSpacing: CGFloat = 2

    /// Each child's origin and the whole extent, for a given width.
    private func arrange(_ sizes: [CGSize], width: CGFloat) -> (origins: [CGPoint], size: CGSize) {
        var origins: [CGPoint] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var lineHeight: CGFloat = 0
        var widest: CGFloat = 0
        for size in sizes {
            if x > 0, x + spacing + size.width > width {
                y += lineHeight + lineSpacing
                x = 0
                lineHeight = 0
            }
            if x > 0 { x += spacing }
            origins.append(CGPoint(x: x, y: y))
            x += size.width
            lineHeight = max(lineHeight, size.height)
            widest = max(widest, x)
        }
        return (origins, CGSize(width: widest, height: y + lineHeight))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(
            subviews.map { $0.sizeThatFits(.unspecified) },
            width: proposal.width ?? .infinity
        ).size
    }

    func placeSubviews(
        in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
    ) {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let origins = arrange(sizes, width: bounds.width).origins
        for (index, subview) in subviews.enumerated() {
            subview.place(
                at: CGPoint(x: bounds.minX + origins[index].x, y: bounds.minY + origins[index].y),
                proposal: ProposedViewSize(sizes[index]))
        }
    }
}
