// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/coord/1` protocol (byzantion/2.1) — the shared prost types
//! and stream framing for agora's coordination service: membership fetch
//! with bidirectional epoch reconciliation, any-member publish,
//! server-initiated push-notify, and the advisory NodeAddr directory.
//!
//! Message SEMANTICS are a two-way door behind the ALPN version; the wire
//! discipline is not: **tags are append-only from birth** (like every proto
//! surface in the tree), and a semantic break is a new
//! `proxenos/coord/<n+1>`, never a reinterpretation of these tags.
//!
//! # Who speaks, on which side
//!
//! Requests are client-opened bidi streams (one request frame → one
//! response frame → close; a seat that serves them gives none to a peer its
//! carrier check refuses); [`Notify`] is the one server-initiated message —
//! the serving side opens a fresh stream on the member's dialed connection
//! and writes a single frame. The protocol is served by BOTH personas as of
//! byzantion/5.4 (ADR 0020 — the phase-2 inbound tripwire retired
//! deliberately, exactly as the `future/0043` §7 plan of record
//! instructed): the standalone `proxenos-agora` binary and the daemon
//! supervisor IFF `serve_coordinator` (fail-closed), both composing the ONE
//! `coord_server` implementation; every seat speaks the client side.
//!
//! # Trust
//!
//! Nothing here is trust-bearing: the only artifact that carries trust is
//! the [`SignedSnapshot`](proxenos_mesh_cert::SignedSnapshot) BYTES inside
//! fetch/publish frames, self-authenticating under the consumer's own pinned
//! root + policy (H9 — every consumer re-verifies; the coordinator's own
//! verify-on-ingest is hygiene). Directory content is advisory only — never
//! authorization, never identity.
//!
//! # Framing
//!
//! Length-prefixed prost over one [`MeshStream`](proxenos_ipc::MeshStream):
//! a `u32` big-endian byte length, then the encoded message.
//! [`MAX_FRAME_LEN`] bounds the read (fail-closed on an oversized claim —
//! a frame cap, not a trust decision). A request has a second bound,
//! [`MAX_REQUEST_BESIDE_SNAPSHOT`], asked before the message is decoded.

use prost::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Upper bound on one coord frame (covers a large fleet's snapshot with
/// room; an honest frame is far smaller).
pub const MAX_FRAME_LEN: u32 = 4 * 1024 * 1024;

/// The bytes of a frame's own length.
const FRAME_LEN_BYTES: usize = 4;

/// The most bytes that a request may hold beside those of the snapshot it
/// publishes. The largest request without a snapshot is a member's own directory
/// entry, and the serving side takes none over 1,024 bytes: twice that, so that an
/// entry a little too large still hears why it is refused.
pub const MAX_REQUEST_BESIDE_SNAPSHOT: usize = 2 * 1024;

/// A client request — exactly one per client-opened stream.
#[derive(Clone, PartialEq, Message)]
pub struct CoordRequest {
    /// The request body (absent = protocol error; refuse the stream).
    #[prost(oneof = "coord_request::Body", tags = "1, 2, 3, 4")]
    pub body: Option<coord_request::Body>,
}

/// The [`CoordRequest`] body arms. Tags append-only.
pub mod coord_request {
    /// One request kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// Membership fetch (+ the reconciliation claim).
        #[prost(message, tag = "1")]
        Fetch(super::FetchRequest),
        /// Any-member snapshot publish (also the client's answer to
        /// [`super::FetchSendMeYours`]).
        #[prost(message, tag = "2")]
        Publish(super::PublishRequest),
        /// Self-published directory entry.
        #[prost(message, tag = "3")]
        DirPublish(super::DirectoryPublish),
        /// Directory listing query.
        #[prost(message, tag = "4")]
        DirQuery(super::DirectoryQuery),
    }
}

/// A coordinator response — exactly one per request stream.
#[derive(Clone, PartialEq, Message)]
pub struct CoordResponse {
    /// The response body (absent = protocol error; drop the stream).
    #[prost(oneof = "coord_response::Body", tags = "1, 2, 3, 4, 5, 6, 7, 8, 9")]
    pub body: Option<coord_response::Body>,
}

