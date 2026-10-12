// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// **The only network client in this app** (byzantion/10.4).
///
/// Proxenos Root is a signing-ceremony tool: it holds the mesh's root of trust
/// in the Secure Enclave, and until this milestone it made no network calls at
/// all — ceremony requests arrive as files and signed artifacts leave as files.
/// That bounded egress is a security property, not an accident, so the
/// subscription pane is admitted as a SCOPED exception rather than an opening:
///
/// - exactly two origins exist app-wide — this one (the entitlement service)
///   and StoreKit, which is OS-mediated and opens no app-level socket;
/// - the host is a single build constant, not a field, not a discovered value,
///   and not something a ceremony request can influence;
/// - nothing signed by the root ever leaves through here except the
///   subscribe-bind proof, which is scoped to one server nonce and one Apple
///   transaction and is worthless outside that pair;
/// - the ceremony and signing code paths are untouched — `ios/tools/assert-
///   bounded-egress.sh` asserts all of this mechanically, including that this
///   is the one file in the app matching `URLSession`.
///
/// If a second network-bearing file ever appears here, that script fails, and
/// it should: the property is "one client", not "a small number".
struct EntitlementClient {
    /// The entitlement service origin. A build constant on purpose — see the
    /// type docs. HTTPS is not merely convention: App Transport Security
    /// refuses plaintext, and the app ships no ATS exception.
    ///
    /// One constant per RING, chosen at compile time (release-readiness R1):
    /// the `Beta` build configuration — and only it — sets
    /// `PROXENOS_RING_BETA`, so the beta app reaches the beta entitlement
    /// service and a production build cannot. A ring is a separate BUILD,
    /// never a toggle: an origin read from the app bundle, the environment or
    /// defaults would be a runtime value, and a settable origin is a phishing
    /// primitive (`docs/future/0057`). The bounded-egress script pins this
    /// block's exact shape, both literals, and which configuration sets the
    /// flag.
#if PROXENOS_RING_BETA
    static let defaultBaseURL = URL(string: "https://entitlement.beta.proxenos.systems")!
#else
    static let defaultBaseURL = URL(string: "https://entitlement.proxenos.systems")!
#endif

    /// IMMUTABLE (byzantion/10.4b). A `let` with a default is excluded from
    /// the memberwise initializer, so there is no way — in this app or a
    /// future test — to construct a client pointing somewhere else. It was
    /// previously a `var`, which satisfied "one network-bearing file" while
    /// leaving "one origin" a convention rather than a property; the
    /// bounded-egress script now asserts this declaration shape.
    let baseURL: URL = EntitlementClient.defaultBaseURL

    /// Injectable, deliberately: a session cannot change WHICH origin is
    /// contacted — that is `baseURL`'s job — so this stays a seam without
    /// weakening the egress property.
    var session: URLSession = .shared

    enum Failure: Error, LocalizedError {
        case transport(String)
        case malformedResponse
        /// The service refused, with its own typed reason string.
        case refused(status: Int, reason: String?)

        var errorDescription: String? {
            switch self {
            case .transport(let detail):
                return "Could not reach the entitlement service: \(detail)"
            case .malformedResponse:
                return "The entitlement service returned an unexpected response."
            case .refused(let status, let reason):
                // A refusal the customer can act on gets copy that says what to
                // do; everything else keeps the verbatim rendering, because the
                // service's refusal vocabulary is append-only and stable and
                // those are the strings the runbooks name. Named copy is the
                // exception, not the replacement.
                if let reason, let copy = Failure.copy(forReason: reason) {
                    return copy
                }
                return "The entitlement service refused (HTTP \(status)"
                    + (reason.map { ": \($0)" } ?? "") + ")."
            }
        }

