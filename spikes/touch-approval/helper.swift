// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// proxenos-approval — the gortyn/6.0 SPIKE of the approval helper (throwaway;
// 6.1 promotes what the gates prove). One operation per process, a line
// protocol on stdout (decision 4, P6-1's shape), and — unlike the shipped
// helper — timing and raw-error diagnostics on stderr as JSON lines, because
// the spike's job is to record what macOS actually returns.
//
//   proxenos-approval enroll <file> [--any|--no-biometry]
//                                                create the key, write the file (--no-biometry: a
//                                                CONTROL key for G2's other-Mac leg — it signs with
//                                                no sheet, so a refusal elsewhere is the Enclave's)
//   proxenos-approval sign <file> [flags]        ready → read request + reason → ok|declined|failed
//   proxenos-approval probe <file>               readiness only (spawn→ready latency, G3 pre-ready faults)
//   proxenos-approval selftest-sign <file>       sign a fixed message (no parent), print ok|failed
//   proxenos-approval load <file>                the blob alone: load + a non-interactive sign
//
// sign flags:
//   --steal-focus        make the helper an accessory app and activate it before the sign
//   --reload             load the key again AFTER reading the reason, with a fresh context
//   --evaluate           evaluateAccessControl first (the reason on that call), then sign
//   --no-fallback-title  localizedFallbackTitle = "" (hide any "Use Password…" button)
//   --lock-check         fail `session_locked` BEFORE ready when the screen is locked (sign, probe)

import AppKit
import CoreGraphics
import CryptoKit
import Foundation
import IOKit
import LocalAuthentication
import Security

let protocolVersion = "proxenos-approval/1"
let buildStamp = "BUILD_STAMP_PLACEHOLDER"
let t0 = DispatchTime.now().uptimeNanoseconds

func ms() -> Double { Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000 }
func epochMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }

func out(_ line: String) {
    FileHandle.standardOutput.write((line + "\n").data(using: .utf8)!)
}

func diag(_ event: String, _ fields: [String: Any] = [:]) {
    var obj = fields
    obj["event"] = event
    obj["t_ms"] = ms()
    obj["epoch_ms"] = epochMs()
    if let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
        let s = String(data: data, encoding: .utf8)
    {
        FileHandle.standardError.write((s + "\n").data(using: .utf8)!)
    }
}

func errorChain(_ error: Error) -> [[String: Any]] {
    var chain: [[String: Any]] = []
    var cur: NSError? = error as NSError
    while let e = cur, chain.count < 6 {
        chain.append(["domain": e.domain, "code": e.code, "desc": e.localizedDescription])
        cur = e.userInfo[NSUnderlyingErrorKey] as? NSError
    }
    chain.insert(["swift": String(describing: error)], at: 0)
    return chain
}

func laKind(_ code: Int) -> String {
    switch code {
    case LAError.biometryNotAvailable.rawValue: return "biometry_unavailable"
    case LAError.biometryNotEnrolled.rawValue: return "biometry_not_enrolled"
    case LAError.biometryLockout.rawValue: return "biometry_lockout"
    case LAError.passcodeNotSet.rawValue: return "passcode_not_set"
    case LAError.userCancel.rawValue: return "user_cancel"
    case LAError.systemCancel.rawValue: return "system_cancel"
    case LAError.appCancel.rawValue: return "app_cancel"
    case LAError.authenticationFailed.rawValue: return "authentication_failed"
    case LAError.notInteractive.rawValue: return "not_interactive"
    case LAError.invalidContext.rawValue: return "invalid_context"
    case LAError.userFallback.rawValue: return "user_fallback"
    default: return "la_\(code)"
    }
}

/// Map a raw failure to the spike's closed kind set. The raw chain goes to
/// stderr regardless; the record classifies from the chain, not this guess.
func classify(_ error: Error) -> (String, Bool) {
    for e in errorChain(error).dropFirst() {
        let domain = e["domain"] as? String ?? ""
        let code = e["code"] as? Int ?? 0
        if domain == LAErrorDomain {
            let kind = laKind(code)
            return (kind, kind == "user_cancel")
        }
        if domain == NSOSStatusErrorDomain && code == Int(errSecUserCanceled) {
            return ("user_cancel", true)
        }
    }
    let first = errorChain(error).dropFirst().first
    return ("other_\(first?["domain"] as? String ?? "?")_\(first?["code"] as? Int ?? 0)", false)
}

