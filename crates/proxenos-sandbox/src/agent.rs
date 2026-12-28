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
    /// differ in their listener plumbing, never in this. The refusal notice
    /// goes to the LOCAL door only (gortyn/6.2): a forwarding mount's
    /// refusals are the key-holding seat's or the path's, and its door writes
    /// no notice, so the backend's handle is simply dropped there.
    pub fn open_on(
        &self,
        sink: &dyn AgentConnectionSink,
        scope: AgentScope,
        notice: RefusalNotice,
    ) -> AgentChannelHandle {
        match &self.forward {
            None => sink.open(scope, notice),
            Some(forward) => sink.open_forward(scope, forward.clone()),
        }
    }
}

/// The refusal notice's name inside a sandbox's `/run/proxenos` (gortyn/6.2,
/// P6-8 to P6-10). The container tier's control directory holds it on the
/// host, bound read-only at `/run/proxenos`; a VM guest's entrypoint writes it
/// onto its own tmpfs from a tag-18 frame.
pub const AGENT_REFUSAL_FILENAME: &str = "agent-refusal";

/// Where the local agent door publishes ONE sandbox's refusal notice
/// (gortyn/6.2). Built by the sandbox's backend at create — the one party that
/// knows the tier — and handed to the daemon's door beside the [`AgentScope`]
/// ([`AgentConnectionSink::open`]), so the door needs no path, registry or
/// backend handle of its own and `AgentScope` stays `Copy` and byte-unchanged.
/// Every clone is the same sandbox's notice; no two sandboxes share one.
///
/// The door calls [`Self::publish_with`] on every refusal BEFORE answering it
/// (the PRD's flow, step 9; Q07). The file keeps one line per (key, reason), the
/// newest first (`RefusalHistory`; `future/0214`), and content byte-identical
/// to what is already published — `at=` included — is coalesced, not
/// rewritten (P6-8).
#[derive(Clone)]
pub struct RefusalNotice(Arc<NoticeTarget>);

/// The first token of every line of the SSH refusal notice. It versions the
/// GRAMMAR of a line; a gloss is UI copy and is re-worded without it.
pub const AGENT_NOTICE_VERSION: &str = "proxenos-agent-refusal/1";

/// How many of the keys a grant covers get lines of their own in one sandbox's
/// notice. A later one uses the shared lines, so no key's line is ever pushed
/// out to make room.
pub const AGENT_NOTICE_KEYS: usize = 16;

/// A key fingerprint's length: `SHA256:` and 43 characters of base64.
const KEY_FINGERPRINT_LEN: usize = "SHA256:".len() + 43;

/// The longest line the grammar can produce, newline included
/// (`proxenos-daemon`'s `agent/notice.rs` builds it).
pub const AGENT_NOTICE_LINE_MAX_BYTES: usize = AGENT_NOTICE_VERSION.len()
    + " at=".len()
    + crate::egress::notice::RFC3339_SECONDS_LEN
    + " reason=".len()
    + crate::egress::notice::longest(proxenos_audit::AGENT_REQUEST_REASONS)
    + " key=".len()
    + KEY_FINGERPRINT_LEN
    + " timeout_secs=".len()
    + "4294967295".len()
    + " meaning=\"".len()
    + proxenos_audit::AGENT_REFUSAL_GLOSS_MAX_BYTES
    + "\"\n".len();

/// The largest the notice file can ever be: a line for every reason, for each
/// key that has lines of its own and once for all others together. It sizes the
/// VM guest's run-dir tmpfs ([`crate::backend`]'s `GUEST_RUN_DIR_TMPFS_BYTES`).
pub const AGENT_NOTICE_MAX_BYTES: usize = (AGENT_NOTICE_KEYS + 1)
    * proxenos_audit::AGENT_REQUEST_REASONS.len()
    * AGENT_NOTICE_LINE_MAX_BYTES;

