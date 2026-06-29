// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Consolidated integration-test binary (matklad single-binary pattern, see
//! docs/future/0024). The smoke module carries its own `#![cfg(windows)]` gate, so
//! on macOS/Linux this binary is empty and contributes no tests to the gate.

mod hcs_smoke;
