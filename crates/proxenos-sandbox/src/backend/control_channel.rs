// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Per-sandbox control-channel state installed by either
//! backend (`NativeLinuxBackend` on Linux,
//! `NativeMacOsVmBackend` on macOS) after a successful
//! `SandboxControlHello` handshake. Both backends are
//! `cfg(target_os = ...)`-gated, so this doc uses plain
//! backticks rather than intra-doc-links — the targets
//! aren't both in scope on either platform.
//!
//! Single owner-task drives the connection's I/O via `tokio::select!`
//! between two arms:
//!
//! - **outbound mpsc** — the backend's `exec_in` and `signal` paths
//!   push [`SandboxControlFrame`]s onto an `mpsc::Sender` they each
//!   hold; the owner task pops and sends.
//! - **inbound `recv`** — the owner task awaits the next inbound
//!   frame, decodes, and routes `ExecOutput`/`ExitFrame` to the
//!   matching exec_id slot.
//!
//! On disconnect or write error, the owner task drains the active-exec
//! map (closing exit channels, signaling failure to any in-flight
//! `exec_in`) and exits. The backend's per-sandbox map drops the
//! `LiveControlChannel` when the supervisor task observes the init's
//! exit OR `destroy()` runs.

use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
use proxenos_proto::sandbox_control::{ExecOutput, ExitFrame, SandboxControlFrame};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc, oneshot};
use zeroize::Zeroize;

/// Send-side handle plus registration table held by the backend.
///
/// One value per active sandbox post-handshake. Cloning the
/// outgoing-frame sender is cheap (mpsc Sender is Clone) so
/// concurrent `exec_in` calls share access.
#[derive(Debug)]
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

impl LiveControlChannel {
    /// Construct a new channel by handing the connection to a
    /// dedicated owner task. Returns the backend-side handle.
    pub fn spawn(
        sandbox_id: proxenos_types::SandboxId,
        conn: proxenos_ipc::Connection,
    ) -> LiveControlChannel {
        let (outgoing_tx, outgoing_rx) = mpsc::channel::<SandboxControlFrame>(64);
        let active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tokio::spawn(owner_task(
            sandbox_id,
            conn,
            outgoing_rx,
            active_execs.clone(),
        ));

        LiveControlChannel {
            outgoing: outgoing_tx,
            active_execs,
        }
    }
}

async fn owner_task(
    sandbox_id: proxenos_types::SandboxId,
    mut conn: proxenos_ipc::Connection,
    mut outgoing_rx: mpsc::Receiver<SandboxControlFrame>,
    active_execs: Arc<Mutex<HashMap<i64, ActiveExec>>>,
) {
    loop {
        tokio::select! {
            // Outbound: drain the mpsc and send. For `CredentialEnv`
            // frames (H.3 of v1-prelim-housekeeping), the daemon
            // immediately zeroes the per-entry `value` strings after
            // `conn.send` returns — `String::zeroize()` overwrites
            // the heap-resident bytes via volatile writes that the
            // optimizer cannot elide. The encoded frame still lives
            // briefly in tokio's `BytesMut` -> `Bytes` write-buffer
            // chain inside `Framed`; that residual is short-lived,
            // outside our reach without bypassing the codec, and is
            // documented as the only remaining non-Zeroizing window.
            maybe_frame = outgoing_rx.recv() => {
                let Some(mut frame) = maybe_frame else {
                    tracing::info!(sandbox_id = %sandbox_id, "control-channel owner: all outgoing senders dropped; closing");
                    break;
                };
                if let Err(e) = conn.send(&frame).await {
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        "control-channel owner: send failed; closing"
                    );
                    break;
                }
                if let Some(ScfBody::CredentialEnv(ce)) = &mut frame.body {
                    for entry in &mut ce.entries {
                        entry.value.zeroize();
                    }
                }
            }
            // Inbound: decode, route.
            recv_result = conn.recv::<SandboxControlFrame>() => {
                match recv_result {
                    Ok(Some(frame)) => match frame.body {
                        Some(ScfBody::ExecOutput(out)) => {
                            route_exec_output(&active_execs, out).await;
                        }
                        Some(ScfBody::ExitFrame(exit)) => {
                            route_exit_frame(&active_execs, exit).await;
                        }
                        Some(ScfBody::EntrypointHello(_)) => {
                            tracing::debug!(sandbox_id = %sandbox_id, "entrypoint hello received");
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
                        break;
                    }
                    Err(e) => {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %e,
                            "control-channel owner: recv error"
                        );
                        break;
                    }
                }
            }
        }
    }

    // Cleanup: drop active execs so any pending exec_in futures see
    // their exit_rx close and return an error.
    let mut execs = active_execs.lock().await;
    execs.clear();
}

async fn route_exec_output(active_execs: &Arc<Mutex<HashMap<i64, ActiveExec>>>, out: ExecOutput) {
    let execs = active_execs.lock().await;
    let Some(slot) = execs.get(&out.exec_id) else {
        return;
    };
    let stdout_disc = proxenos_proto::sandbox_control::exec_output::Stream::Stdout as i32;
    let tx = if out.stream == stdout_disc {
        &slot.stdout_tx
    } else {
        &slot.stderr_tx
    };
    let _ = tx.send(out.chunk).await;
}

async fn route_exit_frame(active_execs: &Arc<Mutex<HashMap<i64, ActiveExec>>>, exit: ExitFrame) {
    let mut execs = active_execs.lock().await;
    let Some(mut slot) = execs.remove(&exit.exec_id) else {
        return;
    };
    if let Some(tx) = slot.exit_tx.take() {
        let _ = tx.send(exit);
    }
}
