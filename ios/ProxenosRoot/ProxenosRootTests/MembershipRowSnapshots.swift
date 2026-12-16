// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The approval screen's membership rows, rendered: a new member keyed and
// keyless, a re-enrollment, a removed member with its confirmation words,
// and an endpoint change. Each row must show every line WHOLE at 320 pt
// (Display Zoom on the narrowest supported phones, the width
// ApprovalCopyLayout also checks), 375 pt (iPhone SE 3rd generation: 750 px
// at scale 2 in its simulator profile) and 393 pt, at the default text size
// and at .accessibility1. The relay rows are rendered too, and
// RelayRowLayout checks that their lines wrap rather than cut. PNGs (320
// and 393 pt) are written only when PROXENOS_SNAPSHOT_DIR is set (armed by
// ios/tools/simulator-tests.sh); the layout checks always run.

import SwiftUI
import Testing

@testable import ProxenosRoot

private let snapshotDir = ProcessInfo.processInfo.environment["PROXENOS_SNAPSHOT_DIR"]

/// The rows at realistic worst lengths: canonical uuids (so the four
/// confirmation words render), 64-hex keys and endpoints.
@MainActor
private func membershipRows() -> [(String, AnyView)] {
    let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
    let key = "1a2b3c4d5e6f7a8b" + String(repeating: "c1", count: 24)
    let allocated = MemberRow.identityDetail(fixtureUUID("relay"))
    return [
        (
            "new-keyed",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: key))
        ),
        (
            "new-keyless",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: nil))
        ),
        (
            "new-keyless-key-dropped",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: nil, readd: ("odin", .dropped)))
        ),
        (
            "new-key-replaced",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: key, readd: ("odin", .replaced)))
        ),
        (
            "new-key-added",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: key, readd: ("odin", .added)))
        ),
        (
            "reenrollment",
            AnyView(
                NewMemberSummary(
                    reenrollmentOf: "odin", enrollsAs: allocated, endpointIDHex: endpoint,
                    capabilityPubkeyHex: key))
        ),
        (
            "removed",
            AnyView(
                MemberRow(
                    marker: .removed, name: "odin",
                    detail: MemberRow.identityDetail(fixtureUUID("dev-a")), color: .red))
        ),
        (
            "endpoint-change",
            AnyView(
                MemberRow(
                    marker: .changed, name: "odin",
                    detail: NewMemberCopy.endpointChangeLine(
                        old: endpoint, new: "fedcba9876543210" + String(repeating: "44", count: 24)),
                    color: .orange))
        ),
    ]
}

@MainActor
private func rendered(_ view: some View, width: CGFloat?, size: DynamicTypeSize) -> UIImage? {
    let content =
        view
        .environment(\.dynamicTypeSize, size)
        .environment(\.colorScheme, .light)
    let renderer =
        width.map {
            ImageRenderer(
                content: AnyView(
                    content.frame(width: $0, alignment: .leading).background(Color.white)))
        }
        ?? ImageRenderer(
            content: AnyView(content.fixedSize().background(Color.white)))
    renderer.scale = 3
    return renderer.uiImage
}

private let widths: [CGFloat] = [320, 375, 393]
private let snapshotWidths: [CGFloat] = [320, 393]
private let sizes: [DynamicTypeSize] = [.large, .accessibility1]

