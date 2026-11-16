// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The words the membership rows show for a member's keys: a new member's
/// row (the keyless plan's item 11, the operator's wording of 2026-11-14)
/// and an existing member's endpoint-change row (2026-11-15). A new
/// member's lines come from the request alone, so an imported request's row
/// says exactly what a composed one's does: whether it holds a capability
/// key and the key's short form when it does. The change row sets the
/// phone's recorded endpoint beside the requested one. Kept out of the view
/// so a quiet edit to what the approver reads fails a test.
enum NewMemberCopy {
    /// The no-key line. Interim, until seats enforce more for a member with
    /// no key; it states only what a missing key costs today, never that
    /// every request is impossible.
    static let noCapabilityKey =
        "No capability key. Other machines will refuse requests issued in this "
        + "member's name for their audit logs, model lists or inference. It can "
        + "still connect as a member and use granted access."

    /// A keyless entry that re-adds the endpoint of a removed member that
    /// held a capability key: the request drops that key with no refusal.
    static func keyDroppedLine(_ removedMember: String) -> String {
        "Same endpoint as \(removedMember), which this request removes. "
            + "That member held a capability key; this one holds none, so the "
            + "key is dropped."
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
