// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// piv-spike-ctk — the gortyn/7.0 spike's macOS instrument: the YubiKey's slot
// 9c through CryptoTokenKit's built-in PIV token (the Mac mode's stack, 7.2b),
// and raw PC/SC beside it in the SAME process (G4).
//
//   piv-spike-ctk probe  --serial <n> [--enrolled <file>]
//   piv-spike-ctk sign   --serial <n> --enrolled <file> --log <jsonl>
//                        [--count 2] [--second-call] [--banner osascript|un]
//   piv-spike-ctk coexist --serial <n> --enrolled <file> --log <jsonl>
//                        --phase idle|inflight|after|postselect
//   piv-spike-ctk banner --via un|osascript <text>
//
// Serial pinning: the CryptoTokenKit key is chosen by the ENROLLED PUBLIC KEY
// (the file's serial must equal --serial; CTK's token id does not carry the
// serial), and every raw PC/SC probe reads GET SERIAL and drops a non-matching
// reader before anything else. Nothing here VERIFYs a PIN itself: the PIN
// dialog is the OS's (CTK's), raised ONLY for 39070350 (`sign` and
// `coexist` refuse every other serial by a literal), and the raw probe reads
// the retry counter with GET METADATA 80, never an INS 20.
//
// `sign` speaks proxenos-approval/1 on stdout; everything measured goes to
// --log as JSON lines (raw NSError domain/code, timings, the DER).

import CoreGraphics
import CryptoKit
import CryptoTokenKit
import Foundation
import Security
import UserNotifications

let t0 = Date()
var logHandle: FileHandle?

func arg(_ name: String) -> String? {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: "--" + name), i + 1 < a.count else { return nil }
    return a[i + 1]
}
func flag(_ name: String) -> Bool { CommandLine.arguments.contains("--" + name) }

func emit(_ obj: [String: Any]) {
    var o = obj
    o["t_ms"] = Int(Date().timeIntervalSince(t0) * 1000)
    o["epoch_ms"] = Int64(Date().timeIntervalSince1970 * 1000)
    guard let d = try? JSONSerialization.data(withJSONObject: o, options: [.sortedKeys]) else { return }
    if let h = logHandle {
        // Two processes (sign and its banner child) append to one file.
        h.seekToEndOfFile()
        h.write(d)
        h.write(Data("\n".utf8))
    } else {
        FileHandle.standardError.write(d + Data("\n".utf8))
    }
}
func out(_ line: String) { FileHandle.standardOutput.write(Data((line + "\n").utf8)) }
func die(_ msg: String) -> Never {
    FileHandle.standardError.write(Data("piv-spike-ctk: \(msg)\n".utf8))
    exit(64)
}
func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }
func unhex(_ s: String) -> Data? {
    var d = Data()
    var i = s.startIndex
    while i < s.endIndex {
        guard let j = s.index(i, offsetBy: 2, limitedBy: s.endIndex), let b = UInt8(s[i..<j], radix: 16) else {
            return nil
        }
        d.append(b)
        i = j
    }
    return d
}

// MARK: - the log (opened first: `banner`'s child writes to it too)

if let p = arg("log") {
    // Append, never truncate: `parent --n N` spawns one `sign` per ask with the
    // same --log, and every ask's lines are the transcript.
    if !FileManager.default.fileExists(atPath: p) { FileManager.default.createFile(atPath: p, contents: nil) }
    logHandle = FileHandle(forWritingAtPath: p)
}

// MARK: - pinning

guard let serialArg = arg("serial") ?? ProcessInfo.processInfo.environment["PROXENOS_PIV_SERIAL"],
    let pinnedSerial = UInt32(serialArg)
else {
    if CommandLine.arguments.dropFirst().first == "banner" { pinnedSerialless() } else {
        die("refusing to start: no --serial (or PROXENOS_PIV_SERIAL); every token touch is serial-pinned")
    }
}
func pinnedSerialless() -> Never {
    // `banner` touches no token; it still runs only by name.
    banner(via: arg("via") ?? "osascript", text: CommandLine.arguments.last ?? "")
    exit(0)
}


func enrolledKey() -> Data? {
    guard let path = arg("enrolled"), let data = FileManager.default.contents(atPath: path),
        let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
        let pk = obj["public_key_sec1_hex"] as? String,
        let yk = obj["yubikey_piv"] as? [String: Any], let s = yk["serial"] as? Int
    else { return nil }
    guard UInt32(s) == pinnedSerial else { die("the enrollment file's serial \(s) is not --serial \(pinnedSerial)") }
    return unhex(pk)
}

// MARK: - CryptoTokenKit

