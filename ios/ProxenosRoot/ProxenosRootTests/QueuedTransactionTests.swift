// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// future/0061: a subscription that renewed N times while the app was closed
// re-delivers N unfinished transactions at the next launch, and each bind costs
// a Face ID prompt. The fix binds only the newest of a lineage and finishes the
// rest unbound.
//
// The table pins the ordering on plain values. HONEST LIMIT: nothing here
// drives `SubscriptionStore.handle`, so its StoreKit reads
// (`Transaction.unfinished`, `Transaction.latest(for:)`) and its verified-only
// filter are not in CI. A StoreKitTest suite drove them on real transactions
// and its hand-spliced mutants failed, but on the simulator StoreKitTest lost
// its queue in about one run in ten (measured 2026-10-12: every read empty
// for 30 s after a purchase), so it cannot gate the lane. The device evidence
// is W2 step 5's (future/0061).

import Foundation
import Testing

@testable import ProxenosRoot

@Suite("0061: queued-transaction ordering")
struct QueuedTransactionOrderingTests {
    private static let t0 = Date(timeIntervalSince1970: 1_790_000_000)

    private static func tx(_ id: UInt64, lineage: UInt64 = 1, at offset: TimeInterval)
        -> QueuedTransaction
    {
        QueuedTransaction(id: id, originalID: lineage, purchaseDate: t0 + offset)
    }

    /// A purchase and its renewals: every one but the newest is superseded,
    /// and the newest by none of them.
    @Test
    func onlyTheNewestRenewalSurvives() {
        let queue = (0..<6).map { Self.tx(UInt64(100 + $0), at: TimeInterval($0) * 300) }
        let survivors = queue.filter { !$0.isSuperseded(by: queue) }
        #expect(survivors == [queue.last!])
    }

    /// Delivery order is not the ordering: the newest delivered first still
    /// survives, and each older one is superseded by it alone.
    @Test
    func deliveryOrderDoesNotMatter() {
        let older = Self.tx(10, at: 0)
        let newer = Self.tx(11, at: 300)
        #expect(!newer.isSuperseded(by: [older]))
        #expect(older.isSuperseded(by: [newer]))
    }

    /// The id breaks a purchase-date tie, so exactly one of the pair survives.
    @Test
    func aDateTieIsBrokenByID() {
        let a = Self.tx(20, at: 0)
        let b = Self.tx(21, at: 0)
        #expect(a.isSuperseded(by: [a, b]))
        #expect(!b.isSuperseded(by: [a, b]))
    }

    /// The purchase date orders, and the id only breaks a tie: a later date
    /// wins over a higher id, in both directions. An id-only ordering would
    /// pass every other case in this table, since their ids and dates agree.
    @Test
    func aLaterDateWinsOverAHigherID() {
        let laterDateLowerID = Self.tx(50, at: 600)
        let earlierDateHigherID = Self.tx(51, at: 0)
        #expect(!laterDateLowerID.isSuperseded(by: [earlierDateHigherID]))
        #expect(earlierDateHigherID.isSuperseded(by: [laterDateLowerID]))
    }

    /// A newer transaction of ANOTHER lineage supersedes nothing: each
    /// lineage keeps its own newest.
    @Test
    func anotherLineageNeverSupersedes() {
        let mine = Self.tx(30, lineage: 1, at: 0)
        let theirs = Self.tx(31, lineage: 2, at: 600)
        #expect(!mine.isSuperseded(by: [theirs]))
    }

    /// A transaction is never superseded by itself, so a lone delivery binds.
    @Test
    func aLoneTransactionIsNotSuperseded() {
        let only = Self.tx(40, at: 0)
        #expect(!only.isSuperseded(by: [only]))
        #expect(!only.isSuperseded(by: []))
    }
}