struct MembershipRowLayout {
    /// Every line is shown whole: a row whose natural one-line width exceeds
    /// the Form row's width must lay out TALLER at that width than at its
    /// natural size, i.e. its lines wrap. A row cut to one line (a line
    /// limit, a truncation) keeps its natural height and fails here. This is
    /// a stand-in for "no system ellipsis": it cannot see a line cut while
    /// another line of the same row wraps, nor clipping by a fixed frame.
    @MainActor
    @Test func everyRowWrapsRatherThanCuts() throws {
        for width in widths {
            let rowWidth = width - 64
            for size in sizes {
                for (name, row) in membershipRows() {
                    let natural = try #require(
                        rendered(row, width: nil, size: size), "\(name) rendered nothing"
                    ).size
                    let fitted = try #require(
                        rendered(row, width: rowWidth, size: size), "\(name) rendered nothing"
                    ).size
                    #expect(
                        natural.width <= rowWidth || fitted.height > natural.height,
                        """
                        \(name) at \(width) pt, \(size): natural \(natural), fitted \
                        \(fitted) in \(rowWidth) pt: a line is cut, not wrapped
                        """)
                }
            }
        }
    }

    /// A member row shows its detail whole: the row widens over a twin with
    /// a one-character detail by as much as the detail itself widens,
    /// rendered as written in the row's font (Text(verbatim:), footnote
    /// monospaced), within 1 pt for rounding. A cut made by the app (the
    /// 20-character cap the removed-member row once had, which hid its
    /// confirmation words) widens it less, by about a character per letter
    /// cut, and fails here. The wrap check above cannot see such a cut: it
    /// judges how a given string lays out, not whether the string was cut.
    /// This pins MemberRow; ContentView's call that hands it the detail is
    /// read, not tested.
    @MainActor
    @Test func aMemberRowShowsItsDetailWhole() throws {
        let removed = MemberRow.identityDetail(fixtureUUID("dev-a"))
        let words = try #require(removed.components(separatedBy: " · ").last)
        #expect(removed.hasPrefix("…"), "the fragment")
        #expect(words.split(separator: "-").count == 4, "four confirmation words: \(removed)")
        let details = [
            removed,
            NewMemberCopy.endpointChangeLine(
                old: "0123456789abcdef" + String(repeating: "22", count: 24),
                new: "fedcba9876543210" + String(repeating: "44", count: 24)),
        ]
        func width(_ view: some View, _ size: DynamicTypeSize) throws -> CGFloat {
            try #require(rendered(view, width: nil, size: size)).size.width
        }
        // An empty name, so the detail is the widest line of both rows.
        func row(_ detail: String) -> some View {
            MemberRow(marker: .removed, name: "", detail: detail, color: .red)
        }
        func text(_ detail: String) -> some View {
            Text(verbatim: detail).font(.footnote.monospaced())
        }
        for size in sizes {
            for detail in details {
                let rowExtra = try width(row(detail), size) - width(row("…"), size)
                let textExtra = try width(text(detail), size) - width(text("…"), size)
                #expect(
                    rowExtra >= textExtra - 1,
                    "\(size): \(detail) widened the row by \(rowExtra) pt, as written \(textExtra) pt")
            }
        }
    }

    /// The re-add warning is drawn: for each of its three cases, the
    /// new-member row grows when the removed member's name in the line is
    /// longer. Both rows are re-adds, so they share the re-add heading, and
    /// the name appears only in the line: the row can grow only if the line
    /// is drawn. A row with no re-add is no baseline, since its heading is
    /// another, shorter string. The condition is pinned by its own test;
    /// this pins that the row shows what the condition finds.
    @MainActor
    @Test func theReaddWarningIsDrawn() throws {
        let enrollsAs = MemberRow.identityDetail(fixtureUUID("relay"))
        let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
        let key = "1a2b3c4d5e6f7a8b" + String(repeating: "c1", count: 24)
        let longName = "odin, the build machine in the north rack of the west wing"
        for (change, rowKey) in [
            (ReaddKeyChange.dropped, nil), (.replaced, key), (.added, key),
        ] as [(ReaddKeyChange, String?)] {
            func height(_ name: String) throws -> CGFloat {
                try #require(
                    rendered(
                        NewMemberSummary(
                            reenrollmentOf: nil, enrollsAs: enrollsAs, endpointIDHex: endpoint,
                            capabilityPubkeyHex: rowKey, readd: (name, change)),
                        width: 320 - 64, size: .large)
                ).size.height
            }
            let short = try height("odin")
            let long = try height(longName)
            #expect(
                long > short,
                "\(change): the row is \(long) pt with the long name, \(short) pt with \"odin\"")
        }
    }

    /// A new member whose key is spelled "" is drawn exactly as one with no
    /// key: the request's initializers fold "" to nil, but the row takes
    /// plain values, so it must fold too.
    @MainActor
    @Test func anEmptyKeyIsDrawnAsNoKey() throws {
        let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
        let enrollsAs = MemberRow.identityDetail(fixtureUUID("relay"))
        for size in sizes {
            func png(_ key: String?) throws -> Data {
                try #require(
                    rendered(
                        NewMemberSummary(
                            reenrollmentOf: nil, enrollsAs: enrollsAs, endpointIDHex: endpoint,
                            capabilityPubkeyHex: key),
                        width: 320 - 64, size: size)?.pngData())
            }
            #expect(try png("") == png(nil), "\(size): a \"\" key is not drawn as no key")
        }
    }

    /// A new member's other long lines on their own: the enrolment line,
    /// the endpoint and the capability key. The row check above cannot see a
    /// cut on any of them, since the row's title already wraps. At 320 pt
    /// and .accessibility1 each of these lines, as written, is wider than the
    /// row (checked first, so wrapping is distinguishable there), and the
    /// same row with a one-character value on that line is not; so the full
    /// row must be TALLER than that twin. A line held to one line leaves the
    /// two rows the same height and fails here. The enrolment line runs to
    /// five lines at this setting, its four words on the last three, so a
    /// limit of two would pass that comparison with every word hidden: the
    /// row must also grow when that value is doubled, which any limit that
    /// cuts the real value prevents. The endpoint and key lines are fixed at
    /// 16 hex characters (at most three lines here), so a value cannot be
    /// made longer to reach a limit of two or more on them. That limit is NOT
    /// pinned: at large text sizes it would hide the tail of the 16-character
    /// value. An owed item names the way to a full pin (the rows taking the
    /// already-formatted line).
    @MainActor
    @Test func eachNewMemberLineWrapsRatherThanCuts() throws {
        let rowWidth: CGFloat = 320 - 64
        let size = DynamicTypeSize.accessibility1
        let enrollsAs = MemberRow.identityDetail(fixtureUUID("relay"))
        let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
        let key = "1a2b3c4d5e6f7a8b" + String(repeating: "c1", count: 24)
        func row(enrollsAs: String, endpoint: String, key: String) -> some View {
            NewMemberSummary(
                reenrollmentOf: nil, enrollsAs: enrollsAs, endpointIDHex: endpoint,
                capabilityPubkeyHex: key)
        }
        func height(_ view: some View) throws -> CGFloat {
            try #require(rendered(view, width: rowWidth, size: size)).size.height
        }
        func wraps(_ line: String) throws -> Bool {
            // Proportional footnote: narrower than the monospaced lines, so
            // if it wraps at the row's width, they do too.
            let one = try #require(
                rendered(Text(verbatim: line).font(.footnote), width: nil, size: size))
            return one.size.width > rowWidth
        }
        let full = try height(row(enrollsAs: enrollsAs, endpoint: endpoint, key: key))
        let cases: [(String, String, CGFloat)] = [
            ("the enrolment line", "Will enroll as \(enrollsAs)",
             try height(row(enrollsAs: "a", endpoint: endpoint, key: key))),
            ("the endpoint line", NewMemberCopy.endpointLine(endpoint),
             try height(row(enrollsAs: enrollsAs, endpoint: "a", key: key))),
            ("the capability key line", NewMemberCopy.capabilityLine(key),
             try height(row(enrollsAs: enrollsAs, endpoint: endpoint, key: "a"))),
        ]
        let doubled = try height(
            row(enrollsAs: enrollsAs + " " + enrollsAs, endpoint: endpoint, key: key))
        #expect(
            doubled > full,
            "the enrolment line: the row is \(full) pt tall, with the value doubled \(doubled) pt: the line is cut, not wrapped")
        for (what, line, twin) in cases {
            #expect(try wraps(line), "\(what) does not need to wrap at \(rowWidth) pt")
            #expect(
                full > twin,
                "\(what): the row is \(full) pt tall, its twin \(twin) pt: the line is cut, not wrapped")
        }
    }

    /// The no-key sentence on its own: the row-level check above cannot see
    /// it, because a new member's title and "Will enroll as" line already
    /// wrap at phone widths. Here the keyless row is laid out at its keyed
    /// twin's natural width, where every other line fits on one line, so
    /// only the sentence can make it taller: cut to one line, it would not.
    @MainActor
    @Test func theNoKeySentenceWrapsRatherThanCuts() throws {
        let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
        let allocated = MemberRow.identityDetail(fixtureUUID("relay"))
        func row(_ key: String?) -> some View {
            NewMemberSummary(
                reenrollmentOf: nil, enrollsAs: allocated, endpointIDHex: endpoint,
                capabilityPubkeyHex: key)
        }
        for size in sizes {
            let keyed = try #require(
                rendered(row(String(repeating: "c1", count: 32)), width: nil, size: size)
            ).size
            let keyless = try #require(rendered(row(nil), width: nil, size: size)).size
            #expect(keyless.width > keyed.width, "\(size): the sentence is not the widest line")
            let fitted = try #require(
                rendered(row(nil), width: keyed.width, size: size)
            ).size
            #expect(
                fitted.height > keyless.height,
                "\(size): at \(keyed.width) pt the no-key sentence is cut, not wrapped")
        }
    }
}

