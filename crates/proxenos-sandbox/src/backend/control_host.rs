// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The transport-agnostic control-channel host shared by the three
//! platform backends (byzantion/7.1, executing `docs/future/0047`
//! remedy 1).
//!
//! The platform backends (`firecracker` / `native_macos_vm` /
//! `native_windows_vm`) are deliberate structural twins: the genuine
//! platform deltas are the listener transport (hybrid vsock / AVF vsock /
//! HvSocket), peer attribution (vsock CID / hypervisor-stamped `VmId` GUID), and the VM lifecycle. Everything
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
use crate::backend::kept_output::{FinishedOutput, KeptOutput, OutputStream};
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecStop, ExecutionReport, Signal};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use crate::record::SandboxRecord;
use crate::sandbox::TerminationReason;
use crate::spec::{EnvValue, NetworkingMode};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use crate::store::SandboxStore;
use crate::supervisor::SandboxControlHello;
use async_trait::async_trait;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_capabilities::{CapabilityCheckPass, CredentialOperation};
use proxenos_credentials::Broker;
use proxenos_ipc::{Connection, PeerInfo};
use proxenos_proto::audit::{SandboxExecCompletedPayload, SandboxSignalSentPayload};
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_proto::sandbox_control::{
    ExecRequest as ScExecRequest, SandboxControlFrame, SignalRequest as ScSignalRequest,
    sandbox_control_frame::Body as ScfBody,
};
use proxenos_types::{HandleId, SandboxId, TaskId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use tokio::sync::{RwLock, mpsc, oneshot};
use uuid::Uuid;
use zeroize::Zeroizing;

/// How long the use of one credential handle may take before the log says that
/// the sandbox waits for it. A key store that a person has to unlock takes some
/// seconds when all is well.
const KEY_STORE_SLOW: std::time::Duration = std::time::Duration::from_secs(10);

/// The ONE hook the shared control-channel host is parameterized
/// over: resolving a connecting peer's transport identity to the
/// sandbox the backend attributed at `create()` time. Firecracker and
/// AVF resolve `PeerInfo.cid` (vsock) via the shared `Attribution`
/// map; HCS resolves
/// `PeerInfo.vm_id` (the hypervisor-stamped GUID) via its
/// backend-local map. The lookup stays INSIDE
/// [`ControlHost::accept_control_handshake`], AFTER the nonce pop —
/// that order is normative and cannot drift per-backend.
#[async_trait]
pub(crate) trait PeerAttribution: Send + Sync {
    /// `"cid"` | `"vm_id"` — interpolated into the
    /// existing handshake-error wire string, which stays
    /// byte-identical per backend.
    fn peer_kind(&self) -> &'static str;
    /// Resolve the connecting peer to the sandbox the backend
    /// attributed at create-time, or `None` if unknown.
    async fn attribute(&self, peer: &PeerInfo) -> Option<SandboxId>;
}

/// The per-backend control-channel state, held as one field
/// (`control: ControlHost`) by each platform backend. The inner
/// `Arc`s keep exactly the per-map shape the backends held as
/// individual fields — `create()`, `destroy()`, and the supervisor
/// tasks hold clones of individual maps, never of the whole host.
pub(crate) struct ControlHost {
    /// Tracing label naming the owning backend (`"native_linux_vm"` /
    /// `"native_macos_vm"` / `"native_windows_vm"`); log-only, never
    /// on the wire.
    pub(crate) backend_name: &'static str,
    /// Hash-chained audit log; the exec/attach/signal surface
    /// appends `sandbox.exec_*` / `sandbox.signal_sent` events
    /// through it.
    pub(crate) audit: Arc<dyn AuditLog>,
    /// Credential broker: `send_credential_env` resolves each
    /// pending entry via `Broker::use_handle_from_sandbox` after
    /// the handshake completes.
    pub(crate) broker: Arc<dyn Broker>,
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
    /// The VM tiers' SSH client files planned at `create()` (gortyn/3.3
    /// P3-30c), delivered as ONE `SshClientFiles` frame right after the
    /// credentials (step 5) and, like them, before the channel is exposed.
    /// Daemon restarts forfeit pending entries the same way `pending_nonces` does.
    pub(crate) pending_client_files: Arc<RwLock<HashMap<SandboxId, PendingClientFiles>>>,
    /// The VM tiers' refusal-notice slots (gortyn/6.2, P6-10), registered at
    /// `create()` for a sandbox with an agent door and handed to its
    /// `LiveControlChannel` at the handshake (step 4), so a notice set before
    /// the guest dialled in is still delivered. Cleared wherever
    /// `pending_client_files` is; HCS (no agent door) never registers one. Daemon restarts forfeit pending
    /// entries the same way `pending_nonces` does.
    pub(crate) pending_notices: Arc<RwLock<HashMap<SandboxId, crate::agent::NoticeSlot>>>,
    /// The VM tiers' EGRESS refusal-notice slots (`future/0214`), the twin of
    /// `pending_notices`: registered at `create()` for a `DnsAllowList`
    /// sandbox whose egress is wired — on AVF and Firecracker, never gated on
    /// the agent door — and handed to its `LiveControlChannel` at the
    /// handshake (step 4). Cleared wherever `pending_notices` is. HCS
    /// (no writable run dir in its guest yet:
    /// owed/release-readiness/t13/52) never registers one. Daemon
    /// restarts forfeit pending entries the same way `pending_nonces` does.
    pub(crate) pending_egress_notices:
        Arc<RwLock<HashMap<SandboxId, crate::egress::EgressNoticeSlot>>>,
    /// Active control-channel state per sandbox. Populated by
    /// `accept_control_handshake` after handshake; consulted by
    /// `exec_in`/`signal`. Cleared by `destroy()` and by the
    /// supervisor task when the sandbox exits.
    pub(crate) live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Monotonically-increasing exec_id allocator. Wraps after
    /// 2^63 execs in a single daemon process — academic.
    pub(crate) next_exec_id: Arc<AtomicI64>,
    /// The harness-image flush id allocator (release-readiness harness
    /// image): from 1, unique per daemon, so a late reply can never be
    /// taken for a later flush's.
    pub(crate) next_flush_id: Arc<AtomicU64>,
}

/// The bound on a harness-image flush before a stop's kill: one deadline on
/// every tier (the operator's ruling of 2026-10-20 — 3× and more the
/// measured `syncfs` maxima, AVF 636 ms and Firecracker 333 ms at
/// ≤ ~380 MiB dirty; HCS `assumed` until measured).
pub(crate) const HARNESS_IMAGE_FLUSH_DEADLINE: std::time::Duration =
    std::time::Duration::from_secs(2);

/// Flush a sandbox's harness image before a stop's kill (R1): `syncfs` in the
/// guest, bounded by [`HARNESS_IMAGE_FLUSH_DEADLINE`]. Never fails the stop: a
/// timeout, a closed channel or a guest error is logged once at WARN and the
/// caller kills anyway. Called only for a sandbox whose spec carries a
/// harness image, and never under the backend's `ExitGate` (the bound would
/// then hold every concurrent destroy). A free function over the host's maps
/// so a supervisor task, which holds clones of them, can call it too.
pub(crate) async fn flush_harness_image_on(
    live_control_channels: &RwLock<HashMap<SandboxId, LiveControlChannel>>,
    next_flush_id: &AtomicU64,
    backend_name: &'static str,
    sandbox_id: SandboxId,
) {
    let started = std::time::Instant::now();
    let channel = {
        let channels = live_control_channels.read().await;
        channels.get(&sandbox_id).cloned()
    };
    let outcome = match channel {
        Some(channel) => {
            let flush_id = next_flush_id.fetch_add(1, Ordering::Relaxed);
            channel.flush(flush_id, HARNESS_IMAGE_FLUSH_DEADLINE).await
        }
        None => Err(super::control_channel::FlushFailure::Disconnected),
    };
    let elapsed_ms = started.elapsed().as_millis();
    match outcome {
        Ok(()) => tracing::debug!(
            sandbox_id = %sandbox_id,
            elapsed_ms,
            backend = backend_name,
            "harness image flushed before the stop"
        ),
        Err(cause) => tracing::warn!(
            sandbox_id = %sandbox_id,
            elapsed_ms,
            backend = backend_name,
            %cause,
            "the harness image flush before the stop did not complete; stopping anyway \
             (recent harness writes may be lost; the next launch's fsck repairs)"
        ),
    }
}

impl ControlHost {
    pub(crate) fn new(
        backend_name: &'static str,
        audit: Arc<dyn AuditLog>,
        broker: Arc<dyn Broker>,
    ) -> Self {
        Self {
            backend_name,
            audit,
            broker,
            pending_nonces: Arc::new(RwLock::new(HashMap::new())),
            pending_credentials: Arc::new(RwLock::new(HashMap::new())),
            pending_client_files: Arc::new(RwLock::new(HashMap::new())),
            pending_notices: Arc::new(RwLock::new(HashMap::new())),
            pending_egress_notices: Arc::new(RwLock::new(HashMap::new())),
            live_control_channels: Arc::new(RwLock::new(HashMap::new())),
            next_exec_id: Arc::new(AtomicI64::new(1)),
            next_flush_id: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Flush a sandbox's harness image before a stop's kill (R1); see
    /// [`flush_harness_image_on`].
    pub(crate) async fn flush_harness_image(&self, sandbox_id: SandboxId) {
        flush_harness_image_on(
            &self.live_control_channels,
            &self.next_flush_id,
            self.backend_name,
            sandbox_id,
        )
        .await;
    }

    /// Accept a control-channel handshake from a sandbox's
    /// entrypoint — the shared body behind every backend's
    /// `SandboxSupervisor::accept_control_handshake` delegate.
    ///
    /// `attribution` is the per-backend peer hook (the one
    /// parameterized step); everything else — the nonce pop, the
    /// `SandboxControlReady`, credential delivery, channel
    /// installation — is identical across backends by construction.
    pub(crate) async fn accept_control_handshake(
        &self,
        attribution: &dyn PeerAttribution,
        conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError> {
        self.accept_control_handshake_of(attribution, conn, hello, false)
            .await
    }

    /// [`Self::accept_control_handshake`] of a guest that mounts its folders only
    /// `after_ready`, the answer to its hello (an HCS guest with shares, owed
    /// release-readiness/t6/03). Every other guest has mounted before it says hello.
    pub(crate) async fn accept_control_handshake_of(
        &self,
        attribution: &dyn PeerAttribution,
        mut conn: Connection,
        hello: SandboxControlHello,
        after_ready: bool,
    ) -> Result<(), SandboxError> {
        // 1. Nonce verification: pull the pending entry and
        //    bytewise-compare against the inbound hello. The pop is
        //    a consuming side effect and happens BEFORE the peer
        //    attribution lookup (step 2) — a rejected peer still
        //    burns the nonce.
        let expected_nonce = match self.pending_nonces.write().await.remove(&hello.sandbox_id) {
            Some(n) => n,
            None => {
                tracing::warn!(
                    backend = self.backend_name,
                    sandbox_id = %hello.sandbox_id,
                    "control handshake rejected: no pending nonce"
                );
                let _ = send_handshake_error(
                    &mut conn,
                    hello.request_id,
                    "no pending nonce for this sandbox",
                )
                .await;
                return Err(SandboxError::Backend("nonce_mismatch".into()));
            }
        };
        if expected_nonce != hello.nonce {
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %hello.sandbox_id,
                "control handshake rejected: nonce bytewise mismatch"
            );
            let _ = send_handshake_error(&mut conn, hello.request_id, "nonce mismatch").await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 2. Peer attribution: the connecting peer's transport
        //    identity (PID / CID / VmId — the per-backend hook) must
        //    map to this sandbox in the attribution table the
        //    backend populated at create-time.
        let attributed = attribution.attribute(conn.peer()).await;
        if attributed != Some(hello.sandbox_id) {
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %hello.sandbox_id,
                peer = ?conn.peer(),
                attributed = ?attributed,
                "control handshake rejected: peer does not match attribution"
            );
            let _ = send_handshake_error(
                &mut conn,
                hello.request_id,
                &format!(
                    "peer {} does not match sandbox attribution",
                    attribution.peer_kind()
                ),
            )
            .await;
            return Err(SandboxError::Backend("nonce_mismatch".into()));
        }

        // 3. Send SandboxControlReady with the same request_id.
        let ready = ServerFrame {
            request_id: hello.request_id,
            body: Some(server_frame::Body::SandboxControlReady(
                ipc::SandboxControlReady {},
            )),
        };
        if let Err(e) = conn.send(&ready).await {
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %hello.sandbox_id,
                error = %e,
                "control handshake: failed to send SandboxControlReady"
            );
            return Err(SandboxError::Backend(format!("send ready: {e}")));
        }

        // 4. Spawn the LiveControlChannel (its owner task begins draining the
        // outgoing mpsc immediately) and keep a clone of the outgoing sender.
        // We do NOT insert it into `live_control_channels` yet: credentials
        // must be enqueued first (step 5), then the VM tiers' SSH client
        // files (5b), so the `CredentialEnv` and `SshClientFiles` frames are
        // ordered ahead of any exec. `exec_in` returns `not_found` until the
        // insert in step 6, so the first exec a caller lands necessarily
        // arrives after both. gortyn/6.2: the channel takes the sandbox's
        // refusal-notice slot here (a VM tier's agent door only); a notice
        // is independent of those frames and of exec, so its order among
        // them is immaterial. The egress notice slot (`future/0214`, every
        // VM tier with egress wired) is taken the same way, for the same
        // reason.
        let notices = self.pending_notices.write().await.remove(&hello.sandbox_id);
        let egress_notices = self
            .pending_egress_notices
            .write()
            .await
            .remove(&hello.sandbox_id);
        let (channel, entrypoint_hello) =
            LiveControlChannel::spawn_with_hello(hello.sandbox_id, conn, notices, egress_notices);
        let outgoing = channel.outgoing.clone();

        // 4b. Such a guest is ready when it sends its `EntrypointHello`, after the
        // mounts. Until then `exec_in` says `not_found`, so that no command's time
        // limit runs during them. The wait ends with the connection too, at the latest
        // when the VM is stopped. Before step 5, so that a guest whose mounts fail has
        // used no credential handle.
        if after_ready {
            entrypoint_hello.await.map_err(|_| {
                SandboxError::Backend(
                    "the guest's connection ended before its folders were mounted".into(),
                )
            })?;
        }

        // 5. H.3: deliver pending credentials. The control_channel
        // owner task scrubs the in-frame strings via
        // `String::zeroize()` after the connection's send returns
        // successfully.
        let pending = self
            .pending_credentials
            .write()
            .await
            .remove(&hello.sandbox_id);
        if let Some(pending) = pending
            && let Err(e) = self
                .send_credential_env(hello.sandbox_id, pending, &outgoing)
                .await
        {
            // R25: the error names how many of how many were delivered, so
            // this line is interpretable against the `handle.used` audit
            // entries the resolution already wrote. Still non-fatal: the
            // handshake is post-create and asynchronous, so there is no
            // create call left to fail — the sandbox runs with whatever env
            // was delivered.
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %hello.sandbox_id,
                error = %e,
                "credential delivery incomplete; the agent will see the undelivered env \
                 vars as unset"
            );
        }

        // 5b. gortyn/3.3 (P3-30c): the VM tiers' SSH client files — ONE
        // `SshClientFiles` frame after `CredentialEnv` and, like it, ahead
        // of the channel's exposure in step 6, so the first exec a caller
        // can land sees both files or neither. Non-fatal like the
        // credentials: an undelivered frame leaves the stanza absent in
        // the guest, and `ssh` there has no ProxyCommand and no ambient
        // network — it fails closed.
        let files = self
            .pending_client_files
            .write()
            .await
            .remove(&hello.sandbox_id);
        if let Some(files) = files
            && let Err(e) = self
                .send_ssh_client_files(hello.sandbox_id, files, &outgoing)
                .await
        {
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %hello.sandbox_id,
                error = %e,
                "ssh client plumbing not delivered; ssh inside the sandbox has no \
                 ProxyCommand and fails closed"
            );
        }

        // 6. Only NOW expose the channel to `exec_in` — the `CredentialEnv`
        // frame is already enqueued ahead of any exec the caller can dispatch.
        self.live_control_channels
            .write()
            .await
            .insert(hello.sandbox_id, channel);
        tracing::info!(
            backend = self.backend_name,
            sandbox_id = %hello.sandbox_id,
            "control channel established"
        );

        Ok(())
    }

    /// Resolve each pending credential via the broker, assemble a
    /// `CredentialEnv` frame, and push it onto the
    /// LiveControlChannel's outgoing mpsc. The owner task handles
    /// the post-send scrub.
    ///
    /// **Partial resolution DELIVERS what it resolved (R25).** The loop is not
    /// transactional and cannot be made so here: each
    /// `use_handle_from_sandbox` irreversibly burns a `use_count_limit` slot
    /// and audits `handle.used` before the next entry is attempted. Pre-fix a
    /// failure at entry N `?`-returned, so entries 0..N-1 were SPENT and
    /// AUDITED while the frame was never sent — and the caller had already
    /// taken the `pending_credentials` entry, so there was no retry. The
    /// sandbox booted with EVERY credential env var unset while the audit
    /// trail said the handles were used: an uninterpretable trail plus a
    /// silent, unrecoverable failure.
    ///
    /// So on a failure at entry N this now:
    ///
    /// 1. stops — entry N+1 is never spent after N failed;
    /// 2. sends the entries 0..N-1 that WERE resolved, because those uses are
    ///    already charged and audited and dropping them converts a charged use
    ///    into nothing at all;
    /// 3. returns the error, naming how many of how many were delivered, so
    ///    the caller's log says what the audit trail means. If the connection
    ///    is gone by then, none were, and the error names the failure too.
    ///
    /// The key store has no time limit here: it may be waiting for a person.
    /// A wait of [`KEY_STORE_SLOW`] is logged once, and so is its end.
    ///
    /// The caller can be aborted at any await here (a close ends the control
    /// loop). Each use of a handle therefore runs in a task of its own: once
    /// begun it goes on to its audit entry, its secret is dropped zeroized and
    /// unread, and the next handle is not spent. What is resolved so far is
    /// zeroized too: it becomes plain strings only for the frame, after the
    /// last await.
    ///
    /// A true fix for the burn needs a broker-side reservation
    /// (resolve-all-then-charge), which is a broker design change, not a
    /// sandbox-layer one, and is out of scope here.
    async fn send_credential_env(
        &self,
        sandbox_id: SandboxId,
        pending: PendingCredentials,
        outgoing: &mpsc::Sender<SandboxControlFrame>,
    ) -> Result<(), SandboxError> {
        let total = pending.entries.len();
        let mut resolved: Vec<(String, Zeroizing<String>)> = Vec::with_capacity(total);
        let mut failure: Option<(String, SandboxError)> = None;

        for (index, entry) in pending.entries.into_iter().enumerate() {
            let broker = Arc::clone(&self.broker);
            let (handle_id, operation) = (entry.handle_id, entry.operation);
            let owning_task = pending.owning_task;
            let mut using = tokio::spawn(async move {
                broker
                    .use_handle_from_sandbox(handle_id, operation, owning_task, sandbox_id)
                    .await
            });
            let asked = tokio::time::Instant::now();
            let used = match tokio::time::timeout(KEY_STORE_SLOW, &mut using).await {
                Ok(used) => used,
                Err(_) => {
                    tracing::warn!(
                        backend = self.backend_name,
                        sandbox_id = %sandbox_id,
                        entry = %entry.name,
                        position = index + 1,
                        total,
                        waited_secs = asked.elapsed().as_secs(),
                        "still waiting for a credential of this sandbox; until it is answered, \
                         commands in the sandbox are refused as \"not found\" — the key store \
                         may be locked, or waiting for a person"
                    );
                    let used = using.await;
                    tracing::info!(
                        backend = self.backend_name,
                        sandbox_id = %sandbox_id,
                        entry = %entry.name,
                        waited_secs = asked.elapsed().as_secs(),
                        "the wait for a credential of this sandbox is over"
                    );
                    used
                }
            };
            let value = match used {
                Ok(used) => used.map_err(|e| e.to_string()),
                // The task panicked, or proxd ends.
                Err(_) => Err("the broker gave no answer".to_string()),
            }
            .map_err(|e| SandboxError::Backend(format!("credential resolution: {e}")))
            .and_then(|secret| {
                std::str::from_utf8(secret.as_bytes())
                    .map(|v| Zeroizing::new(v.to_string()))
                    .map_err(|_| {
                        SandboxError::Backend(
                            "credential bytes are not valid UTF-8 (cannot deliver as env)".into(),
                        )
                    })
            });
            match value {
                Ok(value) => resolved.push((entry.name, value)),
                Err(e) => {
                    // Stop here: never spend entry N+1 after N failed.
                    failure = Some((entry.name, e));
                    break;
                }
            }
        }

        let delivered = resolved.len();
        // Deliver what was resolved even on the failure path — those uses are
        // already charged and audited.
        if !resolved.is_empty() {
            let room = outgoing.reserve().await.map_err(|e| {
                let earlier = failure.as_ref().map_or_else(String::new, |(name, error)| {
                    format!("; resolution had failed at {name:?}: {error}")
                });
                SandboxError::Backend(format!(
                    "credential env send: {e}; delivered 0 of {total} entries, {delivered} \
                     resolved{earlier}"
                ))
            })?;
            let entries = resolved
                .into_iter()
                .map(
                    |(name, mut value)| proxenos_proto::sandbox_control::CredentialEntry {
                        name,
                        value: std::mem::take(&mut *value),
                    },
                )
                .collect();
            room.send(SandboxControlFrame {
                body: Some(ScfBody::CredentialEnv(
                    proxenos_proto::sandbox_control::CredentialEnv { entries },
                )),
            });
        }

        if let Some((name, error)) = failure {
            tracing::warn!(
                backend = self.backend_name,
                sandbox_id = %sandbox_id,
                failed_entry = %name,
                delivered,
                total,
                error = %error,
                "credential resolution failed partway; delivered the entries already charged \
                 and stopped — the remaining handles were NOT spent"
            );
            return Err(SandboxError::Backend(format!(
                "credential resolution failed at {name:?} after delivering {delivered} of \
                 {total} entries: {error}"
            )));
        }
        Ok(())
    }

    /// Push the planned `SshClientFiles` frame onto the LiveControlChannel's
    /// outgoing mpsc (gortyn/3.3 P3-30c). The frame was bounded at create
    /// (`PendingClientFiles::bounded`), so the only failure is a closed
    /// channel — the owner task is gone.
    async fn send_ssh_client_files(
        &self,
        sandbox_id: SandboxId,
        files: PendingClientFiles,
        outgoing: &mpsc::Sender<SandboxControlFrame>,
    ) -> Result<(), SandboxError> {
        outgoing.send(files.into_frame()).await.map_err(|e| {
            SandboxError::Backend(format!("ssh client files send to {sandbox_id}: {e}"))
        })
    }

    /// Whether a `LiveControlChannel` has been installed for the
    /// given sandbox — i.e., whether the entrypoint inside the
    /// sandbox has completed the `SandboxControlHello` handshake.
    // Linux's public surface never exposed a has_live_control_channel
    // accessor (macOS/Windows delegate to this), so on Linux LIB
    // builds the method has no non-test caller — allow, not expect:
    // the shared in-file tests DO call it, so the lint is dead-only
    // on the lib target and an expect would trip on the test target.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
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
    /// mpsc channels) and are kept, up to [`EXEC_OUTPUT_LIMIT`], for the
    /// returned [`ExecutionReport`], which says how much was left out.
    ///
    /// Capability check: the `pass` must authorize a
    /// [`proxenos_capabilities::CapabilityGrant::SandboxExec`]
    /// covering this sandbox. The dispatch layer is responsible
    /// for the engine.check call before invoking us; this method
    /// does not re-check (the engine.check return value is the
    /// proof).
    ///
    /// The per-exec wall clock (`command.wall_time`; zero disables it,
    /// `owed/release-readiness/t7/05`) is enforced HERE, host-side, so a
    /// stuck guest cannot hold the caller past it: at the deadline the
    /// exec is stopped ([`stop_timed_out_exec`]) and the report says
    /// [`TerminationReason::WallClockExceeded`] with no exit code — a
    /// result, not an error, like a signal kill. Once the deadline has
    /// fired the outcome is `WallClockExceeded` even if a natural exit
    /// frame lands during the stop, and the one audit row is
    /// `sandbox.exec_failed{reason: "wall_clock"}`. A request the channel
    /// never took before the deadline gets the same report; its row's
    /// detail says the command never started.
    ///
    /// `stop` is the caller's "nobody is waiting any more" signal
    /// (`owed/release-readiness/t13/03`: the dispatch door fires it when
    /// its client disconnects, sends a request mid-exec, or the daemon shuts
    /// down). A fired stop ends the exec the way the wall clock does
    /// ([`stop_timed_out_exec`], then the slot removal) and writes one
    /// `sandbox.exec_failed` whose reason is the stop's cause
    /// ([`ExecStopCause::reason_str`](crate::exec::ExecStopCause::reason_str));
    /// a stop already fired before the request is sent never starts the command. An
    /// exit frame that is already there wins over the stop, and while the
    /// exit is awaited a deadline that fired first keeps its `wall_clock`
    /// outcome (before the send, a stop ready at the same moment wins). The caller is gone,
    /// so the result is an error nobody reads.
    ///
    /// Errors:
    /// - `SandboxError::NotFound` if no live control channel is
    ///   installed for `sandbox_id` (handshake not yet complete or
    ///   sandbox terminated).
    /// - `SandboxError::Backend` on connection / channel failures, and when
    ///   `stop` ended the exec.
    /// - `SandboxError::ExecOutputLost` when captured output was lost to a
    ///   fault of proxd's own ([`collected_output`]), past the wall time too.
    ///
    /// The audit row is written first.
    pub(crate) async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
        stop: ExecStop,
    ) -> Result<ExecutionReport, SandboxError> {
        let exec_id = self.next_exec_id.fetch_add(1, Ordering::Relaxed);
        let argv_hash = sha256_argv_hash(&command.argv);
        // Rounded UP, so a sub-millisecond wall time (still a deadline,
        // below) never rides the wire or the audit as `0` ("disabled").
        let wall_time_ms =
            u64::try_from(command.wall_time.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX);

        // Register active-exec slot BEFORE sending the request.
        // Lift the channel out and drop the read guard BEFORE taking
        // `active_execs` — the owner task's routing path takes that
        // mutex, so holding the write-preferring `live_control_channels`
        // read lock over it is a narrower instance of R21.
        let ch = {
            let channels = self.live_control_channels.read().await;
            channels.get(&sandbox_id).cloned()
        };
        let Some(ch) = ch else {
            return Err(SandboxError::NotFound);
        };
        let (sender, mut stdout_rx, mut stderr_rx, mut exit_rx) = {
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
        // Zero disables the per-exec wall clock; a wall time too large to
        // add to the clock (the wire carries any u64) is no deadline.
        // (`is_zero`, not `wall_time_ms == 0`: a sub-millisecond wall time
        // is a deadline, never a silently disabled one.)
        let deadline = if command.wall_time.is_zero() {
            None
        } else {
            tokio::time::Instant::now().checked_add(command.wall_time)
        };
        let want_stdout = command.capture_stdout;
        let want_stderr = command.capture_stderr;
        let deadline_or_never = || async move {
            match deadline {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending().await,
            }
        };
        // The request's own send is under the deadline too: a guest that
        // stopped draining `outgoing` would otherwise hold the caller here,
        // before the clock below ever starts. A stop already cancelled wins
        // (biased), so a caller gone before the send never starts the command.
        let sent = tokio::select! {
            biased;
            cause = stop.stopped() => Err(cause),
            r = sender.send(frame) => Ok(Some(r)),
            _ = deadline_or_never() => Ok(None),
        };
        match sent {
            Err(cause) => {
                ch.active_execs.lock().await.remove(&exec_id);
                self.audit_exec_failed(
                    sandbox_id,
                    &argv_hash,
                    cause.reason_str(),
                    "exec_request not sent: the command never started",
                )
                .await;
                stop.mark_ended();
                return Err(SandboxError::Backend(STOPPED_DETAIL.into()));
            }
            Ok(Some(Ok(()))) => {}
            Ok(Some(Err(_))) => {
                ch.active_execs.lock().await.remove(&exec_id);
                self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                    .await;
                return Err(SandboxError::Backend(
                    "control channel closed before exec_request send".into(),
                ));
            }
            Ok(None) => {
                // The request never reached the guest, so there is nothing to
                // stop: the wall time still ended the wait, so the caller gets
                // the same `WallClockExceeded` report (recipe launch keeps its
                // `SetupCommandFailed{sandbox_id}`), and the row's detail says
                // the command never started. The slot goes through the channel
                // already held, not a fresh lookup a concurrent destroy could
                // miss.
                ch.active_execs.lock().await.remove(&exec_id);
                self.audit_exec_failed(
                    sandbox_id,
                    &argv_hash,
                    "wall_clock",
                    &format!(
                        "wall_time_ms={wall_time_ms}; exec_request not delivered: the command \
                         never started (the control channel is not draining)"
                    ),
                )
                .await;
                return Ok(ExecutionReport {
                    exit_code: None,
                    termination: Some(TerminationReason::WallClockExceeded),
                    stdout: want_stdout.then(Vec::new),
                    stdout_left_out: want_stdout.then_some(0),
                    stderr: want_stderr.then(Vec::new),
                    stderr_left_out: want_stderr.then_some(0),
                    wall_time_elapsed: started_at.elapsed(),
                    peak_memory_bytes: 0,
                });
            }
        }

        // One task reads both streams to their end, also past the limit: a
        // reader that stopped would block the command on a full pipe.
        let output_collector = tokio::spawn(async move {
            let mut kept = KeptOutput::new(EXEC_OUTPUT_LIMIT);
            loop {
                tokio::select! {
                    Some(piece) = stdout_rx.recv() => {
                        if want_stdout {
                            kept.push(OutputStream::Stdout, &piece);
                        }
                    }
                    Some(piece) = stderr_rx.recv() => {
                        if want_stderr {
                            kept.push(OutputStream::Stderr, &piece);
                        }
                    }
                    else => break,
                }
            }
            kept.finish()
        });

        enum Waited<E> {
            Exited(E),
            WallClock,
            Stopped(crate::exec::ExecStopCause),
        }
        // An exit frame already there wins over both stops (biased), so a
        // finished command keeps its own report and row.
        let waited = tokio::select! {
            biased;
            exited = &mut exit_rx => Waited::Exited(exited),
            _ = deadline_or_never() => Waited::WallClock,
            cause = stop.stopped() => Waited::Stopped(cause),
        };
        let exited = match waited {
            Waited::Exited(exited) => exited,
            stopped_by => {
                let stopped = stop_timed_out_exec(&sender, exec_id, &mut exit_rx).await;
                // The slot goes whether or not the exit was seen: that drops
                // the output senders, so the collector ends. A late exit
                // frame for this id then finds no slot and is dropped. Removed
                // through the channel already held (as above).
                ch.active_execs.lock().await.remove(&exec_id);
                let observed = match stopped {
                    Ok(exit) => format!(
                        "exit observed: exit_code={} signal={}",
                        exit.exit_code, exit.signal
                    ),
                    Err(why) => format!("exit not observed: {why}"),
                };
                if let Waited::Stopped(cause) = stopped_by {
                    // Nobody reads the answer: lost output only gets its log line.
                    let _ = collected_output(
                        sandbox_id,
                        want_stdout || want_stderr,
                        output_collector.await,
                    );
                    self.audit_exec_failed(sandbox_id, &argv_hash, cause.reason_str(), &observed)
                        .await;
                    stop.mark_ended();
                    return Err(SandboxError::Backend(STOPPED_DETAIL.into()));
                }
                let elapsed = started_at.elapsed();
                let collected = output_collector.await;
                self.audit_exec_failed(
                    sandbox_id,
                    &argv_hash,
                    "wall_clock",
                    &format!("wall_time_ms={wall_time_ms}; {observed}"),
                )
                .await;
                let output = collected_output(sandbox_id, want_stdout || want_stderr, collected)?;
                return Ok(ExecutionReport {
                    exit_code: None,
                    termination: Some(TerminationReason::WallClockExceeded),
                    stdout: want_stdout.then_some(output.stdout),
                    stdout_left_out: want_stdout.then_some(output.stdout_left_out),
                    stderr: want_stderr.then_some(output.stderr),
                    stderr_left_out: want_stderr.then_some(output.stderr_left_out),
                    wall_time_elapsed: elapsed,
                    peak_memory_bytes: 0,
                });
            }
        };
        let exit_frame = match exited {
            Ok(f) => f,
            Err(_) => {
                ch.active_execs.lock().await.remove(&exec_id);
                self.audit_exec_failed(sandbox_id, &argv_hash, "entrypoint_disconnected", "")
                    .await;
                return Err(SandboxError::Backend(
                    "control channel closed before exit_frame".into(),
                ));
            }
        };

        let elapsed = started_at.elapsed();
        let collected = output_collector.await;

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

        let output = collected_output(sandbox_id, want_stdout || want_stderr, collected)?;
        Ok(ExecutionReport {
            exit_code: exit_code_opt,
            termination,
            stdout: want_stdout.then_some(output.stdout),
            stdout_left_out: want_stdout.then_some(output.stdout_left_out),
            stderr: want_stderr.then_some(output.stderr),
            stderr_left_out: want_stderr.then_some(output.stderr_left_out),
            wall_time_elapsed: elapsed,
            // Peak-memory reporting is backend-specific and deferred
            // (Linux: cgroup peak, 4.4d; AVF/HCS expose no
            // host-visible guest cgroup).
            peak_memory_bytes: 0,
        })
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
        // Lift the channel out and DROP the read guard before
        // `start_attach`, which awaits an audit write and a bounded(64)
        // `outgoing.send`. tokio's `RwLock` is write-preferring, so a
        // reader parked on a full channel queues `destroy`'s writer and
        // every later reader behind it — one sandbox's non-draining
        // consumer would wedge the whole backend's control plane (R21).
        // This is the shape `signal` and `exec_in` already use.
        let ch = {
            let channels = self.live_control_channels.read().await;
            channels.get(&sandbox_id).cloned()
        };
        let Some(ch) = ch else {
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
    /// (4.4c-1). The entrypoint propagates it to every process in the
    /// sandbox (`kill(-1)`, then itself): exec children, a finished exec's
    /// leftovers, PTY attach sessions and `setsid`'d processes alike — so a
    /// HUP/USR1/USR2 also ends any of them that has no handler for it.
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
}

/// How long a timed-out exec gets after each stop signal for its exit
/// frame (send included, so a guest that stopped draining the channel
/// cannot hold the caller either).
#[cfg(not(test))]
const EXEC_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(5);
// One second under test: wide enough that a test's own audit appends never
// reach it, so a bound of `wall + EXEC_STOP_GRACE` separates "no stop
// attempted" from any stop (each attempt costs at least one grace).
#[cfg(test)]
const EXEC_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(1);

/// The error a stopped exec returns; its caller is gone, so nobody reads it.
const STOPPED_DETAIL: &str = "exec stopped: its caller is gone";

/// What a captured exec keeps of stdout and stderr together: one IPC frame,
/// less 64 KiB for the report's other fields and its envelopes, so the answer
/// always fits its frame. Without it the command decides how much proxd holds,
/// and an answer over the frame cap ends the caller's connection instead.
const EXEC_OUTPUT_LIMIT: usize = proxenos_ipc::MAX_FRAME_BYTES - 64 * 1024;

/// What the collector task of one exec kept. The task fails only on a fault of
/// proxd's own. A report would then call the lost output whole, so an exec that
/// captured a stream returns an error instead; its callers write the exec's audit
/// row first. An exec without capture has lost nothing.
fn collected_output(
    sandbox_id: SandboxId,
    captured: bool,
    collected: Result<FinishedOutput, tokio::task::JoinError>,
) -> Result<FinishedOutput, SandboxError> {
    collected.or_else(|error| {
        tracing::error!(%sandbox_id, captured, %error, "the task that collects an exec's output failed");
        if captured {
            return Err(SandboxError::ExecOutputLost);
        }
        Ok(FinishedOutput::default())
    })
}

/// Stop an exec past its wall time, or whose caller is gone:
/// `SignalRequest{exec_id}` with SIGTERM,
/// then SIGKILL, each followed by up to [`EXEC_STOP_GRACE`] for the exit
/// frame. The entrypoint signals that exec's process group only — never
/// the sandbox-wide `exec_id = 0`, whose SIGTERM would end the sandbox.
/// Returns the exit frame if one arrived, else what happened instead: the
/// guest never confirmed either signal (an entrypoint without per-exec
/// signals, a stuck guest), or the channel closed mid-stop. Daemon-driven: no capability pass and no
/// `sandbox.signal_sent` row; the caller's `sandbox.exec_failed` carries
/// the outcome.
async fn stop_timed_out_exec(
    sender: &mpsc::Sender<SandboxControlFrame>,
    exec_id: i64,
    exit_rx: &mut oneshot::Receiver<proxenos_proto::sandbox_control::ExitFrame>,
) -> Result<proxenos_proto::sandbox_control::ExitFrame, &'static str> {
    for signal in [Signal::Term, Signal::Kill] {
        // An exit frame that already arrived wins over sending a stop that
        // could park on a full queue (or fail on a closed one) for a grace.
        match exit_rx.try_recv() {
            Ok(exit) => return Ok(exit),
            Err(oneshot::error::TryRecvError::Closed) => {
                return Err("the control channel closed during the stop");
            }
            Err(oneshot::error::TryRecvError::Empty) => {}
        }
        let frame = SandboxControlFrame {
            body: Some(ScfBody::SignalRequest(ScSignalRequest {
                exec_id,
                signal: super::signal_to_int(signal),
            })),
        };
        let step = async {
            sender.send(frame).await.ok()?;
            (&mut *exit_rx).await.ok()
        };
        match tokio::time::timeout(EXEC_STOP_GRACE, step).await {
            Ok(Some(exit)) => return Ok(exit),
            Ok(None) => return Err("the control channel closed during the stop"),
            Err(_) => continue,
        }
    }
    // An entrypoint older than per-exec signals ignores both, as does a
    // stuck guest: the exec may still be running.
    Err("no exit frame after SIGTERM and SIGKILL; the exec may still be running")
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

/// `SandboxControlFrame.body`'s tag for `SshClientFiles` (append-only;
/// pinned on the wire by the entrypoint's codec test). Named here because
/// the create-time size check must measure the frame the way the codec
/// will frame it.
const SSH_CLIENT_FILES_TAG: u32 = 17;

/// The per-sandbox SSH client files a VM backend planned at create
/// (gortyn/3.3 P3-30c), held until the handshake and sent as ONE
/// `SshClientFiles` frame at step 5 — after `CredentialEnv`, before the
/// channel is exposed to `exec_in`, so the first exec a caller can land
/// sees both files or neither. Keyed by
/// `SandboxId` in each VM backend's `pending_client_files` table and
/// cleared wherever `pending_credentials` is (create rollback, destroy,
/// the supervisor's walk-back).
#[derive(Debug, Clone)]
pub(crate) struct PendingClientFiles {
    files: proxenos_proto::sandbox_control::SshClientFiles,
}

// `plan` / `bounded` / `encoded_frame_len` are called by the two Unix VM
// backends at create; on Windows the HCS tier queues nothing here yet (PRD
// decision 8), so the planners are dead there while the struct and the
// handshake's send stay live.
#[cfg_attr(
    windows,
    allow(
        dead_code,
        reason = "no Windows planner until the HCS tier delivers the client files"
    )
)]
impl PendingClientFiles {
    /// Plan the files for a VM sandbox at create: `None` unless the
    /// sandbox is `DnsAllowList` (the `plan_plumbing` rule — nothing
    /// else has a path off-box); the derivation's gaps are logged
    /// (`log_derivation`); and the frame is bounded by
    /// [`Self::bounded`] before any VM exists.
    pub(crate) fn plan(
        sandbox_id: SandboxId,
        networking: &NetworkingMode,
        agent_socket: bool,
        sources: &[std::path::PathBuf],
        seat_pins: Option<&crate::SeatPinLookup>,
    ) -> Result<Option<Self>, SandboxError> {
        let Some(plumbing) =
            crate::ssh_plumbing::plan_plumbing(networking, agent_socket, sources, seat_pins)
        else {
            return Ok(None);
        };
        crate::ssh_plumbing::log_derivation(sandbox_id, networking, &plumbing);
        Self::bounded(plumbing).map(Some)
    }

