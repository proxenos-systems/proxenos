// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The crate's hermetic pins, one module on purpose: a crate's test binary is a macOS
//! gate cost, and no VM boots here. The pins that need a real VM live in the backend's
//! live AVF suite.

use crate::config::{DirectoryShare, VmSpec, attach_console};
use crate::error::AvfError;
use crate::listener::{Admit, Backlog, Refusal, Sink, admit, admit_dup, admit_raw, refusal_level};
use crate::vm::{Vm, VmState, queue_label, settled};
use objc2::rc::autoreleasepool;
use objc2_virtualization::VZVirtualMachineConfiguration;
use proptest::prelude::*;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read as _};
use std::os::fd::{OwnedFd, RawFd};
use std::os::unix::net::UnixStream;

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

/// The diagnostic's level is a pure decision over the refusal and whether its reason has
/// warned before on the listener (rule (A) of `rr-process-4`): the first full-backlog or
/// closed-connection refusal on a listener is WARN, every later one debug; a failed `dup` is
/// ERROR every time. The emit line itself is unobserved here, by design.
#[test]
fn refusal_level_table() {
    use tracing::Level;
    for (refusal, warned_before, level) in [
        (Refusal::BacklogFull, false, Level::WARN),
        (Refusal::BacklogFull, true, Level::DEBUG),
        (Refusal::ConnectionClosed, false, Level::WARN),
        (Refusal::ConnectionClosed, true, Level::DEBUG),
        (Refusal::DupFailed, false, Level::ERROR),
        (Refusal::DupFailed, true, Level::ERROR),
    ] {
        assert_eq!(
            refusal_level(refusal, warned_before),
            level,
            "{refusal:?}, warned before: {warned_before}"
        );
    }
}

/// A flooding guest cannot flood the host's log: on one listener the first full-backlog
/// refusal reads as not warned before (WARN) and every later one as warned before (debug), and a
/// second listener's budget is its own. `warned_before` is the delegate's own call per refusal,
/// so the sequence here is the sequence of refusals; the level each selects is
/// `refusal_level_table`'s, and the emit is unobserved by design.
#[test]
fn a_refusal_warns_once_per_listener() {
    let one = || Backlog::new(1).unwrap();
    let (first, _rx_first) = Sink::channel(PORT, one());
    assert!(
        !first.warned_before(Refusal::BacklogFull),
        "the first refusal warns"
    );
    assert!(
        first.warned_before(Refusal::BacklogFull),
        "the second does not"
    );
    assert!(first.warned_before(Refusal::BacklogFull), "nor the third");

    let (second, _rx_second) = Sink::channel(PORT, one());
    assert!(
        !second.warned_before(Refusal::BacklogFull),
        "a second listener warns for itself"
    );
    assert!(second.warned_before(Refusal::BacklogFull));
}

