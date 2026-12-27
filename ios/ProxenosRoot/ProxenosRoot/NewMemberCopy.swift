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

    /// A new member's opening sentence when it is not a re-enrollment: a new
    /// machine, or, when it re-adds the endpoint of a removed member (the
    /// line below names that member), a re-added one, whatever its key.
    static func newMachineHeading(isReadd: Bool) -> String {
        isReadd
            ? "Re-added machine — endpoint matches a removed member"
            : "New machine — keys match no current member"
    }

    /// A new entry that re-adds the endpoint of a member that this request
    /// removes or an earlier one removed. The engine refuses neither, and
    /// the continuity marker shows only a member removed here whose
    /// endpoint and key both match.
    static func readdLine(_ removedMember: String, _ readd: MembershipDiff.Readd) -> String {
        let removal = readd.removedEarlier
            ? "which an earlier request removed" : "which this request removes"
        let opening = "Same endpoint as \(removedMember), \(removal). "
        switch readd.keyChange {
        case .dropped:
            return opening
                + "That member held a capability key; this one holds none, so the "
                + "key is dropped."
        case .replaced:
            return opening + "That member held a different capability key, so the key is replaced."
        case .added:
            return opening
                + "That member held no capability key; this one holds one, so a key "
                + "is added."
        case .unchanged:
            return opening + "Its capability key has not changed."
        }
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

/// How a re-added endpoint's capability key compares with the removed
/// member's. `unchanged` (the same key, or none on both sides) is told only
/// of a member removed earlier: of one that this request removes, the
/// continuity marker shows it as a re-enrollment.
enum ReaddKeyChange: Equatable {
    case dropped, replaced, added, unchanged
}
