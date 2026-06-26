// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Consolidated integration-test binary: one binary instead of 5, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod discovery_file;
mod peer_mismatch;
mod perms;
mod roundtrip;
mod vsock_round_trip;
