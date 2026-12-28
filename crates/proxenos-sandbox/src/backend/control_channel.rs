// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox control-channel state installed by either
//! backend (`NativeLinuxBackend` on Linux,
//! `NativeMacOsVmBackend` on macOS) after a successful
//! `SandboxControlHello` handshake. Both backends are
//! `cfg(target_os = ...)`-gated, so this doc uses plain
//! backticks rather than intra-doc-links — the targets
//! aren't both in scope on either platform.
//!
//! Single owner-task drives the connection's I/O. Since t13/151 it
//! splits the connection and runs one loop per direction, so a send to
//! the guest that waits never stops the routing of the guest's frames:
//!
//! - **the writer loop** `tokio::select!`s between three sources, and
//!   sends on the write half:
//!   - **outbound mpsc** — the backend's `exec_in` and `signal` paths
//!     push [`SandboxControlFrame`]s onto an `mpsc::Sender` they each
//!     hold; the owner task pops and sends.
//!   - **refusal notice** (gortyn/6.2) — on a VM tier with an agent door,
//!     the sandbox's latest-value notice slot; the owner task sends each
//!     newest content as a tag-18 frame, outside the FIFO (and the egress
//!     notice slot, as tag 21, on the same terms).
//! - **the reader loop** awaits the next inbound frame on the read half,
//!   decodes, and routes `ExecOutput`/`ExitFrame` to the matching
//!   exec_id slot (and, since v1.0/8.1, `PtyOutput` to the matching
//!   attach slot).
//!
//! The first loop to end ends both. One reader still serves every exec
//! and attach of the sandbox: a consumer that stops reading its own
//! stream backs up the reader, and so the guest, for all of them.
//!
//! On disconnect or write error, the owner task drains the active-exec
//! and active-attach maps (closing exit channels, signaling failure to
//! any in-flight `exec_in` or live attach) and exits. The backend's
//! per-sandbox map drops the `LiveControlChannel` when the supervisor
//! task observes the init's exit OR `destroy()` runs.

use crate::attach::{AttachCommand, AttachEvent, AttachSession, DEFAULT_TERM};
use crate::error::SandboxError;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_proto::audit::{SandboxExecCompletedPayload, SandboxExecFailedPayload};
use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
use proxenos_proto::sandbox_control::{
    AgentRefusalNotice, EgressRefusalNotice, ExecOutput, ExecRequest, ExitFrame, FlushReply,
    FlushRequest, PtyOutput, SandboxControlFrame,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc, oneshot};
use zeroize::Zeroize;

/// The outgoing FIFO's depth: the frames exec, attach, signal and the
/// handshake's one-shot deliveries share. A refusal notice never takes a
/// slot here (gortyn/6.2, Q07) — it rides its own latest-value slot.
pub(crate) const OUTGOING_CAPACITY: usize = 64;

/// Send-side handle plus registration table held by the backend.
///
/// One value per active sandbox post-handshake. Cloning the
/// outgoing-frame sender is cheap (mpsc Sender is Clone) so
/// concurrent `exec_in` calls share access.
///
/// The whole handle is `Clone` for the same reason: every field is an
/// `mpsc::Sender` or an `Arc`, so a clone shares the SAME owner task
/// and the SAME registration maps. That lets `ControlHost`'s
/// exec/attach paths lift a channel out of the `live_control_channels`
/// map and DROP the read guard before doing anything that can block —
/// tokio's `RwLock` is write-preferring, so a reader parked on a full
/// bounded channel would otherwise queue `destroy`'s writer and, behind
/// it, every subsequent reader for the whole backend (R21).
#[derive(Debug, Clone)]
pub struct LiveControlChannel {
    /// Cloneable send handle into the owner task. The backend's
    /// `exec_in` and `signal` push frames here.
    pub outgoing: mpsc::Sender<SandboxControlFrame>,
    /// Registration map: exec_id → channels the owner task uses
    /// to forward stream chunks and the exit notification. The
    /// `exec_in` future inserts an entry on `ExecRequest` send
    /// and waits on `exit_rx`; the owner task removes the entry
    /// when the matching `ExitFrame` arrives.
    pub active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>>,
    /// Attach sibling of `active_execs` (v1.0/8.1): exec_id → the
    /// routing handles of a live PTY attach. [`Self::start_attach`]
    /// inserts; the owner task removes on the matching `ExitFrame`.
    /// Disjoint from `active_execs` by construction — one allocator
    /// (the backend's `next_exec_id`) feeds both.
    pub active_attaches: Arc<Mutex<HashMap<i64, ActiveAttach>>>,
    /// Flush sibling (release-readiness harness image): flush_id → the
    /// one-shot its waiter holds. `Self::flush` inserts and removes; the
    /// owner task delivers the matching `FlushReply` and drops the rest on
    /// close, so a waiter sees the channel end rather than hang.
    pub pending_flushes: Arc<Mutex<HashMap<u64, oneshot::Sender<FlushReply>>>>,
}

