// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation
import Security

/// Device-identity primitives (gortyn/1.1, ADR 0030) — the Swift half of
/// the cross-language contracts `proxenos-mesh-cert` owns. Every table and
/// rule here conforms to a COMMITTED fixture under
/// `crates/proxenos-mesh-cert/tests/vectors/`, checked entry-by-entry by
/// the conformance tests; the fixture is the contract, never this file's
/// or the Rust crate's private idea of it.
enum DeviceIdentity {

    // MARK: - The canonical device-UUID grammar (ADR 0030 decision 1)

    /// Whether `value` is the canonical device-UUID string: exactly 36
    /// bytes — 32 lowercase ASCII hex digits plus `-` at byte offsets
    /// 8/13/18/23 (the 8-4-4-4-12 grouping). Shape-only, deliberately
    /// version-nibble-agnostic; the nil UUID passes. BYTE checks on the
    /// exact string per the contract: no normalization, no case folding,
    /// and never a round-trip through a platform UUID type (a lenient
    /// parser plus re-render silently accepts non-canonical spellings —
    /// exactly the class this refuses).
    static func isCanonicalDeviceUUID(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        guard bytes.count == 36 else { return false }
        for (index, byte) in bytes.enumerated() {
            if index == 8 || index == 13 || index == 18 || index == 23 {
                guard byte == UInt8(ascii: "-") else { return false }
            } else {
                let digit = (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(byte)
                let hex = (UInt8(ascii: "a")...UInt8(ascii: "f")).contains(byte)
                guard digit || hex else { return false }
            }
        }
        return true
    }

    // MARK: - The frozen grant-v1 scalar rule

    /// The refused-scalar ranges: Unicode 17.0 `Cc ∪ Cf ∪
    /// Default_Ignorable_Code_Point` (unassigned DICP included) plus
    /// U+2028/U+2029 — FROZEN; the machine-readable contract is
    /// `grant-v1-refused-scalars.json` and the conformance test compares
    /// this table against it range-by-range. Iterate Unicode SCALARS,
    /// never grapheme clusters, and apply no normalization first.
    private static let refusedScalarRanges: [(UInt32, UInt32)] = [
        (0x0000, 0x001F), (0x007F, 0x009F), (0x00AD, 0x00AD),
        (0x034F, 0x034F), (0x0600, 0x0605), (0x061C, 0x061C),
        (0x06DD, 0x06DD), (0x070F, 0x070F), (0x0890, 0x0891),
        (0x08E2, 0x08E2), (0x115F, 0x1160), (0x17B4, 0x17B5),
        (0x180B, 0x180F), (0x200B, 0x200F), (0x2028, 0x202E),
        (0x2060, 0x206F), (0x3164, 0x3164), (0xFE00, 0xFE0F),
        (0xFEFF, 0xFEFF), (0xFFA0, 0xFFA0), (0xFFF0, 0xFFFB),
        (0x110BD, 0x110BD), (0x110CD, 0x110CD), (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3), (0x1D173, 0x1D17A), (0xE0000, 0xE0FFF),
    ]

    /// Whether every Unicode scalar in `value` is allowed in a grant-v1
    /// string field (the frozen renderability rule; a character rule ONLY —
    /// emptiness/length/confusability are the caller's).
    static func grantV1StringHasAllowedScalars(_ value: String) -> Bool {
        for scalar in value.unicodeScalars {
            for (start, end) in refusedScalarRanges
            where (start...end).contains(scalar.value) {
                return false
            }
        }
        return true
    }

    // MARK: - The proposed-petname bound (ADR 0030 decision 6)

    /// The petname bound the composer already enforced and this phone
    /// re-checks authoritatively at accept: non-empty after trim, at most
    /// 64 UTF-8 bytes, every scalar passing the frozen rule. Returns the
    /// refusal reason; `nil` = acceptable. Validated AS GIVEN — no
    /// normalization; the value renders as an editable untrusted proposal.
    static func petnameError(_ petname: String) -> String? {
        if petname.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "empty after trim"
        }
        if petname.utf8.count > 64 {
            return "longer than 64 UTF-8 bytes"
        }
        if !grantV1StringHasAllowedScalars(petname) {
            return "carries a scalar the frozen grant-v1 renderability rule refuses"
        }
        return nil
    }

    // MARK: - Confirmation words (ADR 0030 decision 4, as amended)

    /// The hash-domain label: the digest input is `LABEL || uuid_ascii`,
    /// never the bare UUID — a future second rendering is a NEW label
    /// (words-v2), not a silent construction change. The trailing NUL is
    /// part of the label. Pinned against the fixture's `domain_label`.
    static let confirmationWordsDomainLabel = "proxenos-confirmation-words-uuid-v1\u{0}"

