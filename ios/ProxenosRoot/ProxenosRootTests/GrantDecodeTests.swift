// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The v5 grant-block decode-refusal table + the replay-digest contribution
// (gortyn/1.1 Chunk E, plan M5b). Decoding IS the validation: every arm
// mutates ONE thing about an otherwise-valid request and pins the NAMED
// refusal, so a rule that stops firing is a failing row here, not a
// silently-wider import.

import Foundation
import Testing

@testable import ProxenosRoot

private let seatUUID = "00000000-0000-4000-8000-000000005ea7"
private let subjectUUID = "123e4567-e89b-12d3-a456-426614174000"
private let goodFP = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
private let now = 1_800_000_000
private let day = 24 * 3600

/// A valid inference-egress record as a mutable dictionary.
private func egressRecord(id: String = "egress-mac") -> [String: Any] {
    [
        "grant_id": id,
        "subject_user": subjectUUID,
        "seat_device_uuid": seatUUID,
        "class": "inference-egress",
        "binding": [
            "provider_scopes": [
                [
                    "provider": "openai_compatible",
                    "any_endpoint_host": false,
                    "endpoint_host": "api.groq.com",
                    "any_model": false,
                    "models": ["alpha", "zeta"],
                ]
            ],
            "any_request_class": false,
            "request_classes": ["small"],
        ] as [String: Any],
        "not_before_unix": now,
        "expires_at_unix": now + 30 * day,
        "use_count": 500,
        "human_in_loop": false,
    ]
}

/// A valid ssh-signing record (userauth-only, any user/destination).
private func signingRecord(id: String = "sign-mac") -> [String: Any] {
    [
        "grant_id": id,
        "subject_user": subjectUUID,
        "seat_device_uuid": seatUUID,
        "class": "ssh-signing",
        "binding": [
            "allow_self_requester": true,
            "requester_device_uuids": [String](),
            "key_fingerprints": [goodFP],
            "kinds": ["userauth"],
            "any_user": true,
            "users": [String](),
            "any_destination": true,
            "dest_hostkey_fingerprints": [String](),
            "allow_unbound_destination": false,
            "sshsig_namespaces": [String](),
        ] as [String: Any],
        "not_before_unix": now,
        "expires_at_unix": now + 30 * day,
        "human_in_loop": true,
    ]
}

/// A valid ssh-admission record.
private func admissionRecord(id: String = "adm-mac") -> [String: Any] {
    [
        "grant_id": id,
        "subject_user": subjectUUID,
        "seat_device_uuid": seatUUID,
        "class": "ssh-admission",
        "binding": [
            "dialer_device_uuids": [seatUUID],
            "target_services": ["ssh"],
        ] as [String: Any],
        "not_before_unix": now,
        "expires_at_unix": now + 30 * day,
        "human_in_loop": false,
    ]
}

/// A full, otherwise-valid v5 request around the given grants value; pass
/// `grants: nil` to OMIT the key (the stale-composer shape).
private func requestData(grants: [String: Any]?) throws -> Data {
    var request: [String: Any] = [
        "version": 5,
        "ceremony_id": "c-1",
        "installed_epoch": 7,
        "existing": [
            [
                "uuid": seatUUID,
                "endpoint_id": String(repeating: "11", count: 32),
                "capability_pubkey": String(repeating: "c1", count: 32),
            ]
        ],
        "new": [Any](),
        "relays": [Any](),
    ]
    if let grants {
        request["grants"] = grants
    }
    return try JSONSerialization.data(
        withJSONObject: request, options: [.sortedKeys])
}

private func replace(
    _ records: [[String: Any]], installedSeq: Any = 0, extra: [String: Any] = [:]
) -> [String: Any] {
    var grants: [String: Any] = [
        "op": "replace", "installed_seq": installedSeq, "records": records,
    ]
    for (key, value) in extra {
        grants[key] = value
    }
    return grants
}

private func decodeRequest(_ data: Data) throws -> CeremonyRequest {
    try JSONDecoder().decode(CeremonyRequest.self, from: data)
}

struct GrantBlockDecodeTable {
    private func expectRefusal(
        _ grants: [String: Any]?, _ expected: CeremonyRequestError,
        _ comment: Comment? = nil
    ) throws {
        let data = try requestData(grants: grants)
        #expect(throws: expected, comment) { _ = try decodeRequest(data) }
    }

