# future/0310 — The app's Connect handshake has no deadline against a hung daemon

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not a release gate. `daemon_connect`
> (`app/src-tauri/src/daemon.rs`) takes the app's one session slot and holds
> it through `connect_into`'s handshake. That handshake is the socket
> connect, then `OpenSession`, then a `Ping`, then closing the replaced
> session. Each step is a `round_trip` with no deadline. A daemon that
> accepts the connection but never answers (hung, or stopped under a
> debugger) keeps the slot forever, so "Connecting…" never ends and every
> Connect button stays disabled. Every other command that needs the slot
> queues behind it. A Linux refresh refuses with the busy-slot text after
> its 1 s slot bound (the gortyn/phase-7 Astra round's refresh bound). The
> only way out is to restart the app. Plain `daemon_status` (`status_of`)
> also pings with no deadline, but it does not hold the operation lock.
> Found by the Astra round's last verifier, outside that round's scope;
> it predates gortyn/phase-7.
> **Trigger:** (1) the next change to the app's daemon connection or
> session code (`daemon.rs`); (2) a reported "Connecting…" that never ends;
> (3) the Linux packaging or updater work, which leans on Restart/Refresh
> against a daemon that may be hung.
> **Related:** `docs/prds/gortyn/phase-7-code-security-review.md` (§Addendum,
> the unpinned list); `app/src-tauri/src/daemon.rs` (`daemon_connect`,
> `connect_into`, `status_of`, `status_within`); `app/src-tauri/src/systemd.rs`
> (`start_refresh`'s bounded read).

## What is known

- `round_trip` matches no request id, so a bare timeout around one leaves
  the cancelled request's reply for the next command. The refresh bound
  (`status_within`) therefore closes the session on a ping timeout instead
  of carrying on. A Connect deadline has to do the same.
- After a refresh's ping timeout the session is closed, and the app shows
  Connect. Against a daemon that is still hung, Connect then hangs as
  described above.

## Candidate fixes

1. **The root fix, in `round_trip`** (#675's round-1 review, the
   `daemon.rs:473` thread). Match each reply to the request id it answers.
   Discard a stale reply, and keep the request-id-0 shutdown notice. Give
   `round_trip` one deadline. Then:
   - every caller is bounded in one place: Connect's handshake,
     `status_of`, the refresh;
   - a timed-out request no longer forces the session closed, so the
     refresh bound's session close, and the daemon-side jobs and session
     capabilities it costs, go away;
   - `status_within`'s split between the slot wait and the ping, and its
     timed tests, can shrink.
   The cost is a change to the one transport every app command uses. It
   needs its own review.
2. **The narrow fix.** Bound each handshake step, or the whole handshake,
   with a deadline. On expiry, drop the half-open transport, release the
   slot, and report "the daemon did not answer". Never reuse a transport
   whose request timed out.

Either fix is pinned with the hung-daemon rig the refresh-bound tests use.
The bound's value needs a basis: the refresh bound borrows 2 s from the
app's and the daemon's probe deadlines.
