// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Test-only helpers shared by the in-crate accept-loop tests
//! (`agent`, `native_linux`, `firecracker`, `fc_shares`): a tracing
//! subscriber that records the LEVEL of each event a loop emits, and the
//! `RLIMIT_NOFILE` squeeze that drives the descriptor-exhaustion tests.
//! Hoisted at future/0089, when the Firecracker loops gained the same tests
//! the agent and native-Linux loops already had — a returned bool cannot
//! prove that a WARN was logged, and "the fatal exit is visible at the
//! daemon's default level" is a STOP condition of that batch.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

/// Capture actual events emitted under one tracing target, with their level
/// and `sandbox_id` field. Install with
/// `tracing::instrument::WithSubscriber::with_subscriber` on the loop future.
pub(crate) struct SandboxEvents {
    target: &'static str,
    /// Each event's level, `sandbox_id`, and every field by name (`message`
    /// included) — for a test that pins what a line SAYS, not only that it
    /// was logged. One lock, so level and fields always pair.
    events: Mutex<Vec<Recorded>>,
}

/// One recorded event: its level, its `sandbox_id`, and every field by name.
type Recorded = (tracing::Level, String, BTreeMap<&'static str, String>);

impl SandboxEvents {
    /// Record events whose target is the production module that owns the
    /// given `tests` module path (`module_path!()` from inside `mod tests`).
    #[cfg(unix)] // its users are Unix-only tests
    pub(crate) fn for_tests_module(tests_module_path: &'static str) -> Self {
        let target = tests_module_path
            .strip_suffix("::tests")
            .expect("call from inside a `tests` module");
        Self::for_target(target)
    }

    /// Record events whose target is exactly `target` — for a test module
    /// that is not the emitting module's own `tests` child.
    pub(crate) fn for_target(target: &'static str) -> Self {
        Self {
            target,
            events: Mutex::new(Vec::new()),
        }
    }

    /// Every recorded `(level, sandbox_id)` pair, in emission order.
    #[cfg(unix)] // its users are Unix-only tests
    pub(crate) fn snapshot(&self) -> Vec<(tracing::Level, String)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|(level, sandbox, _)| (*level, sandbox.clone()))
            .collect()
    }

    /// The fields of every recorded event at `level` for `sandbox`, in
    /// emission order. String values are recorded raw, anything else by
    /// `Debug`.
    pub(crate) fn fields_for(
        &self,
        level: tracing::Level,
        sandbox: &str,
    ) -> Vec<BTreeMap<&'static str, String>> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(l, id, _)| *l == level && id == sandbox)
            .map(|(_, _, fields)| fields.clone())
            .collect()
    }

    /// Wait for the ERROR that ends a supervisor's tries for `sandbox`'s
    /// terminal row, then check its lines: one WARN at the first failure and
    /// one ERROR after the last new try.
    pub(crate) async fn await_the_last_row_write(&self, sandbox: proxenos_types::SandboxId) {
        let id = sandbox.to_string();
        let ended = tokio::time::timeout(Duration::from_secs(10), async {
            while self.row_write_errors(sandbox) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        ended.await.expect("the supervisor ends its tries");
        let warned = self
            .fields_for(tracing::Level::WARN, &id)
            .iter()
            .filter(|f| f["message"].contains("could not write its terminal row"))
            .count();
        assert_eq!(warned, 1, "one WARN, at the first failed write");
        let errors = self.fields_for(tracing::Level::ERROR, &id);
        assert_eq!(errors.len(), 1, "one ERROR: {errors:?}");
        assert_eq!(errors[0]["attempt"], "5", "the ERROR follows the last try");
    }

    /// How many ERRORs say that `sandbox`'s terminal-row write failed.
    pub(crate) fn row_write_errors(&self, sandbox: proxenos_types::SandboxId) -> usize {
        self.fields_for(tracing::Level::ERROR, &sandbox.to_string())
            .iter()
            .filter(|f| f["message"].contains("terminal row write failed"))
            .count()
    }
}

impl tracing::Subscriber for SandboxEvents {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target() == self.target
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        #[derive(Default)]
        struct Fields(BTreeMap<&'static str, String>);
        impl tracing::field::Visit for Fields {
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.0.insert(field.name(), value.to_owned());
            }
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.insert(field.name(), format!("{value:?}"));
            }
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        // `sandbox_id` is recorded by `Display` (`%`), which reaches the
        // visitor as `record_debug` of the displayed value.
        let sandbox = fields.0.get("sandbox_id").cloned().unwrap_or_default();
        self.events
            .lock()
            .unwrap()
            .push((*event.metadata().level(), sandbox, fields.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// Squeeze `RLIMIT_NOFILE` to zero free descriptors for the rest of the
/// test; nextest isolates each test in its own process, so only that lane
/// may do this (callers self-skip when `NEXTEST` is unset). The limit is
/// restored on drop even if an assertion fails. Returns the hogs (drop one
/// to free one descriptor) and the restore guard.
#[cfg(unix)]
pub(crate) fn exhaust_descriptors() -> (Vec<std::fs::File>, impl Drop) {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    use std::os::fd::AsRawFd as _;
    struct RestoreLimit(Rlimit);
    impl Drop for RestoreLimit {
        fn drop(&mut self) {
            setrlimit(Resource::Nofile, self.0).expect("restore descriptor limit");
        }
    }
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
    (hogs, restore)
}

/// A "listener" that is really one end of a connected socket pair: the
/// kernel refuses `accept(2)` on it with `EINVAL` (not in `LISTEN` state),
/// which `proxenos_ipc` classifies as a FATAL accept fault. Writing one
/// byte on the returned peer makes the listener readable, so tokio polls
/// the accept and the loop under test meets the fault at once. This is the
/// hermetic fatal injection for accept loops — `shutdown(2)` on a real
/// listener is NOT one: tokio's non-blocking accept then sees `EAGAIN`,
/// clears readiness, and parks forever on both the pre- and post-fix trees.
#[cfg(target_os = "linux")] // its in-crate users are the Linux-only VM loops
pub(crate) fn fatal_listener() -> (tokio::net::UnixListener, std::os::unix::net::UnixStream) {
    let (ours, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let listener = std::os::unix::net::UnixListener::from(std::os::fd::OwnedFd::from(ours));
    listener.set_nonblocking(true).unwrap();
    (tokio::net::UnixListener::from_std(listener).unwrap(), peer)
}

/// Make every UPDATE of a `sandboxes` row fail: the store fault under a
/// gated close's terminal-row write (future/0238). A trigger, so the code
/// under test runs unchanged.
pub(crate) async fn refuse_sandbox_row_updates(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "CREATE TRIGGER t7_refuse_terminate BEFORE UPDATE ON sandboxes \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Undo [`refuse_sandbox_row_updates`].
pub(crate) async fn allow_sandbox_row_updates(pool: &sqlx::SqlitePool) {
    sqlx::query("DROP TRIGGER t7_refuse_terminate")
        .execute(pool)
        .await
        .unwrap();
}

/// The schedule for a terminal row's new tries in the supervisors' tests: the
/// first after a second, so that [`a_row_is_written_late`] can look before it,
/// the others half a second apart, so that a slow machine still finds one.
pub(crate) fn row_retry(failed_attempts: u32) -> Duration {
    if failed_attempts <= 1 {
        Duration::from_secs(1)
    } else {
        Duration::from_millis(500)
    }
}

/// A supervisor over [`row_retry`] met [`refuse_sandbox_row_updates`] at its
/// close. Before the first new try the terminal event is there, the row is
/// ACTIVE and the exit gate is free; once the store takes the write again, the
/// row closes with the time of the exit, and no second event follows.
pub(crate) async fn a_row_is_written_late(
    store: &crate::store::SandboxStore,
    audit: &dyn proxenos_audit::AuditLog,
    gate: &crate::backend::gate::ExitGate,
    id: proxenos_types::SandboxId,
) -> crate::sandbox::TerminationReason {
    let row = async || store.get_sandbox(id).await.unwrap().unwrap().sandbox;
    let events = async || {
        audit
            .query(proxenos_audit::AuditQuery::default())
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.event_kind == "sandbox.unexpected_termination")
            .count()
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while events().await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the terminal event does not wait for the row");
    assert!(row().await.terminated_at.is_none(), "row ACTIVE");
    drop(
        tokio::time::timeout(Duration::from_millis(500), gate.cleanup_in_progress.lock())
            .await
            .expect("the exit gate is free before the first new try"),
    );
    let allowed = time::OffsetDateTime::now_utc();
    allow_sandbox_row_updates(store.pool_for_test()).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while row().await.terminated_at.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a new try closes the row");
    let row = row().await;
    assert!(
        row.terminated_at.unwrap() < allowed,
        "the row holds the time of the exit, not of the try"
    );
    assert_eq!(events().await, 1);
    row.termination_reason.unwrap()
}

/// A supervisor over [`row_retry`] whose sandbox ends, by `end`, while the
/// store takes neither the terminal row nor the terminal event. When both are
/// taken again (`event_too`), the row closes and the event is there once. When
/// the row alone is, it stays ACTIVE after the last try, for the next start.
pub(crate) async fn a_row_waits_for_its_event(
    store: &crate::store::SandboxStore,
    audit: &dyn proxenos_audit::AuditLog,
    id: proxenos_types::SandboxId,
    event_too: bool,
    end: impl Future<Output = ()>,
) {
    let pool = store.pool_for_test();
    refuse_sandbox_row_updates(pool).await;
    sqlx::query(
        "CREATE TRIGGER t7_refuse_audit BEFORE INSERT ON audit_entries \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(pool)
    .await
    .unwrap();
    let logged = std::sync::Arc::new(SandboxEvents::for_target("proxenos_sandbox::backend"));
    let _subscriber = tracing::subscriber::set_default(logged.clone());
    end.await;
    let held = || {
        let warned = logged.fields_for(tracing::Level::WARN, &id.to_string());
        warned
            .iter()
            .any(|f| f["message"].contains("could not append the sandbox's terminal event"))
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while !held() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the supervisor keeps the event");
    allow_sandbox_row_updates(pool).await;
    if event_too {
        sqlx::query("DROP TRIGGER t7_refuse_audit")
            .execute(pool)
            .await
            .unwrap();
    }
    let closed = async || {
        let row = store.get_sandbox(id).await.unwrap().unwrap();
        row.sandbox.terminated_at.is_some()
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while !closed().await && logged.row_write_errors(id) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the supervisor ends its tries");
    let ends = audit.query(proxenos_audit::AuditQuery::default()).await;
    let ends = ends
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == "sandbox.unexpected_termination")
        .count();
    assert_eq!((closed().await, ends), (event_too, usize::from(event_too)));
    let errors = logged.fields_for(tracing::Level::ERROR, &id.to_string());
    let recorded: Vec<_> = errors
        .iter()
        .map(|f| f["event_recorded"].as_str())
        .collect();
    let want: &[&str] = if event_too { &[] } else { &["false"] };
    assert_eq!(recorded, want);
}

/// A control channel with nobody at its other end: a flush over it ends at once.
fn a_channel() -> crate::backend::control_channel::LiveControlChannel {
    crate::backend::control_channel::LiveControlChannel {
        outgoing: tokio::sync::mpsc::channel(1).0,
        active_execs: Default::default(),
        active_attaches: Default::default(),
        pending_flushes: Default::default(),
    }
}

/// What a [`LoopEnd`] finds when it ends.
#[derive(Debug, PartialEq)]
pub(crate) struct AtLoopEnd {
    /// The sandbox's control channel is still in its map.
    pub(crate) channel: bool,
    /// The sandbox's egress policy is still registered.
    pub(crate) policy: bool,
}

/// Stands in for an accept loop and tells what it finds when it ends. It takes
/// a moment to end, so a close that goes on without it has cleared the channel
/// by then.
pub(crate) struct LoopEnd {
    channels: std::sync::Arc<
        tokio::sync::RwLock<
            std::collections::HashMap<
                proxenos_types::SandboxId,
                crate::backend::control_channel::LiveControlChannel,
            >,
        >,
    >,
    egress: Option<std::sync::Arc<crate::egress::EgressProxy>>,
    id: proxenos_types::SandboxId,
    seen: std::sync::mpsc::Sender<AtLoopEnd>,
}

impl LoopEnd {
    /// The loop, and what it will tell. A sandbox without a channel gets one.
    pub(crate) async fn watch(
        control: &crate::backend::control_host::ControlHost,
        egress: Option<std::sync::Arc<crate::egress::EgressProxy>>,
        id: proxenos_types::SandboxId,
    ) -> (Self, std::sync::mpsc::Receiver<AtLoopEnd>) {
        let channels = std::sync::Arc::clone(&control.live_control_channels);
        channels.write().await.entry(id).or_insert_with(a_channel);
        let (seen, told) = std::sync::mpsc::channel();
        let end = Self {
            channels,
            egress,
            id,
            seen,
        };
        (end, told)
    }

    pub(crate) async fn run(self) {
        std::future::pending().await
    }
}

impl Drop for LoopEnd {
    fn drop(&mut self) {
        std::thread::sleep(Duration::from_millis(100));
        let channel = self
            .channels
            .try_read()
            .is_ok_and(|channels| channels.contains_key(&self.id));
        let policy = self.egress.as_ref().is_some_and(|egress| {
            // One poll is enough: nobody writes the registry now.
            let mut registered = std::pin::pin!(egress.is_registered(self.id));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            registered.as_mut().poll(&mut cx) != std::task::Poll::Ready(false)
        });
        let _ = self.seen.send(AtLoopEnd { channel, policy });
    }
}

/// A supervisor's close removes a sandbox's egress policy, then its entry, then
/// its control channel. `end` brings the VM's end about. While this holds the
/// table of active sandboxes, the close waits for the table with the policy gone
/// and the channel still in its map; afterwards the channel goes.
#[cfg(target_os = "macos")] // the other tiers' rigs have an entry, for `LoopEnd`
pub(crate) async fn the_entry_goes_before_the_channel<T>(
    active: &tokio::sync::RwLock<T>,
    control: &crate::backend::control_host::ControlHost,
    egress: &crate::egress::EgressProxy,
    id: proxenos_types::SandboxId,
    end: impl Future<Output = ()>,
) {
    let channels = &control.live_control_channels;
    channels.write().await.insert(id, a_channel());
    assert!(egress.is_registered(id).await);
    let held = active.read().await;
    end.await;
    tokio::time::timeout(Duration::from_secs(10), async {
        // A waiting writer keeps new readers out.
        while active.try_read().is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the close asks for the entry");
    assert!(
        channels.read().await.contains_key(&id),
        "the channel is still there while the close waits for the entry"
    );
    assert!(!egress.is_registered(id).await, "the policy goes first");
    drop(held);
    tokio::time::timeout(Duration::from_secs(10), async {
        while channels.read().await.contains_key(&id) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the close removes the channel");
}
