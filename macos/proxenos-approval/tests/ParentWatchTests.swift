// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// tests/ParentWatchTests.swift — ParentWatch.swift's rows (the gortyn/phase-7
// code security review, S5): the watch with a stand-in parent, then the real
// thing with real processes, as the Linux helper's `parent_watch.rs` tests it.
// tests/main.swift calls `parentWatchRole()` first and prints these rows.

import Foundation

/// Which part a re-run of this test executable plays in the real-process row.
let parentWatchRoleEnv = "PROXENOS_APPROVAL_TEST_ROLE"

/// An int shared with the watch's thread.
final class Cell: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Int32
    init(_ value: Int32) { self.value = value }
    func get() -> Int32 { lock.withLock { value } }
    func set(_ value: Int32) { lock.withLock { self.value = value } }
}

/// Whether `condition` held within `seconds`, checked every 5 ms.
func within(_ seconds: Double, _ condition: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
        if condition() { return true }
        usleep(5_000)
    }
    return condition()
}

/// `path args…` by posix_spawn, with `extra` added to this environment;
/// leading its own process group when `ownGroup` (as runner.rs spawns).
func spawn(_ path: String, _ args: [String], env extra: [String: String] = [:], ownGroup: Bool = false)
    -> pid_t?
{
    var attr: posix_spawnattr_t? = nil
    posix_spawnattr_init(&attr)
    defer { posix_spawnattr_destroy(&attr) }
    if ownGroup {
        posix_spawnattr_setflags(&attr, Int16(POSIX_SPAWN_SETPGROUP))
        posix_spawnattr_setpgroup(&attr, 0)
    }
    let environment = ProcessInfo.processInfo.environment.merging(extra) { _, new in new }
    let argv: [UnsafeMutablePointer<CChar>?] = ([path] + args).map { strdup($0) } + [nil]
    let envp: [UnsafeMutablePointer<CChar>?] = environment.map { strdup("\($0)=\($1)") } + [nil]
    defer {
        argv.forEach { free($0) }
        envp.forEach { free($0) }
    }
    var pid: pid_t = 0
    guard posix_spawn(&pid, path, nil, &attr, argv, envp) == 0 else { return nil }
    return pid
}

func gone(_ pid: pid_t) -> Bool { kill(pid, 0) == -1 && errno == ESRCH }

/// A re-run of this executable as the stand-in proxd or the helper; returns
/// only when this run is the test itself.
func parentWatchRole() {
    let me = Bundle.main.executablePath ?? CommandLine.arguments[0]
    switch ProcessInfo.processInfo.environment[parentWatchRoleEnv] {
    case "helper":
        // The real production watch, then a stand-in prompt in the helper's
        // group, then block as a helper mid-ask does.
        guard dieWithProxd() else { exit(3) }
        guard let prompt = BannerProcess("/bin/sleep", arguments: ["60"]) else { exit(4) }
        print("PIDS \(getpid()) \(prompt.processIdentifier)")
        fflush(stdout)
        prompt.wait(for: .seconds(60))
        exit(0)
    case "proxd":
        guard
            let helper = spawn(
                me, [], env: [parentWatchRoleEnv: "helper", parentPidEnv: String(getpid())],
                ownGroup: true)
        else { exit(5) }
        var status: Int32 = 0
        waitpid(helper, &status, 0)
        exit(0)
    default:
        return
    }
}

/// (name, nil when it passed or why it failed)
func parentWatchRows() -> [(String, String?)] {
    var rows: [(String, String?)] = []
    let poll = 0.005

    // The end runs once the parent changes, and not before.
    do {
        let parent = Cell(4242)
        let ended = Cell(0)
        let watch = armParentWatch(
            expected: 4242, poll: poll, parent: { parent.get() }, end: { ended.set(1) })
        let early = within(0.06) { ended.get() == 1 }
        parent.set(1)  // re-parented to launchd
        let late = within(2) { ended.get() == 1 }
        rows.append((
            "the watch ends the helper once proxd is gone, and not before",
            watch != .armed ? "watch \(watch), expected armed"
                : early ? "ended while proxd was there"
                : !late ? "not ended 2 s after proxd went" : nil
        ))
    }
    // proxd already gone when the helper looks: caught at once, no thread.
    do {
        let ended = Cell(0)
        let watch = armParentWatch(expected: 4242, poll: poll, parent: { 1 }, end: { ended.set(1) })
        rows.append((
            "a parent already gone stops the helper before anything",
            watch != .parentGone ? "watch \(watch), expected parentGone"
                : ended.get() == 1 ? "the end ran" : nil
        ))
    }
    // A hand run (no pid passed) is never watched, whatever its parent does.
    do {
        let parent = Cell(4242)
        let ended = Cell(0)
        let watch = armParentWatch(expected: nil, poll: poll, parent: { parent.get() }, end: { ended.set(1) })
        parent.set(1)
        let ran = within(0.06) { ended.get() == 1 }
        rows.append((
            "a hand run is never watched",
            watch != .off ? "watch \(watch), expected off" : ran ? "a shell's job was ended" : nil
        ))
    }
    // The real thing: this executable re-runs itself as a stand-in proxd, which
    // spawns it again as the helper, leading its own group exactly as
    // runner.rs spawns, which starts a "prompt" (`sleep`) with the production
    // banner launcher. proxd is SIGKILLed:
    // no drop, no group kill runs. The helper and its prompt must both go.
    do {
        let me = Bundle.main.executablePath ?? CommandLine.arguments[0]
        let proxd = Process()
        proxd.executableURL = URL(fileURLWithPath: me)
        proxd.environment = ProcessInfo.processInfo.environment.merging([parentWatchRoleEnv: "proxd"]) {
            _, new in new
        }
        let pipe = Pipe()
        proxd.standardOutput = pipe
        var failure: String?
        if (try? proxd.run()) == nil {
            failure = "the stand-in proxd did not start"
        } else {
            var text = ""
            let reader = pipe.fileHandleForReading
            while !text.contains("\n") {
                let chunk = reader.availableData
                if chunk.isEmpty { break }
                text += String(decoding: chunk, as: UTF8.self)
            }
            let pids = text.split(separator: "\n").first { $0.hasPrefix("PIDS ") }
                .map { $0.split(separator: " ").dropFirst().compactMap { pid_t($0) } } ?? []
            if pids.count != 2 {
                failure = "the helper reported no pids (\(text))"
                kill(proxd.processIdentifier, SIGKILL)
            } else {
                let started = Date()
                kill(proxd.processIdentifier, SIGKILL)
                let ended = within(3) { pids.allSatisfy(gone) }
                let ms = Int(Date().timeIntervalSince(started) * 1000)
                if !ended {
                    failure = "helper \(pids[0]) / prompt \(pids[1]) still there 3 s after proxd's SIGKILL"
                    pids.forEach { kill($0, SIGKILL) }
                } else {
                    print("info  helper and prompt gone \(ms) ms after proxd's SIGKILL")
                }
            }
        }
        rows.append(("a killed proxd takes the helper and its prompt with it", failure))
    }
    return rows
}
