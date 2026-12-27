// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Builds three embedded image artifacts the daemon ships in its
//! binary via `include_bytes!`:
//!
//! 1. **Linux base-image rootfs** (`proxenos-base-image.tar.zst`) —
//!    consumed by the native-Linux backend; built only when
//!    `CARGO_CFG_TARGET_OS == "linux"`. See
//!    `assets/base-image/{Containerfile,build.sh}` for the recipe.
//! 2. **macOS AVF guest image** (`proxenos-macos-guest.tar.zst`)
//!    containing `vmlinuz` + `initrd.img` + `rootdisk.raw` — consumed
//!    by the macOS AVF backend; built only when `CARGO_CFG_TARGET_OS
//!    == "macos"`. See `assets/macos-guest/{Containerfile,build.sh}`
//!    for the recipe.
//! 3. **Windows HCS guest image** (`proxenos-windows-guest.tar.zst`)
//!    containing `bzImage` + `initrd.img` — consumed by the Windows HCS
//!    backend. **Never built at cargo time** (the Linux kernel +
//!    initramfs are unbuildable on a Windows host); supplied via the
//!    `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` hatch from the out-of-band
//!    Odin build (`assets/windows-guest/build.sh`), else an empty
//!    placeholder.
//!
//! For each artifact, on the *other* platform we write an empty
//! placeholder file at `OUT_DIR/<name>` so the `include_bytes!` in
//! `src/{base_image,macos_guest_image}.rs` succeeds even when the
//! target-platform cfg gate is wide. The corresponding const is
//! cfg-gated to its real target, so the placeholder bytes never
//! reach a runtime that would try to use them.
//!
//! Each artifact has a `PROXENOS_PREBUILT_<NAME>` env-var escape
//! hatch — if the variable points at an existing file, that file is
//! copied into `OUT_DIR` and the per-platform build is skipped.
//! Useful inside toolbox containers, CI runners without rootless
//! podman/Colima, and bisect runs on hosts where the asset hasn't
//! changed since a known-good build. Runtime hash checks
//! (`unpack_if_needed`) are the regression net either way — drift
//! surfaces on the next daemon start.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What `proxenos-agent-entrypoint` is built from, relative to the workspace.
/// An input that is missing here silently leaves the entrypoint built before
/// its change in the image (owed/release-readiness/t7/27). A new path
/// dependency of the entrypoint has to be added by hand.
///
/// `src/` is watched as a directory (cargo scans it recursively): `main.rs` is
/// a thin dispatcher, and the guest-side logic lives beside it. The
/// entrypoint compiles `proto/` through `proxenos-proto`. `Cargo.lock` holds the
/// versions of its other dependencies, and the root `Cargo.toml` their
/// features, and a `[profile.release]` if one is ever added (none today).
/// Most changes to these two do not reach the entrypoint, and rebuild the
/// image all the same.
const ENTRYPOINT_INPUTS: &[&str] = &[
    "crates/proxenos-agent-entrypoint/src",
    "crates/proxenos-agent-entrypoint/Cargo.toml",
    "crates/proxenos-proto/src",
    "crates/proxenos-proto/build.rs",
    "crates/proxenos-proto/Cargo.toml",
    "proto",
    "Cargo.lock",
    "Cargo.toml",
];

/// What the guests' `build.sh` share, relative to the workspace. The macOS
/// guest is built here, so an input that is missing leaves an old image in
/// proxd. The last three count only in a release build of a guest
/// (`PROXENOS_GUEST_RELEASE=1`, `docs/build/base-image.md`), which a developer
/// can ask of a `cargo build` too.
const GUEST_BUILD_INPUTS: &[&str] = &[
    "assets/guest-trust-check.sh",
    "assets/guest-apt-snapshot.sh",
    "assets/guest-release.sh",
    "assets/guest-snapshot",
    "assets/guest-tools/Containerfile",
    "rust-toolchain.toml",
];

