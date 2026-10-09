// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The grant plane's cross-language conformance (gortyn/1.1 Chunk E, M6):
// arms over the FROZEN A3 corpus (CI's `ios` lane) — READ-ONLY, env-gated on
// PROXENOS_VECTORS_DIR. Each expressible acceptance stem's structured
// fields are restated as Swift literals and driven through the FFI
// builders; the output must equal LABEL || the committed *-payload.bin
// byte-for-byte, and the committed signatures must verify via CryptoKit
// against the committed root pub. The grant-set stem's scoped payload is
// deliberately INEXPRESSIBLE on the phone ABI (no scope parameter), so
// its arms are signature + containment checks over committed bytes.
//
// The render fixture (grant-approval-render-v1.json, committed in
// proxenos-grants) is consumed here too: structured inputs → the exact
// canonical row strings the approval surface shows.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

/// The A3 acceptance-stem literals, mirrored from the manifest
/// (crates/proxenos-mesh-cert/tests/vectors/README.md §"Launch-v1
/// acceptance artifacts") and the binding fixtures
/// (crates/proxenos-grants/tests/integration/{fixtures,vectors}.rs).
/// Shared with `produceSwiftFixture`'s grant half: the committed
/// swift-grant-v1 set carries records built from EXACTLY these values, so
/// its record payloads byte-match the committed acceptance payloads.
enum GrantVector {
    static let subject = "abcdef01-2345-4678-9abc-def012345678"
    static let seat = "00000000-0000-4000-8000-0000000000da"
    static let peer = "00000000-0000-4000-8000-00000000bee2"
    static let other = "00000000-0000-4000-8000-00000000cafe"
    static let keyFP = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    static let notBefore: UInt64 = 1_800_000_000
    static let expiresAt: UInt64 = 1_800_003_600
    static let setSeq: UInt64 = 23
    static let setIssuedAt: UInt64 = 1_800_000_123
    static let setRefreshSecs: UInt64 = 86_400

    static let admissionLabel = Data("proxenos-grant-ssh-admission-v1\u{0}".utf8)
    static let signingLabel = Data("proxenos-grant-ssh-signing-v1\u{0}".utf8)
    static let egressLabel = Data("proxenos-grant-inference-egress-v1\u{0}".utf8)
    static let setLabel = Data("proxenos-grant-set-v1\u{0}".utf8)

    static func header(id: String, useCount: UInt32?, humanInLoop: Bool)
        -> MeshCertFFI.FFIGrantRecordHeader
    {
        MeshCertFFI.FFIGrantRecordHeader(
            grantID: id, subjectUser: subject, seatDeviceUUID: seat,
            notBeforeUnix: notBefore, expiresAtUnix: expiresAt,
            useCount: useCount, humanInLoop: humanInLoop)
    }

    /// `grant-ssh-admission-v1`: two dialers (byte-sorted) × the `ssh`
    /// service; unbounded, no human gate.
    static func admissionSigningBytes() throws -> Data {
        try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
            header: header(
                id: "vector-grant-ssh-admission", useCount: nil, humanInLoop: false),
            dialerDeviceUUIDs: [peer, other],
            targetServices: ["ssh"])
    }

    /// `grant-ssh-signing-v1` (the wildcards binding): self-requester,
    /// one key, BOTH kinds, any user, any destination, namespaces
    /// file/git; the manifest's one true `human_in_loop`.
    static func signingSigningBytes() throws -> Data {
        try MeshCertFFI.grantRecordSigningBytesSSHSigning(
            header: header(
                id: "vector-grant-ssh-signing", useCount: nil, humanInLoop: true),
            allowSelfRequester: true,
            requesterDeviceUUIDs: [],
            keyFingerprints: [keyFP],
            kinds: ["sshsig", "userauth"],
            anyUser: true,
            users: [],
            anyDestination: true,
            destHostkeyFingerprints: [],
            allowUnboundDestination: false,
            sshsigNamespaces: ["file", "git"])
    }

    /// `grant-inference-egress-v1` (the -any binding): one
    /// endpoint-pinned anthropic scope with `any_model`, ×
    /// `any_request_class`; the manifest's counted budget.
    static func egressSigningBytes() throws -> Data {
        try MeshCertFFI.grantRecordSigningBytesInferenceEgress(
            header: header(
                id: "vector-grant-inference-egress", useCount: 7, humanInLoop: false),
            providerScopes: [
                MeshCertFFI.FFIProviderScope(
                    provider: "anthropic",
                    anyEndpointHost: false,
                    endpointHost: "api.anthropic.com",
                    anyModel: true,
                    models: [])
            ],
            anyRequestClass: true,
            requestClasses: [])
    }
}

