// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ProxyCommand's CONNECT handshake. Kept independent of Linux syscalls
//! so its HTTP framing tests exercise the production parser on every host.

use std::io::{Read, Write};

/// The reply head's ceiling, including its terminating CRLFCRLF. Tunnel
/// bytes sharing its last read do not count against this bound.
const MAX_CONNECT_REPLY_BYTES: usize = 8 * 1024;

/// Send `CONNECT host:port` to `relay` and read the proxy's reply head.
/// `Ok(surplus)` on `200` — the bytes that arrived AFTER the head's
/// terminating CRLFCRLF: the destination may speak first (an sshd banner)
/// and its bytes can share a segment with the head, so the pump must
/// deliver them to stdout before anything else. Any other status, EOF
/// before the terminator, or an over-long head is an `Err` naming what was
/// seen. Generic over the stream so tests control every read boundary.
pub(crate) fn egress_connect_handshake<S: Read + Write>(
    relay: &mut S,
    host: &str,
    port: u16,
) -> Result<Vec<u8>, String> {
    let request = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    relay
        .write_all(request.as_bytes())
        .map_err(|e| format!("--egress-connect: write CONNECT: {e}"))?;
    relay
        .flush()
        .map_err(|e| format!("--egress-connect: flush CONNECT: {e}"))?;
    let (status_line, surplus) = read_connect_reply(relay)?;
    let mut status = status_line.split_ascii_whitespace();
    let version = status.next().unwrap_or("");
    let code = status.next().unwrap_or("");
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1")
        || code.len() != 3
        || !code.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(format!(
            "--egress-connect: invalid HTTP status line: {status_line}"
        ));
    }
    if code == "200" {
        Ok(surplus)
    } else {
        Err(format!(
            "--egress-connect: CONNECT {host}:{port} refused: {status_line}"
        ))
    }
}

