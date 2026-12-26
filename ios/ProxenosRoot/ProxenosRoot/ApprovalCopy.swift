// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation
import SwiftUI

/// The baseline block's one-line summary (release-readiness T3, the
/// operator's words of 2026-10-12, `wording-rr-t3.md` W3). The long
/// explanation each state used to print inline now lives in a Details
/// sheet; what stays on screen is the state, what this ceremony will sign,
/// and what the engine will refuse. The fields and toggles beside it are
/// the engine's refusal inputs and are not part of this copy.
enum BaselineHealth: Equatable {
    case intact(lastSignedEpoch: UInt64, memberCount: Int)
    case recovered(lastSignedEpoch: UInt64)
    case lost
    case unreadable

    /// The refusal the engine enforces on every path without a stored
    /// baseline (`CeremonyEngine.preflight`: a non-empty `existing`
    /// refuses), stated once here rather than once per state.
    static let allNewOnly = "Only an all-new request (an identity reset) can sign."

    var title: String {
        switch self {
        case .intact: return "Baseline intact"
        case .recovered: return "Baseline recovered"
        case .lost: return "Baseline lost"
        case .unreadable: return "Baseline unreadable"
        }
    }

    var line: String {
        switch self {
        case .intact(let epoch, let members):
            return "Epoch \(epoch), \(members) members — will sign epoch \(epoch + 1)."
        case .recovered(let epoch):
            return "Epoch \(epoch) was recovered from its anchor; the member list was not. "
                + Self.allNewOnly
        case .lost:
            return "This phone has no record of what it last signed. " + Self.allNewOnly
        case .unreadable:
            return "This phone can't read what it last signed. " + Self.allNewOnly
        }
    }

    var glyph: ApprovalGlyph {
        switch self {
        case .intact: return .recordsIntact
        case .recovered: return .recordsRecovered
        case .lost, .unreadable: return .recordsLost
        }
    }

    var tint: Color {
        switch self {
        case .intact: return .green
        case .recovered: return .orange
        case .lost, .unreadable: return .red
        }
    }
}

/// The root section's line when a root is stored and its key cannot be read.
enum RootCopy {
    static let unreadableKey =
        "The root's public key could not be read. Close the app and open it again."
}

/// The restore-reconciliation badge (W2): above the baseline block and
/// orthogonal to it — an intact-looking baseline is exactly what a
/// same-device restore leaves behind.
enum RestoreBadge {
    static let title = "Restored from a backup?"
    static let line =
        "Enter the fleet's installed epoch and grant-set sequence, read from a seat "
        + "you trust. The app never guesses."
    static let glyph = ApprovalGlyph.restoreCheck
    /// The Details sheet: the banner's earlier full text, with "seq"
    /// spelled out as the desktop Grants pane labels it.
    static let details =
        "This phone's ceremony records exist, but their restore witness is missing — "
        + "the phone was likely RESTORED from a backup (or its passcode was removed). "
        + "Restored records can be stale, and a stale baseline also means stale "
        + "tombstones and a stale grant record. Read the fleet's currently-installed "
        + "epoch from the Fleet pane of a seat you trust — and its installed grant-set "
        + "sequence from the Grants pane (0 if no set is installed) — and enter both "
        + "below — the app never guesses."
}

/// The member-certificate validity line (W7, closes future/0131's
/// membership-line item): every ceremony re-mints EVERY member's cert with
/// `not_after = sign time + validitySeconds`, so the line shows on every
/// ceremony. Rendered from the signer's own constant, never the request;
/// the date is computed at render, minutes before the sign-time value.
func memberCertValidityLine(validitySeconds: UInt64, now: Date) -> String {
    let until = now.addingTimeInterval(TimeInterval(validitySeconds))
    return "Member certificates: valid \(GrantCard.durationText(validitySeconds)), "
        + "until \(utcDateFormatter.string(from: until)) (UTC)."
}

/// Built once, not per render (the line re-renders every minute).
private let utcDateFormatter: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = TimeZone(identifier: "UTC")
    formatter.dateFormat = "yyyy-MM-dd"
    return formatter
}()

/// What the error sheet shows (W6): a code derived from the error's type
/// and case — no error enum carries an explicit code — and the designed
/// message. A message with no typed error behind it has no code.
struct PresentedError: Equatable, Identifiable {
    /// Each failure is its own presentation, even when the message repeats,
    /// and a dismissal names the one it showed.
    let id = UUID()
    let code: String?
    let message: String

    init(_ error: Error) {
        code = errorCode(error)
        message = presentableDescription(error)
    }

    init(message: String) {
        code = nil
        self.message = message
    }
}

