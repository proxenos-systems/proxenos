// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

/// The versioned ceremony-request JSON (byzantion/2.3; version 4 as of
/// gortyn/1.1 — ADR 0030 decision 5) — the input artifact the Mac side
/// composes. Version 4 splits membership STRUCTURALLY:
///
/// - `existing` — members already in this phone's baseline, by canonical
///   device UUID plus their (possibly rotated) keys: the re-cert path.
///   Canonical SHAPE is checked at decode; baseline membership is the
///   engine's check at sign.
/// - `new` — members enrolling from zero: keys plus an OPTIONAL advisory
///   `proposed_petname`, and structurally NO uuid — this phone allocates
///   the identity at approval, so a composer-selected, revived, or
///   replayed identity is inexpressible rather than merely invalid. A
///   smuggled `uuid` key on a `new` entry REFUSES loudly instead of being
///   silently ignored.
///
/// `installed_epoch` is REQUIRED: the fleet's currently-installed epoch —
/// the anti-rollback floor. The signer still owns epoch monotonicity
/// against its own baseline; the floor only ensures a restored or
/// rolled-back baseline SURFACES (the engine refuses, never skips ahead).
/// The field is untrusted only in the safe direction: pushed up it
/// produces a visible refusal, and it can never pull this phone's own
/// floor down.
///
/// Versioned from birth: a request without a `version`, or with one this
/// app does not know, is rejected outright — never best-effort-parsed;
/// versions 1–3 are refused by name. Both member arrays and `relays` are
/// REQUIRED and may be EMPTY — absence stays distinguishable from empty,
/// so a stale composer fails LOUDLY (the v2 capability-key lesson,
/// applied schema-wide since v3's `relays`).
struct CeremonyRequest: Equatable {
    static let supportedVersion = 4

    /// The signed-set / stored-baseline member shape: `name` holds the
    /// cert's `device_uuid` — a canonical UUID once the fleet re-enrolls
    /// under format v3. (The JSON key stays `name` so every stored
    /// baseline keeps decoding; the VALUE's meaning moved exactly as the
    /// wire's `device_uuid` did.) v4 requests never carry this shape —
    /// they carry [`Existing`]/[`New`] — but the engine records the signed
    /// membership as `[Member]` and the diff compares against it.
    struct Member: Codable, Equatable, Identifiable {
        let name: String
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String
        /// The 32-byte Ed25519 capability public key, lowercase hex —
        /// optional in the TYPE so a pre-3.3 stored baseline (whose
        /// members never carried one) still decodes.
        let capabilityPubkeyHex: String?

        var id: String { name }

        enum CodingKeys: String, CodingKey {
            case name
            case endpointIDHex = "endpoint_id"
            case capabilityPubkeyHex = "capability_pubkey"
        }

        init(name: String, endpointIDHex: String, capabilityPubkeyHex: String? = nil) {
            self.name = name
            self.endpointIDHex = endpointIDHex
            self.capabilityPubkeyHex = capabilityPubkeyHex
        }
    }

    /// One `existing` member — see the type doc above.
    struct Existing: Codable, Equatable, Identifiable {
        /// The canonical device UUID (phone-allocated at first
        /// enrollment; shape checked at decode, membership at sign).
        let uuid: String
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String
        /// The 32-byte Ed25519 capability public key, lowercase hex —
        /// REQUIRED per member (validated at decode; optional in the type
        /// for the same additive-schema reason as [`Member`]).
        let capabilityPubkeyHex: String?

        var id: String { uuid }

        enum CodingKeys: String, CodingKey {
            case uuid
            case endpointIDHex = "endpoint_id"
            case capabilityPubkeyHex = "capability_pubkey"
        }

        init(uuid: String, endpointIDHex: String, capabilityPubkeyHex: String? = nil) {
            self.uuid = uuid
            self.endpointIDHex = endpointIDHex
            self.capabilityPubkeyHex = capabilityPubkeyHex
        }