/// The [`CoordResponse`] body arms. Tags append-only.
pub mod coord_response {
    /// One response kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// Fetch: the coordinator holds a strictly newer snapshot.
        #[prost(message, tag = "1")]
        Newer(super::FetchNewer),
        /// Fetch: the claimed epoch is current — nothing to send.
        #[prost(message, tag = "2")]
        NotNewer(super::FetchNotNewer),
        /// Fetch: the CLIENT is ahead — the reconciliation arm; the client
        /// answers by publishing its installed snapshot (every member is a
        /// re-feeder; this is why ZDR costs ~one poll interval of restart
        /// freshness instead of a disk cache).
        #[prost(message, tag = "3")]
        SendMeYours(super::FetchSendMeYours),
        /// Fetch refused (e.g. an authority the coordinator doesn't serve).
        #[prost(message, tag = "4")]
        FetchRefused(super::FetchRefused),
        /// Publish: verified and installed (or already-current — see the
        /// field docs).
        #[prost(message, tag = "5")]
        Installed(super::PublishInstalled),
        /// Publish refused (verification failure, rollback, …).
        #[prost(message, tag = "6")]
        PublishRefused(super::PublishRefused),
        /// Directory query result.
        #[prost(message, tag = "7")]
        Listing(super::DirectoryListing),
        /// Directory publish accepted.
        #[prost(message, tag = "8")]
        DirAck(super::DirectoryAck),
        /// Directory publish refused (about-self enforcement, malformed id).
        #[prost(message, tag = "9")]
        DirRefused(super::DirectoryRefused),
    }
}

/// Membership fetch: "here is what I have — send me newer, or ask for mine."
#[derive(Clone, PartialEq, Message)]
pub struct FetchRequest {
    /// The pinned-authority claim (SEC1 root public key bytes). Resolved by
    /// byte-equality against the coordinator's own pinned anchor — a claim,
    /// never a key source.
    #[prost(bytes = "vec", tag = "1")]
    pub authority_key_sec1: Vec<u8>,
    /// The client's installed snapshot epoch (0 = deny-all boot state).
    #[prost(uint64, tag = "2")]
    pub installed_epoch: u64,
}

/// Fetch response: a strictly newer snapshot.
#[derive(Clone, PartialEq, Message)]
pub struct FetchNewer {
    /// The encoded `SignedSnapshot` — self-authenticating; the client
    /// re-verifies under its own pinned root + policy before install.
    #[prost(bytes = "vec", tag = "1")]
    pub snapshot: Vec<u8>,
}

/// Fetch response: the claim is current.
#[derive(Clone, PartialEq, Message)]
pub struct FetchNotNewer {}

/// Fetch response: the client is ahead — publish yours (reconciliation).
#[derive(Clone, PartialEq, Message)]
pub struct FetchSendMeYours {}

