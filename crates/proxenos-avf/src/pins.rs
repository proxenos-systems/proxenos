// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The crate's hermetic pins, one module on purpose: a crate's test binary is a macOS
//! gate cost, and no VM boots here. The pins that need a real VM live in the backend's
//! live AVF suite.

use crate::config::{DirectoryShare, VmSpec, attach_console};
use crate::error::AvfError;
use crate::listener::{Admit, Backlog, Sink, admit};
use crate::vm::{Vm, VmState, queue_label, settled};
use objc2::rc::autoreleasepool;
use objc2_virtualization::VZVirtualMachineConfiguration;
use std::io::{ErrorKind, Read as _};
use std::os::fd::{OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use tracing_subscriber::layer::{Context as LayerContext, SubscriberExt as _};

const PORT: u32 = 52007;

/// One end to queue and the end that observes it: `WouldBlock` while the queued end
/// lives, EOF once it is closed.
fn pair() -> (UnixStream, OwnedFd) {
    let (peer, queued) = UnixStream::pair().unwrap();
    peer.set_nonblocking(true).unwrap();
    (peer, OwnedFd::from(queued))
}

fn state(peer: &mut UnixStream) -> &'static str {
    match peer.read(&mut [0u8; 1]) {
        Ok(0) => "closed",
        Err(e) if e.kind() == ErrorKind::WouldBlock => "open",
        other => panic!("unexpected peer state: {other:?}"),
    }
}

/// The accept path's backpressure, per depth: a listener holds at most its depth, the
/// next connect is refused and its descriptor closes at once, and dropping the listener's
/// receiver closes everything still queued. The admit after that is refused and closed the
/// same way.
#[test]
fn admit_table() {
    for depth in [1usize, 2, 4, 32] {
        let (sink, rx) = Sink::channel(PORT, Backlog::new(depth).unwrap());

        let mut queued = Vec::new();
        for i in 0..depth {
            let (peer, fd) = pair();
            assert_eq!(admit(&sink, fd), Admit::Yes, "depth {depth}: entry {i}");
            queued.push(peer);
        }
        for (i, peer) in queued.iter_mut().enumerate() {
            assert_eq!(state(peer), "open", "depth {depth}: queued entry {i}");
        }

        let (mut refused, fd) = pair();
        assert_eq!(
            admit(&sink, fd),
            Admit::Refused,
            "depth {depth}: one past the depth"
        );
        assert_eq!(
            state(&mut refused),
            "closed",
            "depth {depth}: a refused descriptor"
        );

        drop(rx);
        for (i, peer) in queued.iter_mut().enumerate() {
            assert_eq!(
                state(peer),
                "closed",
                "depth {depth}: queued entry {i} after the listener dropped"
            );
        }

        let (mut late, fd) = pair();
        assert_eq!(
            admit(&sink, fd),
            Admit::Refused,
            "depth {depth}: after the drop"
        );
        assert_eq!(
            state(&mut late),
            "closed",
            "depth {depth}: a late descriptor"
        );
    }
}

/// A flooding guest cannot flood the host's log: the first full-backlog refusal on a
/// listener is WARN, every later one debug, and a second listener warns for itself.
#[test]
fn a_refusal_warns_once_per_listener() {
    struct Levels(Arc<Mutex<Vec<tracing::Level>>>);
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Levels {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
            if event.metadata().target().starts_with("proxenos_avf") {
                self.0.lock().unwrap().push(*event.metadata().level());
            }
        }
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(Levels(Arc::clone(&seen)));
    let one = || Backlog::new(1).unwrap();

    tracing::subscriber::with_default(subscriber, || {
        let (first, _rx_first) = Sink::channel(PORT, one());
        assert_eq!(admit(&first, pair().1), Admit::Yes);
        assert_eq!(admit(&first, pair().1), Admit::Refused);
        assert_eq!(admit(&first, pair().1), Admit::Refused);

        let (second, _rx_second) = Sink::channel(PORT, one());
        assert_eq!(admit(&second, pair().1), Admit::Yes);
        assert_eq!(admit(&second, pair().1), Admit::Refused);
    });

    assert_eq!(
        *seen.lock().unwrap(),
        [
            tracing::Level::WARN,
            tracing::Level::DEBUG,
            tracing::Level::WARN
        ],
    );
}

