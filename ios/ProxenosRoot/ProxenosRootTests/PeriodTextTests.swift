// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The period words on the purchase screen (owed t13/68). Pure strings: the
// StoreKit `Product` the view reads them from cannot be built by hand, so
// these pin the helper the view calls, not the view's layout.

import Testing

@testable import ProxenosRoot

struct PeriodTextTests {
    @Test func oneUnitIsTheBareUnitAfterTheSlash() {
        #expect(PeriodText.per(unit: .month, value: 1) == "month")
        #expect(PeriodText.per(unit: .year, value: 1) == "year")
    }

    @Test func severalUnitsAreCountedAndPlural() {
        #expect(PeriodText.per(unit: .month, value: 6) == "6 months")
        #expect(PeriodText.per(unit: .week, value: 2) == "2 weeks")
    }

    @Test func theCountedFormKeepsTheOneForTheIntroLine() {
        #expect(PeriodText.count(unit: .week, value: 1) == "1 week")
        #expect(PeriodText.count(unit: .week, value: 2) == "2 weeks")
        #expect(PeriodText.count(unit: .day, value: 14) == "14 days")
    }

    @Test func thePriceCarriesItsPeriod() {
        #expect(PeriodText.price("$9.99", unit: .year, value: 1) == "$9.99 / year")
        #expect(PeriodText.price("$9.99", unit: .month, value: 1) == "$9.99 / month")
        #expect(PeriodText.price("$9.99", unit: .month, value: 6) == "$9.99 / 6 months")
    }

    @Test func aProductWithNoPeriodShowsThePriceAlone() {
        #expect(PeriodText.price("$4.99", unit: nil, value: 1) == "$4.99")
    }

    @Test func aFreeTrialIsCalledFree() {
        #expect(
            PeriodText.introLine(mode: .freeTrial, unit: .week, value: 2, eligible: true)
                == .init(words: "2 weeks free, then renews", shown: true))
        #expect(
            PeriodText.introLine(mode: .freeTrial, unit: .week, value: 1, eligible: true)
                == .init(words: "1 week free, then renews", shown: true))
    }

    /// StoreKit has not answered: the words keep their space, unseen.
    @Test func theFreeTrialIsNotShownBeforeStoreKitAnswers() {
        #expect(
            PeriodText.introLine(mode: .freeTrial, unit: .week, value: 2, eligible: nil)
                == .init(words: "2 weeks free, then renews", shown: false))
    }

    /// A buyer who has used the trial is never promised it again.
    @Test func theFreeTrialIsNotShownToABuyerWhoCannotGetIt() {
        #expect(
            PeriodText.introLine(mode: .freeTrial, unit: .week, value: 2, eligible: false)
                == .init(words: "2 weeks free, then renews", shown: false))
    }

    @Test func aPaidOfferGetsNoLineSoItIsNeverCalledFree() {
        #expect(
            PeriodText.introLine(mode: .payAsYouGo, unit: .month, value: 3, eligible: true) == nil)
        #expect(
            PeriodText.introLine(mode: .payUpFront, unit: .week, value: 2, eligible: true) == nil)
    }
}
