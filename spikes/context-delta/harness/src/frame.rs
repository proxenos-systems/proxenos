// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The spike ALPN's frame layer (milestone 3): 4-byte big-endian length +
//! 1-byte tag + payload, one bi-stream per turn.
//!
//! **The tag registry is append-only from birth** — the same discipline the
//! bound `proxenos/inference/1` frames carry (the additive-capability story
//! this spike's keep-outcome proposal rides on). Tags are never renumbered
//! or reused.
//!
//! Byte accounting: [`FrameIo`] counts exactly the bytes written to / read
//! from the stream (every stream byte goes through the frame layer — frames
//! are the only writes), which is the PRD's "measured at the mesh stream
//! layer, not estimated from body sizes". The `turn` record sums counters
//! across every attempt/stream of the turn — retry cost is evidence, not
//! noise.

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Request header (JSON): anchor, request head, candidate anchors, counts,
/// flags, envelope. No request/session identifiers — the stream is the
/// correlation (resolved-decisions ledger entry 3).
pub const TAG_REQ_HEADER: u8 = 1;
/// Suffix payload: JCS bytes of the canonical-message array. The ONLY frame
/// zstd applies to (PRD "Optional compression" — suffix payload only).
pub const TAG_SUFFIX: u8 = 2;
/// Blob push: 32-byte hash + u16 media-type length + media type + raw bytes.
/// Never compressed.
pub const TAG_BLOB_PUSH: u8 = 3;
/// Response header (JSON): backend status + content type.
pub const TAG_RESP_HEADER: u8 = 4;
/// Response body chunk, verbatim (SSE bytes or buffered JSON body).
pub const TAG_RESP_CHUNK: u8 = 5;
/// Response end (JSON): the ack (or `ack: null` on a non-success backend
/// outcome — ack ⇒ reconstructable, granted only on successful completion).
pub const TAG_RESP_END: u8 = 6;
/// Negative ack (JSON): which candidate anchor the node holds (if any) +
/// missing blob hashes.
pub const TAG_NACK: u8 = 7;
/// Verification-turn payload: JCS bytes of the FULL canonical transcript
/// (uncompressed — the byte-compare oracle stays encoding-trivial).
pub const TAG_VERIFY: u8 = 8;
/// Divergence alarm (JSON) — the G3 oracle firing. Fail-loud: an alarmed
/// turn is never acked.
pub const TAG_ALARM: u8 = 9;

/// Hard cap on a single frame payload (matches the iroh-spike codec's cap).
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
/// Hard cap on a decompressed suffix payload (zstd-bomb guard — the
/// tens-of-KB stream window does not protect the reassembled buffer).
pub const MAX_DECOMPRESSED: usize = 64 * 1024 * 1024;
/// zstd window cap: 2^18 = 256 KB (PRD "small-window zstd (≤256 KB window)").
pub const ZSTD_WINDOW_LOG: u32 = 18;
/// zstd compression level (default-tier; the A/B series measures earn-in,
/// not tuning).
pub const ZSTD_LEVEL: i32 = 3;

/// One decoded frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub tag: u8,
    pub payload: Vec<u8>,
}

/// Framed, byte-counting wrapper over one bi-stream's halves.
///
/// `sent`/`recvd` count exactly the stream bytes (5-byte frame overhead
/// included). Both sides of the protocol do all stream I/O through this.
pub struct FrameIo<W, R> {
    send: W,
    recv: R,
    pub sent: u64,
    pub recvd: u64,
}

impl<W: AsyncWrite + Unpin, R: AsyncRead + Unpin> FrameIo<W, R> {
    pub fn new(send: W, recv: R) -> Self {
        Self {
            send,
            recv,
            sent: 0,
            recvd: 0,
        }
    }

    /// Write one frame (length + tag + payload), counting its stream bytes.
    pub async fn write_frame(&mut self, tag: u8, payload: &[u8]) -> std::io::Result<()> {
        if payload.len() > MAX_FRAME {
            return Err(std::io::Error::other(format!(
                "frame tag {tag} payload {} exceeds cap {MAX_FRAME}",
                payload.len()
            )));
        }
        let len = payload.len() as u32;
        self.send.write_all(&len.to_be_bytes()).await?;
        self.send.write_all(&[tag]).await?;
        self.send.write_all(payload).await?;
        self.send.flush().await?;
        self.sent += 5 + payload.len() as u64;
        Ok(())
    }

    /// Write a JSON-bodied frame.
    pub async fn write_json<T: Serialize>(&mut self, tag: u8, value: &T) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
        self.write_frame(tag, &bytes).await
    }

    /// Read one frame; `Ok(None)` on a clean end-of-stream (FIN before a
    /// frame starts). A FIN mid-frame is an error (truncated frame).
    pub async fn read_frame(&mut self) -> std::io::Result<Option<Frame>> {
        let mut len_buf = [0u8; 4];
        match self.recv.read_exact(&mut len_buf).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let len = u32::from_be_bytes(len_buf) as usize;
        if len > MAX_FRAME {
            return Err(std::io::Error::other(format!(
                "incoming frame length {len} exceeds cap {MAX_FRAME}"
            )));
        }
        let mut tag = [0u8; 1];
        self.recv.read_exact(&mut tag).await?;
        let mut payload = vec![0u8; len];
        self.recv.read_exact(&mut payload).await?;
        self.recvd += 5 + len as u64;
        Ok(Some(Frame {
            tag: tag[0],
            payload,
        }))
    }

    /// Read one frame and require a specific tag.
    pub async fn expect_frame(&mut self, want: u8) -> std::io::Result<Frame> {
        match self.read_frame().await? {
            Some(f) if f.tag == want => Ok(f),
            Some(f) => Err(std::io::Error::other(format!(
                "expected frame tag {want}, got {}",
                f.tag
            ))),
            None => Err(std::io::Error::other(format!(
                "stream ended, expected frame tag {want}"
            ))),
        }
    }

    /// Finish the send half (FIN) — the peer's `read_frame` returns `None`.
    pub async fn finish(&mut self) -> std::io::Result<()> {
        self.send.shutdown().await
    }

    /// Direct access to the send half — the M4 mid-stream fault injector
    /// needs the concrete stream's `reset()` (a silent write-stop would
    /// hang forever under QUIC keep-alives; the fault must be a loud reset).
    pub fn send_mut(&mut self) -> &mut W {
        &mut self.send
    }
}

