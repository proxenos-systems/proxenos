// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The host half of the format that a Firecracker guest's relays use on the
//! three data ports (egress, inference, agent), `owed/release-readiness/t13/218`.
//!
//! Firecracker passes a guest's one-sided vsock shutdown on to nobody, so the
//! guest sends a client's end as data: its bytes come in pieces, each a 2-byte
//! big-endian length and that many bytes. The first piece is [`GREETING`], an
//! empty piece is the end. Bytes to the guest are plain.
//!
//! The guest sends pieces when its kernel command line carries
//! [`DATA_PIECES_TOKEN`](crate::backend::cmdline::DATA_PIECES_TOKEN), and proxd
//! reads nothing else on these ports: a connection that does not open with the
//! greeting is refused, and none of its bytes is passed on. A close between two
//! pieces is an end too, as on the other tiers: Firecracker closes both directions
//! once proxd has ended its own, and drops what the guest still sends, its end
//! included. The two halves ship together (the guest image is built into proxd), so
//! the format may change; the number in the token and in the greeting then goes up
//! in both (`proxenos-agent-entrypoint`'s `PIECES_GREETING`).

use proxenos_types::SandboxId;
use std::future::Future as _;
use std::io;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, ready};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, ReadBuf};
use tokio_util::bytes::{Buf as _, BytesMut};
use tokio_util::codec::{Decoder as _, LengthDelimitedCodec};

const GREETING: &[u8] = b"proxenos-pieces/1";
/// The guest chooses the lengths, so this bounds what one connection makes proxd
/// hold. It also refuses a guest that sends plain bytes: `CONNECT`, `GET` and
/// `POST` read as longer pieces.
const MAX_PIECE: usize = 16 * 1024;
const LENGTH_BYTES: usize = 2;

/// One sandbox's data ports. The first refused greeting is a WARN, later ones log
/// at debug: a sandbox can send them at will. That bounds this line only: the
/// egress proxy logs a WARN of its own for every CONNECT head it cannot read, on
/// every tier.
#[derive(Debug)]
pub(crate) struct DataPorts {
    sandbox_id: SandboxId,
    warned: AtomicBool,
}

impl DataPorts {
    pub(crate) fn new(sandbox_id: SandboxId) -> Arc<Self> {
        Arc::new(Self {
            sandbox_id,
            warned: AtomicBool::new(false),
        })
    }

    pub(crate) fn wrap<S>(self: &Arc<Self>, stream: S) -> PieceStream<S> {
        PieceStream {
            stream,
            ports: Arc::clone(self),
            codec: LengthDelimitedCodec::builder()
                .length_field_length(LENGTH_BYTES)
                .max_frame_length(MAX_PIECE)
                // A piece keeps its length until it is whole, so `unread` is empty
                // only between two pieces.
                .length_adjustment(LENGTH_BYTES as isize)
                .num_skip(0)
                .new_codec(),
            unread: BytesMut::new(),
            piece: BytesMut::new(),
            state: State::Greeting,
            shut: false,
        }
    }

