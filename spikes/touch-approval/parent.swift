// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// approval-spike-parent — proxd's stand-in for the gortyn/6.0 spike. It runs
// as its OWN LaunchAgent (`systems.proxenos.approval-spike`, never the
// dogfood or app label), `ProcessType=Background` like both real plists, and
// spawns the helper the way proxd will: by absolute path, stdin/stdout pipes,
// a deadline, and a kill. Jobs arrive as files in a spool directory so the
// driver never has to share a terminal with the helper.
//
//   approval-spike-parent <spool-dir>
//
// Job (<spool>/<id>.job.json):
//   {"id", "helper", "args": [..], "delay_ms", "after_ready": [lines..],
//    "signal_after_ms", "signal": "TERM"|"KILL", "deadline_ms",
//    "verify_pubkey_hex", "request_hex"}
// Result (<spool>/<id>.result.json): every stdout/stderr line with its time
// since spawn, the verify outcome, the signals sent, and the exit.

import CryptoKit
import Foundation

let spool = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : FileManager.default.currentDirectoryPath
let fm = FileManager.default

func epochMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }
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

final class Run: @unchecked Sendable {
    let lock = NSLock()
    let t0 = DispatchTime.now().uptimeNanoseconds
    var events: [[String: Any]] = []
    var stdoutBuf = Data()
    var stderrBuf = Data()

    func ms() -> Double { Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000 }
    func record(_ e: [String: Any]) {
        var e = e
        e["t_ms"] = ms()
        e["epoch_ms"] = epochMs()
        lock.lock()
        events.append(e)
        lock.unlock()
    }
}

func runJob(_ job: [String: Any]) -> [String: Any] {
    let id = job["id"] as? String ?? "?"
    if let delay = job["delay_ms"] as? Int, delay > 0 { usleep(useconds_t(delay) * 1000) }
    let run = Run()
    let p = Process()
    p.executableURL = URL(fileURLWithPath: job["helper"] as? String ?? "/usr/bin/false")
    p.arguments = job["args"] as? [String] ?? []
    let stdin = Pipe(), stdout = Pipe(), stderr = Pipe()
    p.standardInput = stdin
    p.standardOutput = stdout
    p.standardError = stderr
    let afterReady = job["after_ready"] as? [String] ?? []
    let verifyKey = (job["verify_pubkey_hex"] as? String).flatMap(unhex).flatMap {
        try? P256.Signing.PublicKey(x963Representation: $0)
    }
    let request = (job["request_hex"] as? String).flatMap(unhex)
    let group = DispatchGroup()

    func drain(_ handle: FileHandle, stream: String, isStdout: Bool) {
        group.enter()
        handle.readabilityHandler = { h in
            let chunk = h.availableData
            if chunk.isEmpty {
                h.readabilityHandler = nil
                run.record(["stream": stream, "eof": true])
                group.leave()
                return
            }
            run.lock.lock()
            if isStdout { run.stdoutBuf.append(chunk) } else { run.stderrBuf.append(chunk) }
            var lines: [String] = []
            while true {
                let buf = isStdout ? run.stdoutBuf : run.stderrBuf
                guard let nl = buf.firstIndex(of: 0x0A) else { break }
                lines.append(String(decoding: buf[buf.startIndex..<nl], as: UTF8.self))
                let rest = Data(buf[(nl + 1)...])
                if isStdout { run.stdoutBuf = rest } else { run.stderrBuf = rest }
            }
            run.lock.unlock()
            for line in lines {
                run.record(["stream": stream, "line": line])
                guard isStdout else { continue }
                if line == "ready", !afterReady.isEmpty {
                    let payload = afterReady.joined(separator: "\n") + "\n"
                    try? stdin.fileHandleForWriting.write(contentsOf: Data(payload.utf8))
                    run.record(["event": "request_written"])
                }
                if line.hasPrefix("ok "), let verifyKey, let request,
                    let raw = unhex(String(line.dropFirst(3))),
                    let sig = try? P256.Signing.ECDSASignature(rawRepresentation: raw)
                {
                    let valid = verifyKey.isValidSignature(sig, for: request)
                    run.record(["event": "verified", "valid": valid])
                }
            }
        }
    }
    drain(stdout.fileHandleForReading, stream: "stdout", isStdout: true)
    drain(stderr.fileHandleForReading, stream: "stderr", isStdout: false)

    group.enter()
    p.terminationHandler = { proc in
        run.record([
            "event": "exit", "status": proc.terminationStatus,
            "reason": proc.terminationReason == .uncaughtSignal ? "signal" : "exit",
        ])
        group.leave()
    }
    let spawnEpoch = epochMs()
    do {
        try p.run()
    } catch {
        return ["id": id, "spawn_error": String(describing: error)]
    }
    run.record(["event": "spawned", "pid": p.processIdentifier])

    if let after = job["signal_after_ms"] as? Int {
        let sig = (job["signal"] as? String) == "KILL" ? SIGKILL : SIGTERM
        DispatchQueue.global().asyncAfter(deadline: .now() + .milliseconds(after)) {
            if p.isRunning {
                kill(p.processIdentifier, sig)
                run.record(["event": "signal_sent", "signal": sig == SIGKILL ? "KILL" : "TERM"])
            }
        }
    }
    let deadline = job["deadline_ms"] as? Int ?? 180_000
    DispatchQueue.global().asyncAfter(deadline: .now() + .milliseconds(deadline)) {
        if p.isRunning {
            kill(p.processIdentifier, SIGKILL)
            run.record(["event": "deadline_kill"])
        }
    }
    group.wait()
    run.lock.lock()
    let events = run.events
    run.lock.unlock()
    return [
        "id": id, "job": job, "spawn_epoch_ms": spawnEpoch, "events": events,
        "parent": ["pid": getpid(), "ppid": getppid(), "argv0": CommandLine.arguments[0]],
    ]
}

setvbuf(stdout, nil, _IOLBF, 0)
print("approval-spike-parent: pid \(getpid()) ppid \(getppid()) spool \(spool)")
while true {
    let names = ((try? fm.contentsOfDirectory(atPath: spool)) ?? []).filter { $0.hasSuffix(".job.json") }.sorted()
    for name in names {
        let jobPath = spool + "/" + name
        let running = jobPath + ".running"
        guard (try? fm.moveItem(atPath: jobPath, toPath: running)) != nil,
            let data = fm.contents(atPath: running),
            let job = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { continue }
        let result = runJob(job)
        let id = job["id"] as? String ?? name
        let tmp = spool + "/.\(id).result.tmp"
        if let out = try? JSONSerialization.data(withJSONObject: result, options: [.sortedKeys, .prettyPrinted]) {
            fm.createFile(atPath: tmp, contents: out)
            try? fm.moveItem(atPath: tmp, toPath: spool + "/\(id).result.json")
        }
        try? fm.removeItem(atPath: running)
        print("approval-spike-parent: done \(id)")
    }
    usleep(50_000)
}
