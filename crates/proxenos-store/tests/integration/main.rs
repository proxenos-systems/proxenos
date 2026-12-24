// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary for the store's integration tests, so macOS performs its
//! first-exec security assessment on a single freshly-linked artifact
//! (`docs/future/0024`).

mod fixtures;
mod line_ending_checksum_proptest;
mod line_ending_checksum_table;
mod pool_transaction;
mod time_sort_key_proptest;
mod time_sort_key_table;
