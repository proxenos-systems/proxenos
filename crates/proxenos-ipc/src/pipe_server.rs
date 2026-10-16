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
//! daemon's own SID.
//!
//! What the owner proves, and what it rests on (gortyn/phase-8 review W25).
//! The owner is the pipe OBJECT's, shared by every instance: the account that
//! created the FIRST instance (or the owner its descriptor named). A process
//! without `SeRestorePrivilege` cannot make an object owned by another
//! account, so an owner of `LocalSystem` or the daemon's SID was set by that
//! account or by a holder of that privilege (an elevated administrator or
//! backup operator, outside the threat model: the review record's
//! §Administrators). That the owner also names the SERVER of the instance the
//! daemon joined rests on the serving agent's DACL denying
//! `FILE_CREATE_PIPE_INSTANCE` to other accounts — true of the OpenSSH agent's
//! pipe as measured (`AU` holds `0x12019b`, without that right; M8.1).
//!
//! Why the daemon's own SID is admitted (W24, kept by the operator's ruling of
//! 2026-10-16): a user-run agent — a password manager's SSH agent such as
//! Bitwarden's — serves its pipe as the user, and that is a legitimate Windows
//! upstream. The residual, stated: any process of the daemon's own account
//! that creates the configured name while the agent is stopped is admitted as
//! the agent and receives the daemon's sign requests. The check reads the
//! owner, never the mandatory label, so that holds at any integrity level the
//! OS lets create the name (whether a low-integrity token can is unmeasured).
//!
//! The same check guards this crate's own client, `Connection::connect_pipe`
//! (gortyn/phase-8 review W1): while proxd is down any local account can
//! create `\\.\pipe\proxenos`, and `proxenos-ssh`'s `dial` and `known-hosts`
//! hooks would trust its answers. It admits `LocalSystem` and the caller's own
//! SID (`connect_pipe_admitted`), and drops a refused client unread
//! (`admit_pipe_server`).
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

/// The accounts `Connection::connect_pipe` admits as a pipe's SERVER
/// (gortyn/phase-8 review W1): `LocalSystem` and `own_sid`, the CALLER's
/// process-token user SID — never `BUILTIN\Administrators` (the review
/// record's §Administrators: an elevated administrator is outside the threat
/// model, and proxd's own pipe names its owner explicitly — `host_pipe_sddl`'s
/// `O:` — so it never needs that group). The daemon pipe's clients run as the
/// daemon's account; the HCS helper's client reaches a `LocalSystem` service.
///
/// An empty `own_sid` (never produced by the converter) admits NOTHING,
/// `LocalSystem` included: the one answer `connect_pipe` gives a caller whose
/// own SID cannot be read, which fails closed before this is reached (review
/// #667 #9). Whether a `LocalSystem` server should be admitted to such a
/// caller is the operator's question, not this set's.
#[cfg(any(windows, test))]
pub(crate) fn connect_pipe_admitted(own_sid: &str) -> Vec<&str> {
    if own_sid.is_empty() {
        return Vec::new();
    }
    vec![LOCAL_SYSTEM_SID, own_sid]
}

/// `cache`'s value, or `read`'s, kept in `cache` only when it SUCCEEDED
/// (review #667 #9): for a fact fixed for the process's life, such as its
/// token's user SID, read once; a failed read is returned and the next call
/// reads again, so a transient failure is never what every later call sees.
#[cfg(any(windows, test))]
pub(crate) fn read_once(
    cache: &std::sync::OnceLock<String>,
    read: impl FnOnce() -> std::io::Result<String>,
) -> std::io::Result<String> {
    if let Some(value) = cache.get() {
        return Ok(value.clone());
    }
    let value = read()?;
    // A racing first read stored the same fact; either copy is it.
    Ok(cache.get_or_init(|| value).clone())
}

