// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The words the membership rows show for a member's keys: a new member's
/// row (the keyless plan's item 11, the operator's wording of 2026-11-14, the
/// no-key line of 2026-12-26) and an existing member's
/// endpoint-change row (2026-11-15). A new
/// member's lines come from the request alone, so an imported request's row
/// says exactly what a composed one's does: whether it holds a capability
/// key and the key's short form when it does. The change row sets the
/// phone's recorded endpoint beside the requested one. Kept out of the view
/// so a quiet edit to what the approver reads fails a test.
enum NewMemberCopy {
    /// The no-key line, as the operator approved it on 2026-12-26. It says the
    /// seats' rule for such a member (`invariants.md`, "A member with no
    /// capability key coordinates and does nothing else").
    static let noCapabilityKey =
        "No capability key. This member can only coordinate. Other machines "
        + "refuse its other connections and any request issued in its name."

    /// A new member's opening sentence when it is not a re-enrollment. It
    /// says that the keys match no current member only when this phone has
    /// compared them with its member list and found none.
    static func newMachineHeading(
        _ row: MembershipDiff.NewRow, gap: MembershipDiff.RecordGap?
    ) -> String {
        if row.readd != nil { return "Re-added machine — endpoint matches a removed member" }
        if !(row.endpointHolders + row.capabilityKeyHolders).isEmpty {
            return "New machine — a key matches a current or earlier member"
        }
        return gap == .noMemberList
            ? "New machine — this phone has no member list to compare its keys with"
            : "New machine — keys match no current member"
    }

    /// The member that last held a value which an entry now carries, what
    /// became of the value there and, for a new entry's endpoint, how the
    /// capability key compares. The engine refuses none of it.
    static func holderLine(
        _ name: String, _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot,
        key: ReaddKeyChange? = nil
    ) -> String {
        let standing: String
        switch holder.standing {
        case .removedHere: standing = "which this request removes"
        case .changedHere: standing = "which gives it up in this request"
        case .removedEarlier: standing = "which an earlier request removed"
        case .changedEarlier: standing = "which gave it up in an earlier request"
        }
        let opening = "\(ApprovalShortCopy.match(name, holder, in: slot)), \(standing)."
        switch key {
        case nil:
            return opening
        case .dropped:
            return opening
                + " That member held a capability key; this one holds none, so the "
                + "key is dropped."
        case .replaced:
            return opening
                + " That member held a different capability key, so the key is replaced."
        case .added:
            return opening
                + " That member held no capability key with this endpoint. This machine "
                + "holds one, so a key is added."
        case .unchanged:
            return opening
                + (holder.standing == .removedHere || holder.standing == .removedEarlier
                    ? " Its capability key has not changed."
                    : " Compared with what that member held, the capability key has not changed.")
        }
    }

    static let noOtherSince = "No other member has held it since."

    /// A member that takes back a value it held itself. `alone`: nothing else
    /// is said of who held it.
    static func ownLine(
        _ holder: MembershipDiff.Holder, in slot: MembershipDiff.KeySlot, alone: Bool
    ) -> String {
        "\(ApprovalShortCopy.ownLine(holder, in: slot))."
            + (alone ? " \(noOtherSince)" : "")
    }

    /// What this phone cannot compare a new key with. Without a member list a
    /// new machine's opening sentence says it.
    static func gapLine(_ gap: MembershipDiff.RecordGap) -> String? {
        guard case .before(let epoch) = gap else { return nil }
        return "Keys that members gave up before epoch \(epoch) are not in this "
            + "phone's record, so one of those would not be named here."
    }

    /// The capability line: the key's first 16 hex characters as carried,
    /// the way the "capability key added" row renders a key, or the no-key
    /// line when the request carries none. An empty string is no key: it is
    /// the other composers' spelling of absence.
    static func capabilityLine(_ capabilityPubkeyHex: String?) -> String {
        guard let hex = capabilityPubkeyHex, !hex.isEmpty else { return noCapabilityKey }
        return "Capability key \(hex.prefix(16))…"
    }

    /// The endpoint line: 16 hex characters (64 bits), up from 8, so a
    /// composer cannot cheaply grind a look-alike endpoint for the row.
    static func endpointLine(_ endpointIDHex: String) -> String {
        "endpoint \(endpointIDHex.prefix(16))…"
    }

    /// An existing member's endpoint-change row: 16 hex characters on each
    /// side, keyed or not (the operator, 2026-11-15). A member with no
    /// capability key renders no key-binding words, so for it these
    /// characters are the row's only comparison.
    static func endpointChangeLine(old: String, new: String) -> String {
        "\(old.prefix(16))… → \(new.prefix(16))…"
    }
}

/// How a returning endpoint's capability key compares with the one its last
/// holder had, when at least one of the two is there. `unchanged` is not told
/// of a member that this request removes, unless another member is named too:
/// the continuity marker shows that one as a re-enrollment.
enum ReaddKeyChange: Equatable {
    case dropped, replaced, added, unchanged
}