/// A depth tokio's channel cannot hold is an error, never its panic: on the VM's queue that
/// panic would abort the daemon. Every accepted depth must actually build a channel.
#[test]
fn backlog_depth_table() {
    let max = tokio::sync::Semaphore::MAX_PERMITS;
    for (depth, accepted) in [(0, false), (1, true), (max, true), (max + 1, false)] {
        match Backlog::new(depth) {
            Ok(backlog) => {
                assert!(accepted, "depth {depth} should be refused");
                drop(Sink::channel(PORT, backlog));
            }
            Err(AvfError::InvalidBacklog { depth: refused }) => {
                assert!(!accepted, "depth {depth} should be accepted");
                assert_eq!(refused, depth);
            }
            Err(other) => panic!("depth {depth}: {other}"),
        }
    }
}

/// What the supervisor reads off a failed stop (`future/0118`): only a stop known to have
/// been dispatched may label a later `Stopped` as the caller's own.
#[test]
fn stop_classification_table() {
    let config = || AvfError::Config {
        step: "disk image",
        detail: String::new(),
    };
    for (error, sent) in [
        (
            AvfError::Refused {
                state: VmState::Stopped,
            },
            false,
        ),
        (config(), false),
        (AvfError::NoSocketDevice, false),
        (AvfError::InvalidBacklog { depth: 0 }, false),
        (AvfError::ListenerClosed, false),
        (
            AvfError::Framework {
                detail: String::new(),
            },
            true,
        ),
        (AvfError::CompletionLost, true),
        (AvfError::DispatchTimedOut, false),
        (AvfError::HandlerTimedOut, true),
        (
            AvfError::Threw {
                detail: String::new(),
            },
            false,
        ),
    ] {
        assert_eq!(error.sent(), sent, "{error:?}");
    }
}

/// A failed stop on a VM that reads `Stopped` is a stopped VM (the guest stopped first, which
/// the header says fails the handler), and only that: any other state keeps the error, so
/// `destroy` stays unconfirmed. A clean stop reads no state at all.
#[test]
fn a_failed_stop_settles_only_on_a_stopped_vm() {
    let framework = || AvfError::Framework {
        detail: String::new(),
    };
    let on = |state: VmState| move || std::future::ready(state);

    assert!(now(settled(Err(framework()), on(VmState::Stopped))).is_ok());
    assert!(now(settled(Err(AvfError::CompletionLost), on(VmState::Stopped))).is_ok());
    for state in [
        VmState::Running,
        VmState::Paused,
        VmState::Error,
        VmState::Starting,
        VmState::Pausing,
        VmState::Resuming,
        VmState::Stopping,
        VmState::Saving,
        VmState::Restoring,
    ] {
        assert!(
            matches!(
                now(settled(Err(framework()), on(state))),
                Err(AvfError::Framework { .. })
            ),
            "{state:?}"
        );
    }
    let unread =
        || -> std::future::Ready<VmState> { panic!("a clean stop must not read the state") };
    assert!(now(settled(Ok(()), unread)).is_ok());
}

/// Polls a future that must already be ready; `settled` over a ready state has no wait in it.
fn now<F: std::future::Future>(future: F) -> F::Output {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the future was not ready"),
    }
}

/// Every raw `VZVirtualMachineState` the supervisor can observe, and a value this crate
/// does not know, which must not read as a healthy state.
#[test]
fn state_table() {
    for (raw, expected) in [
        (0, VmState::Stopped),
        (1, VmState::Running),
        (2, VmState::Paused),
        (3, VmState::Error),
        (4, VmState::Starting),
        (5, VmState::Pausing),
        (6, VmState::Resuming),
        (7, VmState::Stopping),
        (8, VmState::Saving),
        (9, VmState::Restoring),
        (10, VmState::Error),
        (-1, VmState::Error),
    ] {
        assert_eq!(VmState::from_raw(raw), expected, "raw {raw}");
    }
}

/// `DispatchQueue::new` panics on an interior NUL, and a sandbox's label reaches it.
#[test]
fn a_nul_in_a_label_cannot_panic_the_queue() {
    let label = queue_label("a\0b");
    assert_eq!(label, "systems.proxenos.avf.ab");
    let _queue = dispatch2::DispatchQueue::new(&label, dispatch2::DispatchQueueAttr::SERIAL);
}

fn assert_fd_open(fd: RawFd, what: &str) {
    // SAFETY: `fstat` on any integer is defined; a stat buffer of the right type.
    let rc = unsafe { libc::fstat(fd, &mut std::mem::zeroed()) };
    assert_eq!(rc, 0, "{what}: fd {fd} should be open");
}

fn assert_fd_closed(fd: RawFd, what: &str) {
    // SAFETY: as in `assert_fd_open`.
    let rc = unsafe { libc::fstat(fd, &mut std::mem::zeroed()) };
    let err = std::io::Error::last_os_error();
    assert!(
        rc == -1 && err.raw_os_error() == Some(libc::EBADF),
        "{what}: fd {fd} should be closed (rc {rc}, {err})"
    );
}

