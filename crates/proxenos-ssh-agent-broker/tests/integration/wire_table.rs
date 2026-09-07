// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The RFC 4251 reader's table: each primitive, each refusal, and the cursor
//! arithmetic across a composite read. Every grammar in this crate parses
//! through this one reader, so its refusals are pinned here once.

use proxenos_ssh_agent_broker::wire::{Reader, WireError};

#[test]
fn u8_and_u32_are_read_in_order_and_big_endian() {
    let mut r = Reader::new(&[7, 0, 0, 1, 2, 0xFF]);
    assert_eq!(r.remaining(), 6);
    assert_eq!(r.read_u8(), Ok(7));
    assert_eq!(r.remaining(), 5);
    assert_eq!(r.read_u32(), Ok(258));
    assert_eq!(r.remaining(), 1);
    assert_eq!(r.read_u8(), Ok(0xFF));
    assert_eq!(r.remaining(), 0);
    assert_eq!(r.finish(), Ok(()));
}

#[test]
fn short_reads_are_truncated_with_the_width_and_the_remainder() {
    assert_eq!(
        Reader::new(&[]).read_u8(),
        Err(WireError::Truncated {
            needed: 1,
            remaining: 0
        })
    );
    assert_eq!(
        Reader::new(&[1, 2, 3]).read_u32(),
        Err(WireError::Truncated {
            needed: 4,
            remaining: 3
        })
    );
    // A failed read consumes nothing.
    let mut r = Reader::new(&[1, 2, 3]);
    assert!(r.read_u32().is_err());
    assert_eq!(r.remaining(), 3);
    assert_eq!(r.read_u8(), Ok(1));
}

#[test]
fn strings_are_length_prefixed_and_may_be_empty() {
    let mut r = Reader::new(&[0, 0, 0, 3, b'a', b'b', b'c', 0, 0, 0, 0, 9]);
    assert_eq!(r.read_string(), Ok(&b"abc"[..]));
    assert_eq!(r.read_string(), Ok(&b""[..]));
    assert_eq!(r.read_u8(), Ok(9));
    assert_eq!(r.finish(), Ok(()));
    // A string that exactly fills the remainder is fine ...
    let mut r = Reader::new(&[0, 0, 0, 2, 1, 2]);
    assert_eq!(r.read_string(), Ok(&[1u8, 2][..]));
    assert_eq!(r.finish(), Ok(()));
    // ... and a short one leaves the rest readable.
    let mut r = Reader::new(&[0, 0, 0, 1, 1, 2]);
    assert_eq!(r.read_string(), Ok(&[1u8][..]));
    assert_eq!(r.remaining(), 1);
}

#[test]
fn a_string_announcing_more_than_remains_is_an_overrun() {
    let mut r = Reader::new(&[0, 0, 0, 5, b'a']);
    assert_eq!(
        r.read_string(),
        Err(WireError::StringOverrun {
            len: 5,
            remaining: 1
        })
    );
    // The 4 GiB announcement is refused the same way, without arithmetic
    // trouble.
    assert_eq!(
        Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0]).read_string(),
        Err(WireError::StringOverrun {
            len: u32::MAX,
            remaining: 1
        })
    );
    // A missing length word is a truncation, not an overrun.
    assert_eq!(
        Reader::new(&[0, 0]).read_string(),
        Err(WireError::Truncated {
            needed: 4,
            remaining: 2
        })
    );
}

#[test]
fn finish_refuses_exactly_the_trailing_bytes() {
    assert_eq!(Reader::new(&[]).finish(), Ok(()));
    assert_eq!(Reader::new(&[1]).finish(), Err(WireError::TrailingBytes(1)));
    let mut r = Reader::new(&[0, 0, 0, 1, 7, 8, 9]);
    assert_eq!(r.read_string(), Ok(&[7u8][..]));
    assert_eq!(r.finish(), Err(WireError::TrailingBytes(2)));
}

#[test]
fn debug_of_a_reader_redacts_consumed_and_remaining_bytes() {
    let marker = b"PRIVATE-WIRE-MARKER";
    let mut reader = Reader::new(marker);
    super::assert_debug_redacts(&reader, marker);
    for _ in marker {
        reader.read_u8().unwrap();
    }
    assert_eq!(reader.remaining(), 0);
    super::assert_debug_redacts(&reader, marker);
}

#[test]
fn debug_of_a_writer_redacts_buffered_bytes() {
    let marker = b"PRIVATE-WIRE-MARKER";
    let mut writer = proxenos_ssh_agent_broker::wire::Writer::new();
    writer.put_string(marker);
    super::assert_debug_redacts(&writer, marker);
}
