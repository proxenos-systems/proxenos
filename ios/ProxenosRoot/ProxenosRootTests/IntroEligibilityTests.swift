// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Who is told of the free period (owed t13/74): the answers the store keeps.
// PeriodTextTests pins what an answer shows.
//
// NOT tested: that `loadProducts` asks StoreKit, that `handle` clears the
// answers, and that the view obeys them. A `Product` and a `Transaction`
// cannot be built by hand, and Apple's SKTestSession, which supplies both,
// did not work on the iOS 26.5 simulator these tests run on: in one run
// (2026-12-21) it could not save its configuration (SKInternalErrorDomain 3)
// and a purchase threw `notEntitled`, yet the products loaded. Developers
// report that it then asks the real App Store, which no test here may do, so
// none uses it. An owed item carries those pins (t13/74's close names it).

import Testing

@testable import ProxenosRoot

@Suite("subscription-store intro eligibility")
@MainActor
struct IntroEligibilityTests {
    private let id = SubscriptionStore.productIDs[0]

    @Test func eachAnswerIsRecordedAsGiven() async {
        let store = SubscriptionStore()
        #expect(store.introEligible[id] == nil)
        await store.recordIntroEligibility(for: id) { true }
        #expect(store.introEligible[id] == true)
        await store.recordIntroEligibility(for: id) { false }
        #expect(store.introEligible[id] == false)
    }

    /// The transaction arrives after the answer.
    @Test func aClearRemovesAnAnswerAlreadyRecorded() async {
        let store = SubscriptionStore()
        await store.recordIntroEligibility(for: id) { true }
        store.clearIntroEligibility()
        #expect(store.introEligible[id] == nil)
    }

    /// The transaction arrives while StoreKit is still being asked: its "yes"
    /// is from before the purchase and must not bring the words back.
    @Test func anAnswerAskedForBeforeAClearIsNotRecordedAfterIt() async {
        let store = SubscriptionStore()
        await store.recordIntroEligibility(for: id) {
            store.clearIntroEligibility()
            return true
        }
        #expect(store.introEligible[id] == nil)
    }
}
