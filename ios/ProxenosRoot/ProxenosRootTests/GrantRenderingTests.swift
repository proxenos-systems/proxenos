// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The approval surface's canonical row strings (gortyn/1.1 Chunk E, M5d):
// the three PRD-verbatim rendering duties (the dynamic-pointer row, the
// cadence row, the subject line), the ANY-badge and budget vocabulary,
// the escape twin + confusable flag, and the word-family policy helper —
// pinned at the view-model, where the render fixture (M6) reads them.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let seatA = fixtureUUID("seat-a")
private let subject = "123e4567-e89b-12d3-a456-426614174000"
private let t0: UInt64 = 1_800_000_000
private let naming = GrantNaming(petnames: [seatA: "odin"])

private func record(
    id: String = "adm-mac",
    grantClass: String = "ssh-admission",
    binding: GrantBaselineRecord.Binding = .sshAdmission(
        dialerDeviceUUIDs: [seatA], targetServices: ["ssh"]),
    expiresAt: UInt64 = t0 + 3_600,
    useCount: UInt32? = nil,
    humanInLoop: Bool = false
) -> GrantBaselineRecord {
    GrantBaselineRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seatA,
        grantClass: grantClass, binding: binding,
        notBeforeUnix: t0, expiresAtUnix: expiresAt,
        useCount: useCount, humanInLoop: humanInLoop)
}

private func card(
    _ record: GrantBaselineRecord,
    isNewUser: Bool = false,
    previouslyRevokedAtSeq: UInt64? = nil
) -> GrantCard {
    GrantCard(
        record: record, naming: naming, isNewUser: isNewUser,
        previouslyRevokedAtSeq: previouslyRevokedAtSeq)
}

private func egress(
    provider: String = "openai_compatible",
    anyEndpointHost: Bool = false, endpointHost: String = "api.groq.com",
    anyModel: Bool = false, models: [String] = [],
    anyRequestClass: Bool = false, requestClasses: [String] = []
) -> GrantBaselineRecord {
    record(
        id: "egr-mac", grantClass: "inference-egress",
        binding: .inferenceEgress(
            providerScopes: [
                .init(
                    provider: provider, anyEndpointHost: anyEndpointHost,
                    endpointHost: anyEndpointHost ? "" : endpointHost,
                    anyModel: anyModel, models: models)
            ],
            anyRequestClass: anyRequestClass, requestClasses: requestClasses))
}

struct GrantRenderingDuties {
    /// PRD duty 1 (the resolved inference-egress time-semantics
    /// decision): the `any_model` + classes shape renders as THE
    /// visually distinct dynamic-pointer row — never a plain model list.
    @Test func theDynamicPointerRowIsDistinctNeverAList() {
        let dynamic = card(
            egress(anyModel: true, requestClasses: ["small"]))
        let pointer = dynamic.rows.filter { $0.emphasis == .dynamicPointer }
        #expect(
            pointer.map(\.value) == [
                "▶ MODELS: DYNAMIC — whatever models this seat now or later "
                    + "labels *small*"
            ])
        #expect(
            dynamic.rows.filter { $0.label == "model" }.isEmpty,
            "coverage rides the seat's table — no model list to mistake for it")

        // A named-models scope is a plain list, no pointer row.
        let plain = card(
            egress(models: ["m1", "m2"], requestClasses: ["small"]))
        #expect(plain.rows.filter { $0.emphasis == .dynamicPointer }.isEmpty)
        #expect(plain.rows.filter { $0.label == "model" }.map(\.value) == ["m1", "m2"])

        // any_model + ANY request class has no class pointer to ride:
        // it is the plain amber wildcard, not the dynamic row.
        let unbounded = card(egress(anyModel: true, anyRequestClass: true))
        #expect(unbounded.rows.filter { $0.emphasis == .dynamicPointer }.isEmpty)
        #expect(
            unbounded.rows.contains(
                GrantCard.Row(label: "models", value: "ANY model", emphasis: .anyBadge)))
    }

    /// PRD duty 2 (the refresh-cadence decision): the set-level cadence
    /// row — declared as a sentence, absent as an explicit sentence.
    @Test func theCadenceRowStatesDeclaredOrAbsent() {
        #expect(
            GrantDiff.cadenceRow(604_800)
                == "This set declares a refresh cadence of 7 days")
        #expect(GrantDiff.cadenceRow(3_600) == "This set declares a refresh cadence of 1 hour")
        #expect(GrantDiff.cadenceRow(nil) == "No declared refresh cadence")
    }

    /// PRD duty 3 (the typed-principal decision): a v1 grant's subject
    /// renders "any principal, including agents" — never a human-only
    /// line — and an unpinned subject gets the NEW badge.
    @Test func theSubjectLineNamesAnyPrincipalIncludingAgents() {
        let rows = card(record()).rows.filter { $0.label == "subject" }
        #expect(
            rows.map(\.value) == [
                "user \(subject) — any principal, including agents"
            ])

        let flagged = card(record(), isNewUser: true).rows.filter {
            $0.label == "subject"
        }
        #expect(
            flagged.map(\.value) == [
                "user \(subject) — any principal, including agents",
                "NEW user identifier — first appearance on this phone",
            ])
        #expect(flagged[1].emphasis == .warning)
    }
}