        func endpointID() throws -> Data {
            guard let bytes = Data(hexString: endpointIDHex), bytes.count == 32 else {
                throw CeremonyRequestError.badEndpointID(uuid)
            }
            return bytes
        }

        func capabilityPubkey() throws -> Data {
            guard let hex = capabilityPubkeyHex, !hex.isEmpty else {
                throw CeremonyRequestError.missingCapabilityKey(uuid)
            }
            guard let bytes = Data(hexString: hex), bytes.count == 32 else {
                throw CeremonyRequestError.badCapabilityKey(uuid)
            }
            return bytes
        }
    }

    /// One `new` member — see the type doc above. Custom Codable: the
    /// decode REFUSES a present `uuid` key (the structural split is
    /// structural — `JSONDecoder`'s silent unknown-key tolerance would
    /// quietly ignore a composer's smuggled identity), and the encode
    /// omits `proposed_petname` when absent (absent = no proposal;
    /// present-but-invalid refuses via the petname bound at decode).
    struct New: Equatable {
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String
        /// The 32-byte Ed25519 capability public key, lowercase hex —
        /// REQUIRED per member (validated at decode).
        let capabilityPubkeyHex: String?
        /// Untrusted advisory display text — rendered as an EDITABLE
        /// proposal, bounded by `DeviceIdentity.petnameError`, never
        /// signed or distributed.
        let proposedPetname: String?

        init(
            endpointIDHex: String, capabilityPubkeyHex: String? = nil,
            proposedPetname: String? = nil
        ) {
            self.endpointIDHex = endpointIDHex
            self.capabilityPubkeyHex = capabilityPubkeyHex
            self.proposedPetname = proposedPetname
        }

        /// The human handle for error messages and rows before an
        /// identity exists: the proposed petname, else the endpoint
        /// fragment.
        var label: String {
            proposedPetname ?? "\(endpointIDHex.prefix(8))…"
        }

        func endpointID() throws -> Data {
            guard let bytes = Data(hexString: endpointIDHex), bytes.count == 32 else {
                throw CeremonyRequestError.badEndpointID(label)
            }
            return bytes
        }

        func capabilityPubkey() throws -> Data {
            guard let hex = capabilityPubkeyHex, !hex.isEmpty else {
                throw CeremonyRequestError.missingCapabilityKey(label)
            }
            guard let bytes = Data(hexString: hex), bytes.count == 32 else {
                throw CeremonyRequestError.badCapabilityKey(label)
            }
            return bytes
        }
    }

    /// One authorized-relay entry (byzantion/5.2, ADR 0019): the
    /// phone-signed ceiling on whose relay infrastructure may observe the
    /// conceded metadata envelope. Authorization + service metadata, never
    /// a mesh peer. `name` is the stable human handle (the diff/selection
    /// key); `url` is the enforcement key (canonical https — the decode
    /// pre-validates exactly what mint enforces); `region` is advisory
    /// display/grouping, optional.
    struct Relay: Codable, Equatable, Identifiable {
        let name: String
        let url: String
        let region: String?

        var id: String { name }

        init(name: String, url: String, region: String? = nil) {
            self.name = name
            self.url = url
            self.region = region
        }

        /// The mint rules, mirrored on-phone (the ADR 0019 canonical-form
        /// rider): parseable https URL, non-empty host, no trailing dot, no
        /// userinfo/query/fragment. Returns the normalized form (lowercased
        /// host, default port dropped, empty path = "/") — the uniqueness
        /// key, approximating the crate's parsed-URL equality; the crate
        /// re-validates authoritatively at mint.
        func normalizedURL() throws -> String {
            guard let components = URLComponents(string: url),
                components.scheme?.lowercased() == "https",
                let host = components.host, !host.isEmpty
            else {
                throw CeremonyRequestError.badRelayURL(name)
            }
            guard !host.hasSuffix(".") else {
                throw CeremonyRequestError.badRelayURL(name)
            }
            guard components.user == nil, components.password == nil,
                components.query == nil, components.fragment == nil
            else {
                throw CeremonyRequestError.badRelayURL(name)
            }
            let port = components.port.flatMap { $0 == 443 ? nil : ":\($0)" } ?? ""
            let path = components.path.isEmpty ? "/" : components.path
            return "https://\(host.lowercased())\(port)\(path)"
        }
    }

