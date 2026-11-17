// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CryptoKit
import Foundation

/// The versioned ceremony-request JSON (byzantion/2.3; version 5 as of
/// gortyn/1.1 Chunk E — the grant block on ADR 0030's v4 rail) — the
/// input artifact the Mac side composes. Version 4 split membership
/// STRUCTURALLY, and v5 keeps every v4 key and validation verbatim:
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
/// v5 adds the REQUIRED `grants` key — a closed `op` discriminant, never
/// null, never absence-as-meaning: `{"op":"none"}` leaves the grant plane
/// structurally untouched; `{"op":"replace", …}` carries the COMPLETE
/// desired standing set (revocation is by omission, never a delta). The
/// signer-owned fields (`seq`, `issued_at`, `scope_device_uuid`) refuse
/// by PRESENCE, by name, at every level they could appear — the phone
/// signs `lastSignedSeq + 1` from its own baseline, stamps its own clock,
/// and one-set-per-fleet makes a scope inexpressible (the composed
/// default, ratified at the Chunk D spike close). `installed_seq` inside
/// a `replace` is the grant plane's anti-rollback floor — the
/// `installed_epoch` twin, same trust posture.
///
/// Versioned from birth: a request without a `version`, or with one this
/// app does not know, is rejected outright — never best-effort-parsed;
/// versions 1–4 are refused by name. Both member arrays and `relays` are
/// REQUIRED and may be EMPTY — absence stays distinguishable from empty,
/// so a stale composer fails LOUDLY (the v2 capability-key lesson,
/// applied schema-wide since v3's `relays`; the grants key continues it).
struct CeremonyRequest: Equatable {
    static let supportedVersion = 5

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
            self.capabilityPubkeyHex = capabilityPubkeyHex == "" ? nil : capabilityPubkeyHex
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            self.init(
                name: try container.decode(String.self, forKey: .name),
                endpointIDHex: try container.decode(String.self, forKey: .endpointIDHex),
                capabilityPubkeyHex: try container.decodeIfPresent(
                    String.self, forKey: .capabilityPubkeyHex))
        }
    }

    /// One `existing` member — see the type doc above.
    struct Existing: Codable, Equatable, Identifiable {
        /// The canonical device UUID (phone-allocated at first
        /// enrollment; shape checked at decode, membership at sign).
        let uuid: String
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String
        /// The 32-byte Ed25519 capability public key, lowercase hex, or
        /// nil: a member may hold none (a relay's coordinator). Absent and
        /// the empty string are one value, nil, from construction on; a
        /// present key is validated at decode.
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
            self.capabilityPubkeyHex = capabilityPubkeyHex == "" ? nil : capabilityPubkeyHex
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            self.init(
                uuid: try container.decode(String.self, forKey: .uuid),
                endpointIDHex: try container.decode(String.self, forKey: .endpointIDHex),
                capabilityPubkeyHex: try container.decodeIfPresent(
                    String.self, forKey: .capabilityPubkeyHex))
        }

        func endpointID() throws -> Data {
            guard let bytes = Data(hexString: endpointIDHex), bytes.count == 32 else {
                throw CeremonyRequestError.badEndpointID(uuid)
            }
            return bytes
        }

        func capabilityPubkey() throws -> Data? {
            guard let hex = capabilityPubkeyHex, !hex.isEmpty else { return nil }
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
        /// The 32-byte Ed25519 capability public key, lowercase hex, or
        /// nil when the member holds none (absent and "" are one value from
        /// construction on; a present key is validated at decode).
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
            self.capabilityPubkeyHex = capabilityPubkeyHex == "" ? nil : capabilityPubkeyHex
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

        func capabilityPubkey() throws -> Data? {
            guard let hex = capabilityPubkeyHex, !hex.isEmpty else { return nil }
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
    /// key); `url` is the enforcement key (canonical https, already in its
    /// canonical spelling — the decode runs mint's own input rule through
    /// the shim); `region` is advisory display/grouping, optional.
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

    // MARK: - The v5 grant block (gortyn/1.1 Chunk E)

    /// The `grants` value: a REQUIRED, CLOSED `op` discriminant — never
    /// null, never absence-as-meaning. `none` = the grant plane is
    /// structurally untouched by this ceremony (no set signed;
    /// `lastSignedSeq` does not move). `replace` = sign a complete
    /// replacement set at the engine's `lastSignedSeq + 1`.
    enum Grants: Equatable {
        case none
        case replace(GrantsReplace)
    }

    /// The `replace` body. `installedSeq` is the fleet's currently
    /// installed grant seq — the grant plane's anti-rollback floor (the
    /// `installed_epoch` twin: untrusted only in the safe direction;
    /// enforced by the engine refuse-never-skip-ahead). `records` is the
    /// COMPLETE desired standing set — revocation is by omission, and an
    /// EMPTY list is legal (revoke-everything), gated by the engine's
    /// explicit acknowledgment.
    struct GrantsReplace: Equatable {
        let installedSeq: UInt64
        let refreshIntervalSecs: UInt64?
        let records: [GrantRecord]
    }

    /// One desired standing grant, decoded strictly — decoding IS the
    /// validation (the v4 posture): every rule the crate enforces at mint
    /// is pre-validated here so the approval screen never renders a value
    /// the signing step would refuse, and unknown keys refuse BY NAME
    /// (`JSONDecoder`'s silent tolerance would let a composer's field ride
    /// unrendered — the exact channel the binding rules exist to close).
    struct GrantRecord: Equatable, Identifiable {
        let grantID: String
        let subjectUser: String
        let seatDeviceUUID: String
        let grantClass: GrantClass
        let binding: GrantBinding
        let notBeforeUnix: UInt64
        let expiresAtUnix: UInt64
        let useCount: UInt32?
        let humanInLoop: Bool

        var id: String { grantID }
    }

    /// The closed class vocabulary. `privileged-command` is deliberately
    /// NOT here: it has no binding codec, so nothing can render — and
    /// nothing a human can read is nothing a human can approve; it
    /// refuses by name at decode.
    enum GrantClass: String, Equatable, CaseIterable {
        case sshAdmission = "ssh-admission"
        case sshSigning = "ssh-signing"
        case inferenceEgress = "inference-egress"

        /// The per-class validity ceiling a seat will honour — MIRRORED
        /// from `proxenos_grants::class_max_validity_secs` (checked at
        /// verify AND compose-side; a grant legal to mint but refused at
        /// use would be a puzzle). The crate re-enforces the format's
        /// 365-day ceiling at mint regardless.
        var maxValiditySeconds: UInt64 {
            let day: UInt64 = 24 * 3600
            switch self {
            case .sshAdmission: return 180 * day
            case .sshSigning: return 90 * day
            case .inferenceEgress: return 90 * day
            }
        }

        /// The wire discriminant (`MeshCertFFI.assembleGrantRecord`'s
        /// class argument).
        var wireDiscriminant: UInt32 {
            switch self {
            case .sshAdmission: return 1
            case .sshSigning: return 2
            case .inferenceEgress: return 3
            }
        }
    }

    /// A decoded, validated binding — one variant per class, every field
    /// structured and renderable (the approval screen decomposes it row
    /// by row; nothing survives decode without being renderable).
    enum GrantBinding: Equatable {
        case sshAdmission(SSHAdmissionBinding)
        case sshSigning(SSHSigningBinding)
        case inferenceEgress(InferenceEgressBinding)
    }

    /// Which seats may open an SSH stream to the grant's seat. "Any
    /// dialer" is deliberately inexpressible.
    struct SSHAdmissionBinding: Equatable {
        let dialerDeviceUUIDs: [String]
        let targetServices: [String]
    }

    /// Which signing operations an ssh-agent broker may perform — the ten
    /// wire dimensions, one property per tag.
    struct SSHSigningBinding: Equatable {
        let allowSelfRequester: Bool
        let requesterDeviceUUIDs: [String]
        let keyFingerprints: [String]
        let kinds: [String]
        let anyUser: Bool
        let users: [String]
        let anyDestination: Bool
        let destHostkeyFingerprints: [String]
        let allowUnboundDestination: Bool
        let sshsigNamespaces: [String]
    }

    /// Which hosted inference the seat may spend on.
    struct InferenceEgressBinding: Equatable {
        let providerScopes: [GrantProviderScope]
        let anyRequestClass: Bool
        let requestClasses: [String]
    }

    /// One provider and the models it covers. Wildcards are AFFIRMATIVE
    /// bits, never emptiness — the pair rules refuse both "any with
    /// members" (ambiguous) and "neither" (authorizes nothing).
    struct GrantProviderScope: Equatable {
        let provider: String
        let anyEndpointHost: Bool
        let endpointHost: String
        let anyModel: Bool
        let models: [String]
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
    /// The v5 grant block — REQUIRED at decode (absence = a stale v4
    /// composer, refused loudly). A `var` with a default ONLY so direct
    /// construction (tests, previews) keeps the memberwise init; the
    /// decode path never defaults it.
    var grants: Grants = .none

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
    /// boundaries unambiguous. A request with any member that carries no
    /// capability key folds instead under the domain
    /// `proxenos-ceremony-request-v{version}-framed-v1` plus NUL, with every
    /// capability slot length-prefixed (0 or 32 bytes), so a missing key
    /// cannot shift entry boundaries; a fully keyed request folds exactly as
    /// above, so earlier ledger entries still match. Phone-internal only — it
    /// never crosses a language or wire boundary.
    var canonicalDigest: String {
        // Selective framing: one keyless member (absent or "", one path)
        // moves the whole request to the framed domain; a fully keyed
        // request keeps the original domain and raw 32-byte slots.
        let framed =
            existing.contains { ($0.capabilityPubkeyHex ?? "").isEmpty }
            || new.contains { ($0.capabilityPubkeyHex ?? "").isEmpty }
        var bytes = Data(
            (framed
                ? "proxenos-ceremony-request-v\(version)-framed-v1\u{0}"
                : "proxenos-ceremony-request-v\(version)\u{0}").utf8)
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
                let capability =
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data()
                if framed {
                    Self.appendLengthPrefixed(capability, to: &entry)
                } else {
                    entry.append(capability)
                }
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
                let capability =
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data()
                if framed {
                    Self.appendLengthPrefixed(capability, to: &entry)
                } else {
                    entry.append(capability)
                }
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

        // v5: the grant block's contribution, APPENDED after the relays
        // block (the v5 domain prefix above already separates every v1–v4
        // ledger entry). Any delta in ANY grant field — presence included —
        // is a DIFFERENT ceremony; count prefixes keep the block boundaries
        // splice-proof, exactly like the member and relay blocks.
        switch grants {
        case .none:
            Self.appendLengthPrefixed(Data("none".utf8), to: &bytes)
        case .replace(let replace):
            Self.appendLengthPrefixed(Data("replace".utf8), to: &bytes)
            var seq = replace.installedSeq.bigEndian
            withUnsafeBytes(of: &seq) { bytes.append(contentsOf: $0) }
            bytes.append(replace.refreshIntervalSecs == nil ? 0 : 1)
            if let refresh = replace.refreshIntervalSecs {
                var value = refresh.bigEndian
                withUnsafeBytes(of: &value) { bytes.append(contentsOf: $0) }
            }
            count = UInt64(replace.records.count).bigEndian
            withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
            let recordEntries = replace.records
                .map(\.digestEntry)
                .sorted { $0.lexicographicallyPrecedes($1) }
            for entry in recordEntries {
                bytes.append(entry)
            }
        }
        return SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
    }
}

extension CeremonyRequest.GrantRecord {
    /// One record's digest entry (phone-internal, like the whole digest):
    /// the identity fields length-prefixed (grant_id leads, so the sorted
    /// record block orders by id), the scalars fixed-width big-endian with
    /// presence bytes, then the binding fold.
    fileprivate var digestEntry: Data {
        var entry = Data()
        for field in [grantID, subjectUser, seatDeviceUUID, grantClass.rawValue] {
            CeremonyRequest.appendLengthPrefixed(Data(field.utf8), to: &entry)
        }
        var value = notBeforeUnix.bigEndian
        withUnsafeBytes(of: &value) { entry.append(contentsOf: $0) }
        value = expiresAtUnix.bigEndian
        withUnsafeBytes(of: &value) { entry.append(contentsOf: $0) }
        entry.append(useCount == nil ? 0 : 1)
        if let useCount {
            var uses = useCount.bigEndian
            withUnsafeBytes(of: &uses) { entry.append(contentsOf: $0) }
        }
        entry.append(humanInLoop ? 1 : 0)
        CeremonyRequest.appendLengthPrefixed(binding.digestFold, to: &entry)
        return entry
    }
}

extension CeremonyRequest.GrantBinding {
    /// The binding's fold: every dimension in prost-tag order, sets as
    /// counted length-prefixed blocks, flags as single bytes — so a delta
    /// in any dimension (or any set boundary) is a different fold.
    fileprivate var digestFold: Data {
        var fold = Data()
        func lpBlock(_ items: [String]) {
            var count = UInt64(items.count).bigEndian
            withUnsafeBytes(of: &count) { fold.append(contentsOf: $0) }
            for item in items {
                CeremonyRequest.appendLengthPrefixed(Data(item.utf8), to: &fold)
            }
        }
        switch self {
        case .sshAdmission(let b):
            lpBlock(b.dialerDeviceUUIDs)
            lpBlock(b.targetServices)
        case .sshSigning(let b):
            fold.append(b.allowSelfRequester ? 1 : 0)
            lpBlock(b.requesterDeviceUUIDs)
            lpBlock(b.keyFingerprints)
            lpBlock(b.kinds)
            fold.append(b.anyUser ? 1 : 0)
            lpBlock(b.users)
            fold.append(b.anyDestination ? 1 : 0)
            lpBlock(b.destHostkeyFingerprints)
            fold.append(b.allowUnboundDestination ? 1 : 0)
            lpBlock(b.sshsigNamespaces)
        case .inferenceEgress(let b):
            var count = UInt64(b.providerScopes.count).bigEndian
            withUnsafeBytes(of: &count) { fold.append(contentsOf: $0) }
            for scope in b.providerScopes {
                CeremonyRequest.appendLengthPrefixed(Data(scope.provider.utf8), to: &fold)
                fold.append(scope.anyEndpointHost ? 1 : 0)
                CeremonyRequest.appendLengthPrefixed(
                    Data(scope.endpointHost.utf8), to: &fold)
                fold.append(scope.anyModel ? 1 : 0)
                lpBlock(scope.models)
            }
            fold.append(b.anyRequestClass ? 1 : 0)
            lpBlock(b.requestClasses)
        }
        return fold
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
        self.init(
            endpointIDHex: try container.decode(String.self, forKey: .endpointIDHex),
            capabilityPubkeyHex: try container.decodeIfPresent(
                String.self, forKey: .capabilityPubkeyHex),
            proposedPetname: petname)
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
        case grants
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
            // An empty slot is "no key" and never collides (the
            // certificate crate's rule): several keyless members coexist.
            guard capabilityHex.isEmpty || capabilities.insert(capabilityHex).inserted else {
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
            guard capabilityHex.isEmpty || capabilities.insert(capabilityHex).inserted else {
                throw CeremonyRequestError.duplicateCapabilityKey(member.label)
            }
        }
        // `relays` is REQUIRED and may be empty: a missing key is a stale
        // composer, refused loudly — never read as "no change" or
        // "no relays".
        guard let relays = try container.decodeIfPresent([Relay].self, forKey: .relays) else {
            throw CeremonyRequestError.missingRelays
        }
        // Mint's own input rule first, so this door refuses what mint
        // refuses; a refused entry is named by position, never by its text.
        for (index, relay) in relays.enumerated() {
            if let reason = try MeshCertFFI.relayEntryInputError(
                name: relay.name, url: relay.url, region: relay.region ?? "")
            {
                throw CeremonyRequestError.badRelayEntry(index + 1, reason)
            }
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
        // `grants` is REQUIRED (v5): a missing key is a stale v4 composer,
        // refused loudly — never read as "the plane untouched" (which is a
        // STATED op, exactly so absence stays distinguishable from it).
        guard container.contains(.grants) else {
            throw CeremonyRequestError.missingGrants
        }
        let grants = try container.decode(Grants.self, forKey: .grants)
        self.version = version
        self.ceremonyID = ceremonyID
        self.installedEpoch = installedEpoch
        self.existing = existing
        self.new = new
        self.relays = relays
        self.grants = grants
    }
}

// MARK: - The v5 grant-block decode (gortyn/1.1 Chunk E)

/// A string-only CodingKey for enumerating PRESENT keys: the closure that
/// `JSONDecoder`'s silent unknown-key tolerance cannot give — inside the
/// grant block every level refuses an unknown key by name, with the
/// signer-owned fields called out with their own reasons.
private struct AnyKey: CodingKey, Equatable {
    let stringValue: String
    var intValue: Int? { nil }
    init(_ string: String) { self.stringValue = string }
    init?(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }
}

/// The rail-wide integer ceiling: every integer in a ceremony request must
/// be exactly representable in a JSON number (`GRANT_SET_MAX_SEQ`'s
/// reasoning applied rail-wide — a value a JS-family reader would silently
/// round is a value two readers can disagree about).
private let jsonSafeMax: UInt64 = (1 << 53) - 1

/// The binding rules MIRRORED from `proxenos-grants` (`check_set` /
/// `check_wildcard` / the vocabularies / the ceilings). Pre-validation:
/// the crate re-enforces authoritatively inside the FFI at mint — the v4
/// split of duties. Set ORDER is refused, never repaired: the array the
/// approver reads must be byte-order-identical to what the crate signs.
private enum GrantBindingRules {
    static let maxStringBytes = 128
    static let maxSetLen = 64
    static let maxTotalRows = 256
    static let signKinds = ["userauth", "sshsig"]
    static let requestClasses = ["small", "mid", "large", "frontier"]
    static let targetServices = ["ssh"]

    /// Sorted strictly ascending BY UTF-8 BYTES (the crate compares byte
    /// order; Swift's `<` on String is Unicode-canonical order and would
    /// disagree on non-ASCII members), duplicate-free, bounded, members
    /// non-empty/renderable/within the string ceiling.
    static func checkSet(
        _ set: [String], field: String, required: Bool, grant: String
    ) throws {
        if required && set.isEmpty {
            throw CeremonyRequestError.emptyBindingDimension(grant, field)
        }
        if set.count > maxSetLen {
            throw CeremonyRequestError.bindingSetTooLarge(grant, field)
        }
        var previous: [UInt8]?
        for member in set {
            let bytes = Array(member.utf8)
            if member.isEmpty || bytes.count > maxStringBytes {
                throw CeremonyRequestError.malformedBinding(
                    grant, "\(field) member \(member.prefix(24))… is empty or over "
                        + "\(maxStringBytes) bytes")
            }
            if !DeviceIdentity.grantV1StringHasAllowedScalars(member) {
                throw CeremonyRequestError.malformedBinding(
                    grant, "\(field) member carries a scalar the frozen rule refuses")
            }
            if let previous, !previous.lexicographicallyPrecedes(bytes) {
                throw CeremonyRequestError.unsortedBindingSet(grant, field)
            }
            previous = bytes
        }
    }

    /// The device-uuid dimensions carry the canonical grammar per element,
    /// on top of the shared set rules.
    static func checkUUIDSet(
        _ set: [String], field: String, required: Bool, grant: String
    ) throws {
        try checkSet(set, field: field, required: required, grant: grant)
        for member in set where !DeviceIdentity.isCanonicalDeviceUUID(member) {
            throw CeremonyRequestError.malformedBinding(
                grant, "\(field) member \(member) is not a canonical device UUID")
        }
    }

    /// An "any" flag and its set: mutually exclusive, jointly exhaustive.
    static func checkWildcard(
        _ any: Bool, _ set: [String], field: String, grant: String
    ) throws {
        switch (any, set.isEmpty) {
        case (true, true):
            return
        case (false, false):
            try checkSet(set, field: field, required: true, grant: grant)
        case (true, false):
            throw CeremonyRequestError.ambiguousWildcard(grant, field)
        case (false, true):
            throw CeremonyRequestError.emptyBindingDimension(grant, field)
        }
    }

    static func checkVocabulary(
        _ set: [String], vocabulary: [String], field: String, grant: String
    ) throws {
        for member in set where !vocabulary.contains(member) {
            throw CeremonyRequestError.malformedBinding(
                grant, "\(field) value \(member) is outside the closed vocabulary "
                    + "\(vocabulary)")
        }
    }

    /// An OpenSSH SHA-256 fingerprint: `SHA256:` + exactly 43 unpadded
    /// base64 characters whose final sextet's two low bits are zero.
    static func checkFingerprints(_ set: [String], grant: String) throws {
        for fingerprint in set {
            guard fingerprint.hasPrefix("SHA256:") else {
                throw CeremonyRequestError.badFingerprint(grant, fingerprint)
            }
            let b64 = Array(fingerprint.dropFirst("SHA256:".count).utf8)
            func value(_ c: UInt8) -> UInt8? {
                switch c {
                case UInt8(ascii: "A")...UInt8(ascii: "Z"): return c - UInt8(ascii: "A")
                case UInt8(ascii: "a")...UInt8(ascii: "z"):
                    return c - UInt8(ascii: "a") + 26
                case UInt8(ascii: "0")...UInt8(ascii: "9"):
                    return c - UInt8(ascii: "0") + 52
                case UInt8(ascii: "+"): return 62
                case UInt8(ascii: "/"): return 63
                default: return nil
                }
            }
            guard b64.count == 43, b64.allSatisfy({ value($0) != nil }),
                let last = value(b64[42]), last & 0b11 == 0
            else {
                throw CeremonyRequestError.badFingerprint(grant, fingerprint)
            }
        }
    }

    /// The composition-triple lint on a pinned endpoint host (the
    /// arming-runbook §2 triple, decoder-side): lowercase; none of
    /// `/ @ [ ]` or whitespace; `:` only when the WHOLE string parses as
    /// an IPv6 address — "no port" checkable without banning `::1`. A
    /// wrong-but-well-formed host stays invisible here by design (the
    /// audit-mode soak is the operational control).
    static func checkEndpointHost(_ host: String, grant: String) throws {
        let bytes = Array(host.utf8)
        if bytes.contains(where: { (UInt8(ascii: "A")...UInt8(ascii: "Z")).contains($0) }) {
            throw CeremonyRequestError.badEndpointHost(
                grant, "\(host) carries uppercase — the seat derives lowercase")
        }
        if host.contains(where: {
            $0 == "/" || $0 == "@" || $0 == "[" || $0 == "]" || $0.isWhitespace
        }) {
            throw CeremonyRequestError.badEndpointHost(
                grant, "\(host) carries a scheme/userinfo/bracket/whitespace byte — "
                    + "the seat derives the bare host only")
        }
        if host.contains(":") && !isIPv6Literal(host) {
            throw CeremonyRequestError.badEndpointHost(
                grant, "\(host) carries a colon but is not an IPv6 literal — a port "
                    + "is never part of the derived host")
        }
    }

    static func isIPv6Literal(_ value: String) -> Bool {
        var address = in6_addr()
        return value.withCString { inet_pton(AF_INET6, $0, &address) == 1 }
    }

    /// The composer's grant_id grammar, mirrored: one or more lowercase
    /// ASCII alphanumeric segments separated by single hyphens, ≤ 128
    /// bytes. Returns the refusal reason; `nil` = canonical.
    static func grantIDError(_ id: String) -> String? {
        let bytes = Array(id.utf8)
        if bytes.isEmpty { return "empty" }
        if bytes.count > 128 { return "longer than 128 bytes" }
        func alnum(_ b: UInt8) -> Bool {
            (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(b)
                || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(b)
        }
        if !bytes.allSatisfy({ alnum($0) || $0 == UInt8(ascii: "-") }) {
            return "only lowercase ASCII alphanumerics and hyphens are allowed"
        }
        if !alnum(bytes.first!) || !alnum(bytes.last!) {
            return "must start and end with an alphanumeric"
        }
        if id.contains("--") { return "no doubled hyphens" }
        return nil
    }
}

/// Strict-container plumbing shared by every grant-block level.
extension KeyedDecodingContainer where K == AnyKey {
    /// Refuse unknown keys by name — the signer-owned fields with their
    /// own reasons (they are refusals of INTENT, not spelling).
    fileprivate func refuseUnknownKeys(allowed: [String], where context: String) throws {
        for key in allKeys where !allowed.contains(key.stringValue) {
            switch key.stringValue {
            case "seq":
                throw CeremonyRequestError.grantSeqSmuggled(context)
            case "issued_at", "issued_at_unix":
                throw CeremonyRequestError.grantIssuedAtSmuggled(context)
            case "scope_device_uuid":
                throw CeremonyRequestError.grantScopeSmuggled(context)
            default:
                throw CeremonyRequestError.grantsUnknownField(context, key.stringValue)
            }
        }
    }

    fileprivate func jsonSafeU64(_ key: String, where context: String) throws -> UInt64 {
        guard let value = try decodeIfPresent(UInt64.self, forKey: AnyKey(key)) else {
            throw CeremonyRequestError.grantsMissingField(context, key)
        }
        guard value <= jsonSafeMax else {
            throw CeremonyRequestError.integerNotJSONSafe(context, key)
        }
        return value
    }

    fileprivate func requiredString(_ key: String, where context: String) throws -> String {
        guard let value = try decodeIfPresent(String.self, forKey: AnyKey(key)) else {
            throw CeremonyRequestError.grantsMissingField(context, key)
        }
        return value
    }

    fileprivate func requiredBool(_ key: String, where context: String) throws -> Bool {
        guard let value = try decodeIfPresent(Bool.self, forKey: AnyKey(key)) else {
            throw CeremonyRequestError.grantsMissingField(context, key)
        }
        return value
    }

    fileprivate func requiredStrings(_ key: String, where context: String) throws -> [String] {
        guard let value = try decodeIfPresent([String].self, forKey: AnyKey(key)) else {
            throw CeremonyRequestError.grantsMissingField(context, key)
        }
        return value
    }
}

extension CeremonyRequest.Grants: Codable {
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: AnyKey.self)
        guard let op = try container.decodeIfPresent(String.self, forKey: AnyKey("op"))
        else {
            throw CeremonyRequestError.missingGrantOp
        }
        switch op {
        case "none":
            // Exactly one key: extra keys beside "none" would be fields
            // the approval screen never shows.
            try container.refuseUnknownKeys(allowed: ["op"], where: "grants")
            self = .none
        case "replace":
            try container.refuseUnknownKeys(
                allowed: ["op", "installed_seq", "refresh_interval_secs", "records"],
                where: "grants")
            let installedSeq = try container.jsonSafeU64("installed_seq", where: "grants")
            var refresh: UInt64?
            if container.contains(AnyKey("refresh_interval_secs")) {
                let value = try container.jsonSafeU64(
                    "refresh_interval_secs", where: "grants")
                guard value > 0 else {
                    throw CeremonyRequestError.zeroRefreshInterval
                }
                refresh = value
            }
            guard
                let records = try container.decodeIfPresent(
                    [CeremonyRequest.GrantRecord].self, forKey: AnyKey("records"))
            else {
                throw CeremonyRequestError.grantsMissingField("grants", "records")
            }
            guard records.count <= 1024 else {
                throw CeremonyRequestError.tooManyGrantRecords(records.count)
            }
            var ids = Set<String>()
            for record in records where !ids.insert(record.grantID).inserted {
                throw CeremonyRequestError.duplicateGrantID(record.grantID)
            }
            self = .replace(
                CeremonyRequest.GrantsReplace(
                    installedSeq: installedSeq,
                    refreshIntervalSecs: refresh,
                    records: records))
        default:
            throw CeremonyRequestError.unknownGrantOp(op)
        }
    }

    /// The composer's exact wire shape back out (Codable synthesis on
    /// `CeremonyRequest` needs Encodable; the phone never exports one).
    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: AnyKey.self)
        switch self {
        case .none:
            try container.encode("none", forKey: AnyKey("op"))
        case .replace(let replace):
            try container.encode("replace", forKey: AnyKey("op"))
            try container.encode(replace.installedSeq, forKey: AnyKey("installed_seq"))
            try container.encodeIfPresent(
                replace.refreshIntervalSecs, forKey: AnyKey("refresh_interval_secs"))
            try container.encode(replace.records, forKey: AnyKey("records"))
        }
    }
}

