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
//! Daemon-side coord traffic rides the CLIENT side of connections the daemon
//! DIALS to a coordinator: requests are client-opened bidi streams (one
//! request frame → one response frame → close); [`Notify`] is the one
//! server-initiated message — the coordinator opens a fresh stream on the
//! member's dialed connection and writes a single frame. The daemon endpoint
//! never accepts coord *connections* (the supervisor `register()` ALPN
//! tripwire stands: inbound coord streams on the daemon endpoint mean
//! routing must grow deliberately — stop and re-ratify). The DIRECTION of
//! that re-ratification is already decided: embedding the coordinator
//! SERVING half in proxd is the operator-ratified plan of record
//! (`docs/future/0043` §7, 2026-07-06) — the design session that lands it
//! grows this routing deliberately (ADR + this tripwire's removal) rather
//! than re-litigating whether to.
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
//! a frame cap, not a trust decision).

use prost::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Upper bound on one coord frame (covers a large fleet's snapshot with
/// room; an honest frame is far smaller).
pub const MAX_FRAME_LEN: u32 = 4 * 1024 * 1024;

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
    let bytes = msg.encode_to_vec();
    let len = u32::try_from(bytes.len()).map_err(|_| FrameError::TooLarge { claimed: u32::MAX })?;
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge { claimed: len });
    }
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(&bytes).await?;
    stream.flush().await?;
    Ok(())
}

/// Read one length-prefixed frame of the expected type.
pub async fn read_frame<S, M>(stream: &mut S) -> Result<M, FrameError>
where
    S: AsyncRead + Unpin + ?Sized,
    M: Message + Default,
{
    let mut len_bytes = [0u8; 4];
    stream.read_exact(&mut len_bytes).await?;
    let len = u32::from_be_bytes(len_bytes);
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge { claimed: len });
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).await?;
    Ok(M::decode(buf.as_slice())?)
}

#[cfg(test)]
mod tests {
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

    #[tokio::test]
    async fn early_close_is_io_not_a_hang() {
        let (a, mut b) = tokio::io::duplex(64);
        drop(a);
        let err = read_frame::<_, CoordRequest>(&mut b).await.unwrap_err();
        assert!(matches!(err, FrameError::Io(_)));
    }
}