/// One refusal's line and the place it takes in the notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusalLine {
    /// The refused key, if a grant covers it for this sandbox. `None` shares
    /// one line per reason with every other such refusal, so a sandbox that
    /// names keys of its own choice cannot grow the file.
    covered_key: Option<String>,
    reason: String,
    /// The whole line, newline included.
    line: String,
}

impl RefusalLine {
    /// A refusal for a key that a grant covers for this sandbox.
    pub fn for_covered_key(key: &str, reason: &str, line: String) -> Self {
        Self {
            covered_key: Some(key.to_owned()),
            reason: reason.to_owned(),
            line,
        }
    }

    /// Any other refusal: no key, or one that no grant covers.
    pub fn shared(reason: &str, line: String) -> Self {
        Self {
            covered_key: None,
            reason: reason.to_owned(),
            line,
        }
    }

    /// The line itself, newline included.
    pub fn as_str(&self) -> &str {
        &self.line
    }
}

/// What one sandbox's notice holds, newest first. A reader that takes only the
/// first line gets the latest refusal. Nothing removes a line but a newer one
/// for the same (key, reason): a served request changes nothing here.
#[derive(Debug, Default)]
struct RefusalHistory(Vec<RefusalLine>);

impl RefusalHistory {
    /// Put `new` first, in place of the older line for its (key, reason), and
    /// return the file's whole content.
    fn record(&mut self, mut new: RefusalLine) -> String {
        if let Some(key) = &new.covered_key {
            let own: std::collections::BTreeSet<&str> = self
                .0
                .iter()
                .filter_map(|line| line.covered_key.as_deref())
                .collect();
            if !own.contains(key.as_str()) && own.len() >= AGENT_NOTICE_KEYS {
                new.covered_key = None;
            }
        }
        self.0
            .retain(|old| old.covered_key != new.covered_key || old.reason != new.reason);
        self.0.insert(0, new);
        self.0.iter().map(|line| line.line.as_str()).collect()
    }
}

enum NoticeTarget {
    /// The container tier (P6-9; the kickoff's Q4: the file, no frame): the
    /// sandbox's control directory on the host,
    /// `<state_dir>/sandbox-sockets/<id>`, which the guest sees read-only at
    /// `/run/proxenos` — so the guest can read the notice and never write
    /// it. The lock serializes the record, the compare, the write and the
    /// rename of every publish to this sandbox.
    #[cfg(unix)]
    ControlDir {
        dir: std::path::PathBuf,
        file: std::sync::Mutex<NoticeFile>,
    },
    /// The VM tiers (P6-10; Q07): the per-sandbox latest-value slot the
    /// control channel's owner task drains as tag 18. Setting it takes no
    /// exec or PTY capacity, and repeated notices collapse to the newest
    /// content. The lock covers the record and the send.
    Slot {
        history: std::sync::Mutex<RefusalHistory>,
        sender: tokio::sync::watch::Sender<Option<Arc<str>>>,
    },
}

/// The container tier's file, as its writer knows it.
#[cfg(unix)]
#[derive(Debug, Default)]
struct NoticeFile {
    history: RefusalHistory,
    /// What the file holds, once a publish has written it.
    last: Option<String>,
}

/// The VM tiers' receiving end of a notice slot: the control channel's owner
/// task sends each newest value as a tag-18 frame
/// ([`crate::backend::control_channel::LiveControlChannel::spawn`]).
pub type NoticeSlot = tokio::sync::watch::Receiver<Option<Arc<str>>>;

/// What one [`RefusalNotice::publish`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    /// The notice now holds the new content.
    Replaced,
    /// It already held exactly these bytes, so nothing was rewritten (P6-8).
    Coalesced,
}

impl RefusalNotice {
    /// The container tier's notice: the file `agent-refusal` in `dir`, the
    /// sandbox's control directory. The directory is never created here —
    /// a sandbox whose directory is gone has no guest left to read it.
    #[cfg(unix)]
    pub fn control_dir(dir: std::path::PathBuf) -> Self {
        Self(Arc::new(NoticeTarget::ControlDir {
            dir,
            file: std::sync::Mutex::default(),
        }))
    }

