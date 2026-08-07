// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import StoreKit
import SwiftUI

/// The subscription pane (byzantion/10.4) — the app's second screen, and the
/// only one that touches the network.
///
/// The copy is deliberately honest about what is being sold and about the two
/// ways to not buy it. A mesh that runs its own relay, or that stays on the
/// LAN, is fully functional without a subscription; hiding that would make the
/// paid tier look like a licence for the software, which it is not.
struct SubscriptionView: View {
    let rootExists: Bool
    @State private var store = SubscriptionStore()

    var body: some View {
        Form {
            Section {
                Text(
                    """
                    Proxenos relays carry mesh traffic between machines that \
                    cannot reach each other directly. A subscription entitles \
                    the mesh this phone roots — not this phone, and not an \
                    account.
                    """
                )
                .font(.callout)
                .foregroundStyle(.secondary)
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

            Section("Not buying this is a supported choice") {
                Text(
                    """
                    Run your own relay and authorize it in a ceremony, or keep \
                    the mesh LAN-only. Both are fully supported and neither is \
                    degraded — the subscription buys Proxenos-operated relay \
                    transit, nothing else.
                    """
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            }

            Section {
                Text(
                    """
                    Apple is never told which mesh this is, and Proxenos is \
                    never told who you are. The two are matched only here, on \
                    this phone, by a signature from the mesh root — which is \
                    why Face ID is asked for once the purchase completes.
                    """
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
        }
        .navigationTitle("Relay subscription")
        .task {
            store.startObservingTransactions()
            await store.loadProducts()
        }
        .alert(
            "Error",
            isPresented: Binding(
                get: { store.lastError != nil },
                set: { _ in })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(store.lastError ?? "")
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
