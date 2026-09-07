// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `framing_table` (P3-1): any sequence of frames survives any
//! chunking of the byte stream; a decoded frame re-encodes byte-identically;
//! arbitrary bytes never panic, and a bad header is refused exactly when the
//! header says it should be.

use proptest::prelude::*;
use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
use proxenos_ssh_agent_broker::framing::{FrameDecoder, FrameError, encode_frame};

/// The repo's case count; parsing is cheap. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A short run of frames: any type byte, payloads up to a few hundred bytes
/// (the ceiling itself is the table's row — a 256 KiB payload per case would
/// make the property slow without exercising anything the small ones miss).
fn frames() -> impl Strategy<Value = Vec<(u8, Vec<u8>)>> {
    proptest::collection::vec(
        (any::<u8>(), proptest::collection::vec(any::<u8>(), 0..=300)),
        0..=8,
    )
}

fn ok<T>(r: Result<T, FrameError>) -> Result<T, TestCaseError> {
    r.map_err(|e| TestCaseError::fail(e.to_string()))
}

/// Drain, refusing to loop past `limit` frames: a decoder that hands out
/// frames without consuming bytes must fail the property, not hang it.
fn drain_at_most(
    dec: &mut FrameDecoder,
    limit: usize,
) -> Result<Vec<(u8, Vec<u8>)>, TestCaseError> {
    let mut out = Vec::new();
    while let Some(f) = ok(dec.next_frame())? {
        out.push((f.kind(), f.payload().to_vec()));
        prop_assert!(out.len() <= limit, "more than {} frames drained", limit);
    }
    Ok(out)
}

proptest! {
    #![proptest_config(cfg())]

    /// Whatever the chunk boundaries, the frames come out whole, in order,
    /// and the buffer never holds more than one partial frame after a drain.
    #[test]
    fn frames_round_trip_under_any_chunking(
        frames in frames(),
        cuts in proptest::collection::vec(1..=64usize, 0..=64),
    ) {
        let wire: Vec<u8> = frames
            .iter()
            .flat_map(|(k, p)| encode_frame(*k, p).expect("small payload"))
            .collect();
        let mut dec = FrameDecoder::new();
        let mut got = Vec::new();
        let mut pos = 0;
        for cut in cuts {
            if pos >= wire.len() {
                break;
            }
            let end = (pos + cut).min(wire.len());
            ok(dec.push(&wire[pos..end]))?;
            got.extend(drain_at_most(&mut dec, frames.len())?);
            prop_assert!(dec.buffered() < MAX_FRAME_LEN + 4);
            pos = end;
        }
        if pos < wire.len() {
            ok(dec.push(&wire[pos..]))?;
            got.extend(drain_at_most(&mut dec, frames.len())?);
        }
        ok(dec.finish())?;
        prop_assert_eq!(dec.buffered(), 0);
        prop_assert_eq!(got, frames);
    }

    /// A decoded frame re-encodes to exactly the bytes it came from.
    #[test]
    fn decoded_frames_re_encode_byte_identically(
        kind in any::<u8>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=300),
    ) {
        let wire = encode_frame(kind, &payload).expect("small payload");
        let mut dec = FrameDecoder::new();
        ok(dec.push(&wire))?;
        let f = ok(dec.next_frame())?.expect("one frame");
        prop_assert_eq!(f.declared_len(), payload.len() + 1);
        prop_assert_eq!(encode_frame(f.kind(), f.payload()).expect("same size"), wire);
    }

    /// Random bytes never panic, and the verdict on the FIRST header is
    /// exactly what its length word dictates — `push` judges the front header
    /// and nothing else, so a later header cannot colour this outcome.
    #[test]
    fn arbitrary_bytes_never_panic_and_bad_headers_refuse(
        bytes in proptest::collection::vec(any::<u8>(), 0..=600),
    ) {
        let mut dec = FrameDecoder::new();
        let pushed = dec.push(&bytes);
        match bytes.get(..4) {
            None => {
                prop_assert_eq!(pushed, Ok(()));
                prop_assert_eq!(dec.buffered(), bytes.len());
            }
            Some(header) => {
                let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
                if len == 0 {
                    prop_assert_eq!(pushed, Err(FrameError::ZeroLength));
                } else if usize::try_from(len).unwrap_or(usize::MAX) > MAX_FRAME_LEN {
                    prop_assert_eq!(pushed, Err(FrameError::OverCeiling { len }));
                } else {
                    prop_assert_eq!(pushed, Ok(()));
                }
            }
        }
        // Draining whatever follows must never panic, whatever the bytes hold;
        // every frame consumes at least five bytes, so the loop is bounded.
        let limit = bytes.len() / 5 + 1;
        let mut seen = 0;
        while let Ok(Some(_)) = dec.next_frame() {
            seen += 1;
            prop_assert!(seen <= limit, "more than {} frames from {} bytes", limit, bytes.len());
        }
    }
    /// Exercise the same raw and structured passes the libFuzzer entry point
    /// calls. Arbitrary malformed headers must not starve valid-frame work.
    #[test]
    fn the_framing_fuzzer_preserves_arbitrary_input_as_structured_payloads(
        bytes in proptest::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let got = crate::framing_fuzz::check(&bytes).structured_frames;
        prop_assert_eq!(got.first(), Some(&(0, vec![])));
        prop_assert_eq!(got.last(), Some(&(255, vec![])));
        prop_assert_eq!(got.len(), if bytes.is_empty() { 2 } else { 3 });
        if !bytes.is_empty() {
            prop_assert_eq!(got[1].0, bytes[0]);
            prop_assert_eq!(&got[1].1, &bytes);
        }
    }

}
