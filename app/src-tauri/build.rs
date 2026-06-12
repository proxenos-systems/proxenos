// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

fn main() {
    // Build scripts compile for the HOST, so this cfg mirrors the
    // manifest's macOS gate: on Linux there is no tauri-build dep and
    // nothing to do.
    #[cfg(target_os = "macos")]
    tauri_build::build();
}
