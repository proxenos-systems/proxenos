// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The entitlement client never follows a redirect (release-readiness R1,
// the PR #595 review).
//
// `URLSession` follows an HTTP 3xx to any host by default, and a 307/308
// re-sends the method AND the body. For `/v1/subscribe` that body is the Apple
// JWS, the root public key, the server nonce and the root-signed proof, so a
// single redirect from the entitlement origin (or from anything able to make
// it answer 3xx) would hand all four to a third origin — while every
// grep-level clause of the bounded-egress check still passed. These tests pin
// the runtime half: the redirect target is never contacted, and the call
// fails with the client's typed refusal.

import Foundation
import Testing

@testable import ProxenosRoot

/// Answers the entitlement origin with a 307 to another host, and records
/// every request that reaches the other host.
///
/// The redirect is announced through `wasRedirectedTo`, the path the loading
/// system takes for a real 3xx: it consults the task's delegate and, with no
/// delegate refusing, starts a new request to the target — which this stub
/// would then record. If the redirect is refused, the 307 itself is delivered
/// as the response.
private final class RedirectingProtocol: URLProtocol {
    static let elsewhere = "redirect-target.invalid"
    private static let lock = NSLock()
    private nonisolated(unsafe) static var elsewhereSeen = 0

    static var elsewhereCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return elsewhereSeen
    }

    static func reset() {
        lock.lock()
        defer { lock.unlock() }
        elsewhereSeen = 0
    }

    override class func canInit(with request: URLRequest) -> Bool { true }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        if url.host == Self.elsewhere {
            Self.lock.lock()
            Self.elsewhereSeen += 1
            Self.lock.unlock()
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        var target = URLComponents(url: url, resolvingAgainstBaseURL: false)!
        target.host = Self.elsewhere
        let redirect = HTTPURLResponse(
            url: url, statusCode: 307, httpVersion: "HTTP/1.1",
            headerFields: ["Location": target.url!.absoluteString])!
        var next = request
        next.url = target.url
        client?.urlProtocol(self, wasRedirectedTo: next, redirectResponse: redirect)
        client?.urlProtocol(self, didReceive: redirect, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

private func redirectingSession() -> URLSession {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [RedirectingProtocol.self]
    return URLSession(configuration: configuration)
}

/// `Failure` is not `Equatable`, so the typed refusal is matched by pattern.
private func expectRedirectRefused(_ call: () async throws -> Void) async {
    do {
        try await call()
        Issue.record("a redirected call succeeded")
    } catch EntitlementClient.Failure.redirectRefused(let status) {
        #expect(status == 307)
    } catch {
        Issue.record("expected Failure.redirectRefused, got \(error)")
    }
}

@Suite("entitlement client refuses redirects", .serialized)
@MainActor
struct EntitlementRedirectTests {
    /// The body-carrying call: a redirect must neither reach the target nor
    /// succeed. On a client that follows redirects, the target is contacted
    /// (and here fails to connect, so the error is `.transport` — the count
    /// is what discriminates).
    @Test
    func aRedirectedSubscribeNeverReachesTheTargetAndFailsTyped() async {
        RedirectingProtocol.reset()
        var client = EntitlementClient()
        client.session = redirectingSession()

        await expectRedirectRefused {
            _ = try await client.subscribe(
                jwsRepresentation: "jws", rootPubSec1: Data([4]),
                nonceHex: "00", proofRS64: Data(count: 64))
        }
        #expect(RedirectingProtocol.elsewhereCount == 0)
    }

    /// The nonce fetch shares the send path; pinned too, so a later per-call
    /// delegate cannot leave one of the two calls following redirects.
    @Test
    func aRedirectedNonceFetchNeverReachesTheTarget() async {
        RedirectingProtocol.reset()
        var client = EntitlementClient()
        client.session = redirectingSession()

        await expectRedirectRefused {
            _ = try await client.fetchNonce()
        }
        #expect(RedirectingProtocol.elsewhereCount == 0)
    }
}
