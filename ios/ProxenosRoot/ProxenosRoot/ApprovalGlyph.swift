// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// Every glyph the review and the main screen's two buttons for a request made
/// here draw, one case per meaning. Rows, the status header, those buttons and
/// the icon guide take
/// a glyph by value, so a row cannot show a glyph the guide does not list
/// without an edit here. A symbol with two meanings is two cases, and the
/// guide shows each with its own example. No scanner enforces this: a row
/// file could still call `Image(systemName:)` with a literal, and review is
/// what catches it.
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
    case details
    case sign
    case addMachine
    case renew
    case recordsIntact
    case recordsRecovered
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
        case .checkThisChange, .recordsRecovered: return "exclamationmark.triangle.fill"
        case .nameAlreadyUsed: return "person.crop.circle.badge.questionmark"
        case .details: return "info.circle"
        case .sign: return "signature"
        case .addMachine: return "laptopcomputer"
        case .renew: return "calendar.badge.clock"
        case .recordsIntact: return "checkmark.shield.fill"
        case .recordsLost: return "xmark.shield.fill"
        case .restoreCheck: return "exclamationmark.arrow.trianglehead.2.clockwise.rotate.90"
        }
    }

    var image: Image { Image(systemName: symbolName) }

    /// What the glyph says, in the icon guide's words.
    var meaning: String {
        switch self {
        case .signingBlocked: return "Signing blocked"
        case .grantsRevoked: return "Grants revoked"
        case .added: return "Machine or grant added"
        case .grantChanged: return "Grant changed"
        case .reenrolled: return "Re-enrolled with a new identity"
        case .grantReissued: return "Grant reissued"
        case .noCapabilityKey: return "No capability key"
        case .relay: return "Relay"
        case .lanOnly: return "LAN only"
        case .checkThisChange: return "Check this change"
        case .nameAlreadyUsed: return "Local name already used"
        case .details: return "Details"
        case .sign: return "Sign the whole request"
        case .addMachine: return AddMachineCopy.title
        case .renew: return ApprovalShortCopy.renew
        case .recordsIntact: return "Records intact"
        case .recordsRecovered: return "Records recovered"
        case .recordsLost: return "Records lost or unreadable"
        case .restoreCheck: return "Restored from a backup?"
        }
    }

    /// Where the approver meets the glyph: the text beside it on the
    /// review, with sample names, or the place it stands.
    var example: String {
        switch self {
        case .signingBlocked: return "a refusal banner"
        case .grantsRevoked: return GrantDiff.revokedHeader(1)
        case .added: return ApprovalShortCopy.addMachine
        case .grantChanged: return GrantDiff.changedHeader(1)
        case .reenrolled: return ApprovalShortCopy.reenroll("workstation")
        case .grantReissued: return GrantDiff.reissuedHeader(1)
        case .noCapabilityKey: return "a relay's coordinator"
        case .relay:
            return ApprovalShortCopy.action("relay-1", ApprovalShortCopy.relayAuthorized)
        case .lanOnly: return "LAN-only — no relays authorized by this ceremony"
        case .checkThisChange:
            return ApprovalShortCopy.holderLine(
                "workstation",
                .init(uuid: "", lastPetname: nil, standing: .removedHere, slot: .endpoint),
                in: .endpoint, key: .dropped)
        case .nameAlreadyUsed: return "Name “workstation” is already used"
        case .details: return "the button beside a change"
        case .sign: return GrantDiff.approveTitle(epoch: 5, diff: nil)
        case .addMachine, .renew: return "the button on the main screen"
        case .recordsIntact: return "Baseline intact"
        case .recordsRecovered: return "Baseline recovered"
        case .recordsLost: return "Baseline lost"
        case .restoreCheck: return "the banner above the baseline"
        }
    }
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

    /// What the marker says, in the icon guide's words.
    var meaning: String {
        switch self {
        case .added: return "Added"
        case .removed: return "Removed"
        case .changed: return "Changed"
        case .reissued: return "Grant reissued"
        }
    }

    /// The text beside the marker on the review, with a sample name.
    var example: String {
        switch self {
        case .added:
            return ApprovalShortCopy.action(
                "workstation", ApprovalShortCopy.capabilityKey(isAddition: true))
        case .removed:
            return ApprovalShortCopy.action("workstation", ApprovalShortCopy.removeMember)
        case .changed:
            return ApprovalShortCopy.action("workstation", ApprovalShortCopy.endpointChanged)
        case .reissued: return GrantDiff.reissuedHeader(1)
        }
    }
}