struct Enrollment: Codable {
    var format: Int
    var factor_kind: String
    var policy: String
    var public_key_x963_hex: String
    var blob_b64: String
    var created_at: String
    var domain_state_hash_hex: String?
    var build_stamp: String
}

func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }
func unhex(_ s: String) -> Data? {
    var d = Data()
    var i = s.startIndex
    while i < s.endIndex {
        guard let j = s.index(i, offsetBy: 2, limitedBy: s.endIndex),
            let b = UInt8(s[i..<j], radix: 16)
        else { return nil }
        d.append(b)
        i = j
    }
    return d
}

func domainStateHash(_ ctx: LAContext) -> Data? {
    if #available(macOS 15.0, *) {
        return ctx.domainState.biometry.stateHash
    }
    return ctx.evaluatedPolicyDomainState
}

func selfSigningInfo() -> [String: Any] {
    var code: SecCode?
    guard SecCodeCopySelf([], &code) == errSecSuccess, let code else { return [:] }
    var staticCode: SecStaticCode?
    guard SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode else { return [:] }
    var info: CFDictionary?
    let flags = SecCSFlags(rawValue: kSecCSSigningInformation)
    guard SecCodeCopySigningInformation(staticCode, flags, &info) == errSecSuccess,
        let dict = info as? [String: Any]
    else { return [:] }
    var r: [String: Any] = [:]
    r["identifier"] = dict[kSecCodeInfoIdentifier as String] as? String ?? "?"
    r["team"] = dict[kSecCodeInfoTeamIdentifier as String] as? String ?? "-"
    r["flags"] = (dict[kSecCodeInfoFlags as String] as? NSNumber)?.uint32Value ?? 0
    r["bundle"] = Bundle.main.bundleIdentifier ?? "-"
    r["bundle_path"] = Bundle.main.bundlePath
    r["build_stamp"] = buildStamp
    return r
}

/// The conditions G3 varies, read the way a readiness step could read them:
/// the session's screen lock (CoreGraphics) and the lid (IOKit's root domain).
func sessionState() -> [String: Any] {
    let session = CGSessionCopyCurrentDictionary() as? [String: Any] ?? [:]
    var r: [String: Any] = [
        "screen_locked": (session["CGSSessionScreenIsLocked"] as? Bool) ?? false,
        "on_console": (session[kCGSessionOnConsoleKey as String] as? Bool) ?? false,
    ]
    let root = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPMrootDomain"))
    if root != 0 {
        if let v = IORegistryEntryCreateCFProperty(root, "AppleClamshellState" as CFString, kCFAllocatorDefault, 0)?
            .takeRetainedValue() as? Bool
        {
            r["clamshell_closed"] = v
        }
        IOObjectRelease(root)
    }
    return r
}

func readEnrollment(_ path: String) throws -> Enrollment {
    let data = try Data(contentsOf: URL(fileURLWithPath: path))
    return try JSONDecoder().decode(Enrollment.self, from: data)
}

