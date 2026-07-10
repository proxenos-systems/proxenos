// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper control pipe's SDDL.

/// Build the scoped SDDL for the helper <-> daemon control pipe: a protected
/// (`P`, no inheritance) DACL granting full access to `LocalSystem` (`SY`) and the
/// per-user daemon's SID `allow_sid`, and to nobody else. `LocalSystem` covers a
/// helper service running as `LocalSystem`; `allow_sid` is the only non-system
/// principal permitted to CONNECT — the named-pipe access boundary that gates the
/// helper to the authenticated broker.
///
/// `allow_sid` is the textual SID of the per-user daemon's account (e.g.
/// `S-1-5-21-…`), resolved by the service installer (slice D) or passed on the
/// command line.
pub fn helper_pipe_sddl(allow_sid: &str) -> String {
    format!("D:P(A;;FA;;;SY)(A;;FA;;;{allow_sid})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sddl_scopes_to_system_and_allow_sid() {
        let sid = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let s = helper_pipe_sddl(sid);
        assert_eq!(s, format!("D:P(A;;FA;;;SY)(A;;FA;;;{sid})"));
        // Protected (no inherited ACEs) and never World ("WD").
        assert!(s.starts_with("D:P"));
        assert!(!s.contains(";WD)"));
    }
}