/// Why a harness-image flush did not complete. The caller kills anyway and
/// logs it once at WARN (the operator's R1 ruling, 2026-10-20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FlushFailure {
    /// The deadline passed, the enqueue onto the bounded outgoing queue
    /// included.
    TimedOut,
    /// No live control channel, or it closed before the reply.
    Disconnected,
    /// The guest answered with an error: its own text, bounded and escaped
    /// at display, never parsed.
    Guest(String),
}

/// The most of the guest's flush error text a log line carries.
const FLUSH_ERROR_TEXT_MAX: usize = 256;

impl std::fmt::Display for FlushFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut => f.write_str("timed out"),
            Self::Disconnected => f.write_str("the control channel is gone"),
            Self::Guest(text) => {
                let end = (0..=text.len().min(FLUSH_ERROR_TEXT_MAX))
                    .rev()
                    .find(|&i| text.is_char_boundary(i))
                    .unwrap_or(0);
                write!(f, "the guest reported {:?}", &text[..end])
            }
        }
    }
}

/// Per-exec routing handles installed by `exec_in` and consumed by
/// the owner task as `ExecOutput`/`ExitFrame` flow back.
#[derive(Debug)]
pub struct ActiveExec {
    /// Sender for `ExecOutput::stream == STDOUT` chunks.
    pub stdout_tx: mpsc::Sender<Vec<u8>>,
    /// Sender for `ExecOutput::stream == STDERR` chunks.
    pub stderr_tx: mpsc::Sender<Vec<u8>>,
    /// One-shot for the `ExitFrame`.
    pub exit_tx: Option<oneshot::Sender<ExitFrame>>,
}

/// Per-attach routing handles installed by
/// [`LiveControlChannel::start_attach`] (v1.0/8.1).
#[derive(Debug)]
pub struct ActiveAttach {
    /// Sender for `PtyOutput` chunks. The exit does NOT ride this
    /// directly — it goes through `exit_tx` to the attach's
    /// exit-waiter task, which audits and then forwards the final
    /// [`AttachEvent::Exit`] on its own clone of this sender (so the
    /// audit entry never races the slot teardown).
    pub event_tx: mpsc::Sender<AttachEvent>,
    /// One-shot for the `ExitFrame`, consumed by the exit-waiter.
    pub exit_tx: Option<oneshot::Sender<ExitFrame>>,
}

impl LiveControlChannel {
    /// Construct a new channel by handing the connection to a
    /// dedicated owner task. Returns the backend-side handle.
    ///
    /// `notices` is the sandbox's refusal-notice slot on a VM tier with an
    /// agent door (gortyn/6.2, P6-10): the owner task sends its newest value
    /// as a tag-18 frame, beside — never inside — the outgoing FIFO. `None`
    /// on the container tier (its notice is a file) and on HCS (no agent
    /// door): nothing is ever sent.
    ///
    /// `egress_notices` is the egress twin (`future/0214`): the sandbox's
    /// egress refusal notice slot on a VM tier whose egress is wired for a
    /// `DnsAllowList` sandbox (AVF and Firecracker), sent as tag 21 by the
    /// same owner task, on the same terms. `None` on the container tier (a
    /// file), on HCS (no writable run dir in its guest yet:
    /// owed/release-readiness/t13/52) and for a sandbox without egress.
    pub fn spawn(
        sandbox_id: proxenos_types::SandboxId,
        conn: proxenos_ipc::Connection,
        notices: Option<crate::agent::NoticeSlot>,
        egress_notices: Option<crate::egress::EgressNoticeSlot>,
    ) -> LiveControlChannel {
        Self::spawn_with_hello(sandbox_id, conn, notices, egress_notices).0
    }