    /// Bound the planned files by the control channel's frame cap: the
    /// frame is measured exactly as the codec will frame it
    /// ([`Self::encoded_frame_len`]) against `MAX_FRAME_BYTES`, and a
    /// derivation that would not fit refuses `ResourceUnavailable`
    /// (`unavailable`) naming both files and both sizes — at create,
    /// typed, never a failed send at handshake time (the codec refuses
    /// an over-cap frame there, silently for the guest). No chunking, no
    /// second frame. The refusal is reachable, not theoretical: at the
    /// matching budget's clearing size a one-port wildcard destination
    /// against an rsa-4096 store derives ~37 MiB (the measured table on
    /// `GUEST_RUN_DIR_TMPFS_BYTES`). The remedy is the recipe's: declare
    /// exact hosts, or trim the operator's store.
    pub(crate) fn bounded(plumbing: crate::ssh_plumbing::Plumbing) -> Result<Self, SandboxError> {
        let files = proxenos_proto::sandbox_control::SshClientFiles {
            ssh_config: plumbing.ssh_config.into_bytes(),
            known_hosts: plumbing.known_hosts.into_bytes(),
        };
        let encoded = Self::encoded_frame_len(&files);
        if encoded > proxenos_ipc::MAX_FRAME_BYTES {
            return Err(SandboxError::ResourceUnavailable(format!(
                "the sandbox's SSH client plumbing does not fit the control channel's frame cap \
                 ({encoded} bytes encoded, {} allowed): the derived known_hosts is {} bytes and \
                 the ssh_config stanza {} bytes — the recipe's declared destinations match too \
                 many lines of the operator's known_hosts; declare exact hosts, or trim the \
                 operator's store",
                proxenos_ipc::MAX_FRAME_BYTES,
                files.known_hosts.len(),
                files.ssh_config.len(),
            )));
        }
        Ok(Self { files })
    }

