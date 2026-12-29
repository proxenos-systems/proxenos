// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The age check before the first root. The tests hand in what Apple would
// answer and never ask it. The app that hosts them does, as at every start: a
// simulator without an Apple account says that a check is required, and answers
// the question for the age with an error.

import SwiftUI
import Testing

@testable import ProxenosRoot

private struct Fault: Error {}

/// An answer that comes when the test sends it.
private final class Later<Value: Sendable>: Sendable {
    private let stream = AsyncStream.makeStream(of: Value.self)
    func send(_ value: Value) { stream.continuation.yield(value) }
    func answer() async throws -> Value {
        for await value in stream.stream { return value }
        throw Fault()
    }
}

@MainActor
struct AgeCheckTests {
    enum Root { case none, stored, unreadable }
    enum Required { case yes, no, fault }
    enum Age: Equatable { case from(Int), notShared, fault }

    struct Case: CustomTestStringConvertible {
        let root: Root
        let required: Required
        let age: Age
        let door: AgeCheck.Door
        /// Whether Apple is asked if the check is required, and for the age.
        let asked: (required: Bool, age: Bool)
        var testDescription: String { "\(root), \(required), \(age)" }
    }

    nonisolated static let cases: [Case] = [
        // A phone with a root, or perhaps with one, is never asked.
        Case(root: .stored, required: .yes, age: .from(13), door: .open, asked: (false, false)),
        Case(
            root: .unreadable, required: .yes, age: .from(13), door: .open,
            asked: (false, false)),
        // Not required, or Apple cannot say.
        Case(root: .none, required: .no, age: .from(13), door: .open, asked: (true, false)),
        Case(root: .none, required: .fault, age: .from(13), door: .open, asked: (true, false)),
        // Required: 18 or older opens, whatever the range starts at.
        Case(root: .none, required: .yes, age: .from(18), door: .open, asked: (true, true)),
        Case(root: .none, required: .yes, age: .from(21), door: .open, asked: (true, true)),
        // Required and anything else: the law's own ranges, a range without a
        // lower bound or a refusal to share, an error.
        Case(root: .none, required: .yes, age: .from(17), door: .closed, asked: (true, true)),
        Case(root: .none, required: .yes, age: .from(13), door: .closed, asked: (true, true)),
        Case(root: .none, required: .yes, age: .notShared, door: .closed, asked: (true, true)),
        Case(root: .none, required: .yes, age: .fault, door: .closed, asked: (true, true)),
    ]

    @Test(arguments: cases)
    func theRule(_ row: Case) async {
        let asks = Asks()
        let check = AgeCheck(
            holdsNoRoot: {
                switch row.root {
                case .none: true
                case .stored: false
                case .unreadable: throw Fault()
                }
            },
            isRequired: {
                await asks.count()
                switch row.required {
                case .yes: return true
                case .no: return false
                case .fault: throw Fault()
                }
            },
            limit: .seconds(60))
        var askedAge = 0
        await check.run {
            askedAge += 1
            #expect(check.door == .closed, "the screen is not there before Apple's question")
            switch row.age {
            case .from(let age): return age
            case .notShared: return nil
            case .fault: throw Fault()
            }
        }
        #expect(check.door == row.door)
        #expect(asks.total == (row.asked.required ? 1 : 0))
        #expect(askedAge == (row.asked.age ? 1 : 0))
    }

    /// The app opens after the limit, and an answer after it changes nothing.
    @Test func noWordFromAppleOpensAfterTheLimit() async throws {
        let required = Later<Bool>()
        let check = AgeCheck(
            holdsNoRoot: { true }, isRequired: { try await required.answer() },
            limit: .milliseconds(50), isInFront: { true })
        await check.run { nil }
        #expect(check.door == .open)
        required.send(true)
        try await Task.sleep(for: .milliseconds(100))
        #expect(check.door == .open)
    }