/// The readiness step (decision 5): can this helper ask at all? Every check
/// here runs BEFORE any sheet, so a fault here spends nothing.
func readiness(_ path: String, _ ctx: LAContext, lockCheck: Bool) -> (Enrollment, SecureEnclave.P256.Signing.PrivateKey)? {
    let session = sessionState()
    diag("session", session)
    if lockCheck, session["screen_locked"] as? Bool == true {
        out("failed session_locked")
        return nil
    }
    let enrollment: Enrollment
    do {
        enrollment = try readEnrollment(path)
    } catch {
        diag("enrollment_read_failed", ["chain": errorChain(error)])
        out("failed enrollment_unreadable")
        return nil
    }
    var laErr: NSError?
    let can = ctx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &laErr)
    let current = domainStateHash(ctx)
    diag(
        "can_evaluate",
        [
            "can": can, "la_code": laErr?.code ?? 0, "la_desc": laErr?.localizedDescription ?? "",
            "domain_state_now": current.map(hex) ?? "-",
            "domain_state_enrolled": enrollment.domain_state_hash_hex ?? "-",
        ])
    if !can {
        out("failed \(laKind(laErr?.code ?? 0))")
        return nil
    }
    if let enrolled = enrollment.domain_state_hash_hex, let current, hex(current) != enrolled {
        out("failed key_invalidated")
        return nil
    }
    guard let blob = Data(base64Encoded: enrollment.blob_b64) else {
        out("failed enrollment_malformed")
        return nil
    }
    do {
        let key = try SecureEnclave.P256.Signing.PrivateKey(
            dataRepresentation: blob, authenticationContext: ctx)
        guard hex(key.publicKey.x963Representation) == enrollment.public_key_x963_hex else {
            out("failed key_mismatch")
            return nil
        }
        diag("key_loaded")
        return (enrollment, key)
    } catch {
        diag("key_load_failed", ["chain": errorChain(error)])
        out("failed key_load")
        return nil
    }
}

func readLineStrict() -> String? {
    guard let line = readLine(strippingNewline: true) else { return nil }
    return line
}

func signOnce(
    _ key: SecureEnclave.P256.Signing.PrivateKey, _ request: Data, pub: String
) {
    diag("sign_start")
    do {
        let sig = try key.signature(for: request)
        diag("sign_end")
        let publicKey = try? P256.Signing.PublicKey(x963Representation: unhex(pub) ?? Data())
        diag("self_verify", ["valid": publicKey?.isValidSignature(sig, for: request) ?? false])
        out("ok \(hex(sig.rawRepresentation))")
    } catch {
        let (kind, declined) = classify(error)
        diag("sign_failed", ["chain": errorChain(error), "kind": kind])
        out(declined ? "declined" : "failed \(kind)")
    }
}

let args = CommandLine.arguments
guard args.count >= 3 else {
    FileHandle.standardError.write("usage: proxenos-approval enroll|sign|probe|selftest-sign <file> [flags]\n".data(using: .utf8)!)
    exit(64)
}
let cmd = args[1]
let path = args[2]
let flags = Set(args.dropFirst(3))

out(protocolVersion)
diag("start", ["cmd": cmd, "flags": Array(flags).sorted(), "signing": selfSigningInfo(), "pid": getpid()])

switch cmd {
case "enroll":
    let policy: SecAccessControlCreateFlags =
        flags.contains("--no-biometry")
        ? [.privateKeyUsage]
        : flags.contains("--any") ? [.privateKeyUsage, .biometryAny] : [.privateKeyUsage, .biometryCurrentSet]
    let ctx = LAContext()
    var laErr: NSError?
    diag("session", sessionState())
    let can = ctx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &laErr)
    diag("can_evaluate", ["can": can, "la_code": laErr?.code ?? 0, "la_desc": laErr?.localizedDescription ?? ""])
    var cfErr: Unmanaged<CFError>?
    guard
        let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, policy, &cfErr)
    else {
        diag("access_control_failed", ["err": String(describing: cfErr?.takeRetainedValue())])
        out("failed access_control")
        exit(0)
    }
    do {
        let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access)
        let formatter = ISO8601DateFormatter()
        let enrollment = Enrollment(
            format: 1, factor_kind: "macos_secure_enclave",
            policy: flags.contains("--no-biometry")
                ? "none_control" : flags.contains("--any") ? "biometry_any" : "biometry_current_set",
            public_key_x963_hex: hex(key.publicKey.x963Representation),
            blob_b64: key.dataRepresentation.base64EncodedString(),
            created_at: formatter.string(from: Date()),
            domain_state_hash_hex: domainStateHash(ctx).map(hex),
            build_stamp: buildStamp)
        let data = try JSONEncoder().encode(enrollment)
        let fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard fd >= 0 else {
            diag("enrollment_write_failed", ["errno": errno])
            out("failed enrollment_write")
            exit(0)
        }
        let n = data.withUnsafeBytes { write(fd, $0.baseAddress, data.count) }
        close(fd)
        guard n == data.count else {
            out("failed enrollment_write")
            exit(0)
        }
        diag("enrolled", ["blob_bytes": key.dataRepresentation.count])
        out("ok \(enrollment.public_key_x963_hex)")
    } catch {
        let (kind, _) = classify(error)
        diag("key_create_failed", ["chain": errorChain(error), "kind": kind])
        out("failed key_create_\(kind)")
    }