struct TokenKey {
    let key: SecKey
    let publicKey: Data
    let tokenID: String
    let label: String
}

func tokenKeys() -> [TokenKey] {
    let q: [String: Any] = [
        kSecClass as String: kSecClassKey,
        kSecAttrAccessGroup as String: kSecAttrAccessGroupToken,
        kSecAttrKeyClass as String: kSecAttrKeyClassPrivate,
        kSecReturnRef as String: true,
        kSecReturnAttributes as String: true,
        kSecMatchLimit as String: kSecMatchLimitAll,
    ]
    var res: CFTypeRef?
    let st = SecItemCopyMatching(q as CFDictionary, &res)
    emit(["ev": "ctk.query", "status": Int(st)])
    guard st == errSecSuccess, let items = res as? [[String: Any]] else { return [] }
    return items.compactMap { item in
        guard let ref = item[kSecValueRef as String] else { return nil }
        let key = ref as! SecKey
        guard let pub = SecKeyCopyPublicKey(key), let ext = SecKeyCopyExternalRepresentation(pub, nil) as Data?
        else { return nil }
        return TokenKey(
            key: key, publicKey: ext, tokenID: item[kSecAttrTokenID as String] as? String ?? "?",
            label: item[kSecAttrLabel as String] as? String ?? "?")
    }
}

func pinnedKey(_ enrolled: Data) -> TokenKey? {
    let keys = tokenKeys()
    emit([
        "ev": "ctk.keys",
        "keys": keys.map { ["token_id": $0.tokenID, "label": $0.label, "public_key_hex": hex($0.publicKey)] },
    ])
    return keys.first { $0.publicKey == enrolled }
}

/// P-256's n, big-endian, for the low-S check (the Mac helper normalizes as
/// the Linux one does; decision 1).
let curveN: [UInt8] = [
    0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63, 0x25, 0x51,
]
func isHigh(_ s: [UInt8]) -> Bool {
    // s > n/2  ⇔  2s > n
    var doubled = [UInt8](repeating: 0, count: 33)
    var carry: UInt16 = 0
    for i in (0..<32).reversed() {
        let v = UInt16(s[i]) * 2 + carry
        doubled[i + 1] = UInt8(v & 0xff)
        carry = v >> 8
    }
    doubled[0] = UInt8(carry)
    let n = [UInt8(0)] + curveN
    return doubled.lexicographicallyPrecedes(n) == false && doubled != n
}
func negate(_ s: [UInt8]) -> [UInt8] {
    var r = [UInt8](repeating: 0, count: 32)
    var borrow: Int = 0
    for i in (0..<32).reversed() {
        var v = Int(curveN[i]) - Int(s[i]) - borrow
        borrow = v < 0 ? 1 : 0
        if v < 0 { v += 256 }
        r[i] = UInt8(v)
    }
    return r
}

/// One `SecKeyCreateSignature` over the digest; the raw error when it fails.
func signDigest(_ key: SecKey, _ digest: Data, _ what: String) -> Data? {
    let t = Date()
    emit(["ev": "sign.call", "what": what])
    var err: Unmanaged<CFError>?
    let der = SecKeyCreateSignature(key, .ecdsaSignatureDigestX962SHA256, digest as CFData, &err) as Data?
    let ms = Int(Date().timeIntervalSince(t) * 1000)
    if let der {
        emit(["ev": "sign.ok", "what": what, "ms": ms, "der_hex": hex(der)])
        return der
    }
    let e = err?.takeRetainedValue()
    let ns = e.map { $0 as Error as NSError }
    emit([
        "ev": "sign.error", "what": what, "ms": ms, "domain": ns?.domain ?? "?", "code": ns?.code ?? 0,
        "description": ns?.localizedDescription ?? "?",
        "underlying": (ns?.userInfo[NSUnderlyingErrorKey] as? NSError).map { "\($0.domain) \($0.code)" } ?? "",
    ])
    return nil
}

func rawRS(_ der: Data) -> (raw: Data, low: Data, high: Bool)? {
    guard let sig = try? P256.Signing.ECDSASignature(derRepresentation: der) else { return nil }
    let raw = sig.rawRepresentation
    let s = [UInt8](raw.suffix(32))
    if isHigh(s) { return (raw, raw.prefix(32) + Data(negate(s)), true) }
    return (raw, raw, false)
}

// MARK: - raw PC/SC beside CTK (G4)

func scardName(_ rv: Int32) -> String { String(format: "0x%08x", UInt32(bitPattern: rv)) }

