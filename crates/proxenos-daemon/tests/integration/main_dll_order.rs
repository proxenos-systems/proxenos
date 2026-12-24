// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two DLL calls at the start of `proxd`'s `main` (owed
//! release-readiness/t9/168). The system folder of every Windows holds
//! `cryptbase.dll`, so no run of `proxd` shows that its load is gone. This reads the
//! source instead, on every platform.

/// Each text starts at the end of the line before, so one that is commented out does
/// not match, and ends with `?;`, so the error is not dropped.
#[test]
fn main_limits_dll_loading_then_loads_cryptbase_then_builds_the_runtime() {
    let source = include_str!("../../src/main.rs");
    let at = |statement: &str| {
        source
            .find(statement)
            .unwrap_or_else(|| panic!("not in main.rs:{statement}"))
    };
    let limit = at(r#"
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
