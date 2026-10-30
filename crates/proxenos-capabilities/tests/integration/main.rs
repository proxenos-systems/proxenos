// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 5, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod address_floor_proptest;
mod address_floor_table;
mod attenuation_proptest;
mod attenuation_table;
mod egress_group_proptest;
mod egress_group_table;
mod engine;
mod host_grammar_proptest;
mod host_grammar_table;
mod mesh_shape_proptest;
mod mesh_shape_table;
mod private_opt_in_proptest;
mod private_opt_in_table;
mod seed;
mod session_less;
mod session_seal_measure;
mod session_seal_proptest;
mod session_seal_table;
mod store;
mod write_address_proptest;
mod write_address_table;
