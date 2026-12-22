// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import LocalAuthentication
import Observation
import StoreKit

/// The relay subscription (byzantion/10.4, ADR 0028) — StoreKit 2 over ONE
/// subscription group.
///
/// What is being sold is transit through the Proxenos-operated relays, for the
/// mesh this phone roots. Not seats, not features, not the software: a mesh
/// that runs its own relay or stays LAN-only needs none of this, which is why
/// the pane says so out loud rather than hiding it.
///
/// The purchase and the mesh are bound at the entitlement service, never at
/// Apple. Apple is deliberately never told anything mesh-derived — no
/// `appAccountToken`, no root hash, nothing — and Proxenos is never told
/// anything customer-derived. The two identities meet exactly once, at
/// `POST /v1/subscribe`, behind a proof that this phone holds the root key.
///
/// **A transaction is finished only after it is bound,** unless a newer
/// verified transaction of its lineage supersedes it, which is finished
/// unbound (future/0061; the newest itself still binds first). An unfinished
/// transaction is re-delivered by `Transaction.updates` on the next launch, so
/// a bind that fails because the network was down, or because the phone had no
/// root yet, is retried rather than lost. Finishing first would trade a
/// recoverable failure for a paid-but-unentitled mesh.
@Observable
@MainActor
final class SubscriptionStore {
    /// The subscription group's product: yearly only (the monthly plan is
    /// retired, and a product id is never reusable, so it is never
    /// registered). Ids are configuration in the service too (it matches
    /// `productId` exactly), so these places — App Store Connect,
    /// `Proxenos.storekit` (production only), and each ring's entitlementd
    /// `PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS` (`compose.yaml`,
    /// `compose.beta.yaml`) — must agree; check 5 of
    /// `ios/tools/assert-bounded-egress.sh` asserts the tree's side. The ring
    /// is chosen at compile time, as `EntitlementClient.defaultBaseURL` is.
#if PROXENOS_RING_BETA
    static let productIDs = [
        "systems.proxenos.beta.relay.yearly",
    ]
#else
    static let productIDs = [
        "systems.proxenos.relay.yearly",
    ]
#endif

    /// Loaded products, cheapest first. Empty after a failed load — see
    /// `loadFailure`, and note that an EMPTY array with no error is the
    /// classic "Paid Applications agreement is not active" symptom.
    private(set) var products: [Product] = []
    private(set) var entitledUntil: Date?
    private(set) var loadFailure: String?
    private(set) var status: String?
    private(set) var lastError: String?
    /// Bumped by every failure, so a later failure with the same message is
    /// a new one to show, and a dismissal names the one it saw.
    private(set) var lastErrorID: UInt64 = 0

    func recordFailure(_ message: String) {
        lastErrorID &+= 1
        lastError = message
    }

    /// The error sheet's OK or swipe: clears the error only if it is still
    /// the one that sheet showed — a newer failure that arrived meanwhile
    /// stays, and is shown.
    func dismissError(id: UInt64) {
        if id == lastErrorID { lastError = nil }
    }
    private(set) var busy = false

    /// StoreKit's answer, by product id, to whether this buyer can still get
    /// the introductory offer. No entry means there is no answer. StoreKit's
    /// call returns a plain Bool, so a lookup that failed inside it is not a
    /// state this app can see.
    private(set) var introEligible: [Product.ID: Bool] = [:]
    /// Bumped by every clear, so an answer asked for before one is not
    /// recorded after it.
    private var introClears: UInt64 = 0

    /// A transaction arrived, and it may have used the offer: every answer
    /// goes, until the pane is next opened and asks again.
    func clearIntroEligibility() {
        introClears &+= 1
        introEligible = [:]
    }

    /// Ask, wait, and record the answer unless a clear came in between.
    func recordIntroEligibility(
        for id: Product.ID, ask: @MainActor () async -> Bool
    ) async {
        let clears = introClears
        let answer = await ask()
        guard clears == introClears else { return }
        introEligible[id] = answer
    }

    var client = EntitlementClient()

    /// Whether this phone already holds a mesh root. Injectable for exactly one
    /// reason: the refusal in `bind` is the guard against minting one, and no
    /// simulator can produce the `.userPresence` enclave key that would let a
    /// test drive both sides through the keychain. Nothing in the app assigns
    /// this; production is always the keychain probe, and
    /// `SubscriptionStoreTests` pins that default so the seam cannot quietly
    /// become `{ true }`.
    var rootPresent: () -> Bool = { SecureEnclaveSigner.rootExists }

    /// Deliberately never cancelled: a cancelled `Transaction.updates` loop
    /// would silently stop binding renewals, and there is no event in this
    /// app's lifetime that should stop them. The handle exists so
    /// `startObservingTransactions` is idempotent, not so the loop can be
    /// torn down.
    ///
    /// The honest bound on that policy: `SubscriptionView` holds its store in
    /// `@State` and is a `NavigationLink` destination, so each push builds a
    /// NEW store and a new loop while the previous one stays suspended on the
    /// shared sequence. `[weak self]` is what keeps that a task leak rather
    /// than a store leak, and it is also why a dead store cannot double-bind —
    /// `self?` is nil, so the delivery is dropped by the stale loop and picked
    /// up by the live one. Making "held for the app's lifetime" actually true
    /// means hoisting the store to app scope; recorded here, not done here.
    private var updatesTask: Task<Void, Never>?

