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

use std::fmt;

use uuid::Uuid;

/// The one message an operator sees for the common mistake — an alias
/// name where the uuid should be.
pub const NOT_A_UUID: &str = "not a device uuid; put `HostName <uuid>.mesh` in your alias";

const MESH_SUFFIX: &str = ".mesh";

/// Why a host argument yields no device uuid. The two doors answer the arms
/// differently, so [`parse_host_token`] is the ONE place that decides which
/// arm a token is in, and in what order: the allow-list first, then the uuid.
#[derive(Debug, PartialEq, Eq)]
pub enum HostRefusal {
    /// Not a plain hostname: refused on both doors (exit 255), whatever the
    /// name — never "not ours". Such a token names no seat (a seat's `%h` is
    /// `<device-uuid>.mesh`), so refusing it costs a hooked name nothing; and
    /// answering "not ours" for some of them (exit 0: ssh then falls back to
    /// its own known_hosts policy) would let the two doors disagree on
    /// Windows: for a HostName like `<uuid>.me"sh`, `known-hosts` may receive
    /// the raw name while `dial` receives `<uuid>.mesh`, once Windows argument
    /// parsing drops the paired quotes — and dials it. Under an operator's
    /// broader Match that wires `known-hosts` to other hosts, a name of theirs
    /// that is not plain (an IPv6 literal with a zone id, an IDN) gets 255
    /// too, by decision.
    NotPlain(String),
    /// A plain hostname that names no device uuid: `dial` refuses it (255);
    /// `known-hosts` answers "not ours" (0), because OpenSSH may ask that hook
    /// for names it does not own.
    NotOurs(String),
}

impl fmt::Display for HostRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostRefusal::NotPlain(message) | HostRefusal::NotOurs(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for HostRefusal {}

/// The canonical (lowercase hyphenated) device uuid inside `token`.
///
/// A plain hostname is ASCII letters, digits, `.`, `-`, `_`, `:`, `[` and
/// `]`: a seat's `%h` is `<device-uuid>.mesh`, `%H`'s form adds `[`, `]:` and
/// a port, and the other bytes keep a name that is not ours (an IPv6 literal
/// without a zone id, an underscore host) on `known-hosts`' "not ours" path.
/// Every other byte refuses — for example whitespace, quotes, `$`,
/// backticks, `\`, `%`, shell and glob punctuation, control bytes and every
/// non-ASCII byte; the token is echoed with `{:?}`, which escapes `"`, `\`
/// and control bytes, so the refusal stays one inert stderr line.
///
/// What this check can and cannot do: it judges only what reaches this
/// process's argv. On Unix, ProxyCommand's `$SHELL -c` runs BEFORE
/// proxenos-ssh, so a HostName that broke out of the include's quoting has
/// already run its command by then — for `dial` on Unix the include's Match
/// line is the only boundary, and this check stops nothing there. It bounds
/// what a split that involves NO shell delivers: KnownHostsCommand (exec'd
/// directly) and both hooks on Windows, where a `"` HostName splits the argv.
pub fn parse_host_token(token: &str) -> Result<String, HostRefusal> {
    let plain =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']');
    if !token.bytes().all(plain) {
        return Err(HostRefusal::NotPlain(format!(
            "refusing host argument {token:?}: not a plain hostname (only ASCII letters, digits, \
             `.`, `-`, `_`, `:`, `[` and `]`); a seat's is `<device-uuid>.mesh`"
        )));
    }
    if token.is_empty() {
        return Err(HostRefusal::NotOurs("empty host token".to_owned()));
    }
    let unwrapped = match token.strip_prefix('[') {
        Some(rest) => {
            let Some((inner, port)) = rest.rsplit_once("]:") else {
                return Err(HostRefusal::NotOurs(format!(
                    "{token:?}: `[host]` without a `:port` is not a known_hosts host token"
                )));
            };
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HostRefusal::NotOurs(format!(
                    "{token:?}: `[host]:port` with a non-numeric port {port:?}"
                )));
            }
            inner
        }
        None => token,
    };
    let bare = strip_mesh_suffix(unwrapped).unwrap_or(unwrapped);
    match Uuid::parse_str(bare) {
        Ok(uuid) => Ok(uuid.hyphenated().to_string()),
        Err(_) => Err(HostRefusal::NotOurs(format!(
            "{unwrapped:?} is {NOT_A_UUID}"
        ))),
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
            let refusal = parse_host_token(&row).expect_err(&row);
            assert!(
                matches!(refusal, HostRefusal::NotOurs(_)),
                "{row:?} is plain, so it is `known-hosts`' \"not ours\": {refusal:?}"
            );
            let err = refusal.to_string();
            assert!(err.contains(needle), "{row:?} → {err:?} lacks {needle:?}");
        }
        // Whitespace anywhere is not a plain-hostname byte, and the braced
        // uuid form is not a plain hostname either: both refuse before any
        // uuid is read.
        for row in [
            "   ".to_owned(),
            format!("  {UUID}.mesh\n"),
            format!("{{{UUID}}}"),
        ] {
            let refusal = parse_host_token(&row).expect_err(&row);
            assert!(
                matches!(refusal, HostRefusal::NotPlain(_)),
                "{row:?}: {refusal:?}"
            );
            assert!(
                refusal.to_string().contains("not a plain hostname"),
                "{row:?}"
            );
        }
    }

    /// The host-argument allow-list, one row per byte class: what a seat's
    /// `%h` and `%H` need (and the plausible names that are not ours, which
    /// `known-hosts` answers "not ours"), then every class that could end a
    /// quote, split an argument, expand, glob or hide in a terminal. Judged by
    /// the arm `parse_host_token` puts each row in.
    #[test]
    fn plain_host_allow_list_table() {
        let accepted = [
            format!("{UUID}.mesh"),
            format!("{}.MESH", UUID.to_uppercase()),
            format!("[{UUID}.mesh]:2222"),
            "mac-dev.mesh".to_owned(),
            "build_box.example.com".to_owned(),
            "192.0.2.9".to_owned(),
            "fe80::1".to_owned(),      // private-address: fixture
            "[fe80::1]:22".to_owned(), // private-address: fixture
            // Empty is plain, and refused as not ours ("empty host token").
            String::new(),
        ];
        for row in &accepted {
            assert!(
                !matches!(parse_host_token(row), Err(HostRefusal::NotPlain(_))),
                "{row:?} is a plain hostname"
            );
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
            // Not `.mesh`, and still refused: a HostName below a `.mesh` alias
            // reaches the hooks unfiltered, and a "not ours" answer here would
            // let the doors disagree on Windows, where `dial` can receive this
            // first one as `<uuid>.mesh` once the paired quotes are dropped.
            "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.me\"sh",
            "fe80::1%en0", // private-address: fixture
            "bücher.example",
        ];
        for row in refused {
            let refusal = parse_host_token(row).expect_err(row);
            assert!(
                matches!(refusal, HostRefusal::NotPlain(_)),
                "{row:?}: {refusal:?}"
            );
            let err = refusal.to_string();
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
