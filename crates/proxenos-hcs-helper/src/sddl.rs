// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper control pipe's SDDL.

/// Build the scoped SDDL for the helper <-> daemon control pipe: the pipe
/// object is OWNED by `owner_sid` (`O:`, the helper process's own token user),
/// and a protected (`P`, no inheritance) DACL grants full access to
/// `LocalSystem` (`SY`) and the per-user daemon's SID `allow_sid`, and to
/// nobody else. `LocalSystem` covers a helper service running as `LocalSystem`;
/// `allow_sid` is the only non-system principal permitted to CONNECT — the
/// named-pipe access boundary that gates the helper to the authenticated broker.
///
/// The explicit owner is the same exact-owner rule as
/// `proxenos_ipc`'s `host_pipe_sddl` (gortyn/phase-8 review W1):
/// `Connection::connect_pipe` — which the daemon's [`crate::HelperClient`]
/// dials through — admits a pipe only when its owner is `LocalSystem` or the
/// caller's own SID. Left to the token's default, an ELEVATED `console`-mode
/// helper's pipe is owned by `BUILTIN\Administrators` and refused; owned by the
/// helper's own user it is admitted by a same-user daemon. The installed
/// service runs as `LocalSystem`, so its own SID is `S-1-5-18` and its pipe is
/// owned by SYSTEM exactly as before. A service under any other `--account`
/// stays refused by that check, by design (`service::install_service`).
///
/// `owner_sid` is the helper's [`proxenos_ipc::current_process_user_sid`];
/// `allow_sid` is the textual SID of the per-user daemon's account (e.g.
/// `S-1-5-21-…`), resolved by the service installer (slice D) or passed on the
/// command line.
pub fn helper_pipe_sddl(owner_sid: &str, allow_sid: &str) -> String {
    format!("O:{owner_sid}D:P(A;;FA;;;SY)(A;;FA;;;{allow_sid})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sddl_scopes_to_system_and_allow_sid() {
        let sid = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let s = helper_pipe_sddl(sid, sid);
        assert_eq!(s, format!("O:{sid}D:P(A;;FA;;;SY)(A;;FA;;;{sid})"));
        // Protected (no inherited ACEs) and never World ("WD") or
        // Authenticated Users ("AU").
        assert!(s.contains("D:P("));
        assert!(!s.contains(";WD)"));
        assert!(!s.contains(";AU)"));
        // Exactly two ACEs: LocalSystem and the daemon.
        assert_eq!(s.matches("(A;;").count(), 2);
    }

    /// Review W1: the owner is the helper's own SID, never the token default
    /// (`BUILTIN\Administrators` when elevated) — and it is the `owner_sid`
    /// argument, not `allow_sid`. The `LocalSystem` service's own SID keeps its
    /// pipe owned by SYSTEM.
    #[test]
    fn the_owner_is_the_helpers_own_sid_not_the_daemons_table() {
        let daemon = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let console_user = "S-1-5-21-720390108-2935705586-3133287330-1001";
        for (owner, expected) in [
            (
                "S-1-5-18",
                format!("O:S-1-5-18D:P(A;;FA;;;SY)(A;;FA;;;{daemon})"),
            ),
            (
                daemon,
                format!("O:{daemon}D:P(A;;FA;;;SY)(A;;FA;;;{daemon})"),
            ),
            (
                console_user,
                format!("O:{console_user}D:P(A;;FA;;;SY)(A;;FA;;;{daemon})"),
            ),
        ] {
            let s = helper_pipe_sddl(owner, daemon);
            assert_eq!(s, expected, "owner {owner}");
            assert!(s.starts_with(&format!("O:{owner}D:P(")), "owner {owner}");
            assert!(!s.contains("O:BA"), "never the Administrators group");
        }
    }
}
