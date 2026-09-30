// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// proxenos-approval — the runtime-approval factor's helper (gortyn/phase-6,
// P6-1; promoted from the gortyn/6.0 spike, spikes/touch-approval/).
//
// A P-256 key in this Mac's Secure Enclave, behind Touch ID with the enrolled
// finger set (`.biometryCurrentSet`: an added finger never inherits the power;
// no passcode fallback). proxd spawns `sign` once per ask; the operator runs
// `enroll` once per Mac (and again after changing fingerprints).
//
//   proxenos-approval enroll <factors-dir> [--replace]
//   proxenos-approval sign <factor-file>
//
// The protocol is lines on stdout; NOTHING is written to stderr (P6-1). The
// first line is always the version. One operation per process, no network,
// no retry.
//
// sign:   proxenos-approval/1
//         ready | failed <kind>              (the four readiness checks, before
//                                             proxd sends anything: a fault
//                                             here spends nothing)
//   stdin: <request, lowercase hex>
//          <sheet text, one UTF-8 line>
//         ok <r‖s, 128 lowercase hex> | declined | failed <kind>
//
// enroll: proxenos-approval/1
//         ok <file> <factor fingerprint> | failed <reason>
//
// <kind> is proxd's closed `factor_failure` set (proxenos_grants::approval::
// FactorFailure) minus `signature_invalid`, which only proxd may author. An
// error no row names is `helper_unavailable`, never a new free-text value.

import CoreGraphics
import CryptoKit
import Foundation
import LocalAuthentication
import Security

let protocolVersion = "proxenos-approval/1"
let factorFileName = "macos_secure_enclave.json"
let maxRequestBytes = 1024
let maxSheetBytes = 2048
let maxEnrollmentBytes = 16 * 1024

func out(_ line: String) {
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
}

/// Answer and end the process. Every path out of `sign` and `enroll` is one
/// protocol line, then exit 0 — a crash or a kill is proxd's to classify.
func finish(_ line: String) -> Never {
    out(line)
    exit(0)
}

// MARK: - The failure kinds

enum Kind: String {
    case sessionLocked = "session_locked"
    case biometryUnavailable = "biometry_unavailable"
    case biometryNotEnrolled = "biometry_not_enrolled"
    case biometryLockedOut = "biometry_locked_out"
    case keyInvalidated = "key_invalidated"
    case notMatched = "not_matched"
    case helperUnavailable = "helper_unavailable"
}

/// LocalAuthentication's answer to "can biometry be evaluated", and the same
/// codes when a sign fails at the Enclave's evaluation (6.0, G3, measured on
/// mac-dev and fulla).
func kind(laCode code: Int) -> Kind {
    switch code {
    case LAError.biometryNotAvailable.rawValue,  // -6
        LAError.systemCancel.rawValue,  // -4: the lid closed (subcode 10)
        LAError.passcodeNotSet.rawValue:  // -5: no biometry without a passcode
        return .biometryUnavailable
    case -12, -13:  // biometryNotPaired / biometryDisconnected: no sensor (fulla)
        return .biometryUnavailable
    case LAError.biometryNotEnrolled.rawValue: return .biometryNotEnrolled  // -7
    case LAError.biometryLockout.rawValue: return .biometryLockedOut  // -8
    case LAError.authenticationFailed.rawValue: return .notMatched  // -1: the retry limit
    default: return .helperUnavailable
    }
}

/// The outcome of a failed sign, walked down the NSError chain (CryptoKit wraps
/// the underlying LocalAuthentication, OSStatus or CryptoTokenKit error).
/// `nil` means declined.
func classify(_ error: Error) -> Kind? {
    var current: NSError? = error as NSError
    var depth = 0
    while let e = current, depth < 6 {
        switch e.domain {
        case LAErrorDomain:
            if e.code == LAError.userCancel.rawValue { return nil }  // -2: Cancel or Escape
            return kind(laCode: e.code)
        case NSOSStatusErrorDomain:
            if e.code == Int(errSecUserCanceled) { return nil }
            // -25308: the session locked in the gap after readiness.
            if e.code == Int(errSecInteractionNotAllowed) { return .sessionLocked }
            return .helperUnavailable
        case "CryptoTokenKit":
            // -3: the enrolled set changed (or another Mac's blob).
            return e.code == -3 ? .keyInvalidated : .helperUnavailable
        default:
            current = e.userInfo[NSUnderlyingErrorKey] as? NSError
            depth += 1
        }
    }
    return .helperUnavailable
}