    /// A VM tier's notice and the slot its control channel drains.
    pub fn slot() -> (Self, NoticeSlot) {
        let (sender, receiver) = tokio::sync::watch::channel(None);
        let target = NoticeTarget::Slot {
            history: std::sync::Mutex::default(),
            sender,
        };
        (Self(Arc::new(target)), receiver)
    }

    /// [`Self::publish_with`], for a line that is already whole.
    pub async fn publish(&self, line: RefusalLine) -> std::io::Result<Published> {
        self.publish_with(|_| Some(line)).await
    }

    /// Record a line and publish the notice file's whole content, returning once it
    /// is where the guest reads it: renamed into the control directory
    /// (container), or set in the slot (VM; the frame follows as soon as the
    /// channel's shared connection is free — a slot is not a promise of zero
    /// delay behind a frame already being written). An error leaves the
    /// previous notice in place, and it is the door's to log: the notice is
    /// legibility, never a control, so a failed write never changes an
    /// answer.
    ///
    /// `make` builds the line from its `at`, which is read here, under the lock
    /// that orders the lines: of two refusals at once, the one filed last has
    /// the later time and stands first (`future/0214`). After the host's clock
    /// steps back the order still holds, the times do not. `make` runs under
    /// that lock, so it does nothing else. On `None` nothing is recorded or
    /// written.
    pub async fn publish_with(
        &self,
        make: impl FnOnce(time::OffsetDateTime) -> Option<RefusalLine> + Send + 'static,
    ) -> std::io::Result<Published> {
        match &*self.0 {
            NoticeTarget::Slot { history, sender } => {
                let mut history = history
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let Some(line) = make(time::OffsetDateTime::now_utc()) else {
                    return Ok(Published::Coalesced);
                };
                let content: Arc<str> = history.record(line).into();
                let replaced = sender.send_if_modified(|current| {
                    if current.as_deref() == Some(&*content) {
                        false
                    } else {
                        *current = Some(content.clone());
                        true
                    }
                });
                Ok(if replaced {
                    Published::Replaced
                } else {
                    Published::Coalesced
                })
            }
            #[cfg(unix)]
            NoticeTarget::ControlDir { .. } => {
                // The blocking half owns the lock, the compare, the write and
                // the rename together: a caller cancelled mid-publish (its
                // connection torn down) cannot leave a half-published line or
                // interleave with the next writer.
                let target = Arc::clone(&self.0);
                tokio::task::spawn_blocking(move || target.write_control_dir(make))
                    .await
                    .map_err(std::io::Error::other)?
            }
        }
    }

    /// TEST SEAM (compiled only for this crate's tests and, through the
    /// `test-seams` feature, a dependent's `[dev-dependencies]` — never a
    /// release build, never a runtime knob). Hold this notice's writer: every
    /// publish to a CONTAINER notice blocks, before its staging file even
    /// exists, until the hold drops — for the pin that a refusal is not
    /// answered while its notice is still being written (P6-9). `None` for a
    /// VM slot, which has no writer to hold.
    #[cfg(all(unix, any(test, feature = "test-seams")))]
    pub fn hold_writer(&self) -> Option<NoticeWriterHold<'_>> {
        match &*self.0 {
            NoticeTarget::ControlDir { file, .. } => Some(NoticeWriterHold(
                file.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            )),
            NoticeTarget::Slot { .. } => None,
        }
    }
}

/// A held container-notice writer ([`RefusalNotice::hold_writer`]).
#[cfg(all(unix, any(test, feature = "test-seams")))]
pub struct NoticeWriterHold<'a>(
    #[allow(dead_code, reason = "held for its Drop, never read")]
    std::sync::MutexGuard<'a, NoticeFile>,
);

