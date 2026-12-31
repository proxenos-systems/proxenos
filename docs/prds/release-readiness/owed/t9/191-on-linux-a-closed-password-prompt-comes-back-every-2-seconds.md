# owed/release-readiness/t9/191 — On Linux a closed password prompt comes back every 2 seconds

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None.
> **Filed:** 2026-12-31 — the fix of `t9/178`; the operator's decision (rr-operator-3681)

## The gap

At start, `proxd` writes a test entry into the password store. If the store is locked, the desktop asks for
its password, and `proxd` waits for as long as that prompt is open. If a person closes the prompt, `proxd`
ends with an error (`BackendError::Unavailable`: `keyring` drops the error of the closed prompt and then fails
to write into the store that is still locked). The login service starts it again 2 seconds later
(`Restart=on-failure`, `RestartSec=2`), and the prompt opens again, without an end. To say no for good, a
person has to switch the service off.

This comes from reading the code: `run_backend_doctor` in `crates/proxenos-daemon/src/main.rs`,
`map_keyring_err` in `crates/proxenos-credentials/src/backend/keyring.rs`, `unit_contents` in
`app/src-tauri/src/systemd.rs`, `set_secret` in `keyring` 3.6.3, and `dbus-secret-service` 4.1.0, which waits
up to a year for an answer to a prompt. Nobody has seen it on a Linux desktop.

## Bounds

- Older than the fix of `t9/178`. systemd's default limit, 5 starts in 10 seconds, did not end these restarts
  either: the pauses alone fill the 10 seconds. That fix sets no limit, so nothing else ends them now.
- With GNOME Keyring there is one prompt and no restart as long as it stays open. KeePassXC with a locked database
  opens its dialog up to three times in one start without that fix, and four times or more with it, by reading
  its 2.7.9; nobody has seen it (`t9/178`, "Not checked").
- When the store is locked and nothing can show the prompt, `proxd` ends after 0.1 seconds: seen in a container
  (`t9/178`, "Seen on Linux"). Not seen: a login over SSH.
- `tools/selfhost` writes the same lines.
- `proxenos-doctor probe` says after a closed prompt that no password store may be reachable, and the comments at
  `BackendError::PermissionDenied` and `map_keyring_err` name a locked store as `PermissionDenied`; for a write of a
  new entry it is `Unavailable`.

## Candidate fix

A longer pause after such a refusal, for example 60 seconds: the prompt then comes back about once a minute,
and a store that another program unlocks is found within about a minute. The number and how it feels want a
try on a real Linux desktop.

For KeePassXC, a wait that never searches: `proxd` asks the bus whether a program owns `org.freedesktop.secrets`
or can be started for it, and then writes once. That takes away the dialogs that the fix of `t9/178` added, not
the other three. It needs the `dbus` crate, which `proxenos-sandbox` uses, and a try with a real KeePassXC.

Not chosen: no new start after a closed prompt. `proxd` then stays off until somebody starts it by hand or
logs in again, also when the store is unlocked a minute later, and nothing says so.
