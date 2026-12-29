// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import DeclaredAgeRange
import LocalAuthentication
import Observation
import SwiftUI
import UIKit

/// The age check before the first root (owed/release-readiness/t13/69). LLM
/// Root is for adults, and where a law requires it the app has to ask Apple for
/// the person's age range. It asks only while this phone holds no root: a phone
/// with one is never asked, because a closed app would keep its owner from
/// removing a stolen machine. Nothing Apple answers is stored.
///
/// `AgeGate` stands in front of the app (`ProxenosRootApp`). Apple answers only
/// an app that has the Declared Age Range capability
/// (`ProxenosRoot.entitlements`); `ios/tools/archive.sh` refuses one without it.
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

    /// What comes back for the question for the age.
    enum Answer: Equatable {
        /// The range starts at this age; at 0 where Apple names no lower bound,
        /// which means under 18.
        case from(Int)
        case declined
        case noNetwork
        /// Any other error, as without an Apple account: it says nothing about
        /// the person.
        case unavailable

        init(_ response: AgeRangeService.Response) {
            if case .sharing(let range) = response {
                self = .from(range.lowerBound ?? 0)
            } else {
                self = .declined
            }
        }

        /// Below iOS 27 Apple has no error of its own for a network fault or for
        /// somebody who declines at the introduction. A build with an SDK older
        /// than iOS 27's (Swift 6.4) does not know those two on iOS 27 either:
        /// the `#error` leaves only Debug to one, and `archive.sh` refuses it.
        init(error: any Error) {
            #if compiler(>=6.4)
                if #available(iOS 27.0, *), let error = error as? AgeRangeService.Error {
                    switch error {
                    case .network:
                        self = .noNetwork
                        return
                    case .declinedOnboarding:
                        self = .declined
                        return
                    default: break
                    }
                }
            #elseif !DEBUG
                #error("A Beta or Release build needs Xcode 27: an older one opens the app on a network fault")
            #endif
            self = .unavailable
        }
    }

    private(set) var door = Door.asking

    /// Whether this phone has no root. It throws when that cannot be read, and
    /// the app then opens: the root may be there.
    private let holdsNoRoot: @MainActor () throws -> Bool
    /// Whether Apple says that this person's region requires the check.
    private let isRequired: @Sendable () async throws -> Bool
    /// How long that may take while the app is in front of the person. At the
    /// start only a spinner is on the screen until then.
    private let limit: Duration
    private let isInFront: @MainActor () -> Bool
    /// The questions for the age, counted, and the newest one that was answered
    /// with an age under 18.
    private var asked = 0
    private var refused = 0
    /// How many of them still wait for Apple.
    private var waiting = 0
    /// Whether one was answered with an age under 18 or declined.
    private var saidNo = false

    init(
        holdsNoRoot: @escaping @MainActor () throws -> Bool = {
            // Not `rootExists`: it reads "no root" from every keychain error.
            try SecureEnclaveSigner.load(context: LAContext()) == nil
        },
        isRequired: @escaping @Sendable () async throws -> Bool = {
            try await AgeRangeService.shared.requiredRegulatoryFeatures
                .contains(.declaredAgeRangeRequired)
        },
        limit: Duration = .seconds(5),
        isInFront: @escaping @MainActor () -> Bool = {
            UIApplication.shared.applicationState == .active
        }
    ) {
        self.holdsNoRoot = holdsNoRoot
        self.isRequired = isRequired
        self.limit = limit
        self.isInFront = isInFront
    }

    /// One run of the check. `askAge` asks Apple for the age range. Once open,
    /// the app stays open: a root may be made while a further run waits for
    /// Apple, and that run would then close the app over it.
    func run(askAge: () async -> Answer) async {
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
        // "Try again" may ask while an older question still waits for Apple. The
        // older one's answer counts as well, unless a newer one's was an age
        // under 18.
        asked += 1
        waiting += 1
        let question = asked
        let startedAlone = waiting == 1
        let answer = await askAge()
        waiting -= 1
        guard !Task.isCancelled else { return }
        switch answer {
        case .from(..<18):
            refused = max(refused, question)
            saidNo = true
        case .declined: saidNo = true
        case .noNetwork: break
        case .from: if question > refused { door = .open }
        // An error says nothing about the person; an earlier no did. And it may
        // come only because two questions were open at once, to either of them:
        // it counts if this one was alone from its start to its end.
        case .unavailable:
            if startedAlone, question == asked, !saidNo { door = .open }
        }
    }

    /// Apple's word that the check is required. An error, or no answer within
    /// the limit, is a no: most regions have no such law. Not a task group,
    /// which would wait for an answer that never comes.
    ///
    /// The limit runs in short slices, and only those that end with the app in
    /// front count. One long sleep would go on while iOS has the app suspended,
    /// and the app would open for somebody who left it and came back.
    private func requiredWithinLimit() async -> Bool {
        let (answers, first) = AsyncStream.makeStream(of: Bool.self)
        Task { [isRequired] in first.yield((try? await isRequired()) ?? false) }
        let timer = Task { [limit, isInFront] in
            let slice = limit / 50
            var left = limit
            while left > .zero {
                try await Task.sleep(for: slice)
                if isInFront() { left -= slice }
            }
            first.yield(false)
        }
        defer { timer.cancel() }
        for await answer in answers { return answer }
        return false
    }
}

/// Shows `content`, and builds it, only once the check says open.
struct AgeGate<Content: View>: View {
    let check: AgeCheck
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
            do { return .init(try await requestAgeRange(ageGates: 18)) } catch {
                return .init(error: error)
            }
        }
    }
}

/// The one screen of a closed door. Its words are approved as they stand
/// (2026-12-28).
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
