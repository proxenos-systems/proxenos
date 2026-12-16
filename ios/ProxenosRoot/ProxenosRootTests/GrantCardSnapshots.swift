// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Screenshots for the record (gortyn/6.3, M6.3): the app's own card views
// (`GrantCardView`, `ReissuedCardView`) rendered off-screen to PNG on the
// simulator. They show an allowance's human-in-loop row (finite and
// unlimited), a marked egress record keeping the deny text, the chunked
// fingerprints, and a REISSUED pair. Opt-in: the test runs only when
// PROXENOS_SNAPSHOT_DIR names a directory (injected into the .xctestrun the
// way PROXENOS_VECTORS_DIR is) and skips otherwise. It checks nothing the
// row tests do not already pin; these files are evidence of the rendering.

import SwiftUI
import Testing

@testable import ProxenosRoot

private let snapshotDir = ProcessInfo.processInfo.environment["PROXENOS_SNAPSHOT_DIR"]
private let seat = fixtureUUID("snap-s")
private let subject = "123e4567-e89b-12d3-a456-426614174000"
private let t0: UInt64 = 1_800_000_000
private let day: UInt64 = 86_400

private func signingAllowance(id: String, useCount: UInt32?) -> GrantBaselineRecord {
    GrantBaselineRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: "ssh-signing",
        binding: .sshSigning(
            allowSelfRequester: true, requesterDeviceUUIDs: [],
            keyFingerprints: ["SHA256:YfTPjsN25zqgpdL623yxFqe0kkpgnw7AFmAuY9M/KFk"],
            kinds: ["userauth"], anyUser: false, users: ["git"], anyDestination: false,
            destHostkeyFingerprints: ["SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU"],
            allowUnboundDestination: false, sshsigNamespaces: []),
        notBeforeUnix: t0, expiresAtUnix: t0 + 30 * day, useCount: useCount,
        humanInLoop: true)
}

@MainActor
private func card(_ record: GrantBaselineRecord, previouslyRevokedAtSeq: UInt64? = nil)
    -> GrantCard
{
    GrantCard(
        record: record, naming: GrantNaming(petnames: [seat: "mac-dev"]), isNewUser: false,
        previouslyRevokedAtSeq: previouslyRevokedAtSeq)
}

@MainActor
private func write(_ view: some View, _ name: String, to dir: URL) throws {
    let framed = view
        .padding(12)
        .frame(width: 390, alignment: .leading)
        .background(Color.white)
        .environment(\.colorScheme, .light)
    let renderer = ImageRenderer(content: framed)
    renderer.scale = 3
    let image = try #require(renderer.uiImage, "\(name) rendered nothing")
    let png = try #require(image.pngData(), "\(name) has no PNG")
    try png.write(to: dir.appendingPathComponent("\(name).png"))
}

struct GrantCardSnapshots {
    @MainActor
    @Test(.enabled(if: snapshotDir != nil))
    func renderTheRecordsCards() throws {
        let dir = URL(fileURLWithPath: try #require(snapshotDir))
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        let finite = signingAllowance(id: "github-push-mac-dev", useCount: 4)
        try write(
            GrantCardView(card: card(finite), marker: .added, color: .green),
            "m6.3-allowance-finite", to: dir)
        try write(
            GrantCardView(
                card: card(signingAllowance(id: "github-push-mac-dev", useCount: nil)),
                marker: .added, color: .green),
            "m6.3-allowance-unlimited", to: dir)

        let egress = GrantBaselineRecord(
            grantID: "offload-egress-mac", subjectUser: subject, seatDeviceUUID: seat,
            grantClass: "inference-egress",
            binding: .inferenceEgress(
                providerScopes: [
                    .init(
                        provider: "anthropic", anyEndpointHost: false,
                        endpointHost: "api.anthropic.com", anyModel: false,
                        models: ["claude-haiku-4-5"])
                ],
                anyRequestClass: false, requestClasses: ["small"]),
            notBeforeUnix: t0, expiresAtUnix: t0 + 30 * day, useCount: 500, humanInLoop: true)
        try write(
            GrantCardView(card: card(egress), marker: .added, color: .green),
            "m6.3-egress-marked-keeps-deny", to: dir)

        // A REISSUED pair, through the real diff: the finite allowance
        // renewed under a new id with a new window and budget.
        var renewed = finite
        renewed.grantID = "github-push-mac-dev-2"
        renewed.notBeforeUnix += 30 * day
        renewed.expiresAtUnix += 30 * day
        renewed.useCount = 8
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(lastSignedSeq: 7, records: [finite]),
            knownUserIDs: [subject: "1"],
            grants: .replace(
                .init(
                    installedSeq: 7, refreshIntervalSecs: nil,
                    records: [
                        CeremonyRequest.GrantRecord(
                            grantID: renewed.grantID, subjectUser: subject,
                            seatDeviceUUID: seat, grantClass: .sshSigning,
                            binding: .sshSigning(
                                .init(
                                    allowSelfRequester: true, requesterDeviceUUIDs: [],
                                    keyFingerprints: [
                                        "SHA256:YfTPjsN25zqgpdL623yxFqe0kkpgnw7AFmAuY9M/KFk"
                                    ],
                                    kinds: ["userauth"], anyUser: false, users: ["git"],
                                    anyDestination: false,
                                    destHostkeyFingerprints: [
                                        "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU"
                                    ],
                                    allowUnboundDestination: false, sshsigNamespaces: [])),
                            notBeforeUnix: renewed.notBeforeUnix,
                            expiresAtUnix: renewed.expiresAtUnix, useCount: 8,
                            humanInLoop: true)
                    ])))
        let change = try #require(diff.change)
        let row = try #require(change.reissued.first, "the renewal must pair")
        try write(
            VStack(alignment: .leading, spacing: 6) {
                Text(GrantDiff.reissuedHeader(change.reissued.count)).font(.callout.bold())
                ReissuedCardView(card: card(row.new), fieldChanges: row.fieldChanges)
                Text(GrantDiff.approveTitle(epoch: 29, diff: diff))
                    .font(.footnote.bold())
                    .foregroundStyle(.blue)
            },
            "m6.3-reissued", to: dir)
    }
}