/// Decode a JSON-bodied frame payload.
pub fn parse_json<T: DeserializeOwned>(frame: &Frame) -> std::io::Result<T> {
    serde_json::from_slice(&frame.payload).map_err(std::io::Error::other)
}

// ---------------------------------------------------------------------------
// Blob-push payload framing (binary — no base64 inflation on the wire).
// ---------------------------------------------------------------------------

/// Encode a blob-push payload: hash(32) + media-type len (u16 BE) +
/// media-type + raw bytes.
pub fn encode_blob_push(hash: &[u8; 32], media_type: &str, bytes: &[u8]) -> Vec<u8> {
    let mt = media_type.as_bytes();
    let mut out = Vec::with_capacity(32 + 2 + mt.len() + bytes.len());
    out.extend_from_slice(hash);
    out.extend_from_slice(&(mt.len() as u16).to_be_bytes());
    out.extend_from_slice(mt);
    out.extend_from_slice(bytes);
    out
}

/// Decode a blob-push payload.
pub fn decode_blob_push(payload: &[u8]) -> std::io::Result<([u8; 32], String, Vec<u8>)> {
    if payload.len() < 34 {
        return Err(std::io::Error::other("blob push payload too short"));
    }
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&payload[..32]);
    let mt_len = u16::from_be_bytes([payload[32], payload[33]]) as usize;
    if payload.len() < 34 + mt_len {
        return Err(std::io::Error::other("blob push media type truncated"));
    }
    let media_type = String::from_utf8_lossy(&payload[34..34 + mt_len]).to_string();
    let bytes = payload[34 + mt_len..].to_vec();
    Ok((hash, media_type, bytes))
}

// ---------------------------------------------------------------------------
// Suffix compression (open question 6 — the A/B knob).
// ---------------------------------------------------------------------------

/// Compress a suffix payload with the spike's small-window posture.
pub fn compress_suffix(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut c = zstd::bulk::Compressor::new(ZSTD_LEVEL)?;
    c.set_parameter(zstd::zstd_safe::CParameter::WindowLog(ZSTD_WINDOW_LOG))?;
    c.compress(bytes)
}

/// Decompress a suffix payload under the bomb-guard cap.
pub fn decompress_suffix(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    zstd::bulk::decompress(bytes, MAX_DECOMPRESSED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frame_roundtrip_and_counting() {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (cr, cw) = tokio::io::split(client);
        let (sr, sw) = tokio::io::split(server);
        let mut a = FrameIo::new(cw, cr);
        let mut b = FrameIo::new(sw, sr);

        a.write_frame(TAG_REQ_HEADER, b"hello").await.unwrap();
        a.write_frame(TAG_SUFFIX, &[]).await.unwrap();
        let f1 = b.read_frame().await.unwrap().unwrap();
        let f2 = b.read_frame().await.unwrap().unwrap();
        assert_eq!((f1.tag, f1.payload.as_slice()), (TAG_REQ_HEADER, &b"hello"[..]));
        assert_eq!((f2.tag, f2.payload.len()), (TAG_SUFFIX, 0));

        // The counter is exactly the stream bytes: (5+5) + (5+0).
        assert_eq!(a.sent, 15);
        assert_eq!(b.recvd, 15);

        a.finish().await.unwrap();
        assert!(b.read_frame().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn oversized_frame_refused_both_sides() {
        let (client, server) = tokio::io::duplex(1024);
        let (cr, cw) = tokio::io::split(client);
        let (_sr, _sw) = tokio::io::split(server);
        let mut a = FrameIo::new(cw, cr);
        let big = vec![0u8; MAX_FRAME + 1];
        assert!(a.write_frame(TAG_SUFFIX, &big).await.is_err());

        // Reader side: a hostile length prefix is refused before allocation.
        let (client, server) = tokio::io::duplex(1024);
        let (_cr, mut cw) = tokio::io::split(client);
        let (sr, sw) = tokio::io::split(server);
        let mut b = FrameIo::new(sw, sr);
        cw.write_all(&(u32::MAX).to_be_bytes()).await.unwrap();
        cw.write_all(&[TAG_SUFFIX]).await.unwrap();
        assert!(b.read_frame().await.is_err());
    }

    #[test]
    fn blob_push_roundtrip() {
        let hash = [7u8; 32];
        let payload = encode_blob_push(&hash, "image/png", b"\x89PNG");
        let (h, mt, bytes) = decode_blob_push(&payload).unwrap();
        assert_eq!(h, hash);
        assert_eq!(mt, "image/png");
        assert_eq!(bytes, b"\x89PNG");
    }

    #[test]
    fn zstd_roundtrip_under_window_cap() {
        let data = vec![42u8; 512 * 1024]; // > window, compresses fine
        let z = compress_suffix(&data).unwrap();
        assert!(z.len() < data.len());
        assert_eq!(decompress_suffix(&z).unwrap(), data);
    }
}