    /// Start listening for transactions Apple delivers outside a purchase —
    /// renewals, restores, purchases made on another device, and anything left
    /// unfinished by an earlier run.
    func startObservingTransactions() {
        guard updatesTask == nil else { return }
        updatesTask = Task { [weak self] in
            for await update in Transaction.updates {
                await self?.handle(update)
            }
        }
    }

    func loadProducts() async {
        loadFailure = nil
        do {
            let loaded = try await Product.products(for: Self.productIDs)
            products = loaded.sorted { $0.price < $1.price }
            if products.isEmpty {
                // Worth naming precisely: this is nearly always the agreement,
                // and it presents as silence rather than an error.
                loadFailure =
                    "The App Store returned no products. In sandbox this usually means the "
                    + "Paid Applications agreement or tax and banking details are not active yet."
            }
            // After the products are published, so the price never waits.
            for product in products {
                guard let subscription = product.subscription,
                    subscription.introductoryOffer != nil
                else { continue }
                await recordIntroEligibility(for: product.id) {
                    await subscription.isEligibleForIntroOffer
                }
            }
        } catch {
            loadFailure = error.localizedDescription
        }
    }

    /// Buy, then bind. The Face ID prompt in the middle is the mesh root
    /// signing the proof — worth expecting, since it arrives right after the
    /// App Store sheet and would otherwise look like a second payment step.
    func purchase(_ product: Product) async {
        busy = true
        defer { busy = false }
        lastError = nil
        do {
            switch try await product.purchase() {
            case .success(let verification):
                let binding = "Purchased. Binding to this mesh…"
                status = binding
                await handle(verification)
                // A superseded purchase leaves its line: clear it, and only it.
                if status == binding { status = nil }
            case .pending:
                status =
                    "Waiting for approval. This mesh is entitled once the purchase completes."
            case .userCancelled:
                status = nil
            @unknown default:
                status = nil
            }
        } catch {
            recordFailure(error.localizedDescription)
        }
    }

    /// Re-present what Apple already knows about this Apple ID. The service
    /// treats a re-presented transaction from the SAME root as a period
    /// advance, so this is safe to run repeatedly.
    func restore() async {
        busy = true
        defer { busy = false }
        lastError = nil
        let restoring = "Restoring…"
        status = restoring
        var found = false
        for await entitlement in Transaction.currentEntitlements {
            found = true
            await handle(entitlement)
        }
        if !found {
            status = "The App Store has no active subscription for this Apple Account."
        } else if status == restoring {
            // Every entitlement was superseded: no handling replaced the line.
            status = nil
        }
    }

    /// Bind one verified transaction to this phone's mesh root, unless a newer
    /// transaction of the same subscription supersedes it.
    private func handle(_ result: VerificationResult<Transaction>) async {
        // Cleared, not asked again: a wait on StoreKit here would hold up
        // binding a purchase already paid for.
        clearIntroEligibility()
        // StoreKit's own verification is a local check against the device's
        // trust store; the entitlement service re-verifies the same JWS
        // against pinned Apple anchors, which is the check that actually
        // gates entitlement. Refusing an unverified transaction here is still
        // worth doing — there is no reason to spend a Face ID prompt and a
        // round trip on one Apple itself disowns.
        guard case .verified(let transaction) = result else {
            recordFailure("The App Store returned a transaction that failed verification.")
            return
        }
        // future/0061: renewals that arrived while the app was closed are all
        // re-delivered at the next launch, and binding each one cost a Face ID
        // prompt for a row it could not change. Only the newest of a lineage
        // can move the row, so an older one is finished unbound. This never
        // finishes the NEWEST unbound: that one still binds first, so a failed
        // bind is still re-delivered.
        if await isSuperseded(transaction) {
            // `status` is left alone: it may be another handling's line (a
            // newer sibling's success, or a purchase still binding). The
            // callers that set an in-progress line clear their own.
            await transaction.finish()
            return
        }
        do {
            try await bind(jws: result.jwsRepresentation)
            entitledUntil = transaction.expirationDate
            // Only now: an unfinished transaction is re-delivered, which is
            // exactly the recovery we want if the bind failed.
            await transaction.finish()
            status = "This mesh is entitled to the paid relays."
        } catch {
            status = nil
            recordFailure(presentableDescription(error))
        }
    }

