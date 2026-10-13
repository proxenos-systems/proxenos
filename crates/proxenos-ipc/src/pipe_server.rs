// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who may SERVE an upstream agent pipe the daemon dials (gortyn/8.1, P8-7a).
//!
//! The named-pipe namespace is flat and world-creatable: while the OpenSSH
//! `ssh-agent` service is down, ANY local account can create
//! `\\.\pipe\openssh-ssh-agent`, and a client that dials it would hand that
//! squatter its sign requests and a token at the dial's qos level. So after a
//! successful open and before the first frame, the daemon reads the pipe
//! object's OWNER through its client handle (`pipe_owner_sid`, Windows) and
//! admits only the SIDs it was handed — in production `LocalSystem` (the
//! service; measured as the agent pipe's owner on mjolnir, 2026-10-13) and the
//! daemon's own SID. A non-administrator cannot create an object owned by
//! another account, so the owner is the creator's.
//!
//! The comparison half lives here, platform-neutral, so its table runs on
//! every lane; the read is Windows-only beside the crate's other Win32 FFI.

/// `NT AUTHORITY\SYSTEM`, the account the OpenSSH agent service runs as.
pub const LOCAL_SYSTEM_SID: &str = "S-1-5-18";

/// `ERROR_PIPE_BUSY` as `io::Error::raw_os_error` reports it: every instance
/// of a pipe has a client. Ungated so a platform-neutral retry (and its
/// tests) can name it; on Windows `pipe_security` asserts it equals
/// windows-sys's value at compile time. Both busy-retry loops key on it —
/// `Connection::connect_pipe`'s (unbounded: a caller that must not hang
/// bounds the call itself, as proxenos-ssh does) and the daemon's upstream
/// dial's (bounded by its own deadline).
pub const ERROR_PIPE_BUSY: i32 = 231;

/// True iff `found` — the pipe owner's SID string — is one of `admitted`.
///
/// Exact string equality, deliberately: both sides come from
/// `ConvertSidToStringSidW` (the owner read, the daemon's own SID) or are the
/// canonical literal above, so a spelling the converter never produces (a
/// lowercase prefix, a stray space) is not a SID this daemon admits. An empty
/// `admitted` admits nothing.
pub fn pipe_server_admitted(found: &str, admitted: &[impl AsRef<str>]) -> bool {
    admitted.iter().any(|sid| sid.as_ref() == found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
    const PROBE: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";

    #[test]
    fn only_the_handed_sids_are_admitted_table() {
        let production: &[&str] = &[LOCAL_SYSTEM_SID, OWN];
        // (case, the owner found, the admitted set, admitted?)
        let cases: &[(&str, &str, &[&str], bool)] = &[
            ("the agent service", LOCAL_SYSTEM_SID, production, true),
            ("this daemon's own account", OWN, production, true),
            (
                "another local account (a squatter)",
                PROBE,
                production,
                false,
            ),
            (
                "Administrators is not SYSTEM",
                "S-1-5-32-544",
                production,
                false,
            ),
            ("a prefix of SYSTEM", "S-1-5-1", production, false),
            (
                "not the converter's spelling",
                "s-1-5-18",
                production,
                false,
            ),
            ("an empty owner", "", production, false),
            ("an empty set admits nothing", LOCAL_SYSTEM_SID, &[], false),
            // The daemon rig's squatter: its own pipe, a set without it.
            (
                "a set that excludes this account",
                OWN,
                &[LOCAL_SYSTEM_SID],
                false,
            ),
        ];
        for (case, found, admitted, expected) in cases {
            assert_eq!(pipe_server_admitted(found, admitted), *expected, "{case}");
        }
    }
}
