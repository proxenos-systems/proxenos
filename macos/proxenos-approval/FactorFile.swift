// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// FactorFile.swift — the factor file and its directory, checked as proxd
// checks them (crates/proxenos-daemon/src/approval/enrollment.rs,
// `read_enrolled` / `read_one`) and as the Linux helper does
// (crates/proxenos-factor/src/factor_file.rs `read`, enroll.rs `check_dir`):
// the gortyn/phase-7 code security review, S20. Defense in depth, so the
// helper is safe on its own and both platforms' helpers admit the same files
// (the #643 ruling the Linux reader cites). Its rows run in the helper's test
// executable (tests/FactorFileTests.swift).

import Foundation

/// The factor file's size cap, proxd's (`MAX_ENROLLMENT_FILE_BYTES`).
let maxEnrollmentBytes = 16 * 1024

/// A factor file proxd would read: a regular file, owned by `euid`, with no
/// group or other permission bits.
func factorFileAdmits(_ st: stat, euid: uid_t) -> Bool {
    (st.st_mode & S_IFMT) == S_IFREG && st.st_uid == euid && st.st_mode & 0o077 == 0
}

/// `sign`'s one read of the factor file, or `nil` (readiness then answers
/// `helper_unavailable`, before `ready`): opened as proxd opens it,
/// `O_NOFOLLOW` (a link is refused) and `O_NONBLOCK` (a planted FIFO cannot
/// hang the open), then checked on the SAME descriptor (`factorFileAdmits`),
/// then at most `max` bytes. Only `sign` reads through here: `enroll`'s DER
/// inputs are ykman's output, often 0644, and keep `readBounded`.
func readFactorFile(_ path: String, _ max: Int) -> Data? {
    let fd = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { return nil }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    var st = stat()
    guard fstat(fd, &st) == 0, factorFileAdmits(st, euid: geteuid()),
        let data = try? handle.read(upToCount: max + 1), data.count <= max
    else { return nil }
    return data
}

/// Why proxd would refuse the factors directory with this `lstat`, in proxd's
/// own words (`Rejected`'s strings), or `nil`: a directory itself, not a link,
/// owned by `euid`, writable by no one else.
func factorsDirRefusal(_ st: stat, euid: uid_t) -> String? {
    if (st.st_mode & S_IFMT) != S_IFDIR { return "factors_dir_not_a_directory" }
    if st.st_uid != euid { return "factors_dir_wrong_owner" }
    if st.st_mode & 0o022 != 0 { return "factors_dir_writable_by_others" }
    return nil
}

/// `enroll`'s directory check, FIRST — before the Enclave or the token, so a
/// PIN and a touch are never spent on a file proxd would refuse to read (the
/// Linux enroll's `check_dir`). A missing directory passes: `enroll` creates
/// it 0700, and proxd reads a missing directory as no factors.
func factorsDirRefusal(_ dir: String) -> String? {
    var st = stat()
    guard lstat(dir, &st) == 0 else { return errno == ENOENT ? nil : "factors_dir_unreadable" }
    return factorsDirRefusal(st, euid: geteuid())
}