/// The typesetting language the approval screen sets on these rows
/// (ApprovalRows), so a PNG shows what the screen shows.
private let screenLanguage = Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier)

struct MembershipRowSnapshots {
    @MainActor
    @Test(.enabled(if: snapshotDir != nil))
    func renderTheMembershipRows() throws {
        let dir = URL(fileURLWithPath: try #require(snapshotDir))
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        for width in snapshotWidths {
            for size in sizes {
                for (name, row) in membershipRows() {
                    let image = try #require(
                        rendered(
                            row.padding(16).typesettingLanguage(screenLanguage),
                            width: width - 64 + 32, size: size),
                        "\(name) rendered nothing")
                    let png = try #require(image.pngData(), "\(name) has no PNG")
                    let sizeName = size == .large ? "default" : "ax1"
                    try png.write(
                        to: dir.appendingPathComponent(
                            "membership-\(name)-\(Int(width))-\(sizeName).png"))
                }
                for (name, row) in relayRows() {
                    let image = try #require(
                        rendered(
                            row.padding(16).typesettingLanguage(screenLanguage),
                            width: width - 64 + 32, size: size),
                        "\(name) rendered nothing")
                    let png = try #require(image.pngData(), "\(name) has no PNG")
                    let sizeName = size == .large ? "default" : "ax1"
                    try png.write(
                        to: dir.appendingPathComponent(
                            "relay-\(name)-\(Int(width))-\(sizeName).png"))
                }
            }
        }
    }
}