/// `CeremonyError.restoreUnreconciled`, `EntitlementClient.Failure.refused`:
/// the type name without this app's module prefix (bare case names collide
/// across the two nested `Failure` enums), then the enum case without its
/// payload. A foreign enum keeps its fully qualified type name. Anything
/// else — an NSError, or a struct bridged to one (LAError, CocoaError, a
/// Keychain OSStatus) — is its domain and number, which is what tells those
/// failures apart.
func errorCode(_ error: Error) -> String {
    let reflected = String(reflecting: type(of: error))
    let module = String(reflecting: PresentedError.self)
        .split(separator: ".").first.map { "\($0)." } ?? ""
    let typeName =
        reflected.hasPrefix(module) ? String(reflected.dropFirst(module.count)) : reflected
    let mirror = Mirror(reflecting: error)
    guard mirror.displayStyle == .enum else {
        let bridged = error as NSError
        return "\(bridged.domain) \(bridged.code)"
    }
    let caseName =
        mirror.children.first?.label
        ?? String(String(describing: error).prefix(while: { $0 != "(" }))
    return "\(typeName).\(caseName)"
}

/// A baseline or restore state: glyph, title and one line, with one
/// reserved height for every state (no layout shift). The title and the
/// line each sit over hidden copies of every state's title and line (the
/// line at a five-digit epoch), so each takes the height of the tallest at
/// this width and text size, and grows past it rather than truncating; the
/// Details slot is held even where there is nothing to show.
struct StatusRow: View {
    let glyph: ApprovalGlyph
    let tint: Color
    let title: String
    let line: String
    let showDetails: (() -> Void)?
    /// One icon column for every state: the glyphs differ in width, and a
    /// wider one would narrow the text and wrap it differently.
    @ScaledMetric(relativeTo: .callout) private var iconWidth: CGFloat = 26

    init(
        glyph: ApprovalGlyph, tint: Color, title: String, line: String,
        showDetails: (() -> Void)?
    ) {
        self.glyph = glyph
        self.tint = tint
        self.title = title
        self.line = line
        self.showDetails = showDetails
    }

    init(_ health: BaselineHealth, showDetails: (() -> Void)?) {
        self.init(
            glyph: health.glyph, tint: health.tint, title: health.title, line: health.line,
            showDetails: showDetails)
    }

    private static let states: [BaselineHealth] = [
        .intact(lastSignedEpoch: 99_999, memberCount: 999),
        .recovered(lastSignedEpoch: 99_999), .lost, .unreadable,
    ]
    private static let titles = states.map(\.title) + [RestoreBadge.title]
    private static let lines = states.map(\.line) + [RestoreBadge.line]

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 4) {
                VStack(alignment: .leading, spacing: 2) {
                    ZStack(alignment: .topLeading) {
                        ForEach(Self.titles, id: \.self) { Text($0).hidden() }
                        Text(title)
                    }
                    .font(.callout.bold())
                    ZStack(alignment: .topLeading) {
                        ForEach(Self.lines, id: \.self) { Text($0).hidden() }
                        Text(line)
                    }
                    .font(.footnote)
                }
                .accessibilityElement(children: .combine)
                Button("Details") { showDetails?() }
                    .font(.footnote)
                    .buttonStyle(.borderless)
                    .opacity(showDetails == nil ? 0 : 1)
                    .disabled(showDetails == nil)
                    .accessibilityHidden(showDetails == nil)
            }
        } icon: {
            glyph.image
                .foregroundStyle(tint)
                .frame(width: iconWidth)
                .accessibilityHidden(true)
        }
    }
}

/// A grant section header: the icon matches its cards' marker colour and is
/// decorative — the header's words carry the section for VoiceOver. REVOKED
/// stays first and red (the revocation triple-loudness's first leg).
struct GrantSectionHeader: View {
    let text: String
    let glyph: ApprovalGlyph
    let tint: Color

    var body: some View {
        Label {
            Text(text).font(.callout.bold())
        } icon: {
            glyph.image
                .foregroundStyle(tint)
                .accessibilityHidden(true)
        }
    }
}

/// The one error style for both screens: an out-of-flow sheet (no layout
/// shift) with an icon and the code a system alert has no slot for.
struct ErrorSheet: View {
    let error: PresentedError
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 10) {
                Image(systemName: "exclamationmark.octagon.fill")
                    .font(.title2)
                    .foregroundStyle(.red)
                    .accessibilityLabel("Error")
                if let code = error.code {
                    Text(code)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
            // Scrolls only when the message outgrows the sheet (large text
            // sizes); otherwise it is plain text.
            ViewThatFits(in: .vertical) {
                message
                ScrollView { message }
            }
            Button(action: dismiss) {
                Text("OK").frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
        }
        .padding(20)
        .presentationDetents([.medium, .large])
    }

    private var message: some View {
        Text(error.message)
            .font(.callout)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
