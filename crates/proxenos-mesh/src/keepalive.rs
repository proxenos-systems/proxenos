// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The presence keepalive protocol: a fixed 9-byte frame
//! (`kind u8 (1 = ping, 2 = pong) | seq u64 BE`) over two long-lived
//! bi-streams per connection — symmetric, no role asymmetry: each side opens
//! ONE stream for its own pings and answers the peer's pings on the peer's
//! stream. A pong echoes the ping's seq; RTT is measured locally by seq
//! match. An unknown `kind` — or a frame kind on the wrong stream — is a
//! protocol error.
//!
//! The two task fns here are pure IO adapters: they translate time and bytes
//! into supervisor [`Event`]s; ALL counting and threshold logic lives in the
//! pure presence machine. Each stream is opened once and lives as long as its
//! task — dropping a QUIC SendStream un-drained RESETs it (and can discard
//! acked tail data), so per-ping stream churn is a bug class this shape
//! avoids entirely.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use proxenos_ipc::{MeshConn, MeshStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt, WriteHalf};
use tokio::sync::mpsc;

use crate::carrier::{CarrierGate, SendAdmission};
use crate::supervisor::{ConnKey, Event};

pub(crate) const FRAME_LEN: usize = 9;
const KIND_PING: u8 = 1;
const KIND_PONG: u8 = 2;

/// A decoded keepalive frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    Ping(u64),
    Pong(u64),
}

pub(crate) fn encode(frame: Frame) -> [u8; FRAME_LEN] {
    let (kind, seq) = match frame {
        Frame::Ping(seq) => (KIND_PING, seq),
        Frame::Pong(seq) => (KIND_PONG, seq),
    };
    let mut buf = [0u8; FRAME_LEN];
    buf[0] = kind;
    buf[1..].copy_from_slice(&seq.to_be_bytes());
    buf
}

/// Decode a frame; `Err` carries the unknown kind byte (a protocol error).
pub(crate) fn decode(buf: &[u8; FRAME_LEN]) -> Result<Frame, u8> {
    let seq = u64::from_be_bytes(buf[1..].try_into().expect("8 bytes"));
    match buf[0] {
        KIND_PING => Ok(Frame::Ping(seq)),
        KIND_PONG => Ok(Frame::Pong(seq)),
        unknown => Err(unknown),
    }
}

/// Write one frame the gate admitted: each ping and each pong is a send of its
/// own.
async fn send(
    wr: &mut WriteHalf<Box<dyn MeshStream>>,
    _by: SendAdmission,
    frame: Frame,
) -> std::io::Result<()> {
    wr.write_all(&encode(frame)).await
}

/// Owns this side's ping stream: sends a ping every `interval` (the first
/// immediately — QUIC streams are lazy, so the peer's `accept_stream`
/// completes only once the first bytes land), reads the peer's pongs off the
/// same stream, and reports `Pong{rtt}` / `MissedPing` observations.
///
/// Each tick ALSO fires `PathReportTick` — first in the tick arm, before any
/// miss accounting, so the periodic `path_report` telemetry is structurally
/// tick-driven and never pong-gated (byzantion/1.4: the samples must keep
/// flowing exactly when pongs fail and when nothing transitions).
///
/// A peer the installed set no longer admits gets no ping, and the task goes on
/// ticking (`crate::carrier`).
///
/// Exits when the stream dies (the watcher task owns death reporting via
/// `closed()` — this task never reports the connection itself).
pub(crate) async fn pinger(
    conn: Arc<dyn MeshConn>,
    key: ConnKey,
    interval: std::time::Duration,
    tx: mpsc::Sender<Event>,
    gate: CarrierGate,
) {
    let Ok(stream) = conn.open_stream().await else {
        return; // connection dying; the watcher reports it
    };
    let (mut rd, mut wr) = tokio::io::split(stream);
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut next_seq: u64 = 1;
    let mut outstanding: HashMap<u64, Instant> = HashMap::new();
    let mut buf = [0u8; FRAME_LEN];
    let mut filled = 0usize;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if tx.send(Event::PathReportTick { key }).await.is_err() {
                    return;
                }
                if !outstanding.is_empty()
                    && tx.send(Event::MissedPing { key }).await.is_err()
                {
                    return;
                }
                let Some(by) = gate.admit_send("presence ping") else {
                    continue;
                };
                let seq = next_seq;
                next_seq += 1;
                outstanding.insert(seq, Instant::now());
                if send(&mut wr, by, Frame::Ping(seq)).await.is_err() {
                    return;
                }
            }
            // A bare `read` is cancel-safe (a completed poll resolves the
            // future immediately); the manual fill offset keeps frame
            // boundaries across select iterations.
            r = rd.read(&mut buf[filled..]) => {
                match r {
                    Ok(0) | Err(_) => return,
                    Ok(n) => filled += n,
                }
                if filled < FRAME_LEN {
                    continue;
                }
                filled = 0;
                match decode(&buf) {
                    Ok(Frame::Pong(seq)) => {
                        if let Some(sent_at) = outstanding.remove(&seq) {
                            // A pong answers everything up to its seq: older
                            // outstanding pings are moot once a newer answer
                            // proves the peer live.
                            outstanding.retain(|s, _| *s > seq);
                            if tx
                                .send(Event::Pong { key, rtt: sent_at.elapsed() })
                                .await
                                .is_err()
                            {
                                return;
                            }
                        }
                        // An unmatched pong seq is stale (already retired by a
                        // newer one) — ignored, not a violation.
                    }
                    // Pings belong on the PEER's stream; anything else here is
                    // a protocol error.
                    Ok(Frame::Ping(_)) | Err(_) => {
                        let _ = tx.send(Event::KeepaliveViolation { key }).await;
                        return;
                    }
                }
            }
        }
    }
}