    /// [`Self::spawn`], and what tells of the guest's `EntrypointHello`: it resolves
    /// when that frame has come, and fails when the connection has ended without it.
    pub(crate) fn spawn_with_hello(
        sandbox_id: proxenos_types::SandboxId,
        conn: proxenos_ipc::Connection,
        notices: Option<crate::agent::NoticeSlot>,
        egress_notices: Option<crate::egress::EgressNoticeSlot>,
    ) -> (LiveControlChannel, oneshot::Receiver<()>) {
        let (hello_tx, hello_rx) = oneshot::channel();
        let (outgoing_tx, outgoing_rx) = mpsc::channel::<SandboxControlFrame>(OUTGOING_CAPACITY);
        let active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let active_attaches: Arc<Mutex<HashMap<i64, ActiveAttach>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending_flushes: Arc<Mutex<HashMap<u64, oneshot::Sender<FlushReply>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tokio::spawn(owner_task(
            sandbox_id,
            conn,
            outgoing_rx,
            notices,
            egress_notices,
            active_execs.clone(),
            active_attaches.clone(),
            pending_flushes.clone(),
            hello_tx,
        ));

        let channel = LiveControlChannel {
            outgoing: outgoing_tx,
            active_execs,
            active_attaches,
            pending_flushes,
        };
        (channel, hello_rx)
    }

    /// Ask the entrypoint to `syncfs` every harness-image mount and wait
    /// for its reply, all within `deadline` (release-readiness harness
    /// image, R1). The deadline covers the enqueue: a full outgoing queue
    /// counts against it. No task outlives the call: the timeout runs in
    /// the caller's future, and the registration is removed on every exit.
    pub(crate) async fn flush(
        &self,
        flush_id: u64,
        deadline: std::time::Duration,
    ) -> Result<(), FlushFailure> {
        let (tx, rx) = oneshot::channel();
        self.pending_flushes.lock().await.insert(flush_id, tx);
        let frame = SandboxControlFrame {
            body: Some(ScfBody::FlushRequest(FlushRequest { flush_id })),
        };
        let outcome = tokio::time::timeout(deadline, async {
            self.outgoing
                .send(frame)
                .await
                .map_err(|_| FlushFailure::Disconnected)?;
            match rx.await {
                Ok(reply) if reply.ok => Ok(()),
                Ok(reply) => Err(FlushFailure::Guest(reply.error)),
                Err(_) => Err(FlushFailure::Disconnected),
            }
        })
        .await
        .unwrap_or(Err(FlushFailure::TimedOut));
        self.pending_flushes.lock().await.remove(&flush_id);
        outcome
    }