fn main() {
    // The crate root sits at `<workspace>/crates/proxenos-sandbox`.
    // Two `pop()`s walk us back to the workspace root.
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set by cargo"),
    );
    let mut workspace_dir = manifest_dir.clone();
    workspace_dir.pop();
    workspace_dir.pop();

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR must be set by cargo"));

    // Shared rerun: whatever the entrypoint is built from affects both
    // images, since both archives bundle the same `proxenos-agent-entrypoint`
    // binary (cross-compiled to x86_64-musl for Linux, aarch64-musl
    // for macOS).
    for input in ENTRYPOINT_INPUTS {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_dir.join(input).display()
        );
    }
    // For tests/integration/entrypoint_inputs.rs only, so the paths are
    // relative: no build path reaches a binary.
    println!(
        "cargo:rustc-env=PROXENOS_ENTRYPOINT_INPUTS={}",
        ENTRYPOINT_INPUTS.join(";")
    );
    for input in GUEST_BUILD_INPUTS {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_dir.join(input).display()
        );
    }
    println!(
        "cargo:rustc-env=PROXENOS_GUEST_BUILD_INPUTS={}",
        GUEST_BUILD_INPUTS.join(";")
    );
    println!("cargo:rerun-if-env-changed=PROXENOS_GUEST_RELEASE");
    // Every guest's build.sh records its packages and licence texts with these.
    for f in [
        "guest-licences.sh",
        "guest-licences.mjs",
        "components.json",
        "texts",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_dir
                .join("tools")
                .join("licences")
                .join(f)
                .display()
        );
    }

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    build_linux_base_image(&workspace_dir, &out_dir, &target_os);
    build_macos_guest_image(&workspace_dir, &out_dir, &target_os);
    build_windows_guest_image(&workspace_dir, &out_dir, &target_os);
    build_firecracker_guest_image(&workspace_dir, &out_dir, &target_os);
}

