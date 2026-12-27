// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The review's short lines (owed/release-readiness/t9/50; the operator's
/// wording of 2026-12-16). Each still states the fact a person approves;
/// the full explanation it shortens is in the change's detail
/// (`ChangeDetail`), where `NewMemberCopy`'s strings stand unchanged.
enum ApprovalShortCopy {
    static let oneApproval = "One approval covers the whole request."
    static let close = "Close without signing"
    static let reopen = "Review this request · From a file"
    static let fromAFile = "From a file"
    static let checkWithSender = "If you only expected a renewal, check with the sender first."
    static let nothingChanged =
        "Renew member certificates · members and relays stay the same"
    static let membersUnchanged = "Members and relays stay the same"

    static let addMachine = "Add machine"
    static let noCapabilityKey = "No capability key"

    static let removeMember = "Remove member"
    static let endpointChanged = "Endpoint changed"
    static let relayAuthorized = "Relay authorized"
    static let relayRemoved = "Relay removed"

    /// "From a file · epoch 4 → 5", or without the epochs on the loss path
    /// before one is typed.
    static func header(pendingEpoch: UInt64?) -> String {
        guard let next = pendingEpoch else { return fromAFile }
        return "\(fromAFile) · epoch \(next - 1) → \(next)"
    }

    /// The line for a request that changes no member and no relay. One that
    /// also replaces the grant set is not called a renewal.
    static func unchangedLine(_ grantDiff: GrantDiff?) -> String {
        grantDiff?.change == nil ? nothingChanged : membersUnchanged
    }

    /// An action line: what the change is about, then what happens to it.
    static func action(_ name: String, _ verb: String) -> String { "\(name) · \(verb)" }

    static func readdMachine(_ removedMember: String) -> String {
        "Re-add machine · endpoint matches \(removedMember)"
    }

    static func reenroll(_ member: String) -> String {
        "Re-enroll \(member) · same keys, new identity"
    }

    static func readdLine(_ removedMember: String, _ readd: MembershipDiff.Readd) -> String {
        let key: String
        switch readd.keyChange {
        case .dropped: key = "key dropped"
        case .replaced: key = "key replaced"
        case .added: key = "key added"
        case .unchanged: key = "key unchanged"
        }
        let removed = readd.removedEarlier ? "removed earlier" : "removed here"
        return "Same endpoint as \(removedMember), \(removed) · \(key)"
    }

    static func capabilityKey(isAddition: Bool) -> String {
        isAddition ? "Capability key added" : "Capability key replaced"
    }

    /// A relay whose address moved, or whose region alone did: the second
    /// must not be called an address change.
    static func relayMoved(_ change: MembershipDiff.RelayChange) -> String {
        change.old.url == change.new.url ? "Relay region changed" : "Relay address changed"
    }

    /// What VoiceOver reads on a change's Details control: the detail
    /// screen's own number, "Change 3 of 7".
    static func details(index: Int?, count: Int) -> String {
        guard let index else { return ApprovalGlyph.details.meaning }
        return "\(ApprovalGlyph.details.meaning), change \(index + 1) of \(count)"
    }

    static let viewUnchanged = "View unchanged"
    static let unchangedMembers = "Unchanged members"

    /// The typed local name in full: its field is one line and hides the
    /// end of a long one. Shown as given, because signing records it as
    /// given; nil for a blank one, which records no name.
    static func localName(_ typed: String) -> String? {
        typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? nil : "Local name: \(typed)"
    }

    static func nameInUse(_ bearer: MembershipDiff.PriorBearer) -> String {
        "Name “\(bearer.petname)” is already used by "
            + (bearer.isTombstone ? "retired" : "current")
            + " member \(MemberRow.identityDetail(bearer.uuid))"
    }
}

/// The warning beside a change a renewal would not carry: a relay, a
/// removed member, one that comes back after an earlier removal, an
/// endpoint or a capability key. A file request only,
/// which is every request today.
struct CheckWithSender: View {
    var body: some View {
        Label {
            Text(verbatim: ApprovalShortCopy.checkWithSender)
        } icon: {
            ApprovalGlyph.checkThisChange.image.foregroundStyle(.orange)
        }
        .font(.footnote.bold())
    }
}