    let version: Int
    /// The per-ceremony identity, composed fresh Mac-side (e.g. `uuidgen`).
    /// Folded into the canonical digest, it is what distinguishes a REPLAY
    /// (the same request artifact re-fed — refused) from a legitimate
    /// validity-refresh re-mint (identical membership under a fresh id —
    /// signs).
    let ceremonyID: String
    /// The fleet's currently-installed epoch — the anti-rollback floor
    /// (REQUIRED; folded into the canonical digest; enforced by the
    /// engine: refuse, never skip ahead).
    let installedEpoch: UInt64
    /// Members carried forward from this phone's baseline. REQUIRED, may
    /// be empty.
    let existing: [Existing]
    /// Members enrolling from zero (this phone allocates their UUIDs at
    /// approval). REQUIRED, may be empty.
    let new: [New]
    /// The authorized-relay ceiling — REQUIRED, may be empty (the explicit
    /// LAN-only posture).
    let relays: [Relay]

    static func load(from url: URL) throws -> CeremonyRequest {
        let data = try Data(contentsOf: url)
        return try JSONDecoder().decode(CeremonyRequest.self, from: data)
    }

    private static func appendLengthPrefixed(_ data: Data, to bytes: inout Data) {
        var length = UInt64(data.count).bigEndian
        withUnsafeBytes(of: &length) { bytes.append(contentsOf: $0) }
        bytes.append(data)
    }

