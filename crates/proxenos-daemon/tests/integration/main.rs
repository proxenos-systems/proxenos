// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary for `proxenos-daemon`.
//!
//! Every `proxd` daemon-tier e2e suite is a MODULE here rather than its own
//! top-level `tests/*.rs` file, so the workspace links ONE ~165 MB test binary
//! instead of sixteen. Each of those binaries statically links the whole daemon
//! (tokio, sqlx + bundled SQLite, rustls/ring, hyper/axum, prost,
//! proxenos-avf, …), so collapsing them is a three-way win: ~15× less e2e link
//! work, ~2.5 GB → ~170 MB of test binaries on disk, and — the reason this
//! exists — ONE cold macOS first-exec `syspolicyd` assessment at `nextest list`
//! time instead of sixteen, which is what used to thrash the gate
//! (`docs/future/0024`, "Deferred: Option B").
//!
//! nextest still forks one process per test, so per-test isolation is unchanged;
//! the 3.5k-line `common` harness is now compiled ONCE here instead of once per
//! consuming binary. Platform-gated suites keep their own file-level
//! `#![cfg(target_os = ...)]`, so on each host only the matching modules
//! contribute tests (the rest compile to empty). The Linux live suites are
//! serialized across the run by the `serial-sandboxes` nextest group, now keyed
//! by TEST NAME (the module path) rather than the old per-binary filter — see
//! `.config/nextest.toml`.

// `common` + every hermetic suite drives `proxd` over a Unix-domain socket
// (`proxenos_ipc::Connection::connect`, `#[cfg(unix)]`), so they are Unix-only.
// On Windows the daemon-mediated proof is `windows_daemon_e2e` (a named-pipe
// twin); gating these keeps `clippy --all-targets` / `cargo test` compiling
// there (v1.0/phase-12 M12.5a). Mirrors `proxenos-ipc`'s integration main.
#[cfg(unix)]
mod common;

// Hermetic suites (memory-backend `proxd`, no live VM).
#[cfg(unix)]
mod agent_forward_arm_cli_e2e;
#[cfg(unix)]
mod capabilities_e2e;
#[cfg(unix)]
mod credentials_e2e;
#[cfg(unix)]
mod e2e;
// Writes a `[mesh]` table, which a mesh-less proxd refuses.
#[cfg(all(unix, feature = "mesh"))]
mod host_door_e2e;
// gortyn/8.3: the Windows twin — hermetic, on a test-only pipe name.
#[cfg(all(windows, feature = "mesh"))]
mod host_door_pipe_e2e;
#[cfg(unix)]
mod jobs_e2e;
#[cfg(unix)]
mod pools_cli_e2e;
#[cfg(unix)]
mod pools_e2e;
#[cfg(unix)]
mod recipes_cli_e2e;
#[cfg(unix)]
mod recipes_e2e;
// The shared rig's own pins: a failed attach leaves no live child.
#[cfg(unix)]
mod rig_discovery;
#[cfg(unix)]
mod routing_e2e;
#[cfg(unix)]
mod sandbox_e2e;
// Only a Linux proxd embeds a Firecracker guest image.
#[cfg(target_os = "linux")]
mod shared_guest_image;
// What only a Linux proxd says at its start.
#[cfg(target_os = "linux")]
mod startup_log;
// Writes a `[mesh]` table, which a mesh-less proxd refuses.
#[cfg(all(unix, feature = "mesh"))]
mod serve_ssh_agent_e2e;
#[cfg(unix)]
mod ssh_e2e;
// A `proxd` run to its exit, isolated, on every platform (`common` is
// unix-only): the join ceremony's e2e use it.
mod isolated;
// The join ceremony's early lock at daemon startup (rr-join-j2-plan-1): a
// real proxd refuses busy before it reads or prepares anything.
mod startup_lock_e2e;
// future/0020: a second proxd with a state directory of its own.
#[cfg(unix)]
mod live_socket_e2e;
// The daemon's log file and its last error, on every platform.
mod log_file_e2e;
// The key of the local model port, on every platform.
mod http_key_e2e;
mod proxy_env_e2e;
// `proxd identity` through the real binary: it runs instead of the daemon.
mod identity_e2e;
// `proxd join` and `proxd leave` through the real binary, and a real daemon
// started on what the join installed (every platform).
mod join_e2e;
mod join_file_e2e;

// The Windows daemon-mediated proof (v1.0/phase-12 M12.5a): a real `proxd`
// child over `\\.\pipe\proxenos` drives create -> exec -> destroy + the
// egress/inference data-plane self-tests. Carries its own inner
// `#![cfg(windows)]` + the `PROXENOS_RUN_WINDOWS_DAEMON_E2E` opt-in, so it
// compiles to empty off-Windows and self-skips on hosted CI.
mod windows_daemon_e2e;
// Where the built `proxd` takes its DLLs from. Hermetic; empty off Windows.
mod windows_dlls;
// The two calls that see to it, read in `main.rs`. Every platform.
mod main_dll_order;
// future/0284: the SSH bridge against a Windows machine's real sshd service. Its
// own inner `#![cfg(windows)]` + the `PROXENOS_LIVE_SSHD_TEST` opt-in.
mod sshd_service_live_e2e;

// Live suites — each gated by its own inner `#![cfg(target_os = ...)]`, so the
// non-matching platform's module compiles to empty. The Linux halves are the
// `serial-sandboxes` group members (by test-name pattern); the macOS halves run
// under the in-process `PROXENOS_TEST_VM_CONCURRENCY` semaphore in `common`.
mod attach_live_e2e;
mod attach_live_e2e_macos;
mod recipes_live_e2e;
mod recipes_live_e2e_macos;
mod sandbox_live_e2e;
mod sandbox_live_e2e_firecracker;
mod sandbox_live_e2e_macos;
