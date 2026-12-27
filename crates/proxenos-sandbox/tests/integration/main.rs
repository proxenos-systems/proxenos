// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 9, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod attach_channel;
mod attribution;
mod base_image;
mod cmdline_env_literal_proptest;
mod codec;
mod egress_seams;
mod egress_uds;
mod entrypoint_inputs;
mod exec_stop;
mod exec_wall_clock;
mod fc_version_floor_proptest;
mod firecracker;
mod guest_mount_path_proptest;
mod guest_mount_path_table;
mod kept_output_proptest;
mod lifecycle_parity;
mod native_linux;
mod native_macos_vm;
mod native_windows_vm;
mod registry;
mod registry_off_linux;
mod shared_folder_socket;
mod store;
