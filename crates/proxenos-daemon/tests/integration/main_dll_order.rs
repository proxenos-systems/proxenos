// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two DLL calls at the start of `proxd`'s `main` (owed
//! release-readiness/t9/168). The system folder of every Windows holds
//! `cryptbase.dll`, so that `proxd` starts does not show that it loads that file
//! first. This reads the source instead, on every platform.

/// The first text starts at `main`'s own line, so nothing stands before the limit. Each
/// starts at the end of a line, so one that is commented out with `//` does not match,
/// and the first two end with `?;`, so the error is not dropped.
#[test]
fn main_limits_dll_loading_then_loads_cryptbase_then_builds_the_runtime() {
    let source = include_str!("../../src/main.rs");
    let at = |statement: &str| {
        source
            .find(statement)
            .unwrap_or_else(|| panic!("not in main.rs:{statement}"))
    };
    let limit = at(r#"
fn main() -> anyhow::Result<()> {
    // First: before anything loads a DLL by its name (owed release-readiness/t9/168).
    #[cfg(windows)]
    proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")?;"#);
    let load = at(r#"
    #[cfg(windows)]
    proxenos_ipc::load_system_dll("cryptbase.dll")
        .context("load cryptbase.dll from the Windows system folder")?;"#);
    let runtime = at("\n    let runtime = tokio::runtime::Builder::new_multi_thread()");
    assert!(limit < load, "the limit comes first");
    assert!(load < runtime, "the load comes before the runtime");
}
