//! Builds two embedded image artifacts the daemon ships in its
//! binary via `include_bytes!`:
//!
//! 1. **Linux base-image rootfs** (`solenoid-base-image.tar.zst`) —
//!    consumed by the native-Linux backend; built only when
//!    `CARGO_CFG_TARGET_OS == "linux"`. See
//!    `assets/base-image/{Containerfile,build.sh}` for the recipe.
//! 2. **macOS AVF guest image** (`solenoid-macos-guest.tar.zst`)
//!    containing `vmlinuz` + `initrd.img` + `rootdisk.raw` — consumed
//!    by the macOS AVF backend; built only when `CARGO_CFG_TARGET_OS
//!    == "macos"`. See `assets/macos-guest/{Containerfile,build.sh}`
//!    for the recipe.
//!
//! For each artifact, on the *other* platform we write an empty
//! placeholder file at `OUT_DIR/<name>` so the `include_bytes!` in
//! `src/{base_image,macos_guest_image}.rs` succeeds even when the
//! target-platform cfg gate is wide. The corresponding const is
//! cfg-gated to its real target, so the placeholder bytes never
//! reach a runtime that would try to use them.
//!
//! Each artifact has a `SOLENOID_PREBUILT_<NAME>` env-var escape
//! hatch — if the variable points at an existing file, that file is
//! copied into `OUT_DIR` and the per-platform build is skipped.
//! Useful inside toolbox containers, CI runners without rootless
//! podman/Colima, and bisect runs on hosts where the asset hasn't
//! changed since a known-good build. Runtime hash checks
//! (`unpack_if_needed`) are the regression net either way — drift
//! surfaces on the next daemon start.

use std::path::{Path, PathBuf};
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

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR must be set by cargo"));

    // Shared rerun: the entrypoint sources affect both images, since
    // both archives bundle the same `solenoid-agent-entrypoint`
    // binary (cross-compiled to x86_64-musl for Linux, aarch64-musl
    // for macOS).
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

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    build_linux_base_image(&workspace_dir, &out_dir, &target_os);
    build_macos_guest_image(&workspace_dir, &out_dir, &target_os);
}

/// Build (or placeholder-skip) the `solenoid-base-image.tar.zst`
/// artifact the Linux native backend embeds. Behavior:
///
/// - `SOLENOID_PREBUILT_BASE_IMAGE` env-var set → copy the named file
///   into `OUT_DIR` and skip the in-script build.
/// - target_os != linux → write an empty placeholder.
/// - target_os == linux → preflight (podman/docker + musl rust-std),
///   then invoke `assets/base-image/build.sh`.
fn build_linux_base_image(workspace_dir: &Path, out_dir: &Path, target_os: &str) {
    let asset_dir = workspace_dir.join("assets").join("base-image");
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("Containerfile").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("build.sh").display()
    );

    let artifact = "solenoid-base-image.tar.zst";

    // Dev-only escape hatch: if `SOLENOID_PREBUILT_BASE_IMAGE` points
    // at an existing `.tar.zst`, copy it into OUT_DIR and skip the
    // podman build.
    println!("cargo:rerun-if-env-changed=SOLENOID_PREBUILT_BASE_IMAGE");
    if let Ok(prebuilt) = std::env::var("SOLENOID_PREBUILT_BASE_IMAGE") {
        copy_prebuilt(&prebuilt, out_dir, artifact);
        return;
    }

    if target_os != "linux" {
        // `include_bytes!` in `src/base_image.rs` is cfg-gated to
        // Linux; on other targets the const is `&[]`. We still write
        // an empty placeholder defensively so the file exists at
        // `OUT_DIR/<artifact>` if the cfg gate widens later.
        write_placeholder(out_dir, artifact);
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

    // Preflight: x86_64-musl rust-std installed? Cargo's host-target
    // build doesn't need this, but the entrypoint's static-pie
    // compile inside the rootfs build does.
    require_musl_target(
        "x86_64-unknown-linux-musl",
        "Linux base-image rootfs",
        "the rootfs build's recursive cargo invocation",
    );

    invoke_build_script(&asset_dir, workspace_dir, out_dir, artifact, "base-image");
}

