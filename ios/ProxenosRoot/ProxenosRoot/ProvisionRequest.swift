// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

import Foundation

/// The provisioning-request JSON `m15 prep` emits (the m14 seeding
/// pattern): device transport secrets are generated MAC-SIDE and are never
/// shown to this phone — the request carries only public
/// `{name, endpoint_id}` pairs. The phone needs no Ed25519 at all.
struct ProvisionRequest: Codable, Equatable {
    struct Member: Codable, Equatable, Identifiable {
        let name: String
        /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
        let endpointIDHex: String

        var id: String { name }

        enum CodingKeys: String, CodingKey {
            case name
            case endpointIDHex = "endpoint_id"
        }

        func endpointID() throws -> Data {
            guard let bytes = Data(hexString: endpointIDHex), bytes.count == 32 else {
                throw ProvisionRequestError.badEndpointID(name)
            }
            return bytes
        }
    }

    let members: [Member]

    static func load(from url: URL) throws -> ProvisionRequest {
        let data = try Data(contentsOf: url)
        let request = try JSONDecoder().decode(ProvisionRequest.self, from: data)
        guard !request.members.isEmpty else { throw ProvisionRequestError.empty }
        // Fail the whole import on any malformed EndpointId — never mint a
        // partial batch.
        for member in request.members {
            _ = try member.endpointID()
        }
        return request
    }
}

enum ProvisionRequestError: Error, LocalizedError {
    case empty
    case badEndpointID(String)

    var errorDescription: String? {
        switch self {
        case .empty:
            return "The request contains no members."
        case .badEndpointID(let name):
            return "Member “\(name)” has a malformed endpoint_id (expected 32 bytes of hex)."
        }
    }
}

extension Data {
    init?(hexString: String) {
        let chars = Array(hexString.utf8)
        guard chars.count.isMultiple(of: 2) else { return nil }
        var bytes = [UInt8]()
        bytes.reserveCapacity(chars.count / 2)
        for index in stride(from: 0, to: chars.count, by: 2) {
            guard let high = chars[index].hexNibble, let low = chars[index + 1].hexNibble else {
                return nil
            }
            bytes.append(high << 4 | low)
        }
        self.init(bytes)
    }

    var hexString: String {
        map { String(format: "%02x", $0) }.joined()
    }
}

extension UInt8 {
    fileprivate var hexNibble: UInt8? {
        switch self {
        case UInt8(ascii: "0")...UInt8(ascii: "9"): return self - UInt8(ascii: "0")
        case UInt8(ascii: "a")...UInt8(ascii: "f"): return self - UInt8(ascii: "a") + 10
        case UInt8(ascii: "A")...UInt8(ascii: "F"): return self - UInt8(ascii: "A") + 10
        default: return nil
        }
    }
}
