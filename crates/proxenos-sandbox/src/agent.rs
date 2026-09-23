// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox SSH-agent channel. The listener supplies attribution and
//! lifetime; the daemon supplies protocol handling and authorization.

use crate::SandboxError;
use proxenos_types::{CapabilityId, SandboxId, SessionId};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::{CancellationToken, DropGuard};

/// Name inside the private sandbox control directory.
pub const AGENT_SOCKET_FILENAME: &str = "agent.sock";
/// The only agent socket path the Linux backend injects into its guest.
pub const AGENT_GUEST_SOCKET: &str = "/run/proxenos/agent.sock";
/// The agent channel's one well-known number on the VM tiers (gortyn/3.3):
/// the AVF per-VM vsock port and the Firecracker mux port the daemon
/// listens on, dialled by the in-guest relay
/// (`proxenos-agent-entrypoint`'s `AGENT_VSOCK_PORT`, the guest half of
/// the same constant). One number on both tiers so the guest ABI stays
/// constants-only — no port on the wire, no new cmdline token. AVF
/// leaves 52003–52006 unallocated: those are the Firecracker 9p share
/// plane's numbers, and a uniform value beats a per-tier one the guest
/// could not verify.
pub const AGENT_PORT: u32 = 52007;

/// How many connections the daemon's agent broker DRIVES per sandbox at
/// once (`AgentBroker::open`'s serving loop) …
pub const AGENT_DRIVEN_LIMIT: usize = 32;
/// … and how many more its queue holds ahead of them
/// ([`AgentChannelHandle::push`] is a `try_send`: the next one is refused,
/// the guest reads EOF). A sandbox holding all 64 idle wedges its OWN door
/// only (gortyn/3.2 S9). The AVF transport's accept backlog on the agent
/// port is the queue's depth (`NativeMacOsVmBackend::listener_backlog`): the
/// transport holds at most what the queue can take.
pub const AGENT_QUEUE_DEPTH: usize = 32;

/// Byte stream accepted by a sandbox's agent listener.
pub trait AgentDuplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> AgentDuplex for T {}
/// Transport-independent accepted stream.
pub type BoxedAgentStream = Box<dyn AgentDuplex>;

/// Attribution established by sandbox creation, never by agent-protocol bytes.
#[derive(Debug, Clone, Copy)]
pub struct AgentScope {
    /// The sandbox whose listener accepted this connection.
    pub sandbox: SandboxId,
    /// The session that launched the sandbox.
    pub session: SessionId,
    /// The checked engine-plane presence capability.
    pub capability: CapabilityId,
}

/// Listener-owned handle. Dropping its last clone cancels every accepted
/// connection too, including one blocked reading the upstream agent.
#[derive(Clone)]
pub struct AgentChannelHandle {
    sender: tokio::sync::mpsc::Sender<BoxedAgentStream>,
    _lifetime: Arc<DropGuard>,
}

impl AgentChannelHandle {
    /// Couple the listener's lifetime to the daemon's serving tasks.
    pub fn new(
        sender: tokio::sync::mpsc::Sender<BoxedAgentStream>,
        stop: CancellationToken,
    ) -> Self {
        Self {
            sender,
            _lifetime: Arc::new(stop.drop_guard()),
        }
    }

    /// Queue one connection without blocking the accept loop. A full or
    /// closed queue refuses it by dropping the stream.
    pub fn push(&self, stream: BoxedAgentStream) -> bool {
        self.sender.try_send(stream).is_ok()
    }
}

impl std::fmt::Debug for AgentChannelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentChannelHandle").finish_non_exhaustive()
    }
}

/// The forwarding half of an agent mount's attribution (gortyn/4.3), kept a
/// SIBLING of [`AgentScope`] rather than fields on it: the local tiers must
/// behave identically, and `AgentScope` stays `Copy` and byte-unchanged so
/// phase 3's door and its tests are untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentForwardScope {
    /// The key-holding seat this door forwards to, a canonical device uuid.
    pub target_device_uuid: String,
    /// The tag-29 `AgentForward` capability authorizing that target,
    /// rechecked per forwarded request.
    pub capability: CapabilityId,
    /// The launching recipe's content hash — the slot a sandbox door always
    /// sends, so the key-holding seat can attribute the request.
    pub recipe_content_hash: String,
}