/// Build (or placeholder-skip) the `solenoid-macos-guest.tar.zst`
/// artifact the macOS AVF backend embeds. Behavior:
///
/// - `SOLENOID_PREBUILT_MACOS_GUEST_IMAGE` env-var set → copy the
///   named file into `OUT_DIR` and skip the in-script build.
/// - target_os != macos → write an empty placeholder.
/// - target_os == macos AND `assets/macos-guest/build.sh` does not
///   yet exist → write an empty placeholder + cargo:warning
///   (milestone 4.5d-W2 stub; W1 wires the actual build pipeline).
/// - target_os == macos AND build.sh exists → preflight (Colima or
///   Docker Desktop + aarch64-musl rust-std), then invoke it.
fn build_macos_guest_image(workspace_dir: &Path, out_dir: &Path, target_os: &str) {
    let asset_dir = workspace_dir.join("assets").join("macos-guest");
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("Containerfile").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("build.sh").display()
    );

    let artifact = "solenoid-macos-guest.tar.zst";

    println!("cargo:rerun-if-env-changed=SOLENOID_PREBUILT_MACOS_GUEST_IMAGE");
    if let Ok(prebuilt) = std::env::var("SOLENOID_PREBUILT_MACOS_GUEST_IMAGE") {
        copy_prebuilt(&prebuilt, out_dir, artifact);
        return;
    }

    if target_os != "macos" {
        write_placeholder(out_dir, artifact);
        return;
    }

    // Stub path: until W1 lands `assets/macos-guest/build.sh`, write
    // an empty placeholder so the workspace compiles cleanly on
    // macOS hosts. `macos_guest_image::unpack_if_needed` defensively
    // bails at runtime with a clear error if the embedded archive
    // is empty, so the daemon won't silently boot without a real
    // image — but `cargo build` succeeds.
    if !asset_dir.join("build.sh").exists() {
        println!(
            "cargo:warning=assets/macos-guest/build.sh not present yet (milestone 4.5d-W1 \
             pending); writing empty placeholder for {artifact}. The macOS AVF backend will \
             refuse to start sandboxes until the build pipeline lands."
        );
        write_placeholder(out_dir, artifact);
        return;
    }

    // Preflight: container engine present?
    if which("docker").is_none() && which("podman").is_none() && which("colima").is_none() {
        panic!(
            "no container engine found in PATH (looked for docker, podman, colima); \
             install one to build the macOS AVF guest image. On macOS: \
             `brew install colima docker && colima start`, or install Docker Desktop. \
             The image contains a Debian arm64 rootfs + kernel + initrd; building \
             requires a container runtime to materialize them."
        );
    }

    // Preflight: aarch64-musl rust-std for the cross-compiled
    // entrypoint that ships inside the guest rootfs.
    require_musl_target(
        "aarch64-unknown-linux-musl",
        "macOS AVF guest image",
        "the guest image's static-pie entrypoint compile",
    );

    invoke_build_script(&asset_dir, workspace_dir, out_dir, artifact, "macos-guest");
}

/// Copy a prebuilt artifact into `OUT_DIR`. Panics on missing source
/// or copy failure, since either is a misconfigured env var the
/// developer needs to see immediately.
fn copy_prebuilt(prebuilt: &str, out_dir: &Path, artifact: &str) {
    let src = PathBuf::from(prebuilt);
    if !src.exists() {
        panic!("prebuilt artifact {} does not exist", src.display());
    }
    let dest = out_dir.join(artifact);
    std::fs::copy(&src, &dest)
        .unwrap_or_else(|e| panic!("copy {} -> {}: {e}", src.display(), dest.display()));
    println!("cargo:rerun-if-changed={}", src.display());
}

/// Write an empty placeholder file at `OUT_DIR/<name>` so the
/// `include_bytes!` macro succeeds. The matching const in the
/// crate is cfg-gated to its real target platform, so the
/// placeholder bytes are never reached at runtime on a wrong-target
/// build.
fn write_placeholder(out_dir: &Path, name: &str) {
    let path = out_dir.join(name);
    if let Err(e) = std::fs::write(&path, []) {
        panic!("failed to write placeholder {}: {e}", path.display());
    }
}

/// Verify that the named musl target is installed via rustup.
/// Panics with an actionable install hint otherwise. Falls through
/// silently if rustup itself isn't reachable (a corp-stdlib install
/// is possible; the recursive cargo invocation in build.sh will
/// surface the real error if the stdlib genuinely isn't there).
fn require_musl_target(target: &str, image_name: &str, why: &str) {
    let Some(rustup) = which("rustup") else {
        return;
    };
    let installed = Command::new(&rustup)
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    if !installed.contains(target) {
        panic!(
            "the `{target}` rust-std target is not installed but is required by {image_name} \
             ({why}). Install with: `rustup target add {target}`"
        );
    }
}

/// Invoke `<asset_dir>/build.sh` with `OUT_DIR` and `WORKSPACE_DIR`
/// set. Verifies the named artifact lands in `OUT_DIR` afterward.
fn invoke_build_script(
    asset_dir: &Path,
    workspace_dir: &Path,
    out_dir: &Path,
    artifact: &str,
    image_name: &str,
) {
    let script = asset_dir.join("build.sh");
    let status = Command::new("bash")
        .arg(&script)
        .env("OUT_DIR", out_dir)
        .env("WORKSPACE_DIR", workspace_dir)
        // Stop cargo's RUSTFLAGS / target-dir from leaking into the
        // recursive cargo invocation that builds the entrypoint --
        // those env vars belong to the parent build.
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", script.display()));
    if !status.success() {
        panic!(
            "assets/{image_name}/build.sh failed with status {status:?}; \
             see stderr above for the failing pipeline step"
        );
    }

    let produced = out_dir.join(artifact);
    if !produced.exists() {
        panic!(
            "build.sh exited 0 but did not produce {} -- pipeline bug",
            produced.display()
        );
    }
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}