/// Admit `client` — a pipe just opened, nothing written to it — iff its
/// server's owner (`owner_of`) is one of `admitted`; otherwise drop it unread
/// and fail closed with an error naming the owner found. An owner that cannot
/// be read is a refusal too. Generic over the client and the read so the
/// check's splices (skipped, or failing open) turn a test red on every lane;
/// `Connection::connect_pipe` is the Windows caller.
#[cfg(any(windows, test))]
pub(crate) fn admit_pipe_server<C>(
    pipe: &str,
    client: C,
    owner_of: impl FnOnce(&C) -> std::io::Result<String>,
    admitted: &[&str],
) -> Result<C, crate::IpcError> {
    let owner = match owner_of(&client) {
        Ok(owner) => owner,
        Err(source) => {
            drop(client);
            return Err(crate::IpcError::PipeServerUnverified {
                pipe: pipe.to_owned(),
                source,
            });
        }
    };
    if !pipe_server_admitted(&owner, admitted) {
        drop(client);
        return Err(crate::IpcError::PipeServerNotAdmitted {
            pipe: pipe.to_owned(),
            owner,
        });
    }
    Ok(client)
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

    /// W1's admitted SET for `Connection::connect_pipe`, on every lane: the
    /// caller's own account and `LocalSystem`, nothing else — Administrators
    /// included (§Administrators), and an empty own SID never widens it.
    #[test]
    fn connect_pipe_admits_only_system_and_the_callers_own_sid_table() {
        // (case, the caller's own SID, the owner found, admitted?)
        let cases: &[(&str, &str, &str, bool)] = &[
            ("proxd's own pipe, same account", OWN, OWN, true),
            (
                "a LocalSystem server (the HCS helper service)",
                OWN,
                LOCAL_SYSTEM_SID,
                true,
            ),
            ("another local account (the squatter)", OWN, PROBE, false),
            (
                "an elevated default owner: Administrators",
                OWN,
                "S-1-5-32-544",
                false,
            ),
            ("NETWORK SERVICE is not the caller", OWN, "S-1-5-20", false),
            (
                "a caller that IS the probe account admits only itself",
                PROBE,
                OWN,
                false,
            ),
            ("an empty owner", OWN, "", false),
            (
                "an empty own SID does not admit an empty owner",
                "",
                "",
                false,
            ),
            (
                "an empty own SID admits nothing, LocalSystem included (fail closed, #667 #9)",
                "",
                LOCAL_SYSTEM_SID,
                false,
            ),
        ];
        for (case, own, found, expected) in cases {
            let admitted = connect_pipe_admitted(own);
            assert_eq!(pipe_server_admitted(found, &admitted), *expected, "{case}");
        }
        assert_eq!(connect_pipe_admitted(OWN), [LOCAL_SYSTEM_SID, OWN]);
        assert!(connect_pipe_admitted("").is_empty());
    }

    /// Review #667 #9: the own SID is read once and cached, but only a
    /// SUCCESSFUL read is: a failure is returned, not cached, and the next
    /// call reads again; once a read succeeds no further read happens.
    #[test]
    fn only_a_successful_read_is_cached_table() {
        let cache = std::sync::OnceLock::new();
        let reads = std::cell::Cell::new(0);
        let read = |answer: std::io::Result<&str>| {
            reads.set(reads.get() + 1);
            answer.map(str::to_owned)
        };
        // (case, what the read would answer, the call's result, reads so far)
        type Row = (
            &'static str,
            Result<&'static str, &'static str>,
            Result<&'static str, ()>,
            u32,
        );
        let cases: &[Row] = &[
            ("a failed first read", Err("transient"), Err(()), 1),
            ("is not cached: the next call reads", Ok(OWN), Ok(OWN), 2),
            ("a cached value is not re-read", Ok(PROBE), Ok(OWN), 2),
            ("nor replaced by a failure", Err("transient"), Ok(OWN), 2),
        ];
        for (case, answer, expected, reads_after) in cases {
            let answer = answer.map_err(std::io::Error::other);
            let got = read_once(&cache, || read(answer)).map_err(|_| ());
            assert_eq!(got.as_deref(), expected.as_ref().map(|s| *s), "{case}");
            assert_eq!(reads.get(), *reads_after, "{case}");
        }
    }

    /// A stand-in client that records whether it was dropped.
    struct Client<'a> {
        dropped: &'a std::cell::Cell<bool>,
    }

    impl Drop for Client<'_> {
        fn drop(&mut self) {
            self.dropped.set(true);
        }
    }

    /// W1, the check's half on every lane: a server outside the set is
    /// refused with its owner NAMED and the client dropped — never handed to
    /// a caller that could write to it; an unreadable owner refuses too (fail
    /// closed); an admitted one is handed back intact. A splice that skips the
    /// check, or admits on a failed read, turns this red.
    #[test]
    fn a_refused_or_unreadable_server_is_dropped_unread_table() {
        let admitted = connect_pipe_admitted(OWN);
        let pipe = r"\\.\pipe\proxenos";

        let dropped = std::cell::Cell::new(false);
        match admit_pipe_server(
            pipe,
            Client { dropped: &dropped },
            |_| Ok(PROBE.to_owned()),
            &admitted,
        ) {
            Ok(_) => panic!("a squatter's pipe was handed to the caller"),
            Err(crate::IpcError::PipeServerNotAdmitted { pipe: p, owner }) => {
                assert_eq!(owner, PROBE);
                assert_eq!(p, pipe);
            }
            Err(other) => panic!("refused by the wrong arm: {other}"),
        }
        assert!(dropped.get(), "the squatter's handle is closed, not kept");
        let message = crate::IpcError::PipeServerNotAdmitted {
            pipe: pipe.to_owned(),
            owner: PROBE.to_owned(),
        }
        .to_string();
        assert!(
            message.contains(PROBE),
            "the refusal names the owner: {message}"
        );

        let dropped = std::cell::Cell::new(false);
        match admit_pipe_server(
            pipe,
            Client { dropped: &dropped },
            |_| Err(std::io::Error::other("owner unreadable")),
            &admitted,
        ) {
            Ok(_) => panic!("an unreadable owner was admitted"),
            Err(crate::IpcError::PipeServerUnverified { .. }) => {}
            Err(other) => panic!("refused by the wrong arm: {other}"),
        }
        assert!(dropped.get(), "an unverified server's handle is closed");

        for owner in [LOCAL_SYSTEM_SID, OWN] {
            let dropped = std::cell::Cell::new(false);
            let client = admit_pipe_server(
                pipe,
                Client { dropped: &dropped },
                |_| Ok(owner.to_owned()),
                &admitted,
            )
            .unwrap_or_else(|error| panic!("{owner} is admitted: {error}"));
            assert!(!dropped.get(), "{owner}");
            drop(client);
        }
    }
}
