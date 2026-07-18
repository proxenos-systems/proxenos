// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Minimal HTTP/1.1-over-UDS client for the Firecracker machine API
//! (byzantion/8.1, ADR 0023 decision 1).
//!
//! The whole surface the backend needs is five JSON `PUT`s against a
//! freshly-spawned VMM's API socket (`/machine-config`, `/boot-source`,
//! `/drives/rootfs`, `/vsock`, `/actions{InstanceStart}`) — a
//! hand-rolled request/response over `tokio::net::UnixStream` beats a
//! client crate for provenance and footprint (the PRD's dependency
//! rider). One connection per `PUT`: Firecracker answers each request
//! and the count is five per VM lifetime, so connection reuse buys
//! nothing.

use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// A failed API interaction, with enough context for
/// `sandbox.create_failed` audit detail. The VMM's fault `message`
/// (its JSON error body) is carried verbatim when present.
#[derive(Debug, thiserror::Error)]
pub(super) enum FcApiError {
    #[error("connect to firecracker API socket {path}: {source}")]
    Connect {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("firecracker API i/o on {uri}: {source}")]
    Io { uri: String, source: std::io::Error },
    #[error("firecracker API {uri} -> HTTP {status}: {body}")]
    Status {
        uri: String,
        status: u16,
        body: String,
    },
    #[error("firecracker API {uri}: malformed HTTP response")]
    Malformed { uri: String },
}

/// Client bound to one VMM's API socket path.
pub(super) struct FcApiClient {
    path: PathBuf,
}

impl FcApiClient {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Wait for the VMM to create its API socket and start answering.
    /// The spike measured socket appearance in single-digit
    /// milliseconds; the bound exists so a wedged/dead VMM fails the
    /// create path promptly instead of hanging it.
    pub(super) async fn wait_ready(&self, timeout: Duration) -> Result<(), FcApiError> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            match UnixStream::connect(&self.path).await {
                Ok(_) => return Ok(()),
                Err(e) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(FcApiError::Connect {
                            path: self.path.clone(),
                            source: e,
                        });
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
    }

    /// `PUT` a JSON body to an API path; 2xx is success. Non-2xx
    /// carries the response body (Firecracker's fault message)
    /// verbatim in the error.
    pub(super) async fn put(
        &self,
        api_path: &str,
        body: &serde_json::Value,
    ) -> Result<(), FcApiError> {
        let mut stream =
            UnixStream::connect(&self.path)
                .await
                .map_err(|e| FcApiError::Connect {
                    path: self.path.clone(),
                    source: e,
                })?;
        let payload = body.to_string();
        let request = format!(
            "PUT {api_path} HTTP/1.1\r\n\
             Host: localhost\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n{payload}",
            payload.len(),
        );
        let io_err = |source| FcApiError::Io {
            uri: api_path.to_string(),
            source,
        };
        stream.write_all(request.as_bytes()).await.map_err(io_err)?;

        // Read the FRAMED HTTP response, NOT to EOF. Real firecracker keeps the
        // API connection open after answering (it does not close on our
        // `Connection: close`), so a `read_to_end` would block forever on the
        // FIRST successful PUT — the fake-VMM tests missed it because that stub
        // DOES close. Frame the response instead:
        //   * read the head (up to `\r\n\r\n`), parse the status;
        //   * 204 / 304 carry no body — done at the head terminator (this is the
        //     success path for all five PUTs, so it returns promptly);
        //   * otherwise read the body per `Content-Length`, or, if absent, read
        //     to EOF (the close-delimited case a server that DOES close uses).
        let mut response = Vec::new();
        let mut buf = [0u8; 4096];
        let (head_end, status) = loop {
            if let Some(pos) = response.windows(4).position(|w| w == b"\r\n\r\n") {
                break (pos + 4, parse_status(&response[..pos], api_path)?);
            }
            let n = stream.read(&mut buf).await.map_err(io_err)?;
            if n == 0 {
                return Err(FcApiError::Malformed {
                    uri: api_path.to_string(),
                });
            }
            response.extend_from_slice(&buf[..n]);
        };

        // Body length: none for 204/304; else Content-Length; else EOF-delimited.
        let want: Option<usize> = if status == 204 || status == 304 {
            Some(0)
        } else {
            content_length(&response[..head_end])
        };
        loop {
            let have = response.len() - head_end;
            if matches!(want, Some(w) if have >= w) {
                break;
            }
            let n = stream.read(&mut buf).await.map_err(io_err)?;
            if n == 0 {
                break; // EOF: close-delimited body, or a short response.
            }
            response.extend_from_slice(&buf[..n]);
        }

        if (200..300).contains(&status) {
            return Ok(());
        }
        let body = String::from_utf8_lossy(&response[head_end..])
            .trim()
            .to_string();
        Err(FcApiError::Status {
            uri: api_path.to_string(),
            status,
            body,
        })
    }
}

