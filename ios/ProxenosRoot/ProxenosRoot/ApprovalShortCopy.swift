// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// Where the request under review came from.
enum RequestOrigin {
    case file, thisPhone

    var words: String {
        switch self {
        case .file: return "From a file"
        case .thisPhone: return "Prepared here"
        }
    }
}

/// The review's short lines (owed/release-readiness/t9/50; the operator's
/// wording of 2026-12-16). Each still states the fact a person approves;
/// the full explanation it shortens is in the change's detail
/// (`ChangeDetail`), where `NewMemberCopy`'s strings stand unchanged.
enum ApprovalShortCopy {
    static let oneApproval = "One approval covers the whole request."
    static let close = "Close without signing"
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

    static let renew = "Renew certificates"
    static let renewExplanation =
        "Signs this phone's last list again, with the same machines and relays. "
        + "Grants keep their own end dates."

    static func reopen(_ origin: RequestOrigin) -> String {
        "Review this request · \(origin.words)"
    }

    /// "From a file · epoch 4 → 5", or without the epochs on the loss path
    /// before one is typed.
    static func header(_ origin: RequestOrigin, pendingEpoch: UInt64?) -> String {
        guard let next = pendingEpoch else { return origin.words }
        return "\(origin.words) · epoch \(next - 1) → \(next)"
    }

    /// A list can be signed and never reach a machine: the next one does not
    /// wait for it.
    static func replaces(_ epoch: UInt64) -> String {
        "This makes list \(epoch). Your machines need only the newest list. It does not matter "
            + "if list \(epoch - 1) never reached them."
    }

    /// The same is not true for a grant set: a request made here brings none.
    static func grantSet(_ file: String, list: UInt64) -> String {
        "With list \(list) you also signed a new grant set, \(file). The new list does not contain "
            + "it. If your machines never got that file, put it on one of them too."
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

    /// The member that last held a value which an entry now carries.
    static func match(
        _ name: String, _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot
    ) -> String {
        switch (slot, holder.slot) {
        case (.endpoint, .endpoint): return "Same endpoint as \(name)"
        case (.capabilityKey, .capabilityKey): return "Same capability key as \(name)"
        case (.endpoint, .capabilityKey): return "Endpoint is the capability key of \(name)"
        case (.capabilityKey, .endpoint): return "Capability key is the endpoint of \(name)"
        }
    }

    static func holderLine(
        _ name: String, _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot,
        key: ReaddKeyChange? = nil
    ) -> String {
        let standing: String
        switch holder.standing {
        case .removedHere: standing = "removed here"
        case .changedHere: standing = "changed here"
        case .removedEarlier: standing = "removed earlier"
        case .changedEarlier: standing = "changed earlier"
        }
        let line = "\(match(name, holder, in: slot)), \(standing)"
        switch key {
        case nil: return line
        case .dropped: return "\(line) · key dropped"
        case .replaced: return "\(line) · key replaced"
        case .added: return "\(line) · key added"
        case .unchanged: return "\(line) · key unchanged"
        }
    }

    /// A value that the member itself held last, in this slot or the other.
    static func ownLine(
        _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot
    ) -> String {
        switch (slot, holder.slot) {
        case (.endpoint, .endpoint): return "This member held this endpoint before"
        case (.capabilityKey, .capabilityKey): return "This member held this capability key before"
        case (.endpoint, .capabilityKey):
            return "This endpoint was this member's capability key before"
        case (.capabilityKey, .endpoint):
            return "This capability key was this member's endpoint before"
        }
    }

    static func gapLine(_ gap: MembershipDiff.RecordGap) -> String {
        switch gap {
        case .noMemberList: return "No member list on this phone to compare keys with"
        case .before(let epoch): return "Keys given up before epoch \(epoch) are not on record"
        }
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
/// removed member, a new one with a key that a member gave up earlier, an
/// endpoint or a capability key. Only a request from a file shows it
/// (`warnsOfSender`): one made on this phone has no sender.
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