struct GrantVectorConformance {
    private enum WireReadError: Error { case malformed }

    private func vectors() throws -> URL {
        URL(fileURLWithPath: try #require(vectorsDir))
    }

    private func file(_ name: String) throws -> Data {
        try Data(contentsOf: try vectors().appendingPathComponent(name))
    }

    private func rootKey() throws -> P256.Signing.PublicKey {
        try P256.Signing.PublicKey(x963Representation: try file("root-pub.sec1"))
    }

    /// Minimal test-only protobuf framing: extract the repeated
    /// length-delimited field without decoding its record bodies. The
    /// production decoder stays Rust-owned; this only recovers the committed
    /// set's opaque encoded records so the CURRENT Swift builder can be
    /// compared byte-for-byte without regenerating any fixture.
    private func lengthDelimitedFields(_ wantedTag: UInt64, from payload: Data) throws -> [Data] {
        let bytes = Array(payload)
        var index = 0
        var found: [Data] = []

        func varint() throws -> UInt64 {
            var value: UInt64 = 0
            for shift in stride(from: 0, through: 63, by: 7) {
                guard index < bytes.count else { throw WireReadError.malformed }
                let byte = bytes[index]
                index += 1
                value |= UInt64(byte & 0x7f) << UInt64(shift)
                if byte & 0x80 == 0 { return value }
            }
            throw WireReadError.malformed
        }

        while index < bytes.count {
            let key = try varint()
            let tag = key >> 3
            switch key & 0x7 {
            case 0:
                _ = try varint()
            case 1:
                guard bytes.count - index >= 8 else { throw WireReadError.malformed }
                index += 8
            case 2:
                let length = try varint()
                guard length <= UInt64(Int.max) else { throw WireReadError.malformed }
                let count = Int(length)
                guard count <= bytes.count - index else { throw WireReadError.malformed }
                if tag == wantedTag {
                    found.append(Data(bytes[index..<(index + count)]))
                }
                index += count
            case 5:
                guard bytes.count - index >= 4 else { throw WireReadError.malformed }
                index += 4
            default:
                throw WireReadError.malformed
            }
        }
        return found
    }

    private func expectSignature(
        _ sigFile: String, over message: Data, key: P256.Signing.PublicKey
    ) throws {
        let ecdsa = try P256.Signing.ECDSASignature(
            rawRepresentation: try file(sigFile))
        #expect(key.isValidSignature(ecdsa, for: message), "\(sigFile)")
    }

    /// Each expressible acceptance stem, rebuilt through the FFI from the
    /// restated literals, equals LABEL || the committed payload
    /// byte-for-byte — the field values the approver reads produce
    /// EXACTLY the bytes the fleet verifies — and the committed signature
    /// verifies over that labeled message (and never over the bare
    /// payload: the label is load-bearing).
    @Test(.enabled(if: vectorsDir != nil))
    func ffiRebuildsTheAcceptanceStemsByteExact() throws {
        let key = try rootKey()
        let stems: [(String, Data, Data)] = [
            (
                "grant-ssh-admission-v1", GrantVector.admissionLabel,
                try GrantVector.admissionSigningBytes()
            ),
            (
                "grant-ssh-signing-v1", GrantVector.signingLabel,
                try GrantVector.signingSigningBytes()
            ),
            (
                "grant-inference-egress-v1", GrantVector.egressLabel,
                try GrantVector.egressSigningBytes()
            ),
        ]
        for (stem, label, rebuilt) in stems {
            let payload = try file("\(stem)-payload.bin")
            #expect(rebuilt == label + payload, "\(stem): builder output diverged")
            try expectSignature("\(stem)-sig.bin", over: label + payload, key: key)
            let ecdsa = try P256.Signing.ECDSASignature(
                rawRepresentation: try file("\(stem)-sig.bin"))
            #expect(!key.isValidSignature(ecdsa, for: payload), "\(stem): bare payload")
        }
    }

    /// The committed Swift trio binds the CURRENT Swift set builder and
    /// assembler, not merely the three committed files to one another. The
    /// opaque records are read from the frozen signing payload in-place;
    /// this arm is read-only and never invokes the fixture producer.
    @Test(.enabled(if: vectorsDir != nil))
    func swiftSetRebuildsThroughTheCurrentWrapperByteExact() throws {
        let signing = try file("swift-grant-v1-set-signing-bytes.bin")
        #expect(signing.starts(with: GrantVector.setLabel))
        let payload = Data(signing.dropFirst(GrantVector.setLabel.count))
        let records = try lengthDelimitedFields(4, from: payload)
        #expect(records.count == 3)

        let rebuiltSigning = try MeshCertFFI.grantSetSigningBytes(
            seq: GrantVector.setSeq,
            issuedAtUnix: GrantVector.setIssuedAt,
            refreshIntervalSecs: GrantVector.setRefreshSecs,
            encodedRecords: records,
            rootPublicKeyX963: try file("swift-v3-root-pub.sec1"))
        #expect(rebuiltSigning == signing)

        let rebuiltSet = try MeshCertFFI.assembleGrantSet(
            signingBytes: signing,
            signatureRS64: try file("swift-grant-v1-set-sig.bin"))
        #expect(rebuiltSet == (try file("swift-grant-v1-set.bin")))
    }

    /// The committed set stem: its scoped payload is INEXPRESSIBLE on the
    /// phone ABI (no scope parameter — one set per fleet), so the arms
    /// here are crypto + containment over committed bytes: the signature
    /// verifies over the labeled payload, and the payload embeds each
    /// committed full record verbatim in the canonical order.
    @Test(.enabled(if: vectorsDir != nil))
    func theCommittedSetVerifiesAndEmbedsItsRecords() throws {
        let key = try rootKey()
        let payload = try file("grant-set-v1-payload.bin")
        try expectSignature(
            "grant-set-v1-sig.bin", over: GrantVector.setLabel + payload, key: key)
        var searchFrom = payload.startIndex
        for stem in [
            "grant-ssh-admission-v1", "grant-ssh-signing-v1", "grant-inference-egress-v1",
        ] {
            let record = try file("\(stem).bin")
            let range = payload.range(of: record, in: searchFrom..<payload.endIndex)
            #expect(range != nil, "\(stem).bin must appear, in canonical order")
            if let range { searchFrom = range.upperBound }
        }
    }

    /// The unknown-field acceptance stems: the committed signatures cover
    /// the appended unknown field, and the payloads are EXACTLY the clean
    /// stems' bytes plus the manifest's six-byte suffix (field 1000,
    /// length-delimited, three-byte body) — the recipe restated
    /// executably, so a drifted suffix or base cannot hide.
    @Test(.enabled(if: vectorsDir != nil))
    func unknownFieldStemsAreTheCleanStemsPlusTheSuffix() throws {
        let key = try rootKey()
        let suffix = Data([0xC2, 0x3E, 0x03, 0xAA, 0xBB, 0xCC])

        let admissionUnknown = try file("grant-ssh-admission-v1-unknown-field-payload.bin")
        #expect(
            admissionUnknown == (try file("grant-ssh-admission-v1-payload.bin")) + suffix)
        try expectSignature(
            "grant-ssh-admission-v1-unknown-field-sig.bin",
            over: GrantVector.admissionLabel + admissionUnknown, key: key)

        let setUnknown = try file("grant-set-v1-unknown-field-payload.bin")
        #expect(setUnknown.suffix(6) == suffix, "the suffix ends the outer set payload")
        try expectSignature(
            "grant-set-v1-unknown-field-sig.bin",
            over: GrantVector.setLabel + setUnknown, key: key)
    }
}