    /// The fixed 256-word list (the humanhash `DEFAULT_WORDLIST`,
    /// public domain) — version-independent shared data, FROZEN whole;
    /// the committed contract is `confirmation-words-v1.json` and the
    /// conformance test compares entry-by-entry plus the derivation
    /// vectors (which pin the domain prefix).
    static let confirmationWordList: [String] = [
        "ack", "alabama", "alanine", "alaska", "alpha", "angel",
        "apart", "april", "arizona", "arkansas", "artist", "asparagus",
        "aspen", "august", "autumn", "avocado", "bacon", "bakerloo",
        "batman", "beer", "berlin", "beryllium", "black", "blossom",
        "blue", "bluebird", "bravo", "bulldog", "burger", "butter",
        "california", "carbon", "cardinal", "carolina", "carpet", "cat",
        "ceiling", "charlie", "chicken", "coffee", "cola", "cold",
        "colorado", "comet", "connecticut", "crazy", "cup", "dakota",
        "december", "delaware", "delta", "diet", "don", "double",
        "early", "earth", "east", "echo", "edward", "eight",
        "eighteen", "eleven", "emma", "enemy", "equal", "failed",
        "fanta", "fifteen", "fillet", "finch", "fish", "five",
        "fix", "floor", "florida", "football", "four", "fourteen",
        "foxtrot", "freddie", "friend", "fruit", "gee", "georgia",
        "glucose", "golf", "green", "grey", "hamper", "happy",
        "harry", "hawaii", "helium", "high", "hot", "hotel",
        "hydrogen", "idaho", "illinois", "india", "indigo", "ink",
        "iowa", "island", "item", "jersey", "jig", "johnny",
        "juliet", "july", "jupiter", "kansas", "kentucky", "kilo",
        "king", "kitten", "lactose", "lake", "lamp", "lemon",
        "leopard", "lima", "lion", "lithium", "london", "louisiana",
        "low", "magazine", "magnesium", "maine", "mango", "march",
        "mars", "maryland", "massachusetts", "may", "mexico", "michigan",
        "mike", "minnesota", "mirror", "mississippi", "missouri", "mobile",
        "mockingbird", "monkey", "montana", "moon", "mountain", "muppet",
        "music", "nebraska", "neptune", "network", "nevada", "nine",
        "nineteen", "nitrogen", "north", "november", "nuts", "october",
        "ohio", "oklahoma", "one", "orange", "oranges", "oregon",
        "oscar", "oven", "oxygen", "papa", "paris", "pasta",
        "pennsylvania", "pip", "pizza", "pluto", "potato", "princess",
        "purple", "quebec", "queen", "quiet", "red", "river",
        "robert", "robin", "romeo", "rugby", "sad", "salami",
        "saturn", "september", "seven", "seventeen", "shade", "sierra",
        "single", "sink", "six", "sixteen", "skylark", "snake",
        "social", "sodium", "solar", "south", "spaghetti", "speaker",
        "spring", "stairway", "steak", "stream", "summer", "sweet",
        "table", "tango", "ten", "tennessee", "tennis", "texas",
        "thirteen", "three", "timing", "triple", "twelve", "twenty",
        "two", "uncle", "undress", "uniform", "uranus", "utah",
        "vegan", "venus", "vermont", "victor", "video", "violet",
        "virginia", "washington", "west", "whiskey", "white", "william",
        "winner", "winter", "wisconsin", "wolfram", "wyoming", "xray",
        "yankee", "yellow", "zebra", "zulu",
    ]

    /// Where a word rendering's PREIMAGE came from — the axis the ≥64-bit
    /// policy dispatches on (gortyn/1.1 Chunk E).
    enum WordPreimageOrigin {
        /// An identifier this phone's own records already hold (a device
        /// uuid in the baseline): the adversary cannot choose it, so the
        /// 4-word family (32 bits) suffices for a cross-surface read.
        case baselineHeld
        /// Material the composer carried into the ceremony (key pairs
        /// today; a recipe hash when phase 3 adopts one): a
        /// composer-authored preimage makes a 32-bit rendering GRINDABLE
        /// (keypairs re-drawn until the words collide), so this origin
        /// must render ≥ 64 bits — the 8-word family.
        case composerCarried
    }

    /// The word-family policy, applied at the one place words are drawn
    /// from a digest: `baselineHeld` consumes 4 digest bytes,
    /// `composerCarried` consumes 8 (the ≥64-bit rule). Every rendering
    /// family routes through here so a FUTURE composer-carried preimage
    /// (the recipe hash) cannot quietly ship on the short family — the
    /// caller must name its origin.
    static func render(
        preimageOrigin: WordPreimageOrigin, digest: SHA256.Digest
    ) -> String {
        let wordCount: Int
        switch preimageOrigin {
        case .baselineHeld: wordCount = 4
        case .composerCarried: wordCount = 8
        }
        return digest.prefix(wordCount)
            .map { confirmationWordList[Int($0)] }
            .joined(separator: "-")
    }