#[cfg(all(unix, any(test, feature = "test-seams")))]
impl std::fmt::Debug for NoticeWriterHold<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoticeWriterHold").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for RefusalNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &*self.0 {
            #[cfg(unix)]
            NoticeTarget::ControlDir { dir, .. } => f
                .debug_struct("RefusalNotice::ControlDir")
                .field("dir", dir)
                .finish_non_exhaustive(),
            NoticeTarget::Slot { .. } => f
                .debug_struct("RefusalNotice::Slot")
                .finish_non_exhaustive(),
        }
    }
}

impl NoticeTarget {
    /// The container tier's write: record `make`'s line, coalesce byte-identical
    /// content, else publish it as `agent-refusal`'s whole content through
    /// [`write_control_dir_file`], all under the one lock. A line whose write
    /// failed stays recorded, so the next publish carries it.
    #[cfg(unix)]
    fn write_control_dir(
        &self,
        make: impl FnOnce(time::OffsetDateTime) -> Option<RefusalLine>,
    ) -> std::io::Result<Published> {
        let Self::ControlDir { dir, file } = self else {
            unreachable!("only a ControlDir notice is written to a directory");
        };
        let mut file = file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(line) = make(time::OffsetDateTime::now_utc()) else {
            return Ok(Published::Coalesced);
        };
        let content = file.history.record(line);
        if file.last.as_deref() == Some(content.as_str()) {
            return Ok(Published::Coalesced);
        }
        write_control_dir_file(dir, AGENT_REFUSAL_FILENAME, &content)?;
        file.last = Some(content);
        Ok(Published::Replaced)
    }
}