/// The create-time refusal for an agent mount the daemon cannot serve. ONE
/// place for both texts, because which one is right depends on the mount and
/// no backend knows what `[mesh]` or `ssh_agent_socket` are; the backends
/// select on the mount's forward target and add no logic of their own. Used
/// when there is no sink at all as well as when a sink says unavailable.
pub fn agent_unavailable_refusal(forward_target: Option<&str>) -> &'static str {
    match forward_target {
        None => "SSH-agent upstream is not configured; set ssh_agent_socket",
        Some(_) => {
            "SSH-agent forwarding is not configured on this seat \
             (no [mesh] config, or a mesh-less build)"
        }
    }
}

/// The agent channel a create has planned: the presence capability every
/// mount carries, plus the forwarding half iff the mount named a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedAgentChannel {
    /// The resolved presence capability (tag 28).
    pub capability: CapabilityId,
    /// `Some` = forward to that seat; `None` = the local upstream.
    pub forward: Option<AgentForwardScope>,
}

impl PlannedAgentChannel {
    /// `open` or `open_forward`, per the mount's forward target. ONE site for
    /// the selection so no backend can pick the wrong door: the three tiers
    /// differ in their listener plumbing, never in this.
    pub fn open_on(&self, sink: &dyn AgentConnectionSink, scope: AgentScope) -> AgentChannelHandle {
        match &self.forward {
            None => sink.open(scope),
            Some(forward) => sink.open_forward(scope, forward.clone()),
        }
    }
}

/// The forwarding half of a create's agent gate: the mount's target/id pair,
/// refused typed unless both are present or both absent. `Ok(None)` is a
/// LOCAL mount — phase 3's behaviour exactly. The kernel's create door
/// refuses the mismatched pair as a `bad_request` first (gortyn/4.3 P4-34),
/// so this arm is the backends' own floor for a spec that did not come
/// through it.
pub fn plan_agent_forward(
    forward_target_device_uuid: Option<&str>,
    forward_capability_id: Option<CapabilityId>,
    recipe_content_hash: &str,
) -> Result<Option<AgentForwardScope>, SandboxError> {
    match (forward_target_device_uuid, forward_capability_id) {
        (None, None) => Ok(None),
        (Some(target_device_uuid), Some(capability)) => Ok(Some(AgentForwardScope {
            target_device_uuid: target_device_uuid.to_string(),
            capability,
            recipe_content_hash: recipe_content_hash.to_string(),
        })),
        _ => Err(SandboxError::ResourceUnavailable(
            "SSH-agent forwarding directive is not resolved".into(),
        )),
    }
}

/// The SSH-agent create gate every Unix tier runs, in its ONE order (gortyn/4.6
/// review F-98: it was three verbatim copies). `Ok(None)` = the spec asks for
/// no channel. Otherwise, each refusal before any backend work:
/// 1. `needs_control_dir` (the container tier only) and no `DaemonSocket`
///    mount — its agent socket lives in the control-directory bind; a VM
///    tier's `/run/proxenos` is its own tmpfs, so it passes `false`;
/// 2. no sink, or a sink not `available` for this mount's plane — the text
///    from [`agent_unavailable_refusal`];
/// 3. an unresolved presence capability (re-checked per REQUEST by the daemon
///    door; here it only has to exist);
/// 4. a forward half that is not a pair ([`plan_agent_forward`]).
///
/// The first agent mount is the one planned; the kernel's create door refuses
/// a duplicate directive first.
pub fn plan_agent_channel(
    spec: &crate::SandboxSpec,
    sink: Option<&dyn AgentConnectionSink>,
    needs_control_dir: bool,
) -> Result<Option<PlannedAgentChannel>, SandboxError> {
    let Some((capability, forward_target, forward_capability)) =
        spec.mounts.iter().find_map(|mount| match mount {
            crate::Mount::AgentSocket {
                capability_id,
                forward_target_device_uuid,
                forward_capability_id,
            } => Some((
                *capability_id,
                forward_target_device_uuid.as_deref(),
                *forward_capability_id,
            )),
            _ => None,
        })
    else {
        return Ok(None);
    };
    if needs_control_dir && !spec.mounts.contains(&crate::Mount::DaemonSocket) {
        return Err(SandboxError::FeatureUnsupported(
            "agent socket requires the sandbox control directory".into(),
        ));
    }
    if sink.is_none_or(|sink| !sink.available(forward_target)) {
        return Err(SandboxError::ResourceUnavailable(
            agent_unavailable_refusal(forward_target).into(),
        ));
    }
    let Some(capability) = capability else {
        return Err(SandboxError::ResourceUnavailable(
            "SSH-agent presence capability was not resolved".into(),
        ));
    };
    Ok(Some(PlannedAgentChannel {
        capability,
        forward: plan_agent_forward(
            forward_target,
            forward_capability,
            &spec.recipe_content_hash,
        )?,
    }))
}

