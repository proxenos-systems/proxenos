// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `framing` (P3-1): each input is decoded raw, then wrapped in
//! valid frames. The shared checks compare whole/chunked decoding, byte
//! identity, bounded residuals, sticky faults and close behavior. The valid
//! stream also exercises compaction with a consumed prefix and partial frame.
//! Seeds: every recorded frame, both directions (`fuzz/corpus/framing/`).

#![no_main]

mod framing_checks;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let checked = framing_checks::check(data);
    // Consume observations in this binary too; the table pins their exact
    // contents for empty, malformed and valid raw inputs.
    assert!(checked.raw_frames.len() * 5 <= data.len());
    assert!(checked.raw_fault.is_none() || data.len() >= 4);
    assert!(checked.structured_frames.len() >= 2);
});
