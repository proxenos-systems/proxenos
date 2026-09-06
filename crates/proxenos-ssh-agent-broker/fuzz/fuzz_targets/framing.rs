// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `framing` (P3-1): raw bytes into a `FrameDecoder`, in chunks
//! whose size the first byte chooses and once more as a single push. The two
//! passes must agree frame for frame and fault for fault — chunking is
//! invisible to the codec — and on every pass:
//!
//! - no panic, and at most one frame per five bytes (the smallest frame);
//! - every decoded frame re-encodes (`encode_frame`) to exactly the bytes it
//!   was cut from, back to back from offset 0;
//! - the live residual after a drain is below `MAX_FRAME_LEN + 4`;
//! - a header fault is one of the two header faults and is sticky: every
//!   later `push`, `next_frame` and `finish` repeats it;
//! - without a fault, what remains is the partial frame `finish` reports as
//!   `Truncated { have, need }` with `need > have`, or nothing and a clean
//!   close.
//!
//! Seeds: every recorded frame, both directions (`fuzz/corpus/framing/`).

#![no_main]

use libfuzzer_sys::fuzz_target;
use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
use proxenos_ssh_agent_broker::framing::{FrameDecoder, FrameError, encode_frame};

/// What one decode pass produced.
struct Pass {
    frames: Vec<(u8, Vec<u8>)>,
    fatal: Option<FrameError>,
    buffered: usize,
    finish: Result<(), FrameError>,
}

fn decode(data: &[u8], chunk: usize) -> Pass {
    let mut dec = FrameDecoder::new();
    let mut frames = Vec::new();
    let mut fatal = None;
    'pushes: for piece in data.chunks(chunk.max(1)) {
        if let Err(e) = dec.push(piece) {
            fatal = Some(e);
            break;
        }
        loop {
            match dec.next_frame() {
                Ok(Some(f)) => frames.push((f.kind(), f.payload().to_vec())),
                Ok(None) => break,
                Err(e) => {
                    fatal = Some(e);
                    break 'pushes;
                }
            }
        }
        assert!(
            dec.buffered() < MAX_FRAME_LEN + 4,
            "residual {} after a drain",
            dec.buffered()
        );
    }
    if let Some(e) = fatal {
        assert!(
            matches!(e, FrameError::ZeroLength | FrameError::OverCeiling { .. }),
            "a fault judged mid-stream must be a header fault: {e:?}"
        );
        // Sticky: nothing gets past a dead decoder.
        assert_eq!(dec.push(&[0, 0, 0, 1, 11]), Err(e));
        assert!(matches!(dec.next_frame(), Err(got) if got == e));
        assert_eq!(dec.finish(), Err(e));
    }
    let buffered = dec.buffered();
    let finish = dec.finish();
    Pass {
        frames,
        fatal,
        buffered,
        finish,
    }
}

fuzz_target!(|data: &[u8]| {
    let chunk = usize::from(data.first().copied().unwrap_or(1)).max(1);
    let chunked = decode(data, chunk);
    let whole = decode(data, data.len().max(1));

    // Chunking is invisible.
    assert_eq!(chunked.frames, whole.frames, "frames differ by chunking");
    assert_eq!(chunked.fatal, whole.fatal, "faults differ by chunking");
    if whole.fatal.is_none() {
        assert_eq!(
            chunked.buffered, whole.buffered,
            "residual differs by chunking"
        );
        assert_eq!(chunked.finish, whole.finish, "close differs by chunking");
    }

    // At most one frame per five bytes.
    assert!(whole.frames.len() * 5 <= data.len());

    // Each frame is the bytes it was cut from, consecutively from offset 0.
    let mut off = 0;
    for (kind, payload) in &whole.frames {
        let bytes = encode_frame(*kind, payload).expect("a decoded frame is under the ceiling");
        assert_eq!(
            &data[off..off + bytes.len()],
            &bytes[..],
            "round trip at {off}"
        );
        off += bytes.len();
    }

    // What follows the last frame: a fatal header (four bytes at least), a
    // partial frame the close reports, or nothing.
    let rest = data.len() - off;
    match whole.fatal {
        Some(_) => assert!(rest >= 4, "a header fault needs a whole header"),
        None => {
            assert_eq!(
                whole.buffered, rest,
                "the residual is exactly what follows the last frame"
            );
            if rest == 0 {
                assert_eq!(whole.finish, Ok(()), "an empty residual is a clean close");
            } else {
                assert!(
                    matches!(whole.finish, Err(FrameError::Truncated { have, need }) if have == rest && need > have),
                    "a partial frame is reported at close: {:?}",
                    whole.finish
                );
            }
        }
    }
});