/// PCSC.framework through dlsym: its C module is marked incompatible with
/// Swift, so the six calls are typed here (macOS's PC/SC types are 32-bit:
/// SCARDCONTEXT / SCARDHANDLE / LONG = int32_t, DWORD = uint32_t).
struct PCSC {
    typealias Establish = @convention(c) (UInt32, UnsafeRawPointer?, UnsafeRawPointer?, UnsafeMutablePointer<Int32>) -> Int32
    typealias Release = @convention(c) (Int32) -> Int32
    typealias ListReaders = @convention(c) (Int32, UnsafePointer<CChar>?, UnsafeMutablePointer<CChar>?, UnsafeMutablePointer<UInt32>) -> Int32
    typealias Connect = @convention(c) (Int32, UnsafePointer<CChar>, UInt32, UInt32, UnsafeMutablePointer<Int32>, UnsafeMutablePointer<UInt32>) -> Int32
    typealias Transmit = @convention(c) (Int32, UnsafeRawPointer, UnsafePointer<UInt8>, UInt32, UnsafeMutableRawPointer?, UnsafeMutablePointer<UInt8>, UnsafeMutablePointer<UInt32>) -> Int32
    typealias Disconnect = @convention(c) (Int32, UInt32) -> Int32
    let establish: Establish, release: Release, list: ListReaders, connect: Connect, transmit: Transmit, disconnect: Disconnect

    static func load() -> PCSC? {
        guard let h = dlopen("/System/Library/Frameworks/PCSC.framework/PCSC", RTLD_NOW) else { return nil }
        func f<T>(_ n: String, _: T.Type) -> T? { dlsym(h, n).map { unsafeBitCast($0, to: T.self) } }
        guard let a = f("SCardEstablishContext", Establish.self), let b = f("SCardReleaseContext", Release.self),
            let c = f("SCardListReaders", ListReaders.self), let d = f("SCardConnect", Connect.self),
            let e = f("SCardTransmit", Transmit.self), let g = f("SCardDisconnect", Disconnect.self)
        else { return nil }
        return PCSC(establish: a, release: b, list: c, connect: d, transmit: e, disconnect: g)
    }
}
let SCOPE_SYSTEM: UInt32 = 2, SHARE_SHARED: UInt32 = 2, PROTO_T0: UInt32 = 1, PROTO_T1: UInt32 = 2, LEAVE_CARD: UInt32 = 0

/// Shared connect → SELECT PIV → GET SERIAL on every reader; on the pinned
/// serial ONLY, GET METADATA 80 (retries). Returns the per-reader outcome.
func pcscProbe(_ tag: String) -> [[String: Any]] {
    guard let api = PCSC.load() else {
        emit(["ev": "pcsc.probe", "tag": tag, "error": "PCSC.framework did not load"])
        return []
    }
    var ctx: Int32 = 0
    let t = Date()
    var rv = api.establish(SCOPE_SYSTEM, nil, nil, &ctx)
    var results: [[String: Any]] = []
    guard rv == 0 else {
        emit(["ev": "pcsc.probe", "tag": tag, "establish": scardName(rv)])
        return [["establish": scardName(rv)]]
    }
    defer { _ = api.release(ctx) }
    var len: UInt32 = 0
    rv = api.list(ctx, nil, nil, &len)
    var buf = [CChar](repeating: 0, count: Int(len) + 1)
    rv = api.list(ctx, nil, &buf, &len)
    let names = String(decoding: buf.map { UInt8(bitPattern: $0) }, as: UTF8.self)
        .split(separator: "\0").map(String.init).filter { !$0.isEmpty }
    for name in names {
        var r: [String: Any] = ["reader": name]
        var card: Int32 = 0
        var proto: UInt32 = 0
        let tc = Date()
        rv = api.connect(ctx, name, SHARE_SHARED, PROTO_T0 | PROTO_T1, &card, &proto)
        r["connect"] = scardName(rv)
        r["connect_ms"] = Int(Date().timeIntervalSince(tc) * 1000)
        if rv == 0 {
            // SCARD_IO_REQUEST { dwProtocol, cbPciLength }, both uint32_t.
            var pci: [UInt32] = [proto, 8]
            func xmit(_ apdu: [UInt8]) -> (Int32, [UInt8]) {
                var rbuf = [UInt8](repeating: 0, count: 4096)
                var rlen = UInt32(rbuf.count)
                let rv = pci.withUnsafeMutableBytes { p in
                    api.transmit(card, p.baseAddress!, apdu, UInt32(apdu.count), nil, &rbuf, &rlen)
                }
                return (rv, Array(rbuf.prefix(Int(rlen))))
            }
            let sel = xmit([0x00, 0xa4, 0x04, 0x00, 0x05, 0xa0, 0x00, 0x00, 0x03, 0x08, 0x00])
            r["select"] = [scardName(sel.0), hex(Data(sel.1.suffix(2)))]
            let ser = xmit([0x00, 0xf8, 0x00, 0x00, 0x00])
            r["get_serial"] = [scardName(ser.0), hex(Data(ser.1))]
            if ser.1.count == 6, ser.1[4] == 0x90 {
                let s = ser.1.prefix(4).reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
                r["serial"] = s
                if s == pinnedSerial {
                    // The retry counter by GET METADATA 80, never an INS 20
                    // (round-1 pre-check: no VERIFY of any kind to a
                    // read-only key).
                    let m = xmit([0x00, 0xf7, 0x00, 0x80, 0x00])
                    r["pin_metadata"] = [scardName(m.0), hex(Data(m.1))]
                }
            }
            r["disconnect"] = scardName(api.disconnect(card, LEAVE_CARD))
        }
        results.append(r)
    }
    emit(["ev": "pcsc.probe", "tag": tag, "ms": Int(Date().timeIntervalSince(t) * 1000), "readers": results])
    return results
}