/// The relay rows as the screen builds them, from addresses the repository
/// already uses: the decoder tests' fsn1 relay, and the beta relay of
/// docs/beta/seat-config.toml and tools/fleet/test-mesh.md, each with its
/// region, as authorized and as a change from one to the other. (The
/// decoder admits a path and bounds no length, so no address is "the
/// widest".)
private let relayCases: [(name: String, title: String, detail: String, color: Color)] = {
    let fsn1 = "https://fsn1.relay.proxenos.systems"
    let beta = "https://usw1-1.relay.beta.proxenos.systems"
    return [
        ("authorized-fsn1", "Relay authorized — fsn1", fsn1 + "  (eu-fsn1)", .green),
        ("authorized-beta", "Relay authorized — usw1-1", beta + "  (us-west)", .green),
        ("changed", "Relay changed — usw1-1", fsn1 + " → " + beta, .orange),
    ]
}()

@MainActor
private func relayRows() -> [(String, AnyView)] {
    relayCases.map { ($0.name, AnyView(RelayRow(title: $0.title, detail: $0.detail, color: $0.color))) }
}

struct RelayRowLayout {
    /// A relay row shows its title and its address whole: the address, with
    /// its region, and a changed relay's old address, arrow and new address.
    /// Until this commit, the address was held to one line and cut in the
    /// middle; read from the renders of that code, the beta relay showed 36
    /// of its 53 characters at 393 pt and the default size, and 14 at 320 pt
    /// and .accessibility1, where the changed row also showed 14 of its 80
    /// (the old address's first 7, the new one's last 7, the arrow gone).
    /// At 320 pt, at .accessibility1 (the largest size the renders use) and
    /// .accessibility5 (the largest Dynamic Type size), each line, as
    /// written, is wider than the row (checked first, so wrapping is
    /// distinguishable there), and the row must be TALLER than its twin with
    /// a one-character value on that line, and taller still with the value
    /// doubled. Any line limit or fixed height that cuts the real value cuts
    /// the doubled one too, leaving the two the same height, and fails here;
    /// so does a cut the view makes to the string.
    @MainActor
    @Test func aRelayRowShowsEveryLineWhole() throws {
        let rowWidth: CGFloat = 320 - 64
        for size in [DynamicTypeSize.accessibility1, .accessibility5] {
            func height(_ title: String, _ detail: String) throws -> CGFloat {
                try #require(
                    rendered(
                        RelayRow(title: title, detail: detail, color: .orange),
                        width: rowWidth, size: size)
                ).size.height
            }
            func wider(_ line: String, _ font: Font) throws -> Bool {
                try #require(
                    rendered(Text(verbatim: line).font(font), width: nil, size: size)
                ).size.width > rowWidth
            }
            for relay in relayCases {
                let full = try height(relay.title, relay.detail)
                let lines: [(String, String, Font, CGFloat, CGFloat)] = [
                    ("the address", relay.detail, .footnote.monospaced(),
                     try height(relay.title, "a"),
                     try height(relay.title, relay.detail + " " + relay.detail)),
                    ("the title", relay.title, .body,
                     try height("a", relay.detail),
                     try height(relay.title + " " + relay.title, relay.detail)),
                ]
                for (what, line, font, twin, doubled) in lines {
                    #expect(
                        try wider(line, font),
                        "\(relay.name), \(size): \(what) does not need to wrap at \(rowWidth) pt")
                    #expect(
                        full > twin,
                        "\(relay.name), \(size): \(what): the row is \(full) pt tall, its twin \(twin) pt: the line is cut, not wrapped")
                    #expect(
                        doubled > full,
                        "\(relay.name), \(size): \(what): the row is \(full) pt tall, with the value doubled \(doubled) pt: the line is cut, not wrapped")
                }
            }
        }
    }
}

