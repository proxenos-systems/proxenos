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

    /// The introductory line: "free" is said only for a free-trial OFFER, and
    /// the two paid modes get no line, so the screen never calls a paid offer
    /// free. It does not know whether this buyer is still eligible for the
    /// offer; the caller does not ask StoreKit either.
    static func introLine(mode: OfferMode, unit: Unit, value: Int) -> String? {
        guard mode == .freeTrial else { return nil }
        return "\(count(unit: unit, value: value)) free, then renews"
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
