// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Renders of the release-readiness T3 pass 1 components, and the reserved-
// height check behind "no layout shift": every baseline state renders at the
// same height, so the diff rows below sit at the same place whatever the
// state. PNGs are written only when PROXENOS_SNAPSHOT_DIR is set (an output
// directory, armed by ios/tools/simulator-tests.sh); the height check always
// runs.

import SwiftUI
import Testing

@testable import ProxenosRoot

private let snapshotDir = ProcessInfo.processInfo.environment["PROXENOS_SNAPSHOT_DIR"]

/// The four baseline states plus the restore badge, at their WORST
/// realistic length (a five-digit epoch).
@MainActor
private func statusRows() -> [(String, StatusRow)] {
    let states: [(String, BaselineHealth)] = [
        ("intact", .intact(lastSignedEpoch: 99_999, memberCount: 999)),
        ("recovered", .recovered(lastSignedEpoch: 99_999)),
        ("lost", .lost),
        ("unreadable", .unreadable),
    ]
    var rows = states.map { name, health in
        (
            name,
            StatusRow(
                symbol: health.symbol, tint: health.tint, title: health.title,
                line: health.line, showDetails: name == "intact" ? nil : {})
        )
    }
    rows.append(
        (
            "restore",
            StatusRow(
                symbol: RestoreBadge.symbol, tint: .red, title: RestoreBadge.title,
                line: RestoreBadge.line, showDetails: {})
        ))
    return rows
}

/// A Form row's content width on a 393 pt phone: 16 pt section insets and
/// 16 pt cell padding each side.
private let rowWidth: CGFloat = 393 - 64

@MainActor
private func rendered(_ view: some View, width: CGFloat) -> UIImage? {
    let renderer = ImageRenderer(
        content: view
            .frame(width: width, alignment: .leading)
            .background(Color.white)
            .environment(\.colorScheme, .light))
    renderer.scale = 3
    return renderer.uiImage
}

struct ApprovalCopyLayout {
    /// The phone widths the app runs on (iPhone SE 1st gen through Pro Max)
    /// and a large accessibility text size: the claim holds at each (review
    /// #594 /5 — at 320 pt the recovered and lost lines wrap past three).
    @MainActor
    @Test(arguments: [320, 375, 393, 440] as [CGFloat])
    func everyBaselineStateReservesTheSameHeight(screenWidth: CGFloat) throws {
        for size in [DynamicTypeSize.large, .accessibility3] {
            let heights = try statusRows().map { name, row in
                try #require(
                    rendered(
                        row.environment(\.dynamicTypeSize, size), width: screenWidth - 64),
                    "\(name) rendered nothing"
                ).size.height
            }
            #expect(
                Set(heights).count == 1,
                "at \(screenWidth) pt, \(size): heights differ: \(heights)")
        }
    }
}

struct ApprovalCopySnapshots {
    @MainActor
    @Test(.enabled(if: snapshotDir != nil))
    func renderTheT3Components() throws {
        let dir = URL(fileURLWithPath: try #require(snapshotDir))
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        func write(_ view: some View, _ name: String) throws {
            let image = try #require(
                rendered(view.padding(16), width: rowWidth + 32), "\(name) rendered nothing")
            let png = try #require(image.pngData(), "\(name) has no PNG")
            try png.write(to: dir.appendingPathComponent("t3-\(name).png"))
        }

        for (name, row) in statusRows() {
            try write(row, "baseline-\(name)")
        }
        try write(
            VStack(alignment: .leading, spacing: 12) {
                GrantSectionHeader(
                    text: GrantDiff.revokedHeader(3), symbol: "xmark.octagon.fill", tint: .red)
                GrantSectionHeader(
                    text: GrantDiff.reissuedHeader(2), symbol: "arrow.triangle.2.circlepath",
                    tint: .blue)
                GrantSectionHeader(
                    text: GrantDiff.addedHeader(4), symbol: "plus.circle.fill", tint: .green)
                GrantSectionHeader(
                    text: GrantDiff.changedHeader(1), symbol: "pencil.circle.fill",
                    tint: .orange)
            }, "section-headers")
        try write(
            VStack(alignment: .leading, spacing: 12) {
                RelayPathRow(
                    title: "Proxenos Relay Subscription",
                    detail: "For the mesh this phone roots, not this phone or an account",
                    hub: "antenna.radiowaves.left.and.right", tint: .blue)
                RelayPathRow(
                    title: "Personal Relay", detail: "Free · authorize it in a ceremony",
                    hub: "server.rack", tint: .primary)
                RelayPathRow(
                    title: "LAN-only", detail: "Free · machines on the same network; no relays",
                    hub: nil, tint: .primary)
            }, "relay-options")
        try write(
            Text(
                memberCertValidityLine(
                    validitySeconds: CeremonyEngine.defaultValiditySeconds,
                    now: Date(timeIntervalSince1970: 1_791_763_200))
            ).font(.footnote), "member-cert-validity")
        try write(
            ErrorSheet(error: PresentedError(CeremonyError.restoreUnreconciled)) {}
                .frame(height: 420), "error-sheet")
    }
}
