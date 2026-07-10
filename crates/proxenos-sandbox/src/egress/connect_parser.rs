// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Minimal HTTP `CONNECT` request-line parser.
//!
//! The egress proxy speaks just enough HTTP to read the tunnel target a
//! client requests with `CONNECT host:port HTTP/1.1`. We hand-roll this
//! rather than depend on `httparse`/`hyper`: the grammar we accept is
//! one line, the parser is pure (no I/O), and keeping it small keeps the
//! security-reviewable surface small. The byte-reading of the header
//! block lives in the proxy module; this module only interprets an
//! already-read header string.

/// The parsed target of a `CONNECT` request: the host and port the
/// client wants a tunnel to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTarget {
    /// Authority host. For an IPv6 literal this retains the brackets
    /// (`[::1]`); the policy layer matches by hostname, so brackets are
    /// passed through unchanged.
    pub host: String,
    /// Authority port. Never `0` (rejected at parse time).
    pub port: u16,
}

/// Why a `CONNECT` request line could not be interpreted.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConnectParseError {
    /// The request method was not `CONNECT`.
    #[error("request did not use the CONNECT method")]
    NotConnect,
    /// The request line was empty or not `METHOD authority HTTP/x.y`.
    #[error("malformed CONNECT request line")]
    MalformedRequestLine,
    /// The authority had no `:port` suffix.
    #[error("CONNECT authority is missing a port")]
    MissingPort,
    /// The port was not a non-zero `u16`.
    #[error("CONNECT authority has an invalid port")]
    InvalidPort,
}

/// Parse the target out of a `CONNECT` request's header block.
///
/// `head` is the text up to (and possibly including) the terminating
/// `\r\n\r\n`. Only the request line is interpreted; any headers that
/// follow are ignored — the proxy operates on the authority alone and
/// passes the encrypted tunnel through untouched.
pub fn parse_connect(head: &str) -> Result<ConnectTarget, ConnectParseError> {
    let line = head
        .lines()
        .next()
        .ok_or(ConnectParseError::MalformedRequestLine)?;

    let mut parts = line.split(' ');
    let method = parts
        .next()
        .ok_or(ConnectParseError::MalformedRequestLine)?;
    if !method.eq_ignore_ascii_case("CONNECT") {
        return Err(ConnectParseError::NotConnect);
    }
    let authority = parts
        .next()
        .ok_or(ConnectParseError::MalformedRequestLine)?;
    let version = parts
        .next()
        .ok_or(ConnectParseError::MalformedRequestLine)?;
    // Exactly three space-separated tokens on the request line.
    if parts.next().is_some() {
        return Err(ConnectParseError::MalformedRequestLine);
    }
    if !version.starts_with("HTTP/") {
        return Err(ConnectParseError::MalformedRequestLine);
    }

    // authority = host:port. `rsplit_once` keeps an IPv6 literal's
    // internal colons with the host (`[::1]:443` → `[::1]`, `443`).
    let (host, port_str) = authority
        .rsplit_once(':')
        .ok_or(ConnectParseError::MissingPort)?;
    if host.is_empty() {
        return Err(ConnectParseError::MalformedRequestLine);
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| ConnectParseError::InvalidPort)?;
    if port == 0 {
        return Err(ConnectParseError::InvalidPort);
    }

    Ok(ConnectTarget {
        host: host.to_string(),
        port,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_well_formed_connect() {
        let head = "CONNECT api.github.com:443 HTTP/1.1\r\nHost: api.github.com:443\r\n\r\n";
        assert_eq!(
            parse_connect(head).unwrap(),
            ConnectTarget {
                host: "api.github.com".to_string(),
                port: 443,
            }
        );
    }

    #[test]
    fn accepts_lowercase_method_case_insensitively() {
        // RFC says methods are case-sensitive, but being lenient on the
        // verb costs nothing and avoids a surprising reject.
        assert!(parse_connect("connect host.example:443 HTTP/1.1\r\n\r\n").is_ok());
    }

    #[test]
    fn rejects_non_connect_verb() {
        let err = parse_connect("GET / HTTP/1.1\r\n\r\n").unwrap_err();
        assert_eq!(err, ConnectParseError::NotConnect);
    }

    #[test]
    fn rejects_missing_port() {
        let err = parse_connect("CONNECT api.github.com HTTP/1.1\r\n\r\n").unwrap_err();
        assert_eq!(err, ConnectParseError::MissingPort);
    }

    #[test]
    fn rejects_zero_and_nonnumeric_port() {
        assert_eq!(
            parse_connect("CONNECT h:0 HTTP/1.1\r\n\r\n").unwrap_err(),
            ConnectParseError::InvalidPort
        );
        assert_eq!(
            parse_connect("CONNECT h:https HTTP/1.1\r\n\r\n").unwrap_err(),
            ConnectParseError::InvalidPort
        );
    }

    #[test]
    fn rejects_truncated_request_line() {
        assert_eq!(
            parse_connect("CONNECT api.github.com:443\r\n\r\n").unwrap_err(),
            ConnectParseError::MalformedRequestLine
        );
        assert_eq!(
            parse_connect("").unwrap_err(),
            ConnectParseError::MalformedRequestLine
        );
    }

    #[test]
    fn keeps_ipv6_literal_host() {
        assert_eq!(
            parse_connect("CONNECT [::1]:8443 HTTP/1.1\r\n\r\n").unwrap(),
            ConnectTarget {
                host: "[::1]".to_string(),
                port: 8443,
            }
        );
    }
}
