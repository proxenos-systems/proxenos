// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The crate's error type and the stop classification the supervisor reads.

use crate::vm::VmState;

/// What a framework call through this crate can fail with. The `Display` forms
/// carry no `avf` prefix: the caller names the operation it attempted.
#[derive(Debug, thiserror::Error)]
pub enum AvfError {
    /// The configuration could not be built or validated. Unsigned binaries land
    /// here too: `validateWithError:` names the missing
    /// `com.apple.security.virtualization` entitlement in `detail`.
    #[error("{step}: {detail}")]
    Config {
        /// The build step that failed, e.g. `disk image`.
        step: &'static str,
        /// The framework's description, or the OS error.
        detail: String,
    },
    /// `stop` found `canStop` false and dispatched nothing.
    #[error("can_stop=false, state={state:?}")]
    Refused {
        /// The state read in the same queue block as the guard.
        state: VmState,
    },
    /// `stopWithCompletionHandler:` threw an `NSException`, so the call did not complete.
    /// The header documents errors through the handler and no throw, and none has been
    /// observed; catching it keeps a throw from aborting the daemon.
    #[error("the framework threw: {detail}")]
    Threw {
        /// The exception's description.
        detail: String,
    },
    /// The framework's completion handler reported an error.
    #[error("{detail}")]
    Framework {
        /// The `NSError`'s description, domain and code.
        detail: String,
    },
    /// The framework released the completion block without calling it.
    #[error("the framework released the completion handler without calling it")]
    CompletionLost,
    /// The VM has no `VZVirtioSocketDevice`; the build always adds one.
    #[error("the VM has no virtio socket device")]
    NoSocketDevice,
    /// A [`crate::Backlog`] depth tokio's bounded channel cannot hold.
    #[error("a listener backlog cannot have a depth of {depth}")]
    InvalidBacklog {
        /// The refused depth.
        depth: usize,
    },
    /// The listener's channel closed.
    #[error("the listener's channel closed")]
    ListenerClosed,
}

impl AvfError {
    /// Whether a failed `stop` reached the VM. A later `Stopped` may be labelled
    /// the caller's own only when this is true (`future/0118`), so anything not
    /// known to have been dispatched answers false. The framework reports a
    /// conflicting transition through the handler ("if the guest stopped the
    /// virtual machine by the time it starts stopping", `VZVirtualMachine.h`), so
    /// `Framework` means the call was made, not that it stopped anything. A
    /// caller's own timeout around `stop` also counts as sent: the dispatch runs
    /// before the first await.
    #[must_use]
    pub fn sent(&self) -> bool {
        match self {
            Self::Framework { .. } | Self::CompletionLost => true,
            Self::Config { .. }
            | Self::Refused { .. }
            | Self::Threw { .. }
            | Self::NoSocketDevice
            | Self::InvalidBacklog { .. }
            | Self::ListenerClosed => false,
        }
    }
}
