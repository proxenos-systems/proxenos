# owed/release-readiness/t9/178 — A daemon started at a Linux login can lose its first start to the password store

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: the service's own restart heals it, and by the numbers below it does not stop trying.
> **Filed:** 2026-12-26 — the AppImage run of `t9/177`, #1090
> **Fixed:** c582f5198bced963a9eea910f204f324357762ee (2026-12-31) — shipped crates/proxenos-daemon/src/main.rs::put_when_store_is_there; deviation no real login and no real password prompt was seen, both are read from the code, and a closed prompt still comes back at each start (t9/191); pin crates/proxenos-daemon/src/main.rs::a_store_that_comes_late_is_waited_for; run 20261231-185514Z-21183-000000 MET 3/4; applies when proxd runs on Linux with the keyring backend

## The gap

At start, `proxd` writes, reads and deletes one test entry in the password store, and refuses to start when that fails (`run_backend_doctor`, `crates/proxenos-daemon/src/main.rs`). It tries once and does not wait. The login service starts it with the session (`After=default.target`, `unit_contents` in `app/src-tauri/src/systemd.rs`), and nothing there waits for the password store.

**Seen once,** in one new login on one Linux desktop. The first start ended with "backend doctor put failed (backend kind: keyring)", caused by "DBus error: The name is not activatable". The service started `proxd` again 2 seconds later (`Restart=on-failure`, `RestartSec=2`), and the same check passed. No password was asked for. Which program answers for the store there, and why it came later, was not looked at.

**Can the restarts run out?** By default systemd refuses a sixth start within 10 seconds of the first, and the service file sets no limit of its own. Between two starts lie 2 seconds and the time that the failed start took, so the sixth comes more than 10 seconds after the first, and systemd then counts afresh. In the run the two starts were 2.2 seconds apart, which puts the sixth at 11. So the restarts alone do not meet the limit, and `proxd` comes up when the store does. This is by the numbers and systemd 262's source, not by a run.

## Bounds

- The margin is thin: five times the length of a failed start. One more start from elsewhere in those 10 seconds, such as Restart in the app, a shorter `RestartSec`, or a system whose default limit is stricter, can meet the limit. The daemon then stays down until somebody starts it.
- Until the store answers there is no daemon, and an app that is opened in that time does not connect.
- Older than #1090: the check and these lines of the service file are the same before it. `tools/selfhost` writes the same lines.
- How often it happens is not known.

## Candidate fix

Not chosen:
- `proxd` waits a bounded time for a store that is not there yet, and refuses as today after it.
- The service file starts `proxd` later, once the desktop's session is up. What to wait for differs between desktops, and a seat without one must still start.
- The service file sets its own start limit, so that no default can end the restarts.

**What shipped (2026-12-31).** `proxd` waits up to 10 seconds for a password store that is not there yet, on Linux only, and refuses as before after that (rr-operator-3659). It waits with a read of the test entry, only while the answer is `BackendError::Unavailable`, and writes the entry once, only when the store says that there is no such entry (`put_when_store_is_there`): the write can open the password prompt, and a closed prompt arrives as `Unavailable` too. A write that fails after the read is not tried again; the service starts `proxd` again after 2 seconds. Both files that write the login service, the app's and `tools/selfhost`, set `StartLimitIntervalSec=0`, so no default limit ends the restarts.

Not checked: KeePassXC with a locked database; what follows is by the source of its 2.7.9, and nobody has seen it. A search, which is what the read does, opens the unlock dialog, and `dbus-secret-service` waits 2 seconds for the answer. So a start can give up after about 12 seconds with the dialog open. If a person presses Cancel while a read waits, the search finds nothing and the write follows, which opens the dialog again: for its own search, to unlock the database, and for the new entry. So a person who cancels each at once sees four in one start; before this fix it was three. After a Cancel in the half second between two reads the next read opens it again, and one start has up to five such reads. That is with t9/191.

**Proved by panoptest:**
- The seven tests of the wait, at c582f519 on macOS: control 20261231-185447Z-12791-000000 VIOLATED, none failed. Each of these MET: no wait 20261231-185514Z-21183-000000, 4 failed; a wait twice as long 20261231-185457Z-16539-000000, 2 failed; an answer of `PermissionDenied` waited for 20261231-185506Z-18964-000000, 2 failed; the write repeated 20261231-185523Z-22167-000000, 1 failed; a write after any answer of the read 20261231-185531Z-27209-000000, 1 failed; a read also where there is no wait 20261231-185540Z-31764-000000, 1 failed; a refused read written over 20261231-185549Z-36780-000000, 1 failed.
- The service file of `tools/selfhost`: 20261231-185558Z-42176-000000 MET; without the line 20261231-185558Z-42512-000000 VIOLATED. The evidence of these two is the exit code only; the second printed `FAIL unit: [Unit] StartLimitIntervalSec=None`.
- The app's service file, on Linux: control 20261231-185545Z-2091173-000000 VIOLATED, none failed; without the line 20261231-185559Z-2095460-000000 MET, 1 failed.

**Seen on Linux** on 2026-12-31, by a script, with a real `proxd` and gnome-keyring 40.0 in an Ubuntu 22.04 container, on a session bus of their own. A store that came 3 seconds after `proxd` was waited for (3,099 ms), and `proxd` then listened. Without a store it ended after 10,047 ms with `backend doctor probe failed`. With the store there from the start it did not wait. With a locked store and no program that can show its password prompt, `proxd` asked the store for one prompt and ended after 0.1 seconds. An earlier form of this fix, which repeated the write and was never on `main`, asked 20 times in 10 seconds. With a store that has no default collection `proxd` ended at once: t9/192. The store ran without the file right (`cap_ipc_lock`) that its package can give it.

**The error is not the same word for word.** The login of 2026-12-26 said "The name is not activatable". The bus in the container says that no service file provides the name. Both arrive as `Unavailable`.