/// `future/0323`: the console's guest-facing ends close with the configuration, so the
/// host reader reaches EOF and a drainer thread ends. No VM: the attachment objects build
/// unsigned, and only `validateWithError:` needs the entitlement. nextest runs each test
/// in its own process, so nothing reuses the two descriptor numbers between the drop and
/// the `fstat`s.
#[test]
fn console_ends_close_with_the_configuration() {
    let (mut reader, guest_fds) = autoreleasepool(|_| {
        // SAFETY: a fresh configuration, on this thread only, not handed to any VM.
        let config = unsafe { VZVirtualMachineConfiguration::new() };
        // SAFETY: as above.
        let console = unsafe { attach_console(&config) }.unwrap();
        for fd in console.guest_fds {
            assert_fd_open(fd, "while the configuration lives");
        }
        let mut reader = console.output.into_file();
        let raw = std::os::fd::AsRawFd::as_raw_fd(&reader);
        set_nonblocking(raw);
        let mut buf = [0u8; 1];
        assert!(
            matches!(reader.read(&mut buf), Err(e) if e.kind() == ErrorKind::WouldBlock),
            "the reader must not see EOF while the guest-facing writer lives"
        );
        drop(config);
        (reader, console.guest_fds)
    });

    for fd in guest_fds {
        assert_fd_closed(fd, "after the configuration dropped");
    }
    let mut buf = [0u8; 1];
    assert_eq!(
        reader.read(&mut buf).unwrap(),
        0,
        "the host reader must read EOF"
    );
}

/// The gortyn/3.3 claim, kept from the sandbox pin of this name: the console's two host
/// ends are settled before anything fallible runs. The unused input writer is closed at
/// once, so the guest-facing reader sees EOF; the output reader closes when the caller drops
/// it, whatever the configuration is doing.
#[test]
fn console_endpoints_close_before_failed_setup_returns() {
    autoreleasepool(|_| {
        // SAFETY: a fresh configuration, on this thread only, not handed to any VM.
        let config = unsafe { VZVirtualMachineConfiguration::new() };
        // SAFETY: as above.
        let console = unsafe { attach_console(&config) }.unwrap();

        let [guest_input, _] = console.guest_fds;
        set_nonblocking(guest_input);
        let mut byte = 0u8;
        // SAFETY: a one-byte read into a live byte, on a descriptor `config` keeps open.
        let read = unsafe { libc::read(guest_input, (&raw mut byte).cast(), 1) };
        assert_eq!(read, 0, "the unused input writer must already be closed");

        let reader = console.output.into_file();
        let raw = std::os::fd::AsRawFd::as_raw_fd(&reader);
        assert_fd_open(raw, "the host reader");
        drop(reader);
        assert_fd_closed(raw, "the dropped host reader");
        drop(config);
    });
}

/// `future/0323`'s never-built path: a configuration that fails after its console exists
/// leaves no descriptor behind. Drives the production door, queue included; the empty tag
/// fails `validateTag:error:`, the step after the console, before anything needs the
/// entitlement.
#[test]
fn a_failed_build_leaves_no_console_descriptor() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("placeholder");
    std::fs::write(&file, b"").unwrap();
    let shares = [DirectoryShare {
        tag: "",
        host: dir.path(),
        read_only: true,
    }];
    let fail = || {
        let spec = VmSpec {
            label: "pin",
            kernel: &file,
            initrd: &file,
            rootdisk: &file,
            cmdline: "",
            cpus: 1,
            memory_bytes: 256 * 1024 * 1024,
            shares: &shares,
        };
        match Vm::new(spec) {
            Err(AvfError::Config { step, .. }) => assert_eq!(step, "virtio-fs tag"),
            Err(other) => panic!("the build failed elsewhere: {other}"),
            Ok(_) => panic!("an empty tag must fail the build"),
        }
    };

    // The first build loads the framework, which opens descriptors of its own.
    fail();
    let before = open_descriptors();
    for _ in 0..3 {
        fail();
    }
    assert_eq!(
        open_descriptors(),
        before,
        "descriptors left by failed builds"
    );
}

/// How many descriptors the process holds (listing `/dev/fd` opens one, for every call).
fn open_descriptors() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

fn set_nonblocking(fd: RawFd) {
    // SAFETY: `fcntl` on a descriptor the caller holds open, with integer arguments.
    let rc = unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK)
    };
    assert_ne!(rc, -1, "set O_NONBLOCK");
}