    /// Start a `tty: true` exec on this channel and return the live
    /// duplex [`AttachSession`] (v1.0/8.1). Shared by both backends'
    /// `attach_in` — the Linux/macOS pair are the two immediate
    /// callers that justify the shared fn.
    ///
    /// Mirrors the backends' `exec_in` sequence: register the routing
    /// slot BEFORE sending the request; audit `sandbox.exec_started`
    /// (with `tty = true` — the append-only payload field, not a new
    /// kind); send the `ExecRequest`; spawn the exit-waiter that
    /// audits `sandbox.exec_completed`/`exec_failed` (the same
    /// mapping `exec_in` applies) and forwards the final
    /// [`AttachEvent::Exit`]. A send failure cleans the slot up and
    /// audits `exec_failed("entrypoint_disconnected")`, like
    /// `exec_in`. No per-exec wall clock: an interactive session has
    /// no natural timeout (the sandbox-lifetime wall clock still
    /// applies), so `wall_time_ms = 0` rides the frame.
    pub async fn start_attach(
        &self,
        sandbox_id: proxenos_types::SandboxId,
        exec_id: i64,
        command: &AttachCommand,
        audit: Arc<dyn AuditLog>,
        authorizing_capability: String,
    ) -> Result<AttachSession, SandboxError> {
        let argv_hash = sha256_argv_hash(&command.argv);

        let (event_tx, event_rx) = mpsc::channel::<AttachEvent>(64);
        let (exit_tx, exit_rx) = oneshot::channel::<ExitFrame>();
        self.active_attaches.lock().await.insert(
            exec_id,
            ActiveAttach {
                event_tx: event_tx.clone(),
                exit_tx: Some(exit_tx),
            },
        );

        let started =
            super::exec_started_payload(sandbox_id, &argv_hash, &authorizing_capability, 0, true);
        let event = proxenos_audit::build_event(started, None, None, None, Some(sandbox_id));
        audit.append_or_log(event).await;

        // Literal env entries + the guaranteed TERM. The resolved
        // term wins over any TERM in `env`: it is pushed last and the
        // entrypoint applies entries in order (later wins).
        let term = if command.term.is_empty() {
            DEFAULT_TERM
        } else {
            &command.term
        };
        let mut env: Vec<String> = command
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        env.push(format!("TERM={term}"));

        let frame = SandboxControlFrame {
            body: Some(ScfBody::ExecRequest(ExecRequest {
                exec_id,
                argv: command.argv.clone(),
                env,
                working_dir: command
                    .cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                wall_time_ms: 0,
                tty: true,
                init_rows: command.rows,
                init_cols: command.cols,
            })),
        };
        let started_at = std::time::Instant::now();
        if self.outgoing.send(frame).await.is_err() {
            self.active_attaches.lock().await.remove(&exec_id);
            audit_attach_failed(
                &audit,
                sandbox_id,
                &argv_hash,
                "entrypoint_disconnected",
                "",
            )
            .await;
            return Err(SandboxError::Backend(
                "control channel closed before exec_request send".into(),
            ));
        }

        // Exit-waiter: forwards the final event to the consumer and
        // audits the outcome. Holding its own event_tx clone means
        // the exit delivery never races the owner task's slot
        // removal. An Err on the oneshot means the owner task died
        // (sandbox teardown / entrypoint disconnect) before an exit
        // frame arrived.
        tokio::spawn(async move {
            match exit_rx.await {
                Ok(exit) => {
                    let _ = event_tx
                        .send(AttachEvent::Exit {
                            exit_code: exit.exit_code,
                            signal: exit.signal,
                        })
                        .await;
                    let elapsed_ms = started_at.elapsed().as_millis() as u64;
                    if exit.signal == 0 && exit.exit_code == 0 {
                        let payload = SandboxExecCompletedPayload {
                            sandbox_id: sandbox_id.to_string(),
                            argv_hash,
                            exit_code: 0,
                            wall_time_elapsed_ms: elapsed_ms,
                            peak_memory_bytes: 0,
                        };
                        let event = proxenos_audit::build_event(
                            payload,
                            None,
                            None,
                            None,
                            Some(sandbox_id),
                        );
                        audit.append_or_log(event).await;
                    } else {
                        let detail = if exit.signal != 0 {
                            format!("signal={}", exit.signal)
                        } else {
                            format!("exit_code={}", exit.exit_code)
                        };
                        audit_attach_failed(&audit, sandbox_id, &argv_hash, "child_spawn", &detail)
                            .await;
                    }
                }
                Err(_) => {
                    audit_attach_failed(
                        &audit,
                        sandbox_id,
                        &argv_hash,
                        "entrypoint_disconnected",
                        "",
                    )
                    .await;
                }
            }
        });

        Ok(AttachSession::new(exec_id, self.outgoing.clone(), event_rx))
    }
}

/// `sandbox.exec_failed` emission for the attach path (the
/// free-function analogue of the backends' `audit_exec_failed`
/// method — the exit-waiter task has no backend `self`).
async fn audit_attach_failed(
    audit: &Arc<dyn AuditLog>,
    sandbox_id: proxenos_types::SandboxId,
    argv_hash: &str,
    reason: &str,
    detail: &str,
) {
    let payload = SandboxExecFailedPayload {
        sandbox_id: sandbox_id.to_string(),
        argv_hash: argv_hash.to_string(),
        reason: reason.to_string(),
        detail: detail.to_string(),
    };
    let event = proxenos_audit::build_event(payload, None, None, None, Some(sandbox_id));
    audit.append_or_log(event).await;
}

/// SHA-256 of `argv[0..]` joined by 0x00, hex-encoded. Matches the
/// `argv_hash` field semantics in `proto/audit_events.proto`.
/// Shared home since v1.0/8.1 (`start_attach` joins the two
/// backends' `exec_in` as the third caller).
pub(crate) fn sha256_argv_hash(argv: &[String]) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    for (i, a) in argv.iter().enumerate() {
        if i > 0 {
            hasher.update([0u8]);
        }
        hasher.update(a.as_bytes());
    }
    let digest = hasher.finalize();
    proxenos_types::hex(digest.as_slice())
}

/// The next refusal notice to deliver: resolves with the slot's newest content
/// once it changes, `None` once the door's end is gone and nothing more can
/// arrive (one set just before that is still delivered first), and never
/// when there is no slot. Every change between two polls collapses into the
/// newest value — the latest-value slot's whole point (Q07).
async fn next_notice(slot: &mut Option<crate::agent::NoticeSlot>) -> Option<Arc<str>> {
    let Some(receiver) = slot else {
        return std::future::pending().await;
    };
    loop {
        if receiver.changed().await.is_err() {
            return None;
        }
        // The slot starts empty and is only ever set to a line, so an empty
        // read is the initial value marked changed: nothing to send yet.
        if let Some(line) = receiver.borrow_and_update().clone() {
            return Some(line);
        }
    }
}