struct GrantCardVocabulary {
    /// The budget line: counted budgets name the ATTEMPT semantics; an
    /// absent budget is the word, never a blank.
    @Test func theBudgetLineNamesAttemptSemanticsOrUnbounded() {
        let counted = card(record(useCount: 500)).rows.first { $0.label == "budget" }
        #expect(counted?.value == "500 uses — spent per ATTEMPT, not per request")
        let unbounded = card(record()).rows.first { $0.label == "budget" }
        #expect(unbounded?.value == "Unbounded")
    }

    /// human_in_loop=true renders the deny-with-reason truth — the grant
    /// DENIES until a channel exists; false still renders (every field
    /// renders).
    @Test func humanInLoopRendersTheDenyTruth() {
        let armed = card(record(humanInLoop: true)).rows.first {
            $0.label == "human in loop"
        }
        #expect(
            armed?.value
                == "Requires a live human decision per use — no channel exists "
                + "yet, so this grant DENIES until one does")
        #expect(armed?.emphasis == .warning)
        let off = card(record()).rows.first { $0.label == "human in loop" }
        #expect(off?.value == "No per-use human decision required")
    }

    /// gortyn/phase-6 P6-11: an ALLOWANCE (an ssh-signing record marked
    /// human-in-loop) carries the operator's words (2026-10-05: W1, X1,
    /// X4). The finite copy names the per-ask spend; the unlimited one drops
    /// that clause and its budget row says asks are not capped. A marked
    /// record of another class keeps the deny truth and the plain
    /// "Unbounded" (decision 7: nothing ever asks for it).
    /// gortyn/7.1 (the operator's ruling, 2026-10-13): the allowance row's
    /// factors come from ONE list, joined "A" / "A or B" / "A, B, or C".
    /// 7.1 ships Touch ID alone; each factor joins in the milestone that
    /// makes proxd serve it.
    @Test func theApprovalFactorsJoinWithASerialComma() {
        #expect(GrantCard.approvalFactors == ["Touch ID"])
        #expect(GrantCard.factorList(["Touch ID"]) == "Touch ID")
        #expect(
            GrantCard.factorList(["Touch ID", "a YubiKey PIN+touch"])
                == "Touch ID or a YubiKey PIN+touch")
        #expect(
            GrantCard.factorList(["Touch ID", "a YubiKey PIN+touch", "a phone"])
                == "Touch ID, a YubiKey PIN+touch, or a phone")
    }

    @Test func anAllowanceCarriesTheOperatorsCopyAndOtherClassesKeepTheDenyTruth() {
        let signing = GrantBaselineRecord.Binding.sshSigning(
            allowSelfRequester: true, requesterDeviceUUIDs: [],
            keyFingerprints: ["SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"],
            kinds: ["userauth"], anyUser: false, users: ["git"],
            anyDestination: true, destHostkeyFingerprints: [],
            allowUnboundDestination: false, sshsigNamespaces: [])
        func rows(_ record: GrantBaselineRecord) -> (budget: String?, loop: GrantCard.Row?) {
            let rows = card(record).rows
            return (
                rows.first { $0.label == "budget" }?.value,
                rows.first { $0.label == "human in loop" })
        }
        let finite = rows(
            record(
                id: "sign-allow", grantClass: "ssh-signing", binding: signing,
                useCount: 4, humanInLoop: true))
        #expect(finite.budget == "4 uses — spent per ATTEMPT, not per request")
        #expect(
            finite.loop?.value
                == "An allowance: each use needs a user-verified human approval at this "
                + "seat, asked only for sandboxes the owner allowed to ask; each ask "
                + "spends a use, answered or not. Approval works with Touch ID. "
                + "Unanswered or declined → refused. Other seats' requests → refused. "
                + "At audit posture: proceeds without asking, logged.")
        #expect(finite.loop?.emphasis == .warning)

        let unlimited = rows(
            record(
                id: "sign-allow", grantClass: "ssh-signing", binding: signing,
                humanInLoop: true))
        #expect(unlimited.budget == "Unbounded — asks are not capped; unanswered asks slow down")
        #expect(
            unlimited.loop?.value
                == "An allowance: each use needs a user-verified human approval at this "
                + "seat, asked only for sandboxes the owner allowed to ask. Approval "
                + "works with Touch ID. Unanswered or declined → refused. Other seats' "
                + "requests → refused. At audit posture: proceeds without asking, logged.")

        // A standing signing record is no allowance: plain "Unbounded".
        let standing = rows(
            record(id: "sign-standing", grantClass: "ssh-signing", binding: signing))
        #expect(standing.budget == "Unbounded")
        #expect(standing.loop?.value == "No per-use human decision required")

        // Admission and egress keep the deny truth, finite or not.
        let deny =
            "Requires a live human decision per use — no channel exists yet, so this "
            + "grant DENIES until one does"
        var markedEgress = egress()
        markedEgress.humanInLoop = true
        for (marked, expectedBudget) in [
            (record(humanInLoop: true), "Unbounded"),
            (record(useCount: 4, humanInLoop: true), "4 uses — spent per ATTEMPT, not per request"),
            (markedEgress, "Unbounded"),
        ] {
            let (budget, loop) = rows(marked)
            #expect(loop?.value == deny, "\(marked.grantClass)")
            #expect(budget == expectedBudget, "\(marked.grantClass)")
        }
    }

    /// Every `any_*` bit is an amber badge — never an empty list a
    /// reader could mistake for "nothing authorized".
    @Test func wildcardBitsAreBadgesNeverEmptyLists() {
        let signing = card(
            record(
                id: "sign-mac", grantClass: "ssh-signing",
                binding: .sshSigning(
                    allowSelfRequester: true, requesterDeviceUUIDs: [],
                    keyFingerprints: ["SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"],
                    kinds: ["userauth"], anyUser: true, users: [],
                    anyDestination: true, destHostkeyFingerprints: [],
                    allowUnboundDestination: false, sshsigNamespaces: [])))
        #expect(
            signing.rows.contains(
                GrantCard.Row(label: "users", value: "ANY user", emphasis: .anyBadge)))
        #expect(
            signing.rows.contains(
                GrantCard.Row(
                    label: "destination", value: "ANY destination", emphasis: .anyBadge)))
        // The fingerprint row carries the full value; the view chunks it.
        #expect(
            signing.rows.contains(
                GrantCard.Row(
                    label: "key",
                    value: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    emphasis: .fingerprint)))
        let anyHost = card(egress(anyEndpointHost: true, models: ["m1"]))
        #expect(
            anyHost.rows.contains(
                GrantCard.Row(
                    label: "endpoint host", value: "ANY endpoint host",
                    emphasis: .anyBadge)))
    }

    /// gortyn/6.3 P6-12 (future/0131's first remedy): a fingerprint is shown
    /// as its `SHA256:` prefix and fixed chunks of four, and the chunks hold
    /// exactly the value, so nothing the view draws is outside it. The
    /// worked value is 0131's, which iOS once hyphenated mid-value.
    @Test func fingerprintsChunkInFoursWithNothingOutsideTheValue() {
        let value = "SHA256:YfTPjsN25zqgpdL623yxFqe0kkpgnw7AFmAuY9M/KFk"
        let chunks = GrantCard.fingerprintChunks(value)
        #expect(
            chunks == [
                "SHA256:", "YfTP", "jsN2", "5zqg", "pdL6", "23yx", "Fqe0", "kkpg", "nw7A",
                "FmAu", "Y9M/", "KFk",
            ])
        #expect(chunks.joined() == value)
        // Edge shapes: no prefix, a bare prefix, nothing, a short tail, and
        // grapheme clusters kept whole; every one rejoins byte-exactly.
        #expect(GrantCard.fingerprintChunks("abcdefghij") == ["abcd", "efgh", "ij"])
        #expect(GrantCard.fingerprintChunks("SHA256:") == ["SHA256:"])
        #expect(GrantCard.fingerprintChunks("").isEmpty)
        for odd in ["MD5:ab:cd:ef", "a:", ":abcde", "SHA256:e\u{301}e\u{301}xyz🔑ab"] {
            let pieces = GrantCard.fingerprintChunks(odd)
            #expect(pieces.joined() == odd, "\(odd)")
            #expect(Array(pieces.joined().utf8) == Array(odd.utf8), "\(odd)")
        }
        // The rows that carry fingerprints are the chunked emphasis.
        let signing = card(
            record(
                id: "sign-mac", grantClass: "ssh-signing",
                binding: .sshSigning(
                    allowSelfRequester: true, requesterDeviceUUIDs: [],
                    keyFingerprints: [value], kinds: ["userauth"], anyUser: false,
                    users: ["git"], anyDestination: false,
                    destHostkeyFingerprints: ["SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA"],
                    allowUnboundDestination: false, sshsigNamespaces: [])))
        #expect(
            signing.rows.filter { $0.emphasis == .fingerprint }.map(\.label)
                == ["key", "destination"])
    }

    /// The seat line is approver-side naming: petname + uuid fragment +
    /// the 4-word family, all from the phone's baseline.
    @Test func theSeatLineResolvesApproverSideNaming() throws {
        let seatRow = card(record()).rows.first { $0.label == "seat" }
        let words = try #require(DeviceIdentity.confirmationWords(seatA))
        #expect(seatRow?.value == "odin · …\(seatA.suffix(12)) · \(words)")
    }

    /// A window in the upper half of its CLASS ceiling is badged
    /// LONG-LIVED (the half-of-bound convention, class-aware): the
    /// ssh-admission boundary sits at 90 of 180 days, ssh-signing's at
    /// 45 of 90 — and an unknown class this build cannot judge gets no
    /// badge rather than a wrong one.
    @Test func longWindowsAreBadgedPerClassCeiling() {
        let day: UInt64 = 24 * 3_600
        let long = card(record(expiresAt: t0 + 91 * day)).rows.filter {
            $0.value.hasPrefix("LONG-LIVED")
        }
        #expect(
            long.map(\.value) == [
                "LONG-LIVED — over half the ssh-admission ceiling (180 days)"
            ])
        let boundary = card(record(expiresAt: t0 + 90 * day)).rows.filter {
            $0.value.hasPrefix("LONG-LIVED")
        }
        #expect(boundary.isEmpty)

        let signing = record(
            id: "sign-mac", grantClass: "ssh-signing",
            binding: .sshSigning(
                allowSelfRequester: true, requesterDeviceUUIDs: [],
                keyFingerprints: [], kinds: ["userauth"], anyUser: true,
                users: [], anyDestination: true, destHostkeyFingerprints: [],
                allowUnboundDestination: false, sshsigNamespaces: []),
            expiresAt: t0 + 46 * day)
        #expect(
            card(signing).rows.contains {
                $0.value == "LONG-LIVED — over half the ssh-signing ceiling (90 days)"
            })

        let unknown = card(
            record(grantClass: "some-future-class", expiresAt: t0 + 400 * day))
        #expect(unknown.rows.filter { $0.value.hasPrefix("LONG-LIVED") }.isEmpty)
    }

    /// The window renders deterministically in UTC.
    @Test func theWindowRendersDeterministicUTC() {
        #expect(
            GrantCard.windowText(notBefore: t0, expiresAt: t0 + 3_600)
                == "2027-01-15 08:00 UTC → 2027-01-15 09:00 UTC (1 hour)")
    }

    /// A re-appearing revoked id carries its history row — the SEEN
    /// decision, on the card itself.
    @Test func aReAddRendersItsRevocationHistory() {
        let history = card(record(), previouslyRevokedAtSeq: 4).rows.first {
            $0.label == "history"
        }
        #expect(
            history?.value == "Previously revoked at set sequence 4 — re-approving re-arms it")
        #expect(history?.emphasis == .warning)
    }
}