/// TKSmartCard's view (the API Q1-b names for raw APDUs inside the helper):
/// does the slot manager exist for this binary (entitlement or not)?
func tkProbe() {
    let mgr = TKSmartCardSlotManager.default
    emit(["ev": "tk.manager", "present": mgr != nil, "slots": mgr?.slotNames ?? []])
    guard let mgr else { return }
    for name in mgr.slotNames {
        let done = DispatchSemaphore(value: 0)
        mgr.getSlot(withName: name) { slot in
            guard let card = slot?.makeSmartCard() else {
                emit(["ev": "tk.slot", "name": name, "card": false])
                done.signal()
                return
            }
            card.beginSession { ok, err in
                var r: [String: Any] = ["ev": "tk.session", "name": name, "ok": ok,
                                        "err": (err as NSError?).map { "\($0.domain) \($0.code)" } ?? ""]
                if ok {
                    let sel = try? card.send(ins: 0xa4, p1: 0x04, p2: 0x00, data: Data([0xa0, 0, 0, 3, 8]), le: 0)
                    let ser = try? card.send(ins: 0xf8, p1: 0, p2: 0, data: nil, le: 0)
                    r["select_sw"] = sel.map { String(format: "%04x", $0.sw) } ?? "throw"
                    r["serial_hex"] = ser.map { hex($0.response) } ?? "throw"
                    card.endSession()
                }
                emit(r)
                done.signal()
            }
        }
        _ = done.wait(timeout: .now() + 10)
    }
}

// MARK: - banner (decision 9)

func banner(via: String, text: String) {
    switch via {
    case "un":
        // A bare binary has no bundle identifier; the hypothesis is that this
        // raises. Run it in a child so the transcript records how.
        let c = UNUserNotificationCenter.current()
        let content = UNMutableNotificationContent()
        content.title = "Proxenos"
        content.body = text
        let done = DispatchSemaphore(value: 0)
        c.requestAuthorization(options: [.alert]) { ok, err in
            emit(["ev": "banner.un.auth", "ok": ok, "err": (err as NSError?).map { "\($0.domain) \($0.code)" } ?? ""])
            c.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)) { err in
                emit(["ev": "banner.un.add", "err": (err as NSError?).map { "\($0.domain) \($0.code)" } ?? ""])
                done.signal()
            }
        }
        _ = done.wait(timeout: .now() + 10)
    default:
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
        let esc = text.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
        p.arguments = ["-e", "display notification \"\(esc)\" with title \"Proxenos\""]
        let t = Date()
        try? p.run()
        p.waitUntilExit()
        emit(["ev": "banner.osascript", "status": Int(p.terminationStatus), "ms": Int(Date().timeIntervalSince(t) * 1000)])
    }
}

// MARK: - commands

func cmdProbe() {
    let keys = tokenKeys()
    for k in keys {
        print("token_id=\(k.tokenID) label=\(k.label) public_key=\(hex(k.publicKey))")
    }
    if let e = enrolledKey() { print("pinned key present: \(keys.contains { $0.publicKey == e })") }
    _ = pcscProbe("probe")
    tkProbe()
}

/// The ONLY serial a CTK signature (and so a PIN dialog) is ever asked of:
/// the fixture key. The keyring key is read-only in the spike; the dock nano
/// is never VERIFYed (round-1 pre-check, MAJOR 2).
let signingSerial: UInt32 = 39070350
func signingOnly() {
    if pinnedSerial != signingSerial {
        die("refusing: CryptoTokenKit signs with 39070350 ONLY (pinned \(pinnedSerial) is read-only here)")
    }
}