/// A name a request supplies reaches these rows: a proposed petname is
/// bounded only by DeviceIdentity.petnameError, which allows `*`, `_`,
/// backticks, brackets and parentheses. The rows must show such a name as
/// written, never as Markdown formatting. Measured by width: shown as
/// written, the markup's characters widen the line by their own width;
/// parsed, they vanish and the line widens by a point or two at most (bold,
/// italic or monospaced "odin"). Each row must widen by at least 80% of the
/// markup's literal width in that row's font.
struct MembershipRowMarkdown {
    @MainActor
    private func width(_ view: some View) throws -> CGFloat {
        try #require(rendered(view, width: nil, size: .large)).size.width
    }

    @MainActor
    @Test(arguments: ["**odin**", "_odin_", "`odin`", "[odin](https://example.invalid)"])
    func aMarkedUpNameRendersLiterally(name: String) throws {
        let endpoint = "0123456789abcdef" + String(repeating: "22", count: 24)
        let key = String(repeating: "c1", count: 32)
        func summary(_ prior: String) -> some View {
            NewMemberSummary(
                reenrollmentOf: prior, enrollsAs: nil, endpointIDHex: endpoint,
                capabilityPubkeyHex: key)
        }
        func row(_ name: String, detail: String = "…") -> some View {
            MemberRow(marker: .removed, name: name, detail: detail, color: .red)
        }
        func literalExtra(_ font: Font) throws -> CGFloat {
            try width(Text(verbatim: name).font(font)) - width(Text(verbatim: "odin").font(font))
        }
        let cases: [(String, Font, CGFloat)] = [
            ("MemberRow's name", .body,
             try width(row(name)) - width(row("odin"))),
            ("MemberRow's detail", .footnote.monospaced(),
             try width(row("x", detail: name)) - width(row("x", detail: "odin"))),
            ("NewMemberSummary's re-enrollment label", .callout,
             try width(summary(name)) - width(summary("odin"))),
        ]
        for (what, font, extra) in cases {
            let literal = try literalExtra(font)
            // The instrument can tell: parsed, the markup adds far less.
            let parsed =
                try width(Text(LocalizedStringKey(name)).font(font))
                - width(Text(verbatim: "odin").font(font))
            #expect(parsed < literal * 0.8, "\(what): parsing \(name) is not distinguishable")
            #expect(
                extra >= literal * 0.8,
                "\(what): \(name) widened the row by \(extra) pt, as written it is \(literal) pt")
        }
    }
}