/// Fetch refused.
#[derive(Clone, PartialEq, Message)]
pub struct FetchRefused {
    /// Human-readable reason (operational, not a wire contract).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// Any-member snapshot publish.
#[derive(Clone, PartialEq, Message)]
pub struct PublishRequest {
    /// The encoded `SignedSnapshot` (self-authenticating).
    #[prost(bytes = "vec", tag = "1")]
    pub snapshot: Vec<u8>,
}

/// Publish accepted.
#[derive(Clone, PartialEq, Message)]
pub struct PublishInstalled {
    /// The coordinator's installed epoch after the publish (equals the
    /// published epoch on a fresh install; equals the CURRENT epoch when the
    /// publish was already-current — an idempotent re-publish is not an
    /// error).
    #[prost(uint64, tag = "1")]
    pub epoch: u64,
}

/// Publish refused.
#[derive(Clone, PartialEq, Message)]
pub struct PublishRefused {
    /// Human-readable reason (operational, not a wire contract).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// One advisory directory entry, self-published about-self.
///
/// Deliberately NO direct address hints — member IPs never enter the
/// directory (ratified fork 4; `direct_hints` lives only in the operator's
/// static peer config) — and NO model IDs / namespace strings (byzantion/
/// phase-4 territory, its own ADR before any external exposure).
#[derive(Clone, PartialEq, Message)]
pub struct NodeAddr {
    /// The member's `EndpointId` (32 bytes) — MUST equal the publishing
    /// connection's authenticated peer (about-self enforcement).
    #[prost(bytes = "vec", tag = "1")]
    pub endpoint_id: Vec<u8>,
    /// Advertised service segments (ALPN middle segments, e.g. `"presence"`).
    /// The service-string registry is append-only.
    #[prost(string, repeated, tag = "2")]
    pub services: Vec<String>,
    /// The member's home-relay URL, when it has one.
    #[prost(string, optional, tag = "3")]
    pub relay_url: Option<String>,
    /// Publisher-stamped wall-clock seconds. Stored and served VERBATIM —
    /// the directory is a view of member assertions, never a coordinator
    /// assertion.
    #[prost(uint64, tag = "4")]
    pub published_at_unix: u64,
}

/// Directory publish (upsert of the caller's own entry).
#[derive(Clone, PartialEq, Message)]
pub struct DirectoryPublish {
    /// The entry (about-self).
    #[prost(message, optional, tag = "1")]
    pub entry: Option<NodeAddr>,
}

/// Directory query (the full listing; fleet-scale pagination is a recorded
/// non-need until fleet-scale topology work — byzantion/phase-5+, re-placed
/// at the phase-4 kickoff; trigger: fleet-scale pain).
#[derive(Clone, PartialEq, Message)]
pub struct DirectoryQuery {}

/// Directory listing.
#[derive(Clone, PartialEq, Message)]
pub struct DirectoryListing {
    /// Current-member entries (pruned on every epoch advance).
    #[prost(message, repeated, tag = "1")]
    pub entries: Vec<NodeAddr>,
}

/// Directory publish accepted.
#[derive(Clone, PartialEq, Message)]
pub struct DirectoryAck {}

/// Directory publish refused.
#[derive(Clone, PartialEq, Message)]
pub struct DirectoryRefused {
    /// Human-readable reason (operational, not a wire contract).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// The one server-initiated message: an epoch advanced — fetch when ready.
/// Push is a latency optimization, NEVER the only path (the poll is the
/// reconcile backstop); the client answers by running the SAME fetch path.
#[derive(Clone, PartialEq, Message)]
pub struct Notify {
    /// The authority whose snapshot advanced (SEC1 claim bytes).
    #[prost(bytes = "vec", tag = "1")]
    pub authority_key_sec1: Vec<u8>,
    /// The new epoch. Advisory — the fetch re-establishes truth.
    #[prost(uint64, tag = "2")]
    pub epoch: u64,
}

/// Why a frame read/write failed.
#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    /// Underlying stream I/O failure (includes early close).
    #[error("coord stream io: {0}")]
    Io(#[from] std::io::Error),
    /// The peer claimed a frame larger than [`MAX_FRAME_LEN`].
    #[error("coord frame length {claimed} exceeds cap {MAX_FRAME_LEN}")]
    TooLarge {
        /// The claimed length.
        claimed: u32,
    },
    /// A request over [`MAX_REQUEST_BESIDE_SNAPSHOT`] bytes on a hosted session that
    /// has not fetched yet.
    #[error("coord request of {claimed} bytes before a fetch, over {MAX_REQUEST_BESIDE_SNAPSHOT}")]
    TooLargeBeforeFetch {
        /// The claimed length.
        claimed: u32,
    },
    /// A request with more than [`MAX_REQUEST_BESIDE_SNAPSHOT`] bytes that are not
    /// its snapshot's.
    #[error(
        "coord request holds {bytes} bytes beside its snapshot, over {MAX_REQUEST_BESIDE_SNAPSHOT}"
    )]
    TooMuchBesideSnapshot {
        /// How many it holds.
        bytes: usize,
    },
    /// The frame bytes are not a valid message of the expected type.
    #[error("coord frame decode: {0}")]
    Decode(#[from] prost::DecodeError),
}

/// Write one length-prefixed frame.
pub async fn write_frame<S, M>(stream: &mut S, msg: &M) -> Result<(), FrameError>
where
    S: AsyncWrite + Unpin + ?Sized,
    M: Message,
{
    write_encoded(stream, &encode_frame(msg)?).await
}

/// One frame, its length first, for [`write_encoded`].
pub(crate) fn encode_frame<M: Message>(msg: &M) -> Result<Vec<u8>, FrameError> {
    let len = msg.encoded_len();
    let claimed = u32::try_from(len).unwrap_or(u32::MAX);
    if claimed > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge { claimed });
    }
    let mut frame = Vec::with_capacity(FRAME_LEN_BYTES + len);
    frame.extend_from_slice(&claimed.to_be_bytes());
    msg.encode(&mut frame).expect("a Vec has room");
    Ok(frame)
}