struct GrantFreeFormRendering {
    /// A non-ASCII free-form value renders VERBATIM (a CJK model name
    /// stays readable) on the flagged emphasis — the view paints the
    /// non-ASCII scalars in the alarm color — with the exact-scalars
    /// WARNING row directly beneath it; pure printable ASCII renders
    /// plain monospace with no twin.
    @Test func nonASCIIRendersVerbatimWithTheEscapeTwin() {
        let cjk = card(egress(models: ["claude-日本"], requestClasses: ["small"]))
        let modelRows = cjk.rows.filter { $0.label == "model" }
        #expect(
            modelRows.contains(
                GrantCard.Row(
                    label: "model", value: "claude-日本",
                    emphasis: .monospaceNonASCII)),
            "verbatim stays, on the flagged emphasis")
        #expect(
            modelRows.contains(
                GrantCard.Row(
                    label: "model",
                    value: "contains non-ASCII characters — exact scalars: "
                        + "claude-\\u{65E5}\\u{672C}",
                    emphasis: .warning)))
        #expect(GrantCard.escapedTwin("claude-3") == nil)
        let ascii = card(egress(models: ["claude-3"], requestClasses: ["small"]))
        #expect(
            ascii.rows.contains(
                GrantCard.Row(label: "model", value: "claude-3", emphasis: .monospace)))
    }

    /// Same-set confusable pairs are flagged naming the lookalike — the
    /// Cyrillic-а classic. Distinct members stay unflagged.
    @Test func sameSetConfusablePairsAreFlagged() {
        // The second string's `а` is U+0430 CYRILLIC SMALL LETTER A.
        let confusable = card(
            egress(models: ["claude", "clаude"], requestClasses: ["small"]))
        let flags = confusable.rows.filter { $0.value.contains("looks like:") }
        #expect(flags.count == 2, "both members flag each other")
        #expect(flags.first?.emphasis == .warning)

        let distinct = card(egress(models: ["m1", "m2"], requestClasses: ["small"]))
        #expect(distinct.rows.filter { $0.value.contains("looks like:") }.isEmpty)
    }

    /// Scalar provider/host fields carry the same warning contract as list
    /// members; neither can bypass the red verbatim row + escaped twin.
    @Test func providerAndEndpointHostCarryTheEscapeTwin() {
        // Both leading characters are U+0430 CYRILLIC SMALL LETTER A.
        let rows = card(
            egress(provider: "аnthropic", endpointHost: "аpi.example.com"))
            .rows
        for (label, value, escaped) in [
            ("provider", "аnthropic", "\\u{430}nthropic"),
            ("endpoint host", "аpi.example.com", "\\u{430}pi.example.com"),
        ] {
            #expect(
                rows.contains(
                    GrantCard.Row(
                        label: label, value: value, emphasis: .monospaceNonASCII)))
            #expect(
                rows.contains(
                    GrantCard.Row(
                        label: label,
                        value: "contains non-ASCII characters — exact scalars: \(escaped)",
                        emphasis: .warning)))
        }
    }
}