    /// The size of the `SandboxControlFrame` carrying `files`, as the
    /// length-delimited codec will see it — the outer `oneof` key + the
    /// length delimiter + the message. Computed, not built: the files
    /// can be megabytes. Pinned against a real frame's `encoded_len` by
    /// `client_files_frame_len_matches_the_encoder`.
    fn encoded_frame_len(files: &proxenos_proto::sandbox_control::SshClientFiles) -> usize {
        use prost::Message as _;
        let inner = files.encoded_len();
        prost::encoding::key_len(SSH_CLIENT_FILES_TAG) + prost::length_delimiter_len(inner) + inner
    }

    /// The one frame the handshake sends.
    fn into_frame(self) -> SandboxControlFrame {
        SandboxControlFrame {
            body: Some(ScfBody::SshClientFiles(self.files)),
        }
    }

    #[cfg(test)]
    pub(crate) fn ssh_config(&self) -> &[u8] {
        &self.files.ssh_config
    }

    #[cfg(test)]
    pub(crate) fn known_hosts(&self) -> &[u8] {
        &self.files.known_hosts
    }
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

/// Wall-clock budget for the FIRST frame on an accepted control-channel
/// connection.
///
/// The per-sandbox control listener is guest-reachable: the guest dials the
/// per-VM vsock / HvSocket port. Every tier serves one connection at a time,
/// so this is also how long a peer that connects and says nothing can hold
/// the listener. One budget for the whole read, not per byte. Generous: the entrypoint sends its
/// hello as its first act after connecting, so only a peer that is broken or
/// hostile can reach this.
const CONTROL_HELLO_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// The largest first frame a control listener reads. A hello is a 16-byte id
/// and a 32-byte nonce, under 100 bytes encoded; the frames after the handshake
/// keep the 16 MiB limit of the wire.
const CONTROL_HELLO_MAX_BYTES: usize = 4 * 1024;

/// One VM tier's control listener, for [`serve_control_connections`].
pub(crate) trait ControlListener: Send + 'static {
    /// How the binding-mismatch wire string names this listener
    /// ([`read_bound_control_hello`]'s `listener_label`). Not on Windows, where the
    /// handshake that waits for shares names its listener itself.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    const LABEL: &'static str;

    /// The next connection, adopted and not read from. `None` ends the loop: a
    /// fault that no retry repairs, which the implementation has logged. An
    /// `Err` item is a connection that could not be adopted.
    fn accept(&mut self) -> impl Future<Output = Option<Result<Connection, SandboxError>>> + Send;
}

/// [`serve_control_connections`] with the handshake of a guest that has mounted its
/// folders before it says hello: Firecracker and macOS.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn serve_control_listener<L: ControlListener>(
    listener: L,
    backend: Arc<impl crate::supervisor::SandboxSupervisor + 'static>,
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    sandbox_id: SandboxId,
) {
    let backend = &backend;
    serve_control_connections(
        listener,
        pending_nonces,
        sandbox_id,
        |mut conn| async move {
            let hello = read_bound_control_hello(&mut conn, sandbox_id, L::LABEL).await?;
            backend.accept_control_handshake(conn, hello).await
        },
    )
    .await;
}

/// The control-port loop of the three VM tiers. Until the sandbox's nonce is
/// spent it serves one connection at a time, each within
/// `CONTROL_HELLO_DEADLINE` for its hello; after that no hello can succeed, so
/// it drops every later connection at once and unread. The listener stays open
/// for the sandbox's life: a macOS guest that resets reboots in place and dials
/// again, and a refused dial tells it so, where one left waiting would not.
///
/// The handshake runs inside this task, so aborting the loop also closes the
/// connection it serves. From the ready frame on, the channel's own task holds
/// that connection: it sends what is queued and ends once its senders are gone.
///
/// `handshake` serves one connection: it reads the hello under
/// [`read_bound_control_hello`]'s limits and takes the connection over or drops it.
pub(crate) async fn serve_control_connections<L, F>(
    mut listener: L,
    pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    sandbox_id: SandboxId,
    handshake: impl Fn(Connection) -> F,
) where
    L: ControlListener,
    F: Future<Output = Result<(), SandboxError>>,
{
    let mut warned = false;
    while let Some(accepted) = listener.accept().await {
        // Taking the lock costs the task some of its tokio budget, so a guest
        // that dials without end cannot keep this loop from yielding.
        let spent = !pending_nonces.read().await.contains_key(&sandbox_id);
        if spent {
            drop(accepted);
            // The guest decides how often this happens: one WARN per sandbox.
            if warned {
                tracing::debug!(sandbox_id = %sandbox_id, "control connection dropped unread");
            } else {
                warned = true;
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    "the guest dialed its control port with no nonce pending; the \
                     connection was dropped unread, and later ones log at debug"
                );
            }
            continue;
        }
        let served = async { handshake(accepted?).await };
        if let Err(error) = served.await {
            tracing::warn!(sandbox_id = %sandbox_id, %error, "guest handshake failed");
        }
    }
}

/// Read the first frame off an accepted control-channel connection,
/// require a `SandboxControlHello` bound to THIS listener's
/// `sandbox_id`, and decode it. The caller (what [`serve_control_connections`] runs) hands
/// the connection plus the decoded hello to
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
///
/// The first read carries `CONTROL_HELLO_DEADLINE` and
/// `CONTROL_HELLO_MAX_BYTES`; passing either drops the connection without a wire
/// response, the same as a peer that closes before speaking. Every other
/// rejection below still sends its exact per-copy wire string first.
pub(crate) async fn read_bound_control_hello(
    conn: &mut Connection,
    sandbox_id: SandboxId,
    listener_label: &'static str,
) -> Result<SandboxControlHello, SandboxError> {
    let first = tokio::time::timeout(
        CONTROL_HELLO_DEADLINE,
        conn.recv_at_most::<ipc::ClientFrame>(CONTROL_HELLO_MAX_BYTES),
    )
    .await;
    let frame: ipc::ClientFrame = match first {
        Ok(Ok(Some(f))) => f,
        Ok(Ok(None)) => {
            return Err(SandboxError::Backend(
                "peer closed before first frame".into(),
            ));
        }
        Ok(Err(e)) => return Err(SandboxError::Backend(format!("read first frame: {e}"))),
        // Nothing was said, so there is nothing to answer and no
        // `request_id` to answer it on: drop, exactly as the peer-closed arm
        // above does. No wire string changes.
        Err(_) => {
            return Err(SandboxError::Backend(
                "peer sent no first frame within the control-hello deadline".into(),
            ));
        }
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

/// Mark every supplied still-active row `Orphaned` with reason
/// `"daemon_restart"` and audit each `sandbox.orphan_reconciled` —
/// the shared reconcile body for the VM backends. A row whose write fails
/// stays ACTIVE for the next start: it gets a WARN, no audit event, and is
/// not counted. For AVF / HCS the
/// rows are orphans by definition (the hypervisor references die with
/// the daemon and no "list running VMs" recovery surface exists); the
/// Firecracker backend (byzantion/8.1) runs its identity-checked
/// `killpg` pass FIRST — a `firecracker` child can outlive proxd —
/// then hands the rows here. The reason is the same for every row, so it
/// does not say that a VM survived. The caller lists its own kind's rows.
/// cfg'd to the targets with a caller so ports without one carry no dead fn.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) async fn orphan_active_rows(
    store: &SandboxStore,
    audit: &Arc<dyn AuditLog>,
    active: Vec<SandboxRecord>,
) -> ReconcileReport {
    let mut report = ReconcileReport {
        probed: active.len(),
        orphaned_terminated: 0,
    };
    for record in active {
        let sandbox_id = record.sandbox.id;
        let owner = record.sandbox.owner_user;
        let when = time::OffsetDateTime::now_utc();
        if let Err(error) = store
            .mark_sandbox_terminated(sandbox_id, when, TerminationReason::Orphaned)
            .await
        {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                %error,
                "startup reconcile: the sandbox's row could not be closed; it stays active \
                 until a later start closes it"
            );
            continue;
        }
        let payload = proxenos_proto::audit::SandboxOrphanReconciledPayload {
            sandbox_id: sandbox_id.to_string(),
            reason: "daemon_restart".to_string(),
        };
        let event = proxenos_audit::build_event(payload, Some(owner), None, None, Some(sandbox_id));
        audit.append_or_log(event).await;
        report.orphaned_terminated += 1;
    }
    report
}