/// Daemon-injected local agent service. No private key crosses this seam.
pub trait AgentConnectionSink: Send + Sync {
    /// Whether the daemon can serve this mount: for a LOCAL mount
    /// (`forward_target` absent), whether an upstream socket has been
    /// configured; for a FORWARDING one, whether the mesh is configured. It
    /// may become unreachable later; that is a per-request refusal, never a
    /// fallback. The refusal text belongs to
    /// [`agent_unavailable_refusal`], not to the caller.
    fn available(&self, forward_target: Option<&str>) -> bool;

    /// Open the channel after the sandbox's database row has been stored.
    /// The create path checked this presence capability for the launching
    /// session; the daemon checks it again for every request.
    fn open(&self, scope: AgentScope) -> AgentChannelHandle;

    /// Open a FORWARDING channel (gortyn/4.3). `open`'s contract plus the
    /// tag-29 capability, which the daemon rechecks per forwarded request
    /// alongside the presence one. A backend selects between the two on the
    /// mount's forward target; the selection carries no policy.
    fn open_forward(&self, scope: AgentScope, forward: AgentForwardScope) -> AgentChannelHandle;
}

#[cfg(unix)]
#[cfg_attr(
    not(target_os = "linux"),
    allow(
        dead_code,
        reason = "Linux production listener; Unix tests exercise real accept faults"
    )
)]
/// Per-sandbox SSH-agent accept loop (gortyn/3.2). Each accepted
/// connection on the sandbox's `agent.sock` is pushed through the daemon's
/// `AgentChannelHandle`, which attributes it by THIS listener — the
/// `AgentScope` was fixed at create; no handshake, no peer credential (the
/// inference listener's reasoning, on UDS). The loop owns the handle;
/// `destroy()` aborts the task, dropping the handle, and the daemon-side
/// serve tasks for this sandbox drain.
///
/// A refused push — the daemon's queue for this sandbox is full (the
/// sandbox holds its own door's whole connection budget: the daemon serves
/// a bounded number of connections and queues a bounded number more) or
/// the daemon side is gone at shutdown — drops the stream, so the guest
/// reads EOF at once instead of hanging on a socket nobody serves.
/// gortyn/3.2 S9: the FIRST refusal per listener is a WARN naming the
/// sandbox (the operator-visible trace of a wedged door; self-DoS only —
/// no other sandbox and no other plane is affected), later ones `debug`,
/// the inference twin's level. No audit row: no connection id exists
/// before accept-into-serve. Transient accept faults preserve the listener
/// and all held clients; the shared IPC reserve/backoff handles exhaustion.
pub(crate) async fn run_uds_agent_listener_loop(
    listener: tokio::net::UnixListener,
    handle: crate::agent::AgentChannelHandle,
    sandbox_id: SandboxId,
) {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    let mut warned = false;
    loop {
        let (stream, _addr) = match accepting.accept(&listener).await {
            Ok(x) => x,
            Err(error) => {
                tracing::warn!(%error, %sandbox_id, "agent listener closed");
                return;
            }
        };
        if !handle.push(Box::new(stream)) {
            if warned {
                tracing::debug!(
                    %sandbox_id,
                    "agent connection refused again (queue full or door closed); dropped"
                );
            } else {
                warned = true;
                tracing::warn!(
                    %sandbox_id,
                    "agent connection refused: the daemon's agent queue for this sandbox \
                     is full (the sandbox holds its own door's whole connection budget) \
                     or the door is closed; the connection is dropped and the guest \
                     reads EOF. Later refusals on this listener log at debug"
                );
            }
        }
    }
}

