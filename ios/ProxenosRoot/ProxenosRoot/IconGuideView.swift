// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The icon guide: every glyph and marker that the review and the main
/// screen's Renew button draw, with its meaning and an example. It only
/// explains; nothing here approves.
struct IconGuideView: View {
    var body: some View {
        Form { IconGuideRows() }
            .navigationTitle(Text(verbatim: "Icon guide"))
            .navigationBarTitleDisplayMode(.inline)
    }
}

/// The guide's rows, one per case of the two lists the review's rows take
/// their glyphs from. A view of its own so a test can render it without the
/// Form, which draws nothing off screen. The examples quote names, so the
/// rows take the approval rows' typesetting language.
struct IconGuideRows: View {
    var body: some View {
        Group {
            ForEach(ApprovalGlyph.allCases, id: \.self) { glyph in
                IconGuideRow(meaning: glyph.meaning, example: glyph.example) { glyph.image }
            }
            ForEach(ApprovalMarker.allCases, id: \.self) { marker in
                IconGuideRow(meaning: marker.meaning, example: marker.example) {
                    Text(verbatim: marker.character).font(.body.monospaced().bold())
                }
            }
        }
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }
}

/// One guide row. The glyph is hidden from VoiceOver: the meaning beside it
/// is what it says.
private struct IconGuideRow<Icon: View>: View {
    let meaning: String
    let example: String
    @ViewBuilder let icon: Icon
    /// One column for every glyph, so the meanings line up.
    @ScaledMetric(relativeTo: .body) private var iconWidth: CGFloat = 28

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            icon
                .frame(width: iconWidth)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(meaning)
                Text(verbatim: "e.g. \(example)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            .ownHeight()
        }
        .accessibilityElement(children: .combine)
    }
}

/// The way to the guide, on the review and in a change's detail.
struct IconGuideLink: View {
    var body: some View {
        NavigationLink {
            IconGuideView()
        } label: {
            Text(verbatim: "Icon guide")
        }
    }
}
