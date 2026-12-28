// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 5, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod backend_down;
mod channel;
mod common;
mod dispatch_wiremock;
mod host_key;
mod host_listener;
mod load_on_demand;
mod proxy_env;
mod serve_core;
mod streaming;