/// Send one outgoing frame, then scrub what it carried. For a
/// `CredentialEnv` frame (H.3 of v1-prelim-housekeeping) the per-entry
/// `value` strings are zeroed immediately after the send returns —
/// `String::zeroize()` overwrites the heap-resident bytes via volatile
/// writes the optimizer cannot elide. The encoded frame still lives briefly
/// in tokio's `BytesMut` -> `Bytes` write-buffer chain inside `Framed`; that
/// residual is short-lived, outside our reach without bypassing the codec,
/// and is documented as the only remaining non-Zeroizing window after a
/// successful send. A failed send returns before the scrub, as it always
/// has; a frame dropped unsent is not scrubbed (owed
/// release-readiness/t13/154).
async fn send_then_scrub(
    tx: &mut proxenos_ipc::ConnectionWriteHalf<'_>,
    frame: &mut SandboxControlFrame,
) -> Result<(), proxenos_ipc::IpcError> {
    tx.send(&*frame).await?;
    if let Some(ScfBody::CredentialEnv(ce)) = &mut frame.body {
        for entry in &mut ce.entries {
            entry.value.zeroize();
        }
    }
    Ok(())
}

/// The connection's two directions run as two loops over its split halves,
/// inside this one task, and the first to end ends both (t13/151): a send to
/// the guest that waits (the guest is not reading because it is itself
/// blocked sending output) no longer stops the routing of the guest's
/// frames. The same shape as the ssh door's `run_ssh_relay`.
#[allow(clippy::too_many_arguments)]
async fn owner_task(
    sandbox_id: proxenos_types::SandboxId,
    mut conn: proxenos_ipc::Connection,
    mut outgoing_rx: mpsc::Receiver<SandboxControlFrame>,
    mut notices: Option<crate::agent::NoticeSlot>,
    mut egress_notices: Option<crate::egress::EgressNoticeSlot>,
    active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>>,
    active_attaches: Arc<Mutex<HashMap<i64, ActiveAttach>>>,
    pending_flushes: Arc<Mutex<HashMap<u64, oneshot::Sender<FlushReply>>>>,
    hello_tx: oneshot::Sender<()>,
) {
    {
        let mut hello_tx = Some(hello_tx);
        let (mut tx, mut rx) = conn.split();
        // The write half's ONE writer: the two notice slots and the FIFO.
        let writer = async {
            loop {
                tokio::select! {
                    // gortyn/6.2 (P6-10, Q07): the refusal notice, from its own
                    // latest-value slot — never a FIFO slot, so a flood of notices
                    // takes no exec or PTY capacity and collapses to the newest one.
                    // The write half is still ONE writer: a notice waits behind a
                    // frame already being sent, and a frame behind a notice.
                    notice = next_notice(&mut notices) => {
                        let Some(line) = notice else {
                            // The door's end is gone (the sandbox's agent channel
                            // closed): retire the arm; the channel lives on.
                            notices = None;
                            continue;
                        };
                        let frame = SandboxControlFrame {
                            body: Some(ScfBody::AgentRefusalNotice(AgentRefusalNotice {
                                line: line.as_bytes().to_vec(),
                            })),
                        };
                        if let Err(e) = tx.send(&frame).await {
                            tracing::warn!(
                                sandbox_id = %sandbox_id,
                                error = %e,
                                "control-channel owner: send failed; closing"
                            );
                            return;
                        }
                    }
                    // future/0214: the egress refusal notice, from its own
                    // latest-value slot on the same terms as tag 18 — no FIFO
                    // capacity, the newest content wins — as tag 21. The slot's
                    // sender lives in the sandbox's egress policy registration, so
                    // `unregister_sandbox_policy` (once no CONNECT holds a clone)
                    // retires this arm.
                    notice = next_notice(&mut egress_notices) => {
                        let Some(content) = notice else {
                            egress_notices = None;
                            continue;
                        };
                        let frame = SandboxControlFrame {
                            body: Some(ScfBody::EgressRefusalNotice(EgressRefusalNotice {
                                content: content.as_bytes().to_vec(),
                            })),
                        };
                        if let Err(e) = tx.send(&frame).await {
                            tracing::warn!(
                                sandbox_id = %sandbox_id,
                                error = %e,
                                "control-channel owner: send failed; closing"
                            );
                            return;
                        }
                    }
                    // Outbound: drain the mpsc and send; a `CredentialEnv`
                    // frame is scrubbed after its send (`send_then_scrub`).
                    maybe_frame = outgoing_rx.recv() => {
                        let Some(mut frame) = maybe_frame else {
                            tracing::info!(sandbox_id = %sandbox_id, "control-channel owner: all outgoing senders dropped; closing");
                            return;
                        };
                        if let Err(e) = send_then_scrub(&mut tx, &mut frame).await {
                            tracing::warn!(
                                sandbox_id = %sandbox_id,
                                error = %e,
                                "control-channel owner: send failed; closing"
                            );
                            return;
                        }
                    }
                }
            }
        };
        // Inbound: decode, route.
        let reader = async {
            loop {
                match rx.recv::<SandboxControlFrame>().await {
                    Ok(Some(frame)) => match frame.body {
                        Some(ScfBody::ExecOutput(out)) => {
                            route_exec_output(&active_execs, out).await;
                        }
                        Some(ScfBody::PtyOutput(out)) => {
                            route_pty_output(&active_attaches, out).await;
                        }
                        Some(ScfBody::ExitFrame(exit)) => {
                            route_exit_frame(&active_execs, &active_attaches, exit).await;
                        }
                        Some(ScfBody::EntrypointHello(_)) => {
                            tracing::debug!(sandbox_id = %sandbox_id, "entrypoint hello received");
                            // Nobody waits for it but the handshake of a guest that
                            // mounts after the answer.
                            if let Some(hello_tx) = hello_tx.take() {
                                let _ = hello_tx.send(());
                            }
                        }
                        // A reply whose id is not pending (a flush that
                        // already timed out) is dropped: it can never
                        // satisfy a later flush.
                        Some(ScfBody::FlushReply(reply)) => {
                            let waiter = pending_flushes.lock().await.remove(&reply.flush_id);
                            if let Some(waiter) = waiter {
                                let _ = waiter.send(reply);
                            } else {
                                tracing::debug!(
                                    sandbox_id = %sandbox_id,
                                    flush_id = reply.flush_id,
                                    "control-channel owner: a flush reply nobody waits for"
                                );
                            }
                        }
                        other => {
                            tracing::warn!(
                                sandbox_id = %sandbox_id,
                                ?other,
                                "control-channel owner: unexpected inbound frame"
                            );
                        }
                    },
                    Ok(None) => {
                        tracing::info!(sandbox_id = %sandbox_id, "control-channel owner: peer closed");
                        return;
                    }
                    Err(e) => {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %e,
                            "control-channel owner: recv error"
                        );
                        return;
                    }
                }
            }
        };
        // The first loop to end drops the other mid-await. The read half's
        // `recv` is cancel-safe; a dropped send leaves at most a partial
        // frame on a connection that is being dropped anyway.
        tokio::select! {
            () = writer => {}
            () = reader => {}
        }
    }

    // Cleanup: drop active execs so any pending exec_in futures see
    // their exit_rx close and return an error, and active attaches so
    // each exit-waiter audits entrypoint_disconnected and the relay's
    // event stream ends.
    active_execs.lock().await.clear();
    active_attaches.lock().await.clear();
    pending_flushes.lock().await.clear();
}