// MARK: - Hex and the enrollment file

func hex(_ bytes: some Sequence<UInt8>) -> String {
    let digits = Array("0123456789abcdef".utf8)
    var out = [UInt8]()
    for b in bytes {
        out.append(digits[Int(b >> 4)])
        out.append(digits[Int(b & 0x0f)])
    }
    return String(decoding: out, as: UTF8.self)
}

/// Strict lowercase hex, the daemon's `decode_lower_hex` twin.
func unhex(_ s: String) -> Data? {
    let chars = Array(s.utf8)
    guard chars.count % 2 == 0 else { return nil }
    func nibble(_ c: UInt8) -> UInt8? {
        switch c {
        case UInt8(ascii: "0")...UInt8(ascii: "9"): return c - UInt8(ascii: "0")
        case UInt8(ascii: "a")...UInt8(ascii: "f"): return c - UInt8(ascii: "a") + 10
        default: return nil
        }
    }
    var data = Data(capacity: chars.count / 2)
    var i = 0
    while i < chars.count {
        guard let hi = nibble(chars[i]), let lo = nibble(chars[i + 1]) else { return nil }
        data.append(hi << 4 | lo)
        i += 2
    }
    return data
}

/// The file `enroll` writes and proxd reads (crates/proxenos-daemon/src/
/// approval/enrollment.rs): every field required, format 1.
struct Enrollment: Codable {
    var format: Int
    var factor_kind: String
    var policy: String
    var public_key_sec1_hex: String
    var blob_hex: String
    var domain_state_hash_hex: String
    var created_at: String
}

func domainStateHash(_ context: LAContext) -> Data? {
    if #available(macOS 15.0, *) {
        return context.domainState.biometry.stateHash
    }
    return context.evaluatedPolicyDomainState
}

/// The factor's display fingerprint, proxd's `FactorPublicKey::fingerprint`.
func fingerprint(_ sec1: Data) -> String {
    "sha256:" + hex(SHA256.hash(data: sec1))
}

/// Read the enrollment file without following a link, bounded.
func readEnrollment(_ path: String) -> Enrollment? {
    let fd = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { return nil }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    guard let data = try? handle.read(upToCount: maxEnrollmentBytes + 1),
        data.count <= maxEnrollmentBytes,
        let e = try? JSONDecoder().decode(Enrollment.self, from: data),
        e.format == 1, e.factor_kind == "macos_secure_enclave",
        e.policy == "biometry_current_set"
    else { return nil }
    return e
}

// MARK: - sign

/// The four readiness checks, in order (decision 5, as measured at 6.0 G3):
/// the session's lock state, `canEvaluatePolicy`, the enrolled finger set, and
/// the blob's load. Everything here runs BEFORE any sheet.
func readiness(_ path: String, _ context: LAContext) -> SecureEnclave.P256.Signing.PrivateKey {
    // 1. A locked session passes every other check and then fails the sign at
    //    once, with no sheet — so it is read here, from the session itself. No
    //    session dictionary at all (no GUI session) cannot show a sheet either.
    guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
        (session["CGSSessionScreenIsLocked"] as? Bool) != true
    else { finish("failed \(Kind.sessionLocked.rawValue)") }

    guard let enrollment = readEnrollment(path),
        let publicKey = unhex(enrollment.public_key_sec1_hex),
        let blob = unhex(enrollment.blob_hex), !blob.isEmpty,
        let enrolledHash = unhex(enrollment.domain_state_hash_hex)
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }

    // 2. The lid closed, no sensor, no finger, a lockout.
    var laError: NSError?
    guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &laError) else {
        finish("failed \(kind(laCode: laError?.code ?? 0).rawValue)")
    }

    // 3. The finger set: the hash is salted by the code identifier, which every
    //    channel pins to `proxenos-approval` (P6-6).
    guard let currentHash = domainStateHash(context), currentHash == enrolledHash else {
        finish("failed \(Kind.keyInvalidated.rawValue)")
    }

    // 4. The blob, on the SAME context the reason is later set on (6.0 G1: the
    //    reason shows without a reload).
    guard
        let key = try? SecureEnclave.P256.Signing.PrivateKey(
            dataRepresentation: blob, authenticationContext: context),
        key.publicKey.x963Representation == publicKey
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }
    return key
}

