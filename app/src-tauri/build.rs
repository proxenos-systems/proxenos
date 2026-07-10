// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

fn main() {
    // Run Tauri's compile-time codegen only when the desktop runtime half is
    // being built (macOS per-push, the Linux Tauri build job, the bundle
    // scripts — all pass `--features desktop`). Build scripts read crate
    // features through `CARGO_FEATURE_*`, not `#[cfg(feature = ...)]`. The cheap
    // webkit2gtk-less `--workspace` gate leaves `desktop` off, so this no-ops
    // (tauri-build is the codegen crate — it pulls no gtk/webkit system lib).
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        tauri_build::build();
    }
}
