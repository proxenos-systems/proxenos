// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Proxenos control-plane app binary (v1.0/8.3). macOS-only in v1.0;
//! the non-macOS build compiles (so `--workspace` gates stay
//! meaningful on Linux) but refuses to run.

fn main() {
    #[cfg(target_os = "macos")]
    proxenos_app::run();

    #[cfg(not(target_os = "macos"))]
    {
        eprintln!(
            "proxenos-app is macOS-only in v1.0 (see docs/prds/v1.0/phase-8-control-plane.md)"
        );
        std::process::exit(1);
    }
}
