# owed/release-readiness/t9/178 — A daemon started at a Linux login can lose its first start to the password store

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: the service's own restart heals it, and by the numbers below it does not stop trying.
> **Filed:** 2026-12-26 — the AppImage run of `t9/177`, #1090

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
