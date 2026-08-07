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
    static let defaultBaseURL = URL(string: "https://entitlement.proxenos.systems")!

    /// IMMUTABLE (byzantion/10.4b). A `let` with a default is excluded from
    /// the memberwise initializer, so there is no way — in this app or a
    /// future test — to construct a client pointing somewhere else. It was
    /// previously a `var`, which satisfied "one network-bearing file" while
    /// leaving "one origin" a convention rather than a property; the
    /// bounded-egress script now asserts this declaration shape.
    ///
    /// Pointing the app at a sandbox deployment for the 10.5b rehearsal is a
    /// LOCAL, UNCOMMITTED edit of the constant above — the same discipline as
    /// the throwaway `PRODUCT_BUNDLE_IDENTIFIER`, and for the same reason: the
    /// committed tree always describes production.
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
                // The service's refusal vocabulary is append-only and stable,
                // so showing it verbatim is useful rather than noisy — these
                // are the strings the runbooks name.
                return "The entitlement service refused (HTTP \(status)"
                    + (reason.map { ": \($0)" } ?? "") + ")."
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
