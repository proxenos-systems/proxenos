// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two requests that proxd makes of the user's systemd for a micro-VM:
//! start a transient scope around the VMM, and stop a unit.
//!
//! They go over a connection to the session bus ([`Bus`]) that is opened for them
//! and closes after them: none is kept. All of it blocks: call it from
//! `spawn_blocking`.

use dbus::arg::{RefArg, Variant};
use dbus::channel::Channel;
use dbus::{Error, Message};
use std::ffi::OsString;
use std::sync::{Condvar, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// How long the bus may take to let us in, and then systemd to answer a request:
/// each has this long.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// How many threads may be opening a connection at once, those that no caller
/// waits for any more included. Far more than the micro-VMs that start or stop
/// together: on a slow bus, a caller without a place waits for another's opening,
/// and a VM whose create runs out of time gets no limits.
const MAX_OPENERS: usize = 32;

/// The threads that open connections. On a bus with a full queue the kernel's
/// `connect` waits without a limit and cannot be called off, so a caller leaves
/// it to a thread and waits for that. A thread that is left behind keeps its
/// place until `connect` returns: while every place is taken no thread is added,
/// and a caller waits for a place within its own time.
struct Openers {
    busy: Mutex<usize>,
    freed: Condvar,
}

static OPENERS: Openers = Openers::new();

impl Openers {
    const fn new() -> Self {
        Self {
            busy: Mutex::new(0),
            freed: Condvar::new(),
        }
    }

    /// Run `open` on a thread and wait for it, `timeout` in all. `open` gets the
    /// time that is left when it starts.
    fn open(
        &'static self,
        timeout: Duration,
        open: impl FnOnce(Duration) -> Result<Bus, String> + Send + 'static,
    ) -> Result<Bus, String> {
        /// Given back when the thread ends, also by a panic, or never starts.
        struct Place(&'static Openers);
        impl Drop for Place {
            fn drop(&mut self) {
                *self.0.busy.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
                self.0.freed.notify_one();
            }
        }

        let deadline = Instant::now() + timeout;
        let left = move || deadline.saturating_duration_since(Instant::now());
        let busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut busy, waited) = self
            .freed
            .wait_timeout_while(busy, timeout, |busy| *busy >= MAX_OPENERS)
            .unwrap_or_else(PoisonError::into_inner);
        if waited.timed_out() {
            return Err(format!(
                "open the session bus: {MAX_OPENERS} earlier attempts still wait for it"
            ));
        }
        *busy += 1;
        drop(busy);
        let place = Place(self);
        let (done, opened) = mpsc::channel();
        std::thread::Builder::new()
            .name("proxd-bus-open".into())
            .spawn(move || {
                let _place = place;
                // Once the caller has gone, the connection closes here.
                let _ = done.send(open(left()));
            })
            .map_err(|e| format!("open the session bus: {e}"))?;
        opened
            .recv_timeout(left())
            .unwrap_or_else(|e| Err(format!("open the session bus: {e}")))
    }
}

/// True on a host that systemd booted (`sd_booted(3)`).
pub(super) fn booted() -> bool {
    std::fs::symlink_metadata("/run/systemd/system").is_ok_and(|m| m.is_dir())
}

/// A transient scope around one process, inside a slice that systemd creates
/// with it.
pub(super) struct Scope {
    pub(super) unit: String,
    pub(super) slice: String,
    pub(super) description: String,
    pub(super) pid: u32,
    /// The scope's `memory.max`, in bytes.
    pub(super) memory_max: u64,
    /// Also set the scope's `memory.swap.max` to 0.
    pub(super) no_swap: bool,
}

/// Why a scope was not started. The difference decides the VM's fate: see
/// [`super::fc_cgroup::PlacementError`].
#[derive(Debug, PartialEq, Eq)]
pub(super) enum StartError {
    /// systemd was never asked, so nothing was created.
    NotAsked(String),
    /// systemd was asked and may have created units, also when it answered with
    /// an error or not in time.
    Asked(String),
}

/// Why a unit was not stopped.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum StopError {
    /// No systemd spoke: none in time, none on the bus, or the connection broke.
    /// Another request on this connection would fare no better.
    #[error("{0}")]
    NoAnswer(String),
    /// The request was answered, with an error. Another unit may still be stopped.
    #[error("{0}")]
    Refused(String),
}

