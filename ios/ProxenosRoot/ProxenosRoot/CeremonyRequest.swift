// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

/// The versioned ceremony-request JSON (byzantion/2.3; version 3 as of
/// byzantion/5.2) — the input artifact the Mac side composes. It carries
/// the FULL desired membership + the FULL authorized-relay ceiling and
/// nothing else: no epoch, no prior-snapshot context. The signer owns epoch
/// monotonicity, and the diff the operator approves is computed against the
/// phone's OWN baseline — request-supplied context could be replayed;
/// membership alone cannot roll an epoch back.
///
/// Versioned from birth: a request without a `version`, or with one this
/// app does not know, is rejected outright — never best-effort-parsed.
/// Version 2 (byzantion/3.3) required a `capability_pubkey` per member;
/// version 3 (byzantion/5.2) REQUIRES the `relays` key — which may be
/// EMPTY: LAN-only is explicit, never an omission accident. The requirement
/// is the v2 capability-key lesson applied again: a v2 decoder would
/// silently drop an unknown `relays` key, so a stale composer could
/// silently mint an empty ceiling and cut the fleet's relay at the next
/// epoch; requiring the key makes the stale composer fail LOUDLY instead.
struct CeremonyRequest: Equatable {
    static let supportedVersion = 3

    struct Member: Codable, Equatable, Identifiable {
        let name: String
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String
        /// The 32-byte Ed25519 capability public key, lowercase hex —
        /// REQUIRED per member in a version-2 request (validated at decode);
        /// optional in the TYPE so a pre-3.3 stored baseline (whose members
        /// never carried one) still decodes — the additive schema growth.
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

        func endpointID() throws -> Data {
            guard let bytes = Data(hexString: endpointIDHex), bytes.count == 32 else {
                throw CeremonyRequestError.badEndpointID(name)
            }
            return bytes
        }