/// Bounded read of an HTTP reply head: everything through the first
/// CRLFCRLF. Returns the status line and the surplus bytes read past the
/// terminator. EOF before the terminator is an error — the relay closes
/// silently when its own upstream connect fails — and so is a head longer
/// than [`MAX_CONNECT_REPLY_BYTES`].
fn read_connect_reply<S: Read>(stream: &mut S) -> Result<(String, Vec<u8>), String> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if end + 4 > MAX_CONNECT_REPLY_BYTES {
                return Err(format!(
                    "--egress-connect: reply head exceeds {MAX_CONNECT_REPLY_BYTES} bytes"
                ));
            }
            let surplus = buf.split_off(end + 4);
            let head = String::from_utf8_lossy(&buf);
            let status_line = head.lines().next().unwrap_or("").to_string();
            return Ok((status_line, surplus));
        }
        if buf.len() >= MAX_CONNECT_REPLY_BYTES {
            return Err(format!(
                "--egress-connect: reply head exceeds {MAX_CONNECT_REPLY_BYTES} bytes"
            ));
        }
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("--egress-connect: read reply: {e}"))?;
        if n == 0 {
            return Err(
                "--egress-connect: egress relay closed before a reply head (daemon egress unreachable?)"
                    .to_string(),
            );
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::{self, Cursor};

    /// A byte stream with prescribed read sizes. TCP writes do not promise
    /// matching reads, so coalescing/fragmentation belongs to this fixture.
    struct Rig {
        response: Cursor<Vec<u8>>,
        read_limits: VecDeque<usize>,
        written: Vec<u8>,
    }

    impl Rig {
        fn new(response: &[u8]) -> Self {
            Self {
                response: Cursor::new(response.to_vec()),
                read_limits: VecDeque::new(),
                written: Vec::new(),
            }
        }
    }

    impl Read for Rig {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let limit = self
                .read_limits
                .pop_front()
                .unwrap_or(buf.len())
                .min(buf.len());
            self.response.read(&mut buf[..limit])
        }
    }

    impl Write for Rig {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn egress_connect_handshake_returns_the_surplus_after_a_200() {
        let mut relay =
            Rig::new(b"HTTP/1.1 200 Connection established\r\n\r\nSSH-2.0-OpenSSH_9.9\r\n");
        let surplus = egress_connect_handshake(&mut relay, "github.com", 22).unwrap();
        assert_eq!(
            surplus, b"SSH-2.0-OpenSSH_9.9\r\n",
            "the banner must survive the same read as the head"
        );
        assert_eq!(
            relay.written, b"CONNECT github.com:22 HTTP/1.1\r\nHost: github.com:22\r\n\r\n",
            "the exact CONNECT head the daemon's parse_connect expects"
        );
    }

    #[test]
    fn egress_connect_handshake_refuses_a_non_200() {
        let mut relay = Rig::new(b"HTTP/1.1 403 Forbidden\r\n\r\n");
        let err = egress_connect_handshake(&mut relay, "blocked.example", 22).unwrap_err();
        assert!(
            err.contains("CONNECT blocked.example:22 refused: HTTP/1.1 403 Forbidden"),
            "the one stderr line must name the target and the status: {err:?}"
        );
    }

    #[test]
    fn egress_connect_handshake_requires_an_http_status_line() {
        for (status, expected) in [
            ("HTTP/1.0 200 Connection established", "ok"),
            ("HTTP/1.1 200 Connection established", "ok"),
            ("nonsense 200 okay", "invalid HTTP status line"),
            ("HTTP/2 200 okay", "invalid HTTP status line"),
            ("HTTP/1.2 200 okay", "invalid HTTP status line"),
            ("HTTP/1.1 20 okay", "invalid HTTP status line"),
            ("HTTP/1.1 0200 okay", "invalid HTTP status line"),
            ("HTTP/1.1 200x okay", "invalid HTTP status line"),
            ("HTTP/1.1 2e2 okay", "invalid HTTP status line"),
            ("HTTP/1.1 ２00 okay", "invalid HTTP status line"),
            ("HTTP/1.1 201 Created", "refused"),
            ("HTTP/1.1 403 Forbidden", "refused"),
        ] {
            let mut relay = Rig::new(format!("{status}\r\n\r\n").as_bytes());
            let outcome = egress_connect_handshake(&mut relay, "h", 22);
            if expected == "ok" {
                assert_eq!(outcome.unwrap(), b"", "status {status:?}");
            } else {
                let err = outcome.expect_err(status);
                assert!(err.contains(expected), "status {status:?}: {err}");
            }
        }
    }

    #[test]
    fn egress_connect_handshake_is_bounded() {
        // No terminator and EOF before a head both fail without tunnelling.
        let mut relay = Rig::new(&[b'x'; MAX_CONNECT_REPLY_BYTES + 512]);
        let err = egress_connect_handshake(&mut relay, "h", 1).unwrap_err();
        assert!(err.contains("exceeds"), "{err:?}");
        for response in [b"".as_slice(), b"HTTP/1.1 200 OK\r\n".as_slice()] {
            let mut relay = Rig::new(response);
            let err = egress_connect_handshake(&mut relay, "h", 1).unwrap_err();
            assert!(err.contains("closed before a reply head"), "{err:?}");
        }
    }

    #[test]
    fn egress_connect_reply_head_limit_is_independent_of_read_boundaries() {
        for head_len in [8191, 8192, 8193] {
            let mut response = b"HTTP/1.1 200 OK\r\nX-Pad: ".to_vec();
            response.resize(head_len - 4, b'x');
            response.extend_from_slice(b"\r\n\r\n");
            response.extend_from_slice(b"SSH-BANNER");
            for first_read in [1, 2, 127, 255, 256] {
                let mut relay = Rig::new(&response);
                relay.read_limits.push_back(first_read);
                let outcome = egress_connect_handshake(&mut relay, "h", 22);
                if head_len > 8192 {
                    let err = outcome.expect_err("an 8193-byte reply head must fail");
                    assert!(err.contains("exceeds"), "{err:?}");
                } else {
                    // Surplus is whatever shared the terminating read; bytes
                    // after that read stay on the stream for the tunnel pump.
                    let mut banner = outcome.unwrap();
                    relay.read_to_end(&mut banner).unwrap();
                    assert_eq!(
                        banner, b"SSH-BANNER",
                        "head {head_len}, first read {first_read}"
                    );
                }
            }
        }
    }
}
