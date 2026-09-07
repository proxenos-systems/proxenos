// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The framing codec's deterministic twin (P3-1): the ceiling boundary, the
//! header-only judgement, the two fatal faults and their stickiness, partial
//! and pipelined delivery, the close-time truncation report, and the
//! `Debug` redaction.

use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
use proxenos_ssh_agent_broker::framing::{EncodeError, FrameDecoder, FrameError, encode_frame};

fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    encode_frame(kind, payload).expect("under the ceiling")
}

/// Drain every complete frame as `(kind, payload)`, refusing to loop past
/// `limit` frames: a decoder that hands out frames without consuming bytes
/// must fail the test, not hang it.
fn drain_at_most(dec: &mut FrameDecoder, limit: usize) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    while let Some(f) = dec.next_frame().expect("no fault") {
        out.push((f.kind(), f.payload().to_vec()));
        assert!(out.len() <= limit, "more than {limit} frames drained");
    }
    out
}

#[test]
fn the_ceiling_is_openssh_agent_max_len() {
    assert_eq!(MAX_FRAME_LEN, 262_144);
}

#[test]
fn zero_length_header_is_fatal_and_sticky() {
    let mut dec = FrameDecoder::new();
    assert_eq!(dec.push(&[0, 0, 0, 0]), Err(FrameError::ZeroLength));
    // Dead for good: a well-formed frame after the fault is never delivered.
    assert_eq!(dec.push(&frame(11, b"")), Err(FrameError::ZeroLength));
    assert!(matches!(dec.next_frame(), Err(FrameError::ZeroLength)));
    assert_eq!(dec.finish(), Err(FrameError::ZeroLength));
    // And nothing pushed after the fault is buffered: the connection is
    // closing, and a driver that ignores the error still cannot grow the
    // buffer.
    assert_eq!(dec.buffered(), 4);
}

#[test]
fn ceiling_boundary_is_exactly_max_frame_len() {
    // `length` = MAX_FRAME_LEN: the largest frame OpenSSH's agent accepts.
    let payload = vec![0xA5u8; MAX_FRAME_LEN - 1];
    let mut dec = FrameDecoder::new();
    dec.push(&frame(13, &payload)).expect("at the ceiling");
    let f = dec.next_frame().expect("no fault").expect("one frame");
    assert_eq!(f.kind(), 13);
    assert_eq!(f.declared_len(), MAX_FRAME_LEN);
    assert_eq!(f.payload(), &payload[..]);
    assert!(dec.next_frame().expect("no fault").is_none());

    // `length` = MAX_FRAME_LEN + 1: refused on the header, body never read.
    let over = u32::try_from(MAX_FRAME_LEN + 1).unwrap();
    let mut dec = FrameDecoder::new();
    assert_eq!(
        dec.push(&over.to_be_bytes()),
        Err(FrameError::OverCeiling { len: over })
    );
}

#[test]
fn oversized_header_is_refused_before_any_body_arrives() {
    let mut dec = FrameDecoder::new();
    // Four bytes claiming 4 GiB: the fault is immediate, and the decoder holds
    // exactly the four bytes it was given — nothing was reserved for the claim.
    assert_eq!(
        dec.push(&[0xFF, 0xFF, 0xFF, 0xFF]),
        Err(FrameError::OverCeiling { len: u32::MAX })
    );
    assert_eq!(dec.buffered(), 4);
}

#[test]
fn many_tiny_frames_in_one_chunk_drain_completely() {
    // 20k five-byte frames in one push: the cursor-and-compact drain keeps
    // this linear, and every frame arrives.
    let wire: Vec<u8> = (0..20_000u32)
        .flat_map(|i| frame((i % 251) as u8, &[]))
        .collect();
    let mut dec = FrameDecoder::new();
    dec.push(&wire).expect("well-formed");
    let got = drain_at_most(&mut dec, 20_000);
    assert_eq!(got.len(), 20_000);
    assert_eq!(got[12_345], ((12_345 % 251) as u8, vec![]));
    assert_eq!(dec.buffered(), 0);
}

#[test]
fn a_bad_header_deep_in_a_chunk_is_reached_after_the_good_frames() {
    let mut wire = frame(11, b"");
    wire.extend_from_slice(&frame(13, b"abc"));
    wire.extend_from_slice(&[0, 0, 0, 0]);
    let mut dec = FrameDecoder::new();
    // The front header is fine, so the push succeeds ...
    dec.push(&wire).expect("front header is well-formed");
    // ... the two good frames come out in order ...
    let first = dec.next_frame().expect("ok").expect("frame");
    let second = dec.next_frame().expect("ok").expect("frame");
    assert_eq!((first.kind(), first.payload()), (11, &b""[..]));
    assert_eq!((second.kind(), second.payload()), (13, &b"abc"[..]));
    // ... and the zero header is judged when it reaches the front.
    assert!(matches!(dec.next_frame(), Err(FrameError::ZeroLength)));
}