        func capabilityPubkey() throws -> Data {
            guard let hex = capabilityPubkeyHex, !hex.isEmpty else {
                throw CeremonyRequestError.missingCapabilityKey(name)
            }
            guard let bytes = Data(hexString: hex), bytes.count == 32 else {
                throw CeremonyRequestError.badCapabilityKey(name)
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
    /// signs). It carries no epoch and no prior-snapshot context.
    let ceremonyID: String
    let members: [Member]
    /// The authorized-relay ceiling — REQUIRED in a v3 request, may be
    /// empty (the explicit LAN-only posture).
    let relays: [Relay]

    static func load(from url: URL) throws -> CeremonyRequest {
        let data = try Data(contentsOf: url)
        return try JSONDecoder().decode(CeremonyRequest.self, from: data)
    }

    /// The canonical digest of this request for the on-device replay ledger:
    /// SHA-256 over a domain-separated, order-independent, length-prefixed
    /// encoding of the ceremony id + membership + (since v3) the relay set,
    /// so a byte-shuffled or re-serialized copy of an already-signed request
    /// is still recognized as the same ceremony. The version lives in the
    /// domain prefix, so v1/v2 ledger entries can never collide with v3
    /// digests; v2 entries folded each member's capability key; v3 folds a
    /// second sorted length-prefixed relay block after the member block —
    /// two requests differing only in relays are different ceremonies.
    /// Phone-internal only — it never crosses a language or wire boundary.
    var canonicalDigest: String {
        var bytes = Data("proxenos-ceremony-request-v\(version)\u{0}".utf8)
        let idBytes = Data(ceremonyID.utf8)
        var idLen = UInt64(idBytes.count).bigEndian
        withUnsafeBytes(of: &idLen) { bytes.append(contentsOf: $0) }
        bytes.append(idBytes)
        let entries = members
            .map { member -> Data in
                let name = Data(member.name.utf8)
                var entry = Data()
                var nameLen = UInt64(name.count).bigEndian
                withUnsafeBytes(of: &nameLen) { entry.append(contentsOf: $0) }
                entry.append(name)
                entry.append(Data(hexString: member.endpointIDHex.lowercased()) ?? Data())
                entry.append(
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data())
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in entries {
            bytes.append(entry)
        }
        // The v3 relay block: length-prefixed (name, url, region) per entry,
        // sorted — the empty set contributes nothing (its explicitness lives
        // in the REQUIRED key + the version prefix).
        let relayEntries = relays
            .map { relay -> Data in
                var entry = Data()
                for field in [relay.name, relay.url, relay.region ?? ""] {
                    let fieldBytes = Data(field.utf8)
                    var fieldLen = UInt64(fieldBytes.count).bigEndian
                    withUnsafeBytes(of: &fieldLen) { entry.append(contentsOf: $0) }
                    entry.append(fieldBytes)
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

extension CeremonyRequest: Codable {
    enum CodingKeys: String, CodingKey {
        case version
        case ceremonyID = "ceremony_id"
        case members
        case relays
    }

    /// Decoding IS the validation: the decode path is the only untrusted
    /// entry (file import); direct construction is test/app-internal. The
    /// capability-key and relay rules pre-validate on-phone what mint
    /// enforces — a malformed key or relay entry never reaches the signing
    /// step.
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
        let members = try container.decode([Member].self, forKey: .members)
        guard !members.isEmpty else { throw CeremonyRequestError.empty }
        var names = Set<String>()
        var endpoints = Set<String>()
        var capabilities = Set<String>()
        for member in members {
            guard !member.name.isEmpty else {
                throw CeremonyRequestError.badName
            }
            // Fail the whole import on any malformed key — never mint a
            // partial batch.
            _ = try member.endpointID()
            _ = try member.capabilityPubkey()
            let capabilityHex = member.capabilityPubkeyHex?.lowercased() ?? ""
            guard capabilityHex != member.endpointIDHex.lowercased() else {
                throw CeremonyRequestError.capabilityEqualsEndpoint(member.name)
            }
            guard names.insert(member.name).inserted else {
                throw CeremonyRequestError.duplicateName(member.name)
            }
            guard endpoints.insert(member.endpointIDHex.lowercased()).inserted else {
                throw CeremonyRequestError.duplicateEndpointID(member.name)
            }
            guard capabilities.insert(capabilityHex).inserted else {
                throw CeremonyRequestError.duplicateCapabilityKey(member.name)
            }
        }
        // `relays` is REQUIRED and may be empty (v3): a missing key is a
        // stale composer, refused loudly — never read as "no change" or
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
        self.members = members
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
    case unreadable
    case empty
    case badName
    case badEndpointID(String)
    case duplicateName(String)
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
                + "\(CeremonyRequest.supportedVersion))."
        case .missingCeremonyID:
            return "The request carries no ceremony_id — every ceremony needs a fresh one."
        case .unreadable:
            return "Could not open the request file — no read access was granted."
        case .empty:
            return "The request contains no members."
        case .badName:
            return "A member has an empty name."
        case .badEndpointID(let name):
            return "Member “\(name)” has a malformed endpoint_id (expected 32 bytes of hex)."
        case .duplicateName(let name):
            return "Member name “\(name)” appears more than once."
        case .duplicateEndpointID(let name):
            return "Member “\(name)” repeats another member's endpoint_id."
        case .missingCapabilityKey(let name):
            return "Member “\(name)” carries no capability_pubkey — version "
                + "\(CeremonyRequest.supportedVersion) requires one per member."
        case .badCapabilityKey(let name):
            return "Member “\(name)” has a malformed capability_pubkey (expected 32 bytes "
                + "of hex)."
        case .capabilityEqualsEndpoint(let name):
            return "Member “\(name)” reuses its endpoint_id as its capability_pubkey — "
                + "the key slots must stay distinct."
        case .duplicateCapabilityKey(let name):
            return "Member “\(name)” repeats another member's capability_pubkey."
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