func cmdSign() -> Never {
    signingOnly()
    out("proxenos-approval/1")
    // The shipped helper's first check (main.swift:191-196).
    guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
        (session["CGSSessionScreenIsLocked"] as? Bool) != true
    else {
        emit(["ev": "failed", "kind": "session_locked"])
        out("failed session_locked")
        exit(0)
    }
    guard let enrolled = enrolledKey() else {
        out("failed helper_unavailable")
        exit(0)
    }
    guard let tk = pinnedKey(enrolled) else {
        emit(["ev": "failed", "kind": "token_absent"])
        out("failed token_absent")
        exit(0)
    }
    emit(["ev": "ready", "token_id": tk.tokenID])
    out("ready")
    guard let reqLine = readLine(strippingNewline: true), let req = unhex(reqLine), !req.isEmpty,
        let sheet = readLine(strippingNewline: true), !sheet.isEmpty
    else {
        out("failed helper_unavailable")
        exit(0)
    }
    if let via = arg("banner") {
        if via == "un" {
            // A bare binary's UNUserNotificationCenter may raise; run it in a
            // child (stdout nulled) so the protocol answer still goes out.
            let p = Process()
            p.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
            // The child's own events (authorization, add, their NSErrors)
            // go to the same --log: an exit status alone cannot tell a
            // posted banner from a refused one.
            p.arguments = ["banner", "--via", "un"] + (arg("log").map { ["--log", $0] } ?? []) + [sheet]
            p.standardOutput = FileHandle.nullDevice
            let t = Date()
            do {
                try p.run()
                p.waitUntilExit()
                emit(["ev": "banner.un.child", "status": Int(p.terminationStatus),
                      "reason": p.terminationReason == .uncaughtSignal ? "signal" : "exit",
                      "ms": Int(Date().timeIntervalSince(t) * 1000)])
            } catch {
                emit(["ev": "banner.un.child", "spawn_error": "\(error)"])
            }
        } else {
            banner(via: via, text: sheet)
        }
    }
    let digest = Data(SHA256.hash(data: req))
    let count = max(1, Int(arg("count") ?? "1") ?? 1)
    var last: Data?
    for i in 1...count {
        var der = signDigest(tk.key, digest, "call \(i)")
        if der == nil && flag("second-call") {
            der = signDigest(tk.key, digest, "call \(i), second call after the error")
        }
        guard let d = der else {
            out("failed helper_unavailable")
            exit(0)
        }
        last = d
    }
    guard let der = last, let rs = rawRS(der) else {
        out("failed helper_unavailable")
        exit(0)
    }
    emit(["ev": "signed", "raw_rs_hex": hex(rs.raw), "high_s": rs.high])
    out("ok \(hex(rs.low))")
    exit(0)
}

func cmdCoexist() {
    signingOnly()
    guard let enrolled = enrolledKey(), let tk = pinnedKey(enrolled) else { die("the pinned CTK key is absent") }
    let phase = arg("phase") ?? "idle"
    let digest = Data(SHA256.hash(data: Data("gortyn/7.0 G4 coexistence".utf8)))
    emit(["ev": "coexist.start", "phase": phase, "token_id": tk.tokenID])
    switch phase {
    case "idle":
        _ = pcscProbe("key ref held, nothing in flight")
    case "inflight":
        let done = DispatchSemaphore(value: 0)
        DispatchQueue.global().async {
            _ = signDigest(tk.key, digest, "inflight")
            done.signal()
        }
        Thread.sleep(forTimeInterval: 4)
        _ = pcscProbe("while SecKeyCreateSignature waits (dialog or touch)")
        done.wait()
        _ = pcscProbe("after the in-flight sign returned")
    case "after":
        _ = signDigest(tk.key, digest, "first")
        _ = pcscProbe("right after a CTK signature")
    case "postselect":
        _ = signDigest(tk.key, digest, "before the raw SELECT")
        _ = pcscProbe("raw SELECT between two CTK signatures")
        _ = signDigest(tk.key, digest, "after the raw SELECT")
    default:
        die("--phase idle|inflight|after|postselect")
    }
    tkProbe()
}

switch CommandLine.arguments.dropFirst().first {
case "probe": cmdProbe()
case "sign": cmdSign()
case "coexist": cmdCoexist()
case "banner": banner(via: arg("via") ?? "osascript", text: CommandLine.arguments.last ?? "")
default: die("usage: piv-spike-ctk probe|sign|coexist|banner --serial <n> …")
}