/// Serves the peer's side of the protocol: accepts the peer's ping stream
/// (the FIRST accepted bi-stream), answers each ping with a pong echoing its
/// seq, and drops every OTHER stream on the presence ALPN unread (the drop's
/// RESET/STOP_SENDING is the intended rejection — M1.3 connections carry the
/// presence protocol and nothing else).
pub(crate) async fn attendant(
    conn: Arc<dyn MeshConn>,
    key: ConnKey,
    tx: mpsc::Sender<Event>,
    gate: CarrierGate,
) {
    let mut serve = None;
    let mut buf = [0u8; FRAME_LEN];
    let mut filled = 0usize;
    loop {
        match &mut serve {
            None => match conn.accept_stream().await {
                Ok(stream) => serve = Some(tokio::io::split(stream)),
                Err(_) => return, // connection dying; the watcher reports it
            },
            Some((rd, wr)) => {
                let mut serve_dead = false;
                tokio::select! {
                    extra = conn.accept_stream() => match extra {
                        // Closed unread: dropping the un-drained halves
                        // resets/stops the stream.
                        Ok(stream) => drop(stream),
                        Err(_) => return,
                    },
                    r = rd.read(&mut buf[filled..]) => {
                        match r {
                            // The peer's ping stream ended while the
                            // connection lives — wait for a replacement (or
                            // for the watcher to report the death).
                            Ok(0) | Err(_) => serve_dead = true,
                            Ok(n) => filled += n,
                        }
                        if !serve_dead && filled == FRAME_LEN {
                            filled = 0;
                            match decode(&buf) {
                                Ok(Frame::Ping(seq)) => {
                                    if let Some(by) = gate.admit_send("presence pong")
                                        && send(wr, by, Frame::Pong(seq)).await.is_err()
                                    {
                                        serve_dead = true;
                                    }
                                }
                                // Pongs belong on OUR ping stream; anything
                                // else here is a protocol error.
                                Ok(Frame::Pong(_)) | Err(_) => {
                                    let _ = tx
                                        .send(Event::KeepaliveViolation { key })
                                        .await;
                                    return;
                                }
                            }
                        }
                    }
                }
                if serve_dead {
                    serve = None;
                    filled = 0;
                }
            }
        }
    }
}

/// Awaits the connection's death and reports the attributed cause — the ONE
/// task that turns `closed()` into an [`Event::Closed`].
pub(crate) async fn watcher(conn: Arc<dyn MeshConn>, key: ConnKey, tx: mpsc::Sender<Event>) {
    let cause = conn.closed().await;
    let _ = tx.send(Event::Closed { key, cause }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip_and_unknown_kind() {
        for frame in [Frame::Ping(0), Frame::Ping(u64::MAX), Frame::Pong(7)] {
            assert_eq!(decode(&encode(frame)), Ok(frame));
        }
        let mut bad = encode(Frame::Ping(1));
        bad[0] = 9;
        assert_eq!(decode(&bad), Err(9));
    }

    #[test]
    fn frame_layout_is_kind_then_seq_be() {
        let buf = encode(Frame::Ping(0x0102030405060708));
        assert_eq!(buf[0], KIND_PING);
        assert_eq!(&buf[1..], &[1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