/// Write a frame that [`encode_frame`] made.
pub(crate) async fn write_encoded<S>(stream: &mut S, frame: &[u8]) -> Result<(), FrameError>
where
    S: AsyncWrite + Unpin + ?Sized,
{
    stream.write_all(frame).await?;
    stream.flush().await?;
    Ok(())
}

/// Read one length-prefixed frame of the expected type.
pub async fn read_frame<S, M>(stream: &mut S) -> Result<M, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
    M: Message + Default,
{
    Ok(M::decode(read_frame_bytes(stream).await?.as_slice())?)
}

/// What [`read_request`] reads of a [`CoordRequest`] ahead of the whole: the
/// publish arm alone, under the same tag. prost steps over the other arms without
/// decoding them.
#[derive(Clone, PartialEq, Message)]
struct RequestSnapshot {
    #[prost(message, optional, tag = "2")]
    publish: Option<PublishRequest>,
}

/// Read one client request: a frame that holds at most
/// [`MAX_REQUEST_BESIDE_SNAPSHOT`] bytes beside its snapshot's. That is asked before
/// the request is decoded, and then of the request itself: an arm that follows a
/// publish takes its place, and the snapshot in it is no longer the request's.
pub async fn read_request<S>(stream: &mut S) -> Result<CoordRequest, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
{
    decode_request(&read_frame_bytes(stream).await?)
}

/// The request in a whole frame, within its bound ([`read_request`]).
pub(crate) fn decode_request(frame: &[u8]) -> Result<CoordRequest, FrameError> {
    let ask = |snapshot: usize| {
        let bytes = frame.len() - snapshot;
        if bytes > MAX_REQUEST_BESIDE_SNAPSHOT {
            return Err(FrameError::TooMuchBesideSnapshot { bytes });
        }
        Ok(())
    };
    let ahead = RequestSnapshot::decode(frame)?;
    ask(ahead.publish.map_or(0, |publish| publish.snapshot.len()))?;
    let request = CoordRequest::decode(frame)?;
    ask(match &request.body {
        Some(coord_request::Body::Publish(publish)) => publish.snapshot.len(),
        _ => 0,
    })?;
    Ok(request)
}

/// The bytes of one frame, without their length.
async fn read_frame_bytes<S>(stream: &mut S) -> Result<Vec<u8>, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
{
    let len = read_frame_len(stream).await?;
    read_frame_body(stream, len).await
}

/// The length that a frame claims, at most [`MAX_FRAME_LEN`].
pub(crate) async fn read_frame_len<S>(stream: &mut S) -> Result<u32, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
{
    let mut len_bytes = [0u8; FRAME_LEN_BYTES];
    stream.read_exact(&mut len_bytes).await?;
    let len = u32::from_be_bytes(len_bytes);
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge { claimed: len });
    }
    Ok(len)
}