        /// Plain-language copy for the refusals a customer meets on the
        /// purchase path, each naming the recovery — because both of these are
        /// "not yet" rather than "lost", and a customer who reads them
        /// otherwise goes looking for a refund or buys the subscription twice.
        ///
        /// `nil` for anything else, which keeps the verbatim rendering above as
        /// the default for the rest of an append-only vocabulary.
        static func copy(forReason reason: String) -> String? {
            switch reason {
            case "rail_unavailable":
                // The service could not reach the App Store to confirm the
                // purchase, and refuses rather than guessing. Nothing was
                // written, and the transaction is deliberately left unfinished
                // — see `SubscriptionStore.handle`.
                return "The App Store could not be reached to confirm this subscription, so "
                    + "nothing was changed. The purchase is not lost — try again in a few "
                    + "minutes, and the App Store re-delivers it on the next launch."
            case "subscription_not_live":
                return "The App Store does not report an active subscription for this "
                    + "purchase — it may have been refunded, expired, or belong to a "
                    + "different Apple ID. Check Subscriptions in Settings; nothing was "
                    + "charged again."
            default:
                return nil
            }
        }
    }

    private struct NonceResponse: Decodable {
        let nonce: String
        let expiresAt: UInt64

        enum CodingKeys: String, CodingKey {
            case nonce
            case expiresAt = "expires_at"
        }
    }

    private struct SubscribeResponse: Decodable {
        let outcome: String
        let currentPeriodEnd: Int64?

        enum CodingKeys: String, CodingKey {
            case outcome
            case currentPeriodEnd = "current_period_end"
        }
    }

    private struct ErrorResponse: Decodable {
        let error: String
    }

    /// What the service recorded for a completed bind.
    struct BindResult {
        /// `created` | `updated` | `unchanged` | `rebound`.
        let outcome: String
        /// Unix seconds, exclusive; absent if the service did not report one.
        let currentPeriodEnd: Date?
    }

    /// Fetch a single-use challenge nonce.
    ///
    /// Returned as hex because that is the wire form on both legs — the same
    /// string is echoed back in the subscribe request, so decoding and
    /// re-encoding it here would only add a way for the two to disagree.
    func fetchNonce() async throws -> (hex: String, bytes: Data) {
        let (data, response) = try await send(
            request(path: "/v1/subscribe/nonce", body: Data()))
        try Self.check(response, data)
        guard
            let decoded = try? JSONDecoder().decode(NonceResponse.self, from: data),
            let bytes = Data(hexString: decoded.nonce),
            bytes.count == SubscribeBind.nonceLength
        else {
            throw Failure.malformedResponse
        }
        return (decoded.nonce, bytes)
    }

    /// Bind an Apple transaction to this phone's mesh root.
    ///
    /// The proof is built and signed by the caller (`SubscribeBind.proof`), so
    /// this type never touches the signer — it moves bytes and nothing else.
    func subscribe(
        jwsRepresentation: String,
        rootPubSec1: Data,
        nonceHex: String,
        proofRS64: Data
    ) async throws -> BindResult {
        let payload: [String: String] = [
            "jws_representation": jwsRepresentation,
            "root_pub_sec1": rootPubSec1.hexString,
            "nonce": nonceHex,
            "pop_sig": proofRS64.hexString,
        ]
        let body = try JSONEncoder().encode(payload)
        let (data, response) = try await send(request(path: "/v1/subscribe", body: body))
        try Self.check(response, data)
        guard let decoded = try? JSONDecoder().decode(SubscribeResponse.self, from: data) else {
            throw Failure.malformedResponse
        }
        return BindResult(
            outcome: decoded.outcome,
            currentPeriodEnd: decoded.currentPeriodEnd.map {
                Date(timeIntervalSince1970: TimeInterval($0))
            })
    }

    private func request(path: String, body: Data) -> URLRequest {
        var request = URLRequest(url: baseURL.appendingPathComponent(path))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body
        request.timeoutInterval = 30
        return request
    }

    private func send(_ request: URLRequest) async throws -> (Data, URLResponse) {
        do {
            return try await session.data(for: request)
        } catch {
            throw Failure.transport(error.localizedDescription)
        }
    }

    private static func check(_ response: URLResponse, _ data: Data) throws {
        guard let http = response as? HTTPURLResponse else {
            throw Failure.malformedResponse
        }
        guard (200..<300).contains(http.statusCode) else {
            let reason = try? JSONDecoder().decode(ErrorResponse.self, from: data).error
            throw Failure.refused(status: http.statusCode, reason: reason)
        }
    }
}
