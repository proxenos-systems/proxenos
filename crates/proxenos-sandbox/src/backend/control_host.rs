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

use crate::attach::{AttachCommand, AttachSession};
use crate::backend::control_channel::{ActiveExec, LiveControlChannel, sha256_argv_hash};
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::sandbox::TerminationReason;
use crate::spec::EnvValue;
use crate::supervisor::SandboxControlHello;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_ipc::Connection;
use proxenos_proto::audit::{SandboxExecCompletedPayload, SandboxSignalSentPayload};
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_proto::sandbox_control::{
    ExecRequest as ScExecRequest, SandboxControlFrame, SignalRequest as ScSignalRequest,
    sandbox_control_frame::Body as ScfBody,
};
use proxenos_types::{HandleId, SandboxId, TaskId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use tokio::sync::{RwLock, mpsc, oneshot};
use uuid::Uuid;

/// The per-backend control-channel state, held as one field
/// (`control: ControlHost`) by each platform backend. The inner
/// `Arc`s keep exactly the per-map shape the backends held as
/// individual fields — `create()`, `destroy()`, and the supervisor
/// tasks hold clones of individual maps, never of the whole host.
pub(crate) struct ControlHost {
    /// Hash-chained audit log; the exec/attach/signal surface
    /// appends `sandbox.exec_*` / `sandbox.signal_sent` events
    /// through it.
    pub(crate) audit: Arc<dyn AuditLog>,
    /// Pending-nonce table: `create()` populates an entry here
    /// before the guest can dial in; `accept_control_handshake`
    /// looks up the entry, bytewise-compares against the inbound
    /// hello, and removes on match. Never persisted to disk —
    /// daemon restarts forfeit pending sandboxes via reconcile.
    pub(crate) pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred from `create()` to
    /// post-handshake delivery (H.3 of v1-prelim-housekeeping). For
    /// each `EnvValue::Credential` entry on the spec, `create()`
    /// records the `(name, handle_id, operation)` triple here
    /// instead of calling the broker; `accept_control_handshake`
    /// resolves each via `Broker::use_handle_from_sandbox` AFTER
    /// the entrypoint's handshake completes and ships them in a
    /// `CredentialEnv` control-channel frame. Daemon restarts
    /// forfeit pending entries the same way `pending_nonces` does.
    pub(crate) pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// Active control-channel state per sandbox. Populated by
    /// `accept_control_handshake` after handshake; consulted by
    /// `exec_in`/`signal`. Cleared by `destroy()` and by the
    /// supervisor task when the sandbox exits.
    pub(crate) live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator. Wraps after
    /// 2^63 execs in a single daemon process — academic.
    pub(crate) next_exec_id: Arc<AtomicI64>,
}

impl ControlHost {
    pub(crate) fn new(audit: Arc<dyn AuditLog>) -> Self {
        Self {
            audit,
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            pending_credentials: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
        }
    }

    /// Whether a `LiveControlChannel` has been installed for the
    /// given sandbox — i.e., whether the entrypoint inside the
    /// sandbox has completed the `SandboxControlHello` handshake.
    pub(crate) async fn has_live_control_channel(&self, sandbox_id: SandboxId) -> bool {
        self.live_control_channels
            .read()
            .await
            .contains_key(&sandbox_id)
    }

    /// Execute a command in a running sandbox over its live control
    /// channel (pipe mode).
    ///
    /// Allocates an exec_id, sends an `ExecRequest` frame on the
    /// sandbox's live control channel, then waits for the matching
    /// `ExitFrame`. Stdout/stderr arrive as `ExecOutput` chunks
    /// (routed by `LiveControlChannel`'s owner task into per-exec
    /// mpsc channels) and are accumulated into the returned
    /// [`ExecutionReport`].
    ///
    /// Capability check: the `pass` must authorize a
    /// [`proxenos_capabilities::CapabilityGrant::SandboxExec`]
    /// covering this sandbox. The dispatch layer is responsible
    /// for the engine.check call before invoking us; this method
    /// does not re-check (the engine.check return value is the
    /// proof).
    ///
    /// Errors:
    /// - `SandboxError::NotFound` if no live control channel is
    ///   installed for `sandbox_id` (handshake not yet complete or
    ///   sandbox terminated).
    /// - `SandboxError::Backend` on connection / channel failures.
    pub(crate) async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let argv_hash = sha256_argv_hash(&command.argv);
        let wall_time_ms = command.wall_time.as_millis() as u64;

        // Register active-exec slot BEFORE sending the request.
        let (sender, mut stdout_rx, mut stderr_rx, exit_rx) = {
            let channels = self.live_control_channels.read().await;
            let Some(ch) = channels.get(&sandbox_id) else {
                return Err(SandboxError::NotFound);
            };
            let (stdout_tx, stdout_rx) = mpsc::channel::<Vec<u8>>(16);
            let (stderr_tx, stderr_rx) = mpsc::channel::<Vec<u8>>(16);
            let (exit_tx, exit_rx) = oneshot::channel();
            ch.active_execs.lock().await.insert(
                exec_id,
                ActiveExec {
                    stdout_tx,
                    stderr_tx,
                    exit_tx: Some(exit_tx),
                },
            );
            (ch.outgoing.clone(), stdout_rx, stderr_rx, exit_rx)
        };

        // sandbox.exec_started audit: argv is hashed (the full argv
        // is not audited, per the proto field comment).
        let started = super::exec_started_payload(
            sandbox_id,
            &argv_hash,
            &pass.capability_id().to_string(),
            wall_time_ms,
            false,
        );
        let event = proxenos_audit::build_event(started, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;

        // Convert ExecCommand.env (Vec<EnvEntry>) → Vec<String> of
        // KEY=VALUE pairs. Credential entries resolve at exec-spawn
        // time (4.4c-2 wires the per-exec credential injection if
        // it's needed; for v1 we only forward Literal entries to
        // keep the protocol surface small).
        let env_strs: Vec<String> = command
            .env
            .iter()
            .filter_map(|e| match &e.value {
                EnvValue::Literal(v) => Some(format!("{}={v}", e.name)),
                EnvValue::Credential { .. } => None,
            })
            .collect();

        let frame = SandboxControlFrame {
            body: Some(ScfBody::ExecRequest(ScExecRequest {
                exec_id,
                argv: command.argv.clone(),
                env: env_strs,
                working_dir: command
                    .cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                wall_time_ms,
                // Pipe-mode exec; the PTY fields belong to attach_in
                // (v1.0/8.1).
                tty: false,
                init_rows: 0,
                init_cols: 0,
            })),
        };
        let started_at = std::time::Instant::now();
        if sender.send(frame).await.is_err() {
            self.cleanup_active_exec(sandbox_id, exec_id).await;
            self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                .await;
            return Err(SandboxError::Backend(
                "control channel closed before exec_request send".into(),
            ));
        }

        let want_stdout = command.capture_stdout;
        let want_stderr = command.capture_stderr;
        let stdout_collector = tokio::spawn(async move {
            let mut buf = Vec::new();
            while let Some(chunk) = stdout_rx.recv().await {
                if want_stdout {
                    buf.extend_from_slice(&chunk);
                }
            }
            buf
        });
        let stderr_collector = tokio::spawn(async move {
            let mut buf = Vec::new();
            while let Some(chunk) = stderr_rx.recv().await {
                if want_stderr {
                    buf.extend_from_slice(&chunk);
                }
            }
            buf
        });

        let exit_frame = match exit_rx.await {
            Ok(f) => f,
            Err(_) => {
                self.cleanup_active_exec(sandbox_id, exec_id).await;
                self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                    .await;
                return Err(SandboxError::Backend(
                    "control channel closed before exit_frame".into(),
                ));
            }
        };

        let elapsed = started_at.elapsed();
        let stdout_bytes = stdout_collector.await.unwrap_or_default();
        let stderr_bytes = stderr_collector.await.unwrap_or_default();

        let (exit_code_opt, termination) = if exit_frame.signal != 0 {
            (
                None,
                Some(TerminationReason::Killed {
                    signal: exit_frame.signal,
                }),
            )
        } else {
            (Some(exit_frame.exit_code), None)
        };

        let report = ExecutionReport {
            exit_code: exit_code_opt,
            termination: termination.clone(),
            stdout: if want_stdout {
                Some(stdout_bytes)
            } else {
                None
            },
            stderr: if want_stderr {
                Some(stderr_bytes)
            } else {
                None
            },
            wall_time_elapsed: elapsed,
            // Peak-memory reporting is backend-specific and deferred
            // (Linux: cgroup peak, 4.4d; AVF/HCS expose no
            // host-visible guest cgroup).
            peak_memory_bytes: 0,
        };

        // Audit completion / failure.
        if termination.is_none() && exit_code_opt == Some(0) {
            let payload = SandboxExecCompletedPayload {
                sandbox_id: sandbox_id.to_string(),
                argv_hash,
                exit_code: 0,
                wall_time_elapsed_ms: elapsed.as_millis() as u64,
                peak_memory_bytes: 0,
            };
            let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
            self.audit.append_or_log(event).await;
        } else {
            let detail = match (&termination, exit_code_opt) {
                (Some(TerminationReason::Killed { signal }), _) => format!("signal={signal}"),
                (_, Some(code)) => format!("exit_code={code}"),
                _ => String::new(),
            };
            self.audit_exec_failed(sandbox_id, &argv_hash, "child_spawn", &detail)
                .await;
        }

        Ok(report)
    }

    /// Start an interactive PTY exec (v1.0/8.1) — `exec_in`'s attach
    /// sibling. The capability gate (`SandboxExec` name patterns) and
    /// ownership opacity ran in dispatch, exactly like `exec_in`;
    /// `pass` attributes the audit. The shared start logic (slot
    /// registration, the exec_started/completed audits, the
    /// `ExecRequest{tty}` frame, the exit-waiter) lives on
    /// [`LiveControlChannel::start_attach`].
    pub(crate) async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let channels = self.live_control_channels.read().await;
        let Some(ch) = channels.get(&sandbox_id) else {
            return Err(SandboxError::NotFound);
        };
        ch.start_attach(
            sandbox_id,
            exec_id,
            &command,
            self.audit.clone(),
            pass.capability_id().to_string(),
        )
        .await
    }

    /// Best-effort signal delivery to a sandbox's entrypoint
    /// (4.4c-1). The entrypoint propagates to all its children.
    pub(crate) async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        let outgoing = {
            let channels = self.live_control_channels.read().await;
            channels.get(&sandbox_id).map(|ch| ch.outgoing.clone())
        };
        let Some(sender) = outgoing else {
            return Err(SandboxError::NotFound);
        };
        let frame = SandboxControlFrame {
            body: Some(ScfBody::SignalRequest(ScSignalRequest {
                exec_id: 0,
                signal: super::signal_to_int(signal),
            })),
        };
        sender
            .send(frame)
            .await
            .map_err(|_| SandboxError::Backend("control channel closed".into()))?;

        let payload = SandboxSignalSentPayload {
            sandbox_id: sandbox_id.to_string(),
            signal: super::signal_str(signal).to_string(),
            authorizing_capability: pass.capability_id().to_string(),
        };
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;
        Ok(())
    }

    async fn audit_exec_failed(
        &self,
        sandbox_id: SandboxId,
        argv_hash: &str,
        reason: &str,
        detail: &str,
    ) {
        let payload = super::exec_failed_payload(sandbox_id, argv_hash, reason, detail);
        let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
        self.audit.append_or_log(event).await;
    }

    async fn cleanup_active_exec(&self, sandbox_id: SandboxId, exec_id: i64) {
        let channels = self.live_control_channels.read().await;
        if let Some(ch) = channels.get(&sandbox_id) {
            ch.active_execs.lock().await.remove(&exec_id);
        }
    }
}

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
