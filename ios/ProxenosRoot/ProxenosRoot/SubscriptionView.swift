// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import StoreKit
import SwiftUI

/// The subscription pane (byzantion/10.4) — the app's second screen, and the
/// only one that touches the network. It also hands the two pinned policy
/// URLs to the system browser, the app's only URL hand-offs
/// (invariants.md's bounded-egress bullet; assert-bounded-egress.sh check 6).
///
/// The copy is deliberately honest about what is being sold and about the two
/// ways to not buy it. A mesh that runs its own relay, or that stays on the
/// LAN, is fully functional without a subscription; hiding that would make the
/// paid tier look like a licence for the software, which it is not. The three
/// paths are drawn side by side for that reason (T3, W5, the operator's words
/// of 2026-10-12); a free Proxenos relay row joins them only when that tier
/// exists.
struct SubscriptionView: View {
    let rootExists: Bool
    @State private var store = SubscriptionStore()
    /// The failure the error sheet is showing: a swipe-dismissal clears
    /// only that one, never a newer failure that arrived during it.
    @State private var shownErrorID: UInt64?

    var body: some View {
        Form {
            Section {
                Text(
                    """
                    Chosen in a ceremony; you can authorize more than one. \
                    Each seat can narrow the list in the desktop app.
                    """
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
                RelayPathRow(
                    title: "Relay Subscription",
                    detail: "For the mesh this phone roots, not this phone or an account",
                    hub: "antenna.radiowaves.left.and.right", tint: .blue)
                RelayPathRow(
                    title: "Personal Relay", detail: "Free · authorize it in a ceremony",
                    hub: "server.rack", tint: .primary)
                RelayPathRow(
                    title: "LAN-only", detail: "Free · machines on the same network; no relays",
                    hub: nil, tint: .primary)
                Text(
                    """
                    All three are fully supported; none is degraded. A \
                    subscription buys relay transit run by us, nothing else.
                    """
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            } header: {
                Text("Relay options")
            }

            if !rootExists {
                Section {
                    Label {
                        Text(
                            """
                            Create the Secure Enclave root first. The purchase \
                            is bound to a mesh root, so there is nothing to \
                            bind it to yet.
                            """
                        )
                    } icon: {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                    }
                    .font(.callout)
                }
            }

            Section("Subscription") {
                // A reserved slot rather than conditional insertion: status and
                // failure text replace each other in place, so nothing already
                // on screen shifts when one appears.
                statusRow

                if let failure = store.loadFailure {
                    Text(failure)
                        .font(.footnote)
                        .foregroundStyle(.red)
                }

                ForEach(store.products, id: \.id) { product in
                    productRow(product)
                }

                Button("Restore purchases") {
                    Task { await store.restore() }
                }
                .disabled(store.busy || !rootExists)
            }

            Section {
                Text(
                    """
                    Apple is never told which mesh this is, and we never learn \
                    your name, email or Apple ID — your subscription is \
                    tied only to this mesh's root public key. The two are \
                    matched only here, on this phone, by a signature from the \
                    mesh root — which is why Face ID is asked for once the \
                    purchase completes.
                    """
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            }

            // The purchase flow's policy links (App Review 3.1.2). Link
            // hands the URL to the system, which opens it in Safari; the
            // app itself fetches nothing.
            Section {
                Text(
                    "By subscribing you agree to Proxenos Systems PBC's Terms of Service and Privacy Policy."
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
                Link("Terms of Service", destination: URL(string: "https://www.proxenos.systems/terms/")!)
                    .font(.footnote)
                Link("Privacy Policy", destination: URL(string: "https://www.proxenos.systems/privacy/")!)
                    .font(.footnote)
            }
        }
        .navigationTitle("Relay subscription")
        .task {
            store.startObservingTransactions()
            await store.loadProducts()
        }
        .sheet(
            item: Binding(
                get: {
                    store.lastError.map { SubscriptionFailure(id: store.lastErrorID, message: $0) }
                },
                set: { if $0 == nil, let id = shownErrorID { store.dismissError(id: id) } })
        ) { failure in
            // The store keeps only the message, so no code is derived.
            ErrorSheet(error: PresentedError(message: failure.message)) {
                store.dismissError(id: failure.id)
            }
            .ringBanner()
            .onAppear { shownErrorID = failure.id }
        }
    }

    @ViewBuilder
    private var statusRow: some View {
        if let until = store.entitledUntil {
            Label {
                Text("Entitled through \(until.formatted(date: .abbreviated, time: .omitted))")
            } icon: {
                Image(systemName: "checkmark.seal.fill").foregroundStyle(.green)
            }
        } else if let status = store.status {
            Text(status)
                .font(.footnote)
                .foregroundStyle(.secondary)
        } else {
            Text("No subscription bound to this mesh.")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private func productRow(_ product: Product) -> some View {
        Button {
            Task { await store.purchase(product) }
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(product.displayName)
                    if let offer = product.subscription?.introductoryOffer {
                        Text(introductoryDescription(offer))
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                Text(product.displayPrice).foregroundStyle(.secondary)
            }
        }
        .disabled(store.busy || !rootExists)
    }

    private func introductoryDescription(
        _ offer: Product.SubscriptionOffer
    ) -> String {
        let unit: String
        switch offer.period.unit {
        case .day: unit = "day"
        case .week: unit = "week"
        case .month: unit = "month"
        case .year: unit = "year"
        @unknown default: unit = "period"
        }
        let count = offer.period.value
        return "\(count) \(unit)\(count == 1 ? "" : "s") free, then renews"
    }
}

/// One subscription failure as the error sheet shows it: a new id is a new
/// presentation, even when the message repeats.
private struct SubscriptionFailure: Identifiable {
    let id: UInt64
    let message: String
}

/// One path between two machines: a line through the relay (or straight
/// across, dashed, for the LAN), then its name and terms. The drawing is
/// decorative; VoiceOver reads the words.
struct RelayPathRow: View {
    let title: String
    let detail: String
    let hub: String?
    let tint: Color

    var body: some View {
        HStack(spacing: 12) {
            HStack(spacing: 2) {
                Image(systemName: "laptopcomputer")
                if let hub {
                    PathLine().stroke(lineWidth: 2)
                    Image(systemName: hub).foregroundStyle(tint)
                    PathLine().stroke(lineWidth: 2)
                } else {
                    PathLine().stroke(style: StrokeStyle(lineWidth: 2, dash: [5, 4]))
                }
                Image(systemName: "desktopcomputer")
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
            .frame(width: 112, height: 22)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.bold())
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct PathLine: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX, y: rect.midY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
        return path
    }
}
