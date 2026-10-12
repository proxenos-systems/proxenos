// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// REISSUED (gortyn/6.3, P6-12; PRD decision 11 with Q09): a record the
// ceremony revokes and one it adds, whose signed payloads differ in nothing
// but id, window and budget, render as ONE card. The phone pairs them from
// the records' own canonical bytes (the signer's FFI builders, with exactly
// id, window and budget masked), one-to-one only, and only across the
// REVOKED and ADDED partitions.

import Foundation
import Testing

@testable import ProxenosRoot

private let seatA = fixtureUUID("rs-a")
private let seatB = fixtureUUID("rs-b")
private let seatC = fixtureUUID("rs-c")
private let peer = fixtureUUID("rs-p")
private let peer2 = fixtureUUID("rs-p2")
private let subject = "123e4567-e89b-12d3-a456-426614174000"
private let otherSubject = "223e4567-e89b-12d3-a456-426614174000"
private let t0: UInt64 = 1_800_000_000
private let day: UInt64 = 86_400
// Canonical unpadded base64: the 43rd character carries two zero low bits.
private let keyA = "SHA256:" + String(repeating: "A", count: 43)
private let keyC = "SHA256:" + String(repeating: "C", count: 42) + "A"
private let hostB = "SHA256:" + String(repeating: "B", count: 42) + "A"
private let hostD = "SHA256:" + String(repeating: "D", count: 42) + "A"

private func template(
    _ grantClass: String, _ binding: GrantBaselineRecord.Binding,
    useCount: UInt32?, humanInLoop: Bool
) -> GrantBaselineRecord {
    GrantBaselineRecord(
        grantID: "template", subjectUser: subject, seatDeviceUUID: seatA,
        grantClass: grantClass, binding: binding, notBeforeUnix: t0,
        expiresAtUnix: t0 + 30 * day, useCount: useCount, humanInLoop: humanInLoop)
}

private let admission = template(
    "ssh-admission", .sshAdmission(dialerDeviceUUIDs: [seatB], targetServices: ["ssh"]),
    useCount: nil, humanInLoop: false)

private let signing = template(
    "ssh-signing",
    .sshSigning(
        allowSelfRequester: true, requesterDeviceUUIDs: [peer], keyFingerprints: [keyA],
        kinds: ["sshsig", "userauth"], anyUser: false, users: ["git"],
        anyDestination: false, destHostkeyFingerprints: [hostB],
        allowUnboundDestination: false, sshsigNamespaces: ["git"]),
    useCount: 4, humanInLoop: true)

private let egress = template(
    "inference-egress",
    .inferenceEgress(
        providerScopes: [
            .init(
                provider: "anthropic", anyEndpointHost: false,
                endpointHost: "api.anthropic.com", anyModel: false,
                models: ["claude-haiku-4-5"])
        ],
        anyRequestClass: false, requestClasses: ["small"]),
    useCount: 500, humanInLoop: false)

/// `record` under a new id, its window moved on by `shift`, its budget set.
private func renewed(
    _ record: GrantBaselineRecord, id: String, shift: UInt64 = 30 * day, useCount: UInt32?
) -> GrantBaselineRecord {
    var next = record
    next.grantID = id
    next.notBeforeUnix += shift
    next.expiresAtUnix += shift
    next.useCount = useCount
    return next
}

private func named(_ record: GrantBaselineRecord, _ id: String) -> GrantBaselineRecord {
    var next = record
    next.grantID = id
    return next
}