extension CeremonyRequest.GrantRecord: Codable {
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: AnyKey.self)
        // The id first, so every later refusal can NAME the grant.
        guard
            let grantID = try container.decodeIfPresent(
                String.self, forKey: AnyKey("grant_id"))
        else {
            throw CeremonyRequestError.grantsMissingField("a grant record", "grant_id")
        }
        if let reason = GrantBindingRules.grantIDError(grantID) {
            throw CeremonyRequestError.badGrantID(grantID, reason)
        }
        try container.refuseUnknownKeys(
            allowed: [
                "grant_id", "subject_user", "seat_device_uuid", "class", "binding",
                "not_before_unix", "expires_at_unix", "use_count", "human_in_loop",
            ],
            where: "grant \(grantID)")

        let subjectUser = try container.requiredString(
            "subject_user", where: "grant \(grantID)")
        guard DeviceIdentity.isCanonicalDeviceUUID(subjectUser) else {
            throw CeremonyRequestError.nonCanonicalGrantSubject(grantID, subjectUser)
        }
        let seat = try container.requiredString(
            "seat_device_uuid", where: "grant \(grantID)")
        guard DeviceIdentity.isCanonicalDeviceUUID(seat) else {
            throw CeremonyRequestError.nonCanonicalGrantSeat(grantID, seat)
        }

        let classString = try container.requiredString("class", where: "grant \(grantID)")
        guard let grantClass = CeremonyRequest.GrantClass(rawValue: classString) else {
            if classString == "privileged-command" {
                throw CeremonyRequestError.grantClassHasNoCodec(grantID)
            }
            throw CeremonyRequestError.unknownGrantClass(grantID, classString)
        }

        let notBefore = try container.jsonSafeU64(
            "not_before_unix", where: "grant \(grantID)")
        let expiresAt = try container.jsonSafeU64(
            "expires_at_unix", where: "grant \(grantID)")
        guard expiresAt > notBefore else {
            throw CeremonyRequestError.badGrantWindow(
                grantID,
                "expires_at_unix (\(expiresAt)) must be strictly after not_before_unix "
                    + "(\(notBefore))")
        }
        guard expiresAt - notBefore <= grantClass.maxValiditySeconds else {
            throw CeremonyRequestError.badGrantWindow(
                grantID,
                "the \(expiresAt - notBefore)s window exceeds the "
                    + "\(classString) class ceiling of "
                    + "\(grantClass.maxValiditySeconds)s")
        }

        var useCount: UInt32?
        if container.contains(AnyKey("use_count")) {
            let value = try container.jsonSafeU64("use_count", where: "grant \(grantID)")
            guard value > 0 else {
                throw CeremonyRequestError.zeroGrantUseCount(grantID)
            }
            guard let bounded = UInt32(exactly: value) else {
                throw CeremonyRequestError.useCountBeyondBudgetRange(grantID)
            }
            useCount = bounded
        }
        guard
            let humanInLoop = try container.decodeIfPresent(
                Bool.self, forKey: AnyKey("human_in_loop"))
        else {
            // REQUIRED, never defaulted: defaulting would be the fail-open
            // direction — an absent mark reading as auto-allow.
            throw CeremonyRequestError.missingHumanInLoop(grantID)
        }

        guard container.contains(AnyKey("binding")) else {
            throw CeremonyRequestError.grantsMissingField("grant \(grantID)", "binding")
        }
        let bindingContainer = try container.nestedContainer(
            keyedBy: AnyKey.self, forKey: AnyKey("binding"))
        let binding = try CeremonyRequest.GrantBinding(
            from: bindingContainer, grantClass: grantClass, grantID: grantID)

        self.grantID = grantID
        self.subjectUser = subjectUser
        self.seatDeviceUUID = seat
        self.grantClass = grantClass
        self.binding = binding
        self.notBeforeUnix = notBefore
        self.expiresAtUnix = expiresAt
        self.useCount = useCount
        self.humanInLoop = humanInLoop
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: AnyKey.self)
        try container.encode(grantID, forKey: AnyKey("grant_id"))
        try container.encode(subjectUser, forKey: AnyKey("subject_user"))
        try container.encode(seatDeviceUUID, forKey: AnyKey("seat_device_uuid"))
        try container.encode(grantClass.rawValue, forKey: AnyKey("class"))
        try binding.encode(into: &container)
        try container.encode(notBeforeUnix, forKey: AnyKey("not_before_unix"))
        try container.encode(expiresAtUnix, forKey: AnyKey("expires_at_unix"))
        try container.encodeIfPresent(useCount, forKey: AnyKey("use_count"))
        try container.encode(humanInLoop, forKey: AnyKey("human_in_loop"))
    }
}

