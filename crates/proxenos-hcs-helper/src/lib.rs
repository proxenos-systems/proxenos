// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The narrow privileged HCS-lifecycle helper (v1.0/phase-12 M12.5b).
//!
//! On Windows, `HcsCreateComputeSystem` needs an elevated token. Rather than run
//! the whole broker daemon elevated (the M12.5a dev posture — the large,
//! partly-network-facing broker surface on the OS's most-privileged token,
//! inverting capability-least-authority), M12.5b splits the elevated bracket into
//! this tiny helper. It does **only** create / start / stop UVMs and add the
//! folders that a start shares, holds each `proxenos_hcs::ComputeSystem` handle for
//! the UVM's lifetime (the handle is process-bound and last-handle-close terminates
//! the UVM, but not after a restart of Windows' VM service), and exposes nothing
//! else. For a stop that no handle answers it also lists Windows' compute systems and
//! opens one by its id, which another process may have made: `stop_policy` holds the
//! rule for which it may end (owed release-readiness/t6/08).
//!
//! The per-user daemon (NOT SYSTEM, NOT elevated) mints the `vm_id`, builds
//! the compute-system document, delegates these three calls over a scoped named
//! pipe, and binds the HvSocket data-planes itself — which works because HvSocket
//! bind/accept is gated by the per-service SDDL principal, not by process elevation
//! (M12.5b slice-A spike, E1).
//!
//! ## Trust boundary
//!
//! The helper <-> daemon pipe is the project's first named-pipe trust boundary.
//! The helper serves `proxenos_ipc::default_helper_pipe_name` with a SCOPED
//! security descriptor (CONNECT restricted to the per-user daemon's SID + the
//! helper / `LocalSystem` via `sddl::helper_pipe_sddl`, and OWNED by the
//! helper's own token user so the daemon's owner check admits it — review W1),
//! so only the authenticated broker can reach it; it acts solely on the three
//! VM-lifecycle requests of `proxenos.hcs_helper.v1`, and shares a folder only with
//! the rights of the user whose process asked (`shares`). The control-channel
//! nonce + the per-VM `Guid` attribution in the backend remain the inner
//! authenticators.
//!
//! ## Cross-platform shape
//!
//! The real surface (HCS + the named pipe) is `cfg(windows)`. Off Windows this
//! crate holds only the pure `attachment_policy` and `stop_policy` decisions
//! (tested on every lane) so the macOS/Linux workspace gate still builds it.

// Pure (every platform): the M5 disk-owner decision the server applies.
pub mod attachment_policy;
#[cfg(windows)]
pub mod client;
// Platform-neutral string building, so its pins run on every lane; only the
// Windows surface consumes it.
#[cfg(any(windows, test))]
pub mod sddl;
#[cfg(windows)]
pub mod server;
#[cfg(windows)]
mod shares;
// v1.0/phase-12 (M12.5b slice D): the SCM ServiceMain + install/uninstall tooling.
// Exposed from the lib (not buried in the bin) so `main.rs` calls into it and the
// install/uninstall/ServiceMain logic is unit-testable on Windows.
#[cfg(windows)]
pub mod service;
// Pure (every platform): when the helper may report a UVM stopped.
pub mod stop_policy;

#[cfg(windows)]
pub use client::HelperClient;
#[cfg(windows)]
pub use sddl::helper_pipe_sddl;
#[cfg(windows)]
pub use server::run_helper;
