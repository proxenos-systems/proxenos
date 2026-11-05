// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's `.mesh` branch, kernel side (gortyn/5.3 P5-2c): the
//! adapter that implements the sandbox crate's dial seam over the SAME dialer,
//! pin store and seat identity the host's tag-102 door uses.
//!
//! Two doors, one dialer. Their trust policy differs in exactly one
//! behaviour: the host door dials an unpinned seat and pins it on first
//! contact, while this branch refuses it before any mesh contact and never
//! writes a pin (PRD decision 4). Everything else — the dialer, its error
//! vocabulary, the pin store and the self-target rung — is shared. The
//! mismatch text shares only its stable prefix: the host door's remedy
//! ("dial again to re-pin") cannot work from a sandbox, whose own dial never
//! pins and whose guest `known_hosts` was fixed at create.
//!
//! Every input is a kernel type, so the adapter lives here rather than in the
//! daemon: the daemon only installs it into the proxies' late-bound slot once
//! its mesh dialer exists, and one rig can drive both doors over one fake
//! dialer (the kickoff's Q10).

use std::sync::{Arc, Weak};

use proxenos_sandbox::egress::{
    MeshDialActor, MeshDialFailure, MeshDialSeam, MeshPrecheckRefusal, MeshTunnel,
};
use tokio::sync::OwnedSemaphorePermit;

use crate::dispatch::ssh::{pin_fault_message, ssh_dial_error_wire_code};
use crate::grant_plane::GrantPlane;
use crate::ssh::{PinCheck, SshDialActor, SshDialError, SshDialer, SshPinStore};

/// `true` iff `target` is this seat's own device — the self-target rung both
/// doors share (the host door's P5-15, the branch's row 6c). Own identity is
/// the installed snapshot's SOLE binding of this process's endpoint, a RAM
/// read. When the seat cannot name itself (no grant plane, not enrolled, or a
/// tie) the rung is skipped rather than refused: missing our own identity
/// says nothing about whether the dial can resolve the target (the Codex
/// review's F6), and later rungs decide.
pub(crate) fn is_own_seat(grants: Option<&GrantPlane>, target: &str) -> bool {
    let Some(own) = grants.and_then(GrantPlane::seat_device_uuid) else {
        return false;
    };
    match (uuid::Uuid::parse_str(&own), uuid::Uuid::parse_str(target)) {
        (Ok(own), Ok(target)) => own == target,
        _ => false,
    }
}

/// The branch's dial seam over the kernel's dialer, pin store and grant plane.
pub struct EgressMeshAdapter {
    /// WEAK: the kernel owns the dialer. The daemon's dialer owns a
    /// flow-audit producer, and shutdown drains that pump only once every
    /// producer is gone — after it drops the kernel. The proxies holding this
    /// adapter outlive the kernel, so a strong reference here would hold the
    /// pump open and proxd would never exit.
    dialer: Weak<dyn SshDialer>,
    pins: Arc<SshPinStore>,
    grants: Option<Arc<GrantPlane>>,
}

impl EgressMeshAdapter {
    /// The adapter over the host door's own dialer (the one set into
    /// `Kernel::ssh_dialer`, held weakly) and pin store, and the grant plane
    /// that names this seat (`None` in a build or rig without one: the self
    /// rung is then skipped).
    pub fn new(
        dialer: &Arc<dyn SshDialer>,
        pins: Arc<SshPinStore>,
        grants: Option<Arc<GrantPlane>>,
    ) -> Self {
        Self {
            dialer: Arc::downgrade(dialer),
            pins,
            grants,
        }
    }
}

#[async_trait::async_trait]
impl MeshDialSeam for EgressMeshAdapter {
    fn precheck(&self, seat: &str) -> Result<(), MeshPrecheckRefusal> {
        // Row 6c.
        if is_own_seat(self.grants.as_deref(), seat) {
            return Err(MeshPrecheckRefusal::SelfTarget);
        }
        // Row 6d: the same question the guest's known_hosts derivation asked
        // at create (`pinned_keys`), so the WARN there and the refusal here
        // agree on what "unpinned" means.
        match self.pins.pinned_keys(seat) {
            Ok(keys) if keys.is_empty() => Err(MeshPrecheckRefusal::Unpinned),
            Ok(_) => Ok(()),
            Err(e) => Err(MeshPrecheckRefusal::PinStoreFault(pin_fault_message(&e))),
        }
    }

    async fn dial(
        &self,
        seat: &str,
        actor: MeshDialActor,
        slot: OwnedSemaphorePermit,
    ) -> Result<Box<dyn MeshTunnel>, MeshDialFailure> {
        let Some(dialer) = self.dialer.upgrade() else {
            return Err(MeshDialFailure::Dial(
                "the mesh dialer is gone (proxd is shutting down)".into(),
            ));
        };
        let dialed = dialer
            .open_ssh(
                seat.to_owned(),
                proxenos_grants::binding::TARGET_SERVICES[0].to_owned(),
                SshDialActor {
                    user: Some(actor.user),
                    session: Some(actor.session),
                    sandbox: Some(actor.sandbox),
                },
                // The dial's work, then the stream, hold the slot.
                Some(slot),
            )
            .await
            // The door's own message map: a target's refusal reason relays
            // only if registered, so no peer-authored string reaches a log.
            .map_err(|e| {
                let message = ssh_dial_error_wire_code(&e, seat).1;
                match e {
                    SshDialError::Refused(_) => MeshDialFailure::Refused(message),
                    _ => MeshDialFailure::Dial(message),
                }
            })?;
        // Verify-only against freshly read pins; a refusal drops `dialed` —
        // and with it the stream and its slot — before any splice.
        match self.pins.verify_only(seat, &dialed.host_keys) {
            Ok(PinCheck::Verified) => Ok(Box::new(dialed.stream)),
            // The remedy is two steps from the host — re-pin, then relaunch,
            // because the guest's known_hosts was read at create — and never
            // "dial again" from the sandbox (the gortyn/5.3 security review's
            // U12).
            Ok(PinCheck::Mismatch { pinned_at }) => Err(MeshDialFailure::HostKey(format!(
                "host key pin mismatch for {seat}.mesh: the served sshd host keys differ from the \
                 set pinned at {pinned_at}; the egress branch never pins — if this seat's host \
                 keys were legitimately rotated, remove its entry (ssh-keygen -R {seat}.mesh -f \
                 {path}), dial it once from the host (ssh {seat}.mesh), then relaunch the sandbox",
                path = self.pins.path().display()
            ))),
            Ok(PinCheck::Unpinned) => Err(MeshDialFailure::HostKey(format!(
                "{seat}.mesh has no host-key pin any more (it was removed after the pre-check); \
                 the egress branch never pins — dial it once from the host (ssh {seat}.mesh), \
                 then relaunch the sandbox"
            ))),
            Err(e) => Err(MeshDialFailure::HostKeyFault(pin_fault_message(&e))),
        }
    }
}