struct GrantSetLevelRows {
    @Test func theSetLevelRowsRenderTheContract() {
        #expect(GrantDiff.seqRow(oldSeq: 7, newSeq: 8) == "Grant set: sequence 7 → 8")
        #expect(GrantDiff.scopeRow == "Complete for: the whole fleet (every seat)")
        #expect(GrantDiff.untouchedRow == "Grant plane: not touched by this ceremony")
        #expect(
            GrantDiff.revokedHeader(3)
                == "Revoked by this ceremony (3)")
    }

    /// The approve button carries the counts (the triple-loudness's
    /// second leg); op `none` keeps the bare v4 title.
    @Test func theApproveTitleCarriesTheCounts() {
        let baseline = GrantPlaneBaseline(
            lastSignedSeq: 7,
            records: [
                record(id: "adm-keep"), record(id: "adm-gone"), record(id: "adm-move"),
            ])
        let replace = CeremonyRequest.Grants.replace(
            .init(
                installedSeq: 7, refreshIntervalSecs: nil,
                records: [
                    CeremonyRequest.GrantRecord(
                        grantID: "adm-new", subjectUser: subject, seatDeviceUUID: seatA,
                        grantClass: .sshAdmission,
                        binding: .sshAdmission(
                            .init(dialerDeviceUUIDs: [seatA], targetServices: ["ssh"])),
                        notBeforeUnix: t0, expiresAtUnix: t0 + 3_600,
                        useCount: nil, humanInLoop: false)
                ]))
        let diff = GrantDiff.compute(
            baseline: baseline, knownUserIDs: nil, grants: replace)
        #expect(
            GrantDiff.approveTitle(epoch: 12, diff: diff)
                == "Approve & sign epoch 12 · grant set sequence 8 — 1 added, 3 REVOKED")

        let untouched = GrantDiff.compute(
            baseline: baseline, knownUserIDs: nil, grants: .none)
        #expect(
            GrantDiff.approveTitle(epoch: 12, diff: untouched)
                == "Approve & sign epoch 12")
        #expect(GrantDiff.approveTitle(epoch: 12, diff: nil) == "Approve & sign epoch 12")

        let rebuiltRevoke = GrantDiff.compute(
            baseline: GrantPlaneBaseline(
                lastSignedSeq: 7, records: [], rebuiltFromAnchorAtSeq: 7),
            knownUserIDs: nil,
            grants: .replace(
                .init(installedSeq: 7, refreshIntervalSecs: nil, records: [])))
        #expect(
            GrantDiff.approveTitle(epoch: 12, diff: rebuiltRevoke)
                == "Approve & sign epoch 12 · grant set sequence 8 — "
                + "ALL grants REVOKED (prior count unknown)")
    }
}

