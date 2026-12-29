// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What one sandbox may hold at its inference channel: open requests, the bytes
//! of their bodies, and connections.
//!
//! A request over a limit waits with its body unread, and is refused after
//! [`WAIT`]. A connection over its limit is closed. Each channel counts for
//! itself, and the host listener has no such limits.
//!
//! What this does not bound: all sandboxes together, and the answers of backends
//! that are not streamed, which are held whole up to their own cap.

use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::Request;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use http_body::{Frame, SizeHint};
use proxenos_routing::ApiFlavor;
use proxenos_types::MAX_REQUEST_BODY_BYTES;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::body::ParseGate;
use crate::error::EndpointError;
use crate::host_key::drop_body;

/// Requests of one sandbox that are open at once, each until proxd has handed the
/// last of its answer to the connection.
const OPEN_REQUESTS: usize = 256;
/// Bytes of request bodies that one sandbox holds at once. Each body counts once,
/// by its length, until the last copy of it is out of memory. There can be two: what
/// the client sent, and what goes out.
const BODY_BYTES: usize = 256 * 1024 * 1024;
/// Connections of one sandbox, idle ones too. One carries one request (`http1.rs`),
/// so this also bounds the requests that wait.
const CONNECTIONS: usize = 288;
/// How long a request waits for room before it is refused.
const WAIT: Duration = Duration::from_secs(30);
/// What a body that declares no length gets at first. Once more has come, it gets
/// the rest of [`MAX_REQUEST_BODY_BYTES`] at once.
const UNDECLARED_FIRST: usize = 4 * 1024 * 1024;
/// A body is kept in pieces of this size, whatever the size of the parts it came in.
const PIECE: usize = 64 * 1024;
/// `Retry-After` of a refusal.
const RETRY_AFTER_SECS: u32 = 5;
/// At most one WARN in this time for each sandbox, and one more when its channel ends.
const LOG_EVERY: Duration = Duration::from_secs(60);

// Some requests can wait, and the largest body fits.
const _: () = assert!(CONNECTIONS > OPEN_REQUESTS && BODY_BYTES >= MAX_REQUEST_BODY_BYTES);
const _: () = assert!(UNDECLARED_FIRST < MAX_REQUEST_BODY_BYTES);
const _: () = assert!(MAX_REQUEST_BODY_BYTES <= u32::MAX as usize);

/// The room of one sandbox's channel.
pub(crate) struct Admission {
    /// Who the channel belongs to, for the log.
    requestor: String,
    requests: Arc<Semaphore>,
    bytes: Arc<Room>,
    connections: Arc<Semaphore>,
    /// Ends the waiting when the channel does.
    shutdown: CancellationToken,
    turned_away: Mutex<TurnedAway>,
}

/// What was turned away in the last minute has its line too.
impl Drop for Admission {
    fn drop(&mut self) {
        let away = self.turned_away.get_mut();
        let away = away.unwrap_or_else(PoisonError::into_inner);
        let (requests, connections) = (away.requests, away.connections);
        if (requests, connections) != (0, 0) {
            self.warn(requests, connections);
        }
    }
}

/// What was turned away since the last WARN.
#[derive(Default)]
struct TurnedAway {
    requests: u64,
    connections: u64,
    logged: Option<Instant>,
}

impl Admission {
    pub(crate) fn new(requestor: String, shutdown: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            requestor,
            requests: Arc::new(Semaphore::new(OPEN_REQUESTS)),
            bytes: Arc::new(Room {
                free: Arc::new(Semaphore::new(BODY_BYTES)),
                freed: Notify::new(),
            }),
            connections: Arc::new(Semaphore::new(CONNECTIONS)),
            shutdown,
            turned_away: Mutex::default(),
        })
    }

    /// A place for one more connection, for as long as it lives. `None`: close it.
    pub(crate) fn connection(&self) -> Option<OwnedSemaphorePermit> {
        let place = self.connections.clone().try_acquire_owned().ok();
        if place.is_none() {
            self.log(|away| away.connections += 1);
        }
        place
    }

    /// Run one request once there is room for it. Its place goes back when the
    /// answer's body is dropped: the last of it is handed to the connection, or the
    /// request is given up.
    pub(crate) async fn run<F: Future<Output = Response>>(
        &self,
        mut request: Request,
        handler: impl FnOnce(Request) -> F,
    ) -> Response {
        let flavor = flavor_of(&request);
        let declared = request.body().size_hint().exact();
        // One that declares more than the cap is refused by the cap.
        let first = declared.map_or(UNDECLARED_FIRST as u64, |length| {
            length.min(MAX_REQUEST_BODY_BYTES as u64)
        });
        let room = async {
            let place = self.requests.clone().acquire_owned().await;
            let place = place.expect("the semaphore is never closed");
            (place, self.bytes.clone().take(first as u32).await)
        };
        let room = tokio::select! {
            biased;
            room = room => Some(room),
            () = self.shutdown.cancelled() => None,
            () = tokio::time::sleep(WAIT) => None,
        };
        let Some((place, bytes)) = room else {
            // A client that sent `Expect` waits for a word before it sends its body,
            // and to read is to give it.
            if !request.headers().contains_key(header::EXPECT) {
                drop_body(request.into_body()).await;
            }
            return self.refuse(flavor);
        };

        let share = Arc::new(bytes);
        if let Some(gate) = request.extensions_mut().get_mut::<ParseGate>() {
            *gate = gate.with_share(share.clone());
        }
        let ran_out = RanOut::default();
        let (head, mut body) = request.into_parts();
        if declared.is_none() {
            body = Body::new(Undeclared {
                body,
                all: self.bytes.clone(),
                share,
                read: 0,
                more: More::Unasked,
                ran_out: ran_out.clone(),
                shutdown: self.shutdown.clone(),
            });
        }
        let body = Body::new(Gathered::new(body));
        let mut response = handler(Request::from_parts(head, body)).await;
        let rest = ran_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(rest) = rest {
            // The handler is done, so the bytes it held are back already.
            drop_body(rest).await;
            response = self.refuse(flavor);
        }
        response.map(|body| {
            Body::new(Held {
                body,
                _place: place,
            })
        })
    }

    /// The answer to a request that got no room: in time, or before the channel ended.
    /// What was left of its body has been read, else the connection would close on
    /// unread bytes, and a client that is still sending would see a reset and not the
    /// answer.
    fn refuse(&self, flavor: ApiFlavor) -> Response {
        if self.shutdown.is_cancelled() {
            let why = "the inference endpoint is stopping";
            return EndpointError::service_unavailable(flavor, why).into_response();
        }
        self.log(|away| away.requests += 1);
        EndpointError::too_many_requests(
            flavor,
            "too many inference requests are open in this sandbox, or their bodies are too large \
             together; try again when one has ended",
        )
        .with_retry_after(RETRY_AFTER_SECS)
        .into_response()
    }

    fn log(&self, count: impl FnOnce(&mut TurnedAway)) {
        let mut away = self
            .turned_away
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        count(&mut away);
        if let Some((requests, connections)) = away.due() {
            self.warn(requests, connections);
        }
    }

    fn warn(&self, requests: u64, connections: u64) {
        tracing::warn!(
            requestor = %self.requestor,
            requests,
            connections,
            "inference channel full: refused since the last such line"
        );
    }
}