/// Route an `ExecOutput` chunk to its live exec slot.
///
/// The slot's sender is CLONED OUT and the mutex dropped before the
/// bounded `send` is awaited (R21/N5). Holding it across the send let a
/// stalled exec consumer block the owner task's routing and, with the
/// mutex held, every slot registration and removal on the channel — the
/// mechanism that parked `attach_in` and wedged the backend's control
/// plane. (A parked router still stops the owner's reader loop; that
/// backs up the guest for every exec and attach of the sandbox, the
/// residual head-of-line the module doc names.)
async fn route_exec_output(active_execs: &Arc<Mutex<HashMap<i64, ActiveExec>>>, out: ExecOutput) {
    let stdout_disc = proxenos_proto::sandbox_control::exec_output::Stream::Stdout as i32;
    let tx = {
        let execs = active_execs.lock().await;
        let Some(slot) = execs.get(&out.exec_id) else {
            return;
        };
        if out.stream == stdout_disc {
            slot.stdout_tx.clone()
        } else {
            slot.stderr_tx.clone()
        }
    };
    let _ = tx.send(out.chunk).await;
}

/// Route a `PtyOutput` chunk to its live attach slot. No slot means
/// output racing teardown (trailing bytes after a `PtyClose` /
/// after the exit) — dropped deliberately; the consumer is gone.
///
/// Sender cloned out and the mutex dropped before the bounded send —
/// see [`route_exec_output`] (R21/N5).
async fn route_pty_output(
    active_attaches: &Arc<Mutex<HashMap<i64, ActiveAttach>>>,
    out: PtyOutput,
) {
    let event_tx = {
        let attaches = active_attaches.lock().await;
        let Some(slot) = attaches.get(&out.exec_id) else {
            return;
        };
        slot.event_tx.clone()
    };
    let _ = event_tx.send(AttachEvent::Output(out.chunk)).await;
}