/// The `len` bytes that follow a frame's length.
pub(crate) async fn read_frame_body<S>(stream: &mut S, len: u32) -> Result<Vec<u8>, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
{
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

/// Read the `len` bytes that follow a frame's length in small pieces, and keep none.
pub(crate) async fn skip_frame_body<S>(stream: &mut S, len: u32) -> Result<(), FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
{
    let mut body = stream.take(len.into());
    let read = tokio::io::copy(&mut body, &mut tokio::io::sink()).await?;
    if read < len.into() {
        return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Round-trip every request/response arm through the codec over an
    /// in-memory duplex — the encode/decode + framing contract.
    #[tokio::test]
    async fn frames_round_trip_every_arm() {
        let entry = NodeAddr {
            endpoint_id: vec![7u8; 32],
            services: vec!["presence".into()],
            relay_url: Some("https://relay.example.org".into()),
            published_at_unix: 1_800_000_000,
        };
        let requests = vec![
            CoordRequest {
                body: Some(coord_request::Body::Fetch(FetchRequest {
                    authority_key_sec1: vec![1, 2, 3],
                    installed_epoch: 4,
                })),
            },
            CoordRequest {
                body: Some(coord_request::Body::Publish(PublishRequest {
                    snapshot: vec![9; 128],
                })),
            },
            CoordRequest {
                body: Some(coord_request::Body::DirPublish(DirectoryPublish {
                    entry: Some(entry.clone()),
                })),
            },
            CoordRequest {
                body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
            },
        ];
        let responses = vec![
            CoordResponse {
                body: Some(coord_response::Body::Newer(FetchNewer {
                    snapshot: vec![5; 64],
                })),
            },
            CoordResponse {
                body: Some(coord_response::Body::NotNewer(FetchNotNewer {})),
            },
            CoordResponse {
                body: Some(coord_response::Body::SendMeYours(FetchSendMeYours {})),
            },
            CoordResponse {
                body: Some(coord_response::Body::FetchRefused(FetchRefused {
                    reason: "unknown authority".into(),
                })),
            },
            CoordResponse {
                body: Some(coord_response::Body::Installed(PublishInstalled {
                    epoch: 2,
                })),
            },
            CoordResponse {
                body: Some(coord_response::Body::PublishRefused(PublishRefused {
                    reason: "verify: bad outer signature".into(),
                })),
            },
            CoordResponse {
                body: Some(coord_response::Body::Listing(DirectoryListing {
                    entries: vec![entry],
                })),
            },
            CoordResponse {
                body: Some(coord_response::Body::DirAck(DirectoryAck {})),
            },
            CoordResponse {
                body: Some(coord_response::Body::DirRefused(DirectoryRefused {
                    reason: "not about-self".into(),
                })),
            },
        ];

        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        for req in &requests {
            write_frame(&mut a, req).await.unwrap();
            let got: CoordRequest = read_frame(&mut b).await.unwrap();
            assert_eq!(&got, req);
        }
        for resp in &responses {
            write_frame(&mut b, resp).await.unwrap();
            let got: CoordResponse = read_frame(&mut a).await.unwrap();
            assert_eq!(&got, resp);
        }
        let notify = Notify {
            authority_key_sec1: vec![1],
            epoch: 3,
        };
        write_frame(&mut b, &notify).await.unwrap();
        let got: Notify = read_frame(&mut a).await.unwrap();
        assert_eq!(got, notify);
    }

    #[tokio::test]
    async fn oversized_frame_claim_is_refused_before_allocation() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let len = (MAX_FRAME_LEN + 1).to_be_bytes();
        tokio::io::AsyncWriteExt::write_all(&mut a, &len)
            .await
            .unwrap();
        let err = read_frame::<_, CoordRequest>(&mut b).await.unwrap_err();
        assert!(matches!(err, FrameError::TooLarge { claimed } if claimed == MAX_FRAME_LEN + 1));
    }

    /// One request read from a frame that holds `bytes`.
    async fn request_of(bytes: &[u8]) -> Result<CoordRequest, FrameError> {
        let len = u32::try_from(bytes.len()).unwrap().to_be_bytes();
        read_request(&mut [&len, bytes].concat().as_slice()).await
    }

    fn publish_of(snapshot: usize) -> Vec<u8> {
        let snapshot = vec![9; snapshot];
        let body = Some(coord_request::Body::Publish(PublishRequest { snapshot }));
        CoordRequest { body }.encode_to_vec()
    }

    /// A directory entry with a relay address of `address` bytes.
    fn entry_with(address: usize) -> Vec<u8> {
        let entry = Some(NodeAddr {
            relay_url: Some("a".repeat(address)),
            ..NodeAddr::default()
        });
        let body = Some(coord_request::Body::DirPublish(DirectoryPublish { entry }));
        CoordRequest { body }.encode_to_vec()
    }

    #[tokio::test]
    async fn a_request_holds_at_most_two_kib_beside_its_snapshot() {
        assert_eq!(MAX_REQUEST_BESIDE_SNAPSHOT, 2048);
        // The tags and lengths around the address take nine bytes.
        let most = entry_with(MAX_REQUEST_BESIDE_SNAPSHOT - 9);
        assert_eq!(most.len(), MAX_REQUEST_BESIDE_SNAPSHOT);
        let over = entry_with(MAX_REQUEST_BESIDE_SNAPSHOT - 8);
        let whole = |snapshot| [publish_of(snapshot), publish_of(7)].concat();
        let query = CoordRequest {
            body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
        }
        .encode_to_vec();
        let replaced = [publish_of(5000), query].concat();
        let empty_after = [replaced.clone(), publish_of(0)].concat();
        for (row, bytes, beside) in [
            ("an entry of the most bytes", most.clone(), None),
            ("a snapshot of 1 MiB", publish_of(1 << 20), None),
            ("one that fills the frame", publish_of((4 << 20) - 10), None),
            ("a snapshot that a later one replaces", whole(2000), None),
            ("an entry over it", over.clone(), Some(over.len())),
            (
                "a snapshot, and an entry over it",
                [publish_of(5000), over.clone()].concat(),
                Some(publish_of(5000).len() - 5000 + over.len()),
            ),
            (
                "a longer one that a later one replaces",
                whole(3000),
                Some(whole(3000).len() - 7),
            ),
            (
                "a snapshot whose publish a query replaces",
                replaced.clone(),
                Some(replaced.len()),
            ),
            (
                "the same, and an empty publish after it",
                empty_after.clone(),
                Some(empty_after.len()),
            ),
        ] {
            let read = request_of(&bytes).await;
            match beside {
                None => assert_eq!(
                    read.unwrap(),
                    CoordRequest::decode(bytes.as_slice()).unwrap(),
                    "{row}"
                ),
                Some(want) => assert!(
                    matches!(read, Err(FrameError::TooMuchBesideSnapshot { bytes }) if bytes == want),
                    "{row}: {want} bytes, {:?}",
                    read.map(|_| "read")
                ),
            }
        }
    }

    /// One arm on its own on the wire; a publish with the length of its snapshot.
    fn arm() -> impl Strategy<Value = (Vec<u8>, Option<usize>)> {
        prop_oneof![
            (0usize..5000).prop_map(|n| (publish_of(n), Some(n))),
            Just((publish_of(0), Some(0))),
            (0usize..2400).prop_map(|address| (entry_with(address), None)),
            (0usize..2200).prop_map(|key| {
                let fetch = coord_request::Body::Fetch(FetchRequest {
                    authority_key_sec1: vec![4; key],
                    installed_epoch: 1,
                });
                (CoordRequest { body: Some(fetch) }.encode_to_vec(), None)
            }),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        /// Whatever arms a request's bytes hold, and however often.
        #[test]
        fn a_request_is_read_by_what_it_holds_beside_its_snapshot(
            arms in prop::collection::vec(arm(), 0..4),
        ) {
            let bytes: Vec<u8> = arms.iter().flat_map(|(arm, _)| arm.clone()).collect();
            // A later snapshot replaces an earlier one; an empty one is not on the wire.
            let last = |arms: &[(Vec<u8>, Option<usize>)]| {
                arms.iter().rev().filter_map(|(_, n)| *n).find(|n| *n > 0).unwrap_or(0)
            };
            // The request's own is one with no other arm after it.
            let own = arms.iter().rposition(|(_, n)| n.is_none()).map_or(0, |other| other + 1);
            let beside = [last(&arms), last(&arms[own..])].map(|snapshot| bytes.len() - snapshot);
            let refused = beside.into_iter().find(|bytes| *bytes > MAX_REQUEST_BESIDE_SNAPSHOT);
            let read = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(request_of(&bytes));
            match read {
                Ok(request) => {
                    prop_assert_eq!(refused, None, "it was read");
                    prop_assert_eq!(request, CoordRequest::decode(bytes.as_slice()).unwrap());
                }
                Err(FrameError::TooMuchBesideSnapshot { bytes }) => {
                    prop_assert_eq!(refused, Some(bytes));
                }
                Err(other) => prop_assert!(false, "{}", other),
            }
        }
    }

    /// An entry that does not decode: over the bound it is refused for its size, so
    /// the bound was asked first.
    #[tokio::test]
    async fn a_requests_size_is_asked_before_the_request_is_decoded() {
        let broken = |bytes: usize| {
            let mut entry = vec![0xff; bytes];
            // Tag 3, the directory publish, and its length in two bytes.
            entry.splice(
                0..0,
                [0x1a, (bytes & 0x7f) as u8 | 0x80, (bytes >> 7) as u8],
            );
            entry
        };
        assert!(matches!(
            request_of(&broken(2000)).await,
            Err(FrameError::Decode(_))
        ));
        assert!(matches!(
            request_of(&broken(3000)).await,
            Err(FrameError::TooMuchBesideSnapshot { bytes: 3003 })
        ));
    }

    #[tokio::test]
    async fn early_close_is_io_not_a_hang() {
        let (a, mut b) = tokio::io::duplex(64);
        drop(a);
        let err = read_frame::<_, CoordRequest>(&mut b).await.unwrap_err();
        assert!(matches!(err, FrameError::Io(_)));
    }
}
