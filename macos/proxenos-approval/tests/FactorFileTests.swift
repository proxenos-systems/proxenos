// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// tests/FactorFileTests.swift — FactorFile.swift's rows (the gortyn/phase-7
// code security review, S20): `sign`'s factor-file read and `enroll`'s
// directory check, over real files in a fresh temp directory; another
// owner, which a test cannot create unprivileged, over a real `lstat` with
// its uid changed.

import Foundation

/// (name, nil when it passed or why it failed)
func factorFileRows() -> [(String, String?)] {
    var rows: [(String, String?)] = []
    let fm = FileManager.default
    let root = NSTemporaryDirectory() + "proxenos-approval-tests-" + UUID().uuidString
    guard (try? fm.createDirectory(atPath: root, withIntermediateDirectories: false)) != nil else {
        return [("factor file: a temp directory", "cannot create \(root)")]
    }
    defer { try? fm.removeItem(atPath: root) }
    let body = Data("{\"format\":2}".utf8)
    func file(_ name: String, _ mode: mode_t, _ data: Data? = nil) -> String {
        let path = root + "/" + name
        fm.createFile(atPath: path, contents: data ?? body)
        chmod(path, mode)
        return path
    }
    func dir(_ name: String, _ mode: mode_t) -> String {
        let path = root + "/" + name
        mkdir(path, 0o700)
        chmod(path, mode)
        return path
    }
    func lstatOf(_ path: String) -> stat {
        var st = stat()
        lstat(path, &st)
        return st
    }

    // sign's read: (name, path, admitted)
    let own = file("own.json", 0o600)
    let link = root + "/link.json"
    symlink(own, link)
    let fifo = root + "/fifo.json"
    mkfifo(fifo, 0o600)
    // A planted FIFO with bytes waiting in it: a 0600 file of this euid that
    // reads as data, so only the regular-file test refuses it. The read end
    // held here keeps the bytes after the writer closes.
    let fullFifo = root + "/full-fifo.json"
    mkfifo(fullFifo, 0o600)
    let holder = open(fullFifo, O_RDONLY | O_NONBLOCK)
    let writer = open(fullFifo, O_WRONLY | O_NONBLOCK)
    _ = body.withUnsafeBytes { write(writer, $0.baseAddress, body.count) }
    close(writer)
    defer { close(holder) }
    let reads: [(String, String, Bool)] = [
        ("0600, this euid's", own, true),
        ("0400, this euid's", file("ro.json", 0o400), true),
        ("0640 (group read)", file("g.json", 0o640), false),
        ("0620 (group write)", file("gw.json", 0o620), false),
        ("0604 (other read)", file("o.json", 0o604), false),
        ("0644 (as ykman writes a DER)", file("wide.json", 0o644), false),
        ("a directory", dir("adir.json", 0o700), false),
        ("an empty FIFO", fifo, false),
        ("a FIFO holding bytes", fullFifo, false),
        ("a link to a 0600 file", link, false),
        ("absent", root + "/absent.json", false),
        ("over the cap", file("big.json", 0o600, Data(count: maxEnrollmentBytes + 1)), false),
    ]
    for (name, path, want) in reads {
        let got = readFactorFile(path, maxEnrollmentBytes) != nil
        rows.append((
            "factor file: \(name) → \(want ? "read" : "refused")",
            got == want ? nil : "got \(got ? "read" : "refused")"
        ))
    }
    var foreign = lstatOf(own)
    foreign.st_uid = geteuid() &+ 1
    rows.append((
        "factor file: another uid's 0600 file → refused",
        factorFileAdmits(foreign, euid: geteuid()) ? "admitted" : nil
    ))
    rows.append((
        "factor file: this uid's 0600 file's lstat → admitted",
        factorFileAdmits(lstatOf(own), euid: geteuid()) ? nil : "refused"
    ))

    // enroll's directory check: (name, path, the refusal or nil)
    let dirLink = root + "/dirlink"
    symlink(dir("target", 0o700), dirLink)
    let dirs: [(String, String, String?)] = [
        ("missing (enroll creates it 0700)", root + "/missing", nil),
        ("0700, this euid's", dir("d700", 0o700), nil),
        ("0755 (no one else writes)", dir("d755", 0o755), nil),
        ("0770 (group writes)", dir("d770", 0o770), "factors_dir_writable_by_others"),
        ("0702 (others write)", dir("d702", 0o702), "factors_dir_writable_by_others"),
        ("a regular file", file("plain", 0o600), "factors_dir_not_a_directory"),
        ("a link to this euid's 0700 dir", dirLink, "factors_dir_not_a_directory"),
        ("under a regular file (ENOTDIR)", own + "/factors", "factors_dir_unreadable"),
    ]
    for (name, path, want) in dirs {
        let got = factorsDirRefusal(path)
        rows.append((
            "factors dir: \(name) → \(want ?? "usable")",
            got == want ? nil : "got \(got ?? "usable")"
        ))
    }
    var foreignDir = lstatOf(root + "/d700")
    foreignDir.st_uid = geteuid() &+ 1
    let gotForeign = factorsDirRefusal(foreignDir, euid: geteuid())
    rows.append((
        "factors dir: another uid's 0700 dir → factors_dir_wrong_owner",
        gotForeign == "factors_dir_wrong_owner" ? nil : "got \(gotForeign ?? "usable")"
    ))
    return rows
}
