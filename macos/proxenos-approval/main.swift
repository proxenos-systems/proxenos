// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// proxenos-approval — the runtime-approval factor's helper (gortyn/phase-6,
// P6-1; promoted from the gortyn/6.0 spike, spikes/touch-approval/), one binary
// for both Mac factor kinds (gortyn/phase-7, decision 3):
//
// - `macos_secure_enclave` (format 1): a P-256 key in this Mac's Secure
//   Enclave, behind Touch ID with the enrolled finger set
//   (`.biometryCurrentSet`: an added finger never inherits the power; no
//   passcode fallback).
// - `yubikey_piv` (format 2): slot 9c of a YubiKey, PIN ALWAYS + touch ALWAYS,
//   through CryptoTokenKit — macOS draws its own PIN dialog inside the one
//   signing call. The attestation decode and the low-S rule are the linked
//   Rust shim's, called only from FactorFFI.swift.
//
// proxd spawns `sign` once per ask; the file names its own kind. The operator
// runs `enroll` once per Mac (Touch ID; again after changing fingerprints) or
// once per token at each seat (YubiKey).
//
//   proxenos-approval enroll <factors-dir> [--replace]
//   proxenos-approval enroll --kind yubikey_piv <factors-dir> [--replace]
//       --serial <n> --attestation <leaf.der> --attestation-issuer <f9.der>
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
//
// The YubiKey mode's one-dialog rule (gortyn/phase-7, ruled (a) 2026-10-14):
// ONE `SecKeyCreateSignature` per ask, so one PIN dialog. CryptoTokenKit asks
// the PIN per operation (7.0 G9), and its dialog re-asks IN PLACE on a wrong
// PIN, up to the token's remaining tries: one ask can therefore spend every
// remaining try (G9 d2: three wrong entries in one call blocked the PIN). A
// touch that never comes ends the call; the helper then answers nothing and
// proxd's deadline ends the ask, never a second dialog.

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
/// An attestation leaf or its f9 issuer, as `enroll` reads it: the shim's own
/// decode cap (`proxenos_piv_attestation::MAX_ATTESTATION_DER_BYTES`).
let maxAttestationBytes = 16 * 1024
/// A CryptoTokenKit 6982 sooner than this after the signing call BEGAN is not
/// a touch expiry. The touch window opens only once the PIN dialog closes, so
/// a real expiry arrives no sooner than the window's length after the call
/// began, however fast the PIN was typed. Measured windows: 14.35 s on the
/// keyring key 31781758 (firmware 5.7.1, one CryptoTokenKit reading,
/// 2026-10-14); 14.45 s on 39070350 (5.8.0, CryptoTokenKit, 7.0 G9 b) and
/// 14.46–14.49 s there over PC/SC (7.0 G2). 12 s leaves ~2.35 s below the
/// shortest; ASSUMED, unmeasured: that no supported key or firmware (enroll
/// admits 5.3 and later) has a window shorter than 12 s — such a key's real
/// expiry would answer `helper_unavailable` at once, with no "no touch"
/// banner, spent either way. The floor catches an immediate 6982 whenever the
/// PIN took under 12 s (measured 4.9–10.8 s for a correct entry, M7.0's g2
/// records and G9; 4.9 s on 31781758). Linux's floor (`proxenos-factor`'s
/// `TOUCH_WINDOW_FLOOR`, 7 s, gortyn/7.2a) times the GENERAL AUTHENTICATE
/// alone, after the PIN; CryptoTokenKit shows the helper no such moment, so
/// the Mac counts from the call. Operator ruling 2026-10-14: 12 s.
let touchWindowFloor: Duration = .seconds(12)
/// The banner's second line, under the sheet: Apple's PIN dialog never says
/// the key must be touched after the PIN.
let touchCue = "Enter the PIN, then touch the YubiKey when it blinks."
/// The banner when the touch window ends with no touch.
let noTouchNotice = "No touch on the YubiKey: this request was not approved."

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

