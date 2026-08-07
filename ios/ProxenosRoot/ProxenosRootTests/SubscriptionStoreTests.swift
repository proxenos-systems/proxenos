// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The rootless-bind refusal (the byzantion/phase-10 audit's P7).
//
// `SubscriptionStore.bind` reaches for the signer through
// `SecureEnclaveSigner.loadOrCreate`, which is create-on-miss, and
// `Transaction.updates` reaches `bind` with no button pressed — the pane's
// `.disabled(…)` is presentation, not a gate. Before the guard these tests pin,
// a StoreKit delivery on a phone with no mesh root would MINT one and bind the
// purchase to it, which the entitlement service reads as a rebind and which
// deactivates the row for the mesh the customer actually runs.
//
// The refusal must therefore land before the signer, which puts it before the
// network too — an ordering claim, not just a thrown-error claim, and the one
// `aBindWithNoMeshRootRefusesBeforeTheNetwork` measures.
//
// HONEST LIMIT: nothing running on this host can demonstrate that a root is NOT
// minted, because nothing here can mint one — so the UNFIXED code would have
// failed here too. Measured rather than assumed, and not quite the usual
// telling: `SecureEnclave.isAvailable` is TRUE on an Apple-silicon simulator,
// but the `.userPresence`-gated key `loadOrCreate` builds still cannot be
// created and persisted there, and `SecureEnclaveSigner.rootExists` is false
// after a run that drives `loadOrCreate`. What these tests pin is the refusal
// and its error TYPE: the failure is the guard's, raised before any request
// exists, rather than a CryptoKit failure after one. The evidence that no root
// is minted on real hardware is the 10.5b rehearsal's device arm.

import Foundation
import Testing

@testable import ProxenosRoot

/// Records every request handed to it and answers none of them.
///
/// The recording IS the assertion: "the refusal precedes `fetchNonce`" is only
/// provable by showing that no request was ever made, and a stub that returned
/// a plausible nonce would let a guard placed too late pass this suite
/// unnoticed. Failing every request rather than stalling keeps the second test
/// — which deliberately runs past the guard — bounded, and keeps a suite run
/// from ever reaching the real entitlement origin.
private final class RecordingProtocol: URLProtocol {
    private static let lock = NSLock()
    private nonisolated(unsafe) static var seen = 0

    static var requestCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return seen
    }

    static func reset() {
        lock.lock()
        defer { lock.unlock() }
        seen = 0
    }

    /// Counted at the earliest point `URLSession` consults the protocol, so
    /// over-counting is possible and missing one is not — the safe direction
    /// for an assertion that the count is zero.
    override class func canInit(with request: URLRequest) -> Bool {
        lock.lock()
        seen += 1
        lock.unlock()
        return true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        client?.urlProtocol(self, didFailWithError: URLError(.notConnectedToInternet))
    }

    override func stopLoading() {}
}

private func recordingSession() -> URLSession {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [RecordingProtocol.self]
    return URLSession(configuration: configuration)
}

/// A syntactically plausible transaction, never parsed by anything these tests
/// exercise — the guard refuses before anything looks at it, which is the
/// point.
private let sampleJWS =
    "eyJhbGciOiJFUzI1NiJ9."
    + "eyJvcmlnaW5hbFRyYW5zYWN0aW9uSWQiOiIyMDAwMDAwMDAwMDAwMDAwIn0."
    + "c2lnbmF0dXJl"

