// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The transport-agnostic control-channel host shared by the three
//! platform backends (byzantion/7.1, executing `docs/future/0047`
//! remedy 1).
//!
//! The platform backends (`native_linux` / `native_macos_vm` /
//! `native_windows_vm`) are deliberate structural twins: the genuine
//! platform deltas are the listener transport (UDS / AVF vsock /
//! HvSocket), peer attribution (SO_PEERCRED PID / vsock CID /
//! hypervisor-stamped `VmId` GUID), and the VM lifecycle. Everything
//! else about hosting a sandbox's control channel — the hello parse,
//! the nonce handshake, credential delivery, the exec surface — is
//! identical logic that was maintained as a three-file synchronized
//! edit. This module single-sources it.
//!
//! Like the sibling [`super::control_channel`] and [`super::gate`]
//! extractions, this module is **always compiled** on every target:
//! its contents are `proxenos_ipc::Connection` + tokio + proto types,
//! all transport-agnostic. The per-backend files keep their listener
//! accept loops and `Connection` construction (three genuinely
//! different transports) and delegate here.
//!
//! Wire compatibility is normative: every byte a guest observes —
//! frame shapes, error codes, error message strings — is identical to
//! what the per-backend copies produced (the two per-backend message
//! variants stay per-backend via parameters).

use crate::error::SandboxError;
use crate::supervisor::SandboxControlHello;
use proxenos_capabilities::CredentialOperation;
use proxenos_ipc::Connection;
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_types::{HandleId, SandboxId, TaskId};
use uuid::Uuid;

/// Result of a backend's `reconcile_at_startup` pass.
#[derive(Debug, Default, Clone)]
pub struct ReconcileReport {
    /// Number of `sandboxes` rows the reconcile pass examined.
    pub probed: usize,
    /// Number of rows the reconcile pass marked terminated due to
    /// a missing or stale backend handle.
    pub orphaned_terminated: usize,
}

/// One `EnvValue::Credential` entry from the spec, deferred to
/// post-handshake delivery (H.3 of v1-prelim-housekeeping). The
/// `create()` path never resolves credentials inline — resolved
/// bytes must not flow through backend-copied spec/cmdline memory
/// the daemon cannot zeroize. Credentials are resolved AFTER the
/// entrypoint completes its handshake and sent via a
/// `CredentialEnv` control-channel frame.
#[derive(Debug, Clone)]
pub(crate) struct PendingCredentialEntry {
    pub(crate) name: String,
    pub(crate) handle_id: HandleId,
    pub(crate) operation: CredentialOperation,
}

/// Per-sandbox pending credential set held until handshake. Keyed
/// by `SandboxId` in each backend's `pending_credentials` table.
/// The `owning_task` is the same across all entries for a given
/// `create()` call.
#[derive(Debug, Clone)]
pub(crate) struct PendingCredentials {
    pub(crate) owning_task: Option<TaskId>,
    pub(crate) entries: Vec<PendingCredentialEntry>,
}

/// Send a handshake-rejection `Error` frame (`permission_denied`) back
/// to the connecting guest. Every handshake refusal path funnels
/// through this so the wire shape cannot drift per-backend.
pub(crate) async fn send_handshake_error(
    conn: &mut Connection,
    request_id: u64,
    message: &str,
) -> Result<(), SandboxError> {
    let frame = ServerFrame {
        request_id,
        body: Some(server_frame::Body::Error(ipc::Error {
            code: "permission_denied".to_string(),
            message: message.to_string(),
        })),
    };
    conn.send(&frame)
        .await
        .map_err(|e| SandboxError::Backend(format!("send handshake error: {e}")))
}

/// Read the first frame off an accepted control-channel connection,
/// require a `SandboxControlHello` bound to THIS listener's
/// `sandbox_id`, and decode it. The caller (a per-backend
/// `handshake_one_*`) hands the connection plus the decoded hello to
/// `accept_control_handshake`, which re-checks the nonce + peer
/// attribution and installs the `LiveControlChannel`.
///
/// The validation order is normative: parse (`sandbox_id_bytes` is a
/// 16-byte UUID) → binding (the claimed id matches this listener) →
/// length (the nonce is 32 bytes). Every rejection sends the exact
/// per-copy wire string before returning.
///
/// `listener_label` is interpolated into the binding-mismatch wire
/// string and MUST stay byte-identical per backend: `"this listener"`
/// (Linux UDS) / `"this listener's VM"` (AVF) / `"this listener's
/// UVM"` (HCS).
pub(crate) async fn read_bound_control_hello(
    conn: &mut Connection,
    sandbox_id: SandboxId,
    listener_label: &'static str,
) -> Result<SandboxControlHello, SandboxError> {
    let frame: ipc::ClientFrame = match conn.recv().await {
        Ok(Some(f)) => f,
        Ok(None) => {
            return Err(SandboxError::Backend(
                "peer closed before first frame".into(),
            ));
        }
        Err(e) => return Err(SandboxError::Backend(format!("read first frame: {e}"))),
    };
    let hello = match frame.body {
        Some(ipc::client_frame::Body::SandboxControlHello(h)) => h,
        Some(_) | None => {
            let _ = send_handshake_error(
                conn,
                frame.request_id,
                "expected SandboxControlHello as first frame",
            )
            .await;
            return Err(SandboxError::Backend(
                "first frame was not SandboxControlHello".into(),
            ));
        }
    };
    let claimed = match Uuid::from_slice(&hello.sandbox_id_bytes) {
        Ok(u) => SandboxId(u),
        Err(_) => {
            let _ = send_handshake_error(
                conn,
                frame.request_id,
                "sandbox_id_bytes must be a 16-byte UUID",
            )
            .await;
            return Err(SandboxError::Backend("bad sandbox_id_bytes".into()));
        }
    };
    if claimed != sandbox_id {
        let _ = send_handshake_error(
            conn,
            frame.request_id,
            &format!("claimed sandbox_id does not match {listener_label}"),
        )
        .await;
        return Err(SandboxError::Backend(
            "sandbox_id mismatch on per-sandbox listener".into(),
        ));
    }
    let nonce: [u8; 32] = match hello.nonce.as_slice().try_into() {
        Ok(n) => n,
        Err(_) => {
            let _ = send_handshake_error(conn, frame.request_id, "nonce must be 32 bytes").await;
            return Err(SandboxError::Backend("bad nonce length".into()));
        }
    };
    Ok(SandboxControlHello {
        sandbox_id,
        nonce,
        request_id: frame.request_id,
    })
}
