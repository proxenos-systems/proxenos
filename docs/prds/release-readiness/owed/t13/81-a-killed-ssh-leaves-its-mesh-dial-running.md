# owed/release-readiness/t13/81 — a killed ssh leaves its mesh dial running on Unix

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution (DIST-12)**: before a macOS or Linux proxd bundle
> goes outside the PBC, the artifacts that ship `proxenos-ssh` for Unix. It does not gate the
> AppImage, the DMG or an external TestFlight build of LLM Root, which do not carry it, nor the
> Windows bundle, whose dial already ends when its input does.
> **Filed:** 2026-11-10 — the rr-owed-t13-81 builder, from the operator's decision of 2026-11-10; number assigned by proxenos-cf
> **Fixed:** PR #843 (2026-11-10), PR #1022 (2026-12-22) — shipped crates/proxenos-ssh/src/dial.rs::stdout_reader_gone; deviation the Linux proof is a test that CI's `linux` job runs, two daemons on one machine over loopback iroh, and not the run on the live mesh that rr-dial-leak-fix-2 asked for, by the operator's decision (rr-dial-leak-fix-7), so two machines, a relay path and a release build are not covered on Linux; pin crates/proxenos-daemon/tests/integration/ssh_e2e/killed_ssh.rs::a_killed_ssh_ends_its_dial_and_frees_the_target; run 20261223-003558Z-12331-000000 MET 0/1; applies when an ssh on macOS or Linux dies without signalling its ProxyCommand

## The gap

On Unix, when an ssh to a `.mesh` host dies without signalling its ProxyCommand (a `kill -9`, a
crash), its `proxenos-ssh dial` keeps running. It holds its daemon connection, the mesh stream
and the target's sshd connection until the target next sends a byte or closes. A silent target
(an idle shell, a quiet long-running command) keeps it up for as long as it stays silent.

- **By design, stdin EOF does not end the relay on Unix** (`crates/proxenos-ssh/src/dial.rs:9-14`,
  `:355-361`). The wire has no half-close frame, and ending on EOF would discard the target's last
  bytes for a piped driver (`docs/future/0146`). The dial relies on OpenSSH signalling the
  ProxyCommand at session end; a SIGKILLed ssh signals nothing.
- **The only other local notice is a failed write** (`dial.rs:365-374`). The relay races the
  daemon read against the stdout worker's exit, and the worker exits only when a write to stdout
  fails, so a dead ssh is noticed at the target's next byte, not before.
- **The docs say nothing lingers.** Four sites say so, in two ways:
  - True for an ssh that exits or is TERM'd, not for one that is killed: `dial.rs:11-12` and the
    crate README ("Not a netcat", `crates/proxenos-ssh/README.md:251-252`), "Under OpenSSH the
    ProxyCommand's lifetime is signal-terminated at session end, so nothing lingers".
  - False for every ssh: `relay`'s doc, `dial.rs:254-257`, says ssh going away (stdout EPIPE)
    "ends the relay at once even when the target is silent", and the test doc at
    `dial.rs:506-510` says "ssh going away is noticed WITHOUT the target's help". The EPIPE needs
    a write, and a write needs a byte from the target: the notice comes at the target's next
    byte. The test drops the stdout worker's receiver by hand; while the relay is live,
    production drops it only after a failed write (the worker's other exit, on the sender's
    drop, comes after the relay ends, `dial.rs:281-285`). So the test proves the race arm, not
    the notice.
- **`future/0146`'s Blocking line** reads "Not blocking OpenSSH, which ends a `ProxyCommand` at
  session end"; a killed ssh ends nothing. It now carries a dated pointer here.

## Why a low item gates the beta

Severity low, gated by the operator's decision (rr-owed-t13-81-2): a tester whose ssh is killed
or crashes keeps a hidden process holding a mesh stream and the target's session, and nothing
tells them it is there.

## Reproduction

Measured 2026-11-10 00:54-00:55 PST on mac-dev (macOS 27.2, OpenSSH_10.5p1), the selfhost seat's
`proxenos-ssh`, target the `odin-dev` alias (odin's `.mesh` name, dialed through the ProxyCommand
`proxenos-ssh enable` writes). One script, signalling only the ssh it started and the dial whose
parent was that ssh:

- **Kill (arm A).** `ssh -o BatchMode=yes odin-dev 'sleep 75'`, then `kill -9` of the ssh only,
  5 s after its start. Before the kill the dial's parent was the ssh and both shared one process
  group; its stdin and stdout were pipes to the ssh. 8 s after the kill the dial was still
  running, its parent now launchd, its pipes without a peer (`lsof`). It was not signalled; it
  exited by itself 70 s after the kill, when the target's `sleep 75` ended.