/// gortyn/4.3 (P4-33): the two pieces of create-gate logic all three
/// backends share, pinned where EVERY lane runs them — the Windows and
/// no-mesh lanes included, neither of which compiles a Unix backend.
#[cfg(test)]
mod forwarding_tests {
    use super::*;
    use uuid::Uuid;

    const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    /// One text per case, and the local one is byte-unchanged from phase 3 —
    /// a forwarding mount must never be told to set `ssh_agent_socket`, which
    /// is not the key it is missing.
    #[test]
    fn the_unavailable_refusal_names_the_missing_key_per_case() {
        assert_eq!(
            agent_unavailable_refusal(None),
            "SSH-agent upstream is not configured; set ssh_agent_socket"
        );
        let forwarding = agent_unavailable_refusal(Some(TARGET));
        assert!(
            forwarding.contains("no [mesh] config"),
            "a forwarding refusal names the mesh: {forwarding}"
        );
        assert!(
            !forwarding.contains("ssh_agent_socket"),
            "a forwarding refusal must not name the upstream key: {forwarding}"
        );
        // It also never names the target, which would put a seat uuid into a
        // refusal every local caller can read.
        assert!(!forwarding.contains(TARGET), "{forwarding}");
    }

    /// Fields 2 and 3 are present together or the directive is unresolved —
    /// BOTH orders, because a one-sided check passes one of them.
    #[test]
    fn the_forward_pair_is_together_or_unresolved_in_both_orders() {
        let capability = proxenos_types::CapabilityId(Uuid::new_v4());

        assert_eq!(
            plan_agent_forward(None, None, "hash").expect("a local mount is fine"),
            None,
            "neither field ⇒ the local upstream"
        );
        assert_eq!(
            plan_agent_forward(Some(TARGET), Some(capability), "hash").expect("both present"),
            Some(AgentForwardScope {
                target_device_uuid: TARGET.into(),
                capability,
                recipe_content_hash: "hash".into(),
            })
        );
        for (label, target, id) in [
            ("a target with no capability", Some(TARGET), None),
            ("a capability with no target", None, Some(capability)),
        ] {
            let err = plan_agent_forward(target, id, "hash")
                .expect_err(&format!("{label} must not resolve"));
            assert!(
                matches!(&err, SandboxError::ResourceUnavailable(m)
                         if m.contains("forwarding directive is not resolved")),
                "{label}: {err:?}"
            );
        }
    }