/// A connection to the session bus. It closes when this is dropped.
pub(super) struct Bus(Channel);

impl Bus {
    /// Open it BEFORE taking a lock that others wait for: a silent bus takes all
    /// of [`CALL_TIMEOUT`], and never more.
    pub(super) fn open() -> Result<Self, String> {
        let address = session_address(
            std::env::var_os("DBUS_SESSION_BUS_ADDRESS"),
            std::env::var_os("XDG_RUNTIME_DIR"),
        )
        .ok_or("no session bus: neither DBUS_SESSION_BUS_ADDRESS nor XDG_RUNTIME_DIR is set")?;
        OPENERS.open(CALL_TIMEOUT, move |left| Self::open_at(&address, left))
    }

    /// `timeout` starts once the kernel has connected: see [`Openers`].
    fn open_at(address: &str, timeout: Duration) -> Result<Self, String> {
        // Never `get_private`: without an address in the environment it looks for
        // a bus by means of its own.
        let bus =
            Channel::open_private(address).map_err(|e| format!("open the session bus: {e:?}"))?;
        // Not `Channel::register`, which sends the same message: it waits as
        // [`call`] says, and holds a lock of the library meanwhile that every other
        // registration in this process needs, the keyring's too.
        let hello = Message::call_with_args(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            (),
        );
        call(&bus, hello, timeout).map_err(|e| format!("register on the session bus: {e:?}"))?;
        Ok(Self(bus))
    }

    /// Start `scope`. systemd answers when it has accepted the job, not when the
    /// process has moved: the caller waits for that.
    pub(super) fn start_scope(self, scope: &Scope) -> Result<(), StartError> {
        call(&self.0, start_message(scope), CALL_TIMEOUT).map_err(|error| start_error(&error))
    }

    /// Stop `unit`. A unit that systemd does not know is stopped already.
    pub(super) fn stop_unit(&self, unit: &str) -> Result<(), StopError> {
        let message = manager_call("StopUnit").append2(unit, "replace");
        match call(&self.0, message, CALL_TIMEOUT) {
            Ok(()) => Ok(()),
            Err(error) if is_unknown_unit(&error) => Ok(()),
            Err(error) => Err(stop_error(unit, &error)),
        }
    }
}

/// Send `message` and wait for the answer to it, `timeout` in all.
///
/// Not `Channel::send_with_reply_and_block`: its limit starts only once the
/// message has left, and before the bus has let us in, it cannot leave. On a bus
/// that takes connections and never answers, that call does not return.
///
/// An error of its own is named so that [`stop_error`] reads it as no answer.
fn call(bus: &Channel, message: Message, timeout: Duration) -> Result<(), Error> {
    let broken = |why: &str| Error::new_custom("org.freedesktop.DBus.Error.Disconnected", why);
    let deadline = Instant::now() + timeout;
    let serial = bus
        .send(message)
        .map_err(|()| broken("the message cannot be queued"))?;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::new_custom(
                "org.freedesktop.DBus.Error.NoReply",
                "no answer in time",
            ));
        }
        if let Some(mut answer) = bus
            .blocking_pop_message(left)
            .map_err(|e| broken(e.message().unwrap_or_default()))?
            && answer.get_reply_serial() == Some(serial)
        {
            return answer.as_result().map(drop);
        }
    }
}

/// The session bus's address, for the library to read: `DBUS_SESSION_BUS_ADDRESS`
/// as it is, else the socket `bus` in the runtime directory.
fn session_address(bus: Option<OsString>, runtime_dir: Option<OsString>) -> Option<String> {
    let set = |value: Option<OsString>| {
        value
            .and_then(|v| v.into_string().ok())
            .filter(|v| !v.is_empty())
    };
    set(bus).or_else(|| set(runtime_dir).map(|dir| format!("unix:path={dir}/bus")))
}

/// A call to systemd's manager that does not make the bus start a systemd: where
/// none is running, the bus says so.
fn manager_call(method: &str) -> Message {
    let mut message = Message::call_with_args(
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        method,
        (),
    );
    message.set_auto_start(false);
    message
}

