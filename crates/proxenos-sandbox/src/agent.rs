// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox SSH-agent channel. The listener supplies attribution and
//! lifetime; the daemon supplies protocol handling and authorization.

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

/// Daemon-injected local agent service. No private key crosses this seam.
pub trait AgentConnectionSink: Send + Sync {
    /// Whether an upstream socket has been configured. It may become
    /// unreachable later; that is a per-request refusal, never a fallback.
    fn available(&self) -> bool;

    /// Open the channel after the sandbox's database row has been stored.
    /// The create path checked this presence capability for the launching
    /// session; the daemon checks it again for every request.
    fn open(&self, scope: AgentScope) -> AgentChannelHandle;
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// Capture actual events on the listener future, including their level and
    /// sandbox attribution. A returned bool cannot prove that a WARN was logged.
    #[derive(Default)]
    struct RefusalEvents(std::sync::Mutex<Vec<(tracing::Level, String)>>);

    impl tracing::Subscriber for RefusalEvents {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target() == module_path!().strip_suffix("::tests").unwrap()
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            #[derive(Default)]
            struct SandboxField(String);
            impl tracing::field::Visit for SandboxField {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "sandbox_id" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut sandbox = SandboxField::default();
            event.record(&mut sandbox);
            self.0
                .lock()
                .unwrap()
                .push((*event.metadata().level(), sandbox.0));
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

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
        let events = Arc::new(RefusalEvents::default());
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
            *events.0.lock().unwrap(),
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
            *events.0.lock().unwrap(),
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
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        use std::os::fd::AsRawFd as _;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::time::{Duration, timeout};

        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping agent descriptor exhaustion: needs nextest process isolation");
            return;
        }
        struct RestoreLimit(Rlimit);
        impl Drop for RestoreLimit {
            fn drop(&mut self) {
                setrlimit(Resource::Nofile, self.0).expect("restore descriptor limit");
            }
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
        let original = getrlimit(Resource::Nofile);
        let restore = RestoreLimit(original);
        let probe = std::fs::File::open("/dev/null").unwrap();
        let ceiling = (probe.as_raw_fd() as u64 + 8).min(original.current.unwrap_or(u64::MAX));
        drop(probe);
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(ceiling),
                maximum: original.maximum,
            },
        )
        .unwrap();
        let mut hogs = Vec::new();
        loop {
            assert!(
                hogs.len() < 4096,
                "lowered descriptor limit must be exhaustible"
            );
            match std::fs::File::open("/dev/null") {
                Ok(file) => hogs.push(file),
                Err(error) => {
                    assert_eq!(
                        error.raw_os_error(),
                        Some(rustix::io::Errno::MFILE.raw_os_error())
                    );
                    break;
                }
            }
        }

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
