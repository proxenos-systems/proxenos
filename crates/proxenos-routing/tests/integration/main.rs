// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 8, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod aliases;
mod common;
mod derive_proptest;
mod derive_table;
mod determinism;
mod neutrality_proptest;
mod neutrality_table;
mod remote_table;
mod resolve_table;
mod scenario;
mod scoring_properties;
mod scoring_regression;
