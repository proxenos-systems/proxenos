// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two requests that proxd makes of the user's systemd for a micro-VM:
//! start a transient scope around the VMM, and stop a unit.
//!
//! Each request opens a connection to the session bus of its own, and the
//! connection closes when the request ends. All of it blocks: call it from
//! `spawn_blocking`.

use dbus::arg::{RefArg, Variant};
use dbus::channel::Channel;
use dbus::{Error, Message};
use std::ffi::OsString;
use std::time::Duration;

/// How long systemd may take to answer one request. Opening the connection has
/// the bus library's own limit.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Start `scope`. systemd answers when it has accepted the job, not when the
/// process has moved: the caller waits for that.
pub(super) fn start_scope(scope: &Scope) -> Result<(), StartError> {
    let bus = connect().map_err(StartError::NotAsked)?;
    bus.send_with_reply_and_block(start_message(scope), CALL_TIMEOUT)
        .map(drop)
        .map_err(|error| start_error(&error))
}

/// Stop `unit`. A unit that systemd does not know is stopped already.
pub(super) fn stop_unit(unit: &str) -> Result<(), String> {
    let message = manager_call("StopUnit").append2(unit, "replace");
    match connect()?.send_with_reply_and_block(message, CALL_TIMEOUT) {
        Ok(_) => Ok(()),
        Err(error) if is_unknown_unit(&error) => Ok(()),
        Err(error) => Err(format!("stop {unit}: {error:?}")),
    }
}

fn connect() -> Result<Channel, String> {
    let address = session_address(
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS"),
        std::env::var_os("XDG_RUNTIME_DIR"),
    )
    .ok_or("no session bus: neither DBUS_SESSION_BUS_ADDRESS nor XDG_RUNTIME_DIR is set")?;
    // Never `get_private`: without an address in the environment it looks for a
    // bus by means of its own.
    let mut bus =
        Channel::open_private(&address).map_err(|e| format!("open the session bus: {e:?}"))?;
    bus.register()
        .map_err(|e| format!("register on the session bus: {e:?}"))?;
    Ok(bus)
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