extension CeremonyRequest.GrantBinding {
    /// Decode + validate one class's binding from its strict container —
    /// the class selects the grammar, exactly as the profile selects the
    /// codec crate-side.
    fileprivate init(
        from container: KeyedDecodingContainer<AnyKey>,
        grantClass: CeremonyRequest.GrantClass,
        grantID: String
    ) throws {
        let grant = grantID
        switch grantClass {
        case .sshAdmission:
            try container.refuseUnknownKeys(
                allowed: ["dialer_device_uuids", "target_services"],
                where: "grant \(grant) binding")
            let dialers = try container.requiredStrings(
                "dialer_device_uuids", where: "grant \(grant) binding")
            let services = try container.requiredStrings(
                "target_services", where: "grant \(grant) binding")
            try GrantBindingRules.checkUUIDSet(
                dialers, field: "dialer_device_uuids", required: true, grant: grant)
            try GrantBindingRules.checkSet(
                services, field: "target_services", required: true, grant: grant)
            try GrantBindingRules.checkVocabulary(
                services, vocabulary: GrantBindingRules.targetServices,
                field: "target_services", grant: grant)
            self = .sshAdmission(
                CeremonyRequest.SSHAdmissionBinding(
                    dialerDeviceUUIDs: dialers, targetServices: services))

        case .sshSigning:
            try container.refuseUnknownKeys(
                allowed: [
                    "allow_self_requester", "requester_device_uuids",
                    "key_fingerprints", "kinds", "any_user", "users",
                    "any_destination", "dest_hostkey_fingerprints",
                    "allow_unbound_destination", "sshsig_namespaces",
                ],
                where: "grant \(grant) binding")
            let binding = CeremonyRequest.SSHSigningBinding(
                allowSelfRequester: try container.requiredBool(
                    "allow_self_requester", where: "grant \(grant) binding"),
                requesterDeviceUUIDs: try container.requiredStrings(
                    "requester_device_uuids", where: "grant \(grant) binding"),
                keyFingerprints: try container.requiredStrings(
                    "key_fingerprints", where: "grant \(grant) binding"),
                kinds: try container.requiredStrings(
                    "kinds", where: "grant \(grant) binding"),
                anyUser: try container.requiredBool(
                    "any_user", where: "grant \(grant) binding"),
                users: try container.requiredStrings(
                    "users", where: "grant \(grant) binding"),
                anyDestination: try container.requiredBool(
                    "any_destination", where: "grant \(grant) binding"),
                destHostkeyFingerprints: try container.requiredStrings(
                    "dest_hostkey_fingerprints", where: "grant \(grant) binding"),
                allowUnboundDestination: try container.requiredBool(
                    "allow_unbound_destination", where: "grant \(grant) binding"),
                sshsigNamespaces: try container.requiredStrings(
                    "sshsig_namespaces", where: "grant \(grant) binding"))
            try Self.validate(binding, grant: grant)
            self = .sshSigning(binding)

        case .inferenceEgress:
            try container.refuseUnknownKeys(
                allowed: ["provider_scopes", "any_request_class", "request_classes"],
                where: "grant \(grant) binding")
            guard container.contains(AnyKey("provider_scopes")) else {
                throw CeremonyRequestError.grantsMissingField(
                    "grant \(grant) binding", "provider_scopes")
            }
            var scopesContainer = try container.nestedUnkeyedContainer(
                forKey: AnyKey("provider_scopes"))
            var scopes: [CeremonyRequest.GrantProviderScope] = []
            while !scopesContainer.isAtEnd {
                let scope = try scopesContainer.nestedContainer(keyedBy: AnyKey.self)
                try scope.refuseUnknownKeys(
                    allowed: [
                        "provider", "any_endpoint_host", "endpoint_host", "any_model",
                        "models",
                    ],
                    where: "grant \(grant) provider scope")
                scopes.append(
                    CeremonyRequest.GrantProviderScope(
                        provider: try scope.requiredString(
                            "provider", where: "grant \(grant) provider scope"),
                        anyEndpointHost: try scope.requiredBool(
                            "any_endpoint_host", where: "grant \(grant) provider scope"),
                        endpointHost: try scope.requiredString(
                            "endpoint_host", where: "grant \(grant) provider scope"),
                        anyModel: try scope.requiredBool(
                            "any_model", where: "grant \(grant) provider scope"),
                        models: try scope.requiredStrings(
                            "models", where: "grant \(grant) provider scope")))
            }
            let binding = CeremonyRequest.InferenceEgressBinding(
                providerScopes: scopes,
                anyRequestClass: try container.requiredBool(
                    "any_request_class", where: "grant \(grant) binding"),
                requestClasses: try container.requiredStrings(
                    "request_classes", where: "grant \(grant) binding"))
            try Self.validate(binding, grant: grant)
            self = .inferenceEgress(binding)
        }
    }