    /// gortyn/4.6 review F-98: the ONE create gate every Unix tier runs —
    /// each refusal, in its order, and both admissions. Pure over the spec
    /// and a stub sink, so it runs on every lane (the backends' own gate
    /// tests are per-platform).
    #[test]
    fn plan_agent_channel_refuses_in_order_and_plans_both_planes() {
        struct Sink(bool);
        impl AgentConnectionSink for Sink {
            fn available(&self, _forward_target: Option<&str>) -> bool {
                self.0
            }
            fn open(&self, _scope: AgentScope) -> AgentChannelHandle {
                unreachable!("the gate never opens")
            }
            fn open_forward(&self, _: AgentScope, _: AgentForwardScope) -> AgentChannelHandle {
                unreachable!("the gate never opens")
            }
        }
        let spec = |mounts: Vec<crate::Mount>| crate::SandboxSpec {
            kind_requested: crate::SandboxKindRequest::Native,
            limits: crate::ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 500,
                pids_max: Some(64),
                wall_time: std::time::Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts,
            env: vec![],
            networking: crate::NetworkingMode::None,
            wasm_module: None,
            wasi_features: crate::spec::WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "gate".into(),
            recipe_content_hash: "hash".into(),
            name_hint: "gate".into(),
        };
        let presence = proxenos_types::CapabilityId(Uuid::new_v4());
        let forward_cap = proxenos_types::CapabilityId(Uuid::new_v4());
        let agent = |capability, target: Option<&str>, forward| crate::Mount::AgentSocket {
            capability_id: capability,
            forward_target_device_uuid: target.map(str::to_owned),
            forward_capability_id: forward,
        };
        let up = Sink(true);
        let down = Sink(false);
        let refusal = |result: Result<Option<PlannedAgentChannel>, SandboxError>| match result {
            Err(SandboxError::FeatureUnsupported(m) | SandboxError::ResourceUnavailable(m)) => m,
            other => panic!("expected a typed refusal, got {other:?}"),
        };

        // No agent mount: nothing planned, whatever else is missing.
        assert_eq!(plan_agent_channel(&spec(vec![]), None, true).unwrap(), None);

        let local = agent(Some(presence), None, None);
        // 1. The container tier's control-directory precondition comes first
        //    — before even a missing sink.
        assert_eq!(
            refusal(plan_agent_channel(&spec(vec![local.clone()]), None, true)),
            "agent socket requires the sandbox control directory"
        );
        // ...and a VM tier has none.
        assert_eq!(
            refusal(plan_agent_channel(&spec(vec![local.clone()]), None, false)),
            agent_unavailable_refusal(None)
        );
        let with_dir = |m: crate::Mount| spec(vec![crate::Mount::DaemonSocket, m]);
        // 2. No sink, or a sink unavailable for this mount's plane.
        assert_eq!(
            refusal(plan_agent_channel(&with_dir(local.clone()), None, true)),
            agent_unavailable_refusal(None)
        );
        assert_eq!(
            refusal(plan_agent_channel(
                &with_dir(agent(Some(presence), Some(TARGET), Some(forward_cap))),
                Some(&down),
                true
            )),
            agent_unavailable_refusal(Some(TARGET))
        );
        // 3. The presence capability must be resolved — checked after the sink.
        assert_eq!(
            refusal(plan_agent_channel(
                &with_dir(agent(None, None, None)),
                Some(&down),
                true
            )),
            agent_unavailable_refusal(None)
        );
        assert_eq!(
            refusal(plan_agent_channel(
                &with_dir(agent(None, None, None)),
                Some(&up),
                true
            )),
            "SSH-agent presence capability was not resolved"
        );
        // 4. The forward half is a pair.
        assert!(
            refusal(plan_agent_channel(
                &with_dir(agent(Some(presence), Some(TARGET), None)),
                Some(&up),
                true
            ))
            .contains("forwarding directive is not resolved")
        );
        // Both planes plan.
        assert_eq!(
            plan_agent_channel(&with_dir(local), Some(&up), true).unwrap(),
            Some(PlannedAgentChannel {
                capability: presence,
                forward: None
            })
        );
        assert_eq!(
            plan_agent_channel(
                &spec(vec![agent(Some(presence), Some(TARGET), Some(forward_cap))]),
                Some(&up),
                false
            )
            .unwrap(),
            Some(PlannedAgentChannel {
                capability: presence,
                forward: Some(AgentForwardScope {
                    target_device_uuid: TARGET.into(),
                    capability: forward_cap,
                    recipe_content_hash: "hash".into(),
                })
            })
        );
    }

