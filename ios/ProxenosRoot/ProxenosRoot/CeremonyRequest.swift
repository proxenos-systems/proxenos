// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

/// The versioned ceremony-request JSON (byzantion/2.3; version 2 as of
/// byzantion/3.3) — the input artifact the Mac side composes. It carries the
/// FULL desired membership and nothing else: no epoch, no prior-snapshot
/// context. The signer owns epoch monotonicity, and the diff the operator
/// approves is computed against the phone's OWN baseline — request-supplied
/// context could be replayed; membership alone cannot roll an epoch back.
///
/// Versioned from birth: a request without a `version`, or with one this
/// app does not know, is rejected outright — never best-effort-parsed.
/// Version 2 (byzantion/3.3) requires a `capability_pubkey` per member; the
/// bump is the version guard doing its designed job — the v1 decoder drops
/// unknown FIELDS silently, so an additive field on v1 would have let a
/// stale composer produce capability-less certs with no error anywhere.
struct CeremonyRequest: Equatable {
    static let supportedVersion = 2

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

    let version: Int
    /// The per-ceremony identity, composed fresh Mac-side (e.g. `uuidgen`).
    /// Folded into the canonical digest, it is what distinguishes a REPLAY
    /// (the same request artifact re-fed — refused) from a legitimate
    /// validity-refresh re-mint (identical membership under a fresh id —
    /// signs). It carries no epoch and no prior-snapshot context.
    let ceremonyID: String
    let members: [Member]

    static func load(from url: URL) throws -> CeremonyRequest {
        let data = try Data(contentsOf: url)
        return try JSONDecoder().decode(CeremonyRequest.self, from: data)
    }

    /// The canonical digest of this request for the on-device replay ledger:
    /// SHA-256 over a domain-separated, order-independent, length-prefixed
    /// encoding of the ceremony id + membership, so a byte-shuffled or
    /// re-serialized copy of an already-signed request is still recognized
    /// as the same ceremony. The version lives in the domain prefix, so v1
    /// ledger entries can never collide with v2 digests; v2 entries fold
    /// each member's capability key — two requests differing only in a key
    /// are different ceremonies. Phone-internal only — it never crosses a
    /// language or wire boundary.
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
        return SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
    }
}

extension CeremonyRequest: Codable {
    enum CodingKeys: String, CodingKey {
        case version
        case ceremonyID = "ceremony_id"
        case members
    }

    /// Decoding IS the validation: the decode path is the only untrusted
    /// entry (file import); direct construction is test/app-internal. The
    /// capability-key rules pre-validate on-phone what mint enforces —
    /// a malformed or endpoint-unified key never reaches the signing step.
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
        self.version = version
        self.ceremonyID = ceremonyID
        self.members = members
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
        }
    }
}