    /// The kind-scoped structural rules, mirrored from the crate's
    /// `SshSigningBindingV1::validate`.
    private static func validate(
        _ binding: CeremonyRequest.SSHSigningBinding, grant: String
    ) throws {
        if !binding.allowSelfRequester && binding.requesterDeviceUUIDs.isEmpty {
            throw CeremonyRequestError.emptyBindingDimension(grant, "requester")
        }
        try GrantBindingRules.checkUUIDSet(
            binding.requesterDeviceUUIDs, field: "requester_device_uuids",
            required: false, grant: grant)
        try GrantBindingRules.checkSet(
            binding.keyFingerprints, field: "key_fingerprints", required: true,
            grant: grant)
        try GrantBindingRules.checkFingerprints(binding.keyFingerprints, grant: grant)
        try GrantBindingRules.checkSet(
            binding.kinds, field: "kinds", required: true, grant: grant)
        try GrantBindingRules.checkVocabulary(
            binding.kinds, vocabulary: GrantBindingRules.signKinds, field: "kinds",
            grant: grant)

        let userauth = binding.kinds.contains("userauth")
        let sshsig = binding.kinds.contains("sshsig")
        if userauth {
            try GrantBindingRules.checkWildcard(
                binding.anyUser, binding.users, field: "users", grant: grant)
            if !binding.anyDestination && binding.destHostkeyFingerprints.isEmpty
                && !binding.allowUnboundDestination
            {
                throw CeremonyRequestError.emptyBindingDimension(grant, "destination")
            }
            if binding.anyDestination && !binding.destHostkeyFingerprints.isEmpty {
                throw CeremonyRequestError.ambiguousWildcard(grant, "destination")
            }
            try GrantBindingRules.checkSet(
                binding.destHostkeyFingerprints, field: "dest_hostkey_fingerprints",
                required: false, grant: grant)
            try GrantBindingRules.checkFingerprints(
                binding.destHostkeyFingerprints, grant: grant)
        } else if binding.anyUser || !binding.users.isEmpty || binding.anyDestination
            || !binding.destHostkeyFingerprints.isEmpty
            || binding.allowUnboundDestination
        {
            throw CeremonyRequestError.malformedBinding(
                grant, "userauth-scoped dimensions on a grant whose kinds do not "
                    + "cover userauth would render as constraints that constrain "
                    + "nothing")
        }
        if sshsig {
            try GrantBindingRules.checkSet(
                binding.sshsigNamespaces, field: "sshsig_namespaces", required: true,
                grant: grant)
        } else if !binding.sshsigNamespaces.isEmpty {
            throw CeremonyRequestError.malformedBinding(
                grant, "sshsig_namespaces on a grant whose kinds do not cover sshsig")
        }
        let rows = binding.requesterDeviceUUIDs.count + binding.keyFingerprints.count
            + binding.kinds.count + binding.users.count
            + binding.destHostkeyFingerprints.count + binding.sshsigNamespaces.count
        if rows > GrantBindingRules.maxTotalRows {
            throw CeremonyRequestError.tooManyBindingRows(grant)
        }
    }