    /// The selection is the only thing a backend contributes, so it is pinned
    /// on its own: the mount's `forward` decides which door opens.
    #[tokio::test]
    async fn open_on_selects_the_door_from_the_mounts_forward_half() {
        struct Recorder {
            local: std::sync::Mutex<Vec<AgentScope>>,
            forward: std::sync::Mutex<Vec<AgentForwardScope>>,
        }
        fn handle() -> AgentChannelHandle {
            let (tx, _rx) = tokio::sync::mpsc::channel(1);
            AgentChannelHandle::new(tx, CancellationToken::new())
        }
        impl AgentConnectionSink for Recorder {
            fn available(&self, _forward_target: Option<&str>) -> bool {
                true
            }
            fn open(&self, scope: AgentScope) -> AgentChannelHandle {
                self.local.lock().unwrap().push(scope);
                handle()
            }
            fn open_forward(
                &self,
                _scope: AgentScope,
                forward: AgentForwardScope,
            ) -> AgentChannelHandle {
                self.forward.lock().unwrap().push(forward);
                handle()
            }
        }

        let sink = Recorder {
            local: std::sync::Mutex::new(Vec::new()),
            forward: std::sync::Mutex::new(Vec::new()),
        };
        let capability = proxenos_types::CapabilityId(Uuid::new_v4());
        let scope = AgentScope {
            sandbox: SandboxId(Uuid::new_v4()),
            session: proxenos_types::SessionId(Uuid::new_v4()),
            capability,
        };
        let forward = AgentForwardScope {
            target_device_uuid: TARGET.into(),
            capability: proxenos_types::CapabilityId(Uuid::new_v4()),
            recipe_content_hash: "hash".into(),
        };

        PlannedAgentChannel {
            capability,
            forward: None,
        }
        .open_on(&sink, scope);
        assert_eq!(sink.local.lock().unwrap().len(), 1);
        assert!(sink.forward.lock().unwrap().is_empty());

        PlannedAgentChannel {
            capability,
            forward: Some(forward.clone()),
        }
        .open_on(&sink, scope);
        assert_eq!(
            sink.local.lock().unwrap().len(),
            1,
            "a forwarding channel must not open the local door"
        );
        assert_eq!(*sink.forward.lock().unwrap(), vec![forward]);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// gortyn/3.2 S9: the agent accept loop DROPS a refused connection and
    /// keeps accepting. With a one-slot queue nobody drains, the first
    /// connection is queued (and stays open — no EOF), later ones are
    /// refused and read EOF at once; with the daemon side gone (receiver
    /// dropped) every connection reads EOF. Both loops remain alive. Each
    /// listener emits one WARN, then DEBUG on a repeated refusal: capture
    /// the actual events, so removing either log call cannot stay green.
    #[tokio::test]
    async fn agent_listener_drops_a_refused_connection_and_keeps_accepting() {
        use tokio::io::AsyncReadExt as _;
        use tracing::instrument::WithSubscriber as _;
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let temp = tempfile::tempdir().unwrap();
        let read_eof = |mut client: tokio::net::UnixStream| async move {
            let mut byte = [0u8; 1];
            tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut byte))
                .await
                .expect("a refused connection closes promptly")
                .unwrap()
        };

