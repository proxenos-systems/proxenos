//! Builds the bundled base-image rootfs (`solenoid-base-image.tar.zst`)
//! that the Linux daemon embeds via `include_bytes!` and unpacks at
//! startup. See `assets/base-image/Containerfile` for the rootfs
//! recipe and `assets/base-image/build.sh` for the reproducible
//! build pipeline.
//!
//! On non-Linux targets this script no-ops cleanly: the macOS daemon
//! uses Apple Virtualization Framework (PRD § milestone 4.5) with
//! its own image, and the Linux rootfs is irrelevant there.
//!
//! On Linux this script:
//!   1. Locates the workspace root.
//!   2. Verifies podman or docker is reachable.
//!   3. Verifies the musl rust-std target is installed.
//!   4. Invokes `assets/base-image/build.sh` with `OUT_DIR` and
//!      `WORKSPACE_DIR` set, then propagates its exit status.
//!   5. Declares `cargo:rerun-if-changed=` against the inputs so
//!      cargo's cache short-circuits subsequent builds.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    // The crate root sits at `<workspace>/crates/solenoid-sandbox`.
    // Two `pop()`s walk us back to the workspace root.
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set by cargo"),
    );
    let mut workspace_dir = manifest_dir.clone();
    workspace_dir.pop();
    workspace_dir.pop();

    let asset_dir = workspace_dir.join("assets").join("base-image");

    // Cargo treats `cargo:rerun-if-changed=` as a one-line directive
    // to re-run this script when the named path changes. We list the
    // entrypoint sources and the rootfs build assets; everything else
    // (proto files, store code, etc.) doesn't affect the artifact.
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("Containerfile").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("build.sh").display()
    );
    let entrypoint_src = workspace_dir
        .join("crates")
        .join("solenoid-agent-entrypoint")
        .join("src")
        .join("main.rs");
    let entrypoint_manifest = workspace_dir
        .join("crates")
        .join("solenoid-agent-entrypoint")
        .join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", entrypoint_src.display());
    println!("cargo:rerun-if-changed={}", entrypoint_manifest.display());

    // Dev-only escape hatch: if `SOLENOID_PREBUILT_BASE_IMAGE`
    // points at an existing `.tar.zst`, copy it into OUT_DIR and
    // skip the podman build. Useful inside toolbox containers,
    // CI runners without rootless podman, and bisect runs on
    // hosts where the rootfs hasn't changed since a known-good
    // build. The hash check at runtime
    // (`base_image::unpack_if_needed`) is the regression net
    // either way — drift surfaces on next daemon start.
    println!("cargo:rerun-if-env-changed=SOLENOID_PREBUILT_BASE_IMAGE");
    if let Ok(prebuilt) = std::env::var("SOLENOID_PREBUILT_BASE_IMAGE") {
        let src = PathBuf::from(&prebuilt);
        if !src.exists() {
            panic!("SOLENOID_PREBUILT_BASE_IMAGE={prebuilt} but the file does not exist");
        }
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR must be set by cargo");
        let dest = PathBuf::from(&out_dir).join("solenoid-base-image.tar.zst");
        std::fs::copy(&src, &dest)
            .unwrap_or_else(|e| panic!("copy {} -> {}: {e}", src.display(), dest.display()));
        println!("cargo:rerun-if-changed={}", src.display());
        return;
    }

    // Linux-only: the artifact is consumed exclusively by the
    // native-Linux backend (4.4+).
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "linux" {
        // Emit an empty placeholder so `include_bytes!` in lib.rs
        // succeeds on non-Linux targets too. The const is gated to
        // `&[]` on those platforms (see lib.rs).
        write_placeholder();
        return;
    }

    // Preflight: container engine present?
    if which("podman").is_none() && which("docker").is_none() {
        panic!(
            "neither `podman` nor `docker` found in PATH; install one to build \
             the bundled base image (the rootfs `solenoid-sandbox` ships into \
             every native sandbox). On Fedora/Aurora: `sudo dnf install podman`. \
             On Debian/Ubuntu: `sudo apt install podman` or `docker.io`."
        );
    }

    // Preflight: musl rust-std installed? Cargo's host-target build
    // doesn't need this, but the entrypoint's static-pie compile does.
    let rustup = which("rustup");
    if let Some(rustup) = rustup {
        let installed = Command::new(&rustup)
            .args(["target", "list", "--installed"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        if !installed.contains("x86_64-unknown-linux-musl") {
            panic!(
                "the `x86_64-unknown-linux-musl` rust-std target is not installed. \
                 The entrypoint binary inside the bundled rootfs is statically \
                 linked against musl so it runs without a host glibc. Install \
                 with: `rustup target add x86_64-unknown-linux-musl`"
            );
        }
    }
    // (If rustup itself isn't available, fall through; the build
    // script will surface a missing-stdlib error from cargo at the
    // musl-build step with enough context to act on.)

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR must be set by cargo");
    let script = asset_dir.join("build.sh");
    let status = Command::new("bash")
        .arg(&script)
        .env("OUT_DIR", &out_dir)
        .env("WORKSPACE_DIR", &workspace_dir)
        // Stop cargo's RUSTFLAGS / target-dir from leaking into the
        // recursive cargo invocation that builds the entrypoint --
        // those env vars belong to the parent build.
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .status()
        .expect("failed to spawn assets/base-image/build.sh");
    if !status.success() {
        panic!(
            "assets/base-image/build.sh failed with status {status:?}; \
             see stderr above for the failing pipeline step"
        );
    }

    let artifact = PathBuf::from(&out_dir).join("solenoid-base-image.tar.zst");
    if !artifact.exists() {
        panic!(
            "build.sh exited 0 but did not produce {} -- pipeline bug",
            artifact.display()
        );
    }
}

/// On non-Linux hosts, `include_bytes!` still needs a file at
/// `OUT_DIR/solenoid-base-image.tar.zst`. Write an empty one so the
/// crate compiles cleanly. The Linux-only `unpack_if_needed` API
/// gates on the const being non-empty before doing any work.
fn write_placeholder() {
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR must be set by cargo");
    let path = PathBuf::from(out_dir).join("solenoid-base-image.tar.zst");
    if let Err(e) = std::fs::write(&path, []) {
        panic!("failed to write placeholder {}: {e}", path.display());
    }
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}
