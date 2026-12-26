// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One test binary instead of five, so macOS performs its first-exec security
//! assessment on a single freshly-linked artifact (`docs/future/0024`).

mod approval_proptest;
mod approval_table;
mod binding_table;
mod endpoint_host_proptest;
mod endpoint_host_table;
mod external_seam_proptest;
mod factor_copy_tripwire;
mod failure_table_tripwire;
mod fixtures;
mod key_coverage_proptest;
mod keyless_table;
mod order_proptest;
mod pairing_provenance_tripwire;
mod relay_host_parity_table;
mod render_fixture;
mod self_seat_proptest;
mod self_seat_table;
mod vectors;
mod verify_table;