func sign(_ path: String) -> Never {
    let context = LAContext()
    // Every ask is its own touch: no reuse window from an earlier unlock.
    context.touchIDAuthenticationAllowableReuseDuration = 0
    let key = readiness(path, context)
    out("ready")

    guard let requestLine = readLine(strippingNewline: true),
        let request = unhex(requestLine), !request.isEmpty, request.count <= maxRequestBytes,
        let sheet = readLine(strippingNewline: true), !sheet.isEmpty,
        sheet.utf8.count <= maxSheetBytes,
        !sheet.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }

    // The sheet reads "proxenos-approval is trying to <sheet>." — macOS adds the
    // name and the final period.
    context.localizedReason = sheet
    do {
        let signature = try key.signature(for: request)
        finish("ok \(hex(signature.rawRepresentation))")
    } catch {
        guard let failure = classify(error) else { finish("declined") }
        finish("failed \(failure.rawValue)")
    }
}

// MARK: - enroll

/// Write `data` as a new 0600 file: never following a link, never replacing an
/// existing name unless asked, and replacing atomically when asked.
func writeEnrollment(_ data: Data, to path: String, replace: Bool, in dir: String) -> Bool {
    let target = replace ? dir + "/." + factorFileName + "." + UUID().uuidString : path
    let fd = open(target, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
    guard fd >= 0 else { return false }
    let written = data.withUnsafeBytes { write(fd, $0.baseAddress, data.count) }
    let synced = fsync(fd) == 0
    close(fd)
    guard written == data.count, synced else {
        unlink(target)
        return false
    }
    if replace {
        guard rename(target, path) == 0 else {
            unlink(target)
            return false
        }
    }
    return true
}

func enroll(_ dir: String, replace: Bool) -> Never {
    let path = dir + "/" + factorFileName
    var existing = stat()
    if lstat(path, &existing) == 0 && !replace { finish("failed exists") }

    let context = LAContext()
    var laError: NSError?
    guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &laError) else {
        finish("failed \(kind(laCode: laError?.code ?? 0).rawValue)")
    }
    guard let hash = domainStateHash(context) else { finish("failed \(Kind.helperUnavailable.rawValue)") }

    var cfError: Unmanaged<CFError>?
    guard
        let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .biometryCurrentSet], &cfError)
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }

    let key: SecureEnclave.P256.Signing.PrivateKey
    do {
        key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access)
    } catch {
        finish("failed \((classify(error) ?? .helperUnavailable).rawValue)")
    }

    let publicKey = key.publicKey.x963Representation
    let enrollment = Enrollment(
        format: 1, factor_kind: "macos_secure_enclave", policy: "biometry_current_set",
        public_key_sec1_hex: hex(publicKey), blob_hex: hex(key.dataRepresentation),
        domain_state_hash_hex: hex(hash),
        created_at: ISO8601DateFormatter().string(from: Date()))
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    guard let data = try? encoder.encode(enrollment),
        (try? FileManager.default.createDirectory(
            atPath: dir, withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700])) != nil,
        writeEnrollment(data, to: path, replace: replace, in: dir)
    else { finish("failed write") }
    finish("ok \(path) \(fingerprint(publicKey))")
}

// MARK: - main

out(protocolVersion)
let args = Array(CommandLine.arguments.dropFirst())
switch (args.first, args.count) {
case ("sign", 2):
    sign(args[1])
case ("enroll", 2):
    enroll(args[1], replace: false)
case ("enroll", 3) where args[2] == "--replace":
    enroll(args[1], replace: true)
default:
    out("failed usage")
    exit(64)
}
