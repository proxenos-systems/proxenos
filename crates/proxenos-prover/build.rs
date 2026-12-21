// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Build script: make the system Z3 linkable on macOS Homebrew.
//!
//! Only the `smt` feature links Z3, so without it this script does nothing.
//!
//! `z3-sys` emits `cargo:rustc-link-lib=z3`, but the macOS system linker
//! does not search Homebrew's prefix (`/opt/homebrew` on Apple Silicon,
//! `/usr/local` on Intel), so linking test/bin targets fails with
//! `ld: library 'z3' not found` even when the library is installed. Add the
//! Homebrew lib directory that actually contains `libz3.dylib` to the link
//! search path. On Linux, `libz3-dev` installs into the default search path,
//! so this is a no-op there (and on any non-macOS target).

use std::path::Path;

fn main() {
    if std::env::var_os("CARGO_FEATURE_SMT").is_none() {
        return;
    }

    // Use the *target* OS (set by cargo) so this stays correct under
    // cross-compilation, not the host the build script runs on.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    // Conventional Homebrew lib locations, keg path first. We emit a search
    // path only for the first that actually holds `libz3.dylib`, so a
    // missing Z3 still produces the clear `ld: library 'z3' not found`
    // rather than a bogus search path.
    const CANDIDATES: &[&str] = &[
        "/opt/homebrew/opt/z3/lib", // Apple Silicon, keg
        "/opt/homebrew/lib",        // Apple Silicon, linked
        "/usr/local/opt/z3/lib",    // Intel, keg
        "/usr/local/lib",           // Intel, linked
    ];
    for dir in CANDIDATES {
        if Path::new(dir).join("libz3.dylib").exists() {
            println!("cargo:rustc-link-search=native={dir}");
            return;
        }
    }
}