type Property = (&'static str, Variant<Box<dyn RefArg>>);

fn start_message(scope: &Scope) -> Message {
    fn property(name: &'static str, value: impl RefArg + 'static) -> Property {
        (name, Variant(Box::new(value)))
    }
    let mut properties = vec![
        property("Description", scope.description.clone()),
        property("Slice", scope.slice.clone()),
        property("Delegate", true),
        property("MemoryAccounting", true),
        property("CPUAccounting", true),
        property("IOAccounting", true),
        property("TasksAccounting", true),
        property("DefaultDependencies", false),
        // With the scope, not after it: the process is never in it without them.
        property("MemoryMax", scope.memory_max),
        property("PIDs", vec![scope.pid]),
    ];
    if scope.no_swap {
        properties.push(property("MemorySwapMax", 0u64));
    }
    // The last argument, units to start with this one, is always empty.
    let no_more_units: Vec<(&str, Vec<Property>)> = Vec::new();
    manager_call("StartTransientUnit")
        .append2(scope.unit.as_str(), "replace")
        .append2(properties, no_more_units)
}

/// Two errors come from the bus and mean that no systemd got the request.
/// After any other, a timeout included, systemd may have acted on it.
fn start_error(error: &Error) -> StartError {
    let detail = format!("start the scope: {error:?}");
    match error.name() {
        Some(
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner",
        ) => StartError::NotAsked(detail),
        _ => StartError::Asked(detail),
    }
}

/// Told by the names that [`call`] and the bus use when no systemd spoke.
fn stop_error(unit: &str, error: &Error) -> StopError {
    let detail = format!("stop {unit}: {error:?}");
    match error.name() {
        Some(
            "org.freedesktop.DBus.Error.NoReply"
            | "org.freedesktop.DBus.Error.Disconnected"
            | "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner",
        ) => StopError::NoAnswer(detail),
        _ => StopError::Refused(detail),
    }
}

fn is_unknown_unit(error: &Error) -> bool {
    error.name() == Some("org.freedesktop.systemd1.NoSuchUnit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::messageitem::MessageItem;

    /// Every name, type and value that systemd gets, with and without swap
    /// accounting on the host.
    #[test]
    fn a_scope_is_asked_for_with_its_limits_in_the_same_message() {
        fn variant(value: MessageItem) -> MessageItem {
            MessageItem::Variant(Box::new(value))
        }
        for no_swap in [true, false] {
            let message = start_message(&Scope {
                unit: "a.scope".into(),
                slice: "a.slice".into(),
                description: "a VM".into(),
                pid: 4711,
                memory_max: 5_000_000_000,
                no_swap,
            });
            assert_eq!(
                message.destination().as_deref(),
                Some("org.freedesktop.systemd1")
            );
            assert_eq!(message.path().as_deref(), Some("/org/freedesktop/systemd1"));
            assert_eq!(
                message.interface().as_deref(),
                Some("org.freedesktop.systemd1.Manager")
            );
            assert_eq!(message.member().as_deref(), Some("StartTransientUnit"));
            assert!(!message.get_auto_start());

            let items = message.get_items();
            let types: Vec<String> = items.iter().map(|i| i.signature().to_string()).collect();
            assert_eq!(types, ["s", "s", "a(sv)", "a(sa(sv))"]);
            assert_eq!(items[0], MessageItem::Str("a.scope".into()));
            assert_eq!(items[1], MessageItem::Str("replace".into()));
            let mut expected = vec![
                ("Description", MessageItem::Str("a VM".into())),
                ("Slice", MessageItem::Str("a.slice".into())),
                ("Delegate", MessageItem::Bool(true)),
                ("MemoryAccounting", MessageItem::Bool(true)),
                ("CPUAccounting", MessageItem::Bool(true)),
                ("IOAccounting", MessageItem::Bool(true)),
                ("TasksAccounting", MessageItem::Bool(true)),
                ("DefaultDependencies", MessageItem::Bool(false)),
                ("MemoryMax", MessageItem::UInt64(5_000_000_000)),
                (
                    "PIDs",
                    MessageItem::new_array(vec![MessageItem::UInt32(4711)]).unwrap(),
                ),
            ];
            if no_swap {
                expected.push(("MemorySwapMax", MessageItem::UInt64(0)));
            }
            let expected: Vec<MessageItem> = expected
                .into_iter()
                .map(|(name, value)| {
                    MessageItem::Struct(vec![MessageItem::Str(name.into()), variant(value)])
                })
                .collect();
            assert_eq!(items[2], MessageItem::new_array(expected).unwrap());
        }
    }

    #[test]
    fn the_session_bus_is_the_named_one_else_the_runtime_directorys() {
        let cases = [
            (
                Some("unix:path=/x;unix:abstract=y"),
                Some("/run/user/7"),
                Some("unix:path=/x;unix:abstract=y"),
            ),
            (None, Some("/run/user/7"), Some("unix:path=/run/user/7/bus")),
            (
                Some(""),
                Some("/run/user/7"),
                Some("unix:path=/run/user/7/bus"),
            ),
            (Some("unix:path=/x"), None, Some("unix:path=/x")),
            (None, Some(""), None),
            (None, None, None),
        ];
        for (bus, runtime_dir, expected) in cases {
            assert_eq!(
                session_address(bus.map(Into::into), runtime_dir.map(Into::into)).as_deref(),
                expected,
                "{bus:?} {runtime_dir:?}"
            );
        }
    }

    /// A bus that takes connections and says nothing is given up in the time we
    /// set, and meanwhile keeps no other connection of this process waiting.
    #[test]
    fn a_silent_bus_costs_its_own_caller_only_the_time_we_set() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("bus");
        let silent = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let address = format!("unix:path={}", socket.display());
        let open = |timeout| {
            let (address, (done, result)) = (address.clone(), std::sync::mpsc::channel());
            std::thread::spawn(move || done.send(Bus::open_at(&address, timeout).err()));
            result
        };
        let slow = open(Duration::from_secs(60));
        // Give the first one time to be waiting.
        assert!(slow.recv_timeout(Duration::from_millis(500)).is_err());
        let quick = open(Duration::from_millis(100)).recv_timeout(Duration::from_secs(10));
        // Ends the first one too, before an assertion.
        drop(silent);
        let slow = slow.recv_timeout(Duration::from_secs(10));
        assert!(matches!(quick, Ok(Some(_))), "held up: {quick:?}");
        assert!(matches!(slow, Ok(Some(_))), "{slow:?}");
    }

    /// A bus with a full queue does not even let the kernel connect. Its caller
    /// still gets its time back, and the thread ends with the bus.
    #[test]
    fn a_bus_with_a_full_queue_costs_its_caller_only_the_time_we_set() {
        use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
        static OPENERS: Openers = Openers::new();
        let busy = || *OPENERS.busy.lock().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("bus");
        let full = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        // Room for one connection, and that one is taken.
        rustix::net::listen(&full, 0).unwrap();
        let _first = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        let probe = rustix::net::socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        assert_eq!(
            rustix::net::connect(&probe, &SocketAddrUnix::new(&socket).unwrap()),
            Err(rustix::io::Errno::AGAIN),
            "the queue is not full, so this test shows nothing"
        );

        let address = format!("unix:path={}", socket.display());
        let (done, result) = mpsc::channel();
        std::thread::spawn(move || {
            let opened = OPENERS.open(Duration::from_millis(100), move |left| {
                Bus::open_at(&address, left)
            });
            done.send(opened.err())
        });
        let opened = result.recv_timeout(Duration::from_secs(10));
        let left_behind = busy();
        // Ends the wait in the kernel, before an assertion.
        drop(full);
        let deadline = Instant::now() + Duration::from_secs(10);
        while busy() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(opened, Ok(Some(_))), "held up: {opened:?}");
        assert_eq!(left_behind, 1, "the thread was not waiting in the kernel");
        assert_eq!(busy(), 0, "the thread did not end with the bus");
    }

    /// Callers that come while no opening returns add no more threads than
    /// [`MAX_OPENERS`], and each still gets its time back. Once the openings
    /// return, their places are free again.
    #[test]
    fn openings_that_do_not_return_are_bounded_in_number() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static OPENERS: Openers = Openers::new();
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        static STUCK: Mutex<()> = Mutex::new(());
        let open = |timeout| {
            OPENERS
                .open(timeout, |_| {
                    STARTED.fetch_add(1, Ordering::SeqCst);
                    drop(STUCK.lock().unwrap());
                    Err("returned".into())
                })
                .err()
                .unwrap()
        };

        let stuck = STUCK.lock().unwrap();
        for _ in 0..MAX_OPENERS + 2 {
            assert_ne!(open(Duration::from_millis(20)), "returned");
        }
        // The threads may still be on their way, also one too many.
        let deadline = Instant::now() + Duration::from_secs(10);
        while STARTED.load(Ordering::SeqCst) < MAX_OPENERS && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        let started = STARTED.load(Ordering::SeqCst);
        drop(stuck);
        assert_eq!(started, MAX_OPENERS);
        assert_eq!(open(Duration::from_secs(10)), "returned");
    }

    /// Creates that come together do not wait for each other's openings. Each
    /// opening here returns only once all of them have started.
    #[test]
    fn creates_that_come_together_open_their_connections_at_once() {
        const TOGETHER: usize = 12;
        static OPENERS: Openers = Openers::new();
        static STARTED: Mutex<usize> = Mutex::new(0);
        static ONE_MORE: Condvar = Condvar::new();
        let callers: Vec<_> = (0..TOGETHER)
            .map(|_| {
                std::thread::spawn(|| {
                    let opened = OPENERS.open(Duration::from_secs(10), |left| {
                        let mut started = STARTED.lock().unwrap();
                        *started += 1;
                        ONE_MORE.notify_all();
                        let (started, _) = ONE_MORE
                            .wait_timeout_while(started, left, |started| *started < TOGETHER)
                            .unwrap();
                        Err(format!("{} started", *started))
                    });
                    opened.err().unwrap()
                })
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.join().unwrap(), "12 started");
        }
    }

    /// Only the bus's own "no such service" proves that systemd was not asked.
    /// A timeout (`NoReply`) proves nothing.
    #[test]
    fn a_failed_start_may_have_made_units_unless_no_systemd_was_there() {
        for (name, asked) in [
            ("org.freedesktop.DBus.Error.ServiceUnknown", false),
            ("org.freedesktop.DBus.Error.NameHasNoOwner", false),
            ("org.freedesktop.DBus.Error.NoReply", true),
            ("org.freedesktop.DBus.Error.Disconnected", true),
            ("org.freedesktop.DBus.Error.AccessDenied", true),
            ("org.freedesktop.systemd1.UnitExists", true),
        ] {
            let got = start_error(&Error::new_custom(name, "why"));
            assert_eq!(matches!(got, StartError::Asked(_)), asked, "{name}");
            let (StartError::Asked(detail) | StartError::NotAsked(detail)) = got;
            assert!(detail.contains(name) && detail.contains("why"), "{detail}");
        }
    }

    /// An error that systemd itself sends leaves the next unit worth asking for.
    #[test]
    fn a_stop_is_unanswered_only_if_no_systemd_spoke() {
        for (name, unanswered) in [
            ("org.freedesktop.DBus.Error.NoReply", true),
            ("org.freedesktop.DBus.Error.Disconnected", true),
            ("org.freedesktop.DBus.Error.ServiceUnknown", true),
            ("org.freedesktop.DBus.Error.NameHasNoOwner", true),
            ("org.freedesktop.DBus.Error.AccessDenied", false),
            ("org.freedesktop.DBus.Error.Failed", false),
            ("org.freedesktop.systemd1.UnitMasked", false),
        ] {
            let got = stop_error("a.slice", &Error::new_custom(name, "why"));
            assert_eq!(matches!(got, StopError::NoAnswer(_)), unanswered, "{name}");
            let detail = got.to_string();
            assert!(
                detail.contains("a.slice") && detail.contains(name) && detail.contains("why"),
                "{detail}"
            );
        }
    }

    #[test]
    fn only_an_unknown_unit_counts_as_stopped() {
        for (name, unknown) in [
            ("org.freedesktop.systemd1.NoSuchUnit", true),
            ("org.freedesktop.systemd1.UnitMasked", false),
            ("org.freedesktop.DBus.Error.NoReply", false),
            ("org.freedesktop.DBus.Error.ServiceUnknown", false),
        ] {
            assert_eq!(
                is_unknown_unit(&Error::new_custom(name, "")),
                unknown,
                "{name}"
            );
        }
    }
}