    /// The scope-pair and ordering rules, mirrored from the crate's
    /// `InferenceEgressBindingV1::validate`.
    private static func validate(
        _ binding: CeremonyRequest.InferenceEgressBinding, grant: String
    ) throws {
        if binding.providerScopes.isEmpty {
            throw CeremonyRequestError.emptyBindingDimension(grant, "provider_scopes")
        }
        if binding.providerScopes.count > GrantBindingRules.maxSetLen {
            throw CeremonyRequestError.bindingSetTooLarge(grant, "provider_scopes")
        }
        var previousKey: (provider: [UInt8], anyHost: Bool, host: [UInt8])?
        for scope in binding.providerScopes {
            let providerBytes = Array(scope.provider.utf8)
            if scope.provider.isEmpty
                || providerBytes.count > GrantBindingRules.maxStringBytes
                || !DeviceIdentity.grantV1StringHasAllowedScalars(scope.provider)
            {
                throw CeremonyRequestError.malformedBinding(
                    grant, "provider \(scope.provider.prefix(24)) is empty, oversized, "
                        + "or unrenderable")
            }
            // The scalar twin of the wildcard rule: the bit and the host
            // are mutually exclusive and jointly exhaustive.
            switch (scope.anyEndpointHost, scope.endpointHost.isEmpty) {
            case (true, true):
                break
            case (false, false):
                let hostBytes = Array(scope.endpointHost.utf8)
                if hostBytes.count > GrantBindingRules.maxStringBytes
                    || !DeviceIdentity.grantV1StringHasAllowedScalars(scope.endpointHost)
                {
                    throw CeremonyRequestError.malformedBinding(
                        grant, "endpoint_host is oversized or unrenderable")
                }
                try GrantBindingRules.checkEndpointHost(scope.endpointHost, grant: grant)
            case (true, false):
                throw CeremonyRequestError.ambiguousWildcard(grant, "endpoint_host")
            case (false, true):
                throw CeremonyRequestError.emptyBindingDimension(grant, "endpoint_host")
            }
            // Canonical scope order — one scope per (provider, host), so a
            // model set is never split across rows the screen shows as
            // unrelated.
            let key = (
                provider: providerBytes, anyHost: scope.anyEndpointHost,
                host: Array(scope.endpointHost.utf8)
            )
            if let previous = previousKey {
                let ascending =
                    previous.provider.lexicographicallyPrecedes(key.provider)
                    || (previous.provider == key.provider
                        && ((!previous.anyHost && key.anyHost)
                            || (previous.anyHost == key.anyHost
                                && previous.host.lexicographicallyPrecedes(key.host))))
                if !ascending {
                    throw CeremonyRequestError.unsortedBindingSet(
                        grant, "provider_scopes")
                }
            }
            previousKey = key
            try GrantBindingRules.checkWildcard(
                scope.anyModel, scope.models, field: "models", grant: grant)
        }
        try GrantBindingRules.checkWildcard(
            binding.anyRequestClass, binding.requestClasses, field: "request_classes",
            grant: grant)
        if !binding.anyRequestClass {
            try GrantBindingRules.checkVocabulary(
                binding.requestClasses, vocabulary: GrantBindingRules.requestClasses,
                field: "request_classes", grant: grant)
        }
        let rows = binding.providerScopes.count
            + binding.providerScopes.reduce(0) { $0 + $1.models.count }
            + binding.requestClasses.count
        if rows > GrantBindingRules.maxTotalRows {
            throw CeremonyRequestError.tooManyBindingRows(grant)
        }
    }

