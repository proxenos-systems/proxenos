// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Length-delimited framing configuration.
//!
//! 4-byte big-endian length prefix, 16 MiB maximum frame body. Both numbers
//! are normative per the Phase 1 PRD §"IPC transport".

use tokio_util::codec::LengthDelimitedCodec;

/// Maximum frame body size in bytes. Frames whose length prefix exceeds this
/// are rejected at decode time before any body bytes are read.
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Builds the `LengthDelimitedCodec` configured for Proxenos IPC.
pub(crate) fn build_codec() -> LengthDelimitedCodec {
    LengthDelimitedCodec::builder()
        .length_field_length(4)
        .big_endian()
        .max_frame_length(MAX_FRAME_BYTES)
        .new_codec()
}
