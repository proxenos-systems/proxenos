// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// DeviceIdentity conformance (gortyn/1.1, ADR 0030): the canonical-UUID
// grammar as BYTE checks, the frozen scalar rule against the committed
// UCD-derived fixture, the confirmation words against the committed list
// + derivation vectors (which pin the domain prefix), the petname bound,
// and allocation. The fixtures under PROXENOS_VECTORS_DIR are the
// cross-language contract — the embedded Swift tables conform to THEM.

import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

struct UUIDGrammar {
    /// The freeze-table rows mirrored: shape-only, version-nibble-agnostic,
    /// byte checks on the exact string.
    @Test func canonicalFormByteChecks() {
        // Accepted: nil, a fixture uuid, the Rust v3 vector's member.
        #expect(DeviceIdentity.isCanonicalDeviceUUID("00000000-0000-0000-0000-000000000000"))
        #expect(DeviceIdentity.isCanonicalDeviceUUID(fixtureUUID("dev-a")))
        #expect(
            DeviceIdentity.isCanonicalDeviceUUID("00000000-0000-4000-8000-00000000ec0a"))
        #expect(
            DeviceIdentity.isCanonicalDeviceUUID("123e4567-e89b-12d3-a456-426614174000"))

        // Refused: names, uppercase, compact, braced, URN, wrong hyphens,
        // wrong length, a non-hex byte.
        for bad in [
            "odin-dev",
            "123E4567-E89B-12D3-A456-426614174000",
            "123e4567e89b12d3a456426614174000",
            "{123e4567-e89b-12d3-a456-426614174000}",
            "urn:uuid:123e4567-e89b-12d3-a456-426614174000",
            "123e4567-e89b-12d3-a456-42661417400",
            "123e4567-e89b-12d3-a456-4266141740000",
            "123e4567_e89b_12d3_a456_426614174000",
            "123e4567-e89b-12d3-a456-42661417400g",
            "",
        ] {
            #expect(!DeviceIdentity.isCanonicalDeviceUUID(bad), "accepted \(bad)")
        }
    }
}

struct ScalarRuleConformance {
    private struct Fixture: Decodable {
        struct Range: Decodable {
            let start: String
            let end: String
        }
        let ranges: [Range]
    }

    /// FULL equivalence against the committed table: every Unicode scalar,
    /// refused iff inside a fixture range — the embedded Swift table
    /// conforms to the fixture, never to this platform's Unicode data.
    @Test(.enabled(if: vectorsDir != nil))
    func predicateMatchesTheCommittedTableOverEveryScalar() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let fixture = try JSONDecoder().decode(
            Fixture.self,
            from: Data(
                contentsOf: dir.appendingPathComponent("grant-v1-refused-scalars.json")))
        let refused: [(UInt32, UInt32)] = fixture.ranges.map {
            (UInt32($0.start, radix: 16)!, UInt32($0.end, radix: 16)!)
        }
        func fixtureRefuses(_ value: UInt32) -> Bool {
            refused.contains { $0.0 <= value && value <= $0.1 }
        }
        for value in UInt32(0)...0x10FFFF {
            // Surrogates are not Unicode scalars — unrepresentable in a
            // Swift String; skip exactly that gap.
            guard let scalar = Unicode.Scalar(value) else { continue }
            let allowed = DeviceIdentity.grantV1StringHasAllowedScalars(String(scalar))
            #expect(
                allowed == !fixtureRefuses(value),
                "scalar U+\(String(value, radix: 16, uppercase: true)) disagrees")
            if allowed == fixtureRefuses(value) { break }
        }
    }

    /// Ungated spot checks: one representative per refused family, plus
    /// the rule's deliberate SCOPE — a Cyrillic homoglyph is ALLOWED (the
    /// charset stays open; confusability is not this rule's business).
    @Test func spotChecks() {
        #expect(DeviceIdentity.grantV1StringHasAllowedScalars("odin-dev"))
        #expect(DeviceIdentity.grantV1StringHasAllowedScalars("café"))
        #expect(DeviceIdentity.grantV1StringHasAllowedScalars("\u{043E}din"))  // Cyrillic о
        #expect(!DeviceIdentity.grantV1StringHasAllowedScalars("a\u{0007}b"))  // Cc
        #expect(!DeviceIdentity.grantV1StringHasAllowedScalars("a\u{200B}b"))  // ZWSP
        #expect(!DeviceIdentity.grantV1StringHasAllowedScalars("a\u{2028}b"))
        #expect(!DeviceIdentity.grantV1StringHasAllowedScalars("a\u{00AD}b"))  // SHY
        #expect(!DeviceIdentity.grantV1StringHasAllowedScalars("a\u{E0041}b"))  // tag
    }
}

struct ConfirmationWordsConformance {
    private struct Fixture: Decodable {
        struct Vector: Decodable {
            let uuid: String
            let words: String
        }
        let domain_label: String
        let words: [String]
        let vectors: [Vector]
    }

