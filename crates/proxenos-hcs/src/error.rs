// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The crate error type. Pure (no Windows types) so it compiles on every
//! platform and the FFI modules can return it.

/// An error from the HCS / HvSocket binding.
#[derive(Debug, thiserror::Error)]
pub enum HcsError {
    /// An HCS API call (or its async operation) failed. Carries the HRESULT and
    /// the HCS result document (often empty; populated by
    /// `HcsWaitForOperationResult` on a failed operation).
    #[error("HCS {context} failed (hr={hr:#010x}): {result_doc}")]
    Hcs {
        /// The HCS function name, for the message.
        context: &'static str,
        /// The HRESULT (`>= 0` is success; this variant is only the failure path).
        hr: i32,
        /// The HCS-returned result document, if any.
        result_doc: String,
    },

    /// A WinSock call failed. Carries the `WSAGetLastError` code.
    #[error("WinSock {context} failed (WSA error {code})")]
    WinSock {
        /// The WinSock function name, for the message.
        context: &'static str,
        /// The `WSAGetLastError()` code.
        code: i32,
    },

    /// An HCS or operation handle could not be created, or an operation on a
    /// closed `ComputeSystem` was attempted.
    #[error("HCS {context}: {detail}")]
    Handle {
        /// What was being attempted.
        context: &'static str,
        /// A short reason.
        detail: &'static str,
    },

    /// Windows' list of compute systems could not be read.
    #[error("HCS {context}: the list cannot be read: {source}")]
    List {
        /// The HCS function name, for the message.
        context: &'static str,
        /// What was wrong with the list's JSON.
        #[source]
        source: serde_json::Error,
    },

    /// A host-side I/O error (e.g. joining the blocking-accept task).
    #[error("{context}: {source}")]
    Io {
        /// What was being attempted.
        context: &'static str,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}
