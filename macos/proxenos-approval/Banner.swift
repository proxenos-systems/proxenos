// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// A banner child owned by this call and in the helper's process group.
/// Foundation's `Process.run()` creates a separate group on macOS, so proxd's
/// deadline kill and the parent watch could not reach its `osascript`.
final class BannerProcess {
    let processIdentifier: pid_t
    private var child: pid_t?

    init?(_ executable: String, arguments: [String]) {
        var attributes: posix_spawnattr_t? = nil
        guard posix_spawnattr_init(&attributes) == 0 else { return nil }
        defer { posix_spawnattr_destroy(&attributes) }
        // Only the explicitly opened standard descriptors cross exec.
        guard posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_CLOEXEC_DEFAULT)) == 0 else {
            return nil
        }
        var actions: posix_spawn_file_actions_t? = nil
        guard posix_spawn_file_actions_init(&actions) == 0 else { return nil }
        defer { posix_spawn_file_actions_destroy(&actions) }
        guard posix_spawn_file_actions_addopen(&actions, STDIN_FILENO, "/dev/null", O_RDONLY, 0) == 0,
            posix_spawn_file_actions_addopen(&actions, STDOUT_FILENO, "/dev/null", O_WRONLY, 0) == 0,
            posix_spawn_file_actions_addopen(&actions, STDERR_FILENO, "/dev/null", O_WRONLY, 0) == 0
        else { return nil }
        let argv = ([executable] + arguments).map { strdup($0) } + [nil]
        let envp = ProcessInfo.processInfo.environment.map { strdup("\($0)=\($1)") } + [nil]
        defer {
            argv.forEach { free($0) }
            envp.forEach { free($0) }
        }
        var pid: pid_t = 0
        // No POSIX_SPAWN_SETPGROUP: inherit the helper's group so a kill of
        // the ask takes this child with it, even while the helper is waiting.
        guard posix_spawn(&pid, executable, &actions, &attributes, argv, envp) == 0 else { return nil }
        processIdentifier = pid
        child = pid
    }

    /// Reap an exited child before deciding whether to signal it. Only this
    /// object waits for this pid; after a reap it is never signalled again.
    private func reapIfExited() -> Bool {
        guard let pid = child else { return true }
        var status: Int32 = 0
        var result: pid_t
        repeat { result = waitpid(pid, &status, WNOHANG) } while result == -1 && errno == EINTR
        if result == pid || (result == -1 && errno == ECHILD) {
            child = nil
            return true
        }
        return false
    }

    /// A monotonic bound for posting. Kill and reap on timeout, before the
    /// signing call starts; a stalled banner never outlives this call.
    func wait(for timeout: Duration = .seconds(1)) {
        let deadline = ContinuousClock.now + timeout
        while !reapIfExited() && ContinuousClock.now < deadline { usleep(10_000) }
        stop()
    }

    private func stop() {
        guard !reapIfExited(), let pid = child else { return }
        // An exited but unreaped child still reserves its pid, so the race
        // between this check and kill cannot signal a reused pid.
        kill(pid, SIGKILL)
        var status: Int32 = 0
        while waitpid(pid, &status, 0) == -1 && errno == EINTR {}
        child = nil
    }

    deinit { stop() }
}

/// Notification Center, title "Proxenos", carrying the sheet as an argument,
/// never AppleScript source. Failure stays silent and never refuses the ask.
func postBanner(_ text: String, subtitle: String = "") {
    let banner = BannerProcess("/usr/bin/osascript", arguments: [
        "-e", "on run argv",
        "-e",
        "display notification (item 1 of argv) with title \"Proxenos\" subtitle (item 2 of argv)",
        "-e", "end run", "--", text, subtitle,
    ])
    banner?.wait()
}