        // Full queue: one slot, never drained.
        let dir = temp.path().join("full");
        let path = dir.join(crate::agent::AGENT_SOCKET_FILENAME);
        let listener = {
            std::fs::create_dir_all(&dir).unwrap();
            tokio::net::UnixListener::bind(&path).unwrap()
        };
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        let handle = crate::agent::AgentChannelHandle::new(
            sender,
            tokio_util::sync::CancellationToken::new(),
        );
        let full_sandbox = SandboxId(Uuid::new_v4());
        let task = tokio::spawn(
            run_uds_agent_listener_loop(listener, handle, full_sandbox)
                .with_subscriber(events.clone()),
        );
        let mut queued = tokio::net::UnixStream::connect(&path).await.unwrap();
        for _ in 0..2 {
            let refused = tokio::net::UnixStream::connect(&path).await.unwrap();
            assert_eq!(
                read_eof(refused).await,
                0,
                "connections after the queued one are refused: EOF"
            );
        }
        assert_eq!(
            events.snapshot(),
            [
                (tracing::Level::WARN, full_sandbox.to_string()),
                (tracing::Level::DEBUG, full_sandbox.to_string()),
            ],
            "a full queue emits one WARN, then DEBUG, attributed to this listener"
        );
        let mut byte = [0u8; 1];
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(200),
                queued.read(&mut byte)
            )
            .await
            .is_err(),
            "the queued connection stays open (no EOF) — only the refused one dropped"
        );
        assert!(
            !task.is_finished(),
            "the loop keeps accepting after a refusal"
        );
        assert!(
            receiver.try_recv().is_ok(),
            "the first connection was delivered"
        );
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());

        // Door closed: a new listener gets its own first-refusal WARN even
        // though the previous listener already emitted its one warning.
        let dir = temp.path().join("closed");
        let path = dir.join(crate::agent::AGENT_SOCKET_FILENAME);
        let listener = {
            std::fs::create_dir_all(&dir).unwrap();
            tokio::net::UnixListener::bind(&path).unwrap()
        };
        let (sender, receiver) = tokio::sync::mpsc::channel(1);
        let handle = crate::agent::AgentChannelHandle::new(
            sender,
            tokio_util::sync::CancellationToken::new(),
        );
        drop(receiver);
        let closed_sandbox = SandboxId(Uuid::new_v4());
        let task = tokio::spawn(
            run_uds_agent_listener_loop(listener, handle, closed_sandbox)
                .with_subscriber(events.clone()),
        );
        for _ in 0..2 {
            let client = tokio::net::UnixStream::connect(&path).await.unwrap();
            assert_eq!(
                read_eof(client).await,
                0,
                "every connection is refused: EOF"
            );
        }
        assert_eq!(
            events.snapshot(),
            [
                (tracing::Level::WARN, full_sandbox.to_string()),
                (tracing::Level::DEBUG, full_sandbox.to_string()),
                (tracing::Level::WARN, closed_sandbox.to_string()),
                (tracing::Level::DEBUG, closed_sandbox.to_string()),
            ],
            "a closed door also emits exactly one WARN per listener, then DEBUG"
        );
        assert!(!task.is_finished(), "the loop is still alive");
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// nextest isolates each test in its own process. Only that lane may
    /// squeeze RLIMIT_NOFILE; the limit is restored even if an assertion fails.
    /// The listener has a held client and two queued peers before exhaustion:
    /// its reserve admits the first, its backoff preserves the held client,
    /// and one freed slot admits the second without rebuilding the listener.
    #[tokio::test]
    async fn agent_listener_recovers_descriptor_exhaustion_without_cancelling_held_clients() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::time::{Duration, timeout};

        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping agent descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let path = temp.path().join("agent.sock");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let stop = CancellationToken::new();
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        let handle = AgentChannelHandle::new(sender, stop.clone());
        let task = tokio::spawn(run_uds_agent_listener_loop(
            listener,
            handle,
            SandboxId(Uuid::new_v4()),
        ));
        let mut held_client = tokio::net::UnixStream::connect(&path).await.unwrap();
        let mut held_server = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .expect("held client accepted before exhaustion");
        let held_stop = stop.clone();
        let held_task = tokio::spawn(async move {
            let mut byte = [0u8; 1];
            loop {
                tokio::select! {
                    biased;
                    _ = held_stop.cancelled() => return,
                    n = held_server.read(&mut byte) => {
                        if n.unwrap() == 0 { return; }
                        held_server.write_all(&byte).await.unwrap();
                    }
                }
            }
        });

        // Synchronous connects do not yield this single-threaded runtime to
        // the listener. These peers are queued before the descriptor squeeze.
        let _first_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let _second_queued = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let (mut hogs, restore) = crate::test_support::exhaust_descriptors();

        let first = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("the reserve admits the first queued peer at exhaustion")
            .expect("transient accept failure must not close the listener's queue");
        assert!(
            std::fs::File::open("/dev/null").is_err(),
            "the reserve is now spent"
        );
        assert!(
            timeout(Duration::from_millis(250), receiver.recv())
                .await
                .is_err(),
            "the second peer must wait while the reserve cannot reopen"
        );
        assert!(
            !task.is_finished(),
            "exhaustion must not terminate the accept loop"
        );
        assert!(
            !stop.is_cancelled(),
            "exhaustion must not cancel already accepted clients"
        );
        timeout(Duration::from_secs(5), async {
            held_client.write_all(b"h").await.unwrap();
            let mut byte = [0u8; 1];
            held_client.read_exact(&mut byte).await.unwrap();
            assert_eq!(&byte, b"h", "held client remains served during exhaustion");
        })
        .await
        .expect("held client still responds while acceptance backs off");

        drop(hogs.pop().expect("at least one descriptor was consumed"));
        let second = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("one free descriptor recovers the queued peer")
            .expect("the same listener remains open");
        drop(hogs);
        drop(restore);
        let mut fresh = tokio::net::UnixStream::connect(&path).await.unwrap();
        let mut fresh_server = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .unwrap()
            .expect("fresh connection accepted after recovery");
        fresh.write_all(b"f").await.unwrap();
        let mut byte = [0u8; 1];
        timeout(Duration::from_secs(5), fresh_server.read_exact(&mut byte))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&byte, b"f");
        assert!(!stop.is_cancelled());
        drop((first, second));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(
            stop.is_cancelled(),
            "real listener teardown still cancels held clients"
        );
        timeout(Duration::from_secs(5), held_task)
            .await
            .unwrap()
            .unwrap();
    }
}