- **Terminate (arm B, the control).** The same with `kill -TERM` of the ssh: 8 s later no dial was
  left.
- Two dials not part of this item were running at the start and were not signalled: another
  session's live ssh, which ended on its own during the run, and the transport of a persisted
  ControlMaster (below). After both arms, `pgrep -fl 'proxenos-ssh .*dial'` showed only the
  latter.
- Not measured: Linux; a silent target past the 70 s window; the target-side sshd processes (a
  remote `sleep` outlived the session in arm B too, so the `sleep` seen on odin during arm A
  proves nothing about the sshd session).

**A second instance, not measured here.** The session-start orphan report named a dial on mac-dev
from an ssh started in another worktree, its parent gone; it had run about 8.5 h when it was
stopped by hand on 2026-11-10, before it was inspected. What ended its ssh was not established.

## What lingers

- **The local process and its daemon session.** The dial holds its IPC connection to proxd and
  the tag-102 relay on it.
- **The mesh stream.** The tag-102 door holds no per-door stream cap (it passes no slot,
  `crates/proxenos-kernel/src/dispatch/ssh.rs:158-160`; the cap is the egress `.mesh` branch's).
  The stream is one of the transport's 100 concurrent incoming bidirectional streams on the
  peer's connection (noq's default, which iroh does not override,
  `crates/proxenos-mesh/src/ssh_agent.rs:206-208`).
- **The target's sshd connection.** The target-side relay to its sshd stays open while the
  stream does, so the sshd session is held (from the code; not measured on the target).
- **The same relay as `owed/release-readiness/t13/14`.** A leftover dial is the tag-102 relay
  with no live driver. Before t13/14's fix (4d818649) that relay checked its `SshDial` once, at
  the dial, so a leftover dial also outlived a revoke made from another session; since the fix
  a revoke of that dial's own `SshDial` ends it. Expiry does not: `proxenos-ssh dial` mints its
  `SshDial` with no expiry, and a leftover dial keeps its session open
  (`crates/proxenos-ssh/src/dial.rs`, `issue_dial_capability`).

## Bounds

- Unix only. On Windows stdin EOF already ends the relay (below).
- It needs an ssh that dies without signalling its ProxyCommand. An ssh that exits, or is
  TERM'd, ends its dial (arm B).
- The bound: until the target next sends a byte or closes. The code ends the relay at the first
  failed write to stdout (`dial.rs:365-374`), so any byte from the target ends it; the run
  measured only the end of the target's command (arm A), not a lone byte.
