// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The production app does not offer the relay subscription
// (`RelaySales.offered`): its page shows the ways to connect without a
// purchase, and nothing of the subscription.

import Foundation
import SwiftUI
import Testing

@testable import ProxenosRoot

/// Every text a page without the subscription draws.
private let connectingWithoutAPurchase = [
    "Chosen in a ceremony; you can authorize more than one. "
        + "Each seat can narrow the list in the desktop app.",
    "Personal Relay", "Free · authorize it in a ceremony",
    "LAN-only", "Free · machines on the same network; no relays",
]

/// `rows` draw exactly `texts`, each once per drawing pass, told apart by
/// their lengths.
@MainActor
private func expectDrawn(
    _ rows: some View, _ texts: [String], sourceLocation: SourceLocation = #_sourceLocation
) {
    let drawn = drawnLengths(of: rows)
    let passes = (drawn.count + texts.count - 1) / texts.count
    #expect(passes > 0, "nothing was drawn", sourceLocation: sourceLocation)
    let owed = Array(repeating: texts.map(\.count), count: passes).flatMap { $0 }.sorted()
    #expect(drawn == owed, "in \(passes) passes", sourceLocation: sourceLocation)
}

@MainActor
struct RelaySalesTests {
    /// The tests build the production ring, so this is the shipped value.
    /// Starting the sale changes this line with the setting.
    @Test func productionDoesNotOfferTheSubscription() {
        #expect(!RelaySales.offered)
    }

    /// Apple's privacy file inside this app: only the sale collects data, and
    /// both apps read the date of a file of their own (owed t14/08). No check
    /// reads what the beta app's file says: whoever changes it reads it whole.
    @Test func thePrivacyFileNamesCollectedDataOnlyWithTheSale() throws {
        let url = try #require(
            Bundle.main.url(forResource: "PrivacyInfo", withExtension: "xcprivacy"))
        let file = try #require(
            PropertyListSerialization.propertyList(from: Data(contentsOf: url), format: nil)
                as? [String: Any])
        let types =
            RelaySales.offered
            ? [
                "NSPrivacyCollectedDataTypePurchaseHistory",
                "NSPrivacyCollectedDataTypeUserID",
            ] : []
        let wanted: [[String: Any]] = types.map {
            [
                "NSPrivacyCollectedDataType": $0,
                "NSPrivacyCollectedDataTypeLinked": true,
                "NSPrivacyCollectedDataTypeTracking": false,
                "NSPrivacyCollectedDataTypePurposes": [
                    "NSPrivacyCollectedDataTypePurposeAppFunctionality"
                ],
            ]
        }
        let collected = try #require(file["NSPrivacyCollectedDataTypes"] as? [[String: Any]])
        #expect(collected as NSArray == wanted as NSArray)
        let reasons = try #require(file["NSPrivacyAccessedAPITypes"] as? [[String: Any]])
        #expect(
            reasons.map { $0["NSPrivacyAccessedAPIType"] as? String }
                == ["NSPrivacyAccessedAPICategoryFileTimestamp"])
        #expect(
            reasons.map { $0["NSPrivacyAccessedAPITypeReasons"] as? [String] } == [["C617.1"]])
        #expect(file["NSPrivacyTracking"] as? Bool == false)
        #expect(file["NSPrivacyTrackingDomains"] as? [String] == [])
    }

    @Test func withoutTheSaleOnlyTheOtherWaysAreDrawn() {
        expectDrawn(
            RelayOptionsRows(offered: false),
            connectingWithoutAPurchase + ["Both are fully supported; neither is degraded."])
    }

    /// Everything the beta app's page says, with no root and no product yet.
    @Test func withTheSaleEveryPartIsDrawn() {
        expectDrawn(
            SubscriptionRows(rootExists: false, store: SubscriptionStore()),
            connectingWithoutAPurchase + [
                "Relay options",
                "Relay Subscription",
                "For the mesh this phone roots, not this phone or an account",
                "All three are fully supported; none is degraded. A "
                    + "subscription buys relay transit run by us, nothing else.",
                "Create the Secure Enclave root first. The purchase "
                    + "is bound to a mesh root, so there is nothing to bind it to yet.",
                "Subscription", "No subscription bound to this mesh.", "Restore purchases",
                "Apple is never told which mesh this is, and we never learn "
                    + "your name, email or Apple Account — your subscription is "
                    + "tied only to this mesh's root public key. The two are "
                    + "matched only here, on this phone, by a signature from the "
                    + "mesh root — which is why Face ID is asked for once the purchase completes.",
                "By subscribing you agree to Proxenos Systems PBC's Terms of Service "
                    + "and Privacy Policy.",
                "Your subscription renews automatically unless you cancel at least 24 hours "
                    + "before the current period ends. Manage or cancel it in the subscription "
                    + "settings of your Apple Account.",
                "Terms of Service", "Privacy Policy",
            ])
    }

    /// Without a store the page cannot look a product up, watch transactions
    /// or reach the entitlement service.
    @Test func withoutTheSaleNoStoreIsMade() {
        for offered in [false, true] {
            var made = 0
            _ = SubscriptionView(
                rootExists: true, offered: offered,
                makeStore: {
                    made += 1
                    return SubscriptionStore()
                }
            ).body
            #expect(made == (offered ? 1 : 0), "offered: \(offered)")
        }
    }

    /// The main screen's words for the page, which are also its title. A link
    /// that is not told otherwise follows the setting; that the main screen
    /// tells it nothing is read, not tested.
    @Test func theMainScreenNamesThePageByTheSetting() {
        expectDrawn(RelayPageLink(rootExists: true), ["Relay options"])
        expectDrawn(RelayPageLink(rootExists: true, offered: false), ["Relay options"])
        expectDrawn(RelayPageLink(rootExists: true, offered: true), ["Relay subscription"])
        #expect(RelaySales.pageTitle(offered: false) == "Relay options")
        #expect(RelaySales.pageTitle(offered: true) == "Relay subscription")
    }

    /// The whole page as a person opens it in production: its title, and
    /// exactly the texts of the two ways and the policy links. A window draws
    /// a text any number of times, so each counts once, by its length and its
    /// width; the window is wide enough that none wraps.
    @Test func theProductionPageIsTheShortOne() async throws {
        let scene = try #require(
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        window.frame = CGRect(x: 0, y: 0, width: 1200, height: 2000)
        let record = DrawnLengths()
        window.rootViewController = UIHostingController(
            rootView: NavigationStack { SubscriptionView(rootExists: false) }
                .textRenderer(LengthRecording(record: record)))
        window.isHidden = false
        var last = -1
        for _ in 0..<100 where record.texts.isEmpty || record.texts.count != last {
            last = record.texts.count
            try await Task.sleep(for: .milliseconds(40))
        }
        #expect(record.texts.count == last, "still drawing after 4 s")
        let expected = connectingWithoutAPurchase + [
            "Both are fully supported; neither is degraded.",
            "Terms of Service", "Privacy Policy",
        ]
        #expect(Set(record.texts).map(\.length).sorted() == expected.map(\.count).sorted())
        #expect(navigationBar(in: window)?.topItem?.title == "Relay options")
    }
}

@MainActor
private func navigationBar(in view: UIView) -> UINavigationBar? {
    if let found = view as? UINavigationBar { return found }
    return view.subviews.lazy.compactMap { navigationBar(in: $0) }.first
}