    /// The confirmation words for a canonical device UUID: SHA-256 over
    /// the DOMAIN-PREFIXED 36-byte string, first 4 digest bytes each
    /// indexing the word list, hyphen-joined (the `baselineHeld` origin —
    /// the uuid is this phone's own record). `nil` unless canonical —
    /// words for a non-canonical spelling would silently differ from the
    /// canonical form's. Presentation-only: never on the wire, never an
    /// identifier, never compared by machines.
    static func confirmationWords(_ uuid: String) -> String? {
        guard isCanonicalDeviceUUID(uuid) else { return nil }
        let input = Data(confirmationWordsDomainLabel.utf8) + Data(uuid.utf8)
        return render(preimageOrigin: .baselineHeld, digest: SHA256.hash(data: input))
    }

    // MARK: - Key-binding confirmation words (gortyn/1.1 Chunk E)

    /// The hash-domain label for the KEY-BINDING rendering family — the
    /// second family, a NEW label per the amendment's own rule (a second
    /// rendering is a new label reusing the shared list, never a silent
    /// construction change). The trailing NUL is part of the label. Pinned
    /// against `confirmation-words-keybinding-v1.json` — the phone half of
    /// the contract the Rust seat-side rendering already conforms to.
    static let keyBindingWordsDomainLabel =
        "proxenos-confirmation-words-keybinding-v1\u{0}"

    /// The 8-word rendering of a seat's KEY BINDING — the `(endpoint_id,
    /// capability_pubkey)` pair, both raw 32 bytes, endpoint first (fixed
    /// width, so concatenation needs no length framing): SHA-256 over the
    /// domain-prefixed pair, first EIGHT digest bytes indexing the shared
    /// word list. 8 where the UUID family renders 4, deliberately: this
    /// family guards ACTIVE key substitution — a compromised composer
    /// grinding keypairs until the words collide; 4 words is 32 bits (a
    /// GPU afternoon), 8 is 64 bits, out of practical reach.
    ///
    /// A PROCEDURE, not a control: on an existing member's key-change row
    /// the operator compares "the binding my seat holds" (the seat-side
    /// rendering) against "the binding this ceremony signs" (this one) —
    /// and it works only if the comparison is performed.
    ///
    /// `nil` unless BOTH halves are exactly 32 bytes — never an
    /// empty-segment form, which would invite confirming half an identity.
    /// Presentation-only, like the UUID family. Drawn through the
    /// `composerCarried` policy arm — the pair is composer-supplied, the
    /// exact grindable case the ≥64-bit rule exists for.
    static func keyBindingWords(endpointID: Data, capabilityPubkey: Data) -> String? {
        guard endpointID.count == 32, capabilityPubkey.count == 32 else { return nil }
        let input = Data(keyBindingWordsDomainLabel.utf8) + endpointID + capabilityPubkey
        return render(
            preimageOrigin: .composerCarried, digest: SHA256.hash(data: input))
    }

    // MARK: - Allocation (ADR 0030 decisions 2–3)

    enum AllocationError: Error, LocalizedError, Equatable {
        case entropyUnavailable(Int32)
        case collision(String)

        var errorDescription: String? {
            switch self {
            case .entropyUnavailable(let status):
                return "SecRandomCopyBytes failed (status \(status)) — refusing to "
                    + "allocate an identity without the platform CSPRNG."
            case .collision(let uuid):
                return "Allocated UUID \(uuid) collides with an existing or tombstoned "
                    + "identity. At 122 random bits this means a broken allocator, not "
                    + "bad luck — refusing rather than re-drawing over the bug."
            }
        }
    }

    /// Mint one device UUID: 16 bytes from the platform CSPRNG BY NAME
    /// (`SecRandomCopyBytes`, `kSecRandomDefault` — decision 3), the RFC
    /// 9562 version-4/variant bits stamped, rendered canonical lowercase.
    /// The uniqueness backstop refuses a collision against
    /// `excluding` (baseline ∪ tombstones ∪ this ceremony's earlier
    /// allocations) LOUDLY — never a silent re-draw, which would mask
    /// exactly the allocator bug the backstop exists to surface.
    static func allocateDeviceUUID(excluding: Set<String>) throws -> String {
        var bytes = [UInt8](repeating: 0, count: 16)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        guard status == errSecSuccess else {
            throw AllocationError.entropyUnavailable(status)
        }
        bytes[6] = (bytes[6] & 0x0F) | 0x40
        bytes[8] = (bytes[8] & 0x3F) | 0x80
        let hex = bytes.map { String(format: "%02x", $0) }.joined()
        let uuid = [
            hex.prefix(8), hex.dropFirst(8).prefix(4), hex.dropFirst(12).prefix(4),
            hex.dropFirst(16).prefix(4), hex.dropFirst(20),
        ].joined(separator: "-")
        guard !excluding.contains(uuid) else {
            throw AllocationError.collision(uuid)
        }
        return uuid
    }
}
