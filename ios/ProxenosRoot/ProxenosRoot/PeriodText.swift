// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

/// The words for a subscription period, on primitives so a test needs no
/// StoreKit value (a `Product.SubscriptionPeriod` cannot be built by hand).
/// The purchase screen shows the subscription's length beside its price and
/// the introductory offer's length in its own line (App Review 3.1.2; owed
/// t13/68).
enum PeriodText {
    enum Unit {
        case day, week, month, year
    }

    /// What an introductory offer charges, as StoreKit names it.
    enum OfferMode {
        case freeTrial, payAsYouGo, payUpFront
    }

    /// "1 week", "2 weeks", "6 months": the count and the pluralised unit.
    static func count(unit: Unit, value: Int) -> String {
        "\(value) \(name(unit))\(value == 1 ? "" : "s")"
    }

    /// "year" for one unit, "6 months" for several: the text after "/".
    static func per(unit: Unit, value: Int) -> String {
        value == 1 ? name(unit) : count(unit: unit, value: value)
    }

    /// The price with its period ("$9.99 / year"); the price alone when there
    /// is no period to name (a product that is not a subscription, or a unit
    /// this app has no word for).
    static func price(_ displayPrice: String, unit: Unit?, value: Int) -> String {
        guard let unit else { return displayPrice }
        return "\(displayPrice) / \(per(unit: unit, value: value))"
    }

    /// The introductory line's words, and whether this buyer sees them. The
    /// words are kept when they are not shown, so the screen can hold their
    /// space and nothing on it moves when the answer arrives.
    nonisolated struct IntroLine: Equatable {
        let words: String
        let shown: Bool
    }

    /// The introductory line: "free" is said only for a free-trial OFFER, and
    /// the two paid modes get no line, so the screen never calls a paid offer
    /// free. `eligible` is StoreKit's answer for this buyer, nil while there
    /// is none: the words are shown only on a yes, so a buyer who has used
    /// the offer is never promised it again (owed t13/74).
    static func introLine(
        mode: OfferMode, unit: Unit, value: Int, eligible: Bool?
    ) -> IntroLine? {
        guard mode == .freeTrial else { return nil }
        return IntroLine(
            words: "\(count(unit: unit, value: value)) free, then renews",
            shown: eligible == true)
    }

    private static func name(_ unit: Unit) -> String {
        switch unit {
        case .day: "day"
        case .week: "week"
        case .month: "month"
        case .year: "year"
        }
    }
}