/// A control-directory notice file's write, shared by the SSH notice
/// (`agent-refusal`) and the egress notice
/// ([`crate::egress::EGRESS_REFUSAL_FILENAME`]): publish `content` as
/// `dir/filename`'s whole content — staged under a fresh random sibling name
/// opened `O_CREAT | O_EXCL | O_NOFOLLOW` at 0644 (and `fchmod`ed, so the
/// daemon's umask is irrelevant), then renamed over `filename`, which
/// replaces whatever entry holds that name and never follows it. The
/// directory is never created. A failure unlinks the staged name and leaves
/// the previous file whole. The caller holds the lock that orders its
/// writes.
#[cfg(unix)]
pub(crate) fn write_control_dir_file(
    dir: &std::path::Path,
    filename: &str,
    content: &str,
) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    let staged = dir.join(format!(".{filename}.{}", uuid::Uuid::new_v4().simple()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&staged)?;
    let written = file
        .write_all(content.as_bytes())
        .and_then(|()| file.set_permissions(std::fs::Permissions::from_mode(0o644)));
    drop(file);
    if let Err(error) = written.and_then(|()| std::fs::rename(&staged, dir.join(filename))) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(())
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
    /// session; the daemon checks it again for every request. `notice` is
    /// where the door publishes this sandbox's refusals (gortyn/6.2): a
    /// SIBLING of `scope`, which stays `Copy` and byte-unchanged.
    fn open(&self, scope: AgentScope, notice: RefusalNotice) -> AgentChannelHandle;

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
/// `open` makes the stream that the broker reads: a Firecracker guest's bytes
/// come in pieces ([`crate::pieces`]), the container tier's plain.
pub(crate) async fn run_uds_agent_listener_loop(
    listener: tokio::net::UnixListener,
    handle: crate::agent::AgentChannelHandle,
    sandbox_id: SandboxId,
    open: impl Fn(tokio::net::UnixStream) -> BoxedAgentStream,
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
        if !handle.push(open(stream)) {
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
            fn open(&self, _scope: AgentScope, _: RefusalNotice) -> AgentChannelHandle {
                unreachable!("the gate never opens")
            }
            fn open_forward(&self, _: AgentScope, _: AgentForwardScope) -> AgentChannelHandle {
                unreachable!("the gate never opens")
            }
        }
        let spec = |mounts: Vec<crate::Mount>| crate::SandboxSpec {
            kind_requested: crate::SandboxKindRequest::NativeVm,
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
            recipe_id: String::new(),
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
            fn open(&self, scope: AgentScope, _: RefusalNotice) -> AgentChannelHandle {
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
        .open_on(&sink, scope, RefusalNotice::slot().0);
        assert_eq!(sink.local.lock().unwrap().len(), 1);
        assert!(sink.forward.lock().unwrap().is_empty());

        PlannedAgentChannel {
            capability,
            forward: Some(forward.clone()),
        }
        .open_on(&sink, scope, RefusalNotice::slot().0);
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

    // ============================================================
    // gortyn/6.2: the refusal notice's two targets.
    // ============================================================

    /// A refusal under the shared line of one reason: each one replaces the
    /// last, so the file's content is `line` alone.
    fn shared(line: &str) -> RefusalLine {
        RefusalLine::shared("forbidden_type", line.to_owned())
    }

    /// A refusal of `reason` for `key`, whose line names both and `n`.
    fn covered(key: &str, reason: &str, n: usize) -> RefusalLine {
        RefusalLine::for_covered_key(key, reason, format!("{n} {key} {reason}\n"))
    }

    /// `future/0214`: a decline stays readable after a later refusal of
    /// another key, of another reason for the same key, and of a key that no
    /// grant covers; the newest line is first. The same content reaches the
    /// container tier's file and the VM tiers' slot.
    #[tokio::test]
    async fn a_decline_stays_readable_after_later_refusals_on_both_targets() {
        let dir = tempfile::tempdir().unwrap();
        let file = RefusalNotice::control_dir(dir.path().to_path_buf());
        let (slot, receiver) = RefusalNotice::slot();
        let steps = [
            (
                covered("K1", "approval_declined", 1),
                "1 K1 approval_declined\n",
            ),
            (
                covered("K2", "key_not_covered", 2),
                "2 K2 key_not_covered\n1 K1 approval_declined\n",
            ),
            (
                covered("K1", "approval_timeout", 3),
                "3 K1 approval_timeout\n2 K2 key_not_covered\n1 K1 approval_declined\n",
            ),
            (
                RefusalLine::shared("key_not_covered", "4 other\n".into()),
                "4 other\n3 K1 approval_timeout\n2 K2 key_not_covered\n\
                 1 K1 approval_declined\n",
            ),
            // The same (key, reason) again: its line moves to the front.
            (
                covered("K1", "approval_declined", 5),
                "5 K1 approval_declined\n4 other\n3 K1 approval_timeout\n\
                 2 K2 key_not_covered\n",
            ),
        ];
        for (line, want) in steps {
            assert_eq!(
                file.publish(line.clone()).await.unwrap(),
                Published::Replaced
            );
            assert_eq!(slot.publish(line).await.unwrap(), Published::Replaced);
            assert_eq!(
                std::fs::read_to_string(dir.path().join(AGENT_REFUSAL_FILENAME)).unwrap(),
                want
            );
            assert_eq!(receiver.borrow().as_deref(), Some(want));
        }
    }

    /// `future/0214`: the first [`AGENT_NOTICE_KEYS`] covered keys have lines of
    /// their own for the sandbox's life. A later one uses the shared line of
    /// its reason and pushes nothing out, however often it is refused, and an
    /// earlier key still updates its own line.
    #[test]
    fn a_key_past_the_limit_uses_the_shared_line_and_removes_nothing() {
        let mut history = RefusalHistory::default();
        let mut own = String::new();
        for n in 0..AGENT_NOTICE_KEYS {
            own = history.record(covered(&format!("K{n}"), "key_not_covered", n));
        }
        assert_eq!(history.0.len(), AGENT_NOTICE_KEYS);
        for (key, n) in [("LATE1", 100), ("LATE2", 101), ("LATE1", 102)] {
            assert_eq!(
                history.record(covered(key, "key_not_covered", n)),
                format!("{n} {key} key_not_covered\n{own}")
            );
        }
        let again = history.record(covered("K0", "key_not_covered", 103));
        assert!(
            again.starts_with("103 K0 key_not_covered\n102 LATE1 key_not_covered\n"),
            "{again}"
        );
        assert_eq!(history.0.len(), AGENT_NOTICE_KEYS + 1);
        // An own key's NEW reason is a line of its own even at the limit.
        history.record(covered("K0", "approval_declined", 104));
        assert_eq!(history.0[0].covered_key.as_deref(), Some("K0"));
        assert_eq!(history.0.len(), AGENT_NOTICE_KEYS + 2);
    }

    /// [`AGENT_NOTICE_MAX_BYTES`] is the fullest file, not only a bound: every
    /// reason at the longest line, for more covered keys than have lines of
    /// their own and for no key, fills it exactly. The guest's run dir holds
    /// two copies of that size.
    #[test]
    fn the_fullest_notice_is_exactly_its_bound() {
        let mut history = RefusalHistory::default();
        let line = format!("{}\n", "x".repeat(AGENT_NOTICE_LINE_MAX_BYTES - 1));
        let mut content = String::new();
        for reason in proxenos_audit::AGENT_REQUEST_REASONS {
            for key in 0..AGENT_NOTICE_KEYS + 4 {
                history.record(RefusalLine::for_covered_key(
                    &format!("K{key}"),
                    reason,
                    line.clone(),
                ));
            }
            content = history.record(RefusalLine::shared(reason, line.clone()));
        }
        assert_eq!(content.len(), AGENT_NOTICE_MAX_BYTES);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 256,
            ..proptest::prelude::ProptestConfig::default()
        })]

        /// The property twin of the two tables above, over any sequence of
        /// refusals of 20 covered keys (more than have lines of their own) and
        /// of other ones, for every registered reason. After each one:
        /// - the newest refusal's line is first;
        /// - no other line changed, but the older one for the same place left;
        /// - a refusal of a key no grant covers changes no covered key's line;
        /// - at most [`AGENT_NOTICE_KEYS`] keys have lines of their own, and
        ///   the file stays within [`AGENT_NOTICE_MAX_BYTES`] at the longest
        ///   line.
        #[test]
        fn a_refusal_replaces_only_its_own_older_line(
            refusals in proptest::collection::vec(
                (
                    proptest::option::of(0usize..20),
                    0usize..proxenos_audit::AGENT_REQUEST_REASONS.len(),
                ),
                1..200,
            ),
        ) {
            let mut history = RefusalHistory::default();
            for (n, (key, reason)) in refusals.into_iter().enumerate() {
                let reason = proxenos_audit::AGENT_REQUEST_REASONS[reason];
                let line = format!("{n:0>width$}\n", width = AGENT_NOTICE_LINE_MAX_BYTES - 1);
                let new = match key {
                    Some(key) => RefusalLine::for_covered_key(&format!("K{key}"), reason, line.clone()),
                    None => RefusalLine::shared(reason, line.clone()),
                };
                let before = history.0.clone();
                let content = history.record(new);
                proptest::prop_assert!(content.starts_with(&line));
                proptest::prop_assert!(content.len() <= AGENT_NOTICE_MAX_BYTES);
                let first = history.0[0].clone();
                if key.is_none() {
                    proptest::prop_assert_eq!(&first.covered_key, &None);
                }
                let kept: Vec<_> = before
                    .into_iter()
                    .filter(|old| (&old.covered_key, &old.reason) != (&first.covered_key, &first.reason))
                    .collect();
                proptest::prop_assert_eq!(&history.0[1..], &kept[..]);
                let own: std::collections::BTreeSet<_> =
                    history.0.iter().filter_map(|line| line.covered_key.as_ref()).collect();
                proptest::prop_assert!(own.len() <= AGENT_NOTICE_KEYS);
            }
        }
    }

    fn inode(path: &std::path::Path) -> u64 {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::symlink_metadata(path).unwrap().ino()
    }

    fn dot_names(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with('.'))
            .collect()
    }

    /// The container tier (P6-8, P6-9): a line lands as `agent-refusal`, a
    /// regular file at 0644 with exactly those bytes; a BYTE-identical line
    /// is coalesced — not rewritten, the inode unchanged — and any other
    /// line replaces it (a rename: a new inode); a line equal to an OLDER
    /// one is still a replacement (the latest wins, never a stale memory).
    /// No staging name is ever left behind. Splices: dropping the compare
    /// (every line rewritten) or comparing against the first line ever
    /// written each turn this red.
    #[tokio::test]
    async fn a_control_dir_notice_coalesces_only_the_byte_identical_line() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let notice = RefusalNotice::control_dir(dir.path().to_path_buf());
        let file = dir.path().join(AGENT_REFUSAL_FILENAME);
        assert!(!file.exists(), "absent until the first refusal");

        let a = "proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=a\n";
        let b = "proxenos-agent-refusal/1 at=2026-09-29T17:04:32Z reason=a\n";
        assert_eq!(
            notice.publish(shared(a)).await.unwrap(),
            Published::Replaced
        );
        let first = inode(&file);
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), a);

        assert_eq!(
            notice.publish(shared(a)).await.unwrap(),
            Published::Coalesced
        );
        assert_eq!(
            inode(&file),
            first,
            "a byte-identical line is not rewritten"
        );

        assert_eq!(
            notice.publish(shared(b)).await.unwrap(),
            Published::Replaced
        );
        assert_ne!(inode(&file), first, "a changed `at=` is a new line");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), b);

        assert_eq!(
            notice.publish(shared(a)).await.unwrap(),
            Published::Replaced
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), a);
        assert!(
            dot_names(dir.path()).is_empty(),
            "{:?}",
            dot_names(dir.path())
        );
    }

    /// The writer never follows a link: a symlink planted at the notice's
    /// name is replaced by the published file (rename acts on the entry),
    /// and the link's target is untouched. And it never creates the
    /// directory: with the control directory gone the publish fails, typed,
    /// and nothing appears.
    #[tokio::test]
    async fn a_control_dir_notice_never_follows_a_link_or_creates_its_directory() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("control");
        std::fs::create_dir(&dir).unwrap();
        let victim = parent.path().join("victim");
        std::fs::write(&victim, b"precious").unwrap();
        std::os::unix::fs::symlink(&victim, dir.join(AGENT_REFUSAL_FILENAME)).unwrap();

        let notice = RefusalNotice::control_dir(dir.clone());
        notice.publish(shared("line\n")).await.unwrap();
        let meta = std::fs::symlink_metadata(dir.join(AGENT_REFUSAL_FILENAME)).unwrap();
        assert!(meta.file_type().is_file(), "{:?}", meta.file_type());
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");

        let gone = parent.path().join("gone");
        let orphan = RefusalNotice::control_dir(gone.clone());
        assert!(orphan.publish(shared("line\n")).await.is_err());
        assert!(!gone.exists(), "the notice must never create the directory");
    }

    /// A held writer (the P6-9 door-order pin's seam) stalls a publish
    /// before its staging file even exists; dropping the hold lets it land.
    #[tokio::test]
    async fn a_held_writer_stalls_the_publish_until_released() {
        let dir = tempfile::tempdir().unwrap();
        let notice = RefusalNotice::control_dir(dir.path().to_path_buf());
        let hold = notice
            .hold_writer()
            .expect("a container notice has a writer");
        let publishing = tokio::spawn({
            let notice = notice.clone();
            async move { notice.publish(shared("line\n")).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(
            !publishing.is_finished(),
            "the publish must wait for the writer"
        );
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
        drop(hold);
        assert_eq!(
            publishing.await.unwrap().unwrap(),
            Published::Replaced,
            "released, the publish lands"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(AGENT_REFUSAL_FILENAME)).unwrap(),
            "line\n"
        );
        assert!(RefusalNotice::slot().0.hold_writer().is_none());
    }

    /// `future/0214`: a line's time is read under the lock that orders the
    /// lines, on both targets. While that lock is held no refusal gets its
    /// time; afterwards the times fall from the first line to the last. Each
    /// refusal here takes the next number of one counter in place of a time.
    #[test]
    fn refusals_at_once_stand_in_the_order_of_their_times() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        const REFUSALS: usize = 24;
        let dir = tempfile::tempdir().unwrap();
        let file = RefusalNotice::control_dir(dir.path().to_path_buf());
        let (slot, receiver) = RefusalNotice::slot();
        for notice in [&file, &slot] {
            let clock = Arc::new(AtomicUsize::new(0));
            let started = std::sync::Barrier::new(REFUSALS + 1);
            std::thread::scope(|scope| {
                let (file_hold, slot_hold) = match &*notice.0 {
                    NoticeTarget::ControlDir { file, .. } => (Some(file.lock().unwrap()), None),
                    NoticeTarget::Slot { history, .. } => (None, Some(history.lock().unwrap())),
                };
                for reason in &proxenos_audit::AGENT_REQUEST_REASONS[..REFUSALS] {
                    let (clock, started) = (Arc::clone(&clock), &started);
                    scope.spawn(move || {
                        let runtime = tokio::runtime::Builder::new_current_thread()
                            .build()
                            .unwrap();
                        started.wait();
                        let published = runtime.block_on(notice.publish_with(move |_| {
                            let n = clock.fetch_add(1, Ordering::SeqCst);
                            Some(RefusalLine::shared(reason, format!("{n}\n")))
                        }));
                        assert_eq!(published.unwrap(), Published::Replaced);
                    });
                }
                started.wait();
                std::thread::sleep(std::time::Duration::from_millis(300));
                let early = clock.load(Ordering::SeqCst);
                drop((file_hold, slot_hold));
                assert_eq!(early, 0, "a refusal got its time before its turn");
            });
        }
        let want: String = (0..REFUSALS).rev().map(|n| format!("{n}\n")).collect();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(AGENT_REFUSAL_FILENAME)).unwrap(),
            want
        );
        assert_eq!(receiver.borrow().as_deref(), Some(want.as_str()));
    }

    /// A refusal that makes no line records and writes nothing.
    #[tokio::test]
    async fn no_line_files_nothing_on_either_target() {
        let dir = tempfile::tempdir().unwrap();
        let file = RefusalNotice::control_dir(dir.path().to_path_buf());
        let (slot, receiver) = RefusalNotice::slot();
        for notice in [&file, &slot] {
            assert_eq!(
                notice.publish_with(|_| None).await.unwrap(),
                Published::Coalesced
            );
        }
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
        assert!(receiver.borrow().is_none());
    }

    /// The VM tiers' slot: the newest line always wins, a byte-identical one
    /// is coalesced (no change for the owner task to send), and lines set
    /// while nobody drains collapse to the last one.
    #[tokio::test]
    async fn a_slot_notice_keeps_the_newest_line_and_coalesces_repeats() {
        let (notice, mut slot) = RefusalNotice::slot();
        assert!(slot.borrow().is_none());
        for n in 0..100 {
            assert_eq!(
                notice
                    .publish(shared(&format!("line {n}\n")))
                    .await
                    .unwrap(),
                Published::Replaced
            );
        }
        assert!(slot.has_changed().unwrap());
        assert_eq!(slot.borrow_and_update().as_deref(), Some("line 99\n"));
        assert_eq!(
            notice.publish(shared("line 99\n")).await.unwrap(),
            Published::Coalesced
        );
        assert!(!slot.has_changed().unwrap(), "a repeat raises no change");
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
            run_uds_agent_listener_loop(listener, handle, full_sandbox, |s| Box::new(s))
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
            run_uds_agent_listener_loop(listener, handle, closed_sandbox, |s| Box::new(s))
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
            |s| Box::new(s),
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