    /// The composer's wire keys back out (the Encodable half; field names
    /// mirror the prost structs one key per tag).
    fileprivate func encode(into container: inout KeyedEncodingContainer<AnyKey>) throws {
        var binding = container.nestedContainer(
            keyedBy: AnyKey.self, forKey: AnyKey("binding"))
        switch self {
        case .sshAdmission(let b):
            try binding.encode(b.dialerDeviceUUIDs, forKey: AnyKey("dialer_device_uuids"))
            try binding.encode(b.targetServices, forKey: AnyKey("target_services"))
        case .sshSigning(let b):
            try binding.encode(
                b.allowSelfRequester, forKey: AnyKey("allow_self_requester"))
            try binding.encode(
                b.requesterDeviceUUIDs, forKey: AnyKey("requester_device_uuids"))
            try binding.encode(b.keyFingerprints, forKey: AnyKey("key_fingerprints"))
            try binding.encode(b.kinds, forKey: AnyKey("kinds"))
            try binding.encode(b.anyUser, forKey: AnyKey("any_user"))
            try binding.encode(b.users, forKey: AnyKey("users"))
            try binding.encode(b.anyDestination, forKey: AnyKey("any_destination"))
            try binding.encode(
                b.destHostkeyFingerprints, forKey: AnyKey("dest_hostkey_fingerprints"))
            try binding.encode(
                b.allowUnboundDestination, forKey: AnyKey("allow_unbound_destination"))
            try binding.encode(b.sshsigNamespaces, forKey: AnyKey("sshsig_namespaces"))
        case .inferenceEgress(let b):
            var scopes = binding.nestedUnkeyedContainer(forKey: AnyKey("provider_scopes"))
            for scope in b.providerScopes {
                var s = scopes.nestedContainer(keyedBy: AnyKey.self)
                try s.encode(scope.provider, forKey: AnyKey("provider"))
                try s.encode(scope.anyEndpointHost, forKey: AnyKey("any_endpoint_host"))
                try s.encode(scope.endpointHost, forKey: AnyKey("endpoint_host"))
                try s.encode(scope.anyModel, forKey: AnyKey("any_model"))
                try s.encode(scope.models, forKey: AnyKey("models"))
            }
            try binding.encode(b.anyRequestClass, forKey: AnyKey("any_request_class"))
            try binding.encode(b.requestClasses, forKey: AnyKey("request_classes"))
        }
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
    case badCapabilityKey(String)
    case capabilityEqualsEndpoint(String)
    case duplicateCapabilityKey(String)
    case missingRelays
    case badRelayName
    case badRelayURL(String)
    /// `(position, reason)`: the 1-based entry and mint's own refusal.
    case badRelayEntry(Int, String)
    case duplicateRelayName(String)
    case duplicateRelayURL(String)

    // --- the v5 grant block (gortyn/1.1 Chunk E) ---
    case missingGrants
    case missingGrantOp
    case unknownGrantOp(String)
    /// `(where)` — the signer-owned fields, refused by PRESENCE.
    case grantSeqSmuggled(String)
    case grantIssuedAtSmuggled(String)
    case grantScopeSmuggled(String)
    /// `(where, key)` — any other unknown key inside the grant block.
    case grantsUnknownField(String, String)
    /// `(where, key)` — a required grant-block field is absent.
    case grantsMissingField(String, String)
    /// `(id, reason)`
    case badGrantID(String, String)
    case duplicateGrantID(String)
    /// `(grant, class)`
    case unknownGrantClass(String, String)
    case grantClassHasNoCodec(String)
    /// `(grant, value)`
    case nonCanonicalGrantSubject(String, String)
    case nonCanonicalGrantSeat(String, String)
    /// `(grant, reason)`
    case badGrantWindow(String, String)
    case zeroGrantUseCount(String)
    case useCountBeyondBudgetRange(String)
    case missingHumanInLoop(String)
    /// `(grant, reason)`
    case malformedBinding(String, String)
    /// `(grant, field)`
    case emptyBindingDimension(String, String)
    case bindingSetTooLarge(String, String)
    case unsortedBindingSet(String, String)
    case ambiguousWildcard(String, String)
    /// `(grant, value)`
    case badFingerprint(String, String)
    /// `(grant, reason)`
    case badEndpointHost(String, String)
    /// `(where, field)`
    case integerNotJSONSafe(String, String)
    case tooManyGrantRecords(Int)
    case zeroRefreshInterval
    case tooManyBindingRows(String)

    var errorDescription: String? {
        switch self {
        case .unversioned:
            return "The request carries no version — refusing to guess its format."
        case .unsupportedVersion(let version):
            return "Unknown request version \(version) (this app understands version "
                + "\(CeremonyRequest.supportedVersion); versions 1–4 are refused — "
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
        case .badRelayEntry(let position, let reason):
            return "Relay entry \(position) is refused: \(reason)."
        case .duplicateRelayName(let name):
            return "Relay name “\(name)” appears more than once."
        case .duplicateRelayURL(let name):
            return "Relay “\(name)” repeats another relay's URL."
        case .missingGrants:
            return "The request carries no grants key — version "
                + "\(CeremonyRequest.supportedVersion) requires it (a ceremony that "
                + "leaves the grant plane untouched STATES {\"op\":\"none\"}; a missing "
                + "key is a stale composer)."
        case .missingGrantOp:
            return "The grants block carries no op — the discriminant is required and "
                + "closed, never null, never absence-as-meaning."
        case .unknownGrantOp(let op):
            return "Unknown grants op “\(op)” — this app understands “none” and "
                + "“replace” only."
        case .grantSeqSmuggled(let context):
            return "\(context) carries “seq” — the SIGNER owns the sequence (this "
                + "phone signs its own lastSignedSeq + 1); a composer carrying one is "
                + "broken or hostile."
        case .grantIssuedAtSmuggled(let context):
            return "\(context) carries an issued-at field — this phone stamps its own "
                + "clock; a composer carrying one is broken or hostile."
        case .grantScopeSmuggled(let context):
            return "\(context) carries “scope_device_uuid” — one set per fleet is the "
                + "composed default; a scoped set cannot be composed through this rail."
        case .grantsUnknownField(let context, let key):
            return "\(context) carries an unknown field “\(key)” — a field the "
                + "approval screen never shows must not ride into a signature."
        case .grantsMissingField(let context, let key):
            return "\(context) carries no “\(key)” — the field is required."
        case .badGrantID(let id, let reason):
            return "Grant id “\(id)” is not canonical (\(reason)) — ids are the "
                + "ledger key and the revocation reference."
        case .duplicateGrantID(let id):
            return "Grant id “\(id)” appears more than once — ids are the ledger "
                + "key, so a duplicate refuses the whole import."
        case .unknownGrantClass(let grant, let cls):
            return "Grant “\(grant)” names unknown class “\(cls)”."
        case .grantClassHasNoCodec(let grant):
            return "Grant “\(grant)” names class “privileged-command”, which has no "
                + "binding codec — nothing to render means nothing a human can approve."
        case .nonCanonicalGrantSubject(let grant, let value):
            return "Grant “\(grant)” subject_user “\(value)” is not a canonical UUID."
        case .nonCanonicalGrantSeat(let grant, let value):
            return "Grant “\(grant)” seat_device_uuid “\(value)” is not a canonical "
                + "UUID."
        case .badGrantWindow(let grant, let reason):
            return "Grant “\(grant)” has an unacceptable validity window: \(reason)."
        case .zeroGrantUseCount(let grant):
            return "Grant “\(grant)” has use_count 0 — a zero-use grant authorizes "
                + "nothing; omit the field for unbounded."
        case .useCountBeyondBudgetRange(let grant):
            return "Grant “\(grant)” has a use_count beyond the 32-bit budget range."
        case .missingHumanInLoop(let grant):
            return "Grant “\(grant)” carries no human_in_loop — the mark is required "
                + "and never defaulted (an absent mark reading as auto-allow would be "
                + "the fail-open direction)."
        case .malformedBinding(let grant, let reason):
            return "Grant “\(grant)” has a malformed binding: \(reason)."
        case .emptyBindingDimension(let grant, let field):
            return "Grant “\(grant)” binding dimension “\(field)” names nothing — "
                + "wildcards are affirmative bits, so an empty required dimension "
                + "authorizes nothing (a puzzle grant, refused at the source)."
        case .bindingSetTooLarge(let grant, let field):
            return "Grant “\(grant)” binding set “\(field)” exceeds the ceiling — a "
                + "set nobody can read is a set nobody approved."
        case .unsortedBindingSet(let grant, let field):
            return "Grant “\(grant)” binding set “\(field)” is not sorted strictly "
                + "ascending — this phone refuses rather than sorts, so the rows the "
                + "approver reads are byte-identical to what the crate signs."
        case .ambiguousWildcard(let grant, let field):
            return "Grant “\(grant)” sets the “any” bit on “\(field)” while also "
                + "naming members — the members would read as a limit while "
                + "authorizing everything."
        case .badFingerprint(let grant, let value):
            return "Grant “\(grant)” carries a malformed key fingerprint "
                + "“\(value.prefix(24))…” — expected SHA256: plus 43 unpadded base64 "
                + "characters."
        case .badEndpointHost(let grant, let reason):
            return "Grant “\(grant)” endpoint_host fails the composition triple: "
                + "\(reason). A one-character disagreement with the seat's derivation "
                + "is a silent, total hosted-inference outage."
        case .integerNotJSONSafe(let context, let field):
            return "\(context) field “\(field)” exceeds 2^53−1 — not exactly "
                + "representable in a JSON number, so two readers could disagree."
        case .tooManyGrantRecords(let count):
            return "The grants block carries \(count) records — over the 1024-record "
                + "set ceiling."
        case .zeroRefreshInterval:
            return "refresh_interval_secs is 0 — a zero cadence declares every set "
                + "stale at birth; omit the field for no declared cadence."
        case .tooManyBindingRows(let grant):
            return "Grant “\(grant)” would put more than 256 rows on the approval "
                + "screen — a grant nobody can finish reading is a grant nobody "
                + "approved."
        }
    }
}