- The other ends: SIGTERM to the dial by hand (`proxenos-ssh` installs no signal handler, so
  the default action ends it; "Until the fix"), a revoke of the dial's `SshDial` from another
  session (since owed/release-readiness/t13/14's fix), and proxd stopping, which ends the relay it
  serves (the end `owed/release-readiness/t13/14`'s Bounds names for the same relay).

## The Windows precedent, and why it does not carry over as is

On Windows the dial ends the relay at stdin EOF or a stdin read error (#767, 2026-10-26: EOF in
22f6457d, the read error in its delta 3d5f38c2; `dial.rs:16-26`, `future/0146`), recorded
under `owed/gortyn/phase-8/04`, since promoted to `future/0322`. No signal reaches a
ProxyCommand whose ssh.exe died, and Win32-OpenSSH closes the ProxyCommand's stdin only when
ssh.exe is exiting or dead, so the shipped driver loses no byte it still wants. A piped manual
driver there loses whatever the target sends after its input ends, with exit 0 (README "Not a
netcat").

On Unix the same rule would end a piped driver's relay at its input's end
(`printf … | proxenos-ssh dial host`), discarding the reply that the Unix design keeps
(`future/0146`). The dead-ssh case needs a notice that the driver is gone, not that its input
ended.

## Candidate fixes (unverified)

- **Watch for the parent's death: wrong as is.** Linux `prctl(PR_SET_PDEATHSIG)`, or a macOS
  kqueue `EVFILT_PROC` / `NOTE_EXIT` on the parent or a `getppid()` poll, would end a LIVE dial
  under a persisted ControlMaster. With `ControlPersist`, ssh forks the master into the
  background and the ssh that spawned the dial exits. On mac-dev on 2026-11-10 (01:05 PST, `ps`
  and `lsof`) such a dial, the transport of a live shared connection, had parent pid 1, and its
  stdin pipe's other end was held by the forked master (`ssh: … [mux]`, parent pid 1 too). The
  parent is not the driver.
- **Watch stdout for its reader's close.** A dead ssh closes the read end of the dial's stdout
  pipe; a persisted master holds it, and a piped manual driver's reader (a terminal, the next
  process) stays. Measured by this item's filer on macOS 27.2 with a scratch pipe, 2026-11-10:
  a kqueue `EVFILT_WRITE` on the write end reports `EV_EOF` once the read end is closed.
  `poll(2)` is no quiet watch there: with no requested events it reports nothing, open reader or
  closed; with `POLLOUT` it reports `POLLHUP` once the reader is closed, but `POLLOUT` at once on
  a live, empty pipe. Linux not measured. Stdout may also be a file or a terminal, which never
  reports a gone reader.
- The fix's pin drives `relay` (or its stdout worker) over a real pipe whose read end is
  closed, while the target stays silent, and asserts the relay ends. That is a different rig
  from `relay_ends_when_the_stdout_worker_dies_under_a_silent_target` (`dial.rs:506-512`),
  which drives `relay_directions` over channels and never sees a pipe; it stays the shape of a
  silent target only. The fix also corrects the four sites under "The docs say nothing lingers".

## Until the fix

Let ssh exit by itself; stop it with SIGTERM, not SIGKILL. After a killed or crashed ssh to a
`.mesh` host, `pgrep -fl 'proxenos-ssh .*dial'` lists the dials. Parent pid 1 does not mark a
leftover: a persisted master's dial has it too. `lsof -a -p <pid> -d 0,1` does: a leftover's
two pipes show no peer (arm A after the kill), while a live dial's show a `->` peer: the ssh,
or the forked master, holds the other end.
SIGTERM ends a leftover.

## Progress (2026-11-10)

The fix landed in #843: on Unix the dial also ends its relay once no process holds the read end of
its stdout pipe. It was measured on macOS over the mesh with real OpenSSH (a killed ssh, a
ControlPersist session, 100 MB each way) and on Linux without the mesh (the odin gate's
`dial_exit.rs`, the pins, the splices and a 100 MB relay run). Before this item is Fixed, the Linux
kill and bulk leg over the mesh with real OpenSSH still has to run, after W2/W3, once an
ssh-admission grant with odin-dev as the dialer exists (rr-dial-leak-fix-2).
At 2026-12-12 that Linux live leg is still owed.

After the live leg, #843's review narrowed what ends silently: a broken pipe on a stdout pipe, and
only when the relay itself ended because its reader went away or the target closed cleanly
(rr-dial-leak-fix-4, -5).

## Closed (2026-12-22)

#1022 adds the proof that was missing on Linux, as four tests in `proxenos-daemon`'s `ssh_e2e` rig:
two real `proxd`s, a real sshd and stock OpenSSH. The operator decided that they may stand in for the
run on the live mesh (rr-dial-leak-fix-7).

**On Linux** (CI's `linux` job 158160848477 at 060ceb00, a self-hosted runner; the job fails a skip),
all four passed at the first try:

| Test | What must hold | Time |
|---|---|---|
| `a_killed_ssh_ends_its_dial_and_frees_the_target` | after SIGKILL to ssh under a silent target, the dial and the target's sshd session end by themselves | 2.1 s |
| `a_terminated_ssh_ends_its_dial` | the same after SIGTERM, the control | 2.0 s |
| `a_persisted_master_keeps_its_dial_until_it_exits` | under `ControlPersist` the dial outlives the ssh that started it and ends with the master | 5.1 s |
| `a_hundred_megabytes_cross_whole_each_way` | 100 MB down and 100 MB up arrive byte for byte | 8.2 s |

**The tests can fail.** One batch of `panoptest run discriminate` on macOS at 4a4ffbb8, which differs
from 060ceb00 in comments only; its predictions were fixed before it ran, and all nine runs came out
as predicted:

| Change to `dial.rs` | Tests | Result | Run |
|---|---|---|---|
| the relay ignores the watch (as before #843) | killed | MET 0/1 | 20261223-003558Z-12331-000000 |
| the same | the other three | VIOLATED 3/0 | 20261223-003634Z-36041-000000 |
| the dial also ends when its parent does | persisted | MET 0/1 | 20261223-003700Z-51662-000000 |
| the same | the other three | VIOLATED 3/0 | 20261223-003712Z-58974-000000 |
| any wake ends the watch | killed | MET 0/1 | 20261223-003735Z-71009-000000 |
| the same | terminated | MET 0/1 | 20261223-003744Z-80198-000000 |
| the same | persisted | MET 0/1 | 20261223-003752Z-90395-000000 |
| the same | 100 MB | MET 0/1 | 20261223-003800Z-1856-000000 |
| none (the control) | all four | VIOLATED 4/0 | 20261223-003808Z-14188-000000 |

With the third change no session gets started at all, so it does not show that the 100 MB test alone
would catch a watch that ends in the middle of a transfer.

**Not covered on Linux:** two machines, a relay path, a release build, and these changes to
`dial.rs`, which ran on macOS only. #843's own run on macOS went over the mesh.

Line references in this item's body are as of #840 (e1c13aa6).