/// Build (or placeholder-skip) the `proxenos-base-image.tar.zst`
/// artifact the Linux native backend embeds. Behavior:
///
/// - `PROXENOS_PREBUILT_BASE_IMAGE` env-var set → copy the named file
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

    let artifact = "proxenos-base-image.tar.zst";

    // If `PROXENOS_PREBUILT_BASE_IMAGE` points at an existing
    // `.tar.zst`, copy it into OUT_DIR and skip the podman build. The
    // Linux jobs that ship proxd build the image in a step of their own
    // and pass it in here, to keep the licence texts written beside it
    // (owed/release-readiness/t13/72). Only existence is checked: an
    // empty file ships a proxd with no container image.
    println!("cargo:rerun-if-env-changed=PROXENOS_PREBUILT_BASE_IMAGE");
    if let Ok(prebuilt) = std::env::var("PROXENOS_PREBUILT_BASE_IMAGE") {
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
             the bundled base image (the rootfs `proxenos-sandbox` ships into \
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

/// Build (or placeholder-skip) the `proxenos-macos-guest.tar.zst`
/// artifact the macOS AVF backend embeds. Behavior:
///
/// - `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` env-var set → copy the
///   named file into `OUT_DIR` and skip the in-script build.
/// - target_os != macos → write an empty placeholder.
/// - target_os == macos → preflight (Colima or Docker Desktop +
///   aarch64-musl rust-std), then invoke `assets/macos-guest/build.sh`.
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

    let artifact = "proxenos-macos-guest.tar.zst";

    println!("cargo:rerun-if-env-changed=PROXENOS_PREBUILT_MACOS_GUEST_IMAGE");
    if let Ok(prebuilt) = std::env::var("PROXENOS_PREBUILT_MACOS_GUEST_IMAGE") {
        copy_prebuilt(&prebuilt, out_dir, artifact);
        return;
    }

    if target_os != "macos" {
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

/// Stage (or placeholder-skip) the `proxenos-windows-guest.tar.zst`
/// artifact the Windows HCS backend embeds (`bzImage` + `rootdisk.vhdx`).
///
/// **Never built at cargo time**, unlike the Linux/macOS images: the
/// guest is a Linux kernel + ext4-in-VHDX rootdisk, unbuildable on a Windows
/// host (no podman). The hosted Linux `guest-image-windows` job produces it
/// for the hosted Windows bundle producer; supported manual Linux builds use
/// the same script. Both supply it through the prebuilt env hatch. Behavior:
///
/// - `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` env-var set → copy the named
///   file into `OUT_DIR` and skip.
/// - otherwise (any platform) → write an empty placeholder. On Windows the
///   daemon then comes up with the sandbox backend disabled (the macOS
///   empty-image path); on other targets the const is `&[]` and the
///   placeholder is never read.
fn build_windows_guest_image(workspace_dir: &Path, out_dir: &Path, _target_os: &str) {
    let asset_dir = workspace_dir.join("assets").join("windows-guest");
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("Containerfile").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        asset_dir.join("build.sh").display()
    );

    let artifact = "proxenos-windows-guest.tar.zst";

    println!("cargo:rerun-if-env-changed=PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE");
    if let Ok(prebuilt) = std::env::var("PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE") {
        copy_prebuilt(&prebuilt, out_dir, artifact);
        return;
    }

    // No cargo-time build path: the guest is a Linux artifact. Always
    // placeholder absent the prebuilt hatch, on every platform.
    write_placeholder(out_dir, artifact);
}

/// Stage (or placeholder-skip) the `proxenos-firecracker-guest.tar.zst`
/// artifact the Linux Firecracker micro-VM backend embeds (`vmlinux` +
/// `rootdisk.ext4`).
///
/// **Never built at cargo time** (like the Windows guest, unlike the
/// Linux/macOS images): building it compiles a Linux kernel (~80 s on Odin's
/// 32 cores, several times that on a 4-core CI runner), which does not belong
/// in a `cargo build`. `assets/firecracker-guest/build.sh` produces it
/// out-of-band and the prebuilt env hatch supplies it:
///
/// - CI's `guest-image-firecracker` job builds it from the same commit and the
///   Linux bundle producers (`proxd-artifact-linux` in `ci.yml` and
///   `branch-bundles.yml`, `appimage-linux` in `release.yml`) set the hatch,
///   so a bundle-installed seat embeds the real guest.
/// - A developer build sets the hatch by hand (an image built on Odin), or
///   leaves it unset.
///
/// Behavior:
///
/// - `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` env-var set → copy the named
///   file into `OUT_DIR` and skip.
/// - otherwise (any platform) → write an empty placeholder. On Linux the daemon
///   then comes up with the micro-VM tier absent (the doctor probe may still
///   pass, but the tier is offered only with a real embedded image — the macOS
///   empty-image posture); on other targets the const is `&[]` and the
///   placeholder is never read. Only the self-hosted `linux` CI lane's tests
///   set it: with a real image every proxd-spawning test would unpack ~540 MB
///   into its state dir (the byzantion/8.5 ENOSPC on a 16 GiB `/tmp`), so the
///   daemon test fixture symlinks one shared unpack per guest hash into
///   each state dir instead.
fn build_firecracker_guest_image(workspace_dir: &Path, out_dir: &Path, _target_os: &str) {
    let asset_dir = workspace_dir.join("assets").join("firecracker-guest");
    for f in ["Containerfile", "build.sh", "build-kernel.sh"] {
        println!("cargo:rerun-if-changed={}", asset_dir.join(f).display());
    }

    let artifact = "proxenos-firecracker-guest.tar.zst";

    println!("cargo:rerun-if-env-changed=PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE");
    if let Ok(prebuilt) = std::env::var("PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE") {
        copy_prebuilt(&prebuilt, out_dir, artifact);
        return;
    }

    // No cargo-time build path: the guest is a Linux kernel + rootdisk. Always
    // placeholder absent the prebuilt hatch, on every platform.
    write_placeholder(out_dir, artifact);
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