/// Route an `ExitFrame` to whichever table owns the exec_id (the two
/// are disjoint — one allocator feeds both).
async fn route_exit_frame(
    active_execs: &Arc<Mutex<HashMap<i64, ActiveExec>>>,
    active_attaches: &Arc<Mutex<HashMap<i64, ActiveAttach>>>,
    exit: ExitFrame,
) {
    {
        let mut execs = active_execs.lock().await;
        if let Some(mut slot) = execs.remove(&exit.exec_id) {
            if let Some(tx) = slot.exit_tx.take() {
                let _ = tx.send(exit);
            }
            return;
        }
    }
    let mut attaches = active_attaches.lock().await;
    if let Some(mut slot) = attaches.remove(&exit.exec_id)
        && let Some(tx) = slot.exit_tx.take()
    {
        let _ = tx.send(exit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N5 (repo-correctness hardening): the routing helpers must not
    /// hold their registration mutex across the bounded send.
    ///
    /// This is the mechanism that made R21 reachable. `owner_task`'s
    /// reader loop calls `route_exec_output`/`route_pty_output`; if
    /// either parks WITH the mutex held, `exec_in`'s slot registration
    /// and slot removal block too, so a single stalled consumer freezes
    /// the channel's whole bookkeeping surface. (When the owner was one
    /// loop, the same park also stopped it draining `outgoing_rx`;
    /// t13/151 split the loops.)
    ///
    /// Saturate a slot's stream sender, park the router on it, and
    /// assert the map is still lockable.
    #[tokio::test]
    async fn route_exec_output_parked_on_a_full_slot_still_releases_the_map() {
        let (stdout_tx, _stdout_rx_keepalive) = mpsc::channel::<Vec<u8>>(1);
        stdout_tx.send(b"prime".to_vec()).await.unwrap();
        let (stderr_tx, _stderr_rx) = mpsc::channel::<Vec<u8>>(1);
        let (exit_tx, _exit_rx) = oneshot::channel::<ExitFrame>();

        let active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>> =
            Arc::new(Mutex::new(HashMap::new()));
        active_execs.lock().await.insert(
            7,
            ActiveExec {
                stdout_tx,
                stderr_tx,
                exit_tx: Some(exit_tx),
            },
        );

        let routing = tokio::spawn({
            let active_execs = Arc::clone(&active_execs);
            async move {
                route_exec_output(
                    &active_execs,
                    ExecOutput {
                        exec_id: 7,
                        stream: proxenos_proto::sandbox_control::exec_output::Stream::Stdout as i32,
                        chunk: b"blocked".to_vec(),
                    },
                )
                .await;
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(
            !routing.is_finished(),
            "the router must still be parked on the full slot for this test to mean anything"
        );

        let locked =
            tokio::time::timeout(std::time::Duration::from_secs(2), active_execs.lock()).await;
        assert!(
            locked.is_ok(),
            "a router parked on a full stream channel must not hold active_execs — exec_in's \
             registration and slot removal both take it"
        );

        routing.abort();
    }

    /// t13/151: a `CredentialEnv` frame's values are
    /// zeroized once its send succeeds, through the ONE function the
    /// owner's writer loop uses. The peer still receives the plaintext
    /// values, so the scrub follows the send and does not precede it.
    /// Zeroized means the bytes in each value's own buffer read as zero
    /// (#929's review): an empty value alone would also pass `clear()`,
    /// which leaves the bytes, or `mem::take`, which frees them unscrubbed.
    #[cfg(unix)]
    #[tokio::test]
    async fn credential_env_is_zeroized_after_its_send() {
        use proxenos_proto::sandbox_control::{CredentialEntry, CredentialEnv};

        let (ours, theirs) = tokio::net::UnixStream::pair().unwrap();
        let mut conn = proxenos_ipc::Connection::from_uds_with_cid(ours, 3);
        let mut peer = proxenos_ipc::Connection::from_uds_with_cid(theirs, 3);

        let mut frame = SandboxControlFrame {
            body: Some(ScfBody::CredentialEnv(CredentialEnv {
                entries: vec![
                    CredentialEntry {
                        name: "API_KEY".into(),
                        value: "first-secret".into(),
                    },
                    CredentialEntry {
                        name: "OTHER".into(),
                        value: "second-secret".into(),
                    },
                ],
            })),
        };
        // Each value's buffer: where it is, how big, how much was written.
        let buffers: Vec<(*const u8, usize, usize)> = match &frame.body {
            Some(ScfBody::CredentialEnv(ce)) => ce
                .entries
                .iter()
                .map(|e| (e.value.as_ptr(), e.value.capacity(), e.value.len()))
                .collect(),
            _ => unreachable!(),
        };
        {
            let (mut tx, _rx) = conn.split();
            send_then_scrub(&mut tx, &mut frame).await.unwrap();
        }

        let Some(ScfBody::CredentialEnv(sent)) = &mut frame.body else {
            panic!("the frame's body changed kind");
        };
        assert_eq!(sent.entries.len(), 2);
        for (entry, &(ptr, capacity, len)) in sent.entries.iter_mut().zip(&buffers) {
            assert!(
                entry.value.is_empty(),
                "{}'s value must be zeroized after a successful send",
                entry.name
            );
            // `String` has no `as_ptr` of its own: through `Deref` it would
            // be the now-empty `str`'s, good for no bytes. `Vec::as_ptr` is
            // the buffer's own pointer, taken without a reference to the
            // bytes.
            // SAFETY: `as_mut_vec` asks that the bytes stay UTF-8 while the
            // borrow lives; nothing is written through it.
            let buffer = unsafe { entry.value.as_mut_vec() }.as_ptr();
            assert!(
                buffer == ptr && entry.value.capacity() == capacity,
                "{}'s value must keep its buffer: a replaced one leaves the old bytes unscrubbed",
                entry.name
            );
            // SAFETY: `buffer` is the value's own buffer pointer, so it may
            // read the whole allocation, which the value owns and so is
            // live, `capacity` bytes long per the check above. Its first
            // `len` bytes are initialized: the scrub keeps the buffer the
            // value was built in (the check alone cannot show that, as a
            // freed address may be reused), and zeroize writes zeros over
            // the whole capacity.
            let bytes = unsafe { std::slice::from_raw_parts(buffer, len) };
            assert!(
                bytes.iter().all(|&b| b == 0),
                "{}'s value bytes must read as zero after a successful send",
                entry.name
            );
        }

        let received: SandboxControlFrame = peer.recv().await.unwrap().unwrap();
        let Some(ScfBody::CredentialEnv(got)) = received.body else {
            panic!("the peer must receive the CredentialEnv frame");
        };
        let values: Vec<&str> = got.entries.iter().map(|e| e.value.as_str()).collect();
        assert_eq!(values, ["first-secret", "second-secret"]);
    }

    /// The `route_pty_output` twin of the above.
    #[tokio::test]
    async fn route_pty_output_parked_on_a_full_slot_still_releases_the_map() {
        let (event_tx, _event_rx_keepalive) = mpsc::channel::<AttachEvent>(1);
        event_tx
            .send(AttachEvent::Output(b"prime".to_vec()))
            .await
            .unwrap();
        let (exit_tx, _exit_rx) = oneshot::channel::<ExitFrame>();

        let active_attaches: Arc<Mutex<HashMap<i64, ActiveAttach>>> =
            Arc::new(Mutex::new(HashMap::new()));
        active_attaches.lock().await.insert(
            9,
            ActiveAttach {
                event_tx,
                exit_tx: Some(exit_tx),
            },
        );

        let routing = tokio::spawn({
            let active_attaches = Arc::clone(&active_attaches);
            async move {
                route_pty_output(
                    &active_attaches,
                    PtyOutput {
                        exec_id: 9,
                        chunk: b"blocked".to_vec(),
                    },
                )
                .await;
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!routing.is_finished(), "the router must still be parked");

        let locked =
            tokio::time::timeout(std::time::Duration::from_secs(2), active_attaches.lock()).await;
        assert!(
            locked.is_ok(),
            "a router parked on a full attach channel must not hold active_attaches"
        );

        routing.abort();
    }
}
