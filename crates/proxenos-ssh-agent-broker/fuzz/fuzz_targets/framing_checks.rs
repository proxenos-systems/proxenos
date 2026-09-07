// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The framing fuzzer's checks, shared with its deterministic and property twins.

use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
use proxenos_ssh_agent_broker::framing::{FrameDecoder, FrameError, encode_frame};

/// What one decode pass produced.
struct Pass {
    frames: Vec<(u8, Vec<u8>)>,
    fatal: Option<FrameError>,
    buffered: usize,
    finish: Result<(), FrameError>,
}

fn decode<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> Pass {
    let mut dec = FrameDecoder::new();
    let mut frames = Vec::new();
    let mut fatal = None;
    'pushes: for piece in pieces {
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

/// Observations from both passes, so the table can pin that neither is skipped.
pub struct Checked {
    pub raw_frames: Vec<(u8, Vec<u8>)>,
    pub raw_fault: Option<FrameError>,
    pub structured_frames: Vec<(u8, Vec<u8>)>,
}

/// Check one input as raw bytes and as a generated valid stream.
pub fn check(data: &[u8]) -> Checked {
    let raw = check_raw(data);
    Checked {
        raw_frames: raw.frames,
        raw_fault: raw.fatal,
        structured_frames: check_structured(data),
    }
}

fn check_raw(data: &[u8]) -> Pass {
    let chunk = usize::from(data.first().copied().unwrap_or(1)).max(1);
    let chunked = decode(data.chunks(chunk));
    let whole = decode(data.chunks(data.len().max(1)));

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
    whole
}

fn check_structured(data: &[u8]) -> Vec<(u8, Vec<u8>)> {
    // Bodyless sentinels make even empty input a multi-frame stream. Every
    // input byte is retained as payload; split at the protocol ceiling so
    // arbitrarily large fuzz inputs still produce valid envelopes. This
    // adds only framing overhead, never expands a tiny input to 256 KiB.
    let mut expected = vec![(0, Vec::new())];
    for payload in data.chunks(MAX_FRAME_LEN - 1) {
        expected.push((payload[0], payload.to_vec()));
    }
    expected.push((255, Vec::new()));
    let stream: Vec<u8> = expected
        .iter()
        .flat_map(|(kind, payload)| encode_frame(*kind, payload).expect("bounded payload"))
        .collect();
    let chunk = usize::from(data.first().copied().unwrap_or(1)).max(1);
    let whole = decode(std::iter::once(stream.as_slice()));
    let chunked = decode(stream.chunks(chunk));
    // Consume the first sentinel while keeping the first payload frame one
    // byte short, then push the rest. At a ceiling-sized payload the live
    // partial frame is exactly MAX_FRAME_LEN + 4 - 1 bytes before compaction.
    // Empty input instead splits inside the first header.
    let cut = if data.is_empty() {
        4
    } else {
        9 + data.len().min(MAX_FRAME_LEN - 1)
    };
    let split = decode([&stream[..cut], &stream[cut..]]);
    for pass in [&whole, &chunked, &split] {
        assert_eq!(pass.fatal, None, "generated valid frames cannot fault");
        assert_eq!(
            pass.frames, expected,
            "generated frames must survive every cut"
        );
        assert_eq!(pass.buffered, 0, "generated stream must drain completely");
        assert_eq!(pass.finish, Ok(()), "generated stream must close cleanly");
    }
    whole.frames
}