/// The wire record a composer would send for `record` (the inverse of
/// `GrantBaselineRecord.init(_:)`, field for field).
private func requestRecord(_ record: GrantBaselineRecord) -> CeremonyRequest.GrantRecord {
    let binding: CeremonyRequest.GrantBinding
    switch record.binding {
    case .sshAdmission(let dialers, let services):
        binding = .sshAdmission(.init(dialerDeviceUUIDs: dialers, targetServices: services))
    case .sshSigning(
        let allowSelf, let requesters, let keys, let kinds, let anyUser, let users,
        let anyDestination, let hosts, let unbound, let namespaces):
        binding = .sshSigning(
            .init(
                allowSelfRequester: allowSelf, requesterDeviceUUIDs: requesters,
                keyFingerprints: keys, kinds: kinds, anyUser: anyUser, users: users,
                anyDestination: anyDestination, destHostkeyFingerprints: hosts,
                allowUnboundDestination: unbound, sshsigNamespaces: namespaces))
    case .inferenceEgress(let scopes, let anyRequestClass, let classes):
        binding = .inferenceEgress(
            .init(
                providerScopes: scopes.map {
                    .init(
                        provider: $0.provider, anyEndpointHost: $0.anyEndpointHost,
                        endpointHost: $0.endpointHost, anyModel: $0.anyModel,
                        models: $0.models)
                },
                anyRequestClass: anyRequestClass, requestClasses: classes))
    }
    return CeremonyRequest.GrantRecord(
        grantID: record.grantID, subjectUser: record.subjectUser,
        seatDeviceUUID: record.seatDeviceUUID,
        grantClass: CeremonyRequest.GrantClass(rawValue: record.grantClass)!,
        binding: binding, notBeforeUnix: record.notBeforeUnix,
        expiresAtUnix: record.expiresAtUnix, useCount: record.useCount,
        humanInLoop: record.humanInLoop)
}

/// The diff of a ceremony whose baseline is `baseline` and whose request
/// carries `requested`.
private func diff(
    baseline: [GrantBaselineRecord], requested: [GrantBaselineRecord],
    revokedIDs: [String: UInt64]? = nil
) -> GrantDiff {
    GrantDiff.compute(
        baseline: GrantPlaneBaseline(
            lastSignedSeq: 7, records: baseline, revokedIDs: revokedIDs),
        knownUserIDs: [subject: "1", otherSubject: "1"],
        grants: .replace(
            .init(
                installedSeq: 7, refreshIntervalSecs: nil,
                records: requested.map(requestRecord))))
}

struct GrantReissuePairing {
    /// A carried id must not disappear into unchanged merely because Swift
    /// considers two different UTF-8 spellings canonically equivalent. These
    /// records pass the real wire decoder; the Rust signing bytes differ.
    @Test func aSameIDUnicodeByteChangeStaysVisibleBesideAReissue() throws {
        var old = named(signing, "carried")
        var oldDims = SigningDims()
        oldDims.users = ["caf\u{E9}"]
        old.binding = oldDims.binding
        var new = old
        var newDims = oldDims
        newDims.users = ["cafe\u{301}"]
        new.binding = newDims.binding
        for record in [old, new] {
            _ = try JSONDecoder().decode(
                CeremonyRequest.GrantRecord.self,
                from: JSONEncoder().encode(requestRecord(record)))
        }
        #expect(old == new, "the synthesized Swift equality is the trap")
        #expect(try #require(GrantDiff.reissueKey(old)) != #require(GrantDiff.reissueKey(new)))

        let renewal = named(admission, "adm-1")
        let result = diff(
            baseline: [old, renewal],
            requested: [new, renewed(renewal, id: "adm-2", useCount: nil)])
        let change = try #require(result.change)
        #expect(change.unchanged.isEmpty)
        #expect(change.changed.map(\.id) == ["carried"])
        #expect(change.reissued.map(\.id) == ["adm-2"])
        #expect(
            GrantDiff.approveTitle(epoch: 12, diff: result)
                == "Approve & sign epoch 12 · grant set sequence 8 — 1 reissued, 1 changed")
        let row = try #require(change.changed.first?.fieldChanges.first)
        #expect(row.field == "users")
        #expect(row.old == "\"caf\\u{E9}\"")
        #expect(row.new == "\"cafe\\u{301}\"")

