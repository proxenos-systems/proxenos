// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary instead of five, so macOS performs its first-exec security
//! assessment on a single freshly-linked artifact (`docs/future/0024`).

mod binding_table;
mod fixtures;
mod order_proptest;
mod vectors;
mod verify_table;
