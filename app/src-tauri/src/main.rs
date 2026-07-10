// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos control-plane app binary (v1.0/8.3). The Tauri runtime half is
//! behind the `desktop` feature (macOS + Linux as of v1.0/10.2); a no-feature
//! build compiles (so `--workspace` gates stay meaningful) but refuses to run.

fn main() {
    #[cfg(feature = "desktop")]
    proxenos_app::run();

    #[cfg(not(feature = "desktop"))]
    {
        eprintln!(
            "proxenos-app: build with `--features desktop` to run the control-plane GUI \
             (see docs/prds/v1.0/phase-10-linux-app.md)"
        );
        std::process::exit(1);
    }
}
