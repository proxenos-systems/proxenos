// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary (matklad single-binary pattern, see
//! docs/future/0024). Every module carries its own `#![cfg(windows)]` gate, so on
//! macOS/Linux this binary is empty and contributes no tests to the gate. `common`
//! holds the shared UVM-boot helper; `hcs_smoke` is the M12.2 binding round-trip;
//! `hvsocket_async` is the M12.3 tokio-reactor-over-AF_HYPERV resolution.

mod common;
mod hcs_smoke;
mod hvsocket_async;
