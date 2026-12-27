// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The authority a mode-switched connection was admitted under, judged again
//! for as long as the connection lives: the host ssh relay
//! (owed/release-readiness/t13/14) and the PTY attach
//! (owed/release-readiness/t13/219).

use super::*;
use proxenos_capabilities::CapabilityCheckPass;
use tokio::sync::watch;

/// The longest the expiry wait sleeps before it reads the wall clock again.
/// `check` judges expiry by the wall clock, but tokio's timer runs on
/// `Instant`, which stops while the host is suspended on macOS and Linux, so
/// one sleep computed at the start could outlive a suspend by its whole length
/// (the egress proxy's `EXPIRY_POLL`, owed/release-readiness/t13/04). On
/// Windows `Instant` counts sleep (`docs/future/0154`): the slices are only
/// redundant there.
const EXPIRY_POLL: std::time::Duration = std::time::Duration::from_secs(1);

/// A capability that a live connection holds: the one its door checked, the
/// exact value that door required, the door's session, and the expiry the
/// door's own pass read (never a later `get()`).
///
/// A door subscribes to `CapabilityEngine::revocations` BEFORE its check: a
/// revocation that commits before the check is refused by it, and one after
/// the subscription marks the receiver, so it is judged by
/// [`Self::check_if_due`] or by [`Self::refusal`].
pub(crate) struct HeldCapability<'k> {
    kernel: &'k Kernel,
    capability: CapabilityId,
    required: CapabilityGrant,
    session: SessionId,
    expires_at: Option<OffsetDateTime>,
    /// The `operation_summary` of every check made here.
    recheck_summary: &'static str,
}

impl<'k> HeldCapability<'k> {
    pub(crate) fn new(
        kernel: &'k Kernel,
        pass: &CapabilityCheckPass,
        required: CapabilityGrant,
        session: SessionId,
        recheck_summary: &'static str,
    ) -> Self {
        Self {
            kernel,
            capability: pass.capability_id(),
            required,
            session,
            expires_at: pass.expires_at(),
            recheck_summary,
        }
    }

    pub(crate) fn capability(&self) -> CapabilityId {
        self.capability
    }

    /// The door's check again, through `check`, the one judge (it writes
    /// `capability.checked` or `capability.denied` itself). The ownership
    /// pre-check is not repeated: an owner never changes.
    async fn check(&self) -> Result<(), CapabilityError> {
        let ctx = CheckContext {
            calling_task: None,
            calling_session: Some(self.session),
            calling_sandbox: None,
            operation_summary: self.recheck_summary.to_owned(),
        };
        self.kernel
            .capabilities
            .check(self.capability, &self.required, ctx)
            .await
            .map(|_pass| ())
    }

    /// The check before the mode switch, made only when a revocation or the
    /// expiry landed since the door's own. The generation is marked seen
    /// BEFORE the check: a revocation during it reaches [`Self::refusal`].
    pub(crate) async fn check_if_due(
        &self,
        revocations: &mut watch::Receiver<u64>,
    ) -> Result<(), CapabilityError> {
        let expired = self
            .expires_at
            .is_some_and(|at| !(at - OffsetDateTime::now_utc()).is_positive());
        if !revocations.has_changed().unwrap_or(true) && !expired {
            return Ok(());
        }
        revocations.borrow_and_update();
        self.check().await
    }

    /// Resolves only on a refusal: waits for a revocation or the expiry, then
    /// checks again. A pass waits again; nothing here can admit. Every error
    /// of the check is a refusal, a store fault included. `None` is a
    /// generation whose sender is gone: the kernel holds the engine, so that
    /// is unreachable, and fail-closed if it ever is not.
    pub(crate) async fn refusal(
        &self,
        mut revocations: watch::Receiver<u64>,
    ) -> Option<CapabilityError> {
        // Set when the expiry woke the last pass and the re-check passed
        // anyway (an engine whose clock disagrees by a tick, or a wall clock
        // stepped back): the next expiry wait first sleeps one poll, so the
        // disagreement costs one `check` per poll, never a hot loop.
        let mut backoff = false;
        loop {
            let expiry = async {
                if backoff {
                    tokio::time::sleep(EXPIRY_POLL).await;
                }
                match self.expires_at {
                    Some(at) => loop {
                        let left = at - OffsetDateTime::now_utc();
                        if !left.is_positive() {
                            break;
                        }
                        let left = std::time::Duration::try_from(left).unwrap_or(EXPIRY_POLL);
                        tokio::time::sleep(left.min(EXPIRY_POLL)).await;
                    },
                    None => std::future::pending().await,
                }
            };
            backoff = tokio::select! {
                changed = revocations.changed() => {
                    if changed.is_err() {
                        return None;
                    }
                    false
                }
                () = expiry => true,
            };
            if let Err(e) = self.check().await {
                return Some(e);
            }
        }
    }
}