    private func mutatedEgress(
        _ mutate: (inout [String: Any]) -> Void
    ) -> [String: Any] {
        var record = egressRecord()
        mutate(&record)
        return replace([record])
    }

    private func mutatedBinding(
        _ mutate: (inout [String: Any]) -> Void
    ) -> [String: Any] {
        mutatedEgress { record in
            var binding = record["binding"] as! [String: Any]
            mutate(&binding)
            record["binding"] = binding
        }
    }

    private func mutatedScope(
        _ mutate: (inout [String: Any]) -> Void
    ) -> [String: Any] {
        mutatedBinding { binding in
            var scopes = binding["provider_scopes"] as! [[String: Any]]
            mutate(&scopes[0])
            binding["provider_scopes"] = scopes
        }
    }

    /// A well-formed replace block parses into the typed model — the one
    /// positive arm the refusal rows mutate away from.
    @Test func aValidReplaceBlockParses() throws {
        let parsed = try decodeRequest(
            try requestData(
                grants: replace(
                    [admissionRecord(), egressRecord(), signingRecord()],
                    installedSeq: 7,
                    extra: ["refresh_interval_secs": 7 * day])))
        guard case .replace(let block) = parsed.grants else {
            Issue.record("expected a replace block")
            return
        }
        #expect(block.installedSeq == 7)
        #expect(block.refreshIntervalSecs == UInt64(7 * day))
        #expect(block.records.count == 3)
        let egress = block.records[1]
        #expect(egress.grantID == "egress-mac")
        #expect(egress.grantClass == .inferenceEgress)
        #expect(egress.useCount == 500)
        guard case .inferenceEgress(let binding) = egress.binding else {
            Issue.record("expected an egress binding")
            return
        }
        #expect(binding.providerScopes[0].models == ["alpha", "zeta"])
        // An IPv6 endpoint host is legal — the colon rule bans PORTS, not
        // IPv6 literals.
        let v6 = try decodeRequest(
            try requestData(
                grants: mutatedScope { $0["endpoint_host"] = "::1" }))
        #expect(v6.grants != .none)
    }

    @Test func blockLevelRefusals() throws {
        try expectRefusal(nil, .missingGrants, "absent key = stale composer")
        try expectRefusal([:], .missingGrantOp)
        try expectRefusal(["op": "install"], .unknownGrantOp("install"))
        try expectRefusal(
            ["op": "none", "records": [[String: Any]]()],
            .grantsUnknownField("grants", "records"),
            "op none is exactly one key")
        try expectRefusal(
            replace([egressRecord()], extra: ["seq": 9]),
            .grantSeqSmuggled("grants"))
        try expectRefusal(
            replace([egressRecord()], extra: ["issued_at": now]),
            .grantIssuedAtSmuggled("grants"))
        try expectRefusal(
            replace([egressRecord()], extra: ["scope_device_uuid": seatUUID]),
            .grantScopeSmuggled("grants"))
        try expectRefusal(
            ["op": "replace", "records": [egressRecord()]],
            .grantsMissingField("grants", "installed_seq"))
        try expectRefusal(
            ["op": "replace", "installed_seq": 1],
            .grantsMissingField("grants", "records"))
        try expectRefusal(
            replace([egressRecord()], installedSeq: 9_007_199_254_740_992),
            .integerNotJSONSafe("grants", "installed_seq"))
        try expectRefusal(
            replace([egressRecord()], extra: ["refresh_interval_secs": 0]),
            .zeroRefreshInterval)
        try expectRefusal(
            replace([egressRecord(id: "same-id"), admissionRecord(id: "same-id")]),
            .duplicateGrantID("same-id"))
        try expectRefusal(
            replace((0..<1025).map { admissionRecord(id: "g-\($0)") }),
            .tooManyGrantRecords(1025))
    }

