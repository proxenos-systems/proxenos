// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// A new member's approval row (the keyless plan's item 11): the operator's
// words of 2026-11-14, pinned so a quiet edit to what the approver reads
// fails here, and the row's key line derived from the request alone.

import Foundation
import Testing

@testable import ProxenosRoot

struct NewMemberCopyTests {
    private static let key = "1a2b3c4d5e6f7a8b" + String(repeating: "c1", count: 24)
    private static let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)

    @Test func theLinesReadAsRuled() {
        #expect(
            NewMemberCopy.capabilityLine(Self.key) == "Capability key 1a2b3c4d5e6f7a8b…")
        #expect(
            NewMemberCopy.capabilityLine(nil)
                == "No capability key. Other machines will refuse requests issued in "
                + "this member's name for their audit logs, model lists or inference. "
                + "It can still connect as a member and use granted access.")
        #expect(NewMemberCopy.endpointLine(Self.endpoint) == "endpoint 0123456789abcdef…")
    }

    /// An endpoint-change row shows 16 hex characters on each side, so a
    /// keyless member (which renders no key-binding words) is not reviewed
    /// on 32 bits.
    @Test func anEndpointChangeShowsSixteenEachSide() {
        let new = "fedcba9876543210" + String(repeating: "44", count: 24)
        #expect(
            NewMemberCopy.endpointChangeLine(old: Self.endpoint, new: new)
                == "0123456789abcdef… → fedcba9876543210…")
    }

    /// The other composers spell a keyless member as the empty string; the
    /// row reads it as no key, never as a key with no characters.
    @Test func anEmptyKeyReadsAsNoKey() {
        #expect(NewMemberCopy.capabilityLine("") == NewMemberCopy.noCapabilityKey)
    }

    /// The short form is the key as carried: no case change, as the
    /// "capability key added" row renders it.
    @Test func theShortFormKeepsTheCarriedCase() {
        let upper = "ABCDEF0123456789" + String(repeating: "C1", count: 24)
        #expect(NewMemberCopy.capabilityLine(upper) == "Capability key ABCDEF0123456789…")
    }

    /// An imported request's new member reaches the row through the
    /// standing decoder and diff, and its row carries the key's short form
    /// and the 16-character endpoint.
    @Test func anImportedKeyedMemberShowsItsKey() throws {
        let json =
            #"{"version": 5, "ceremony_id": "c-row", "installed_epoch": 0, "#
            + #""grants": {"op": "none"}, "existing": [], "relays": [], "new": ["#
            + #"{"endpoint_id": ""# + Self.endpoint + #"", "#
            + #""capability_pubkey": ""# + Self.key + #"", "proposed_petname": "relay"}]}"#
        let request = try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
        let row = try #require(Self.diff(new: request.new).newMembers.first)
        #expect(NewMemberCopy.capabilityLine(row.capabilityPubkeyHex)
            == "Capability key 1a2b3c4d5e6f7a8b…")
        #expect(NewMemberCopy.endpointLine(row.endpointIDHex) == "endpoint 0123456789abcdef…")
    }

    /// The row says "no capability key" exactly when the member carries
    /// none: a keyed and a keyless member in one request read differently.
    @Test func keyedAndKeylessMembersReadDifferently() throws {
        let other = String(repeating: "33", count: 32)
        let diff = Self.diff(new: [
            .init(endpointIDHex: Self.endpoint, capabilityPubkeyHex: Self.key),
            .init(endpointIDHex: other),
        ])
        let lines = diff.newMembers.map { NewMemberCopy.capabilityLine($0.capabilityPubkeyHex) }
        #expect(lines == ["Capability key 1a2b3c4d5e6f7a8b…", NewMemberCopy.noCapabilityKey])
    }

    private static func diff(new: [CeremonyRequest.New]) -> MembershipDiff {
        MembershipDiff.compute(
            baseline: [], baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [], existing: [], new: new, requestedRelays: [])
    }
}