        // The same difference across omitted/added ids must remain unpaired.
        let unpaired = try #require(
            diff(baseline: [old], requested: [named(new, "new-id")]).change)
        #expect(unpaired.reissued.isEmpty)
        #expect(unpaired.revoked.count == 1 && unpaired.added.count == 1)
        #expect(diff(baseline: [old], requested: [old]).change?.unchanged.count == 1)
    }

    /// A list member containing the old display separator must not make a
    /// changed binding look unchanged. The scope case also attacks the
    /// separators between a provider, its host/models and the next scope.
    @Test func sameIDBindingChangesCannotCollideThroughDisplaySeparators() throws {
        var cases: [(GrantBaselineRecord, GrantBaselineRecord, String)] = []
        for field in ["users", "sshsig_namespaces"] {
            for (left, right) in [
                (["a, b"], ["a", "b"]),
                (["\\u{E9}"], ["\u{E9}"]),
                (["\"a\""], ["a"]),
                (["a b"], ["ab"]),
            ] {
                var before = SigningDims()
                var after = SigningDims()
                if field == "users" {
                    before.users = left
                    after.users = right
                } else {
                    before.namespaces = left
                    after.namespaces = right
                }
                var old = named(signing, "carried")
                old.binding = before.binding
                var new = old
                new.binding = after.binding
                cases.append((old, new, field))
            }
        }
        func scope(_ provider: String, _ models: [String]) -> GrantBaselineRecord.ProviderScope {
            .init(provider: provider, anyEndpointHost: false, endpointHost: "h",
                  anyModel: false, models: models)
        }
        for (before, after) in [
            ([scope("p", ["a, b"])], [scope("p", ["a", "b"])]),
            ([scope("p host=h models=[m]; q", ["m"])],
             [scope("p", ["m"]), scope("q", ["m"])]),
        ] {
            var old = named(egress, "carried")
            old.binding = .inferenceEgress(
                providerScopes: before, anyRequestClass: false, requestClasses: ["small"])
            var new = old
            new.binding = .inferenceEgress(
                providerScopes: after, anyRequestClass: false, requestClasses: ["small"])
            cases.append((old, new, "provider_scopes"))
        }
        for (old, new, field) in cases {
            for record in [old, new] {
                _ = try JSONDecoder().decode(
                    CeremonyRequest.GrantRecord.self,
                    from: JSONEncoder().encode(requestRecord(record)))
            }
            #expect(try #require(GrantDiff.reissueKey(old)) != #require(GrantDiff.reissueKey(new)))
            let change = try #require(diff(baseline: [old], requested: [new]).change)
            #expect(change.unchanged.isEmpty)
            #expect(change.changed.first?.fieldChanges.count == 1, "\(field)")
            if let row = change.changed.first?.fieldChanges.first {
                #expect(row.field == field)
                #expect(!row.old.utf8.elementsEqual(row.new.utf8))
                #expect(row.old.contains("\""), "a delimiter-bearing member must be quoted")
            }
        }
    }

    /// A clean pair — the same record under a new id with a moved window
    /// and a new budget — is ONE REISSUED card, for every class; nothing is
    /// left in REVOKED or ADDED, and the button counts "1 reissued". This
    /// is the pin that a placeholder the builders refused would break.
    @Test func aCleanPairIsOneReissuedCardForEveryClass() throws {
        let cases: [(GrantBaselineRecord, UInt32?)] = [
            (named(admission, "adm-1"), 10),
            (named(signing, "sign-1"), nil),
            (named(egress, "egr-1"), 800),
        ]
        for (old, newBudget) in cases {
            let new = renewed(old, id: old.grantID + "-2", useCount: newBudget)
            #expect(GrantDiff.reissueKey(old) != nil, "\(old.grantClass)")
            #expect(GrantDiff.reissueKey(old) == GrantDiff.reissueKey(new), "\(old.grantClass)")
            let result = diff(baseline: [old], requested: [new])
            let change = try #require(result.change)
            #expect(change.revoked.isEmpty, "\(old.grantClass)")
            #expect(change.added.isEmpty, "\(old.grantClass)")
            #expect(change.reissued.count == 1, "\(old.grantClass)")
            let row = try #require(change.reissued.first)
            #expect(row.old == old && row.new == new)
            #expect(
                row.fieldChanges == [
                    GrantDiff.FieldChange(field: "grant_id", old: old.grantID, new: new.grantID),
                    GrantDiff.FieldChange(
                        field: "not_before", old: String(old.notBeforeUnix),
                        new: String(new.notBeforeUnix)),
                    GrantDiff.FieldChange(
                        field: "expires_at", old: String(old.expiresAtUnix),
                        new: String(new.expiresAtUnix)),
                    GrantDiff.FieldChange(
                        field: "use_count",
                        old: old.useCount.map(String.init) ?? "unbounded",
                        new: new.useCount.map(String.init) ?? "unbounded"),
                ], "\(old.grantClass)")
            #expect(
                GrantDiff.approveTitle(epoch: 12, diff: result)
                    == "Approve & sign epoch 12 · grant set sequence 8 — 1 reissued")
        }
        #expect(GrantDiff.reissuedHeader(2) == "Reissued by this ceremony (2)")
    }

    /// A standing record reissued with only a new window pairs too (the
    /// fleet's periodic renewals become one card each); an unmoved budget
    /// adds no `use_count` row.
    @Test func aStandingRecordReissuedWithANewWindowPairs() throws {
        let old = named(admission, "adm-1")
        let new = renewed(old, id: "adm-2", useCount: old.useCount)
        let change = try #require(diff(baseline: [old], requested: [new]).change)
        #expect(change.reissued.map(\.id) == ["adm-2"])
        #expect(
            change.reissued.first?.fieldChanges.map(\.field)
                == ["grant_id", "not_before", "expires_at"])
    }

    /// A difference in ANY field but id, window and budget unpairs: the
    /// two records render as REVOKED + ADDED. Every mutation leaves both
    /// records derivable, so the unpairing is the difference, never a
    /// refused key. (Admission's service set has one legal value, `ssh`.)
    @Test func everyOtherFieldUnpairs() throws {
        func mutated(
            _ record: GrantBaselineRecord, _ change: (inout GrantBaselineRecord) -> Void
        ) -> GrantBaselineRecord {
            var next = record
            change(&next)
            return next
        }
        func signingBinding(_ change: (inout SigningDims) -> Void) -> GrantBaselineRecord {
            var dims = SigningDims()
            change(&dims)
            return mutated(signing) { $0.binding = dims.binding }
        }
        func egressBinding(
            provider: String = "anthropic", anyHost: Bool = false,
            host: String = "api.anthropic.com", anyModel: Bool = false,
            models: [String] = ["claude-haiku-4-5"], anyClass: Bool = false,
            classes: [String] = ["small"]
        ) -> GrantBaselineRecord {
            mutated(egress) {
                $0.binding = .inferenceEgress(
                    providerScopes: [
                        .init(
                            provider: provider, anyEndpointHost: anyHost,
                            endpointHost: anyHost ? "" : host, anyModel: anyModel,
                            models: models)
                    ],
                    anyRequestClass: anyClass, requestClasses: classes)
            }
        }
        var cases: [(String, GrantBaselineRecord, GrantBaselineRecord)] = []
        for base in [admission, signing, egress] {
            cases += [
                ("subject", base, mutated(base) { $0.subjectUser = otherSubject }),
                ("seat", base, mutated(base) { $0.seatDeviceUUID = seatC }),
                ("human_in_loop", base, mutated(base) { $0.humanInLoop.toggle() }),
            ]
        }
        cases += [
            ("class", admission, signing),
            ("dialers", admission, mutated(admission) {
                $0.binding = .sshAdmission(dialerDeviceUUIDs: [peer], targetServices: ["ssh"])
            }),
            ("allow_self_requester", signing, signingBinding { $0.allowSelf = false }),
            ("requesters", signing, signingBinding { $0.requesters = [peer2] }),
            ("keys", signing, signingBinding { $0.keys = [keyC] }),
            ("kinds", signing, signingBinding {
                $0.kinds = ["userauth"]
                $0.namespaces = []
            }),
            ("any_user", signing, signingBinding {
                $0.anyUser = true
                $0.users = []
            }),
            ("users", signing, signingBinding { $0.users = ["deploy"] }),
            ("any_destination", signing, signingBinding {
                $0.anyDestination = true
                $0.hosts = []
            }),
            ("dest_hostkeys", signing, signingBinding { $0.hosts = [hostD] }),
            ("allow_unbound_destination", signing, signingBinding { $0.unbound = true }),
            ("sshsig_namespaces", signing, signingBinding { $0.namespaces = ["file"] }),
            ("provider", egress, egressBinding(provider: "openai_compatible")),
            ("endpoint_host", egress, egressBinding(host: "api.groq.com")),
            ("any_endpoint_host", egress, egressBinding(anyHost: true)),
            ("models", egress, egressBinding(models: ["claude-sonnet-4-5"])),
            ("any_model", egress, egressBinding(anyModel: true, models: [])),
            ("request_classes", egress, egressBinding(classes: ["mid"])),
            ("any_request_class", egress, egressBinding(anyClass: true, classes: [])),
        ]
        for (field, base, changed) in cases {
            let old = named(base, "old-1")
            let new = renewed(changed, id: "new-1", useCount: changed.useCount)
            let oldKey = GrantDiff.reissueKey(old)
            let newKey = GrantDiff.reissueKey(new)
            #expect(oldKey != nil && newKey != nil, "\(field): both keys derive")
            #expect(oldKey != newKey, "\(field)")
            let change = try #require(diff(baseline: [old], requested: [new]).change)
            #expect(change.reissued.isEmpty, "\(field)")
            #expect(change.revoked == [old], "\(field)")
            #expect(change.added.map(\.id) == ["new-1"], "\(field)")

            // Carrying the id must expose the same non-masked difference.
            let carried = try #require(
                diff(baseline: [old], requested: [named(changed, old.grantID)]).change)
            #expect(carried.unchanged.isEmpty, "\(field)")
            #expect(carried.changed.count == 1, "\(field)")
            #expect(carried.changed.first?.fieldChanges.isEmpty == false, "\(field)")
        }
    }

    /// The mark lives on the RECORD (mesh-cert grant.rs): identical binding
    /// bytes with human_in_loop true → false is REVOKED + ADDED, never
    /// REISSUED, so a dropped human mark cannot read as a renewal.
    @Test func humanInLoopTrueToFalseIsRevokedPlusAddedNeverReissued() throws {
        let old = named(signing, "sign-1")
        var new = renewed(old, id: "sign-2", useCount: old.useCount)
        new.humanInLoop = false
        #expect(old.binding == new.binding)
        let change = try #require(diff(baseline: [old], requested: [new]).change)
        #expect(change.reissued.isEmpty)
        #expect(change.revoked == [old])
        #expect(change.added.map(\.id) == ["sign-2"])
    }

    /// Q09: only UNIQUE one-to-one matches pair. Two revoked and two added
    /// that all match are four unpaired cards; one revoked matching two
    /// added (or two matching one) are three; a clean pair beside an
    /// ambiguous group still pairs.
    @Test func ambiguousGroupsStayUnpaired() throws {
        let r1 = named(signing, "sign-1")
        let r2 = named(signing, "sign-2")
        let a1 = renewed(signing, id: "sign-3", useCount: 9)
        let a2 = renewed(signing, id: "sign-4", useCount: 9)

        let twoByTwo = try #require(diff(baseline: [r1, r2], requested: [a1, a2]).change)
        #expect(twoByTwo.reissued.isEmpty)
        #expect(twoByTwo.revoked.count + twoByTwo.added.count == 4)

        let oneByTwo = try #require(diff(baseline: [r1], requested: [a1, a2]).change)
        #expect(oneByTwo.reissued.isEmpty)
        #expect(oneByTwo.revoked.count + oneByTwo.added.count == 3)

        let twoByOne = try #require(diff(baseline: [r1, r2], requested: [a1]).change)
        #expect(twoByOne.reissued.isEmpty)
        #expect(twoByOne.revoked.count + twoByOne.added.count == 3)

        let clean = named(egress, "egr-1")
        let mixed = try #require(
            diff(
                baseline: [r1, clean],
                requested: [a1, a2, renewed(clean, id: "egr-2", useCount: 900)]
            ).change)
        #expect(mixed.reissued.map(\.id) == ["egr-2"])
        #expect(mixed.revoked.map(\.grantID) == ["sign-1"])
        #expect(mixed.added.map(\.id) == ["sign-3", "sign-4"])
    }

    /// Only the REVOKED and ADDED partitions pair: a same-id edit stays
    /// CHANGED with its field-level rows.
    @Test func aSameIDEditStaysChanged() throws {
        let old = named(signing, "sign-1")
        let new = renewed(old, id: "sign-1", useCount: 9)
        let change = try #require(diff(baseline: [old], requested: [new]).change)
        #expect(change.reissued.isEmpty)
        #expect(change.changed.map(\.id) == ["sign-1"])
        #expect(
            change.changed.first?.fieldChanges.map(\.field)
                == ["not_before", "expires_at", "use_count"])
    }

    /// A paired added id the phone once revoked keeps that history on the
    /// REISSUED card (a re-appearing id is a seen decision).
    @Test func aPairedAddedIDKeepsItsHistory() throws {
        let old = named(signing, "sign-1")
        let new = renewed(old, id: "sign-2", useCount: 4)
        let change = try #require(
            diff(baseline: [old], requested: [new], revokedIDs: ["sign-2": 5]).change)
        let row = try #require(change.reissued.first)
        #expect(row.previouslyRevokedAtSeq == 5)
        let card = GrantCard(
            record: row.new, naming: GrantNaming(petnames: [:]), isNewUser: false,
            previouslyRevokedAtSeq: row.previouslyRevokedAtSeq)
        #expect(
            card.rows.contains(
                GrantCard.Row(
                    label: "history",
                    value: "Previously revoked at set sequence 5 — re-approving re-arms it",
                    emphasis: .warning)))
    }

    /// A record whose key cannot be derived never pairs, and nothing falls
    /// back to comparing fields: an unknown class string or one that
    /// disagrees with the binding (a restored-forward baseline), and a
    /// payload the builders refuse (a non-canonical subject on BOTH sides).
    @Test func aRecordWithNoDerivableKeyNeverPairs() throws {
        var unknownClass = named(admission, "adm-1")
        unknownClass.grantClass = "privileged-command"
        var mismatched = named(admission, "adm-1")
        mismatched.grantClass = "ssh-signing"
        #expect(GrantDiff.reissueKey(unknownClass) == nil)
        #expect(GrantDiff.reissueKey(mismatched) == nil)
        for old in [unknownClass, mismatched] {
            let new = renewed(named(admission, "adm-1"), id: "adm-2", useCount: nil)
            let change = try #require(diff(baseline: [old], requested: [new]).change)
            #expect(change.reissued.isEmpty, "\(old.grantClass)")
        }

        var refused = named(admission, "adm-1")
        refused.subjectUser = subject.uppercased()
        let refusedNew = renewed(refused, id: "adm-2", useCount: nil)
        #expect(GrantDiff.reissueKey(refused) == nil)
        #expect(GrantDiff.reissueKey(refusedNew) == nil)
        let change = try #require(diff(baseline: [refused], requested: [refusedNew]).change)
        #expect(change.reissued.isEmpty)
        #expect(change.revoked == [refused])
    }

    /// A reissue counts once, as "N reissued", beside the unpaired
    /// additions and revocations.
    @Test func theApproveTitleCountsAReissueOnce() {
        let old = named(signing, "sign-1")
        let result = diff(
            baseline: [old, named(admission, "adm-gone")],
            requested: [
                renewed(old, id: "sign-2", useCount: 8),
                named(egress, "egr-new"),
            ])
        #expect(
            GrantDiff.approveTitle(epoch: 12, diff: result)
                == "Approve & sign epoch 12 · grant set sequence 8 — 1 added, 1 REVOKED, 1 reissued")
    }
}

/// The signing template's binding dimensions, editable one at a time.
private struct SigningDims {
    var allowSelf = true
    var requesters = [peer]
    var keys = [keyA]
    var kinds = ["sshsig", "userauth"]
    var anyUser = false
    var users = ["git"]
    var anyDestination = false
    var hosts = [hostB]
    var unbound = false
    var namespaces = ["git"]

    var binding: GrantBaselineRecord.Binding {
        .sshSigning(
            allowSelfRequester: allowSelf, requesterDeviceUUIDs: requesters,
            keyFingerprints: keys, kinds: kinds, anyUser: anyUser, users: users,
            anyDestination: anyDestination, destHostkeyFingerprints: hosts,
            allowUnboundDestination: unbound, sshsigNamespaces: namespaces)
    }
}