#[test]
fn truncated_frame_is_reported_when_the_peer_closes() {
    let wire = frame(13, b"0123456789");
    let mut dec = FrameDecoder::new();
    dec.push(&wire[..8]).expect("well-formed so far");
    assert!(dec.next_frame().expect("no fault").is_none());
    assert_eq!(
        dec.finish(),
        Err(FrameError::Truncated {
            have: 8,
            need: wire.len(),
        })
    );

    // Not even a whole header: `need` is the header itself.
    let mut dec = FrameDecoder::new();
    dec.push(&wire[..3]).expect("nothing to judge yet");
    assert_eq!(
        dec.finish(),
        Err(FrameError::Truncated { have: 3, need: 4 })
    );
}

#[test]
fn finish_is_clean_on_empty_or_undrained_complete_frame() {
    let mut dec = FrameDecoder::new();
    assert_eq!(dec.finish(), Ok(()));
    dec.push(&frame(11, b"")).expect("well-formed");
    assert_eq!(dec.finish(), Ok(()));
    assert_eq!(drain_at_most(&mut dec, 1), vec![(11, vec![])]);
}

#[test]
fn byte_at_a_time_delivery_yields_exactly_one_frame_at_the_end() {
    let wire = frame(13, b"payload");
    let mut dec = FrameDecoder::new();
    for (i, byte) in wire.iter().enumerate() {
        dec.push(&[*byte]).expect("well-formed");
        let got = drain_at_most(&mut dec, 1);
        if i + 1 < wire.len() {
            assert!(got.is_empty(), "frame delivered early at byte {i}");
        } else {
            assert_eq!(got, vec![(13, b"payload".to_vec())]);
        }
    }
    assert_eq!(dec.buffered(), 0);
}

#[test]
fn back_to_back_frames_decode_in_order_including_two_at_the_ceiling() {
    let big = vec![1u8; MAX_FRAME_LEN - 1];
    let mut wire = frame(11, b"");
    wire.extend_from_slice(&frame(13, &big));
    wire.extend_from_slice(&frame(27, &big));
    wire.extend_from_slice(&frame(11, b"x"));
    let mut dec = FrameDecoder::new();
    dec.push(&wire).expect("well-formed");
    let got = drain_at_most(&mut dec, 4);
    assert_eq!(got.len(), 4);
    assert_eq!(got[0], (11, vec![]));
    assert_eq!(got[1], (13, big.clone()));
    assert_eq!(got[2], (27, big));
    assert_eq!(got[3], (11, b"x".to_vec()));
    assert_eq!(dec.buffered(), 0);
}

#[test]
fn residual_after_a_drain_is_the_partial_frame_only() {
    let big = vec![2u8; MAX_FRAME_LEN - 1];
    let mut wire = frame(13, &big);
    wire.extend_from_slice(&frame(11, b"")[..3]);
    let mut dec = FrameDecoder::new();
    dec.push(&wire).expect("well-formed");
    assert_eq!(drain_at_most(&mut dec, 1).len(), 1);
    assert_eq!(dec.buffered(), 3);
    assert!(dec.buffered() < MAX_FRAME_LEN + 4);
}

#[test]
fn encoder_round_trips_and_refuses_over_ceiling() {
    let wire = frame(13, b"abc");
    assert_eq!(wire, vec![0, 0, 0, 4, 13, b'a', b'b', b'c']);
    // The largest legal payload has MAX_FRAME_LEN - 1 bytes ...
    assert!(encode_frame(13, &vec![0u8; MAX_FRAME_LEN - 1]).is_ok());
    // ... one more and the frame would carry `length` = MAX_FRAME_LEN + 1.
    assert_eq!(
        encode_frame(13, &vec![0u8; MAX_FRAME_LEN]),
        Err(EncodeError::OverCeiling {
            len: MAX_FRAME_LEN + 1,
        })
    );
}

#[test]
fn debug_names_the_kind_and_length_but_never_the_payload() {
    let mut dec = FrameDecoder::new();
    dec.push(&frame(17, b"PRIVATE-KEY-BYTES"))
        .expect("well-formed");
    let f = dec.next_frame().expect("no fault").expect("one frame");
    let shown = format!("{f:?}");
    assert!(shown.contains("kind: 17"), "{shown}");
    assert!(shown.contains("payload_len: 17"), "{shown}");
    assert!(!shown.contains("PRIVATE"), "{shown}");
}