// MARK: - The render fixture (D6.4)

/// The committed render fixture's shape — structured inputs beside the
/// exact canonical row strings. Decoded with an ordinary tolerant
/// JSONDecoder under `.convertFromSnakeCase` (this is OUR committed test
/// fixture, not composer input); only the reserved `class` key needs an
/// explicit mapping.
private struct RenderFixture: Decodable {
    struct SetRows: Decodable {
        let cadenceDeclared: CadenceCase
        let cadenceAbsent: String
        let scopeRow: String
        let untouchedRow: String
        let seqRow: SeqCase

        struct CadenceCase: Decodable {
            let refreshIntervalSecs: UInt64
            let row: String
        }
        struct SeqCase: Decodable {
            let oldSeq: UInt64
            let newSeq: UInt64
            let row: String
        }
    }

    struct Card: Decodable {
        let name: String
        let record: RecordInput
        let petnames: [String: String]
        let isNewUser: Bool
        let previouslyRevokedAtSeq: UInt64?
        let rows: [RowExpectation]
    }

    struct RecordInput: Decodable {
        let grantId: String
        let subjectUser: String
        let seatDeviceUuid: String
        let grantClass: String
        let binding: BindingInput
        let notBeforeUnix: UInt64
        let expiresAtUnix: UInt64
        let useCount: UInt32?
        let humanInLoop: Bool

