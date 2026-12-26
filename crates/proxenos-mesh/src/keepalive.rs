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
//! task, or until the peer ends it — dropping a QUIC stream ends it (and can
//! discard acked tail data), so per-ping stream churn is a bug class this shape
//! avoids entirely.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use proxenos_ipc::{MeshConn, MeshStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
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
/// The stream's open and each ping's write wait beside the ticks. A peer that
/// grants no stream, or does not read, therefore misses pings like one that does not
/// answer them: the first counts at the tick after the one it was due at.
///
/// A stream that ends while its connection lives is replaced at the next tick, so at
/// most one a tick; [`attendant`] waits for it. A ping that had not left whole goes
/// out again on it, under its old seq and an admission of its own. A ping of which
/// nothing has left asks for a new admission at each tick, too.
///
/// Exits when the connection dies (the watcher task owns death reporting via
/// `closed()` — this task never reports the connection itself).
pub(crate) async fn pinger(
    conn: Arc<dyn MeshConn>,
    key: ConnKey,
    interval: std::time::Duration,
    tx: mpsc::Sender<Event>,
    gate: CarrierGate,
) {
    let closed = conn.closed();
    tokio::pin!(closed);
    // At most one of the two at a time: the stream's open, or the stream.
    let mut opening = Some(conn.open_stream());
    let mut rd: Option<ReadHalf<Box<dyn MeshStream>>> = None;
    let mut wr: Option<WriteHalf<Box<dyn MeshStream>>> = None;
    // The ping on its way out: the admission it goes under, its seq, and how much of
    // it has left. The next one waits for its end: a ping cut short would shift every
    // frame after it.
    let mut leaving: Option<(SendAdmission, u64, usize)> = None;
    // The seq of a ping whose stream ended before it had left whole.
    let mut unsent: Option<u64> = None;
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut next_seq: u64 = 1;
    let mut outstanding: HashMap<u64, Instant> = HashMap::new();
    let mut buf = [0u8; FRAME_LEN];
    let mut filled = 0usize;
    loop {
        tokio::select! {
            // A ping that can leave goes before the next tick, which may wait for
            // room in the loop's queue, and a tick before what the peer sends.
            biased;
            // The watcher reports it.
            _ = &mut closed => return,
            opened = async { opening.as_mut().expect("the guard").await }, if opening.is_some() => {
                opening = None;
                let Ok(stream) = opened else {
                    return; // connection dying; the watcher reports it
                };
                let (r, w) = tokio::io::split(stream);
                (rd, wr) = (Some(r), Some(w));
            }
            // A bare `write` is cancel-safe, as the bare `read` below is.
            wrote = async {
                let (_, seq, sent) = leaving.as_ref().expect("the guard");
                let ping = encode(Frame::Ping(*seq));
                wr.as_mut().expect("the guard").write(&ping[*sent..]).await
            }, if wr.is_some() && leaving.is_some() => {
                match wrote {
                    Ok(n @ 1..) => {
                        leaving = leaving
                            .map(|(by, seq, sent)| (by, seq, sent + n))
                            .filter(|(_, _, sent)| *sent < FRAME_LEN);
                    }
                    _ => (rd, wr) = (None, None),
                }
            }
            _ = ticker.tick() => {
                if tx.send(Event::PathReportTick { key }).await.is_err() {
                    return;
                }
                if !outstanding.is_empty()
                    && tx.send(Event::MissedPing { key }).await.is_err()
                {
                    return;
                }
                if wr.is_none() && opening.is_none() {
                    // The stream has ended, not the connection.
                    opening = Some(conn.open_stream());
                    filled = 0;
                    unsent = leaving.take().map(|(_, seq, _)| seq).or(unsent);
                }
                if let Some((_, seq, 0)) = leaving {
                    // Nothing of it has left, so the gate is asked again.
                    (leaving, unsent) = (None, Some(seq));
                }
                if leaving.is_some() {
                    continue;
                }
                let Some(by) = gate.admit_send("presence ping") else {
                    continue;
                };
                let seq = unsent.take().unwrap_or_else(|| {
                    let seq = next_seq;
                    next_seq += 1;
                    seq
                });
                outstanding.entry(seq).or_insert_with(Instant::now);
                leaving = Some((by, seq, 0));
            }
            // A bare `read` is cancel-safe (a completed poll resolves the
            // future immediately); the manual fill offset keeps frame
            // boundaries across select iterations.
            r = async {
                rd.as_mut().expect("the guard").read(&mut buf[filled..]).await
            }, if rd.is_some() => {
                match r {
                    Ok(0) | Err(_) => {
                        (rd, wr) = (None, None);
                        continue;
                    }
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
    use std::sync::RwLock;
    use std::time::Duration;

    use proxenos_ipc::PlainMeshStream;
    use proxenos_mesh_cert::AuthorizedSet;
    use tokio::io::DuplexStream;

    use super::*;
    use crate::carrier::testing;
    use crate::outbound::testing::Stalling;

    const EVERY: Duration = Duration::from_secs(10);
    const KEY: ConnKey = ConnKey {
        peer: [9; 32],
        id: 1,
    };

    type Set = Arc<RwLock<AuthorizedSet>>;

    /// The pinger over `conn`, on paused time, with ticks at 0, 10, 20 s and so on.
    struct Pinger {
        task: tokio::task::JoinHandle<()>,
        events: mpsc::Receiver<Event>,
        set: Set,
    }

    impl Pinger {
        fn over(conn: Arc<Stalling>) -> Self {
            let set: Set = Arc::new(RwLock::new(testing::keyed_set(KEY.peer)));
            let (tx, events) = mpsc::channel(64);
            let gate = CarrierGate::new(KEY.peer, set.clone());
            let task = tokio::spawn(pinger(conn, KEY, EVERY, tx, gate));
            Self { task, events, set }
        }

        /// The path reports, the misses and the pongs since the last look.
        fn seen(&mut self) -> (usize, usize, usize) {
            let (mut ticks, mut missed, mut pongs) = (0, 0, 0);
            while let Ok(event) = self.events.try_recv() {
                match event {
                    Event::PathReportTick { .. } => ticks += 1,
                    Event::MissedPing { .. } => missed += 1,
                    Event::Pong { .. } => pongs += 1,
                    _ => panic!("another event"),
                }
            }
            (ticks, missed, pongs)
        }
    }

    impl Drop for Pinger {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    fn stream(unread_bytes: usize) -> (DuplexStream, Box<dyn MeshStream>) {
        let (theirs, ours) = tokio::io::duplex(unread_bytes);
        (theirs, Box::new(PlainMeshStream::new(ours)))
    }

    /// A stream that the peer refuses to read and has not ended. The first half of
    /// the pair keeps our reads waiting.
    fn refused_stream() -> (DuplexStream, Box<dyn MeshStream>) {
        let (theirs, reads) = tokio::io::duplex(64);
        let (_, writes) = tokio::io::duplex(64);
        let ours = tokio::io::join(reads, writes);
        (theirs, Box::new(PlainMeshStream::new(ours)))
    }

    async fn next_frame(theirs: &mut DuplexStream) -> Frame {
        let mut frame = [0; FRAME_LEN];
        tokio::time::timeout(EVERY * 4, theirs.read_exact(&mut frame))
            .await
            .expect("a frame within four ticks")
            .unwrap();
        decode(&frame).unwrap()
    }

    /// A peer that grants no stream misses a ping at each tick after the first, and so
    /// does one that takes a stream and no whole ping, or one ping and then no more.
    /// The ping that waits is never given up for the next: once the peer reads, both
    /// arrive whole and in order, and the pongs end the misses.
    #[tokio::test(start_paused = true)]
    async fn a_ping_that_cannot_leave_is_missed_like_a_pong_that_does_not_come() {
        for unread_bytes in [None, Some(4), Some(12)] {
            let (mut theirs, ours) = stream(unread_bytes.unwrap_or(1));
            let streams = unread_bytes.map(|_| ours).into_iter().collect();
            let mut pinger = Pinger::over(Stalling::after(streams));
            tokio::time::sleep(EVERY * 3 + EVERY / 2).await;
            assert_eq!(pinger.seen(), (4, 3, 0), "{unread_bytes:?}");
            if unread_bytes.is_some() {
                for seq in 1..=2 {
                    let ping = next_frame(&mut theirs).await;
                    assert_eq!(ping, Frame::Ping(seq), "{unread_bytes:?}");
                    theirs.write_all(&encode(Frame::Pong(seq))).await.unwrap();
                }
                tokio::time::sleep(EVERY / 10).await;
                let (_, missed, pongs) = pinger.seen();
                assert_eq!((missed, pongs), (0, 2), "{unread_bytes:?}");
            }
        }
    }

    /// A peer that refuses every stream misses at every tick, and gets one new stream
    /// at each and no more. The pinger ends with the connection, not at the tick after.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_refuses_every_ping_stream_is_missed_at_every_tick() {
        let (_theirs, ours): (Vec<_>, Vec<_>) = (0..8).map(|_| refused_stream()).unzip();
        let conn = Stalling::after(ours);
        let mut pinger = Pinger::over(conn.clone());
        tokio::time::sleep(EVERY * 3 + EVERY / 2).await;
        assert_eq!(pinger.seen(), (4, 3, 0));
        assert_eq!(conn.left(), 4);
        conn.over.cancel();
        tokio::time::timeout(EVERY / 10, &mut pinger.task)
            .await
            .expect("the pinger ends with its connection")
            .unwrap();
    }

    /// A stream that ends while the connection lives, one the peer refuses to read or
    /// one it finishes in the middle of a pong, is replaced at the next tick. The
    /// peer's own attendant serves the new one: one miss, one pong, and no more misses.
    #[tokio::test(start_paused = true)]
    async fn an_ended_ping_stream_is_replaced_and_the_attendant_answers_on_it() {
        for refuses in [true, false] {
            let (mut first, first_ours) = if refuses {
                refused_stream()
            } else {
                stream(64)
            };
            let (second, second_ours) = stream(64);
            let mut pinger = Pinger::over(Stalling::after(vec![second_ours, first_ours]));
            let (their_tx, mut their_events) = mpsc::channel(64);
            let served = Stalling::after(vec![Box::new(PlainMeshStream::new(second))]);
            let gate = CarrierGate::new(KEY.peer, pinger.set.clone());
            let attending = tokio::spawn(attendant(served, KEY, their_tx, gate));
            if !refuses {
                assert_eq!(next_frame(&mut first).await, Frame::Ping(1));
                first.write_all(&encode(Frame::Pong(1))[..4]).await.unwrap();
                first.shutdown().await.unwrap();
            }
            tokio::time::sleep(EVERY * 2 + EVERY / 2).await;
            assert_eq!(pinger.seen(), (3, 1, 2), "refuses={refuses}");
            assert!(their_events.try_recv().is_err(), "refuses={refuses}");
            attending.abort();
        }
    }

    /// A frame that does not belong on the ping stream is reported and ends the pinger:
    /// the supervisor closes the connection for it.
    #[tokio::test(start_paused = true)]
    async fn a_wrong_frame_on_the_ping_stream_ends_the_pinger() {
        let (mut theirs, ours) = stream(64);
        let mut pinger = Pinger::over(Stalling::after(vec![ours]));
        theirs.write_all(&encode(Frame::Ping(1))).await.unwrap();
        tokio::time::timeout(EVERY / 10, &mut pinger.task)
            .await
            .expect("the pinger ends")
            .unwrap();
        let mut last = None;
        while let Some(event) = pinger.events.recv().await {
            last = Some(event);
        }
        assert!(matches!(last, Some(Event::KeepaliveViolation { .. })));
    }

    /// The new stream's first frame is the ping that had not left, under its old seq,
    /// and only once the peer is admitted: the admission that it had is not good for a
    /// second stream.
    #[tokio::test(start_paused = true)]
    async fn an_unsent_ping_goes_out_again_under_its_seq_and_a_new_admission() {
        let ((_first, first_ours), (mut second, second_ours)) = (refused_stream(), stream(64));
        let pinger = Pinger::over(Stalling::after(vec![second_ours, first_ours]));
        tokio::time::sleep(EVERY / 2).await;
        let admitted = std::mem::take(&mut *pinger.set.write().unwrap());
        tokio::time::sleep(EVERY).await;
        let mut byte = [0; 1];
        let early = tokio::time::timeout(EVERY / 10, second.read(&mut byte)).await;
        assert!(early.is_err(), "sent to a peer that is not admitted");
        *pinger.set.write().unwrap() = admitted;
        assert_eq!(next_frame(&mut second).await, Frame::Ping(1));
        second.write_all(&encode(Frame::Pong(1))).await.unwrap();
        assert_eq!(next_frame(&mut second).await, Frame::Ping(2));
    }

    /// A ping that waits for its stream goes out under the admission of the last tick:
    /// a peer that has left the set gets none when it grants the stream later, and one
    /// that is still a member gets exactly one, under its old seq.
    #[tokio::test(start_paused = true)]
    async fn a_waiting_ping_is_admitted_again_at_each_tick() {
        for (member, expected) in [(true, encode(Frame::Ping(1)).to_vec()), (false, vec![])] {
            let conn = Stalling::after(vec![]);
            let pinger = Pinger::over(conn.clone());
            tokio::time::sleep(EVERY / 2).await;
            if !member {
                *pinger.set.write().unwrap() = AuthorizedSet::default();
            }
            tokio::time::sleep(EVERY).await;
            let (mut theirs, ours) = stream(64);
            conn.grant(ours);
            tokio::time::sleep(EVERY / 4).await;
            drop((pinger, conn));
            let mut sent = Vec::new();
            theirs.read_to_end(&mut sent).await.unwrap();
            assert_eq!(sent, expected, "member={member}");
        }
    }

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