case "probe":
    let ctx = LAContext()
    if readiness(path, ctx, lockCheck: flags.contains("--lock-check")) != nil {
        out("ready")
    }

case "load":
    // The blob alone, with no biometry check first: is a failure the KEY's
    // (another Mac's Secure Enclave, an invalidated set) or the sensor's?
    let ctx = LAContext()
    ctx.interactionNotAllowed = true
    diag("session", sessionState())
    do {
        let enrollment = try readEnrollment(path)
        let key = try SecureEnclave.P256.Signing.PrivateKey(
            dataRepresentation: Data(base64Encoded: enrollment.blob_b64) ?? Data(), authenticationContext: ctx)
        diag("key_loaded", ["pub_matches": hex(key.publicKey.x963Representation) == enrollment.public_key_x963_hex])
        do {
            _ = try key.signature(for: Data("load-probe".utf8))
            out("ok signed_without_interaction")
        } catch {
            let (kind, _) = classify(error)
            diag("noninteractive_sign_failed", ["chain": errorChain(error), "kind": kind])
            out("ok loaded sign=\(kind)")
        }
    } catch {
        let (kind, _) = classify(error)
        diag("key_load_failed", ["chain": errorChain(error), "kind": kind])
        out("failed key_load \(kind)")
    }

case "sign", "selftest-sign":
    let ctx = LAContext()
    ctx.touchIDAuthenticationAllowableReuseDuration = 0
    if flags.contains("--no-fallback-title") { ctx.localizedFallbackTitle = "" }
    guard let (enrollment, loaded) = readiness(path, ctx, lockCheck: flags.contains("--lock-check")) else { exit(0) }
    let request: Data
    let reason: String
    if cmd == "selftest-sign" {
        request = Data("proxenos-approval-spike-selftest".utf8)
        reason = "proxenos-approval spike self-test"
    } else {
        out("ready")
        guard let reqLine = readLineStrict(), let req = unhex(reqLine), !req.isEmpty,
            let reasonLine = readLineStrict()
        else {
            diag("request_read_failed")
            out("failed bad_request")
            exit(0)
        }
        request = req
        reason = reasonLine
    }
    diag("request_read", ["request_bytes": request.count, "reason_chars": reason.count])
    ctx.localizedReason = reason
    var key = loaded
    if flags.contains("--reload") {
        let fresh = LAContext()
        fresh.touchIDAuthenticationAllowableReuseDuration = 0
        fresh.localizedReason = reason
        if flags.contains("--no-fallback-title") { fresh.localizedFallbackTitle = "" }
        guard let blob = Data(base64Encoded: enrollment.blob_b64),
            let k = try? SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: blob, authenticationContext: fresh)
        else {
            out("failed key_load")
            exit(0)
        }
        key = k
    }
    if flags.contains("--steal-focus") {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.activate(ignoringOtherApps: true)
        diag("activated", ["is_active": app.isActive])
    }
    if flags.contains("--evaluate") {
        var cfErr: Unmanaged<CFError>?
        let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage, .biometryCurrentSet], &cfErr)!
        final class Box: @unchecked Sendable { var error: Error? }
        let sem = DispatchSemaphore(value: 0)
        let box = Box()
        diag("evaluate_start")
        ctx.evaluateAccessControl(access, operation: .useKeySign, localizedReason: reason) { ok, err in
            box.error = ok ? nil : err
            sem.signal()
        }
        sem.wait()
        diag("evaluate_end", ["ok": box.error == nil])
        if let evalErr = box.error {
            let (kind, declined) = classify(evalErr)
            diag("evaluate_failed", ["chain": errorChain(evalErr), "kind": kind])
            out(declined ? "declined" : "failed \(kind)")
            exit(0)
        }
    }
    signOnce(key, request, pub: enrollment.public_key_x963_hex)

default:
    out("failed bad_command")
}