    @Test func recordLevelRefusals() throws {
        try expectRefusal(
            mutatedEgress { $0["grant_id"] = "Bad_ID" },
            .badGrantID("Bad_ID", "only lowercase ASCII alphanumerics and hyphens are allowed"))
        try expectRefusal(
            mutatedEgress { $0["issued_at_unix"] = now },
            .grantIssuedAtSmuggled("grant egress-mac"))
        try expectRefusal(
            mutatedEgress { $0["scope_device_uuid"] = seatUUID },
            .grantScopeSmuggled("grant egress-mac"))
        try expectRefusal(
            mutatedEgress { $0["note"] = "hi" },
            .grantsUnknownField("grant egress-mac", "note"))
        try expectRefusal(
            mutatedEgress { $0["class"] = "privileged-command" },
            .grantClassHasNoCodec("egress-mac"))
        try expectRefusal(
            mutatedEgress { $0["class"] = "root-shell" },
            .unknownGrantClass("egress-mac", "root-shell"))
        try expectRefusal(
            mutatedEgress { $0["subject_user"] = "operator" },
            .nonCanonicalGrantSubject("egress-mac", "operator"))
        try expectRefusal(
            mutatedEgress { $0["seat_device_uuid"] = seatUUID.uppercased() },
            .nonCanonicalGrantSeat("egress-mac", seatUUID.uppercased()))
        try expectRefusal(
            mutatedEgress { $0["expires_at_unix"] = now },
            .badGrantWindow(
                "egress-mac",
                "expires_at_unix (\(now)) must be strictly after not_before_unix "
                    + "(\(now))"))
        try expectRefusal(
            mutatedEgress { $0["expires_at_unix"] = now + 91 * day },
            .badGrantWindow(
                "egress-mac",
                "the \(91 * day)s window exceeds the inference-egress class ceiling "
                    + "of \(90 * day)s"))
        try expectRefusal(
            mutatedEgress { $0["use_count"] = 0 },
            .zeroGrantUseCount("egress-mac"))
        try expectRefusal(
            mutatedEgress { $0["use_count"] = 5_000_000_000 },
            .useCountBeyondBudgetRange("egress-mac"))
        try expectRefusal(
            mutatedEgress { $0["not_before_unix"] = 9_007_199_254_740_992 },
            .integerNotJSONSafe("grant egress-mac", "not_before_unix"))
        try expectRefusal(
            mutatedEgress { $0["human_in_loop"] = nil },
            .missingHumanInLoop("egress-mac"),
            "required, never defaulted — the fail-open direction otherwise")
    }

    @Test func bindingLevelRefusals() throws {
        try expectRefusal(
            mutatedBinding { $0["modles"] = ["typo"] },
            .grantsUnknownField("grant egress-mac binding", "modles"),
            "a typo'd key must never vanish silently")
        try expectRefusal(
            mutatedScope { $0["models"] = ["zeta", "alpha"] },
            .unsortedBindingSet("egress-mac", "models"),
            "the phone refuses unsorted input rather than sorting")
        try expectRefusal(
            mutatedScope { $0["models"] = ["alpha", "alpha"] },
            .unsortedBindingSet("egress-mac", "models"))
        try expectRefusal(
            mutatedScope { $0["any_model"] = true },
            .ambiguousWildcard("egress-mac", "models"))
        try expectRefusal(
            mutatedScope { $0["models"] = [String]() },
            .emptyBindingDimension("egress-mac", "models"))
        try expectRefusal(
            mutatedScope { $0["endpoint_host"] = "API.Groq.com" },
            .badEndpointHost(
                "egress-mac",
                "API.Groq.com carries uppercase — the seat derives lowercase"))
        try expectRefusal(
            mutatedScope { $0["endpoint_host"] = "api.groq.com:443" },
            .badEndpointHost(
                "egress-mac",
                "api.groq.com:443 carries a colon but is not an IPv6 literal — a "
                    + "port is never part of the derived host"))
        try expectRefusal(
            mutatedScope { $0["endpoint_host"] = "" },
            .emptyBindingDimension("egress-mac", "endpoint_host"))
        try expectRefusal(
            mutatedBinding { $0["request_classes"] = ["huge"] },
            .malformedBinding(
                "egress-mac",
                "request_classes value huge is outside the closed vocabulary "
                    + "[\"small\", \"mid\", \"large\", \"frontier\"]"))

        // Admission arms.
        var admission = admissionRecord()
        var binding = admission["binding"] as! [String: Any]
        binding["dialer_device_uuids"] = [String]()
        admission["binding"] = binding
        try expectRefusal(
            replace([admission]),
            .emptyBindingDimension("adm-mac", "dialer_device_uuids"),
            "any-dialer is deliberately inexpressible")
        admission = admissionRecord()
        binding = admission["binding"] as! [String: Any]
        binding["target_services"] = ["rdp"]
        admission["binding"] = binding
        try expectRefusal(
            replace([admission]),
            .malformedBinding(
                "adm-mac",
                "target_services value rdp is outside the closed vocabulary [\"ssh\"]"))

        // Signing arms.
        var signing = signingRecord()
        binding = signing["binding"] as! [String: Any]
        binding["key_fingerprints"] = ["SHA256:short"]
        signing["binding"] = binding
        try expectRefusal(
            replace([signing]), .badFingerprint("sign-mac", "SHA256:short"))
        signing = signingRecord()
        binding = signing["binding"] as! [String: Any]
        binding["allow_self_requester"] = false
        signing["binding"] = binding
        try expectRefusal(
            replace([signing]), .emptyBindingDimension("sign-mac", "requester"),
            "\"any requester\" must never be the default")
        signing = signingRecord()
        binding = signing["binding"] as! [String: Any]
        binding["dest_hostkey_fingerprints"] = [goodFP]
        signing["binding"] = binding
        try expectRefusal(
            replace([signing]), .ambiguousWildcard("sign-mac", "destination"))
        signing = signingRecord()
        binding = signing["binding"] as! [String: Any]
        binding["sshsig_namespaces"] = ["git"]
        signing["binding"] = binding
        try expectRefusal(
            replace([signing]),
            .malformedBinding(
                "sign-mac",
                "sshsig_namespaces on a grant whose kinds do not cover sshsig"))
        signing = signingRecord()
        binding = signing["binding"] as! [String: Any]
        binding["users"] = nil
        signing["binding"] = binding
        try expectRefusal(
            replace([signing]),
            .grantsMissingField("grant sign-mac binding", "users"),
            "every wire key is required — present-and-empty, never absent")
    }
}

