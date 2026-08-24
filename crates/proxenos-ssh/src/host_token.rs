// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `%h` / `%H` token → canonical device uuid.
//!
//! OpenSSH hands the ProxyCommand `%h` (the resolved `HostName`) and the
//! KnownHostsCommand `%H` (the known_hosts lookup key — `[host]:port` for
//! a non-default port). The daemon resolves ONLY uuids (a `<name>.mesh`
//! alias belongs in the operator's ssh config), so this is exactly: strip
//! one `[...]:<port>` wrapper, strip one case-insensitive `.mesh`, parse a
//! uuid, render it canonical (lowercase hyphenated).

use anyhow::{Result, bail};
use uuid::Uuid;

/// The one message an operator sees for the common mistake — an alias
/// name where the uuid should be.
pub const NOT_A_UUID: &str = "not a device uuid; put `HostName <uuid>.mesh` in your alias";

const MESH_SUFFIX: &str = ".mesh";

/// The canonical (lowercase hyphenated) device uuid inside `token`.
pub fn parse_host_token(token: &str) -> Result<String> {
    let token = token.trim();
    if token.is_empty() {
        bail!("empty host token");
    }
    let unwrapped = match token.strip_prefix('[') {
        Some(rest) => {
            let Some((inner, port)) = rest.rsplit_once("]:") else {
                bail!("{token:?}: `[host]` without a `:port` is not a known_hosts host token");
            };
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                bail!("{token:?}: `[host]:port` with a non-numeric port {port:?}");
            }
            inner
        }
        None => token,
    };
    let bare = strip_mesh_suffix(unwrapped).unwrap_or(unwrapped);
    match Uuid::parse_str(bare) {
        Ok(uuid) => Ok(uuid.hyphenated().to_string()),
        Err(_) => bail!("{unwrapped:?} is {NOT_A_UUID}"),
    }
}

/// `s` without ONE trailing `.mesh` (any case); `None` when it has none.
fn strip_mesh_suffix(s: &str) -> Option<&str> {
    let cut = s.len().checked_sub(MESH_SUFFIX.len())?;
    if !s.is_char_boundary(cut) {
        return None;
    }
    let (head, tail) = s.split_at(cut);
    tail.eq_ignore_ascii_case(MESH_SUFFIX).then_some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    #[test]
    fn every_accepted_form_canonicalizes_to_the_same_uuid() {
        let rows = [
            format!("{UUID}.mesh"),
            format!("{}.MESH", UUID.to_uppercase()),
            UUID.to_uppercase(),
            UUID.to_string(),
            format!("[{UUID}.mesh]:2222"),
            format!("[{UUID}]:22"),
            format!("  {UUID}.mesh\n"),
            // uuid's other parse forms canonicalize too — the daemon
            // canonicalizes the same way, so the two never disagree.
            UUID.replace('-', ""),
        ];
        for row in rows {
            assert_eq!(
                parse_host_token(&row).unwrap_or_else(|e| panic!("{row:?}: {e}")),
                UUID,
                "{row:?}"
            );
        }
    }

    #[test]
    fn the_error_rows_refuse_with_the_operator_facing_message() {
        let rows: [(String, &str); 7] = [
            // The common mistake: an alias name where the uuid goes.
            ("mac-dev.mesh".to_string(), NOT_A_UUID),
            (format!("{UUID}.mesh."), NOT_A_UUID),
            (format!("{UUID}.mesh.local"), NOT_A_UUID),
            (format!("{UUID}.mesh.mesh"), NOT_A_UUID),
            (format!("[{UUID}.mesh]"), "without a `:port`"),
            (format!("[{UUID}.mesh]:ssh"), "non-numeric port"),
            (String::new(), "empty host token"),
        ];
        for (row, needle) in rows {
            let err = parse_host_token(&row).expect_err(&row).to_string();
            assert!(err.contains(needle), "{row:?} → {err:?} lacks {needle:?}");
        }
        assert!(parse_host_token("   ").is_err(), "whitespace is empty");
    }

    #[test]
    fn the_mesh_suffix_strips_exactly_once_and_case_insensitively() {
        assert_eq!(strip_mesh_suffix("a.mesh"), Some("a"));
        assert_eq!(strip_mesh_suffix("a.MeSh"), Some("a"));
        assert_eq!(strip_mesh_suffix("a.mesh.mesh"), Some("a.mesh"));
        assert_eq!(strip_mesh_suffix(".mesh"), Some(""));
        assert_eq!(strip_mesh_suffix("mesh"), None);
        assert_eq!(strip_mesh_suffix("a.mesh."), None);
        assert_eq!(strip_mesh_suffix("ü.mesh"), Some("ü"));
        assert_eq!(strip_mesh_suffix("ü"), None);
    }
}