/// What is left of a body when there is no room for it, for [`Admission::run`] to read
/// off.
type RanOut = Arc<Mutex<Option<Body>>>;

impl TurnedAway {
    /// The counts for a line in the log, which starts them anew. `None` while the
    /// last line is less than [`LOG_EVERY`] old.
    fn due(&mut self) -> Option<(u64, u64)> {
        let now = Instant::now();
        if self.logged.is_some_and(|last| now - last < LOG_EVERY) {
            return None;
        }
        let counts = (self.requests, self.connections);
        *self = Self {
            logged: Some(now),
            ..Self::default()
        };
        Some(counts)
    }
}

/// The API whose error shape the client reads. What is neither gets OpenAI's, as
/// `/v1/models` does.
fn flavor_of(request: &Request) -> ApiFlavor {
    match request.uri().path() {
        "/v1/messages" => ApiFlavor::Anthropic,
        _ => ApiFlavor::OpenAiCompatible,
    }
}

/// The [`BODY_BYTES`] of one sandbox. Whoever fits goes in: a semaphore's own queue
/// would keep what is free for a large body that waits, and hold up every small one
/// behind it.
struct Room {
    free: Arc<Semaphore>,
    /// Wakes all who wait: some bytes are back.
    freed: Notify,
}

impl Room {
    async fn take(self: Arc<Self>, bytes: u32) -> Share {
        loop {
            let mut freed = pin!(self.freed.notified());
            // Before the look, so that nothing given back after it is missed.
            freed.as_mut().enable();
            if let Ok(held) = self.free.clone().try_acquire_many_owned(bytes) {
                return Share {
                    held: Mutex::new(Some(held)),
                    room: self.clone(),
                };
            }
            freed.await;
        }
    }
}

/// One request's bytes in its sandbox's [`BODY_BYTES`]. They go back when the
/// last holder is gone. The request holds them until proxd begins to answer the
/// client: a backend's streamed answer passes at once, one that is not streamed is
/// gathered first. A text that goes out to a backend (`ParseGate::rewrite_model`)
/// holds them until that backend begins to answer.
pub(crate) struct Share {
    /// `None` only while it is dropped.
    held: Mutex<Option<OwnedSemaphorePermit>>,
    room: Arc<Room>,
}

impl Share {
    fn grow(&self, more: Self) {
        if let (Some(held), Some(more)) = (self.lock().as_mut(), more.lock().take()) {
            held.merge(more);
        }
    }

    /// Give back all but `read` bytes.
    fn shrink_to(&self, read: usize) {
        if let Some(held) = self.lock().as_mut() {
            let spare = held.num_permits().saturating_sub(read);
            drop(held.split(spare));
        }
        self.room.freed.notify_waiters();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<OwnedSemaphorePermit>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        // First the bytes, then the word that they are back.
        drop(self.lock().take());
        self.room.freed.notify_waiters();
    }
}

/// The body of a request that declares no length.
struct Undeclared {
    body: Body,
    all: Arc<Room>,
    share: Arc<Share>,
    read: usize,
    more: More,
    /// Gets what is left when there was no room for it in time, or before the channel
    /// ended.
    ran_out: RanOut,
    shutdown: CancellationToken,
}

