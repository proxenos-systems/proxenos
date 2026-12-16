// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// Every glyph the review draws, one case per meaning. Rows, the status
/// header and the icon guide take a glyph by value, so a row cannot show a
/// glyph the guide does not list without an edit here. A symbol with two
/// meanings is two cases, and the guide shows each with its own example.
/// No scanner enforces this: a row file could still call
/// `Image(systemName:)` with a literal, and review is what catches it.
enum ApprovalGlyph: CaseIterable {
    case signingBlocked
    case grantsRevoked
    case added
    case grantChanged
    case reenrolled
    case grantReissued
    case noCapabilityKey
    case relay
    case lanOnly
    case checkThisChange
    case nameAlreadyUsed
    case sign
    case recordsIntact
    case recordsLost
    case restoreCheck

    var symbolName: String {
        switch self {
        case .signingBlocked, .grantsRevoked: return "xmark.octagon.fill"
        case .added: return "plus.circle.fill"
        case .grantChanged: return "pencil.circle.fill"
        case .reenrolled, .grantReissued: return "arrow.triangle.2.circlepath"
        case .noCapabilityKey: return "key.slash"
        case .relay: return "antenna.radiowaves.left.and.right"
        case .lanOnly: return "antenna.radiowaves.left.and.right.slash"
        case .checkThisChange: return "exclamationmark.triangle.fill"
        case .nameAlreadyUsed: return "person.crop.circle.badge.questionmark"
        case .sign: return "signature"
        case .recordsIntact: return "checkmark.shield.fill"
        case .recordsLost: return "xmark.shield.fill"
        case .restoreCheck: return "exclamationmark.arrow.trianglehead.2.clockwise.rotate.90"
        }
    }

    var image: Image { Image(systemName: symbolName) }
}

/// The text markers in a row's leading column. They are drawn as text in
/// the row's own font, not as symbols, and the icon guide lists them
/// beside the glyphs.
enum ApprovalMarker: CaseIterable {
    case added
    case removed
    case changed
    case reissued

    var character: String {
        switch self {
        case .added: return "+"
        case .removed: return "−"
        case .changed: return "~"
        case .reissued: return "↻"
        }
    }
}
