// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 2, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod capabilities;
mod credentials;
mod grant_ledger;
mod handshake;
mod jobs;
mod mesh_branch;
mod pools;
mod recipe_dispatch;
mod recipe_launch;
mod routing;
mod sandbox;
mod sandbox_attach;
mod ssh;