        enum CodingKeys: String, CodingKey {
            case grantId, subjectUser, seatDeviceUuid
            case grantClass = "class"
            case binding, notBeforeUnix, expiresAtUnix, useCount, humanInLoop
        }
    }

    struct BindingInput: Decodable {
        // ssh-admission
        let dialerDeviceUuids: [String]?
        let targetServices: [String]?
        // ssh-signing
        let allowSelfRequester: Bool?
        let requesterDeviceUuids: [String]?
        let keyFingerprints: [String]?
        let kinds: [String]?
        let anyUser: Bool?
        let users: [String]?
        let anyDestination: Bool?
        let destHostkeyFingerprints: [String]?
        let allowUnboundDestination: Bool?
        let sshsigNamespaces: [String]?
        // inference-egress
        let providerScopes: [ScopeInput]?
        let anyRequestClass: Bool?
        let requestClasses: [String]?
    }

    struct ScopeInput: Decodable {
        let provider: String
        let anyEndpointHost: Bool
        let endpointHost: String
        let anyModel: Bool
        let models: [String]
    }

    struct RowExpectation: Decodable {
        let label: String
        let value: String
        let emphasis: String
    }

    let setRows: SetRows
    let cards: [Card]
}

private func baselineBinding(_ input: RenderFixture.BindingInput, class grantClass: String)
    -> GrantBaselineRecord.Binding
{
    switch grantClass {
    case "ssh-admission":
        return .sshAdmission(
            dialerDeviceUUIDs: input.dialerDeviceUuids ?? [],
            targetServices: input.targetServices ?? [])
    case "ssh-signing":
        return .sshSigning(
            allowSelfRequester: input.allowSelfRequester ?? false,
            requesterDeviceUUIDs: input.requesterDeviceUuids ?? [],
            keyFingerprints: input.keyFingerprints ?? [],
            kinds: input.kinds ?? [],
            anyUser: input.anyUser ?? false,
            users: input.users ?? [],
            anyDestination: input.anyDestination ?? false,
            destHostkeyFingerprints: input.destHostkeyFingerprints ?? [],
            allowUnboundDestination: input.allowUnboundDestination ?? false,
            sshsigNamespaces: input.sshsigNamespaces ?? [])
    default:
        return .inferenceEgress(
            providerScopes: (input.providerScopes ?? []).map {
                GrantBaselineRecord.ProviderScope(
                    provider: $0.provider,
                    anyEndpointHost: $0.anyEndpointHost,
                    endpointHost: $0.endpointHost,
                    anyModel: $0.anyModel,
                    models: $0.models)
            },
            anyRequestClass: input.anyRequestClass ?? false,
            requestClasses: input.requestClasses ?? [])
    }
}