enum Kind: String, Error {
    case sessionLocked = "session_locked"
    case biometryUnavailable = "biometry_unavailable"
    case biometryNotEnrolled = "biometry_not_enrolled"
    case biometryLockedOut = "biometry_locked_out"
    case keyInvalidated = "key_invalidated"
    case notMatched = "not_matched"
    case helperUnavailable = "helper_unavailable"
    case tokenAbsent = "token_absent"
    case pinBlocked = "pin_blocked"
    // The raw reads' (7.2b): the Linux helper's strings for the same states.
    case tokenBusy = "token_busy"
    case smartcardUnavailable = "smartcard_unavailable"
    case pinWrong = "pin_wrong"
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

/// The format-1 file's bytes (read once by `sign`, `readBounded`), strictly.
func readEnrollment(_ data: Data?) -> Enrollment? {
    guard let data,
        let e = try? JSONDecoder().decode(Enrollment.self, from: data),
        e.format == 1, e.factor_kind == "macos_secure_enclave",
        e.policy == "biometry_current_set"
    else { return nil }
    return e
}

// MARK: - sign

/// A locked session passes every other check and then fails the sign at once,
/// with no sheet or dialog — so it is read first, from the session itself. No
/// session dictionary at all (no GUI session) cannot show one either. Both
/// kinds' first readiness check (the CryptoTokenKit dialog cannot draw on a
/// locked or absent session either).
func requireUnlockedSession() {
    guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
        (session["CGSSessionScreenIsLocked"] as? Bool) != true
    else { finish("failed \(Kind.sessionLocked.rawValue)") }
}

/// The four readiness checks, in order (decision 5, as measured at 6.0 G3):
/// the session's lock state, `canEvaluatePolicy`, the enrolled finger set, and
/// the blob's load. Everything here runs BEFORE any sheet.
func readiness(_ file: Data?, _ context: LAContext) -> SecureEnclave.P256.Signing.PrivateKey {
    // 1. The session (`requireUnlockedSession`).
    requireUnlockedSession()

    guard let enrollment = readEnrollment(file),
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

/// The file's own `format` picks the mode (review F5: `--kind` exists only on
/// `enroll`). The file is read ONCE, here, and both modes decode those bytes:
/// anything that is not a readable format-2 file takes the format-1 path,
/// which reports it exactly as before the YubiKey mode existed.
func sign(_ path: String) -> Never {
    struct FormatProbe: Decodable { var format: Int }
    let file = readBounded(path, maxEnrollmentBytes)
    if let file, (try? JSONDecoder().decode(FormatProbe.self, from: file))?.format == 2 {
        signYubikey(file)
    }
    signSecureEnclave(file)
}

func signSecureEnclave(_ file: Data?) -> Never {
    let context = LAContext()
    // Every ask is its own touch: no reuse window from an earlier unlock.
    context.touchIDAuthenticationAllowableReuseDuration = 0
    let key = readiness(file, context)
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
    let target = replace ? dir + "/." + (path as NSString).lastPathComponent + "." + UUID().uuidString : path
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

// MARK: - yubikey_piv (format 2)

/// Read at most `max` bytes of a file without following a link (`nil` when it
/// cannot be opened or is longer). Every factor file and DER input goes
/// through here.
func readBounded(_ path: String, _ max: Int) -> Data? {
    let fd = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { return nil }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    guard let data = try? handle.read(upToCount: max + 1), data.count <= max else { return nil }
    return data
}

/// The `yubikey_piv` object of a format-2 file (crates/proxenos-daemon/src/
/// approval/enrollment.rs `YubikeyPivFields`).
struct YubikeyPivFields: Codable {
    var serial: UInt32
    var slot: String
    var firmware: String
    var attestation_der_hex: String
    var attestation_issuer_der_hex: String
}

/// Format 2 (`EnrollmentFileV2`): its own shape, so format 1's fields stay
/// required for format 1 — a format-1 file without `blob_hex` still finishes
/// `helper_unavailable`.
struct EnrollmentV2: Codable {
    var format: Int
    var factor_kind: String
    var policy: String
    var public_key_sec1_hex: String
    var created_at: String
    var yubikey_piv: YubikeyPivFields
}

func readEnrollmentV2(_ data: Data) -> EnrollmentV2? {
    guard let e = try? JSONDecoder().decode(EnrollmentV2.self, from: data),
        e.format == 2, e.factor_kind == "yubikey_piv", e.policy == "pin_touch",
        e.yubikey_piv.slot == "9c"
    else { return nil }
    return e
}

/// The CryptoTokenKit key whose public key is `publicKey`, among the token keys
/// the system exposes. Matched by key, not by `kSecAttrTokenID`: CTK names a
/// PIV token by its CHUID's GUID, not the serial (7.0 G4), and format 2 carries
/// no token id. The raw read before it (`cardNotReady`) has already told an
/// unplugged token from a regenerated 9c; a key CTK does not show after that
/// read still answers `token_absent`, before `ready`, nothing spent.
///
/// A key found through `context` carries it into `SecKeyCreateSignature`, and
/// Apple's PIN dialog then shows the context's `localizedReason`, even one set
/// after this lookup (measured 2026-10-14 from a LaunchAgent, keyring key
/// 31781758: "<binary> is trying to <reason>."). Without one the dialog names
/// no request.
enum TokenKey {
    case found(SecKey)
    case absent
    case failed
}

func tokenKey(_ publicKey: Data, boundTo context: LAContext?) -> TokenKey {
    var query: [String: Any] = [
        kSecClass as String: kSecClassKey,
        kSecAttrAccessGroup as String: kSecAttrAccessGroupToken,
        kSecAttrKeyClass as String: kSecAttrKeyClassPrivate,
        kSecReturnRef as String: true,
        kSecReturnAttributes as String: true,
        kSecMatchLimit as String: kSecMatchLimitAll,
    ]
    if let context { query[kSecUseAuthenticationContext as String] = context }
    var result: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &result)
    if status == errSecItemNotFound { return .absent }
    guard status == errSecSuccess, let items = result as? [[String: Any]] else { return .failed }
    for item in items {
        guard let ref = item[kSecValueRef as String] else { continue }
        let key = ref as! SecKey  // a CF type: the cast cannot fail
        if let pub = SecKeyCopyPublicKey(key),
            let sec1 = SecKeyCopyExternalRepresentation(pub, nil) as Data?, sec1 == publicKey
        {
            return .found(key)
        }
    }
    return .absent
}

/// How the one `SecKeyCreateSignature` ended, walked down the NSError chain
/// (7.0 G9, measured from a LaunchAgent-spawned helper). Touch ID's `classify`
/// stays its own: there, CryptoTokenKit −3 means the finger set changed.
enum TokenOutcome {
    case declined
    case failed(Kind)
    case touchExpired
    /// CryptoTokenKit −5, "PIN verification failed, PIN blocked": which of
    /// `pin_wrong` and `pin_blocked` it was is the caller's raw read
    /// (`pinFailure`), made after the call returned.
    case pinFailed
}

func classifyToken(_ error: Error, after elapsed: Duration) -> TokenOutcome {
    var current: NSError? = error as NSError
    var depth = 0
    while let e = current, depth < 6 {
        switch e.domain {
        case LAErrorDomain:
            // −2: Cancel at the PIN dialog ("Authentication canceled.").
            return e.code == LAError.userCancel.rawValue ? .declined : .failed(.helperUnavailable)
        case NSOSStatusErrorDomain where e.code == Int(errSecUserCanceled):
            return .declined
        // −25308: the session locked in the gap after readiness.
        case NSOSStatusErrorDomain where e.code == Int(errSecInteractionNotAllowed):
            return .failed(.sessionLocked)
        case "CryptoTokenKit":
            switch e.code {
            // −5 "PIN verification failed, PIN blocked": the dialog re-asked in
            // place until the last try was spent (G9 d2, PIN 0/3 after). A −5
            // without the block is unmeasured, so the caller reads the
            // retries (#644's review, F2).
            case -5: return .pinFailed
            // −3 "SmartCard returned error 6982": the touch window ended inside
            // the call (G9 b, measured in English: 21.06 s into the call,
            // ~14.5 s after the PIN) — and only past `touchWindowFloor`,
            // counted from the call's start: a 6982 sooner than that cannot be
            // an expired window, so it answers `helper_unavailable` at once. ASSUMED, unmeasured:
            // that −3 also carries other status words (so the arm needs 6982
            // itself), and that the word stays in the text as hex digits in
            // every localization — a text without it answers
            // `helper_unavailable` at once, spent either way.
            case -3 where e.localizedDescription.contains("6982") && elapsed >= touchWindowFloor:
                return .touchExpired
            default: return .failed(.helperUnavailable)
            }
        default:
            current = e.userInfo[NSUnderlyingErrorKey] as? NSError
            depth += 1
        }
    }
    return .failed(.helperUnavailable)
}

/// The touch never came. A second call would raise a second PIN dialog (G9 b),
/// which the one-dialog rule forbids, and no `factor_failure` names a withheld
/// touch — so the helper answers nothing and proxd's deadline ends the ask
/// (`approval_timeout`, spent, as on Linux and as Touch ID's unanswered
/// sheet). The call has returned, so nothing holds the card while this waits.
func waitForTheDeadline() -> Never {
    while true { pause() }
}

/// The banner (decision 9): Notification Center, title "Proxenos", carrying the
/// sheet line (with `touchCue` as its subtitle), posted BEFORE the signing call
/// so it lands with the PIN dialog; and `noTouchNotice` when the touch window
/// ends, so the human learns at once that nothing was approved.
/// A bare binary cannot post through `UNUserNotificationCenter` (it aborts:
/// "bundleProxyForCurrentProcess is nil", 7.0 G9), so `osascript` posts it
/// (shown under Script Editor's icon). Each line is an ARGUMENT, never script
/// text, so no sheet can be read as AppleScript; `--` ends osascript's options.
/// Waited at most 1 s (G9 measured 102 ms); a failure is silent — the helper
/// writes nothing to stderr and the protocol has no warning line — and never
/// refuses the ask.
func postBanner(_ text: String, subtitle: String = "") {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
    p.arguments = [
        "-e", "on run argv",
        "-e",
        "display notification (item 1 of argv) with title \"Proxenos\" subtitle (item 2 of argv)",
        "-e", "end run", "--", text, subtitle,
    ]
    p.standardInput = FileHandle.nullDevice
    p.standardOutput = FileHandle.nullDevice
    p.standardError = FileHandle.nullDevice
    guard (try? p.run()) != nil else { return }
    let deadline = Date().addingTimeInterval(1)
    while p.isRunning && Date() < deadline { usleep(10_000) }
}

/// Format 2's readiness, in order, all BEFORE `ready` (a fault here spends
/// nothing): the session, the file, the token read raw (the Linux helper's
/// steps 2–6: the serial present, not held, its 9c key the enrolled one, PIN
/// retries left — D1, 7.2b), then the enrolled key among CryptoTokenKit's,
/// found through `context` so the sheet can reach the PIN dialog. The raw read
/// is over before the CryptoTokenKit lookup starts.
func yubikeyReadiness(_ file: Data, _ context: LAContext) -> (SecKey, UInt32) {
    requireUnlockedSession()
    guard let enrollment = readEnrollmentV2(file),
        let publicKey = unhex(enrollment.public_key_sec1_hex), publicKey.count == 65
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }
    let serial = enrollment.yubikey_piv.serial
    if let kind = cardNotReady(serial: serial, key: publicKey) { finish("failed \(kind.rawValue)") }
    switch tokenKey(publicKey, boundTo: context) {
    case .found(let key): return (key, serial)
    case .absent: finish("failed \(Kind.tokenAbsent.rawValue)")
    case .failed: finish("failed \(Kind.helperUnavailable.rawValue)")
    }
}

/// After CryptoTokenKit's −5, with the call returned (never during it: G4),
/// the token's retries read raw: none left is `pin_blocked`, any left
/// `pin_wrong` (#644's review, F2). A count that cannot be read keeps
/// CryptoTokenKit's own words, `pin_blocked`; the next ask's readiness reads
/// it again before `ready`.
func pinFailure(serial: UInt32) -> Kind {
    switch cardPinRetries(serial: serial) {
    case .success(0), .failure: return .pinBlocked
    case .success: return .pinWrong
    }
}

func signYubikey(_ file: Data) -> Never {
    let context = LAContext()
    let (key, serial) = yubikeyReadiness(file, context)
    out("ready")

    guard let requestLine = readLine(strippingNewline: true),
        let request = unhex(requestLine), !request.isEmpty, request.count <= maxRequestBytes,
        let sheet = readLine(strippingNewline: true), !sheet.isEmpty,
        sheet.utf8.count <= maxSheetBytes,
        !sheet.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
    else { finish("failed \(Kind.helperUnavailable.rawValue)") }

    postBanner(sheet, subtitle: touchCue)
    // The PIN dialog reads "proxenos-approval is trying to <sheet>.", as the
    // Touch ID sheet does: each ask's dialog names its own request, so an ask
    // for another action never looks like the one just approved. An ask for
    // the SAME action reads the same, as on every platform: the sheet holds
    // nothing per-ask.
    context.localizedReason = sheet
    // proxd verifies ECDSA over SHA-256(request): the token signs the digest.
    let digest = Data(SHA256.hash(data: request))
    var cfError: Unmanaged<CFError>?
    // Monotonic, counting through sleep: a wall-clock step mid-call never
    // moves an expiry across the floor.
    let started = ContinuousClock.now
    guard
        let der = SecKeyCreateSignature(
            key, .ecdsaSignatureDigestX962SHA256, digest as CFData, &cfError) as Data?
    else {
        let error: Error = cfError?.takeRetainedValue() ?? NSError(domain: "", code: 0)
        switch classifyToken(error, after: ContinuousClock.now - started) {
        case .declined: finish("declined")
        case .failed(let kind): finish("failed \(kind.rawValue)")
        case .pinFailed: finish("failed \(pinFailure(serial: serial).rawValue)")
        case .touchExpired:
            postBanner(noTouchNotice)
            waitForTheDeadline()
        }
    }
    guard let signature = lowS(der) else { finish("failed \(Kind.helperUnavailable.rawValue)") }
    finish("ok \(hex(signature))")
}

/// `enroll --kind yubikey_piv`'s arguments: the factors dir, `--replace`, and
/// the three inputs, each exactly once. Anything else is a usage error.
func enrollYubikeyCommand(_ args: [String]) -> Never {
    // The kind is the first argument after `--kind`; only this one has a mode.
    guard args.first == "yubikey_piv" else { usage() }
    var dir: String?
    var replace = false
    var options: [String: String] = [:]
    var i = 1
    while i < args.count {
        let a = args[i]
        switch a {
        case "--replace" where !replace:
            replace = true
        case "--serial", "--attestation", "--attestation-issuer":
            guard options[a] == nil, i + 1 < args.count else { usage() }
            options[a] = args[i + 1]
            i += 1
        case _ where !a.hasPrefix("-") && dir == nil:
            dir = a
        default:
            usage()
        }
        i += 1
    }
    guard let dir,
        let serialText = options["--serial"], !serialText.isEmpty,
        serialText.utf8.allSatisfy({ (UInt8(ascii: "0")...UInt8(ascii: "9")).contains($0) }),
        let serial = UInt32(serialText),
        let leafPath = options["--attestation"], let issuerPath = options["--attestation-issuer"]
    else { usage() }
    enrollYubikey(dir, replace: replace, serial: serial, leafPath: leafPath, issuerPath: issuerPath)
}

func usage() -> Never {
    out("failed usage")
    exit(64)
}

/// Enroll slot 9c of the YubiKey with serial `serial`: decode the LEAF through
/// the shim (decision 18; the f9 issuer is stored as given, its fields never
/// read, once the shim finds it ONE DER certificate) and refuse BEFORE
/// writing — a slot policy other than PIN ALWAYS + touch ALWAYS,
/// firmware older than 5.3, a slot other than 9c, a serial other than
/// `--serial`; then the token itself, read raw (the Linux helper's
/// cross-check: slot 9c's metadata and GET SERIAL agree with the leaf) and
/// its PIN with retries left; then CryptoTokenKit's key must be the attested
/// one, and one PIN + touch signature proves it before the file is written.
func enrollYubikey(
    _ dir: String, replace: Bool, serial: UInt32, leafPath: String, issuerPath: String
) -> Never {
    let path = dir + "/yubikey_piv-\(serial)-9c.json"
    var existing = stat()
    if lstat(path, &existing) == 0 && !replace { finish("failed exists") }

    guard let leaf = readBounded(leafPath, maxAttestationBytes), !leaf.isEmpty else {
        finish("failed attestation_unreadable")
    }
    guard let issuer = readBounded(issuerPath, maxAttestationBytes), !issuer.isEmpty else {
        finish("failed attestation_issuer_unreadable")
    }
    let attested: LeafAttestation
    switch decodeLeaf(leaf) {
    case .success(let a): attested = a
    case .failure(let refusal): finish("failed \(refusal.rawValue)")
    }
    guard attested.serial == serial else { finish("failed serial_mismatch") }
    // ykman writes PEM unless told `-F der`: a PEM issuer would otherwise be
    // stored unchecked, since proxd reads the field only as hex (7.2b).
    guard issuerIsOneCertificate(issuer) else { finish("failed attestation_issuer_malformed") }

    // The GET METADATA / GET SERIAL cross-check (decision 3, run by default on
    // G4's pass; D1 ruled B-Rust): the shared crate's, over PCSC.framework,
    // before CryptoTokenKit's call. Then sign's step 6, so a blocked PIN
    // refuses with nothing typed (the Linux enroll's #647 F5).
    if let refusal = crossCheck(serial: serial, attested: attested) { finish("failed \(refusal)") }
    switch cardPinRetries(serial: serial) {
    case .success(0): finish("failed \(Kind.pinBlocked.rawValue)")
    case .success: break
    case .failure(let kind): finish("failed \(kind.rawValue)")
    }

    let key: SecKey
    // No context: the operator ran `enroll` and its dialog stays Apple's.
    switch tokenKey(attested.publicKey, boundTo: nil) {
    case .found(let k): key = k
    case .absent: finish("failed \(Kind.tokenAbsent.rawValue)")
    case .failed: finish("failed \(Kind.helperUnavailable.rawValue)")
    }

    // One PIN + touch signature over a fresh challenge, verified against the
    // ATTESTED key: the token holds the key the leaf names.
    var challenge = [UInt8](repeating: 0, count: 32)
    guard SecRandomCopyBytes(kSecRandomDefault, challenge.count, &challenge) == errSecSuccess else {
        finish("failed \(Kind.helperUnavailable.rawValue)")
    }
    let digest = SHA256.hash(data: challenge)
    var cfError: Unmanaged<CFError>?
    // Monotonic, counting through sleep: a wall-clock step mid-call never
    // moves an expiry across the floor.
    let started = ContinuousClock.now
    guard
        let der = SecKeyCreateSignature(
            key, .ecdsaSignatureDigestX962SHA256, Data(digest) as CFData, &cfError) as Data?
    else {
        let error: Error = cfError?.takeRetainedValue() ?? NSError(domain: "", code: 0)
        switch classifyToken(error, after: ContinuousClock.now - started) {
        case .declined: finish("failed declined")
        case .failed(let kind): finish("failed \(kind.rawValue)")
        case .pinFailed: finish("failed \(pinFailure(serial: serial).rawValue)")
        case .touchExpired: finish("failed touch_timeout")
        }
    }
    guard let raw = lowS(der),
        let signature = try? P256.Signing.ECDSASignature(rawRepresentation: raw),
        let publicKey = try? P256.Signing.PublicKey(x963Representation: attested.publicKey),
        publicKey.isValidSignature(signature, for: digest)
    else { finish("failed signature_invalid") }

    let enrollment = EnrollmentV2(
        format: 2, factor_kind: "yubikey_piv", policy: "pin_touch",
        public_key_sec1_hex: hex(attested.publicKey),
        created_at: ISO8601DateFormatter().string(from: Date()),
        yubikey_piv: YubikeyPivFields(
            serial: attested.serial, slot: "9c", firmware: attested.firmware,
            attestation_der_hex: hex(leaf), attestation_issuer_der_hex: hex(issuer)))
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    guard let data = try? encoder.encode(enrollment) else { finish("failed write") }
    // proxd reads at most this much; a larger file would never be read back.
    guard data.count <= maxEnrollmentBytes else { finish("failed attestation_too_large") }
    guard
        (try? FileManager.default.createDirectory(
            atPath: dir, withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700])) != nil,
        writeEnrollment(data, to: path, replace: replace, in: dir)
    else { finish("failed write") }
    finish("ok \(path) \(fingerprint(attested.publicKey))")
}

// MARK: - main

out(protocolVersion)
let args = Array(CommandLine.arguments.dropFirst())
switch (args.first, args.count) {
case ("sign", 2):
    sign(args[1])
// Before the positional forms, so `enroll --kind --replace` is a usage error,
// never a Touch ID enroll into a directory named "--kind".
case ("enroll", _) where args.count > 1 && args[1] == "--kind":
    enrollYubikeyCommand(Array(args.dropFirst(2)))
case ("enroll", 2):
    enroll(args[1], replace: false)
case ("enroll", 3) where args[2] == "--replace":
    enroll(args[1], replace: true)
default:
    out("failed usage")
    exit(64)
}