/// Serialized because both bind tests share the one recorder: a parallel run
/// would let the second test's stubbed request land in the first test's count.
@Suite("subscription-store bind guard", .serialized)
@MainActor
struct SubscriptionStoreTests {
    /// The refusal, and its position: no request was made, so the guard is
    /// ahead of `fetchNonce` rather than merely ahead of the signature.
    @Test
    func aBindWithNoMeshRootRefusesBeforeTheNetwork() async {
        RecordingProtocol.reset()
        let store = SubscriptionStore()
        store.rootPresent = { false }
        store.client.session = recordingSession()

        await #expect(throws: SubscriptionError.noMeshRoot) {
            try await store.bind(jws: sampleJWS)
        }
        #expect(RecordingProtocol.requestCount == 0)
    }

    /// The other direction, and the arm that fails if the guard is ever written
    /// so that it refuses unconditionally: with a root present, whatever goes
    /// wrong is NOT the refusal. The claim is about which error is impossible,
    /// not which one arrives — here that is the enclave's refusal to mint or
    /// the stubbed transport's failure, and both are equally acceptable.
    ///
    /// This arm runs `loadOrCreate` for real, which is why it gets a stubbed
    /// session rather than none: on a host where the enclave DID hand back a
    /// key, an unstubbed run would reach the real entitlement origin.
    @Test
    func aBindWithARootGetsPastTheGuard() async {
        let store = SubscriptionStore()
        store.rootPresent = { true }
        store.client.session = recordingSession()

        do {
            try await store.bind(jws: sampleJWS)
        } catch let refusal as SubscriptionError {
            Issue.record("the guard refused with a root present: \(refusal)")
        } catch {
            // Expected, and deliberately unconstrained.
        }
    }

    /// The seam is for testability only, so the production wiring is what has
    /// to be pinned: a default of `{ true }` would satisfy every other test in
    /// this file while disabling the guard in the shipped app.
    @Test
    func theDefaultRootProbeIsTheKeychain() {
        #expect(SubscriptionStore().rootPresent() == SecureEnclaveSigner.rootExists)
    }

    /// The refusal is presented to a customer whose purchase went through, so
    /// it has to say which thing is missing and that the purchase survives —
    /// rendered through the app's own alert helper, since a `LocalizedError`
    /// whose message never reaches the alert is the byzantion/2.4 presentation
    /// bug repeated.
    @Test
    func theRefusalNamesTheRecovery() {
        let text = presentableDescription(SubscriptionError.noMeshRoot)
        #expect(text.contains("mesh root"))
        #expect(text.contains("next try"))
    }

}

/// The copy a customer reads when the SERVICE refuses a bind, as opposed to the
/// guard above refusing one locally. Its own suite because these are pure
/// string assertions: they are not about the bind guard, and they have no
/// reason to inherit its `.serialized` constraint, which exists only because
/// the two network-stubbed tests share one recorder.
@Suite("subscription refusal copy")
struct SubscriptionRefusalCopyTests {
    /// The two first-bind refusals a customer can actually meet on the purchase
    /// path. Both are "not yet", not "lost" — the transaction is deliberately
    /// left unfinished so the App Store re-delivers it — so both have to say so
    /// rather than showing a bare `HTTP 503: rail_unavailable`.
    @Test
    func theFirstBindRefusalsReadAsRecoverable() {
        let unavailable = presentableDescription(
            EntitlementClient.Failure.refused(status: 503, reason: "rail_unavailable"))
        #expect(unavailable.contains("App Store could not be reached"))
        #expect(unavailable.contains("not lost"))
        #expect(!unavailable.contains("rail_unavailable"), "the raw reason is not the message")

        let notLive = presentableDescription(
            EntitlementClient.Failure.refused(status: 403, reason: "subscription_not_live"))
        #expect(notLive.contains("refunded"))
        #expect(notLive.contains("Settings"))
        #expect(!notLive.contains("subscription_not_live"))
    }

    /// And the fallback survives. Named copy is an EXCEPTION for two reasons;
    /// the rest of an append-only vocabulary must keep rendering verbatim, or a
    /// refusal added later shows a customer nothing at all.
    @Test
    func anUnnamedReasonStillRendersVerbatim() {
        let text = presentableDescription(
            EntitlementClient.Failure.refused(status: 409, reason: "rebind_rate_exceeded"))
        #expect(text.contains("rebind_rate_exceeded"))
        #expect(text.contains("409"))
        #expect(EntitlementClient.Failure.copy(forReason: "rebind_rate_exceeded") == nil)
    }
}