private func emphasisName(_ emphasis: GrantCard.Row.Emphasis) -> String {
    switch emphasis {
    case .plain: return "plain"
    case .monospace: return "monospace"
    case .monospaceNonASCII: return "monospaceNonASCII"
    case .badge: return "badge"
    case .anyBadge: return "anyBadge"
    case .dynamicPointer: return "dynamicPointer"
    case .warning: return "warning"
    case .fingerprint: return "fingerprint"
    }
}

struct RenderFixtureConformance {
    /// The committed render fixture's rows ARE the view-model's output —
    /// every case, exact strings, exact emphasis. The fixture lives
    /// beside the binding vectors it draws its inputs from
    /// (crates/proxenos-grants/tests/vectors/), reached relative to
    /// PROXENOS_VECTORS_DIR; the Rust side validates the INPUTS against
    /// the binding codecs (no Rust approval-renderer exists — this
    /// consumer is the only renderer judge).
    @Test(.enabled(if: vectorsDir != nil))
    func theRenderFixtureRowsMatchTheViewModel() throws {
        let url = URL(fileURLWithPath: try #require(vectorsDir))
            .appendingPathComponent(
                "../../../proxenos-grants/tests/vectors/grant-approval-render-v1.json")
            .standardizedFileURL
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let fixture = try decoder.decode(
            RenderFixture.self, from: try Data(contentsOf: url))

        // Set-level rows.
        #expect(
            GrantDiff.cadenceRow(fixture.setRows.cadenceDeclared.refreshIntervalSecs)
                == fixture.setRows.cadenceDeclared.row)
        #expect(GrantDiff.cadenceRow(nil) == fixture.setRows.cadenceAbsent)
        #expect(GrantDiff.scopeRow == fixture.setRows.scopeRow)
        #expect(GrantDiff.untouchedRow == fixture.setRows.untouchedRow)
        #expect(
            GrantDiff.seqRow(
                oldSeq: fixture.setRows.seqRow.oldSeq,
                newSeq: fixture.setRows.seqRow.newSeq)
                == fixture.setRows.seqRow.row)

        // Cards: the computed rows equal the committed expectation
        // verbatim — label, value, and emphasis, in order.
        for card in fixture.cards {
            let record = GrantBaselineRecord(
                grantID: card.record.grantId,
                subjectUser: card.record.subjectUser,
                seatDeviceUUID: card.record.seatDeviceUuid,
                grantClass: card.record.grantClass,
                binding: baselineBinding(
                    card.record.binding, class: card.record.grantClass),
                notBeforeUnix: card.record.notBeforeUnix,
                expiresAtUnix: card.record.expiresAtUnix,
                useCount: card.record.useCount,
                humanInLoop: card.record.humanInLoop)
            let computed = GrantCard(
                record: record,
                naming: GrantNaming(petnames: card.petnames),
                isNewUser: card.isNewUser,
                previouslyRevokedAtSeq: card.previouslyRevokedAtSeq)
            let rendered = computed.rows.map {
                [$0.label, $0.value, emphasisName($0.emphasis)]
            }
            let expected = card.rows.map { [$0.label, $0.value, $0.emphasis] }
            #expect(rendered == expected, "card \(card.name)")
        }
    }
}