/// Parse the numeric status from an HTTP response head (the bytes before the
/// `\r\n\r\n` terminator).
fn parse_status(head: &[u8], uri: &str) -> Result<u16, FcApiError> {
    let text = String::from_utf8_lossy(head);
    text.strip_prefix("HTTP/1.1 ")
        .or_else(|| text.strip_prefix("HTTP/1.0 "))
        .and_then(|rest| rest.get(..3))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| FcApiError::Malformed {
            uri: uri.to_string(),
        })
}

/// The `Content-Length` header value (case-insensitive) from a response head,
/// or `None` if absent/unparseable.
fn content_length(head: &[u8]) -> Option<usize> {
    let text = String::from_utf8_lossy(head);
    for line in text.split("\r\n") {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                return v.trim().parse().ok();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixListener;

    /// A scripted one-shot fake API server: accepts one connection,
    /// records the request head + body, answers with the scripted
    /// status.
    async fn one_shot_server(listener: UnixListener, status_line: &'static str) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0u8; 4096];
        let n = stream.read(&mut request).await.unwrap();
        let request = String::from_utf8_lossy(&request[..n]).to_string();
        stream.write_all(status_line.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
        request
    }

    #[tokio::test]
    async fn put_sends_well_formed_request_and_accepts_204() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(one_shot_server(
            listener,
            "HTTP/1.1 204 No Content\r\nServer: fake\r\n\r\n",
        ));

        let client = FcApiClient::new(path);
        client
            .put("/machine-config", &serde_json::json!({"vcpu_count": 1}))
            .await
            .unwrap();

        let request = server.await.unwrap();
        assert!(request.starts_with("PUT /machine-config HTTP/1.1\r\n"));
        assert!(request.contains("Content-Type: application/json"));
        assert!(request.ends_with("{\"vcpu_count\":1}"));
    }

    #[tokio::test]
    async fn put_surfaces_fault_body_on_error_status() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api.sock");
        let listener = UnixListener::bind(&path).unwrap();
        tokio::spawn(one_shot_server(
            listener,
            "HTTP/1.1 400 Bad Request\r\n\r\n{\"fault_message\":\"bad drive\"}",
        ));

        let client = FcApiClient::new(path);
        let err = client
            .put("/drives/rootfs", &serde_json::json!({}))
            .await
            .unwrap_err();
        match err {
            FcApiError::Status { status, body, .. } => {
                assert_eq!(status, 400);
                assert!(body.contains("bad drive"));
            }
            other => panic!("expected Status, got {other:?}"),
        }
    }

    /// Regression guard for the byzantion/8.2 live-lane bug: a server that
    /// answers 204 but does NOT close the connection (real firecracker's
    /// keep-alive behavior) must NOT hang the client. The framed read returns
    /// at the 204's head terminator; the old `read_to_end` would block here.
    #[tokio::test]
    async fn put_returns_when_server_keeps_connection_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut req = vec![0u8; 4096];
            let _ = stream.read(&mut req).await.unwrap();
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nServer: fake\r\n\r\n")
                .await
                .unwrap();
            // Hold the connection OPEN (no shutdown) — mimic firecracker.
            tokio::time::sleep(Duration::from_secs(30)).await;
        });

        let client = FcApiClient::new(path);
        let r = tokio::time::timeout(
            Duration::from_secs(5),
            client.put("/machine-config", &serde_json::json!({"vcpu_count": 1})),
        )
        .await;
        assert!(
            r.is_ok(),
            "put() hung waiting for a server close (the live-lane read_to_end bug)"
        );
        r.unwrap().unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn wait_ready_times_out_on_absent_socket() {
        let dir = tempfile::tempdir().unwrap();
        let client = FcApiClient::new(dir.path().join("never.sock"));
        let err = client.wait_ready(Duration::from_millis(50)).await;
        assert!(matches!(err, Err(FcApiError::Connect { .. })));
    }
}