    /// The canonical digest of this request for the on-device replay
    /// ledger: SHA-256 over a domain-separated, order-independent,
    /// length-prefixed encoding, so a byte-shuffled or re-serialized copy
    /// of an already-signed request is still recognized as the same
    /// ceremony. The version lives in the domain prefix, so v1–v3 ledger
    /// entries can never collide with v4 digests. v4 folds — after the
    /// ceremony id — the REQUIRED `installed_epoch` (making the floor part
    /// of what the ledger remembers) and three COUNT-prefixed sorted
    /// blocks: `existing` (uuid + both keys), `new` (proposed petname +
    /// both keys — the imported artifact's bytes are the ceremony; on-phone
    /// petname edits land in the petname map, never rewrite the ledger),
    /// then relays (the v3 entry shape). Count prefixes make the block
    /// boundaries unambiguous. Phone-internal only — it never crosses a
    /// language or wire boundary.
    var canonicalDigest: String {
        var bytes = Data("proxenos-ceremony-request-v\(version)\u{0}".utf8)
        Self.appendLengthPrefixed(Data(ceremonyID.utf8), to: &bytes)
        var epoch = installedEpoch.bigEndian
        withUnsafeBytes(of: &epoch) { bytes.append(contentsOf: $0) }

        var count = UInt64(existing.count).bigEndian
        withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
        let existingEntries = existing
            .map { member -> Data in
                var entry = Data()
                Self.appendLengthPrefixed(Data(member.uuid.utf8), to: &entry)
                entry.append(Data(hexString: member.endpointIDHex.lowercased()) ?? Data())
                entry.append(
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data())
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in existingEntries {
            bytes.append(entry)
        }

        count = UInt64(new.count).bigEndian
        withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
        let newEntries = new
            .map { member -> Data in
                var entry = Data()
                Self.appendLengthPrefixed(
                    Data((member.proposedPetname ?? "").utf8), to: &entry)
                entry.append(Data(hexString: member.endpointIDHex.lowercased()) ?? Data())
                entry.append(
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data())
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in newEntries {
            bytes.append(entry)
        }

        count = UInt64(relays.count).bigEndian
        withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
        let relayEntries = relays
            .map { relay -> Data in
                var entry = Data()
                for field in [relay.name, relay.url, relay.region ?? ""] {
                    Self.appendLengthPrefixed(Data(field.utf8), to: &entry)
                }
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in relayEntries {
            bytes.append(entry)
        }
        return SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
    }
}

extension CeremonyRequest.New: Codable {
    enum CodingKeys: String, CodingKey {
        case endpointIDHex = "endpoint_id"
        case capabilityPubkeyHex = "capability_pubkey"
        case proposedPetname = "proposed_petname"
        /// Decoded for PRESENCE only — a `new` entry carrying a uuid is
        /// the structural-split violation, refused by name.
        case uuid
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let petname = try container.decodeIfPresent(String.self, forKey: .proposedPetname)
        guard !container.contains(.uuid) else {
            throw CeremonyRequestError.newCarriesUUID(petname ?? "unnamed")
        }
        self.endpointIDHex = try container.decode(String.self, forKey: .endpointIDHex)
        self.capabilityPubkeyHex = try container.decodeIfPresent(
            String.self, forKey: .capabilityPubkeyHex)
        self.proposedPetname = petname
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(endpointIDHex, forKey: .endpointIDHex)
        try container.encodeIfPresent(capabilityPubkeyHex, forKey: .capabilityPubkeyHex)
        try container.encodeIfPresent(proposedPetname, forKey: .proposedPetname)
    }
}

extension CeremonyRequest: Codable {
    enum CodingKeys: String, CodingKey {
        case version
        case ceremonyID = "ceremony_id"
        case installedEpoch = "installed_epoch"
        case existing
        case new
        case relays
    }

    /// Decoding IS the validation: the decode path is the only untrusted
    /// entry (file import); direct construction is test/app-internal. The
    /// UUID-shape, petname-bound, key, and relay rules pre-validate
    /// on-phone what mint enforces — a malformed value never reaches the
    /// signing step. Baseline-dependent rules (existing-membership,
    /// tombstones, the epoch floor) are the ENGINE's, at sign.
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        guard let version = try container.decodeIfPresent(Int.self, forKey: .version) else {
            throw CeremonyRequestError.unversioned
        }
        guard version == Self.supportedVersion else {
            throw CeremonyRequestError.unsupportedVersion(version)
        }
        guard
            let ceremonyID = try container.decodeIfPresent(String.self, forKey: .ceremonyID),
            !ceremonyID.isEmpty
        else {
            throw CeremonyRequestError.missingCeremonyID
        }
        // REQUIRED: the anti-rollback floor's input. Absent refuses by
        // name — a composer that cannot state the installed epoch is
        // stale or blind, and the floor cannot run without it.
        guard
            let installedEpoch = try container.decodeIfPresent(
                UInt64.self, forKey: .installedEpoch)
        else {
            throw CeremonyRequestError.missingInstalledEpoch
        }
        // Both member arrays REQUIRED, may be empty — absence is a stale
        // composer, refused loudly (the relays lesson, schema-wide).
        guard
            let existing = try container.decodeIfPresent([Existing].self, forKey: .existing)
        else {
            throw CeremonyRequestError.missingExisting
        }
        guard let new = try container.decodeIfPresent([New].self, forKey: .new) else {
            throw CeremonyRequestError.missingNew
        }
        guard !(existing.isEmpty && new.isEmpty) else { throw CeremonyRequestError.empty }

        var uuids = Set<String>()
        var endpoints = Set<String>()
        var capabilities = Set<String>()
        for member in existing {
            guard DeviceIdentity.isCanonicalDeviceUUID(member.uuid) else {
                throw CeremonyRequestError.nonCanonicalExistingUUID(member.uuid)
            }
            // Fail the whole import on any malformed key — never mint a
            // partial batch.
            _ = try member.endpointID()
            _ = try member.capabilityPubkey()
            let capabilityHex = member.capabilityPubkeyHex?.lowercased() ?? ""
            guard capabilityHex != member.endpointIDHex.lowercased() else {
                throw CeremonyRequestError.capabilityEqualsEndpoint(member.uuid)
            }
            guard uuids.insert(member.uuid).inserted else {
                throw CeremonyRequestError.duplicateUUID(member.uuid)
            }
            guard endpoints.insert(member.endpointIDHex.lowercased()).inserted else {
                throw CeremonyRequestError.duplicateEndpointID(member.uuid)
            }
            guard capabilities.insert(capabilityHex).inserted else {
                throw CeremonyRequestError.duplicateCapabilityKey(member.uuid)
            }
        }
        // The endpoint/capability uniqueness sets SPAN both arrays: one
        // key under two entries is the same mix-and-match class whichever
        // side each entry is on.
        for member in new {
            if let petname = member.proposedPetname,
                let reason = DeviceIdentity.petnameError(petname)
            {
                throw CeremonyRequestError.badPetname(member.label, reason)
            }
            _ = try member.endpointID()
            _ = try member.capabilityPubkey()
            let capabilityHex = member.capabilityPubkeyHex?.lowercased() ?? ""
            guard capabilityHex != member.endpointIDHex.lowercased() else {
                throw CeremonyRequestError.capabilityEqualsEndpoint(member.label)
            }
            guard endpoints.insert(member.endpointIDHex.lowercased()).inserted else {
                throw CeremonyRequestError.duplicateEndpointID(member.label)
            }
            guard capabilities.insert(capabilityHex).inserted else {
                throw CeremonyRequestError.duplicateCapabilityKey(member.label)
            }
        }
        // `relays` is REQUIRED and may be empty: a missing key is a stale
        // composer, refused loudly — never read as "no change" or
        // "no relays".
        guard let relays = try container.decodeIfPresent([Relay].self, forKey: .relays) else {
            throw CeremonyRequestError.missingRelays
        }
        var relayNames = Set<String>()
        var relayURLs = Set<String>()
        for relay in relays {
            guard !relay.name.isEmpty else {
                throw CeremonyRequestError.badRelayName
            }
            guard relayNames.insert(relay.name).inserted else {
                throw CeremonyRequestError.duplicateRelayName(relay.name)
            }
            let normalized = try relay.normalizedURL()
            guard relayURLs.insert(normalized).inserted else {
                throw CeremonyRequestError.duplicateRelayURL(relay.name)
            }
        }
        self.version = version
        self.ceremonyID = ceremonyID
        self.installedEpoch = installedEpoch
        self.existing = existing
        self.new = new
        self.relays = relays
    }
}

extension Data {
    init?(hexString: String) {
        let chars = Array(hexString.utf8)
        guard chars.count.isMultiple(of: 2) else { return nil }
        var bytes = [UInt8]()
        bytes.reserveCapacity(chars.count / 2)
        for index in stride(from: 0, to: chars.count, by: 2) {
            guard let high = chars[index].hexNibble, let low = chars[index + 1].hexNibble else {
                return nil
            }
            bytes.append(high << 4 | low)
        }
        self.init(bytes)
    }

    var hexString: String {
        map { String(format: "%02x", $0) }.joined()
    }
}

extension UInt8 {
    fileprivate var hexNibble: UInt8? {
        switch self {
        case UInt8(ascii: "0")...UInt8(ascii: "9"): return self - UInt8(ascii: "0")
        case UInt8(ascii: "a")...UInt8(ascii: "f"): return self - UInt8(ascii: "a") + 10
        case UInt8(ascii: "A")...UInt8(ascii: "F"): return self - UInt8(ascii: "A") + 10
        default: return nil
        }
    }
}

enum CeremonyRequestError: Error, LocalizedError, Equatable {
    case unversioned
    case unsupportedVersion(Int)
    case missingCeremonyID
    case missingInstalledEpoch
    case missingExisting
    case missingNew
    case unreadable
    case empty
    case nonCanonicalExistingUUID(String)
    case duplicateUUID(String)
    case newCarriesUUID(String)
    case badPetname(String, String)
    case badEndpointID(String)
    case duplicateEndpointID(String)
    case missingCapabilityKey(String)
    case badCapabilityKey(String)
    case capabilityEqualsEndpoint(String)
    case duplicateCapabilityKey(String)
    case missingRelays
    case badRelayName
    case badRelayURL(String)
    case duplicateRelayName(String)
    case duplicateRelayURL(String)

    var errorDescription: String? {
        switch self {
        case .unversioned:
            return "The request carries no version — refusing to guess its format."
        case .unsupportedVersion(let version):
            return "Unknown request version \(version) (this app understands version "
                + "\(CeremonyRequest.supportedVersion); versions 1–3 are refused — "
                + "regenerate the request with a current composer)."
        case .missingCeremonyID:
            return "The request carries no ceremony_id — every ceremony needs a fresh one."
        case .missingInstalledEpoch:
            return "The request carries no installed_epoch — version "
                + "\(CeremonyRequest.supportedVersion) requires the fleet's installed "
                + "epoch (the anti-rollback floor); the composer is stale."
        case .missingExisting:
            return "The request carries no existing key — version "
                + "\(CeremonyRequest.supportedVersion) requires it (an EMPTY list is "
                + "legitimate; a missing key is a stale composer)."
        case .missingNew:
            return "The request carries no new key — version "
                + "\(CeremonyRequest.supportedVersion) requires it (an EMPTY list is "
                + "legitimate; a missing key is a stale composer)."
        case .unreadable:
            return "Could not open the request file — no read access was granted."
        case .empty:
            return "The request contains no members."
        case .nonCanonicalExistingUUID(let uuid):
            return "Existing member “\(uuid)” is not a canonical device UUID (36 bytes, "
                + "lowercase hex, 8-4-4-4-12) — an existing entry must name an enrolled "
                + "identity exactly."
        case .duplicateUUID(let uuid):
            return "Existing member “\(uuid)” appears more than once."
        case .newCarriesUUID(let label):
            return "New member “\(label)” carries a uuid — a new member cannot select "
                + "its own identity; this phone allocates it at approval. The composer "
                + "is broken or hostile."
        case .badPetname(let label, let reason):
            return "New member “\(label)” has an unacceptable proposed petname "
                + "(\(reason))."
        case .badEndpointID(let label):
            return "Member “\(label)” has a malformed endpoint_id (expected 32 bytes of hex)."
        case .duplicateEndpointID(let label):
            return "Member “\(label)” repeats another member's endpoint_id."
        case .missingCapabilityKey(let label):
            return "Member “\(label)” carries no capability_pubkey — version "
                + "\(CeremonyRequest.supportedVersion) requires one per member."
        case .badCapabilityKey(let label):
            return "Member “\(label)” has a malformed capability_pubkey (expected 32 bytes "
                + "of hex)."
        case .capabilityEqualsEndpoint(let label):
            return "Member “\(label)” reuses its endpoint_id as its capability_pubkey — "
                + "the key slots must stay distinct."
        case .duplicateCapabilityKey(let label):
            return "Member “\(label)” repeats another member's capability_pubkey."
        case .missingRelays:
            return "The request carries no relays key — version "
                + "\(CeremonyRequest.supportedVersion) requires it (an EMPTY list is the "
                + "explicit LAN-only posture; a missing key is a stale composer)."
        case .badRelayName:
            return "A relay entry has an empty name."
        case .badRelayURL(let name):
            return "Relay “\(name)” has a malformed URL — expected a canonical https URL "
                + "(non-empty host, no trailing dot, no userinfo/query/fragment)."
        case .duplicateRelayName(let name):
            return "Relay name “\(name)” appears more than once."
        case .duplicateRelayURL(let name):
            return "Relay “\(name)” repeats another relay's URL."
        }
    }
}
