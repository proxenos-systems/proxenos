// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary instead of several, so macOS performs its first-exec
//! security assessment on a single freshly-linked artifact (`docs/future/0024`).

mod allow_list_table;
mod framing_proptest;
mod framing_table;
mod wire_table;