struct WordFamilyPolicy {
    /// The `render(preimageOrigin:)` rule: a baseline-held identifier
    /// draws the 4-word family; composer-carried material draws ≥64 bits
    /// (8 words) — a composer-authored preimage makes a 32-bit rendering
    /// grindable. Both shipped families route through this policy.
    @Test func theWordFamilyFollowsThePreimageOrigin() throws {
        let digest = SHA256.hash(data: Data("policy".utf8))
        let short = DeviceIdentity.render(preimageOrigin: .baselineHeld, digest: digest)
        let long = DeviceIdentity.render(
            preimageOrigin: .composerCarried, digest: digest)
        #expect(short.split(separator: "-").count == 4)
        #expect(long.split(separator: "-").count == 8)
        #expect(long.hasPrefix(short), "same digest, same list — the long family extends")

        // The shipped families sit on the right arms.
        let uuidWords = try #require(DeviceIdentity.confirmationWords(seatA))
        #expect(uuidWords.split(separator: "-").count == 4)
        let keyWords = try #require(
            DeviceIdentity.keyBindingWords(
                endpointID: Data(repeating: 0x11, count: 32),
                capabilityPubkey: Data(repeating: 0x22, count: 32)))
        #expect(keyWords.split(separator: "-").count == 8)
    }
}

