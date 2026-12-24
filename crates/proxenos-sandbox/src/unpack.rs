// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What unpacking an embedded guest image did, shared by every image module.

/// What [`crate::unpack_if_needed`] did this call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpackOutcome {
    /// No-op: on-disk `.hash` matches the embedded archive's hash.
    AlreadyCurrent,
    /// Wiped and re-unpacked. The embedded archive's hex-encoded
    /// SHA-256 is returned for log attribution.
    Unpacked {
        /// Hex-encoded SHA-256 of the embedded archive bytes.
        hash: String,
    },
    /// This platform does not consume a base image (non-Linux).
    /// The daemon's calling code should silently skip the unpack
    /// step; the macOS AVF backend in 4.5 handles its own image.
    NotApplicable,
}