/// The room beyond [`UNDECLARED_FIRST`].
enum More {
    Unasked,
    Waiting(BoxFuture<'static, Option<Share>>),
    Given,
}

impl HttpBody for Undeclared {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let this = &mut *self;
        if this.read > UNDECLARED_FIRST && matches!(this.more, More::Unasked) {
            let rest = (MAX_REQUEST_BODY_BYTES - UNDECLARED_FIRST) as u32;
            let rest = this.all.clone().take(rest);
            let shutdown = this.shutdown.clone();
            this.more = More::Waiting(Box::pin(async move {
                // The room first: a channel that ends lets what runs come to its end.
                tokio::select! {
                    biased;
                    rest = rest => Some(rest),
                    () = shutdown.cancelled() => None,
                    () = tokio::time::sleep(WAIT) => None,
                }
            }));
        }
        if let More::Waiting(rest) = &mut this.more {
            let Some(rest) = ready!(rest.as_mut().poll(cx)) else {
                let rest = std::mem::take(&mut this.body);
                let mut ran_out = this.ran_out.lock().unwrap_or_else(PoisonError::into_inner);
                *ran_out = Some(rest);
                let why = "no room for the rest of the body";
                return Poll::Ready(Some(Err(axum::Error::new(why))));
            };
            this.share.grow(rest);
            this.more = More::Given;
        }
        let frame = ready!(Pin::new(&mut this.body).poll_frame(cx));
        match &frame {
            Some(Ok(frame)) => this.read += frame.data_ref().map_or(0, Bytes::len),
            Some(Err(_)) => {}
            None => this.share.shrink_to(this.read),
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A request's body in pieces of [`PIECE`] bytes; only the last may be smaller. The
/// extractor keeps each part that arrives until the body is whole, at 32 bytes and a
/// hold on the buffer it was read into, so a body in parts of one byte would take
/// about 38 times its length (measured on macOS). A large part is copied too: its
/// buffer may be several times as large.
struct Gathered {
    body: Body,
    piece: Vec<u8>,
    /// What came with the last part and is in no piece yet.
    left: Bytes,
    ended: bool,
}

impl Gathered {
    fn new(body: Body) -> Self {
        Self {
            body,
            piece: Vec::new(),
            left: Bytes::new(),
            ended: false,
        }
    }

    fn take_piece(&mut self) -> Bytes {
        let mut piece = std::mem::take(&mut self.piece);
        piece.shrink_to_fit();
        piece.into()
    }
}

impl HttpBody for Gathered {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let this = &mut *self;
        loop {
            if !this.left.is_empty() {
                if this.piece.capacity() == 0 {
                    this.piece.reserve_exact(PIECE);
                }
                let room = PIECE - this.piece.len();
                let part = this.left.split_to(room.min(this.left.len()));
                this.piece.extend_from_slice(&part);
                if this.piece.len() == PIECE {
                    return Poll::Ready(Some(Ok(Frame::data(this.take_piece()))));
                }
                continue;
            }
            if this.ended {
                if this.piece.is_empty() {
                    return Poll::Ready(None);
                }
                return Poll::Ready(Some(Ok(Frame::data(this.take_piece()))));
            }
            match ready!(Pin::new(&mut this.body).poll_frame(cx)) {
                // Nobody reads a request's trailers.
                Some(Ok(frame)) => this.left = frame.into_data().unwrap_or_default(),
                Some(Err(error)) => return Poll::Ready(Some(Err(error))),
                None => this.ended = true,
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.left.is_empty() && self.piece.is_empty() && self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let held = (self.piece.len() + self.left.len()) as u64;
        let rest = self.body.size_hint();
        let mut hint = SizeHint::new();
        hint.set_lower(rest.lower() + held);
        if let Some(upper) = rest.upper() {
            hint.set_upper(upper + held);
        }
        hint
    }
}

/// An answer's body, with the place of its request.
struct Held {
    body: Body,
    _place: OwnedSemaphorePermit,
}

impl HttpBody for Held {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::future::ready;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::body::to_bytes;
    use axum::extract::DefaultBodyLimit;
    use axum::extract::rejection::BytesRejection;
    use axum::http::{HeaderValue, StatusCode};
    use axum::routing::post;
    use futures_util::{FutureExt, StreamExt, stream};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
    use tokio::sync::mpsc;

    use super::*;
    use crate::{Attribution, ChannelListener};

    const MIB: usize = 1024 * 1024;
    /// For what must happen: no slow machine fails this.
    const LONG: Duration = Duration::from_secs(20);

    fn room() -> (Arc<Admission>, CancellationToken) {
        let shutdown = CancellationToken::new();
        (
            Admission::new("sandbox:1".into(), shutdown.clone()),
            shutdown,
        )
    }

    impl Admission {
        /// Open requests, bytes of bodies, connections.
        fn held(&self) -> (usize, usize, usize) {
            (
                OPEN_REQUESTS - self.requests.available_permits(),
                BODY_BYTES - self.bytes.free.available_permits(),
                CONNECTIONS - self.connections.available_permits(),
            )
        }

        async fn until_held(&self, wanted: (usize, usize, usize)) {
            for _ in 0..2000 {
                if self.held() == wanted {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("held {:?}, wanted {wanted:?}", self.held());
        }
    }

    /// A body that declares a length and holds nothing.
    struct Declared(usize);

    impl HttpBody for Declared {
        type Data = Bytes;
        type Error = Infallible;

        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
            Poll::Ready(None)
        }

        fn size_hint(&self) -> SizeHint {
            SizeHint::with_exact(self.0 as u64)
        }
    }

    /// `mib` pieces of 1 MiB, without a declared length.
    fn undeclared(mib: usize) -> Body {
        let piece = Bytes::from(vec![b'x'; MIB]);
        Body::from_stream(stream::iter(vec![Ok::<_, Infallible>(piece); mib]))
    }

    fn request(path: &str, body: Body) -> Request {
        let mut request = Request::post(path).body(body).unwrap();
        request.extensions_mut().insert(ParseGate::default());
        request
    }

    /// An open request, and the gate that holds its bytes.
    async fn open(room: &Admission, body: Body) -> (Response, ParseGate) {
        let mut gate = None;
        let answer = room.run(request("/v1/messages", body), |request| {
            gate = request.extensions().get::<ParseGate>().cloned();
            ready(Response::default())
        });
        let answer = answer.await;
        (answer, gate.expect("the handler ran"))
    }

    async fn is_refused(room: &Admission, path: &str, body: Body) -> serde_json::Value {
        let started = Instant::now();
        let ran = |_| async { panic!("the handler ran") };
        let refused = room.run(request(path, body), ran).await;
        assert_eq!(started.elapsed(), WAIT);
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(refused.headers()[header::RETRY_AFTER], "5");
        let text = to_bytes(refused.into_body(), MIB).await.unwrap();
        serde_json::from_slice(&text).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn the_257th_request_waits_30_s_and_is_refused() {
        let (room, _) = room();
        let mut held = Vec::new();
        for _ in 0..256 {
            held.push(open(&room, Body::empty()).await.0);
        }
        let anthropic = is_refused(&room, "/v1/messages", Body::empty()).await;
        assert_eq!(anthropic["type"], "error");
        assert_eq!(anthropic["error"]["type"], "rate_limit_error");
        let openai = is_refused(&room, "/v1/chat/completions", Body::empty()).await;
        assert_eq!(openai["error"]["type"], "rate_limit_error");
        assert!(openai.get("type").is_none());

        let mut next = pin!(open(&room, Body::empty()));
        assert!(next.as_mut().now_or_never().is_none());
        held.pop();
        assert_eq!(next.await.0.status(), StatusCode::OK);
        assert_eq!(room.held().0, 255);
    }

    /// 256 MiB together. The bytes go back when the request's gate is gone, not
    /// with its answer.
    #[tokio::test(start_paused = true)]
    async fn bodies_that_do_not_fit_together_wait() {
        let (room, _) = room();
        let mut gates = Vec::new();
        for _ in 0..4 {
            gates.push(open(&room, Body::new(Declared(64 * MIB))).await.1);
        }
        assert_eq!(room.held(), (0, 256 * MIB, 0));
        is_refused(&room, "/v1/messages", Body::new(Declared(1))).await;
        // Nothing to hold, nothing to wait for.
        open(&room, Body::empty()).await;

        let mut next = pin!(open(&room, Body::new(Declared(1))));
        assert!(next.as_mut().now_or_never().is_none());
        gates.pop();
        let (_, gate) = next.await;
        assert_eq!(room.held(), (0, 192 * MIB + 1, 0));
        drop((gates, gate));

        // Over the cap: it is read up to the cap, and refused there.
        let (_, _gate) = open(&room, Body::new(Declared(100 * MIB))).await;
        assert_eq!(room.held(), (0, 64 * MIB, 0));
    }

    /// Without a length: 4 MiB, then all 64, and in the end what it was.
    #[tokio::test(start_paused = true)]
    async fn a_body_without_a_length_holds_what_it_may_become() {
        let (room, _) = room();
        for (mib, at_most) in [(1, 4), (4, 4), (6, 64)] {
            let mut most = 0;
            let mut kept = None;
            let answer = room.run(request("/v1/messages", undeclared(mib)), |request| {
                kept = request.extensions().get::<ParseGate>().cloned();
                let mut pieces = request.into_body().into_data_stream();
                let (room, most) = (&room, &mut most);
                async move {
                    let mut read = 0;
                    while let Some(piece) = pieces.next().await {
                        read += piece.unwrap().len();
                        *most = room.held().1.max(*most);
                    }
                    assert_eq!((read, room.held().1), (mib * MIB, mib * MIB));
                    Response::default()
                }
            });
            assert_eq!(answer.await.status(), StatusCode::OK);
            assert_eq!(most, at_most * MIB, "{mib} MiB");
            drop(kept);
            assert_eq!(room.held(), (0, 0, 0));
        }
    }

    /// Whatever the size of the parts it came in, and with every byte in its place.
    #[tokio::test]
    async fn a_body_reaches_the_handler_in_large_pieces() {
        let (room, _) = room();
        let sent: Vec<u8> = (0..PIECE * 3 + 5).map(|i| (i % 251) as u8).collect();
        for size in [1, 1000, PIECE - 1, PIECE + 1, sent.len()] {
            let parts = sent.chunks(size).map(Bytes::copy_from_slice);
            let parts: Vec<_> = parts.map(Ok::<_, Infallible>).collect();
            let body = Body::from_stream(stream::iter(parts));
            let answer = room.run(request("/v1/messages", body), |request| async {
                let pieces = request.into_body().into_data_stream();
                let pieces: Vec<Bytes> = pieces.map(Result::unwrap).collect().await;
                assert!(pieces.concat() == sent, "parts of {size}");
                let (_, all_but_last) = pieces.split_last().unwrap();
                assert!(all_but_last.iter().all(|piece| piece.len() == PIECE));
                Response::default()
            });
            assert_eq!(answer.await.status(), StatusCode::OK);
        }
    }

    /// The same over a connection that hands over one byte at a time, with a declared
    /// length and without.
    #[tokio::test]
    async fn a_body_that_trickles_in_is_one_piece() {
        let pieces = |request: Request| async {
            let pieces = request.into_body().into_data_stream().count().await;
            format!("{pieces} piece")
        };
        let channel = Channel::over(Router::new().route("/", post(pieces)));
        let declared = format!("Content-Length: 3000\r\n\r\n{}", "x".repeat(3000));
        let chunks = "1\r\nx\r\n".repeat(3000);
        let undeclared = format!("Transfer-Encoding: chunked\r\n\r\n{chunks}0\r\n\r\n");
        for rest in [declared, undeclared] {
            let (mut ours, theirs) = tokio::io::duplex(1);
            channel.connect.send(theirs).await.unwrap();
            let request = format!("POST / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{rest}");
            ours.write_all(request.as_bytes()).await.unwrap();
            let mut answer = String::new();
            let read = tokio::time::timeout(LONG, ours.read_to_string(&mut answer));
            read.await.expect("no end of the answer").unwrap();
            assert!(answer.ends_with("\r\n\r\n1 piece"), "{answer}");
        }
        channel.end().await;
    }

    /// One that needs more room than there is reads a refusal, whatever the handler
    /// made of the body's end.
    #[tokio::test(start_paused = true)]
    async fn a_body_that_outgrows_the_room_is_refused_after_30_s() {
        let (room, _) = room();
        let mut gates = Vec::new();
        for _ in 0..4 {
            gates.push(open(&room, Body::new(Declared(50 * MIB))).await.1);
        }
        let started = Instant::now();
        let request = request("/v1/messages", undeclared(5));
        let answer = room.run(request, |request| async {
            let read = to_bytes(request.into_body(), usize::MAX).await;
            assert!(read.is_err());
            StatusCode::BAD_REQUEST.into_response()
        });
        assert_eq!(answer.await.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(started.elapsed(), WAIT);
        assert_eq!(room.held(), (0, 200 * MIB, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_channel_that_ends_ends_the_waiting() {
        let (room, shutdown) = room();
        let _held: Vec<_> = stream::iter(0..256)
            .then(|_| open(&room, Body::empty()))
            .collect()
            .await;
        let started = Instant::now();
        let ran = |_| async { panic!("the handler ran") };
        let waiting = room.run(request("/v1/messages", Body::empty()), ran);
        let (answer, ()) = tokio::join!(waiting, async { shutdown.cancel() });
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// The wait for the rest of a body without a length too.
    #[tokio::test(start_paused = true)]
    async fn a_channel_that_ends_ends_the_wait_for_the_rest() {
        let (room, shutdown) = room();
        let mut gates = Vec::new();
        for _ in 0..4 {
            gates.push(open(&room, Body::new(Declared(50 * MIB))).await.1);
        }
        let started = Instant::now();
        let request = request("/v1/messages", undeclared(5));
        let waiting = room.run(request, |request| async {
            let read = to_bytes(request.into_body(), usize::MAX).await;
            assert!(read.is_err());
            StatusCode::BAD_REQUEST.into_response()
        });
        let (answer, ()) = tokio::join!(waiting, async { shutdown.cancel() });
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// A body whose first `mib` MiB come at once and the rest never.
    fn stops_after(mib: usize) -> Body {
        let piece = Ok::<_, Infallible>(Bytes::from(vec![b'x'; MIB]));
        Body::from_stream(stream::iter(vec![piece; mib]).chain(stream::pending()))
    }

    /// The rest of a refused body is read for 5 s at most, also when the channel ends;
    /// proxd does not wait for a channel's task. Meanwhile the request holds no bytes.
    /// Its place it keeps, if it got one.
    #[tokio::test(start_paused = true)]
    async fn a_refused_body_is_read_for_five_seconds_and_holds_no_bytes() {
        let (seconds, full) = (Duration::from_secs, 4 * 50 * MIB);
        for (mib, ends, answered, status) in [
            (0, false, 35, StatusCode::TOO_MANY_REQUESTS),
            (5, false, 35, StatusCode::TOO_MANY_REQUESTS),
            (5, true, 5, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let (room, shutdown) = room();
            let mut gates = Vec::new();
            for _ in 0..4 {
                gates.push(open(&room, Body::new(Declared(50 * MIB))).await.1);
            }
            if mib == 0 {
                gates.push(open(&room, Body::new(Declared(56 * MIB))).await.1);
            }
            let full = if mib == 0 { full + 56 * MIB } else { full };
            let started = Instant::now();
            let request = request("/v1/messages", stops_after(mib));
            let waiting = room.run(request, |request| async {
                let read = to_bytes(request.into_body(), usize::MAX).await;
                assert!(read.is_err());
                StatusCode::BAD_REQUEST.into_response()
            });
            let look = async {
                if ends {
                    shutdown.cancel();
                }
                tokio::time::sleep(seconds(answered - 1)).await;
                let held = (usize::from(mib > 0), full, 0);
                assert_eq!(room.held(), held, "{mib} {ends}");
            };
            let (answer, ()) = tokio::join!(waiting, look);
            assert_eq!(answer.status(), status);
            assert_eq!(started.elapsed(), seconds(answered), "{mib} {ends}");
        }
    }

    /// A client that sent `Expect` has not sent its body: it is refused at once.
    #[tokio::test(start_paused = true)]
    async fn a_client_that_waits_for_a_word_is_refused_without_its_body() {
        let (room, _shutdown) = room();
        let mut gates = Vec::new();
        for _ in 0..4 {
            gates.push(open(&room, Body::new(Declared(64 * MIB))).await.1);
        }
        let started = Instant::now();
        let mut request = request("/v1/messages", stops_after(0));
        let expect = HeaderValue::from_static("100-continue");
        request.headers_mut().insert(header::EXPECT, expect);
        let ran = |_| async { panic!("the handler ran") };
        let refused = room.run(request, ran).await;
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(started.elapsed(), WAIT);
    }

    /// Many clients write their whole body before they read. Over TCP, 32 MiB, far more
    /// than the sockets' buffers hold: refused before the body is read, in the middle of
    /// it, and because the channel ends. Each client gets its answer.
    #[tokio::test]
    async fn a_client_that_still_sends_gets_its_refusal() {
        for (chunked, ends, status) in [(false, false, 429), (true, false, 429), (false, true, 503)]
        {
            let (room, shutdown) = room();
            let mut gates = Vec::new();
            for mib in [64, 64, 64, if chunked { 1 } else { 64 }] {
                gates.push(open(&room, Body::new(Declared(mib * MIB))).await.1);
            }
            let read = Arc::new(AtomicUsize::new(0));
            let counted = read.clone();
            let count = move |request: Request| async move {
                let mut pieces = request.into_body().into_data_stream();
                while let Some(Ok(piece)) = pieces.next().await {
                    counted.fetch_add(piece.len(), Ordering::Relaxed);
                }
            };
            let app = Router::new().route("/", post(count));
            let (who, gate) = (Attribution::HostLoopback, ParseGate::default());
            let app = crate::with_room(app, who, gate, room.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = crate::http1::serve(listener, app, room.clone(), shutdown.clone());
            let server = tokio::spawn(server);

            let client = tokio::spawn(async move {
                let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
                let (length, body) = if chunked {
                    ("Transfer-Encoding: chunked", b"100000\r\n".to_vec())
                } else {
                    ("Content-Length: 33554432", Vec::new())
                };
                let head = format!("POST / HTTP/1.1\r\nHost: x\r\n{length}\r\n\r\n");
                client.write_all(head.as_bytes()).await?;
                let mut part = body;
                part.extend(vec![b'x'; MIB]);
                if chunked {
                    part.extend(b"\r\n");
                }
                for _ in 0..32 {
                    client.write_all(&part).await?;
                }
                if chunked {
                    client.write_all(b"0\r\n\r\n").await?;
                }
                let mut answer = [0; 12];
                client.read_exact(&mut answer).await?;
                std::io::Result::Ok(String::from_utf8_lossy(&answer).into_owned())
            });
            // It waits: for its bytes, or for the rest of them.
            while room.held().0 == 0 || (chunked && read.load(Ordering::Relaxed) < 4 * MIB) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            if ends {
                shutdown.cancel();
            } else {
                tokio::time::pause();
                tokio::time::advance(WAIT).await;
                tokio::time::resume();
            }
            let answer = tokio::time::timeout(LONG, client).await.unwrap().unwrap();
            assert_eq!(answer.unwrap(), format!("HTTP/1.1 {status}"));
            shutdown.cancel();
            tokio::time::timeout(LONG, server).await.unwrap().unwrap();
        }
    }

    /// But a body for which there is room is read to its end: what runs may finish.
    #[tokio::test(start_paused = true)]
    async fn a_channel_that_ends_lets_a_running_body_have_free_room() {
        let (room, shutdown) = room();
        let request = request("/v1/messages", undeclared(6));
        let answer = room.run(request, |request| async {
            shutdown.cancel();
            let read = to_bytes(request.into_body(), usize::MAX).await;
            assert_eq!(read.unwrap().len(), 6 * MIB);
            Response::default()
        });
        assert_eq!(answer.await.status(), StatusCode::OK);
    }

    /// Three connections too many at once: one line at the first, and one for the
    /// other two when the channel ends.
    #[test]
    fn the_last_refusals_have_a_line_when_the_channel_ends() {
        let log = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::new(log.reopen().unwrap()))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let (room, _) = room();
            let held: Vec<_> = (0..291).map_while(|_| room.connection()).collect();
            assert_eq!(held.len(), 288);
            assert!(room.connection().is_none() && room.connection().is_none());
        });
        let log = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(log.matches("inference channel full").count(), 2, "{log}");
        assert!(log.contains("connections=1"), "{log}");
        assert!(log.contains("connections=2"), "{log}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_thousand_refusals_in_a_minute_are_one_line() {
        let mut away = TurnedAway::default();
        let mut lines = Vec::new();
        for _ in 0..1000 {
            away.requests += 1;
            lines.extend(away.due());
            tokio::time::advance(LOG_EVERY / 1001).await;
        }
        assert_eq!(lines, [(1, 0)]);
        tokio::time::advance(LOG_EVERY).await;
        away.connections += 1;
        assert_eq!(away.due(), Some((999, 1)));
    }

    /// What goes out to a backend holds the bytes until the backend begins to answer,
    /// also when nothing else of the request is left: reqwest keeps the text that
    /// long.
    #[tokio::test]
    async fn an_outgoing_text_holds_the_bytes_until_the_answer_begins() {
        let (room, _) = room();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let text = format!(r#"{{"x":"{}"}}"#, "x".repeat(32 * MIB));
        let (answer, gate) = open(&room, Body::new(Declared(text.len()))).await;
        let out = gate.rewrite_model(text.as_bytes(), "m").await.unwrap();
        drop((answer, gate));
        let sent = tokio::spawn(
            crate::dispatch_clients()
                .unwrap()
                .direct
                .post(url)
                .body(out)
                .send(),
        );
        let (mut backend, _) = listener.accept().await.unwrap();
        let mut read = 0;
        let mut piece = vec![0; MIB];
        while read < text.len() {
            read += backend.read(&mut piece).await.unwrap();
            assert_eq!(room.held(), (0, text.len(), 0));
        }
        let head = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n";
        backend.write_all(head).await.unwrap();
        let _answer = sent.await.unwrap().unwrap();
        room.until_held((0, 0, 0)).await;
    }

    /// A channel over a router of its own, with the limits of a sandbox.
    struct Channel {
        room: Arc<Admission>,
        connect: mpsc::Sender<DuplexStream>,
        server: tokio::task::JoinHandle<()>,
    }

    impl Channel {
        fn over(app: Router) -> Self {
            let (room, shutdown) = room();
            let (connect, accepted) = mpsc::channel(8);
            let listener = ChannelListener::new(accepted, shutdown.clone());
            let (who, gate) = (Attribution::HostLoopback, ParseGate::default());
            let app = crate::with_room(app, who, gate, room.clone());
            let server = crate::http1::serve(listener, app, room.clone(), shutdown);
            Self {
                room,
                connect,
                server: tokio::spawn(server),
            }
        }

        async fn connection(&self) -> DuplexStream {
            let (ours, theirs) = tokio::io::duplex(64 * 1024);
            self.connect.send(theirs).await.unwrap();
            ours
        }

        /// A request that declares `declared` bytes and sends `body`.
        async fn send(&self, path: &str, declared: usize, body: &str) -> DuplexStream {
            let mut connection = self.connection().await;
            let request = format!(
                "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {declared}\r\n\r\n{body}"
            );
            connection.write_all(request.as_bytes()).await.unwrap();
            connection
        }

        async fn end(self) {
            drop(self.connect);
            tokio::time::timeout(LONG, self.server)
                .await
                .unwrap()
                .unwrap();
        }
    }

    /// What the server sends next; empty if it has closed the connection.
    async fn answer(connection: &mut DuplexStream) -> String {
        let mut text = vec![0; 1024];
        let read = tokio::time::timeout(LONG, connection.read(&mut text));
        let read = read.await.expect("neither an answer nor an end").unwrap();
        String::from_utf8_lossy(&text[..read]).into_owned()
    }

    /// Every way out gives all back: answered, refused by the cap, cut off in the
    /// body, streamed to the end, and left in the middle of a stream.
    #[tokio::test]
    async fn each_way_out_gives_back_what_the_request_held() {
        async fn read(body: Result<Bytes, BytesRejection>) -> Response {
            match body {
                Ok(body) => body.into_response(),
                Err(rejection) => rejection.into_response(),
            }
        }
        /// A piece, then what the body says: an end, or a stream that never ends.
        async fn piecewise(body: Bytes) -> Body {
            let first = stream::iter([Ok::<_, Infallible>(Bytes::from("piece"))]);
            match &body[..] {
                b"end" => Body::from_stream(first),
                _ => Body::from_stream(first.chain(stream::pending())),
            }
        }
        let app = Router::new()
            .route("/read", post(read))
            .route("/piecewise", post(piecewise))
            .layer(DefaultBodyLimit::max(100));
        let channel = Channel::over(app);
        let room = channel.room.clone();

        let mut answered = channel.send("/read", 3, "abc").await;
        assert!(answer(&mut answered).await.contains("200 OK"));
        room.until_held((0, 0, 1)).await;
        drop(answered);

        let mut over_the_cap = channel.send("/read", 101, &"x".repeat(101)).await;
        assert!(answer(&mut over_the_cap).await.contains("413"));
        drop(over_the_cap);
        room.until_held((0, 0, 0)).await;

        let cut_off = channel.send("/read", 50, "abc").await;
        room.until_held((1, 50, 1)).await;
        drop(cut_off);
        room.until_held((0, 0, 0)).await;

        let mut to_the_end = channel.send("/piecewise", 3, "end").await;
        assert!(answer(&mut to_the_end).await.contains("200 OK"));
        room.until_held((0, 0, 1)).await;
        drop(to_the_end);

        // The bytes are back while the answer still runs; its place is not.
        let mut left = channel.send("/piecewise", 3, "run").await;
        assert!(answer(&mut left).await.contains("200 OK"));
        room.until_held((1, 0, 1)).await;
        drop(left);
        room.until_held((0, 0, 0)).await;
        channel.end().await;
    }

    #[tokio::test]
    async fn the_289th_connection_is_closed() {
        let channel = Channel::over(Router::new());
        let mut held = Vec::new();
        for _ in 0..288 {
            held.push(channel.connection().await);
        }
        channel.room.until_held((0, 0, 288)).await;
        let mut one_too_many = channel.connection().await;
        assert_eq!(answer(&mut one_too_many).await, "");

        held.pop();
        channel.room.until_held((0, 0, 287)).await;
        let mut next = channel.send("/", 0, "").await;
        assert!(answer(&mut next).await.contains("404"));
        drop((held, next));
        channel.end().await;
    }

    /// Else it would keep one of the 288 places for as long as its client liked. One
    /// that is used again in time stays.
    #[tokio::test(start_paused = true)]
    async fn a_connection_without_a_next_request_is_closed_after_two_minutes() {
        let again = b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n";
        let channel = Channel::over(Router::new().route("/", post(|| ready("ok"))));
        let mut silent = channel.connection().await;
        let mut half = channel.connection().await;
        half.write_all(&again[..20]).await.unwrap();
        let mut used = channel.send("/", 0, "").await;
        assert!(answer(&mut used).await.contains("200 OK"));

        for _ in 0..3 {
            tokio::time::sleep(Duration::from_secs(100)).await;
            used.write_all(again).await.unwrap();
            assert!(answer(&mut used).await.contains("200 OK"));
        }
        channel.room.until_held((0, 0, 1)).await;
        assert_eq!(answer(&mut silent).await, "");
        assert_eq!(answer(&mut half).await, "");
        tokio::time::sleep(Duration::from_secs(121)).await;
        channel.room.until_held((0, 0, 0)).await;
        channel.end().await;
    }

    /// It is over the limit and they are not: what is free is not kept for it.
    #[tokio::test(start_paused = true)]
    async fn small_bodies_pass_a_large_one_that_waits() {
        let (room, _) = room();
        let mut gates = Vec::new();
        for _ in 0..4 {
            gates.push(open(&room, Body::new(Declared(50 * MIB))).await.1);
        }
        let started = Instant::now();
        let mut large = pin!(open(&room, Body::new(Declared(64 * MIB))));
        assert!(large.as_mut().now_or_never().is_none());
        for _ in 0..3 {
            let (small, _) = open(&room, Body::new(Declared(MIB))).await;
            assert_eq!(small.status(), StatusCode::OK);
        }
        assert!(large.as_mut().now_or_never().is_none());
        gates.pop();
        assert_eq!(large.await.0.status(), StatusCode::OK);
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    /// A body that turns out smaller than it could have been lets the next one in as soon
    /// as it has ended, while its own request still runs.
    #[tokio::test(start_paused = true)]
    async fn what_a_body_did_not_need_lets_the_next_one_in() {
        let (room, _) = room();
        let mut gates = Vec::new();
        for _ in 0..3 {
            gates.push(open(&room, Body::new(Declared(64 * MIB))).await.1);
        }
        let started = Instant::now();
        // One MiB a second, six in all: after the fifth it holds all that is left.
        let body = stream::iter(0..6).then(|_| async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok::<_, Infallible>(Bytes::from(vec![b'x'; MIB]))
        });
        let request = request("/v1/messages", Body::from_stream(body));
        let runs_on = room.run(request, |request| async {
            // It holds what the body took for as long as the request runs.
            let _gate = request.extensions().get::<ParseGate>().cloned();
            let _read = to_bytes(request.into_body(), usize::MAX).await;
            std::future::pending().await
        });
        let next = async {
            tokio::time::sleep(Duration::from_millis(5500)).await;
            assert_eq!(room.held().1, 256 * MIB);
            let _next = open(&room, Body::new(Declared(50 * MIB))).await;
            assert_eq!(room.held().1, (192 + 6 + 50) * MIB);
            started.elapsed()
        };
        tokio::select! {
            _ = runs_on => panic!("it has no answer"),
            waited = next => assert_eq!(waited, Duration::from_secs(6)),
        }
    }

    /// A client that stops for five minutes in the middle of an answer, or just before
    /// its end, gets it whole. In the middle the two minutes for the next request do not
    /// run. Just before the end they do, and close the connection; the client gets the
    /// rest all the same, because it is in the pipe already.
    #[tokio::test(start_paused = true)]
    async fn a_client_that_reads_slowly_gets_its_whole_answer() {
        async fn whole() -> Body {
            Body::from(vec![b'x'; 4 * MIB])
        }
        async fn streamed() -> Body {
            let piece = Ok::<_, Infallible>(Bytes::from(vec![b'x'; MIB]));
            Body::from_stream(stream::iter(vec![piece; 4]))
        }
        let app = Router::new().route("/whole", post(whole));
        let channel = Channel::over(app.route("/streamed", post(streamed)));
        for path in ["/whole", "/streamed"] {
            for stops_at in [1000, 4 * MIB - 1000] {
                let mut slow = channel.send(path, 0, "").await;
                let mut answer = vec![0; stops_at];
                slow.read_exact(&mut answer).await.unwrap();
                tokio::time::sleep(Duration::from_secs(300)).await;
                slow.read_to_end(&mut answer).await.unwrap();
                // No head of an answer holds an x.
                let got = answer.iter().filter(|byte| **byte == b'x').count();
                assert_eq!(got, 4 * MIB, "{path}, stopped at {stops_at}");
            }
        }
        channel.end().await;
    }

    /// A backend that never answers looks like one that takes long, so only the
    /// client ends such a request.
    #[tokio::test]
    async fn a_client_that_hangs_up_on_a_silent_backend_gives_its_place_back() {
        let silent = |_: Bytes| std::future::pending::<()>();
        let channel = Channel::over(Router::new().route("/", post(silent)));
        let waiting = channel.send("/", 3, "abc").await;
        channel.room.until_held((1, 3, 1)).await;
        drop(waiting);
        channel.room.until_held((0, 0, 0)).await;
        channel.end().await;
    }

    /// A client that gives up while it waits leaves the queue at once if its request
    /// had arrived whole. Else hyper does not look for its end, and it leaves when
    /// its turn comes.
    #[tokio::test]
    async fn a_client_that_hangs_up_leaves_the_queue() {
        let channel = Channel::over(Router::new().route("/", post(|_: Bytes| ready(()))));
        let mut held = Vec::new();
        for _ in 0..256 {
            held.push(channel.send("/", 1, "").await);
        }
        channel.room.until_held((256, 256, 256)).await;
        let whole = channel.send("/", 0, "").await;
        channel.room.until_held((256, 256, 257)).await;
        drop(whole);
        channel.room.until_held((256, 256, 256)).await;

        let half = channel.send("/", 5, "abc").await;
        channel.room.until_held((256, 256, 257)).await;
        drop(half);
        held.pop();
        channel.room.until_held((255, 255, 255)).await;
        drop(held);
        channel.end().await;
    }
}