/// Window durations (T3, W9): the two largest units, rounded down, with
/// `about` when the rounding dropped a remainder. The three raw-seconds
/// windows are the ones future/0131 recorded on the phone.
struct GrantDurationText {
    @Test func wholeValuesAreUnchanged() {
        #expect(GrantCard.durationText(90 * 86_400) == "90 days")
        #expect(GrantCard.durationText(86_400) == "1 day")
        #expect(GrantCard.durationText(3_600) == "1 hour")
        #expect(GrantCard.durationText(45) == "45 s")
        #expect(GrantCard.durationText(0) == "0 s")
    }

    @Test func theRecordedRawSecondsWindowsReadAsDuration() {
        #expect(GrantCard.durationText(7_596_786) == "about 87 days 22 hours")
        #expect(GrantCard.durationText(7_159_986) == "about 82 days 20 hours")
        #expect(GrantCard.durationText(17_428) == "about 4 hours 50 min")
    }

    /// 75 days and 293 s must not read as a whole-day window.
    @Test func aDroppedRemainderIsNeverSilent() {
        #expect(GrantCard.durationText(6_480_293) == "about 75 days")
        #expect(GrantCard.durationText(26 * 3_600) == "1 day 2 hours")
        #expect(GrantCard.durationText(90) == "1 min 30 s")
    }
}
