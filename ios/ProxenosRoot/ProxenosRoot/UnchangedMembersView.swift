// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The members a request keeps as they are, behind the review's count. The
/// review is a list of changes, so these stay one tap away. Read-only:
/// nothing here approves or edits.
struct UnchangedMembersView: View {
    let model: CeremonyModel

    var body: some View {
        Form { UnchangedMembersRows(model: model) }
            .navigationTitle(Text(verbatim: ApprovalShortCopy.unchangedMembers))
            .navigationBarTitleDisplayMode(.inline)
    }
}

/// The list's rows: each member's local name and identity line, and that it
/// holds no capability key where it holds none, in the approval rows'
/// typesetting language. A view of its own so a test can render it without
/// the Form.
struct UnchangedMembersRows: View {
    let model: CeremonyModel

    var body: some View {
        ForEach(model.diff?.unchanged ?? [], id: \.name) { member in
            VStack(alignment: .leading) {
                Text(model.displayName(member.name))
                Text(MemberRow.identityDetail(member.name))
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
                // As on a new member's row: a fact, not a warning.
                if member.capabilityPubkeyHex == nil {
                    Label {
                        Text(verbatim: ApprovalShortCopy.noCapabilityKey)
                    } icon: {
                        ApprovalGlyph.noCapabilityKey.image
                    }
                    .font(.footnote)
                }
            }
            .ownHeight()
        }
        .labelStyle(.reviewRow)
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }
}
