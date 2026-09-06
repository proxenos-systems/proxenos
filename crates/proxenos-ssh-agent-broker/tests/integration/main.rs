// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary instead of several, so macOS performs its first-exec
//! security assessment on a single freshly-linked artifact (`docs/future/0024`).

mod allow_list_table;
mod driver_proptest;
mod driver_table;
mod fingerprint_table;
mod framing_proptest;
mod framing_table;
mod fuzz_seeds_table;
mod identities_proptest;
mod identities_table;
mod session_bind_proptest;
mod session_bind_table;
mod tbs_proptest;
mod tbs_table;
mod vectors;
mod verdict_table;
mod wire_table;
