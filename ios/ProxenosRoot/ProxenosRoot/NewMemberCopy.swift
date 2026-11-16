// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The words a new member's approval row adds (the keyless plan's item 11,
/// the operator's wording of 2026-11-14). They are derived from the request
/// alone, so an imported request's row says exactly what a composed one's
/// does: whether the member holds a capability key, the key's short form
/// when it does, and the endpoint's short form. Kept out of the view so a
/// quiet edit to what the approver reads fails a test.
enum NewMemberCopy {
    /// The no-key line. Interim, until seats enforce more for a member with
    /// no key; it states only what a missing key costs today, never that
    /// every request is impossible.
    static let noCapabilityKey =
        "No capability key. Other machines will refuse requests issued in this "
        + "member's name for their audit logs, model lists or inference. It can "
        + "still connect as a member and use granted access."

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
}