    /// The embedded label + 256-word list match the committed fixture
    /// entry-by-entry, and the derivation vectors reproduce — which PINS
    /// the domain prefix: computing them without the label fails.
    @Test(.enabled(if: vectorsDir != nil))
    func labelListAndVectorsConform() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let fixture = try JSONDecoder().decode(
            Fixture.self,
            from: Data(
                contentsOf: dir.appendingPathComponent("confirmation-words-v1.json")))
        #expect(fixture.domain_label == DeviceIdentity.confirmationWordsDomainLabel)
        #expect(fixture.words.count == 256)
        #expect(fixture.words == DeviceIdentity.confirmationWordList)
        for vector in fixture.vectors {
            #expect(DeviceIdentity.confirmationWords(vector.uuid) == vector.words)
        }
    }

    /// Words exist ONLY for the canonical spelling — a re-cased or
    /// compact spelling gets nil, never silently different words.
    @Test func nonCanonicalSpellingsGetNoWords() {
        let uuid = "123e4567-e89b-12d3-a456-426614174000"
        #expect(DeviceIdentity.confirmationWords(uuid) != nil)
        #expect(DeviceIdentity.confirmationWords(uuid.uppercased()) == nil)
        #expect(
            DeviceIdentity.confirmationWords(
                uuid.replacingOccurrences(of: "-", with: "")) == nil)
        #expect(DeviceIdentity.confirmationWords("odin-dev") == nil)
    }
}

struct KeyBindingWordsConformance {
    private struct Fixture: Decodable {
        struct Vector: Decodable {
            let endpoint_id_hex: String
            let capability_pubkey_hex: String
            let words: String
        }
        let domain_label: String
        let vectors: [Vector]
    }

    /// The embedded label + the derivation vectors reproduce — including
    /// the fixture's SWAPPED-HALVES pair, which pins the concatenation
    /// order (endpoint first): a construction concatenating the other way
    /// would pass every symmetric vector and fail exactly those two.
    @Test(.enabled(if: vectorsDir != nil))
    func labelAndVectorsConform() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let fixture = try JSONDecoder().decode(
            Fixture.self,
            from: Data(
                contentsOf: dir.appendingPathComponent(
                    "confirmation-words-keybinding-v1.json")))
        #expect(fixture.domain_label == DeviceIdentity.keyBindingWordsDomainLabel)
        for vector in fixture.vectors {
            let endpoint = try #require(Data(hexString: vector.endpoint_id_hex))
            let capability = try #require(Data(hexString: vector.capability_pubkey_hex))
            #expect(
                DeviceIdentity.keyBindingWords(
                    endpointID: endpoint, capabilityPubkey: capability) == vector.words,
                "vector \(vector.endpoint_id_hex.prefix(8))…")
        }
    }

    /// Eight words (the 64-bit family — this rendering guards active key
    /// substitution), asymmetric under half-swapping, and `nil` for
    /// anything not exactly two 32-byte halves — never an empty-segment
    /// rendering that would invite confirming half an identity.
    @Test func shapeGuards() {
        let a = Data(repeating: 0x11, count: 32)
        let b = Data(repeating: 0x22, count: 32)
        let words = DeviceIdentity.keyBindingWords(endpointID: a, capabilityPubkey: b)
        #expect(words?.split(separator: "-").count == 8)
        #expect(
            words != DeviceIdentity.keyBindingWords(endpointID: b, capabilityPubkey: a))
        #expect(
            DeviceIdentity.keyBindingWords(endpointID: Data(), capabilityPubkey: b) == nil)
        #expect(
            DeviceIdentity.keyBindingWords(
                endpointID: a, capabilityPubkey: Data(repeating: 0, count: 31)) == nil)
    }
}

struct PetnameBound {
    @Test func acceptsOrdinaryNames() {
        #expect(DeviceIdentity.petnameError("odin") == nil)
        #expect(DeviceIdentity.petnameError("odin-old") == nil)
        #expect(DeviceIdentity.petnameError(String(repeating: "x", count: 64)) == nil)
    }

    @Test func refusesEmptyAfterTrim() {
        #expect(DeviceIdentity.petnameError("") != nil)
        #expect(DeviceIdentity.petnameError("   ") != nil)
        #expect(DeviceIdentity.petnameError("\t\n") != nil)
    }

    @Test func refusesBeyond64UTF8Bytes() {
        #expect(DeviceIdentity.petnameError(String(repeating: "x", count: 65)) != nil)
        // 22 three-byte scalars = 66 bytes despite 22 characters.
        #expect(DeviceIdentity.petnameError(String(repeating: "\u{2603}", count: 22)) != nil)
    }

    @Test func refusesTheFrozenScalarClass() {
        #expect(DeviceIdentity.petnameError("odin\u{0007}") != nil)
        #expect(DeviceIdentity.petnameError("od\u{200B}in") != nil)
    }
}

struct Allocation {
    /// Allocation mints canonical, RFC 9562 v4-stamped, distinct
    /// identities: the version nibble is `4` and the variant nibble is in
    /// [89ab] on every draw; 256 draws never collide.
    @Test func mintsCanonicalV4Identities() throws {
        var seen = Set<String>()
        for _ in 0..<256 {
            let uuid = try DeviceIdentity.allocateDeviceUUID(excluding: seen)
            #expect(DeviceIdentity.isCanonicalDeviceUUID(uuid))
            let bytes = Array(uuid.utf8)
            #expect(bytes[14] == UInt8(ascii: "4"), "version nibble")
            #expect("89ab".utf8.contains(bytes[19]), "variant nibble")
            #expect(seen.insert(uuid).inserted)
        }
    }
}
