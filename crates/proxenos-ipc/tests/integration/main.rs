// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 5, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

// UDS host-listener suites — Unix-only (the Windows host listener is a named
// pipe; see `windows_seam`). Each uses `Listener::bind` / `Connection::connect`
// / `default_socket_path`, which are `cfg(unix)`.
#[cfg(unix)]
mod accept_resilience;
#[cfg(unix)]
mod discovery_file;
#[cfg(unix)]
mod live_socket;
#[cfg(unix)]
mod peer_mismatch;
#[cfg(unix)]
mod perms;
#[cfg(unix)]
mod roundtrip;
// Carries its own inner `#![cfg(...)]` gate (linux / windows respectively).
mod vsock_round_trip;
mod windows_seam;