/// The delegate's refusal reasons keep their own budgets, so one cannot quiet another: a
/// closed connection warns once on a listener whose full-backlog budget is already spent, and
/// a failed `dup` (the fault `future/0323` ends in) spends no budget and reads unspent every
/// time, so it is ERROR every time by `refusal_level_table`. The admit decisions: a -1
/// descriptor is refused without touching it, a live one is admitted and the connection keeps
/// its own, and a failed `dup` queues nothing. The `EMFILE` is passed in, so the one line
/// turning `try_clone_to_owned` into this `Result` is not observed here.
#[test]
fn a_descriptor_failure_is_error_every_time() {
    let emfile = || Err(std::io::Error::from_raw_os_error(libc::EMFILE));
    let (sink, mut rx) = Sink::channel(PORT, Backlog::new(1).unwrap());
    let (mut peer, connection) = pair();
    let raw = std::os::fd::AsRawFd::as_raw_fd(&connection);

    // SAFETY: negative, or `connection`, which is open across each call.
    unsafe {
        assert_eq!(admit_raw(&sink, -1), Admit::Refused);
        assert_eq!(admit_raw(&sink, -1), Admit::Refused);
        assert_eq!(admit_raw(&sink, raw), Admit::Yes);
        assert_eq!(admit_raw(&sink, raw), Admit::Refused);
    }
    drop(rx.try_recv().unwrap());
    assert_eq!(
        state(&mut peer),
        "open",
        "the connection still owns its descriptor"
    );
    assert!(
        sink.warned_before(Refusal::ConnectionClosed),
        "the two closed connections spent their own budget"
    );
    assert!(
        sink.warned_before(Refusal::BacklogFull),
        "the refusal past the depth spent the backlog's"
    );

    assert_eq!(admit_dup(&sink, emfile()), Admit::Refused);
    assert_eq!(admit_dup(&sink, emfile()), Admit::Refused);
    assert!(rx.try_recv().is_err(), "a failed dup queues nothing");
    assert!(
        !sink.warned_before(Refusal::DupFailed),
        "a failed dup spends no budget, so it never reads as warned before"
    );
    assert!(
        !sink.warned_before(Refusal::DupFailed),
        "and not after the other budgets are spent either"
    );

    let (other, _rx_other) = Sink::channel(PORT, Backlog::new(1).unwrap());
    assert!(
        !other.warned_before(Refusal::BacklogFull),
        "a fresh listener's backlog budget is unspent"
    );
    assert!(
        !other.warned_before(Refusal::ConnectionClosed),
        "a closed connection warns once on a listener whose full-backlog budget is spent"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The accept path against a model, over random admit and drain sequences: a queue never
    /// holds more than its depth, the consumer gets descriptors in the order they were admitted,
    /// a refused descriptor closes at once, an admitted one stays open until the consumer drops
    /// it, and dropping the receiver closes what is left. Lives here and not in
    /// `tests/*_proptest.rs` because the crate keeps to one test binary, a ruled macOS gate cost;
    /// `admit_table` is its table twin, and a failure's seed lands in
    /// `crates/proxenos-avf/proptest-regressions/pins.txt`, to be committed.
    #[test]
    fn admit_matches_a_bounded_queue(
        depth in 1usize..=8,
        admits in proptest::collection::vec(any::<bool>(), 0..64),
    ) {
        let (sink, mut rx) = Sink::channel(PORT, Backlog::new(depth).unwrap());
        let mut queued = VecDeque::new();

        for admit_next in admits {
            if admit_next {
                let (mut peer, fd) = pair();
                if queued.len() < depth {
                    prop_assert_eq!(admit(&sink, fd), Admit::Yes);
                    queued.push_back(peer);
                } else {
                    prop_assert_eq!(admit(&sink, fd), Admit::Refused);
                    prop_assert_eq!(state(&mut peer), "closed");
                }
            } else if let Some(mut peer) = queued.pop_front() {
                let fd = rx.try_recv().unwrap();
                prop_assert_eq!(state(&mut peer), "open");
                drop(fd);
                prop_assert_eq!(state(&mut peer), "closed");
            } else {
                prop_assert!(rx.try_recv().is_err());
            }
        }

        drop(rx);
        for mut peer in queued {
            prop_assert_eq!(state(&mut peer), "closed");
        }
    }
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

/// A pin whose CLAIM is a process-wide effect (an Objective-C release seen through the
/// descriptor table), which no in-process guard can make safe: the stated exception to the
/// pure-decision rule (`rr-process-4`), nextest-only, listed in `.config/nextest.toml`.
fn declines_outside_nextest(pin: &str) -> bool {
    let declines = std::env::var_os("NEXTEST").is_none();
    if declines {
        eprintln!("skipping {pin}: it needs nextest's one process per test (.config/nextest.toml)");
    }
    declines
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
/// unsigned, and only `validateWithError:` needs the entitlement. It reads descriptor numbers
/// across a drop, so it needs nextest's one process per test: under plain `cargo test` a
/// sibling thread could reuse them, and it declines.
#[test]
fn console_ends_close_with_the_configuration() {
    if declines_outside_nextest("console_ends_close_with_the_configuration") {
        return;
    }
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

/// The unused input writer is closed before `attach_console` returns, so the guest-facing read
/// end sees EOF, and it cannot wait on anything later failing. That the host's ends close when a
/// build fails is `a_failed_build_leaves_no_console_descriptor`'s.
#[test]
fn the_unused_console_input_writer_closes_at_once() {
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
    });
}

/// `future/0323`'s never-built path, and the gortyn/3.3 claim: a configuration that fails after
/// its console exists leaves no descriptor behind, neither host end nor guest end. Drives the production door, queue included; the empty tag
/// fails `validateTag:error:`, the step after the console, before anything needs the
/// entitlement. It counts the process's descriptors, so it needs nextest's one process per test,
/// and declines under plain `cargo test`.
#[test]
fn a_failed_build_leaves_no_console_descriptor() {
    if declines_outside_nextest("a_failed_build_leaves_no_console_descriptor") {
        return;
    }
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
            harness_image: None,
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

/// The attach states its modes: each `(synchronization, caching)` the helper is handed
/// reads back from the attachment it built. The no-mode initializer reads back
/// `Full`/`Automatic`, the product's modes, so only the rows the product never uses
/// can tell a named-mode attach from a defaulted one: they exist here, in a test, and
/// nowhere in the product enums. No VM: the attachment builds unsigned.
#[test]
fn a_named_mode_reads_back() {
    use crate::config::disk_attachment;
    use objc2_virtualization::{VZDiskImageCachingMode, VZDiskImageSynchronizationMode};
    let dir = tempfile::TempDir::new().unwrap();
    let image = dir.path().join("image.raw");
    std::fs::File::create(&image)
        .unwrap()
        .set_len(64 * 1024 * 1024)
        .unwrap();
    for (sync, caching) in [
        (
            VZDiskImageSynchronizationMode::Full,
            VZDiskImageCachingMode::Automatic,
        ),
        (
            VZDiskImageSynchronizationMode::Fsync,
            VZDiskImageCachingMode::Cached,
        ),
        (
            VZDiskImageSynchronizationMode::None,
            VZDiskImageCachingMode::Uncached,
        ),
    ] {
        autoreleasepool(|_| {
            let attachment = disk_attachment(&image, false, caching, sync).unwrap();
            // SAFETY: property reads on a live attachment this thread built and holds.
            let (read_sync, read_caching, read_only) = unsafe {
                (
                    attachment.synchronizationMode(),
                    attachment.cachingMode(),
                    attachment.isReadOnly(),
                )
            };
            assert_eq!(
                (read_sync, read_caching),
                (sync, caching),
                "the modes asked for"
            );
            assert!(!read_only, "the image attaches read-write");
        });
    }
}

/// The product's modes are the framework's `Full` and `Automatic`: what owed
/// `release-readiness/t4/09`'s gate and the 2 s flush deadline's measurement assume.
#[test]
fn the_product_modes_are_full_and_automatic() {
    use crate::config::{CachingMode, SyncMode};
    use objc2_virtualization::{VZDiskImageCachingMode, VZDiskImageSynchronizationMode};
    assert_eq!(
        SyncMode::Full.binding(),
        VZDiskImageSynchronizationMode::Full
    );
    assert_eq!(
        CachingMode::Automatic.binding(),
        VZDiskImageCachingMode::Automatic
    );
}

/// The shared root disk attaches read-only: the guest must never write the
/// digest-pinned rootfs. Read back from `root_disk_attachment`, the one root attach
/// `build_configuration` calls (no VM). A splice inside that helper reds here; a
/// call site that bypassed the helper would not (building a full configuration
/// needs the entitlement, so this pin stays at the helper).
#[test]
fn the_root_disk_attaches_read_only() {
    use crate::config::root_disk_attachment;
    let dir = tempfile::TempDir::new().unwrap();
    let rootdisk = dir.path().join("rootdisk.raw");
    std::fs::File::create(&rootdisk)
        .unwrap()
        .set_len(64 * 1024 * 1024)
        .unwrap();
    autoreleasepool(|_| {
        let attachment = root_disk_attachment(&rootdisk).unwrap();
        // SAFETY: a property read on a live attachment this thread built and holds.
        assert!(
            unsafe { attachment.isReadOnly() },
            "the root disk attaches read-only"
        );
    });
}