    /// The limit does not run while the app is not in front of the person: it
    /// opens only after they are back.
    @Test func theLimitRunsOnlyInFront() async throws {
        let never = Later<Bool>()
        let inFront = Flag()
        let looks = Asks()
        let check = AgeCheck(
            holdsNoRoot: { true }, isRequired: { try await never.answer() },
            limit: .milliseconds(50),
            isInFront: {
                looks.count()
                return inFront.isUp
            })
        let run = Task { await check.run { nil } }
        // Twice the slices that the limit has, or until the app opens too early.
        while looks.total < 100, check.door == .asking {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(check.door == .asking)
        inFront.isUp = true
        await run.value
        #expect(check.door == .open)
    }

    /// "Try again" while Apple's first question is still open: whichever of the
    /// two brings 18 or older opens the app, also when the other brings nothing.
    @Test(arguments: [0, 1])
    func eachOpenQuestionsAnswerCounts(_ adult: Int) async {
        let check = AgeCheck(
            holdsNoRoot: { true }, isRequired: { true }, limit: .seconds(60))
        let ages = [Later<Int?>(), Later<Int?>()]
        var asked = 0
        var ended = 0
        func start(_ later: Later<Int?>) async -> Task<Void, Never> {
            let before = asked
            let run = Task {
                await check.run {
                    asked += 1
                    return try await later.answer()
                }
                ended += 1
            }
            while asked == before, ended == 0 { await Task.yield() }
            return run
        }
        let runs = [await start(ages[0]), await start(ages[1])]
        #expect(check.door == .closed)
        ages[adult].send(18)
        await runs[adult].value
        #expect(check.door == .open)
        ages[1 - adult].send(nil)
        await runs[1 - adult].value
        #expect(check.door == .open)
    }

    /// The same for the question whether a check is required: an older one's
    /// late yes does not close the app that a newer one's no opened.
    @Test func aLateYesToAnOlderQuestionClosesNothing() async {
        let asks = Asks()
        let required = [Later<Bool>(), Later<Bool>()]
        let check = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                let number = await asks.count()
                return try await required[number - 1].answer()
            },
            limit: .seconds(60))
        let first = Task { await check.run { nil } }
        while asks.total < 1 { await Task.yield() }
        let second = Task { await check.run { nil } }
        while asks.total < 2 { await Task.yield() }
        required[1].send(false)
        await second.value
        #expect(check.door == .open)
        required[0].send(true)
        await first.value
        #expect(check.door == .open)
    }

    /// And the other way round: a late no does not open the app that another
    /// run's yes closed.
    @Test func aLateNoOpensNothing() async {
        let asks = Asks()
        let required = [Later<Bool>(), Later<Bool>()]
        let check = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                let number = await asks.count()
                return try await required[number - 1].answer()
            },
            limit: .seconds(60))
        let first = Task { await check.run { nil } }
        while asks.total < 1 { await Task.yield() }
        let second = Task { await check.run { nil } }
        while asks.total < 2 { await Task.yield() }
        required[1].send(true)
        await second.value
        #expect(check.door == .closed)
        required[0].send(false)
        await first.value
        #expect(check.door == .closed)
    }

    /// "Try again" looks for a root first: one made meanwhile, or perhaps made,
    /// opens the app, and Apple is not asked.
    @Test(arguments: [Root.stored, .unreadable])
    func aRootMadeMeanwhileOpensTheClosedApp(_ later: Root) async {
        let reads = Asks()
        let check = AgeCheck(
            holdsNoRoot: {
                guard reads.count() > 1 else { return true }
                if later == .unreadable { throw Fault() }
                return false
            },
            isRequired: { true }, limit: .seconds(60))
        await check.run { nil }
        #expect(check.door == .closed)
        var askedAge = false
        await check.run {
            askedAge = true
            return nil
        }
        #expect(check.door == .open)
        #expect(!askedAge)
    }

    /// Once Apple has said that a check is required, "Try again" asks only for
    /// the age: without a network the app would open otherwise.
    @Test func tryAgainWithoutANetworkOpensNothing() async {
        let asks = Asks()
        let check = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                guard await asks.count() == 1 else { throw Fault() }
                return true
            },
            limit: .seconds(60))
        await check.run { nil }
        #expect(check.door == .closed)
        await check.run { throw Fault() }
        #expect(check.door == .closed)
        #expect(asks.total == 1)
        await check.run { 18 }
        #expect(check.door == .open)
    }

    /// Two runs wait to hear whether a check is required, and the newer one is
    /// cancelled: the older one's answer still moves the door.
    @Test func aCancelledNewerRunLeavesTheOlderOneItsAnswer() async {
        let asks = Asks()
        let required = [Later<Bool>(), Later<Bool>()]
        let check = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                let number = await asks.count()
                return try await required[number - 1].answer()
            },
            limit: .seconds(60))
        let older = Task { await check.run { 18 } }
        while asks.total < 1 { await Task.yield() }
        let newer = Task { await check.run { nil } }
        while asks.total < 2 { await Task.yield() }
        newer.cancel()
        await newer.value
        #expect(check.door == .asking)
        required[0].send(true)
        await older.value
        #expect(check.door == .open)
    }

    /// A run that starts when the app is open asks nothing and closes nothing.
    @Test func anOpenAppStaysOpen() async {
        let asks = Asks()
        let check = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                await asks.count()
                return true
            },
            limit: .seconds(60))
        await check.run { 18 }
        #expect(check.door == .open)
        var askedAge = false
        await check.run {
            askedAge = true
            return nil
        }
        #expect(check.door == .open)
        #expect(asks.total == 1)
        #expect(!askedAge)
    }

    /// SwiftUI cancels a gate's own run when its window goes away. While it waits
    /// to hear whether a check is required, it leaves the door as it is: the wait
    /// ends without a word from Apple. An age that it brings counts.
    @Test func aCancelledRunOpensOnlyWithAnAge() async {
        let asks = Asks()
        let never = Later<Bool>()
        let waiting = AgeCheck(
            holdsNoRoot: { true },
            isRequired: {
                await asks.count()
                return try await never.answer()
            },
            limit: .seconds(60))
        let run = Task { await waiting.run { 18 } }
        while asks.total < 1 { await Task.yield() }
        run.cancel()
        await run.value
        #expect(waiting.door == .asking)

        let asked = AgeCheck(holdsNoRoot: { true }, isRequired: { true }, limit: .seconds(60))
        await Task {
            await asked.run {
                withUnsafeCurrentTask { $0?.cancel() }
                return 18
            }
        }.value
        #expect(asked.door == .open)
    }

    /// The app's own window holds the gate, with all of the app inside it.
    @Test func theAppStandsBehindTheGate() {
        let window = String(reflecting: type(of: ProxenosRootApp().body))
        #expect(window.contains("AgeGate<ProxenosRoot.ContentView>"), "\(window)")
    }

    /// Two windows, both closed: a root made meanwhile and "Try again" in one of
    /// them open the other too.
    @Test func aRootInOneWindowOpensTheOthers() async {
        let stored = Flag()
        let check = AgeCheck(
            holdsNoRoot: { !stored.isUp }, isRequired: { true }, limit: .seconds(60))
        let windows = [
            AgeGate(check: check) { Text(verbatim: "the app") },
            AgeGate(check: check) { Text(verbatim: "the app") },
        ]
        await check.run { nil }
        for window in windows {
            #expect(drawnLengths(of: window).contains(ForAdultsScreen.title.count))
        }
        stored.isUp = true
        await check.run { nil }
        for window in windows {
            #expect(Set(drawnLengths(of: window)) == ["the app".count])
        }
    }

    /// The app hands its windows one and the same check, however often SwiftUI
    /// builds them.
    @Test func theAppHasOneCheckForAllWindows() throws {
        let app = ProxenosRootApp()
        let first = try #require(app.window as? AgeGate<ContentView>)
        let second = try #require(app.window as? AgeGate<ContentView>)
        #expect(first.check === second.check)
    }

    /// The approved words, and nothing of the app is built behind them.
    @Test func theScreenStandsInFrontOfTheApp() async {
        #expect(ForAdultsScreen.title == "LLM Root is for adults")
        #expect(
            ForAdultsScreen.reason
                == "The law where you are requires an age check, and Apple did not confirm that you are 18 or older."
        )
        #expect(ForAdultsScreen.button == "Try again")

        let check = AgeCheck(holdsNoRoot: { true }, isRequired: { true })
        var built = 0
        let gate = AgeGate(check: check) {
            built += 1
            return Text(verbatim: "the app")
        }
        await check.run { nil }
        let screen = Set(drawnLengths(of: gate))
        #expect(
            screen
                == [
                    ForAdultsScreen.title.count, ForAdultsScreen.reason.count,
                    ForAdultsScreen.button.count,
                ])
        #expect(built == 0)

        await check.run { 18 }
        #expect(Set(drawnLengths(of: gate)) == ["the app".count])
        #expect(built > 0)
    }
}

@MainActor
private final class Flag {
    var isUp = false
}

@MainActor
private final class Asks {
    private(set) var total = 0
    /// Counts one more and gives its number, from 1.
    @discardableResult
    func count() -> Int {
        total += 1
        return total
    }
}
