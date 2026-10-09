// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `%h` / `%H` token → canonical device uuid.
//!
//! The generated ProxyCommand and KnownHostsCommand both pass quoted `%h`
//! (the resolved `HostName`); the direct CLI also accepts `%H`'s
//! `[host]:port` form. The daemon resolves ONLY uuids (a `<name>.mesh` alias
//! belongs in the operator's ssh config), so this is exactly: refuse a token
//! that is not a plain hostname, strip one `[...]:<port>` wrapper, strip one
//! case-insensitive `.mesh`, parse a uuid, render it canonical (lowercase
//! hyphenated).

use anyhow::{Result, bail};
use uuid::Uuid;

/// The one message an operator sees for the common mistake — an alias
/// name where the uuid should be.
pub const NOT_A_UUID: &str = "not a device uuid; put `HostName <uuid>.mesh` in your alias";

const MESH_SUFFIX: &str = ".mesh";

/// Refuses a host argument that is not a plain hostname: anything but ASCII
/// letters, digits, `.`, `-`, `_`, `:`, `[` and `]`.
///
/// Defense in depth behind the include's quoting. ssh substitutes a
/// config-supplied `HostName` into `%h` unescaped, and a HostName holding a
/// quote broke out of the pre-fix `"%h"` on OpenSSH 8.5–9.8 (on Windows,
/// where no shell runs, it can still split this process's argv). Nothing
/// legitimate needs more: a seat's `%h` is `<device-uuid>.mesh`, `%H`'s form
/// adds `[`, `]:` and a port, and the other bytes keep a name that is not
/// ours (an IPv6 literal, an underscore host) on `known-hosts`' honest
/// "not ours" path instead of a refusal. Whitespace, quotes, `$`, backticks,
/// `\`, `%`, glob and control bytes and every non-ASCII byte refuse — a
/// token holding one names no seat, so it came from a HostName that is not
/// a proxenos one. The token is echoed with `{:?}`, which escapes quotes
/// and control bytes, so the refusal stays one inert stderr line.
pub fn check_plain_host(token: &str) -> Result<()> {
    let plain =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']');
    if !token.bytes().all(plain) {
        bail!(
            "refusing host argument {token:?}: not a plain hostname (only ASCII letters, digits, \
             `.`, `-`, `_`, `:`, `[` and `]`); a seat's is `<device-uuid>.mesh`"
        );
    }
    Ok(())
}

/// The canonical (lowercase hyphenated) device uuid inside `token`.
pub fn parse_host_token(token: &str) -> Result<String> {
    check_plain_host(token)?;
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
            // uuid's other parse forms canonicalize too — the daemon
            // canonicalizes the same way, so the two never disagree — as long
            // as they are plain hostnames (the braced form is not).
            UUID.replace('-', ""),
            format!("urn:uuid:{UUID}"),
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
        // Whitespace is no longer trimmed into a uuid: it is not a plain
        // hostname, so `parse_host_token` refuses it before reading it.
        for row in [
            "   ".to_owned(),
            format!("  {UUID}.mesh\n"),
            format!("{{{UUID}}}"),
        ] {
            let err = parse_host_token(&row).expect_err(&row).to_string();
            assert!(err.contains("not a plain hostname"), "{row:?} → {err:?}");
        }
    }

    /// The host-argument allow-list, one row per byte class: what a seat's
    /// `%h` and `%H` need (and the plausible names that are not ours, which
    /// `known-hosts` answers "not ours"), then every class that could end a
    /// quote, split an argument, expand, glob or hide in a terminal.
    #[test]
    fn check_plain_host_table() {
        let accepted = [
            format!("{UUID}.mesh"),
            format!("{}.MESH", UUID.to_uppercase()),
            format!("[{UUID}.mesh]:2222"),
            "mac-dev.mesh".to_owned(),
            "build_box.example.com".to_owned(),
            "192.168.1.9".to_owned(),
            "fe80::1".to_owned(),
            "[fe80::1]:22".to_owned(),
            // Empty is judged by `parse_host_token` ("empty host token").
            String::new(),
        ];
        for row in &accepted {
            check_plain_host(row).unwrap_or_else(|e| panic!("{row:?}: {e}"));
        }
        let refused = [
            "a b.mesh",
            "a\tb.mesh",
            "a.mesh\n",
            "a\r.mesh",
            "a\0b.mesh",
            "a\"b.mesh",
            "x\"|touch /tmp/pwned|\".mesh",
            "a'b.mesh",
            "$(id).mesh",
            "${HOME}.mesh",
            "`id`.mesh",
            "a\\b.mesh",
            "a;b.mesh",
            "a|b.mesh",
            "a&b.mesh",
            "a<b.mesh",
            "a>b.mesh",
            "a(b).mesh",
            "{a}.mesh",
            "*.mesh",
            "a?.mesh",
            "!a.mesh",
            "a#b.mesh",
            "~a.mesh",
            "a%h.mesh",
            "--socket=/tmp/evil.mesh",
            "a,b.mesh",
            "a/b.mesh",
            "user@a.mesh",
            "ü.mesh",
            "a\u{a0}b.mesh",
            "a\u{202e}b.mesh",
            "a\u{1b}[2Jb.mesh",
        ];
        for row in refused {
            let err = check_plain_host(row).expect_err(row).to_string();
            assert!(err.contains("not a plain hostname"), "{row:?}: {err}");
            // Echoed escaped: one line, no raw control byte, quotes inert.
            assert!(err.contains(&format!("{row:?}")), "{row:?}: {err}");
            assert!(!err.chars().any(char::is_control), "{row:?}: {err:?}");
        }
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