    fn refused_greeting(&self) {
        let sandbox_id = self.sandbox_id;
        if self.warned.swap(true, Ordering::Relaxed) {
            tracing::debug!(%sandbox_id, "data connection without the guest's greeting; refused");
        } else {
            tracing::warn!(
                %sandbox_id,
                "a data connection did not open with the guest relay's greeting and is \
                 refused: the guest image and proxd are not of the same build, or a program in \
                 the sandbox dialed the port itself. Later refusals of this sandbox log at debug"
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Greeting,
    Open,
    Ended,
    /// Every later read fails too.
    Failed,
}

/// A data connection as the doors behind it read it: the guest's bytes without
/// their framing, then the end. Writes pass through.
#[derive(Debug)]
pub(crate) struct PieceStream<S> {
    stream: S,
    ports: Arc<DataPorts>,
    codec: LengthDelimitedCodec,
    /// Read from `stream`, not decoded: at most one piece and its length.
    unread: BytesMut,
    /// The rest of the last piece.
    piece: BytesMut,
    state: State,
    /// proxd has ended its own direction.
    shut: bool,
}

impl<S> PieceStream<S> {
    fn fail(&mut self, why: &'static str) -> io::Error {
        if self.state == State::Greeting {
            self.ports.refused_greeting();
        }
        self.state = State::Failed;
        self.unread = BytesMut::new();
        io::Error::new(io::ErrorKind::InvalidData, why)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PieceStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if !this.piece.is_empty() {
                let n = this.piece.len().min(buf.remaining());
                buf.put_slice(&this.piece[..n]);
                this.piece.advance(n);
                return Poll::Ready(Ok(()));
            }
            // Gives its memory back to `unread`, which it was cut from.
            this.piece = BytesMut::new();
            match this.state {
                State::Ended => return Poll::Ready(Ok(())),
                State::Failed => return Poll::Ready(Err(this.fail("the connection has failed"))),
                State::Greeting | State::Open => {}
            }
            match this.codec.decode(&mut this.unread) {
                Err(_) => return Poll::Ready(Err(this.fail("a piece over the limit"))),
                Ok(Some(mut piece)) => {
                    piece.advance(LENGTH_BYTES);
                    match this.state {
                        State::Greeting if piece == GREETING => this.state = State::Open,
                        State::Greeting => return Poll::Ready(Err(this.fail("no greeting"))),
                        _ if !piece.is_empty() => this.piece = piece,
                        _ if this.unread.is_empty() => this.state = State::Ended,
                        _ => return Poll::Ready(Err(this.fail("bytes after the end"))),
                    }
                }
                Ok(None) => {
                    let room = LENGTH_BYTES + MAX_PIECE - this.unread.len();
                    this.unread.reserve(room);
                    let read = pin!(
                        (&mut this.stream)
                            .take(room as u64)
                            .read_buf(&mut this.unread)
                    )
                    .poll(cx);
                    match ready!(read) {
                        Ok(0) => {
                            let cut = !this.unread.is_empty();
                            if cut && (this.state == State::Greeting || !this.shut) {
                                return Poll::Ready(Err(this.fail("closed inside a piece")));
                            }
                            this.unread = BytesMut::new();
                            this.state = State::Ended;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            this.state = State::Failed;
                            return Poll::Ready(Err(e));
                        }
                    }
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PieceStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.shut = true;
        Pin::new(&mut this.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use tokio::io::AsyncWriteExt as _;

    const HELLO: &[u8] = b"\0\x11proxenos-pieces/1";

    fn wrap<S>(stream: S) -> PieceStream<S> {
        DataPorts::new(SandboxId(uuid::Uuid::nil())).wrap(stream)
    }

    /// What a door reads when the guest sends `sent` and closes: the bytes, and
    /// whether they ended or failed.
    async fn read(sent: &[u8]) -> (Vec<u8>, Result<(), io::ErrorKind>) {
        read_to_close(sent, false).await
    }

    /// The same; `shut`: proxd has ended its own direction before.
    async fn read_to_close(sent: &[u8], shut: bool) -> (Vec<u8>, Result<(), io::ErrorKind>) {
        let mut stream = wrap(tokio::io::join(sent, tokio::io::sink()));
        if shut {
            stream.shutdown().await.unwrap();
        }
        let mut got = Vec::new();
        let ended = stream.read_to_end(&mut got).await;
        // For good: no later read returns a byte, or the other outcome.
        let later = stream.read(&mut [0u8; 8]).await;
        assert_eq!(later.ok(), ended.is_ok().then_some(0));
        (got, ended.map(drop).map_err(|e| e.kind()))
    }

    fn with_hello(rest: &[u8]) -> Vec<u8> {
        [HELLO, rest].concat()
    }

    #[tokio::test]
    async fn a_door_reads_the_bytes_and_the_end() {
        for (sent, want) in [
            (&b"\0\0"[..], &b""[..]),
            (b"\0\x03ask\0\0", b"ask"),
            (b"\0\x01a\0\x02sk\0\0", b"ask"),
        ] {
            assert_eq!(read(&with_hello(sent)).await, (want.to_vec(), Ok(())));
        }
    }

    #[tokio::test]
    async fn the_longest_piece_is_read_and_a_longer_one_refused() {
        let piece = |len: usize| {
            let mut sent = with_hello(&(len as u16).to_be_bytes());
            sent.resize(sent.len() + len, b'x');
            sent.extend([0, 0]);
            sent
        };
        assert_eq!(
            read(&piece(MAX_PIECE)).await,
            (vec![b'x'; MAX_PIECE], Ok(()))
        );
        // Refused for its length, not as a piece that never becomes whole: that
        // would be an end once proxd has ended its own direction.
        for shut in [false, true] {
            let got = read_to_close(&piece(MAX_PIECE + 1), shut).await;
            assert_eq!(
                got,
                (vec![], Err(io::ErrorKind::InvalidData)),
                "shut {shut}"
            );
        }
    }

    /// What Firecracker leaves of a connection whose destination ended first.
    #[tokio::test]
    async fn a_close_between_two_pieces_is_the_end() {
        for (sent, want) in [(&b""[..], &b""[..]), (b"\0\x03ask", b"ask")] {
            for shut in [false, true] {
                let got = read_to_close(&with_hello(sent), shut).await;
                assert_eq!(got, (want.to_vec(), Ok(())), "{sent:?}, shut {shut}");
            }
        }
        assert_eq!(read(b"").await, (vec![], Ok(())));
    }

    /// Bytes are missing, so it failed, unless proxd ended its own direction: then
    /// Firecracker cut the piece.
    #[tokio::test]
    async fn a_close_inside_a_piece_is_an_error_until_proxd_has_ended() {
        for rest in [&b"\0"[..], b"\0\x05", b"\0\x05mo"] {
            let sent = with_hello(&[b"\0\x03ask", rest].concat());
            for (shut, want) in [(false, Err(io::ErrorKind::InvalidData)), (true, Ok(()))] {
                let got = read_to_close(&sent, shut).await;
                assert_eq!(got, (b"ask".to_vec(), want), "{rest:?}, shut {shut}");
            }
        }
    }

    #[tokio::test]
    async fn bytes_after_the_end_are_an_error() {
        let (got, ended) = read(&with_hello(b"\0\x03ask\0\0\0\x04more\0\0")).await;
        assert_eq!(
            (&got[..], ended),
            (&b"ask"[..], Err(io::ErrorKind::InvalidData))
        );
    }

    /// What an older guest sends, plain, on each of the three ports, and other
    /// first pieces. Nothing of it reaches a door.
    #[tokio::test]
    async fn without_the_greeting_nothing_is_passed_on() {
        for sent in [
            &b"CONNECT example.com:443 HTTP/1.1\r\n\r\n"[..],
            b"GET /v1/models HTTP/1.1\r\n\r\n",
            b"POST /v1/messages HTTP/1.1\r\n\r\n",
            b"\0\0\0\x01\x0b",
            b"\0\x03ask\0\0",
            b"\0\x11proxenos-pieces/2\0\x03ask\0\0",
            b"\0",
            b"\0\x11",
            b"\0\x11proxenos-pieces/",
        ] {
            for shut in [false, true] {
                let failed = Err(io::ErrorKind::InvalidData);
                let got = read_to_close(sent, shut).await;
                assert_eq!(got, (vec![], failed), "{sent:?}, shut {shut}");
            }
        }
    }

    /// The end of the guest's bytes closes nothing in the other direction.
    #[tokio::test]
    async fn an_answer_after_the_end_still_goes_out() {
        let (mut guest, proxd) = tokio::io::duplex(1024);
        let mut door = wrap(proxd);
        guest
            .write_all(&with_hello(b"\0\x03ask\0\0"))
            .await
            .unwrap();
        let mut asked = Vec::new();
        door.read_to_end(&mut asked).await.unwrap();
        assert_eq!(asked, b"ask");
        door.write_all(b"late answer").await.unwrap();
        door.shutdown().await.unwrap();
        let mut got = Vec::new();
        guest.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, b"late answer");
    }

    /// One connection holds at most one piece, however much the guest sends ahead.
    #[tokio::test]
    async fn a_connection_holds_one_piece() {
        let mut sent = HELLO.to_vec();
        for _ in 0..64 {
            sent.extend((MAX_PIECE as u16).to_be_bytes());
            sent.resize(sent.len() + MAX_PIECE, b'x');
        }
        let mut stream = wrap(&sent[..]);
        for _ in 0..64 * MAX_PIECE / 1000 {
            stream.read_exact(&mut [0u8; 1000]).await.unwrap();
            let held = stream.unread.capacity() + stream.piece.capacity();
            assert!(held <= 4 * MAX_PIECE, "{held} bytes held");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// However the guest cuts its bytes into pieces, and however they arrive
        /// and are read, the door reads the same bytes and then the end.
        #[test]
        fn any_cut_reads_the_same(
            pieces in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..300), 0..12),
            arrive in 1usize..64,
            ask in 1usize..64,
        ) {
            let mut sent = HELLO.to_vec();
            for piece in &pieces {
                sent.extend((piece.len() as u16).to_be_bytes());
                sent.extend(piece);
            }
            sent.extend([0, 0]);
            let got = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(async {
                    // `arrive` bytes at a time.
                    let (mut guest, proxd) = tokio::io::duplex(arrive);
                    let mut door = wrap(proxd);
                    let read = async {
                        let mut got: Vec<u8> = Vec::new();
                        let mut buf = vec![0u8; ask];
                        loop {
                            match door.read(&mut buf).await.unwrap() {
                                0 => return got,
                                n => got.extend(&buf[..n]),
                            }
                        }
                    };
                    tokio::join!(async { guest.write_all(&sent).await.unwrap() }, read).1
                });
            prop_assert_eq!(got, pieces.concat());
        }
    }

    /// The first refusal of a sandbox is a WARN, whichever port it came to; later
    /// ones log at debug. A connection that closes without a byte is none.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_greeting_warns_once_per_sandbox() {
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let _guard = tracing::subscriber::set_default(events.clone());
        let id = SandboxId(uuid::Uuid::new_v4());
        let ports = DataPorts::new(id);
        assert_eq!(ports.wrap(&b""[..]).read(&mut [0u8; 8]).await.unwrap(), 0);
        for sent in [&b"\0\x11prox"[..], b"GET / HTTP/1.1\r\n"] {
            let mut stream = ports.wrap(sent);
            assert!(stream.read_u8().await.is_err());
            assert!(stream.read_u8().await.is_err());
        }
        assert_eq!(
            events.snapshot(),
            [
                (tracing::Level::WARN, id.0.to_string()),
                (tracing::Level::DEBUG, id.0.to_string()),
            ]
        );
    }
}
