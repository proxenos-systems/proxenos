// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Not part of this crate: the build scripts of the Windows programs share this
//! file (`#[path]`), so that none of them drifts from the others. It lies beside
//! `src/dll_search.rs`, the other half of the same rule.

/// Marks the package's programs so that Windows takes the DLLs they are linked to
/// from its system folder, never from the program's own folder, where another user
/// may have put one (owed release-readiness/t9/156 and t9/168). Windows loads these
/// before `main`, so no code of ours can do it. `main` sets the same rule for DLLs
/// loaded later (`proxenos_ipc::load_dlls_from_system_dir_only`).
pub fn take_linked_dlls_from_system_dir_only() {
    println!("cargo:rerun-if-changed=../proxenos-ipc/windows_link_args.rs");
    // Microsoft's linker only: mingw's, which the local cross-check uses, has
    // none of these options. A program linked with it still takes the DLLs it is
    // linked to from its own folder first, so it is not one to install.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // The folders searched. 0x800 is LOAD_LIBRARY_SEARCH_SYSTEM32.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // Before any folder is searched, a file beside an exe can send a DLL's name
    // elsewhere: `<exe>.local`, or `<exe>.manifest`. Windows ignores both for an
    // exe with a manifest of its own, unless an administrator has turned one back
    // on for the whole machine (`DevOverrideEnable` for the first,
    // `PreferExternalManifest` for the second). This manifest only asks for the
    // caller's rights.
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker' uiAccess='false'");
}