    /// Whether a newer verified transaction of the same lineage exists, either
    /// still queued or already bound. Both sources are needed: delivered
    /// oldest-first, the newer siblings are still in `Transaction.unfinished`;
    /// delivered newest-first, the newest is already bound and finished, and
    /// only `Transaction.latest(for:)` still names it. An unverified sibling
    /// supersedes nothing — it could never be bound in this one's place.
    ///
    /// Why the sweep stays beside `latest(for:)`: Apple documents `latest`
    /// per PRODUCT and does not say whether it includes unfinished
    /// transactions. It did in StoreKitTest (measured 2026-10-12); on a
    /// device that is assumed, and a device that excluded them would make a
    /// latest-only check bind every queued renewal again, which is the 0061
    /// bug. A newer transaction under another product id of the group (an
    /// upgrade) is unreachable today, with one product per ring (check 5 of
    /// `assert-bounded-egress.sh`). The sweep costs O(N²) reads in the queue
    /// length N, which is about one renewal a year for a yearly product.
    private func isSuperseded(_ transaction: Transaction) async -> Bool {
        var others: [QueuedTransaction] = []
        for await case .verified(let other) in Transaction.unfinished {
            others.append(QueuedTransaction(other))
        }
        if case .verified(let latest)? = await Transaction.latest(for: transaction.productID) {
            others.append(QueuedTransaction(latest))
        }
        return QueuedTransaction(transaction).isSuperseded(by: others)
    }

    /// Bind one verified transaction to this phone's mesh root — refusing, up
    /// front, when there is no root to bind it to.
    ///
    /// The guard is the whole reason this function has a first line. The signer
    /// accessor below is `loadOrCreate`, so without it a StoreKit delivery on a
    /// rootless phone MINTS the mesh's durable root as a side effect of a
    /// screen being opened. The scenario is a phone replacement: the SE root is
    /// `…ThisDeviceOnly` and enclave-resident, so it does not come across from
    /// a backup — but the subscription does. Opening this pane delivers the
    /// pending renewal, which would mint R2, prove possession under it (the
    /// service verifies against the key the client supplies, by design), and
    /// hand the service the same `original_transaction_id` under a different
    /// root. The service reads that as a REBIND and deactivates the row for R1,
    /// the root the customer's real mesh still runs on: relay transit stops,
    /// and one of three rebinds is spent, for having opened a screen.
    ///
    /// Throwing here leaves the transaction unfinished, which is the documented
    /// recovery path — Apple re-delivers it, and it binds correctly once a root
    /// exists. Creating that root stays a deliberate act on the ceremony
    /// screen, never a side effect of a StoreKit delivery.
    ///
    /// The `.disabled(…)` on the pane's buttons is presentation, not this
    /// guard: `Transaction.updates` arrives with no button pressed. Internal
    /// rather than private so the refusal is reachable from `@testable import`.
    func bind(jws: String) async throws {
        guard rootPresent() else { throw SubscriptionError.noMeshRoot }

        let context = LAContext()
        context.localizedReason = "Prove this phone holds the mesh root key"
        let signer = try SecureEnclaveSigner.loadOrCreate(context: context)

        let nonce = try await client.fetchNonce()
        let proof = try SubscribeBind.proof(
            nonce: nonce.bytes, jws: jws, signer: signer)
        _ = try await client.subscribe(
            jwsRepresentation: jws,
            rootPubSec1: proof.rootPubSec1,
            nonceHex: nonce.hex,
            proofRS64: proof.signatureRS64)
    }
}

/// The fields that order one subscription's transactions (future/0061), as a
/// value so the ordering is table-testable without StoreKit.
///
/// A lineage is an `originalID`: every renewal of one subscription shares it.
/// Within a lineage the newest transaction carries the latest expiry, so it is
/// the only one whose bind can move the service's row; an older one's bind is
/// the same-root "period advance" to a period already passed.
struct QueuedTransaction: Equatable {
    let id: UInt64
    let originalID: UInt64
    let purchaseDate: Date

    /// Strictly newer only, so a transaction never supersedes itself; the id
    /// breaks a purchase-date tie so exactly one of a lineage is newest.
    func isSuperseded(by others: [QueuedTransaction]) -> Bool {
        others.contains { other in
            other.originalID == originalID
                && (other.purchaseDate, other.id) > (purchaseDate, id)
        }
    }
}

extension QueuedTransaction {
    init(_ transaction: Transaction) {
        self.init(
            id: transaction.id,
            originalID: transaction.originalID,
            purchaseDate: transaction.purchaseDate)
    }
}

/// The refusals this store makes on its own, before StoreKit or the entitlement
/// service is reached.
enum SubscriptionError: Error, LocalizedError, Equatable {
    /// There is no mesh root on this phone to bind a purchase to — see
    /// `SubscriptionStore.bind`.
    case noMeshRoot

    var errorDescription: String? {
        switch self {
        case .noMeshRoot:
            // Names the recovery because the recovery is real: the transaction
            // is left unfinished on purpose, so this is a "not yet" and not a
            // lost purchase, and the customer should not go looking for a
            // refund or buy it twice.
            return "This phone has no mesh root yet, so there is nothing to bind this "
                + "subscription to. Create the Secure Enclave root on the ceremony "
                + "screen — the purchase is not lost, and the App Store re-delivers "
                + "it on the next try."
        }
    }
}