struct GrantDigestContribution {
    private func digest(_ grants: [String: Any]) throws -> String {
        try decodeRequest(try requestData(grants: grants)).canonicalDigest
    }

    /// The plane-untouched ceremony and the revoke-everything ceremony are
    /// DIFFERENT ceremonies — op none never collides with an empty replace.
    @Test func opNoneAndEmptyReplaceDiffer() throws {
        let none = try digest(["op": "none"])
        let emptyReplace = try digest(replace([]))
        #expect(none != emptyReplace)
    }

    /// THE property (the plan's named M5b splice target): a delta in ANY
    /// grant field — presence included — is a DIFFERENT ceremony. Dropping
    /// the grant block from the fold makes every arm here collide.
    @Test func aGrantDeltaIsADifferentCeremony() throws {
        let base = try digest(replace([egressRecord()], installedSeq: 3))
        var deltas: [String: [String: Any]] = [:]
        deltas["installed_seq"] = replace([egressRecord()], installedSeq: 4)
        deltas["refresh presence"] = replace(
            [egressRecord()], installedSeq: 3, extra: ["refresh_interval_secs": day])
        var record = egressRecord()
        record["expires_at_unix"] = now + 30 * day + 1
        deltas["window"] = replace([record], installedSeq: 3)
        record = egressRecord()
        record["use_count"] = nil
        deltas["use_count presence"] = replace([record], installedSeq: 3)
        record = egressRecord()
        record["human_in_loop"] = true
        deltas["human_in_loop"] = replace([record], installedSeq: 3)
        record = egressRecord()
        var binding = record["binding"] as! [String: Any]
        var scopes = binding["provider_scopes"] as! [[String: Any]]
        scopes[0]["models"] = ["alpha", "beta", "zeta"]
        binding["provider_scopes"] = scopes
        record["binding"] = binding
        deltas["a model"] = replace([record], installedSeq: 3)

        var seen: Set<String> = [base]
        for (name, grants) in deltas {
            let changed = try digest(grants)
            #expect(changed != base, "\(name) delta must change the digest")
            #expect(seen.insert(changed).inserted, "\(name) collides with another delta")
        }
    }

    /// The v4 rail's entries can never collide with v5 digests: the domain
    /// prefix carries the version, so a directly-constructed v4-shaped
    /// request folds under a different prefix than its v5 twin.
    @Test func aV4PayloadCanNeverProduceAV5Digest() throws {
        let existing = [
            CeremonyRequest.Existing(
                uuid: seatUUID,
                endpointIDHex: String(repeating: "11", count: 32),
                capabilityPubkeyHex: String(repeating: "c1", count: 32))
        ]
        let v4 = CeremonyRequest(
            version: 4, ceremonyID: "c-1", installedEpoch: 7,
            existing: existing, new: [], relays: [])
        let v5 = CeremonyRequest(
            version: 5, ceremonyID: "c-1", installedEpoch: 7,
            existing: existing, new: [], relays: [])
        #expect(v4.canonicalDigest != v5.canonicalDigest)
    }
}