// Transport-neutral shared-host tests (byzantion/7.1 commit 6): a stub
// attributor + a `UnixStream::pair()` fixture (the attach_channel.rs
// vehicle — `from_uds_server` stands in for all three transports), so
// they run unprivileged on macOS AND Linux under the everyday gate.
// The per-backend twins stay pinned by their own suites: the Windows
// TCP-loopback trio, the macOS socketpair-vsock trio, and the Linux
// real-UDS listener test.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use proxenos_audit::SqliteAuditLog;
    use proxenos_capabilities::{
        CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant, CheckContext,
    };
    use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
    use proxenos_credentials::{BackendError, BrokerImpl, CredentialKind, Secret};
    use proxenos_store::Store;
    use proxenos_types::{SessionId, UserId};
    use tempfile::TempDir;
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    use uuid::Uuid;

    /// A fixed-answer [`PeerAttribution`]: what a backend's hook
    /// resolves is irrelevant to the shared host's contract, so the
    /// stub just returns a canned attribution.
    struct StubAttribution {
        attributed: Option<SandboxId>,
    }

    #[async_trait]
    impl PeerAttribution for StubAttribution {
        fn peer_kind(&self) -> &'static str {
            "stub"
        }

        async fn attribute(&self, _peer: &PeerInfo) -> Option<SandboxId> {
            self.attributed
        }
    }

    struct TestHost {
        pool: sqlx::SqlitePool,
        capabilities: Arc<dyn CapabilityEngine>,
        host: ControlHost,
    }

    async fn test_host(tmp: &TempDir) -> TestHost {
        test_host_over(tmp, Box::new(MemoryBackend::new())).await
    }

    async fn test_host_over(tmp: &TempDir, secrets: Box<dyn StorageBackend>) -> TestHost {
        let store = Store::open(tmp.path()).await.unwrap();
        let pool = store.pool().clone();
        let audit: Arc<dyn AuditLog> = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> =
            Arc::new(CapabilityEngineImpl::new(pool.clone(), audit.clone()));
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            pool.clone(),
            secrets,
            capabilities.clone(),
            audit.clone(),
        ));
        TestHost {
            pool,
            capabilities,
            host: ControlHost::new("test", audit, broker),
        }
    }

    /// Daemon-side + guest-side [`Connection`] halves of a Unix
    /// socketpair (the attach_channel.rs fixture).
    fn conn_pair() -> (Connection, Connection) {
        let (a, b) = tokio::net::UnixStream::pair().unwrap();
        (
            Connection::from_uds_server(a).unwrap(),
            Connection::from_uds_server(b).unwrap(),
        )
    }

    /// users + auth_methods + sessions fixture rows (the shape the
    /// Windows in-file tests seed).
    async fn seed_user_session(pool: &sqlx::SqlitePool) -> (UserId, SessionId) {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
            .format(&Rfc3339)
            .unwrap();
        let user_id = Uuid::new_v4();
        let auth_id = Uuid::new_v4();
        let session_id = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, ?, ?, 'active', ?, ?)",
        )
        .bind(user_id.to_string())
        .bind(format!("user-{}", &user_id.to_string()[..8]))
        .bind("Control Host Fixture")
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
             VALUES (?, ?, 'local_os', ?, ?)",
        )
        .bind(auth_id.to_string())
        .bind(user_id.to_string())
        .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
                client_host, opened_at, expires_at) \
             VALUES (?, ?, ?, 'control-host-fixture', '0.0.0', 'localhost', ?, ?)",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .bind(auth_id.to_string())
        .bind(&now)
        .bind(&later)
        .execute(pool)
        .await
        .unwrap();

        (UserId(user_id), SessionId(session_id))
    }

    /// A minimal `sandboxes` row so audit rows carrying
    /// `actor_sandbox` satisfy the FK (the Windows in-file tests'
    /// seeding shape).
    async fn seed_sandbox_row(
        pool: &sqlx::SqlitePool,
        sandbox: SandboxId,
        owner: UserId,
        session: SessionId,
        authorizing_capability: &str,
    ) {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        sqlx::query(
            "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
                authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
                created_at, label) \
             VALUES (?, 'native_linux', 'control-host-fixture', ?, ?, ?, ?, ?, 1000, ?, \
                'control-host-fixture')",
        )
        .bind(sandbox.0.to_string())
        .bind(owner.0.to_string())
        .bind(session.0.to_string())
        .bind(authorizing_capability)
        .bind(Vec::<u8>::new())
        .bind(Vec::<u8>::new())
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A row that the startup pass cannot close is not reported as closed: no
    /// audit event, not counted, still ACTIVE. The next pass closes it.
    #[tokio::test]
    async fn a_row_that_cannot_be_closed_is_neither_audited_nor_counted() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user, session) = seed_user_session(&th.pool).await;
        let grant = CapabilityGrant::sandbox_lifecycle_all();
        let cap = th
            .capabilities
            .issue(
                grant,
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                "test.orphan".into(),
            )
            .await
            .unwrap();
        let id = SandboxId(Uuid::new_v4());
        seed_sandbox_row(&th.pool, id, user, session, &cap.id.0.to_string()).await;
        let store = SandboxStore::new(th.pool.clone());
        let audited = async || {
            th.host
                .audit
                .query(proxenos_audit::AuditQuery {
                    event_kind: Some("sandbox.orphan_reconciled".into()),
                    ..Default::default()
                })
                .await
                .unwrap()
                .len()
        };

        crate::test_support::refuse_sandbox_row_updates(&th.pool).await;
        let row = store.get_sandbox(id).await.unwrap().unwrap();
        let report = orphan_active_rows(&store, &th.host.audit, vec![row]).await;
        assert_eq!((report.probed, report.orphaned_terminated), (1, 0));
        assert_eq!(audited().await, 0, "nothing was closed");
        let row = store.get_sandbox(id).await.unwrap().unwrap();
        assert!(row.sandbox.terminated_at.is_none(), "the row stays active");

        sqlx::query("DROP TRIGGER t7_refuse_terminate")
            .execute(&th.pool)
            .await
            .unwrap();
        let report = orphan_active_rows(&store, &th.host.audit, vec![row]).await;
        assert_eq!((report.probed, report.orphaned_terminated), (1, 1));
        assert_eq!(audited().await, 1);
        let row = store.get_sandbox(id).await.unwrap().unwrap();
        assert_eq!(
            row.sandbox.termination_reason,
            Some(TerminationReason::Orphaned)
        );
    }

    /// A peer that connects to its per-sandbox control listener and then
    /// says nothing is dropped once `CONTROL_HELLO_DEADLINE` elapses.
    ///
    /// `start_paused` drives the 30 s budget in zero wall-clock time: with
    /// the read pending and nothing else runnable, tokio advances the clock
    /// to the timer. Pre-fix `conn.recv()` awaits the silent peer forever and
    /// this test hangs rather than failing — which is the shape of the defect.
    #[tokio::test(start_paused = true)]
    async fn silent_peer_is_dropped_at_the_control_hello_deadline() {
        let (mut daemon, _guest) = conn_pair();
        // `_guest` is held open and silent: a peer that closed would take the
        // "peer closed before first frame" arm instead, which is a different
        // rejection and was never the defect.
        let err = read_bound_control_hello(&mut daemon, SandboxId(Uuid::new_v4()), "this listener")
            .await
            .expect_err("a silent peer must not be waited on forever");
        assert!(
            err.to_string().contains("control-hello deadline"),
            "expected the deadline rejection, got: {err}"
        );
    }

    /// The control for the case above, under the SAME paused clock: a peer
    /// that sends its hello promptly is read normally. Without this a
    /// `read_bound_control_hello` that simply always failed would satisfy the
    /// deadline test, so this is what makes the deadline discriminate on
    /// silence rather than on being called.
    #[tokio::test(start_paused = true)]
    async fn prompt_peer_is_read_under_the_same_deadline() {
        let (mut daemon, mut guest) = conn_pair();
        let sandbox_id = SandboxId(Uuid::new_v4());
        guest
            .send(&ipc::ClientFrame {
                request_id: 77,
                body: Some(ipc::client_frame::Body::SandboxControlHello(
                    ipc::SandboxControlHello {
                        sandbox_id_bytes: sandbox_id.0.as_bytes().to_vec(),
                        nonce: vec![3u8; 32],
                    },
                )),
            })
            .await
            .unwrap();

        let hello = read_bound_control_hello(&mut daemon, sandbox_id, "this listener")
            .await
            .expect("a prompt hello must still be read");
        assert_eq!(hello.sandbox_id, sandbox_id);
        assert_eq!(hello.request_id, 77);
        assert_eq!(hello.nonce, [3u8; 32]);
    }

    /// A first frame over `CONTROL_HELLO_MAX_BYTES` is refused on its length
    /// prefix: no body is waited for.
    #[tokio::test(start_paused = true)]
    async fn a_first_frame_over_the_hello_limit_is_refused_unread() {
        use tokio::io::AsyncWriteExt as _;
        let (daemon, mut guest) = tokio::net::UnixStream::pair().unwrap();
        let mut daemon = Connection::from_uds_server(daemon).unwrap();
        let prefix = u32::try_from(CONTROL_HELLO_MAX_BYTES + 1).unwrap();
        guest.write_all(&prefix.to_be_bytes()).await.unwrap();
        let err = read_bound_control_hello(&mut daemon, SandboxId(Uuid::new_v4()), "this listener")
            .await
            .expect_err("over the limit");
        assert!(err.to_string().contains("frame too large"), "{err}");
    }

    /// [`TestHost`] as a VM tier's backend.
    struct TestBackend {
        host: ControlHost,
        sandbox_id: SandboxId,
    }

    impl std::fmt::Debug for TestBackend {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("TestBackend")
        }
    }

    #[async_trait]
    impl crate::supervisor::SandboxSupervisor for TestBackend {
        async fn accept_control_handshake(
            &self,
            conn: Connection,
            hello: SandboxControlHello,
        ) -> Result<(), SandboxError> {
            let attribution = StubAttribution {
                attributed: Some(self.sandbox_id),
            };
            self.host
                .accept_control_handshake(&attribution, conn, hello)
                .await
        }
    }

    /// A listener whose dials the test makes.
    struct Dials(mpsc::UnboundedReceiver<Connection>);

    impl ControlListener for Dials {
        const LABEL: &'static str = "this listener";
        async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
            self.0.recv().await.map(Ok)
        }
    }

    /// The loop over [`Dials`], for a sandbox with a pending nonce.
    struct ControlLoop {
        _tmp: TempDir,
        backend: Arc<TestBackend>,
        sandbox_id: SandboxId,
        dials: mpsc::UnboundedSender<Connection>,
        events: Arc<crate::test_support::SandboxEvents>,
        task: tokio::task::JoinHandle<()>,
    }

    impl ControlLoop {
        const NONCE: [u8; 32] = [7; 32];

        async fn start() -> Self {
            let tmp = TempDir::new().unwrap();
            let host = test_host(&tmp).await.host;
            Self::start_over(tmp, host, SandboxId(Uuid::new_v4())).await
        }

        async fn start_over(tmp: TempDir, host: ControlHost, sandbox_id: SandboxId) -> Self {
            use tracing::instrument::WithSubscriber as _;
            let nonces = host.pending_nonces.clone();
            nonces.write().await.insert(sandbox_id, Self::NONCE);
            let backend = Arc::new(TestBackend { host, sandbox_id });
            let (dials, dialed) = mpsc::unbounded_channel();
            let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
                module_path!(),
            ));
            let task = tokio::spawn(
                serve_control_listener(Dials(dialed), backend.clone(), nonces, sandbox_id)
                    .with_subscriber(events.clone()),
            );
            Self {
                _tmp: tmp,
                backend,
                sandbox_id,
                dials,
                events,
                task,
            }
        }

        fn dial(&self) -> Connection {
            let (daemon, guest) = conn_pair();
            self.dials.send(daemon).unwrap();
            guest
        }

        /// The hello is in the socket before the loop gets the dial.
        async fn dial_with_hello(&self) -> Connection {
            let (daemon, mut guest) = conn_pair();
            let hello = ipc::SandboxControlHello {
                sandbox_id_bytes: self.sandbox_id.0.as_bytes().to_vec(),
                nonce: Self::NONCE.to_vec(),
            };
            guest
                .send(&ipc::ClientFrame {
                    request_id: 1,
                    body: Some(ipc::client_frame::Body::SandboxControlHello(hello)),
                })
                .await
                .unwrap();
            self.dials.send(daemon).unwrap();
            guest
        }

        fn lines(&self, level: tracing::Level) -> Vec<String> {
            let id = self.sandbox_id.to_string();
            let fields = self.events.fields_for(level, &id);
            fields.iter().map(|f| f["message"].clone()).collect()
        }
    }

    /// The guest's end of a dropped connection: EOF, or a reset when its hello
    /// was never read; no frame.
    async fn assert_dropped(mut guest: Connection) {
        let end = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            guest.recv::<ServerFrame>(),
        );
        let end = end.await.expect("the connection is dropped at once");
        assert!(!matches!(end, Ok(Some(_))), "no answer: {end:?}");
    }

    /// The VM tiers' control loop serves one connection at a time, and once the
    /// nonce is spent it drops every later one unread, with one WARN.
    #[tokio::test]
    async fn the_control_loop_serves_one_connection_and_drops_the_later_ones() {
        let control = ControlLoop::start().await;
        // From here on, waiting costs no wall-clock time.
        tokio::time::pause();
        let started = tokio::time::Instant::now();
        let mut silent = control.dial();
        let mut guest = control.dial_with_hello().await;
        let ready = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(
            ready.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        assert!(
            started.elapsed() >= CONTROL_HELLO_DEADLINE,
            "the second dial waited for the first"
        );
        assert!(silent.recv::<ServerFrame>().await.unwrap().is_none());
        tokio::time::resume();
        let host = &control.backend.host;
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !host.has_live_control_channel(control.sandbox_id).await {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the handshake stores its channel");
        assert_eq!(control.lines(tracing::Level::WARN).len(), 1, "the silent");

        assert_dropped(control.dial()).await;
        assert_dropped(control.dial_with_hello().await).await;
        let warned = control.lines(tracing::Level::WARN);
        assert_eq!(warned.len(), 2, "one WARN for the later dials: {warned:?}");
        assert!(warned[1].contains("no nonce pending"), "{warned:?}");
        assert_eq!(control.lines(tracing::Level::DEBUG).len(), 1);
        assert!(!control.task.is_finished(), "the listener stays open");
        control.task.abort();
    }

    /// Aborting the control loop closes the connection it serves: the
    /// descriptor goes with the task.
    #[tokio::test]
    async fn aborting_the_control_loop_closes_the_connection_it_serves() {
        let control = ControlLoop::start().await;
        let guest = control.dial();
        // One thread: the loop runs, and parks in the read of this dial's hello.
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
        control.task.abort();
        assert_dropped(guest).await;
    }

    /// A guest that dials without end does not keep the control loop from
    /// yielding, so an abort reaches it.
    #[tokio::test]
    async fn an_endless_dialer_does_not_hold_the_control_loop() {
        /// The dials end after far more than the loop takes at once, so that a
        /// loop that does not yield is seen to have ended.
        struct Endless(u32);
        impl ControlListener for Endless {
            const LABEL: &'static str = "this listener";
            async fn accept(&mut self) -> Option<Result<Connection, SandboxError>> {
                self.0 = self.0.checked_sub(1)?;
                Some(Err(SandboxError::Backend("never read".into())))
            }
        }
        let tmp = TempDir::new().unwrap();
        let sandbox_id = SandboxId(Uuid::new_v4());
        let host = test_host(&tmp).await.host;
        let nonces = host.pending_nonces.clone();
        let backend = Arc::new(TestBackend { host, sandbox_id });
        let dials = Endless(100_000);
        let task = tokio::spawn(serve_control_listener(dials, backend, nonces, sandbox_id));
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
        assert!(!task.is_finished());
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// Happy path through the shared host with a stub attributor:
    /// Ready echoes the request_id, the channel installs, the nonce
    /// is consumed.
    #[tokio::test]
    async fn accept_installs_channel_and_consumes_nonce() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [7u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);

        let (daemon, mut guest) = conn_pair();
        th.host
            .accept_control_handshake(
                &StubAttribution {
                    attributed: Some(sandbox_id),
                },
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 42,
                },
            )
            .await
            .expect("handshake should succeed");

        let frame = guest
            .recv::<ServerFrame>()
            .await
            .unwrap()
            .expect("guest should receive a ready frame");
        assert_eq!(frame.request_id, 42);
        assert!(matches!(
            frame.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        assert!(th.host.has_live_control_channel(sandbox_id).await);
        assert!(
            !th.host
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id)
        );
    }

    /// A handshake of a guest that mounts after the answer, and all it has queued.
    struct MountingGuest {
        th: Arc<TestHost>,
        sandbox_id: SandboxId,
        pass: CapabilityCheckPass,
        guest: Connection,
        served: tokio::task::JoinHandle<Result<(), SandboxError>>,
        _tmp: TempDir,
    }

    /// With `mounted` its `EntrypointHello` lies there before proxd looks for it.
    async fn mounting_guest(mounted: bool) -> MountingGuest {
        let tmp = TempDir::new().unwrap();
        let th = Arc::new(test_host(&tmp).await);
        let (user_id, session_id) = seed_user_session(&th.pool).await;
        let pass = exec_pass(&th, user_id, session_id).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [7u8; 32];
        let host = &th.host;
        host.pending_nonces.write().await.insert(sandbox_id, nonce);
        host.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                owning_task: None,
                entries: vec![],
            },
        );
        let files = PendingClientFiles::bounded(plumbing("Host *\n", "")).unwrap();
        let queued = &host.pending_client_files;
        queued.write().await.insert(sandbox_id, files);

        let (daemon, mut guest) = conn_pair();
        if mounted {
            guest.send(&entrypoint_hello()).await.unwrap();
        }
        let serving = Arc::clone(&th);
        let served = tokio::spawn(async move {
            let attribution = StubAttribution {
                attributed: Some(sandbox_id),
            };
            let hello = SandboxControlHello {
                sandbox_id,
                nonce,
                request_id: 42,
            };
            let host = &serving.host;
            host.accept_control_handshake_of(&attribution, daemon, hello, true)
                .await
        });
        let answer = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(
            answer.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        MountingGuest {
            th,
            sandbox_id,
            pass,
            guest,
            served,
            _tmp: tmp,
        }
    }

    fn entrypoint_hello() -> SandboxControlFrame {
        SandboxControlFrame {
            body: Some(ScfBody::EntrypointHello(Default::default())),
        }
    }

    impl MountingGuest {
        /// Whether the credentials and the client files still wait for the guest.
        async fn queued(&self) -> (bool, bool) {
            let host = &self.th.host;
            let credentials = host.pending_credentials.read().await;
            let files = host.pending_client_files.read().await;
            let id = &self.sandbox_id;
            (credentials.contains_key(id), files.contains_key(id))
        }

        async fn served(&mut self) -> Result<(), SandboxError> {
            let served = &mut self.served;
            tokio::time::timeout(std::time::Duration::from_secs(10), served)
                .await
                .expect("the handshake still waits")
                .unwrap()
        }
    }

    /// Owed release-readiness/t6/03: a guest that mounts after the answer takes no
    /// command before its `EntrypointHello`, so no command's time limit runs during the
    /// mounts. What was queued for it is delivered then, ahead of any command.
    #[tokio::test]
    async fn a_guest_that_mounts_after_the_answer_takes_commands_only_then() {
        let mut rig = mounting_guest(false).await;
        let early = std::time::Duration::from_millis(200);
        let early = tokio::time::timeout(early, &mut rig.served).await;
        assert!(early.is_err(), "ready before its mounts: {early:?}");
        assert!(!rig.th.host.has_live_control_channel(rig.sandbox_id).await);
        assert_eq!(rig.queued().await, (true, true));
        let command = sleep_exec(std::time::Duration::from_secs(1));
        let host = &rig.th.host;
        let refused = host
            .exec_in(rig.pass.clone(), rig.sandbox_id, command, ExecStop::new())
            .await;
        assert!(
            matches!(refused, Err(SandboxError::NotFound)),
            "{refused:?}"
        );

        rig.guest.send(&entrypoint_hello()).await.unwrap();
        rig.served().await.expect("it has mounted");
        assert!(rig.th.host.has_live_control_channel(rig.sandbox_id).await);
        assert_eq!(rig.queued().await, (false, false));
        let first = recv_control_frame(&mut rig.guest).await;
        assert!(matches!(first.body, Some(ScfBody::SshClientFiles(_))));
    }

    /// The other order: the guest has mounted before proxd looks.
    #[tokio::test]
    async fn a_guest_that_has_mounted_at_once_is_not_missed() {
        let mut rig = mounting_guest(true).await;
        rig.served().await.expect("it has mounted");
        assert!(rig.th.host.has_live_control_channel(rig.sandbox_id).await);
    }

    /// A connection that ends during the mounts ends the wait: the handshake fails, no
    /// command ever reaches the sandbox, and no credential handle was used.
    #[tokio::test]
    async fn a_guest_that_ends_during_its_mounts_is_never_ready() {
        let mut rig = mounting_guest(false).await;
        let (_, closed) = conn_pair();
        drop(std::mem::replace(&mut rig.guest, closed));
        let error = rig.served().await.expect_err("it has not mounted");
        assert!(
            error
                .to_string()
                .contains("before its folders were mounted")
        );
        assert!(!rig.th.host.has_live_control_channel(rig.sandbox_id).await);
        assert_eq!(rig.queued().await, (true, true));
    }

    // ============================================================
    // gortyn/6.2 (P6-10, Q07): the refusal notice's latest-value slot,
    // beside the 64-frame exec/PTY FIFO.
    // ============================================================

    fn signal_frame(exec_id: i64) -> SandboxControlFrame {
        SandboxControlFrame {
            body: Some(ScfBody::SignalRequest(ScSignalRequest {
                exec_id,
                signal: 0,
            })),
        }
    }

    /// Read guest-side frames until `done` says so: the signals' exec ids
    /// in arrival order, and every notice line in arrival order.
    async fn read_until(
        guest: &mut Connection,
        done: impl Fn(&[i64], &[String]) -> bool,
    ) -> (Vec<i64>, Vec<String>) {
        let (mut signals, mut notices) = (Vec::new(), Vec::new());
        while !done(&signals, &notices) {
            let frame = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                guest.recv::<SandboxControlFrame>(),
            )
            .await
            .expect("the owner task keeps sending")
            .unwrap()
            .expect("the channel stays open");
            match frame.body {
                Some(ScfBody::SignalRequest(s)) => signals.push(s.exec_id),
                Some(ScfBody::AgentRefusalNotice(n)) => {
                    notices.push(String::from_utf8(n.line).unwrap());
                }
                // The blocker below: counted by neither list.
                Some(ScfBody::ExecRequest(e)) if e.exec_id == BLOCKER_EXEC_ID => {}
                other => panic!("unexpected frame {other:?}"),
            }
        }
        (signals, notices)
    }

    /// The exec id of [`blocker_frame`].
    const BLOCKER_EXEC_ID: i64 = -7;

    /// A frame larger than any socket buffer (4 MiB of argv, under the 16 MiB
    /// frame cap): with the guest not reading, the owner task parks inside
    /// the write half's send on it, so the FIFO behind it cannot drain.
    fn blocker_frame() -> SandboxControlFrame {
        SandboxControlFrame {
            body: Some(ScfBody::ExecRequest(ScExecRequest {
                exec_id: BLOCKER_EXEC_ID,
                argv: vec!["x".repeat(4 << 20)],
                env: vec![],
                working_dir: String::new(),
                wall_time_ms: 0,
                tty: false,
                init_rows: 0,
                init_cols: 0,
            })),
        }
    }

    // ---- the harness-image flush (release-readiness harness image, R1) ----

    /// The guest half of a flush, over a real owner task: read frames until
    /// the FlushRequest, answering with `reply(flush_id)` (or nothing).
    async fn answer_flush(
        guest: &mut Connection,
        reply: impl FnOnce(u64) -> Option<proxenos_proto::sandbox_control::FlushReply>,
    ) -> u64 {
        loop {
            let frame = guest.recv::<SandboxControlFrame>().await.unwrap().unwrap();
            if let Some(ScfBody::FlushRequest(req)) = frame.body {
                if let Some(r) = reply(req.flush_id) {
                    guest
                        .send(&SandboxControlFrame {
                            body: Some(ScfBody::FlushReply(r)),
                        })
                        .await
                        .unwrap();
                }
                return req.flush_id;
            }
        }
    }

    fn flush_ok(flush_id: u64) -> Option<proxenos_proto::sandbox_control::FlushReply> {
        Some(proxenos_proto::sandbox_control::FlushReply {
            flush_id,
            ok: true,
            error: String::new(),
        })
    }

    /// The reply with the request's id completes the flush.
    #[tokio::test]
    async fn a_flush_completes_on_its_own_reply() {
        let (daemon, mut guest) = conn_pair();
        let channel = LiveControlChannel::spawn(SandboxId(Uuid::new_v4()), daemon, None, None);
        let guest_side = tokio::spawn(async move { answer_flush(&mut guest, flush_ok).await });
        assert_eq!(
            channel.flush(7, std::time::Duration::from_secs(5)).await,
            Ok(())
        );
        assert_eq!(guest_side.await.unwrap(), 7);
        assert!(
            channel.pending_flushes.lock().await.is_empty(),
            "deregistered"
        );
    }

    /// A late reply to a flush that already timed out never satisfies a
    /// later flush: only the pending id's reply completes it.
    #[tokio::test]
    async fn a_stale_flush_reply_never_satisfies_a_later_flush() {
        use crate::backend::control_channel::FlushFailure;
        let (daemon, mut guest) = conn_pair();
        let channel = LiveControlChannel::spawn(SandboxId(Uuid::new_v4()), daemon, None, None);
        // Flush 1: the guest stays silent until it has timed out.
        let first = channel.flush(1, std::time::Duration::from_millis(50));
        let (outcome, id) = tokio::join!(first, answer_flush(&mut guest, |_| None));
        assert_eq!(outcome, Err(FlushFailure::TimedOut));
        assert_eq!(id, 1);
        // Flush 2: the guest first sends flush 1's late reply, then 2's.
        let second = channel.flush(2, std::time::Duration::from_secs(5));
        let guest_side = async {
            answer_flush(&mut guest, |id| {
                assert_eq!(id, 2);
                Some(proxenos_proto::sandbox_control::FlushReply {
                    flush_id: 1,
                    ok: true,
                    error: String::new(),
                })
            })
            .await;
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            guest
                .send(&SandboxControlFrame {
                    body: Some(ScfBody::FlushReply(
                        proxenos_proto::sandbox_control::FlushReply {
                            flush_id: 2,
                            ok: false,
                            error: "EIO".into(),
                        },
                    )),
                })
                .await
                .unwrap();
        };
        let (outcome, ()) = tokio::join!(second, guest_side);
        assert_eq!(
            outcome,
            Err(FlushFailure::Guest("EIO".into())),
            "flush 2 took ITS reply, not flush 1's late ok"
        );
    }

    /// The other ordering: the guest's exit (the channel closing) arrives
    /// before any reply — the flush ends Disconnected at once, not at the
    /// deadline, and the stop proceeds.
    #[tokio::test]
    async fn a_channel_closing_before_the_reply_ends_the_flush() {
        use crate::backend::control_channel::FlushFailure;
        let (daemon, mut guest) = conn_pair();
        let channel = LiveControlChannel::spawn(SandboxId(Uuid::new_v4()), daemon, None, None);
        let guest_side = async move {
            answer_flush(&mut guest, |_| None).await;
            drop(guest);
        };
        let started = std::time::Instant::now();
        let (outcome, ()) = tokio::join!(
            channel.flush(3, std::time::Duration::from_secs(30)),
            guest_side
        );
        assert_eq!(outcome, Err(FlushFailure::Disconnected));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// The deadline covers the enqueue: a full outgoing queue times the
    /// flush out instead of parking the stop behind it.
    #[tokio::test]
    async fn a_full_outgoing_queue_times_the_flush_out() {
        use crate::backend::control_channel::FlushFailure;
        let (channel, _rx) = saturated_channel().await;
        let started = std::time::Instant::now();
        assert_eq!(
            channel
                .flush(4, std::time::Duration::from_millis(100))
                .await,
            Err(FlushFailure::TimedOut)
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(
            channel.pending_flushes.lock().await.is_empty(),
            "deregistered"
        );
    }

    /// The guest's error text reaches a log line bounded and escaped.
    #[test]
    fn a_guest_flush_error_is_bounded_and_escaped() {
        use crate::backend::control_channel::FlushFailure;
        let long = format!("evil\n{}", "é".repeat(400));
        let shown = FlushFailure::Guest(long).to_string();
        assert!(shown.len() < 300 * 2 + 40, "{}", shown.len());
        assert!(!shown.contains('\n'), "escaped: {shown}");
    }

    /// Notices take NO FIFO capacity and collapse to the newest value, proved
    /// against the design Q07 rejected (a notice pushed into the shared
    /// FIFO): the owner task is parked mid-send on a frame no socket buffer
    /// holds, the FIFO is filled to its WHOLE depth behind it, and 512
    /// notices are set — yielding between them — while it is full. A design
    /// that needs a FIFO slot per notice drops them there (`try_send` on a
    /// full queue: F10's residual) or wedges; the slot keeps the newest. Once
    /// the guest reads, it gets every FIFO frame in order and exactly ONE
    /// notice, the newest. Splice (the notice forwarded into the FIFO): the
    /// newest never arrives and the read times out.
    #[tokio::test]
    async fn refusal_notices_take_no_fifo_slot_and_collapse_to_the_newest() {
        use crate::backend::control_channel::OUTGOING_CAPACITY;
        let (daemon, mut guest) = conn_pair();
        let (notice, slot) = crate::agent::RefusalNotice::slot();
        let channel =
            LiveControlChannel::spawn(SandboxId(Uuid::new_v4()), daemon, Some(slot), None);
        channel.outgoing.send(blocker_frame()).await.unwrap();
        for _ in 0..16 {
            // Let the owner task take the blocker and park in the write half's send.
            tokio::task::yield_now().await;
        }
        for i in 0..OUTGOING_CAPACITY {
            channel
                .outgoing
                .try_send(signal_frame(i as i64))
                .expect("the FIFO's whole depth is free behind the parked blocker");
        }
        assert!(
            channel.outgoing.try_send(signal_frame(-1)).is_err(),
            "the FIFO is full and the owner task is parked"
        );
        let mut last = String::new();
        for n in 0..512 {
            last = format!("notice {n:05}\n");
            notice
                .publish(crate::agent::RefusalLine::shared(
                    "forbidden_type",
                    last.clone(),
                ))
                .await
                .unwrap();
            tokio::task::yield_now().await;
        }
        let (signals, notices) = read_until(&mut guest, |s, n| {
            s.len() == OUTGOING_CAPACITY && !n.is_empty()
        })
        .await;
        assert_eq!(signals, (0..OUTGOING_CAPACITY as i64).collect::<Vec<_>>());
        assert_eq!(
            notices,
            vec![last],
            "pending notices collapse to the newest"
        );
    }

    /// A flood interleaved with exec traffic while the owner task RUNS:
    /// every FIFO frame arrives in order, the notices that arrive are a
    /// strictly increasing subsequence of those set (latest-wins can skip,
    /// never reorder or repeat), and the guest ends on the newest.
    #[tokio::test]
    async fn a_notice_flood_interleaved_with_exec_traffic_ends_on_the_newest() {
        let (daemon, mut guest) = conn_pair();
        let (notice, slot) = crate::agent::RefusalNotice::slot();
        let channel =
            LiveControlChannel::spawn(SandboxId(Uuid::new_v4()), daemon, Some(slot), None);
        let (sent_signals, sent_notices) = (200i64, 2000usize);
        let reader = tokio::spawn(async move {
            read_until(&mut guest, |s, n| {
                s.len() == sent_signals as usize
                    && n.last().map(String::as_str) == Some("notice 01999\n")
            })
            .await
        });
        let mut next_signal = 0i64;
        for n in 0..sent_notices {
            notice
                .publish(crate::agent::RefusalLine::shared(
                    "forbidden_type",
                    format!("notice {n:05}\n"),
                ))
                .await
                .unwrap();
            if n % 10 == 0 && next_signal < sent_signals {
                channel
                    .outgoing
                    .send(signal_frame(next_signal))
                    .await
                    .unwrap();
                next_signal += 1;
            }
            if n % 7 == 0 {
                tokio::task::yield_now().await;
            }
        }
        let (signals, notices) = tokio::time::timeout(std::time::Duration::from_secs(10), reader)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(signals, (0..sent_signals).collect::<Vec<_>>());
        assert!(notices.windows(2).all(|w| w[0] < w[1]), "{notices:?}");
        assert_eq!(notices.last().unwrap(), "notice 01999\n");
    }

    /// A notice set BEFORE the guest dials in is held by the pending slot
    /// and delivered once the handshake hands it to the channel; the slot
    /// leaves the pending table then. A closed slot (the door gone) retires
    /// the arm: the channel keeps serving its FIFO.
    #[tokio::test]
    async fn a_notice_set_before_the_handshake_is_delivered_after_it() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [5u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        let (notice, slot) = crate::agent::RefusalNotice::slot();
        th.host
            .pending_notices
            .write()
            .await
            .insert(sandbox_id, slot);
        notice
            .publish(crate::agent::RefusalLine::shared(
                "forbidden_type",
                "early\n".into(),
            ))
            .await
            .unwrap();

        let (daemon, mut guest) = conn_pair();
        th.host
            .accept_control_handshake(
                &StubAttribution {
                    attributed: Some(sandbox_id),
                },
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 9,
                },
            )
            .await
            .expect("handshake should succeed");
        assert!(
            !th.host
                .pending_notices
                .read()
                .await
                .contains_key(&sandbox_id)
        );
        let ready = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(
            ready.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        let (_, notices) = read_until(&mut guest, |_, n| !n.is_empty()).await;
        assert_eq!(notices, vec!["early\n".to_string()]);

        // The door goes away: the arm retires, the FIFO still flows.
        drop(notice);
        let channel = th
            .host
            .live_control_channels
            .read()
            .await
            .get(&sandbox_id)
            .cloned()
            .unwrap();
        channel.outgoing.send(signal_frame(7)).await.unwrap();
        let (signals, notices) = read_until(&mut guest, |s, _| !s.is_empty()).await;
        assert_eq!((signals, notices), (vec![7], vec![]));
    }

    /// The egress twin through the control host (`future/0214`): an egress
    /// refusal recorded BEFORE the guest dials in is held by the pending
    /// egress slot, which the handshake takes (it leaves the pending table)
    /// and hands to the channel; the owner task sends the whole file as ONE
    /// tag-21 frame, never a tag-18 one, beside an agent slot that sends
    /// nothing. Splice (the handshake not taking `pending_egress_notices`):
    /// the slot stays pending and no frame arrives.
    #[tokio::test]
    async fn an_egress_notice_set_before_the_handshake_is_sent_as_tag_21_after_it() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [6u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        let (agent, agent_slot) = crate::agent::RefusalNotice::slot();
        th.host
            .pending_notices
            .write()
            .await
            .insert(sandbox_id, agent_slot);
        let (egress, egress_slot) = crate::egress::EgressNotice::slot();
        th.host
            .pending_egress_notices
            .write()
            .await
            .insert(sandbox_id, egress_slot);
        egress
            .refused("pypi.org", 443, "destination_not_in_policy")
            .await
            .unwrap();

        let (daemon, mut guest) = conn_pair();
        th.host
            .accept_control_handshake(
                &StubAttribution {
                    attributed: Some(sandbox_id),
                },
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 11,
                },
            )
            .await
            .expect("handshake should succeed");
        assert!(
            !th.host
                .pending_egress_notices
                .read()
                .await
                .contains_key(&sandbox_id)
        );
        let ready = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(
            ready.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        let frame = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            guest.recv::<SandboxControlFrame>(),
        )
        .await
        .expect("the owner task sends the pending egress notice")
        .unwrap()
        .unwrap();
        match frame.body {
            Some(ScfBody::EgressRefusalNotice(n)) => {
                let content = String::from_utf8(n.content).unwrap();
                assert!(
                    content.starts_with("proxenos-egress-refusal/1 at=")
                        && content.contains(" group=python reason=destination_not_in_policy ")
                        && content.ends_with("\"\n")
                        && content.lines().count() == 1,
                    "{content}"
                );
            }
            other => panic!("expected tag 21, got {other:?}"),
        }
        drop(agent);
    }

    /// The nonce pop happens BEFORE the attribution lookup (the
    /// normative order): a peer the attributor rejects still burns
    /// the pending nonce, gets the attribution wire string, and
    /// installs no channel.
    #[tokio::test]
    async fn attribution_mismatch_rejects_and_still_pops_nonce() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let nonce = [9u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);

        let (daemon, mut guest) = conn_pair();
        let result = th
            .host
            .accept_control_handshake(
                &StubAttribution { attributed: None },
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 1,
                },
            )
            .await;
        assert!(result.is_err());

        let frame = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        match frame.body {
            Some(server_frame::Body::Error(e)) => {
                assert_eq!(e.code, "permission_denied");
                assert_eq!(e.message, "peer stub does not match sandbox attribution");
            }
            other => panic!("expected Error frame, got {other:?}"),
        }
        assert!(!th.host.has_live_control_channel(sandbox_id).await);
        // The consuming pop ran before the attribution lookup.
        assert!(
            !th.host
                .pending_nonces
                .read()
                .await
                .contains_key(&sandbox_id)
        );
    }

    /// The deliver-then-expose invariant on the wire: with a pending
    /// credential, the guest reads `SandboxControlReady` FIRST, then
    /// the `CredentialEnv` frame carrying the resolved secret — and
    /// only then is the channel exposed to exec. A real broker
    /// resolves the handle (tempdir store, in-memory backend).
    #[tokio::test]
    async fn ready_frame_precedes_credential_env() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user_id, session_id) = seed_user_session(&th.pool).await;

        // Enroll a credential (CredentialManage), then issue a
        // session-bound handle for it (CredentialUse).
        let manage_cap = th
            .capabilities
            .issue(
                CapabilityGrant::CredentialManage,
                CapabilityBinding::Session(session_id),
                user_id,
                session_id,
                None,
                "test.cred_manage".into(),
            )
            .await
            .unwrap();
        let manage_pass = th
            .capabilities
            .check(
                manage_cap.id,
                &CapabilityGrant::CredentialManage,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session_id),
                    calling_sandbox: None,
                    operation_summary: "test.enroll".into(),
                },
            )
            .await
            .unwrap();
        let credential = th
            .host
            .broker
            .enroll(
                manage_pass,
                user_id,
                "test-provider".into(),
                CredentialKind::Generic,
                "test-label".into(),
                vec![],
                Secret::new(b"shared-secret-bytes".to_vec()),
                None,
                session_id,
            )
            .await
            .unwrap();

        let operation = CredentialOperation::EnvInject("MY_SECRET".into());
        let use_cap = th
            .capabilities
            .issue(
                CapabilityGrant::CredentialUse {
                    credential_ids: vec![credential.id],
                    operations: vec![operation.clone()],
                },
                CapabilityBinding::Session(session_id),
                user_id,
                session_id,
                None,
                "test.cred_use".into(),
            )
            .await
            .unwrap();
        let use_pass = th
            .capabilities
            .check(
                use_cap.id,
                &CapabilityGrant::CredentialUse {
                    credential_ids: vec![credential.id],
                    operations: vec![operation.clone()],
                },
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session_id),
                    calling_sandbox: None,
                    operation_summary: "test.issue_handle".into(),
                },
            )
            .await
            .unwrap();
        let handle = th
            .host
            .broker
            .issue_handle(
                use_pass,
                credential.id,
                None,
                Some(session_id),
                vec![operation.clone()],
                std::time::Duration::from_secs(60),
                None,
                session_id,
            )
            .await
            .unwrap();

        // The broker's use_handle path audits with actor_sandbox, and
        // audit_entries FK-references sandboxes — the calling sandbox
        // must exist as a row.
        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_sandbox_row(
            &th.pool,
            sandbox_id,
            user_id,
            session_id,
            &use_cap.id.0.to_string(),
        )
        .await;
        let nonce = [3u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        th.host.pending_credentials.write().await.insert(
            sandbox_id,
            PendingCredentials {
                owning_task: None,
                entries: vec![PendingCredentialEntry {
                    name: "MY_SECRET".into(),
                    handle_id: handle.id,
                    operation,
                }],
            },
        );
        // gortyn/3.3 (P3-30c): the VM tiers' client files ride the same
        // handshake, AFTER the credentials.
        th.host.pending_client_files.write().await.insert(
            sandbox_id,
            PendingClientFiles::bounded(crate::ssh_plumbing::Plumbing {
                ssh_config: "Host *\n".into(),
                known_hosts: "github.com ssh-ed25519 AAAA\n".into(),
                ordinary: 1,
                pins: 0,
                skipped: vec![],
            })
            .unwrap(),
        );

        let (daemon, mut guest) = conn_pair();
        th.host
            .accept_control_handshake(
                &StubAttribution {
                    attributed: Some(sandbox_id),
                },
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 7,
                },
            )
            .await
            .expect("handshake should succeed");

        // FIRST frame on the wire: SandboxControlReady.
        let ready = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert_eq!(ready.request_id, 7);
        assert!(matches!(
            ready.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));

        // SECOND frame: the CredentialEnv, already enqueued ahead of
        // any exec the caller could dispatch.
        let env_frame = guest.recv::<SandboxControlFrame>().await.unwrap().unwrap();
        match env_frame.body {
            Some(ScfBody::CredentialEnv(env)) => {
                assert_eq!(env.entries.len(), 1);
                assert_eq!(env.entries[0].name, "MY_SECRET");
                assert_eq!(env.entries[0].value, "shared-secret-bytes");
            }
            other => panic!("expected CredentialEnv frame, got {other:?}"),
        }

        // THIRD frame (gortyn/3.3): the SshClientFiles, after the
        // credentials and still ahead of any exec.
        let files_frame = recv_control_frame(&mut guest).await;
        match files_frame.body {
            Some(ScfBody::SshClientFiles(files)) => {
                assert_eq!(files.ssh_config, b"Host *\n");
                assert_eq!(files.known_hosts, b"github.com ssh-ed25519 AAAA\n");
            }
            other => panic!("expected SshClientFiles frame, got {other:?}"),
        }

        // Only after delivery is the channel exposed.
        assert!(th.host.has_live_control_channel(sandbox_id).await);
        assert!(
            !th.host
                .pending_client_files
                .read()
                .await
                .contains_key(&sandbox_id),
            "the queued files are consumed by the handshake"
        );
    }

    /// R25 (repo-correctness hardening): a partial credential resolution
    /// DELIVERS what it resolved, and spends nothing after the failure.
    ///
    /// The loop is not transactional: each `use_handle_from_sandbox`
    /// irreversibly burns a `use_count_limit` slot and audits `handle.used`
    /// before the next entry is attempted. Pre-fix a failure at entry N
    /// `?`-returned, so entries 0..N-1 were SPENT and AUDITED while the frame
    /// was never sent — and the caller had already taken the
    /// `pending_credentials` entry, so there was no retry. The sandbox booted
    /// with EVERY credential env var unset while the audit trail said the
    /// handles were used.
    ///
    /// Three entries: the first resolves, the second is revoked, the third
    /// must never be touched.
    #[tokio::test]
    async fn a_partial_credential_resolution_delivers_what_it_resolved() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user_id, session_id) = seed_user_session(&th.pool).await;

        let manage_pass = th
            .capabilities
            .check(
                th.capabilities
                    .issue(
                        CapabilityGrant::CredentialManage,
                        CapabilityBinding::Session(session_id),
                        user_id,
                        session_id,
                        None,
                        "test.cred_manage".into(),
                    )
                    .await
                    .unwrap()
                    .id,
                &CapabilityGrant::CredentialManage,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session_id),
                    calling_sandbox: None,
                    operation_summary: "test.enroll".into(),
                },
            )
            .await
            .unwrap();
        let credential = th
            .host
            .broker
            .enroll(
                manage_pass,
                user_id,
                "test-provider".into(),
                CredentialKind::Generic,
                "test-label".into(),
                vec![],
                Secret::new(b"shared-secret-bytes".to_vec()),
                None,
                session_id,
            )
            .await
            .unwrap();

        // Three handles over the one credential, one per env name.
        let names = ["FIRST", "SECOND", "THIRD"];
        let mut handles = Vec::new();
        for name in names {
            let operation = CredentialOperation::EnvInject(name.to_string());
            let grant = CapabilityGrant::CredentialUse {
                credential_ids: vec![credential.id],
                operations: vec![operation.clone()],
            };
            let use_pass = th
                .capabilities
                .check(
                    th.capabilities
                        .issue(
                            grant.clone(),
                            CapabilityBinding::Session(session_id),
                            user_id,
                            session_id,
                            None,
                            "test.cred_use".into(),
                        )
                        .await
                        .unwrap()
                        .id,
                    &grant,
                    CheckContext {
                        calling_task: None,
                        calling_session: Some(session_id),
                        calling_sandbox: None,
                        operation_summary: "test.issue_handle".into(),
                    },
                )
                .await
                .unwrap();
            let handle = th
                .host
                .broker
                .issue_handle(
                    use_pass,
                    credential.id,
                    None,
                    Some(session_id),
                    vec![operation.clone()],
                    std::time::Duration::from_secs(60),
                    Some(1),
                    session_id,
                )
                .await
                .unwrap();
            handles.push((name, handle, operation));
        }

        // Make the SECOND fail.
        th.host
            .broker
            .revoke_handle(handles[1].1.id, "test.partial".into(), session_id)
            .await
            .unwrap();

        let sandbox_id = SandboxId(Uuid::new_v4());
        seed_sandbox_row(
            &th.pool,
            sandbox_id,
            user_id,
            session_id,
            &handles[0].1.authorizing_capability.to_string(),
        )
        .await;

        let pending = PendingCredentials {
            owning_task: None,
            entries: handles
                .iter()
                .map(|(name, handle, operation)| PendingCredentialEntry {
                    name: (*name).to_string(),
                    handle_id: handle.id,
                    operation: operation.clone(),
                })
                .collect(),
        };

        let (tx, mut rx) = mpsc::channel::<SandboxControlFrame>(4);
        let err = th
            .host
            .send_credential_env(sandbox_id, pending, &tx)
            .await
            .expect_err("a revoked handle must surface as an error");

        // 1. What resolved was DELIVERED — those uses are already charged.
        let frame = rx.try_recv().expect(
            "the entries already charged must still reach the guest; pre-fix the frame was \
             never sent and the sandbox saw every credential env var unset",
        );
        let Some(ScfBody::CredentialEnv(env)) = frame.body else {
            panic!("expected a CredentialEnv frame");
        };
        assert_eq!(env.entries.len(), 1);
        assert_eq!(env.entries[0].name, "FIRST");
        assert_eq!(env.entries[0].value, "shared-secret-bytes");

        // 2. Nothing after the failure was spent.
        let third = th
            .host
            .broker
            .get_handle(handles[2].1.id)
            .await
            .unwrap()
            .expect("the third handle still exists");
        assert_eq!(
            third.use_count, 0,
            "entry N+1 must never be spent after entry N failed"
        );

        // 3. And the charge on the first is real, which is exactly why it had
        //    to be delivered.
        let first = th
            .host
            .broker
            .get_handle(handles[0].1.id)
            .await
            .unwrap()
            .expect("the first handle still exists");
        assert_eq!(first.use_count, 1);

        // 4. And the error says what the audit trail means.
        let rendered = err.to_string();
        assert!(
            rendered.contains("1 of 3"),
            "the error must say how many of how many were delivered: {rendered}"
        );
    }

    /// A key store whose every read asks the test, which lets it go on
    /// (`true`) or panic (`false`).
    #[derive(Debug)]
    struct AskingStore {
        inner: MemoryBackend,
        reads: mpsc::UnboundedSender<oneshot::Sender<bool>>,
    }

    impl AskingStore {
        fn new() -> (Box<Self>, mpsc::UnboundedReceiver<oneshot::Sender<bool>>) {
            let (reads, asked) = mpsc::unbounded_channel();
            let inner = MemoryBackend::new();
            (Box::new(Self { inner, reads }), asked)
        }
    }

    #[async_trait]
    impl StorageBackend for AskingStore {
        async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError> {
            self.inner.put(ref_hint, secret).await
        }
        async fn get(&self, reference: &str) -> Result<Secret, BackendError> {
            let (answer, go_on) = oneshot::channel();
            self.reads.send(answer).unwrap();
            assert!(go_on.await.unwrap(), "the test's answer");
            self.inner.get(reference).await
        }
        async fn delete(&self, reference: &str) -> Result<(), BackendError> {
            self.inner.delete(reference).await
        }
        fn kind(&self) -> &'static str {
            self.inner.kind()
        }
    }

    /// A sandbox with a row and one credential handle for each name, and what
    /// its handshake would find pending.
    async fn pending_handles(th: &TestHost, names: &[&str]) -> (SandboxId, PendingCredentials) {
        let (user, session) = seed_user_session(&th.pool).await;
        let pass = async |grant: CapabilityGrant| {
            let binding = CapabilityBinding::Session(session);
            let cap = th
                .capabilities
                .issue(grant.clone(), binding, user, session, None, "test".into())
                .await
                .unwrap();
            let ctx = CheckContext {
                calling_task: None,
                calling_session: Some(session),
                calling_sandbox: None,
                operation_summary: "test".into(),
            };
            th.capabilities.check(cap.id, &grant, ctx).await.unwrap()
        };
        let broker = &th.host.broker;
        let credential = broker
            .enroll(
                pass(CapabilityGrant::CredentialManage).await,
                user,
                "test-provider".into(),
                CredentialKind::Generic,
                "test-label".into(),
                vec![],
                Secret::new(b"shared-secret-bytes".to_vec()),
                None,
                session,
            )
            .await
            .unwrap();
        let operations: Vec<_> = names
            .iter()
            .map(|name| CredentialOperation::EnvInject((*name).to_string()))
            .collect();
        let grant = CapabilityGrant::CredentialUse {
            credential_ids: vec![credential.id],
            operations: operations.clone(),
        };
        let mut entries = Vec::new();
        for (name, operation) in names.iter().zip(operations) {
            let handle = broker
                .issue_handle(
                    pass(grant.clone()).await,
                    credential.id,
                    None,
                    Some(session),
                    vec![operation.clone()],
                    std::time::Duration::from_secs(60),
                    Some(1),
                    session,
                )
                .await
                .unwrap();
            entries.push(PendingCredentialEntry {
                name: (*name).to_string(),
                handle_id: handle.id,
                operation,
            });
        }
        let id = SandboxId(Uuid::new_v4());
        let authorizing = pass(grant).await.capability_id().to_string();
        seed_sandbox_row(&th.pool, id, user, session, &authorizing).await;
        let pending = PendingCredentials {
            owning_task: None,
            entries,
        };
        (id, pending)
    }

    async fn use_count(broker: &Arc<dyn Broker>, id: HandleId) -> u32 {
        broker.get_handle(id).await.unwrap().unwrap().use_count
    }

    /// A close that ends the control loop while a handle is being used: the use
    /// goes on to its audit entry, the next handle is not spent, and the guest
    /// gets no secret. Until the credentials are resolved the channel is not
    /// shown.
    #[tokio::test]
    async fn a_handle_in_use_is_audited_when_the_control_loop_ends() {
        let tmp = TempDir::new().unwrap();
        let (secrets, mut asked) = AskingStore::new();
        let th = test_host_over(&tmp, secrets).await;
        let (id, pending) = pending_handles(&th, &["FIRST", "SECOND"]).await;
        let handles: Vec<_> = pending.entries.iter().map(|e| e.handle_id).collect();
        th.host
            .pending_credentials
            .write()
            .await
            .insert(id, pending);
        let (broker, audit) = (th.host.broker.clone(), th.host.audit.clone());
        let used = async || {
            let kind = Some("handle.used".into());
            let query = proxenos_audit::AuditQuery {
                event_kind: kind,
                ..Default::default()
            };
            audit.query(query).await.unwrap().len()
        };

        let mut control = ControlLoop::start_over(tmp, th.host, id).await;
        let mut guest = control.dial_with_hello().await;
        let go_on = asked.recv().await.unwrap();
        assert!(!control.backend.host.has_live_control_channel(id).await);
        control.task.abort();
        assert!((&mut control.task).await.unwrap_err().is_cancelled());
        assert_eq!((use_count(&broker, handles[0]).await, used().await), (1, 0));

        go_on.send(true).expect("the use of the handle goes on");
        // Whatever still works for this handshake holds the host or the broker.
        drop(control.backend);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while Arc::strong_count(&broker) > 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the use of the handle ends");
        assert_eq!(used().await, 1, "the use is audited");
        assert_eq!(use_count(&broker, handles[1]).await, 0);
        assert!(asked.try_recv().is_err(), "no second read");
        let ready = guest.recv::<ServerFrame>().await.unwrap().unwrap();
        assert!(matches!(
            ready.body,
            Some(server_frame::Body::SandboxControlReady(_))
        ));
        assert!(!matches!(
            guest.recv::<SandboxControlFrame>().await,
            Ok(Some(_))
        ));
    }

    /// A use of a handle that panics is a failed delivery like any other: what
    /// was resolved before it is delivered, and nothing after it is spent.
    #[tokio::test]
    async fn a_handles_use_that_panics_is_a_failed_delivery() {
        let tmp = TempDir::new().unwrap();
        let (secrets, mut asked) = AskingStore::new();
        let th = test_host_over(&tmp, secrets).await;
        let (id, pending) = pending_handles(&th, &["FIRST", "SECOND", "THIRD"]).await;
        let third = pending.entries[2].handle_id;
        let (tx, mut rx) = mpsc::channel::<SandboxControlFrame>(4);
        let (sent, ()) = tokio::join!(th.host.send_credential_env(id, pending, &tx), async {
            asked.recv().await.unwrap().send(true).unwrap();
            asked.recv().await.unwrap().send(false).unwrap();
        });
        let err = sent.expect_err("the second use panicked").to_string();
        assert!(err.contains("after delivering 1 of 3"), "{err}");
        let Some(ScfBody::CredentialEnv(env)) = rx.try_recv().unwrap().body else {
            panic!("expected a CredentialEnv frame");
        };
        assert_eq!(env.entries.len(), 1);
        assert_eq!(env.entries[0].value, "shared-secret-bytes");
        assert_eq!(use_count(&th.host.broker, third).await, 0);
    }

    /// A key store that does not answer gets one WARN at 10 s, and one INFO when
    /// it answers after all; the credentials still arrive. A read that is
    /// answered at once has no line.
    #[tokio::test]
    async fn a_key_store_that_does_not_answer_is_logged_once() {
        use std::time::Duration;
        let tmp = TempDir::new().unwrap();
        let (secrets, mut asked) = AskingStore::new();
        let th = test_host_over(&tmp, secrets).await;
        let (id, pending) = pending_handles(&th, &["FIRST", "SECOND"]).await;
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let _subscriber = tracing::subscriber::set_default(events.clone());
        let lines = |level| events.fields_for(level, &id.to_string());
        let (tx, mut rx) = mpsc::channel::<SandboxControlFrame>(4);
        let (sent, ()) = tokio::join!(th.host.send_credential_env(id, pending, &tx), async {
            asked.recv().await.unwrap().send(true).unwrap();
            let second = asked.recv().await.unwrap();
            // The clock stands still only while the store is asked: no database
            // work is under way that a jump could time out.
            tokio::time::pause();
            tokio::time::sleep(Duration::from_secs(5)).await;
            assert_eq!(events.snapshot(), vec![], "no line before 10 s");
            tokio::time::sleep(Duration::from_secs(6)).await;
            assert_eq!(lines(tracing::Level::WARN).len(), 1, "one line at 10 s");
            tokio::time::sleep(Duration::from_secs(60)).await;
            tokio::time::resume();
            assert_eq!(events.snapshot().len(), 1, "no second line");
            second.send(true).unwrap();
        });
        sent.expect("both are delivered");
        let warned = &lines(tracing::Level::WARN)[0];
        assert_eq!(
            (&*warned["entry"], &*warned["position"], &*warned["total"]),
            ("SECOND", "2", "2")
        );
        assert!(
            warned["message"].contains("the key store may be locked"),
            "{warned:?}"
        );
        let answered = lines(tracing::Level::INFO);
        assert_eq!(answered.len(), 1, "{answered:?}");
        let waited: u64 = answered[0]["waited_secs"].parse().unwrap();
        assert!(waited >= 71, "the whole wait: {waited} s");
        assert_eq!(events.snapshot().len(), 2);
        let Some(ScfBody::CredentialEnv(env)) = rx.try_recv().unwrap().body else {
            panic!("expected a CredentialEnv frame");
        };
        assert_eq!(env.entries.len(), 2);
    }

    /// The sandbox's connection is gone when its credentials are resolved: the
    /// error says that none arrived, how many were resolved, and what had
    /// failed before, if anything.
    #[tokio::test]
    async fn credentials_lost_with_the_connection_are_counted() {
        for second_works in [true, false] {
            let tmp = TempDir::new().unwrap();
            let (secrets, mut asked) = AskingStore::new();
            let th = test_host_over(&tmp, secrets).await;
            let (id, pending) = pending_handles(&th, &["FIRST", "SECOND"]).await;
            let (tx, rx) = mpsc::channel::<SandboxControlFrame>(4);
            drop(rx);
            let (sent, ()) = tokio::join!(th.host.send_credential_env(id, pending, &tx), async {
                asked.recv().await.unwrap().send(true).unwrap();
                asked.recv().await.unwrap().send(second_works).unwrap();
            });
            let err = sent.expect_err("nobody receives").to_string();
            let resolved = if second_works { 2 } else { 1 };
            assert!(
                err.contains(&format!("delivered 0 of 2 entries, {resolved} resolved")),
                "{err}"
            );
            assert_eq!(
                err.contains("resolution had failed at \"SECOND\": "),
                !second_works,
                "{err}"
            );
        }
    }

    /// A `LiveControlChannel` whose `outgoing` is already FULL, so the
    /// next `send` parks forever. The receiver is returned and must be
    /// kept alive — dropping it closes the channel and `send` would
    /// return `Err` instead of parking, which is the opposite of what
    /// the wedge test needs to reproduce.
    async fn saturated_channel() -> (LiveControlChannel, mpsc::Receiver<SandboxControlFrame>) {
        let (tx, rx) = mpsc::channel::<SandboxControlFrame>(1);
        tx.send(SandboxControlFrame { body: None })
            .await
            .expect("prime the channel to capacity");
        (
            LiveControlChannel {
                outgoing: tx,
                active_execs: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                active_attaches: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                pending_flushes: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            },
            rx,
        )
    }

    /// Issue a `SandboxExec` capability and check it, yielding the
    /// `CapabilityCheckPass` the exec/attach doors require. Only
    /// `pass.capability_id()` is read on these paths.
    async fn exec_pass(
        th: &TestHost,
        user_id: UserId,
        session_id: SessionId,
    ) -> CapabilityCheckPass {
        let grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["*".into()],
        };
        let cap = th
            .capabilities
            .issue(
                grant.clone(),
                CapabilityBinding::Session(session_id),
                user_id,
                session_id,
                None,
                "test.sandbox_exec".into(),
            )
            .await
            .unwrap();
        th.capabilities
            .check(
                cap.id,
                &grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session_id),
                    calling_sandbox: None,
                    operation_summary: "test.attach".into(),
                },
            )
            .await
            .unwrap()
    }

    /// R21 (repo-correctness hardening): `attach_in` must not hold the
    /// `live_control_channels` READ lock across the bounded `outgoing`
    /// send inside `start_attach`.
    ///
    /// tokio's `RwLock` is write-preferring, so a reader parked on a
    /// full channel queues `destroy`'s writer — and every subsequent
    /// reader queues behind THAT writer. One sandbox whose exec
    /// consumer stopped draining therefore wedges the entire backend's
    /// control plane, not just itself. The consumer stall is easy to
    /// reach: `route_pty_output`/`route_exec_output` park the owner's
    /// reader, the guest's output backs up until its control loop stops
    /// taking input, and `outgoing` fills (inferred, owed
    /// release-readiness/t13/155; N5, fixed in the same commit).
    ///
    /// Reproduces it directly: saturate `outgoing`, park `attach_in`
    /// on it, then assert the teardown path's write-lock take still
    /// completes.
    #[tokio::test]
    async fn attach_in_on_a_full_channel_does_not_block_the_teardown_writer() {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user_id, session_id) = seed_user_session(&th.pool).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        // `sandboxes.authorizing_capability` FK-references
        // `capabilities`, so the pass has to exist before the row.
        let pass = exec_pass(&th, user_id, session_id).await;
        seed_sandbox_row(
            &th.pool,
            sandbox_id,
            user_id,
            session_id,
            &pass.capability_id().to_string(),
        )
        .await;

        let (ch, _rx_keepalive) = saturated_channel().await;
        th.host
            .live_control_channels
            .write()
            .await
            .insert(sandbox_id, ch);
        let host = Arc::new(th.host);
        let attaching = tokio::spawn({
            let host = Arc::clone(&host);
            async move {
                host.attach_in(
                    pass,
                    sandbox_id,
                    AttachCommand {
                        argv: vec!["/bin/sh".into()],
                        env: vec![],
                        cwd: None,
                        term: "xterm".into(),
                        rows: 24,
                        cols: 80,
                    },
                )
                .await
            }
        });

        // Let the attach reach (and park on) the saturated send.
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        assert!(
            !attaching.is_finished(),
            "the attach must still be parked on the full channel for this test to mean anything"
        );

        // The teardown path every backend's destroy() runs.
        let acquired = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            host.live_control_channels.write(),
        )
        .await;
        assert!(
            acquired.is_ok(),
            "a parked attach_in must not block destroy()'s write lock — the whole backend's \
             control plane wedges behind that writer"
        );
        drop(acquired);

        attaching.abort();
    }

    // ---- gortyn/3.3 P3-30c: the VM tiers' SSH client files ----------------

    /// A bounded read of the next control frame: a frame that never
    /// comes fails at once instead of parking the test for its whole
    /// slow-timeout.
    async fn recv_control_frame(guest: &mut Connection) -> SandboxControlFrame {
        tokio::time::timeout(std::time::Duration::from_secs(5), guest.recv())
            .await
            .expect("the next control frame arrives promptly")
            .unwrap()
            .expect("the daemon side is still open")
    }

    fn plumbing(ssh_config: &str, known_hosts: &str) -> crate::ssh_plumbing::Plumbing {
        crate::ssh_plumbing::Plumbing {
            ssh_config: ssh_config.into(),
            known_hosts: known_hosts.into(),
            ordinary: 0,
            pins: 0,
            skipped: vec![],
        }
    }

    /// Pin the race inside the handshake, not just either side of it:
    /// while pending files are locked, an exec must return `not_found`;
    /// while publication is locked, the guest must receive the files.
    /// Then the first successful exec must be third on the wire, after
    /// Ready and SshClientFiles (there are no pending credentials here).
    #[tokio::test]
    async fn ready_frame_precedes_client_files_and_client_files_precede_exec() {
        use std::future::{Future, poll_fn};
        use std::task::Poll;

        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user_id, session_id) = seed_user_session(&th.pool).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let pass = exec_pass(&th, user_id, session_id).await;
        seed_sandbox_row(
            &th.pool,
            sandbox_id,
            user_id,
            session_id,
            &pass.capability_id().to_string(),
        )
        .await;
        let nonce = [5u8; 32];
        th.host
            .pending_nonces
            .write()
            .await
            .insert(sandbox_id, nonce);
        th.host.pending_client_files.write().await.insert(
            sandbox_id,
            PendingClientFiles::bounded(plumbing(
                "Host *\n    ProxyCommand x\n",
                "# derived\ngithub.com ssh-ed25519 AAAA\n",
            ))
            .unwrap(),
        );
        let exec = || ExecCommand {
            argv: vec!["/bin/true".into()],
            env: vec![],
            cwd: None,
            stdin: None,
            capture_stdout: false,
            capture_stderr: false,
            wall_time: std::time::Duration::from_secs(5),
        };

        let early_pass = exec_pass(&th, user_id, session_id).await;
        let (daemon, mut guest) = conn_pair();
        {
            // Keep the real handshake parked at step 5b. Its newly
            // created outgoing queue has room for 64 frames, so stalling
            // the transport cannot block either handshake enqueue.
            let pending_files = th.host.pending_client_files.write().await;
            let attribution = StubAttribution {
                attributed: Some(sandbox_id),
            };
            // Disable cooperative-budget yields only for these manually
            // polled futures: Pending must identify an actual await,
            // rather than an unrelated scheduler budget checkpoint.
            let handshake = tokio::task::coop::unconstrained(th.host.accept_control_handshake(
                &attribution,
                daemon,
                SandboxControlHello {
                    sandbox_id,
                    nonce,
                    request_id: 9,
                },
            ));
            tokio::pin!(handshake);
            let ready = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::select! {
                    result = &mut handshake => panic!(
                        "the pending-files lock must prevent handshake completion: {result:?}"
                    ),
                    ready = guest.recv::<ServerFrame>() => ready.unwrap().unwrap(),
                }
            })
            .await
            .expect("Ready arrives before pending files are consumed");
            assert_eq!(ready.request_id, 9);
            assert!(matches!(
                ready.body,
                Some(server_frame::Body::SandboxControlReady(_))
            ));

            // Ready has been received, so its write can no longer block.
            // Poll the handshake through the remaining immediately-ready
            // steps until it parks on the pending-files lock we hold.
            assert!(
                poll_fn(|cx| Poll::Ready(handshake.as_mut().poll(cx)))
                    .await
                    .is_pending(),
                "the handshake is still waiting for the pending files"
            );
            assert!(pending_files.contains_key(&sandbox_id));
            let early = tokio::task::coop::unconstrained(th.host.exec_in(
                early_pass,
                sandbox_id,
                exec(),
                ExecStop::new(),
            ));
            tokio::pin!(early);
            let early_result = poll_fn(|cx| Poll::Ready(early.as_mut().poll(cx))).await;
            assert!(
                matches!(early_result, Poll::Ready(Err(SandboxError::NotFound))),
                "an exec during the blocked handshake must immediately return not_found: \
                 {early_result:?}"
            );

            // Also pin the adjacent swap: publishing immediately before
            // send_ssh_client_files would pass the first checkpoint. Hold
            // publication itself, release the files, and advance the real
            // handshake until its publication write is blocked. The owner
            // task must already have the files queued and may deliver them
            // independently while the handshake remains parked here.
            let unpublished = th.host.live_control_channels.read().await;
            assert!(!unpublished.contains_key(&sandbox_id));
            drop(pending_files);
            assert!(
                poll_fn(|cx| Poll::Ready(handshake.as_mut().poll(cx)))
                    .await
                    .is_pending(),
                "the publication lock must prevent handshake completion"
            );
            let files_frame = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                guest.recv::<SandboxControlFrame>(),
            )
            .await
            .expect("SshClientFiles must arrive while channel publication is still blocked")
            .unwrap()
            .expect("the daemon side is still open");
            match files_frame.body {
                Some(ScfBody::SshClientFiles(files)) => {
                    assert_eq!(files.ssh_config, b"Host *\n    ProxyCommand x\n");
                    assert_eq!(
                        files.known_hosts,
                        b"# derived\ngithub.com ssh-ed25519 AAAA\n"
                    );
                }
                other => panic!("expected SshClientFiles before publication, got {other:?}"),
            }
            assert!(!unpublished.contains_key(&sandbox_id));
            drop(unpublished);
            tokio::time::timeout(std::time::Duration::from_secs(5), &mut handshake)
                .await
                .expect("releasing publication lets the handshake complete")
                .expect("handshake should succeed");
        }
        assert!(th.host.has_live_control_channel(sandbox_id).await);

        // The first exec a caller can land is THIRD on the
        // wire; the guest answers its ExitFrame and the exec completes.
        let host = Arc::new(th.host);
        let execing = tokio::spawn({
            let host = Arc::clone(&host);
            async move {
                host.exec_in(pass, sandbox_id, exec(), ExecStop::new())
                    .await
            }
        });
        let request = recv_control_frame(&mut guest).await;
        let exec_id = match request.body {
            Some(ScfBody::ExecRequest(req)) => {
                assert_eq!(req.argv, vec!["/bin/true".to_string()]);
                req.exec_id
            }
            other => panic!("expected the ExecRequest after the client files, got {other:?}"),
        };
        guest
            .send(&SandboxControlFrame {
                body: Some(ScfBody::ExitFrame(
                    proxenos_proto::sandbox_control::ExitFrame {
                        exec_id,
                        exit_code: 0,
                        signal: 0,
                    },
                )),
            })
            .await
            .unwrap();
        let report = tokio::time::timeout(std::time::Duration::from_secs(5), execing)
            .await
            .expect("the exec completes once the guest answers")
            .unwrap()
            .expect("exec_in returns the report");
        assert_eq!(report.exit_code, Some(0));
    }

    /// The VM rows of the plumbing injection table (gortyn/3.3 P3-30c):
    /// `PendingClientFiles::plan` yields both files iff the sandbox is
    /// `DnsAllowList` — the stanza with `IdentityAgent` iff the agent
    /// channel, the known_hosts derived from the given sources (a missing
    /// source is empty; no source at all is the empty-store header) — and
    /// nothing for every other mode, whatever the agent flag.
    #[test]
    fn client_files_plan_table() {
        use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("known_hosts");
        std::fs::write(
            &source,
            "github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n\
             gitlab.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMHcmTMk+mN+A3ncWSLOU68/cBwjsoR+YvcVl3EoEpOw\n",
        )
        .unwrap();
        let sources = vec![source, dir.path().join("absent")];
        let dns = NetworkingMode::DnsAllowList(
            NetworkPolicy::new(
                vec![
                    AllowedDestination::new(
                        DnsHostPattern::parse("github.com").unwrap(),
                        vec![],
                        vec![Protocol::Ssh],
                    )
                    .unwrap(),
                ],
                false,
                false,
                None,
            )
            .unwrap(),
        );
        let id = SandboxId(Uuid::new_v4());

        for mode in [
            NetworkingMode::None,
            NetworkingMode::DaemonOnly,
            NetworkingMode::Host,
        ] {
            for agent in [false, true] {
                assert!(
                    PendingClientFiles::plan(id, &mode, agent, &sources, None)
                        .unwrap()
                        .is_none(),
                    "{mode:?} agent={agent}"
                );
            }
        }

        let with_agent = PendingClientFiles::plan(id, &dns, true, &sources, None)
            .unwrap()
            .expect("DnsAllowList plans both files");
        let stanza = std::str::from_utf8(with_agent.ssh_config()).unwrap();
        assert!(stanza.contains("\nHost *\n"));
        assert!(stanza.contains(
            "ProxyCommand /usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p"
        ));
        assert!(stanza.contains("GlobalKnownHostsFile /run/proxenos/known_hosts"));
        assert!(stanza.ends_with("    IdentityAgent /run/proxenos/agent.sock\n"));
        let trust = std::str::from_utf8(with_agent.known_hosts()).unwrap();
        assert!(trust.contains("\ngithub.com ssh-ed25519 "));
        assert!(!trust.contains("gitlab.com"));

        let without_agent = PendingClientFiles::plan(id, &dns, false, &sources, None)
            .unwrap()
            .unwrap();
        assert!(
            !std::str::from_utf8(without_agent.ssh_config())
                .unwrap()
                .contains("IdentityAgent")
        );
        assert_eq!(without_agent.known_hosts(), with_agent.known_hosts());

        // No sources at all: the header alone, still both files.
        let fresh = PendingClientFiles::plan(id, &dns, true, &[], None)
            .unwrap()
            .unwrap();
        let trust = std::str::from_utf8(fresh.known_hosts()).unwrap();
        assert!(trust.starts_with("# Written by proxd"));
        assert!(!trust.contains("github.com ssh-ed25519"));
    }

    /// The frame-cap refusal (gortyn/3.3 P3-30c): a derivation whose
    /// encoded `SshClientFiles` frame exceeds `MAX_FRAME_BYTES` refuses
    /// `ResourceUnavailable` (`unavailable` on the wire) naming both files
    /// and both sizes, at plan time; one whose frame fits EXACTLY is
    /// admitted — the boundary is the codec's, byte for byte.
    #[test]
    fn client_files_over_the_frame_cap_refuse_typed_at_the_exact_boundary() {
        let stanza = "Host *\n";
        // The frame's overhead for these two fields NEAR the cap (the two
        // length varints are 4 bytes wide there, one byte wider than at
        // 1 MiB): find the largest known_hosts that fits by asking the
        // encoder at a probe size inside the same varint width.
        let overhead = {
            let probe_size = proxenos_ipc::MAX_FRAME_BYTES - 64;
            let probe = proxenos_proto::sandbox_control::SshClientFiles {
                ssh_config: stanza.as_bytes().to_vec(),
                known_hosts: vec![b'x'; probe_size],
            };
            PendingClientFiles::encoded_frame_len(&probe) - probe_size
        };
        let fits = proxenos_ipc::MAX_FRAME_BYTES - overhead;
        let admitted = PendingClientFiles::bounded(plumbing(stanza, &"x".repeat(fits)))
            .expect("a frame of exactly MAX_FRAME_BYTES is admitted");
        assert_eq!(
            PendingClientFiles::encoded_frame_len(&admitted.files),
            proxenos_ipc::MAX_FRAME_BYTES
        );

        let over = "x".repeat(fits + 1);
        match PendingClientFiles::bounded(plumbing(stanza, &over)) {
            Err(SandboxError::ResourceUnavailable(text)) => {
                assert!(text.contains("frame cap"), "{text}");
                assert!(
                    text.contains(&format!("known_hosts is {} bytes", fits + 1)),
                    "{text}"
                );
                assert!(
                    text.contains(&format!("stanza {} bytes", stanza.len())),
                    "{text}"
                );
                assert!(
                    text.contains(&format!("{} allowed", proxenos_ipc::MAX_FRAME_BYTES)),
                    "{text}"
                );
            }
            Err(other) => panic!("expected unavailable, got {other:?}"),
            Ok(_) => panic!("one byte over the cap must refuse"),
        }
    }

    /// The guest run dir's tmpfs, at EXACTLY the size the VM backends mount
    /// it (the size parsed out of `guest_run_dir_tmpfs_token` as the
    /// entrypoint parses it), holds the largest client files the frame cap
    /// admits — a `known_hosts` filling the frame beside the measured
    /// 450-byte stanza, 4,097 pages — AND a REWRITE of the SSH refusal notice
    /// at its bound, `AGENT_NOTICE_MAX_BYTES`: the first copy, then the
    /// second's staging sibling beside it until the
    /// rename frees the first. Every file goes through the entrypoint's own
    /// writer, in tag 17's order. Sized for tag 17 alone (two pages over the
    /// cap), the second notice failed `ENOSPC` and the first stayed for the
    /// sandbox's life (the gortyn/phase-6 security review's S8). And then the
    /// egress refusal notice (`future/0214`, tag 21) at its bound,
    /// `EGRESS_NOTICE_MAX_BYTES`, plus a REWRITE of it at the same size: its
    /// staging sibling beside the first copy until the rename.
    ///
    /// Hermetic: a forked child — single-threaded, as `unshare(CLONE_NEWUSER)`
    /// requires — enters a fresh user + mount namespace and mounts the tmpfs
    /// there; the mount dies with it. A host that refuses the namespace or the
    /// mount, or whose pages are not the guests' 4 KiB, cannot model the
    /// guest and says `DEFERRED` loudly; under `PROXENOS_REQUIRE_LIVE_SANDBOX`,
    /// which CI's linux lane sets, it fails instead. Linux only: CI's linux lane allows
    /// unprivileged user namespaces, and odin's real gate runs it. Splices:
    /// two pages in place of the `2 * AGENT_NOTICE_PAGE_BYTES` term turn this
    /// red, and so does dropping the `2 * EGRESS_NOTICE_PAGE_BYTES` term.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite() {
        use proxenos_agent_entrypoint::{
            AGENT_REFUSAL_FILENAME, EGRESS_REFUSAL_FILENAME, publish_run_file,
        };
        use rustix::mount::{MountFlags, MountPropagationFlags};
        use rustix::thread::UnshareFlags;

        // The child could not build its namespace or mount: not a verdict.
        const SETUP: i32 = 75;

        // This host cannot model the guest: said aloud, and a failure where
        // the lane promises that it can.
        let deferred = |why: String| {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_none(),
                "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but {why}"
            );
            eprintln!("DEFERRED{why}");
        };

        // The frame's worst case in pages: the largest `known_hosts` the
        // daemon's own bound admits beside the stanza, found as the boundary
        // test above finds it.
        let stanza = "s".repeat(450);
        let overhead = {
            let probe_size = proxenos_ipc::MAX_FRAME_BYTES - 1024;
            let probe = proxenos_proto::sandbox_control::SshClientFiles {
                ssh_config: stanza.as_bytes().to_vec(),
                known_hosts: vec![b'k'; probe_size],
            };
            PendingClientFiles::encoded_frame_len(&probe) - probe_size
        };
        let fits = proxenos_ipc::MAX_FRAME_BYTES - overhead;
        let files = PendingClientFiles::bounded(plumbing(&stanza, &"k".repeat(fits)))
            .expect("a frame of exactly MAX_FRAME_BYTES is admitted")
            .files;
        assert_eq!(files.known_hosts.len().div_ceil(4096), 4096);

        let token = super::super::guest_run_dir_tmpfs_token(0);
        let (_, size) = token.rsplit_once(':').expect("the token carries a size");
        assert_eq!(
            size,
            super::super::GUEST_RUN_DIR_TMPFS_BYTES.to_string(),
            "{token}"
        );
        let data = std::ffi::CString::new(format!("size={size}")).unwrap();

        // SAFETY: `sysconf` reads a constant of the running kernel; no
        // memory is passed.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page != 4096 {
            deferred(format!(
                "[page-size]: this host's pages are {page} bytes and the guests' are \
                 4096, so a tmpfs here cannot model the guest run dir"
            ));
            return;
        }

        // Each notice at its derived bound, then a rewrite of it at the same
        // size (a different content, so the rename is real).
        let agent_bound = crate::agent::AGENT_NOTICE_MAX_BYTES;
        assert_eq!(
            agent_bound.div_ceil(4096) * 4096,
            super::super::AGENT_NOTICE_PAGE_BYTES
        );
        let notices: [Vec<u8>; 2] = [vec![b'a'; agent_bound], vec![b'b'; agent_bound]];
        let egress_bound = crate::egress::notice::EGRESS_NOTICE_MAX_BYTES;
        assert_eq!(
            egress_bound.div_ceil(4096) * 4096,
            super::super::EGRESS_NOTICE_PAGE_BYTES
        );
        let egress: [Vec<u8>; 2] = [vec![b'e'; egress_bound], vec![b'f'; egress_bound]];
        let scratch = TempDir::new().unwrap();
        let dir = scratch.path();
        let (uid, gid) = (
            rustix::process::getuid().as_raw(),
            rustix::process::getgid().as_raw(),
        );
        let child = || -> i32 {
            // SAFETY: the forked child is single-threaded, as
            // `CLONE_NEWUSER` requires; neither flag touches descriptors.
            if let Err(e) = unsafe {
                rustix::thread::unshare_unsafe(UnshareFlags::NEWUSER | UnshareFlags::NEWNS)
            } {
                eprintln!("the run-dir sizing child: unshare(NEWUSER|NEWNS): {e}");
                return SETUP;
            }
            for (path, content) in [
                ("/proc/self/setgroups", "deny".to_owned()),
                ("/proc/self/uid_map", format!("0 {uid} 1\n")),
                ("/proc/self/gid_map", format!("0 {gid} 1\n")),
            ] {
                if let Err(e) = std::fs::write(path, content) {
                    eprintln!("the run-dir sizing child: write {path}: {e}");
                    return SETUP;
                }
            }
            let private = MountPropagationFlags::PRIVATE | MountPropagationFlags::REC;
            if let Err(e) = rustix::mount::mount_change("/", private) {
                eprintln!("the run-dir sizing child: make / private: {e}");
                return SETUP;
            }
            // The entrypoint's own mount: `tmpfs`, no flags, `size=` only.
            if let Err(e) =
                rustix::mount::mount("tmpfs", dir, "tmpfs", MountFlags::empty(), data.as_c_str())
            {
                eprintln!("the run-dir sizing child: mount the tmpfs: {e}");
                return SETUP;
            }
            let writes: [(&str, &[u8], i32); 6] = [
                ("known_hosts", &files.known_hosts, 81),
                ("ssh_config", &files.ssh_config, 82),
                (AGENT_REFUSAL_FILENAME, &notices[0], 83),
                (AGENT_REFUSAL_FILENAME, &notices[1], 84),
                (EGRESS_REFUSAL_FILENAME, &egress[0], 86),
                (EGRESS_REFUSAL_FILENAME, &egress[1], 87),
            ];
            for (name, bytes, code) in writes {
                if let Err(e) = publish_run_file(dir, name, bytes) {
                    eprintln!("the run-dir sizing child: {e}");
                    return code;
                }
            }
            match std::fs::read(dir.join(AGENT_REFUSAL_FILENAME)) {
                Ok(content) if content == notices[1] => {}
                _ => return 85,
            }
            match std::fs::read(dir.join(EGRESS_REFUSAL_FILENAME)) {
                Ok(content) if content == egress[1] => 0,
                _ => 88,
            }
        };
        // SAFETY: fork() from the test thread; the child builds its
        // namespaces, mounts, writes and `_exit`s — it never returns into the
        // test harness (a panic is caught and becomes an exit code). glibc's
        // malloc is fork-safe for the child's allocations.
        match unsafe { libc::fork() } {
            0 => {
                let code =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(child)).unwrap_or(70);
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(code) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "the sizing child was killed");
                match libc::WEXITSTATUS(status) {
                    0 => {}
                    SETUP => deferred(
                        "[userns-tmpfs]: this host refused the user namespace or the \
                         tmpfs mount (the child's line above says which), so the guest run \
                         dir's size was not exercised here"
                            .to_string(),
                    ),
                    code => panic!(
                        "the guest run dir's tmpfs ({size} bytes) did not hold the files: exit \
                         {code} (81 known_hosts, 82 ssh_config, 83 the first notice, 84 the \
                         second notice's staging sibling — the S8 failure, 85 the notice read \
                         back wrong, 86 the egress notice at its bound, 87 the egress notice's \
                         staging sibling, 88 the egress notice read \
                         back wrong, 70 a panic in the child)"
                    ),
                }
            }
        }
    }

    /// `encoded_frame_len` computes what the encoder would produce — the
    /// outer `oneof` key (tag 17, wire type 2) + the length delimiter +
    /// the message — without building the frame. Pinned against a real
    /// frame's `encoded_len` across the varint width boundaries, so the
    /// arithmetic cannot drift from prost.
    #[test]
    fn client_files_frame_len_matches_the_encoder() {
        use prost::Message as _;
        for size in [
            0usize, 1, 100, 127, 128, 16_383, 16_384, 2_097_151, 2_097_152,
        ] {
            let files = proxenos_proto::sandbox_control::SshClientFiles {
                ssh_config: b"Host *\n".to_vec(),
                known_hosts: vec![b'k'; size],
            };
            let computed = PendingClientFiles::encoded_frame_len(&files);
            let real = SandboxControlFrame {
                body: Some(ScfBody::SshClientFiles(files)),
            }
            .encoded_len();
            assert_eq!(computed, real, "size {size}");
        }
    }

    // ============================================================
    // owed/release-readiness/t7/05: the per-exec wall clock. A fake
    // guest holds the far end of the live channel's `outgoing` queue and
    // answers through the exec's routing slot, as `route_exit_frame` does.
    // ============================================================

    struct ExecRig {
        _tmp: TempDir,
        th: TestHost,
        sandbox_id: SandboxId,
        pass: CapabilityCheckPass,
        active_execs: Arc<tokio::sync::Mutex<HashMap<i64, ActiveExec>>>,
        guest_rx: mpsc::Receiver<SandboxControlFrame>,
    }

    /// `capacity` sizes the live channel's `outgoing` queue: 1 lets a
    /// test model a guest that stopped draining it.
    async fn exec_rig(capacity: usize) -> ExecRig {
        let tmp = TempDir::new().unwrap();
        let th = test_host(&tmp).await;
        let (user_id, session_id) = seed_user_session(&th.pool).await;
        let sandbox_id = SandboxId(Uuid::new_v4());
        let pass = exec_pass(&th, user_id, session_id).await;
        seed_sandbox_row(
            &th.pool,
            sandbox_id,
            user_id,
            session_id,
            &pass.capability_id().to_string(),
        )
        .await;
        let (outgoing, guest_rx) = mpsc::channel(capacity);
        let active_execs = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
        th.host.live_control_channels.write().await.insert(
            sandbox_id,
            LiveControlChannel {
                outgoing,
                active_execs: active_execs.clone(),
                active_attaches: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                pending_flushes: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            },
        );
        ExecRig {
            _tmp: tmp,
            th,
            sandbox_id,
            pass,
            active_execs,
            guest_rx,
        }
    }

    fn sleep_exec(wall_time: std::time::Duration) -> ExecCommand {
        ExecCommand {
            argv: vec!["sleep".into(), "30".into()],
            env: vec![],
            cwd: None,
            stdin: None,
            capture_stdout: true,
            capture_stderr: true,
            wall_time,
        }
    }

    /// The guest's next frame, which must be the exec's request; its id.
    async fn recv_exec_request(guest_rx: &mut mpsc::Receiver<SandboxControlFrame>) -> (i64, u64) {
        match guest_rx.recv().await.map(|f| f.body) {
            Some(Some(ScfBody::ExecRequest(req))) => (req.exec_id, req.wall_time_ms),
            other => panic!("expected an ExecRequest, got {other:?}"),
        }
    }

    async fn recv_signal(guest_rx: &mut mpsc::Receiver<SandboxControlFrame>) -> (i64, i32) {
        match guest_rx.recv().await.map(|f| f.body) {
            Some(Some(ScfBody::SignalRequest(req))) => (req.exec_id, req.signal),
            other => panic!("expected a SignalRequest, got {other:?}"),
        }
    }

    /// Deliver an exit frame the way `route_exit_frame` does.
    async fn guest_exit(
        active_execs: &tokio::sync::Mutex<HashMap<i64, ActiveExec>>,
        exec_id: i64,
        exit_code: i32,
        signal: i32,
    ) {
        let mut slot = active_execs
            .lock()
            .await
            .remove(&exec_id)
            .expect("the exec's slot is live");
        let _ = slot
            .exit_tx
            .take()
            .unwrap()
            .send(proxenos_proto::sandbox_control::ExitFrame {
                exec_id,
                exit_code,
                signal,
            });
    }

    /// The `sandbox.exec_*` rows after `exec_started`, as (kind, reason).
    async fn exec_outcome_rows(pool: &sqlx::SqlitePool) -> Vec<(String, String)> {
        use prost::Message;
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT event_kind, payload FROM audit_entries \
             WHERE event_kind IN ('sandbox.exec_completed', 'sandbox.exec_failed') \
             ORDER BY sequence",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        rows.into_iter()
            .map(|(kind, payload)| {
                let reason = if kind == "sandbox.exec_failed" {
                    proxenos_proto::audit::SandboxExecFailedPayload::decode(payload.as_slice())
                        .unwrap()
                        .reason
                } else {
                    String::new()
                };
                (kind, reason)
            })
            .collect()
    }

    /// The one `sandbox.exec_failed` row's detail.
    async fn exec_failed_detail(pool: &sqlx::SqlitePool) -> String {
        use prost::Message;
        let payload: Vec<u8> = sqlx::query_scalar(
            "SELECT payload FROM audit_entries WHERE event_kind = 'sandbox.exec_failed'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        proxenos_proto::audit::SandboxExecFailedPayload::decode(payload.as_slice())
            .unwrap()
            .detail
    }

    fn wall_clock_row() -> Vec<(String, String)> {
        vec![("sandbox.exec_failed".into(), "wall_clock".into())]
    }

    /// A signal to a sandbox goes to the whole guest (`exec_id = 0`) and writes
    /// one row, which names the sandbox, the signal and the capability.
    #[tokio::test]
    async fn a_signal_writes_one_row() {
        use prost::Message;
        let mut rig = exec_rig(1).await;
        let capability = rig.pass.capability_id().to_string();
        rig.th
            .host
            .signal(rig.pass, rig.sandbox_id, Signal::Hup)
            .await
            .unwrap();
        assert_eq!(recv_signal(&mut rig.guest_rx).await, (0, 1));
        let rows: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT payload FROM audit_entries WHERE event_kind = 'sandbox.signal_sent'",
        )
        .fetch_all(&rig.th.pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            SandboxSignalSentPayload::decode(rows[0].as_slice()).unwrap(),
            SandboxSignalSentPayload {
                sandbox_id: rig.sandbox_id.to_string(),
                signal: "hup".into(),
                authorizing_capability: capability,
            }
        );
    }

    /// A guest that never answers, and has stopped draining the channel:
    /// the caller is still released at the deadline plus two graces,
    /// with `WallClockExceeded`, the SIGTERM then SIGKILL addressed to
    /// THIS exec (never `exec_id = 0`), one `wall_clock` row, and the
    /// routing slot gone.
    #[tokio::test]
    async fn a_silent_guest_is_released_at_the_wall_time_with_wall_clock() {
        let mut rig = exec_rig(1).await;
        let wall = std::time::Duration::from_millis(200);
        let host = &rig.th.host;
        let begun = std::time::Instant::now();
        let exec = host.exec_in(rig.pass, rig.sandbox_id, sleep_exec(wall), ExecStop::new());
        let guest = async {
            let id = recv_exec_request(&mut rig.guest_rx).await;
            // Read nothing more: the queue (capacity 1) takes the SIGTERM,
            // and the SIGKILL's send parks until its grace runs out.
            id
        };
        let (report, (exec_id, wall_time_ms)) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!(wall_time_ms, 200);
        assert_eq!(report.exit_code, None);
        assert_eq!(
            report.termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert!(begun.elapsed() >= wall + 2 * EXEC_STOP_GRACE);
        assert_eq!(recv_signal(&mut rig.guest_rx).await, (exec_id, 15));
        assert!(rig.active_execs.lock().await.is_empty(), "slot released");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, wall_clock_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "wall_time_ms=200; exit not observed: no exit frame after SIGTERM and SIGKILL; \
             the exec may still be running"
        );
    }

    /// The channel closing mid-stop (the owner task's teardown drops the
    /// slot) ends the stop at once, and the row says so rather than
    /// claiming a SIGKILL that was never sent.
    #[tokio::test]
    async fn a_channel_closing_mid_stop_is_named_in_the_row() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::from_millis(100)),
            ExecStop::new(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 15));
            active_execs.lock().await.clear();
        };
        let (report, ()) = tokio::join!(exec, guest);
        assert_eq!(
            report.unwrap().termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert!(rig.guest_rx.try_recv().is_err(), "no SIGKILL was sent");
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "wall_time_ms=100; exit not observed: the control channel closed during the stop"
        );
    }

    /// A guest that exits on the SIGTERM: one grace at most, no SIGKILL,
    /// the same `wall_clock` outcome.
    #[tokio::test]
    async fn an_exec_that_stops_on_sigterm_reports_wall_clock_without_a_sigkill() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::from_millis(100)),
            ExecStop::new(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 15));
            guest_exit(&active_execs, exec_id, -1, 15).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!(
            report.termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert_eq!(report.exit_code, None);
        assert!(
            rig.guest_rx.try_recv().is_err(),
            "no SIGKILL after an observed exit"
        );
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, wall_clock_row());
    }

    /// The stop checks for an exit that already arrived before each send:
    /// with the queue full (a send would park for a whole grace), a frame
    /// already in the slot is returned at once, and a slot already closed
    /// is named at once.
    #[tokio::test]
    async fn the_stop_takes_an_exit_that_already_arrived_without_sending() {
        let (sender, mut guest_rx) = mpsc::channel::<SandboxControlFrame>(1);
        sender
            .send(SandboxControlFrame { body: None })
            .await
            .unwrap();

        let (exit_tx, mut exit_rx) = oneshot::channel();
        exit_tx
            .send(proxenos_proto::sandbox_control::ExitFrame {
                exec_id: 7,
                exit_code: 0,
                signal: 0,
            })
            .unwrap();
        let begun = std::time::Instant::now();
        let exit = stop_timed_out_exec(&sender, 7, &mut exit_rx).await.unwrap();
        assert_eq!((exit.exec_id, exit.exit_code), (7, 0));
        assert!(
            begun.elapsed() < EXEC_STOP_GRACE,
            "no send parked on the full queue"
        );

        let (exit_tx, mut exit_rx) = oneshot::channel();
        drop(exit_tx);
        let begun = std::time::Instant::now();
        assert_eq!(
            stop_timed_out_exec(&sender, 7, &mut exit_rx)
                .await
                .unwrap_err(),
            "the control channel closed during the stop"
        );
        assert!(begun.elapsed() < EXEC_STOP_GRACE);
        assert!(matches!(
            guest_rx.try_recv(),
            Ok(SandboxControlFrame { body: None })
        ));
        assert!(guest_rx.try_recv().is_err(), "no stop was sent");
    }

    /// Ordering 1 of 2: the exit frame lands AFTER the deadline fired
    /// (the guest answers the SIGTERM with a clean exit). The deadline
    /// won: `wall_clock`, no `exec_completed`.
    #[tokio::test]
    async fn an_exit_just_after_the_deadline_is_still_wall_clock() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::from_millis(100)),
            ExecStop::new(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            recv_signal(guest_rx).await;
            guest_exit(&active_execs, exec_id, 0, 0).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!(
            report.termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert_eq!(report.exit_code, None);
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, wall_clock_row());
    }

    /// Ordering 2 of 2: the exit frame lands BEFORE the deadline. A
    /// normal completion: exit code 0, `exec_completed`, no signal sent.
    #[tokio::test]
    async fn an_exit_just_before_the_deadline_completes_normally() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::from_secs(5)),
            ExecStop::new(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            guest_exit(&active_execs, exec_id, 0, 0).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!((report.exit_code, report.termination), (Some(0), None));
        assert!(rig.guest_rx.try_recv().is_err(), "no signal was sent");
        assert_eq!(
            exec_outcome_rows(&rig.th.pool).await,
            vec![("sandbox.exec_completed".to_string(), String::new())]
        );
    }

    /// `wall_time = 0` disables the per-exec clock: an exec that outlives
    /// several graces is never signalled and completes normally.
    #[tokio::test]
    async fn a_zero_wall_time_sets_no_deadline() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            ExecStop::new(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, wall_time_ms) = recv_exec_request(guest_rx).await;
            assert_eq!(wall_time_ms, 0);
            tokio::time::sleep(3 * EXEC_STOP_GRACE).await;
            assert!(guest_rx.try_recv().is_err(), "no signal while running");
            guest_exit(&active_execs, exec_id, 0, 0).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        assert_eq!(report.unwrap().exit_code, Some(0));
    }

    /// A guest whose `outgoing` queue is already full never takes the
    /// request: the caller is released at the wall time with
    /// `WallClockExceeded` (no stop is attempted: nothing was delivered), one
    /// `wall_clock` row saying the command never started, and the routing
    /// slot gone.
    #[tokio::test]
    async fn a_request_the_guest_never_drains_is_released_at_the_wall_time() {
        let mut rig = exec_rig(1).await;
        let outgoing = rig.th.host.live_control_channels.read().await[&rig.sandbox_id]
            .outgoing
            .clone();
        outgoing
            .send(SandboxControlFrame { body: None })
            .await
            .unwrap();
        let wall = std::time::Duration::from_millis(200);
        let begun = std::time::Instant::now();
        let report = rig
            .th
            .host
            .exec_in(rig.pass, rig.sandbox_id, sleep_exec(wall), ExecStop::new())
            .await
            .unwrap();
        // Released at the wall time: any stop attempt (a send parked on the
        // full queue for a grace) would cost at least one more grace.
        assert!(begun.elapsed() >= wall && begun.elapsed() < wall + EXEC_STOP_GRACE);
        assert_eq!(
            (report.exit_code, report.termination),
            (None, Some(TerminationReason::WallClockExceeded))
        );
        // Nothing but the primer ever entered the queue: the request's send
        // was cancelled at the deadline, never enqueued.
        assert!(matches!(
            rig.guest_rx.try_recv(),
            Ok(SandboxControlFrame { body: None })
        ));
        assert!(rig.guest_rx.try_recv().is_err());
        assert!(rig.active_execs.lock().await.is_empty(), "slot released");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, wall_clock_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "wall_time_ms=200; exec_request not delivered: the command never started (the \
             control channel is not draining)"
        );
    }

    // ============================================================
    // The limit on what a captured exec keeps.
    // ============================================================

    /// The exec's two output senders, as the channel's owner task holds them.
    async fn output_senders(
        active_execs: &tokio::sync::Mutex<HashMap<i64, ActiveExec>>,
        exec_id: i64,
    ) -> (mpsc::Sender<Vec<u8>>, mpsc::Sender<Vec<u8>>) {
        let execs = active_execs.lock().await;
        let slot = execs.get(&exec_id).expect("the exec's slot is live");
        (slot.stdout_tx.clone(), slot.stderr_tx.clone())
    }

    /// A command that prints an error, then floods stdout past the limit, then
    /// exits: the caller still gets the exit code, the whole error, the end of
    /// stdout and the count of what is missing. The guest side also shows that
    /// proxd reads on past the limit: it sends more pieces after it than the
    /// queue holds (16), so a reader that stopped would leave it waiting, as it
    /// would the command on a full pipe.
    #[tokio::test]
    async fn a_flood_of_output_is_cut_at_its_start_and_the_report_says_so() {
        const PIECE: usize = 1024 * 1024;
        const PIECES: usize = 40;
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            ExecStop::new(),
        );
        let guest_rx = &mut rig.guest_rx;
        let active_execs = &rig.active_execs;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            let (stdout, stderr) = output_senders(active_execs, exec_id).await;
            stderr.send(b"the error".to_vec()).await.unwrap();
            for index in 0..PIECES {
                tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    stdout.send(vec![index as u8; PIECE]),
                )
                .await
                .expect("proxd stopped reading the output")
                .unwrap();
            }
            drop((stdout, stderr));
            guest_exit(active_execs, exec_id, 3, 0).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!(report.exit_code, Some(3));
        assert_eq!(report.stderr.as_deref(), Some(&b"the error"[..]));
        assert_eq!(report.stderr_left_out, Some(0));
        let stdout = report.stdout.unwrap();
        assert_eq!(stdout.len(), EXEC_OUTPUT_LIMIT - b"the error".len());
        assert_eq!(
            report.stdout_left_out,
            Some((PIECES * PIECE - stdout.len()) as u64)
        );
        let all: Vec<u8> = (0..PIECES).flat_map(|i| vec![i as u8; PIECE]).collect();
        // Not assert_eq: a failure would print megabytes.
        assert!(all.ends_with(&stdout), "the end of stdout is what stays");
    }

    /// Under the limit nothing changes, and the report says that it is whole;
    /// a stream nobody asked for has no bytes and no count.
    #[tokio::test]
    async fn output_under_the_limit_is_whole_and_an_uncaptured_stream_has_no_count() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let mut command = sleep_exec(std::time::Duration::ZERO);
        command.capture_stderr = false;
        let exec = host.exec_in(rig.pass, rig.sandbox_id, command, ExecStop::new());
        let guest_rx = &mut rig.guest_rx;
        let active_execs = &rig.active_execs;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            let (stdout, stderr) = output_senders(active_execs, exec_id).await;
            stdout.send(b"one ".to_vec()).await.unwrap();
            stderr.send(b"nobody asked".to_vec()).await.unwrap();
            stdout.send(b"two".to_vec()).await.unwrap();
            drop((stdout, stderr));
            guest_exit(active_execs, exec_id, 0, 0).await;
        };
        let (report, ()) = tokio::join!(exec, guest);
        let report = report.unwrap();
        assert_eq!(report.stdout.as_deref(), Some(&b"one two"[..]));
        assert_eq!(report.stdout_left_out, Some(0));
        assert_eq!(report.stderr, None);
        assert_eq!(report.stderr_left_out, None);
    }

    /// The limit leaves room for everything else in the answer: a report with
    /// the output at the limit and every number at its largest fits one frame.
    #[test]
    fn the_largest_exec_answer_fits_one_frame() {
        use prost::Message;
        let report = ExecutionReport {
            exit_code: Some(-1),
            termination: Some(TerminationReason::WallClockExceeded),
            stdout: Some(vec![b'o'; EXEC_OUTPUT_LIMIT / 2]),
            stdout_left_out: Some(u64::MAX),
            stderr: Some(vec![b'e'; EXEC_OUTPUT_LIMIT - EXEC_OUTPUT_LIMIT / 2]),
            stderr_left_out: Some(u64::MAX),
            wall_time_elapsed: std::time::Duration::MAX,
            peak_memory_bytes: u64::MAX,
        };
        let frame = ServerFrame {
            request_id: u64::MAX,
            body: Some(server_frame::Body::SandboxExec(ipc::SandboxExecResponse {
                report_payload: crate::codec::encode_execution_report(&report),
            })),
        };
        assert!(frame.encoded_len() <= proxenos_ipc::MAX_FRAME_BYTES);
    }

    /// A collector that failed gives an error, never empty output that the
    /// counts call whole. Without capture nothing was lost, and nothing changes.
    #[tokio::test]
    async fn output_lost_with_its_collector_is_an_error_only_when_captured() {
        async fn failed() -> Result<FinishedOutput, tokio::task::JoinError> {
            tokio::spawn(async { panic!("the collector fails") }).await
        }
        let id = SandboxId(Uuid::new_v4());
        match collected_output(id, true, failed().await) {
            Err(SandboxError::ExecOutputLost) => {}
            other => panic!("expected the lost-output error, got {other:?}"),
        }
        let uncaptured = collected_output(id, false, failed().await).unwrap();
        assert_eq!(uncaptured, FinishedOutput::default());
    }

    // ============================================================
    // owed/release-readiness/t13/03: the caller's stop. The dispatch door
    // cancels it when its client is gone; the exec is stopped like a
    // timed-out one and its row says `client_disconnected`.
    // ============================================================

    use crate::exec::ExecStopCause;

    fn stopped_row() -> Vec<(String, String)> {
        vec![("sandbox.exec_failed".into(), "client_disconnected".into())]
    }

    fn assert_stopped(result: Result<ExecutionReport, SandboxError>) {
        match result {
            Err(SandboxError::Backend(msg)) => assert_eq!(msg, STOPPED_DETAIL),
            other => panic!("expected the stopped error, got {other:?}"),
        }
    }

    /// A stop mid-exec on a guest that never answers: SIGTERM then SIGKILL
    /// to THIS exec (never `exec_id = 0`), released after the two graces,
    /// one `client_disconnected` row, the routing slot gone.
    #[tokio::test]
    async fn a_stop_mid_exec_signals_that_exec_and_writes_one_row() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let stop = ExecStop::new();
        let begun = std::time::Instant::now();
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            stop.clone(),
        );
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            stop.stop(ExecStopCause::ClientDisconnected);
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 15));
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 9));
        };
        let (result, ()) = tokio::join!(exec, guest);
        assert_stopped(result);
        assert!(stop.ended(), "the stop ended this exec");
        assert!(begun.elapsed() >= 2 * EXEC_STOP_GRACE);
        assert!(rig.active_execs.lock().await.is_empty(), "slot released");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, stopped_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "exit not observed: no exit frame after SIGTERM and SIGKILL; \
             the exec may still be running"
        );
    }

    /// Ordering 1 of 2: the exit frame lands just AFTER the stop (the
    /// guest answers the SIGTERM). The stop won: one `client_disconnected`
    /// row naming the observed exit, no SIGKILL.
    #[tokio::test]
    async fn an_exit_just_after_the_stop_is_still_client_disconnected() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let stop = ExecStop::new();
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            stop.clone(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            stop.stop(ExecStopCause::ClientDisconnected);
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 15));
            guest_exit(&active_execs, exec_id, -1, 15).await;
        };
        let (result, ()) = tokio::join!(exec, guest);
        assert_stopped(result);
        assert!(rig.guest_rx.try_recv().is_err(), "no SIGKILL after an exit");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, stopped_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "exit observed: exit_code=-1 signal=15"
        );
    }

    /// Ordering 2 of 2: the exit frame is already there when the stop
    /// fires. The exit wins: a normal completion, no signal sent.
    #[tokio::test]
    async fn an_exit_already_there_wins_over_the_stop() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let stop = ExecStop::new();
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            stop.clone(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            guest_exit(&active_execs, exec_id, 0, 0).await;
            stop.stop(ExecStopCause::ClientDisconnected);
        };
        let (result, ()) = tokio::join!(exec, guest);
        let report = result.unwrap();
        assert_eq!((report.exit_code, report.termination), (Some(0), None));
        assert!(!stop.ended(), "the exec finished on its own");
        assert!(rig.guest_rx.try_recv().is_err(), "no signal was sent");
        assert_eq!(
            exec_outcome_rows(&rig.th.pool).await,
            vec![("sandbox.exec_completed".to_string(), String::new())]
        );
    }

    /// A stop already cancelled before the send never starts the command:
    /// no request reaches the guest, the slot is gone, and the row says
    /// the command never started.
    #[tokio::test]
    async fn a_stop_before_the_send_never_starts_the_command() {
        let mut rig = exec_rig(64).await;
        let stop = ExecStop::new();
        stop.stop(ExecStopCause::ClientDisconnected);
        let result = rig
            .th
            .host
            .exec_in(
                rig.pass,
                rig.sandbox_id,
                sleep_exec(std::time::Duration::from_secs(5)),
                stop.clone(),
            )
            .await;
        assert_stopped(result);
        assert!(stop.ended(), "the stop ended this exec");
        assert!(rig.guest_rx.try_recv().is_err(), "no request was sent");
        assert!(rig.active_execs.lock().await.is_empty(), "slot released");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, stopped_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "exec_request not sent: the command never started"
        );
    }

    /// A stop that fires while the request's send is parked on a full queue
    /// cancels the send: the request is never enqueued, the slot is gone,
    /// and the row says the command never started.
    #[tokio::test]
    async fn a_stop_during_a_parked_send_never_starts_the_command() {
        let mut rig = exec_rig(1).await;
        let outgoing = rig.th.host.live_control_channels.read().await[&rig.sandbox_id]
            .outgoing
            .clone();
        outgoing
            .send(SandboxControlFrame { body: None })
            .await
            .unwrap();
        let stop = ExecStop::new();
        let exec = rig.th.host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::ZERO),
            stop.clone(),
        );
        let fire = async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            stop.stop(ExecStopCause::ClientDisconnected);
        };
        let (result, ()) = tokio::join!(exec, fire);
        assert_stopped(result);
        assert!(matches!(
            rig.guest_rx.try_recv(),
            Ok(SandboxControlFrame { body: None })
        ));
        assert!(
            rig.guest_rx.try_recv().is_err(),
            "the request was never enqueued"
        );
        assert!(rig.active_execs.lock().await.is_empty(), "slot released");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, stopped_row());
        assert_eq!(
            exec_failed_detail(&rig.th.pool).await,
            "exec_request not sent: the command never started"
        );
    }

    /// The row names the stop's cause: a shutdown is not a disconnect, and
    /// the first cause wins over a later one.
    #[tokio::test]
    async fn the_row_names_the_stops_first_cause() {
        let rig = exec_rig(64).await;
        let stop = ExecStop::new();
        stop.stop(ExecStopCause::DaemonShutdown);
        stop.stop(ExecStopCause::ClientDisconnected);
        let result = rig
            .th
            .host
            .exec_in(
                rig.pass,
                rig.sandbox_id,
                sleep_exec(std::time::Duration::from_secs(5)),
                stop,
            )
            .await;
        assert_stopped(result);
        assert_eq!(
            exec_outcome_rows(&rig.th.pool).await,
            vec![(
                "sandbox.exec_failed".to_string(),
                "daemon_shutdown".to_string()
            )]
        );
    }

    /// A deadline that fired first keeps its outcome when the stop fires
    /// during the wall clock's own stop: `WallClockExceeded`, `wall_clock`.
    #[tokio::test]
    async fn a_stop_during_the_wall_clock_stop_keeps_wall_clock() {
        let mut rig = exec_rig(64).await;
        let host = &rig.th.host;
        let stop = ExecStop::new();
        let exec = host.exec_in(
            rig.pass,
            rig.sandbox_id,
            sleep_exec(std::time::Duration::from_millis(100)),
            stop.clone(),
        );
        let active_execs = rig.active_execs.clone();
        let guest_rx = &mut rig.guest_rx;
        let guest = async {
            let (exec_id, _) = recv_exec_request(guest_rx).await;
            assert_eq!(recv_signal(guest_rx).await, (exec_id, 15));
            stop.stop(ExecStopCause::ClientDisconnected);
            guest_exit(&active_execs, exec_id, -1, 15).await;
        };
        let (result, ()) = tokio::join!(exec, guest);
        assert_eq!(
            result.unwrap().termination,
            Some(TerminationReason::WallClockExceeded)
        );
        assert!(!stop.ended(), "the wall clock ended this exec");
        assert_eq!(exec_outcome_rows(&rig.th.pool).await, wall_clock_row());
    }
}
