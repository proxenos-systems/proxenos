// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import DeclaredAgeRange
import LocalAuthentication
import Observation
import SwiftUI

/// The age check before the first root (owed/release-readiness/t13/69). LLM
/// Root is for adults, and where a law requires it the app has to ask Apple for
/// the person's age range. It asks only while this phone holds no root: a phone
/// with one is never asked, because a closed app would keep its owner from
/// removing a stolen machine. Nothing Apple answers is stored.
///
/// Nothing calls it yet: `AgeGate` goes in front of the app in the change that
/// adds the Declared Age Range capability.
///
/// The only file that imports `DeclaredAgeRange`
/// (`ios/tools/assert-bounded-egress.sh`, check 7).
@MainActor
@Observable
final class AgeCheck {
    enum Door {
        /// Nothing is known yet.
        case asking
        /// A check is required, and nothing has confirmed 18 or older.
        case closed
        case open
    }

    private(set) var door = Door.asking

    /// Whether this phone has no root. It throws when that cannot be read, and
    /// the app then opens: the root may be there.
    private let holdsNoRoot: @MainActor () throws -> Bool
    /// Whether Apple says that this person's region requires the check.
    private let isRequired: @Sendable () async throws -> Bool
    /// How long that may take. At the start only a spinner is on the screen
    /// until then.
    private let limit: Duration
    /// Only the newest question for the age counts: "Try again" starts another
    /// one while an older one may still be waiting for Apple.
    private var newest = 0

    init(
        holdsNoRoot: @escaping @MainActor () throws -> Bool = {
            // Not `rootExists`: it reads "no root" from every keychain error.
            try SecureEnclaveSigner.load(context: LAContext()) == nil
        },
        isRequired: @escaping @Sendable () async throws -> Bool = {
            try await AgeRangeService.shared.requiredRegulatoryFeatures
                .contains(.declaredAgeRangeRequired)
        },
        limit: Duration = .seconds(5)
    ) {
        self.holdsNoRoot = holdsNoRoot
        self.isRequired = isRequired
        self.limit = limit
    }

    /// One run of the check. `lowestAge` asks Apple for the age range and gives
    /// its lower bound, or nil when the person did not share one. Once open, the
    /// app stays open: a root may be made while a further run waits for Apple,
    /// and that run would then close the app over it.
    func run(lowestAge: () async throws -> Int?) async {
        guard door != .open else { return }
        guard (try? holdsNoRoot()) == true else {
            door = .open
            return
        }
        // Asked once: after a yes, "Try again" asks only for the age. Else
        // it would open the app as soon as Apple cannot be reached.
        if door == .asking {
            let required = await requiredWithinLimit()
            // A cancelled wait ends without a word from Apple, and another
            // run may have been faster.
            guard !Task.isCancelled, door == .asking else { return }
            guard required else {
                door = .open
                return
            }
            // Before Apple's next question, which comes up over the screen:
            // it may never be answered.
            door = .closed
        }
        newest += 1
        let question = newest
        let age = try? await lowestAge()
        guard question == newest, !Task.isCancelled, let age, age >= 18 else { return }
        door = .open
    }

    /// Apple's word that the check is required. An error, or no answer within
    /// the limit, is a no: most regions have no such law. Not a task group,
    /// which would wait for an answer that never comes.
    private func requiredWithinLimit() async -> Bool {
        let (answers, first) = AsyncStream.makeStream(of: Bool.self)
        Task { [isRequired] in first.yield((try? await isRequired()) ?? false) }
        Task { [limit] in
            try? await Task.sleep(for: limit)
            first.yield(false)
        }
        for await answer in answers { return answer }
        return false
    }
}

/// Shows `content`, and builds it, only once the check says open.
struct AgeGate<Content: View>: View {
    @State var check = AgeCheck()
    @ViewBuilder let content: () -> Content
    @Environment(\.requestAgeRange) private var requestAgeRange

    var body: some View {
        ZStack {
            switch check.door {
            case .asking: ProgressView()
            case .closed: ForAdultsScreen { Task { await run() } }
            case .open: content()
            }
        }
        .task { await run() }
    }

    private func run() async {
        await check.run {
            guard case .sharing(let range) = try await requestAgeRange(ageGates: 18)
            else { return nil }
            return range.lowerBound
        }
    }
}

/// The one screen for everything but a confirmed 18 or older. Its words are
/// approved as they stand (2026-12-28).
struct ForAdultsScreen: View {
    static let title = "LLM Root is for adults"
    static let reason =
        "The law where you are requires an age check, and Apple did not confirm that you "
        + "are 18 or older."
    static let button = "Try again"

    let tryAgain: () -> Void

    var body: some View {
        ContentUnavailableView {
            Text(verbatim: Self.title)
        } description: {
            Text(verbatim: Self.reason)
        } actions: {
            Button(action: tryAgain) { Text(verbatim: Self.button) }
                .buttonStyle(.borderedProminent)
        }
    }
}
