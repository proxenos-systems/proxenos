# future/0322 — a Windows `ssh.exe` (Win32-OpenSSH) never exits after its session ends when its stdout is a pipe; first seen through `proxenos-ssh dial`

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking. Observed: a Windows script that runs a short (11-byte) command over a
> `.mesh` alias, or straight to an sshd, hangs when ssh.exe's stdout is a pipe, and outputs of
> 256 KiB and more stall even to a file. The hang happens without proxenos (no dial, no
> ProxyCommand); a part for the dial on the ProxyCommand path is not excluded, and the envelope is
> incomplete (see the bounds). Stdout to a file avoided it for short outputs in the runs measured.
> **Origin:** owed/gortyn/phase-8/04

*(Moved here from owed/gortyn/phase-8/04 on 2026-10-29, when the operator cut its follow-up and
promoted it; the As-built's status sentences are marked with the state that replaced them.)*

## The gap

L3's arm (3) ran Windows OpenSSH on mjolnir with the include `proxenos-ssh enable --identity-agent`
wrote (`ProxyCommand "…\proxenos-ssh.exe" dial -- "%h"`), against
`dustin@<odin-dev uuid>.mesh 'hostname; date -u +%FT%TZ'`. The session worked: odin-dev admitted it,
the signature was made at mac-dev, and the command's output arrived. Then `ssh.exe` never exited.

Measured (`../prds/gortyn/results/transcripts/M8.5/l3-04-arm3.txt`), 2026-10-22, the seat on `8d58fade`:

- At 22:31:31Z, two minutes after the output, `ssh.exe` and its child `proxenos-ssh.exe dial` were
  both running. On odin-dev the session's `sshd-session` was open, with no child process: the command
  had exited.
- Stopping `ssh.exe` (22:32:19Z) left `proxenos-ssh.exe dial` running for at least 5 s, its parent
  gone, and odin-dev's session still open.
- Stopping the dial (22:32:50Z) closed odin-dev's session at the same second ("Connection closed by
  127.0.0.1").

Not measured: which side keeps the stream open (the dial not relaying the remote close, or
`ssh.exe` waiting on its ProxyCommand), and whether an interactive session hangs the same way. The
macOS dialer through the bridge exits normally (L3 arm (4) and 8.4's P8-24, both from mac-dev).

## Bounds

The session itself works. What hangs is the client's exit, so a script that runs a command over a
`.mesh` alias from a Windows seat never returns, and the dial process outlives its parent.
(2026-10-29, the spike below: observed with ssh.exe's stdout a pipe and an 11-byte output, and with
outputs of 256 KiB and more even to a file. Not a complete envelope: console stdout, interactive
sessions and the sizes between were not measured, and one piped 64 KiB run exited 0.)

## As built (PR #767): the dial half only; the hang itself is NOT fixed

The owed item stayed **Follow-up** at #767 (promoted here 2026-10-29). #767 fixes only what happens AFTER ssh.exe is dead or stopped: the dial
no longer outlives it. The hang this item records is ssh.exe never exiting WHILE the dial is alive.
It is not reached by this change: a live ssh.exe holds the dial's stdin open, so no EOF arrives, and
a script that runs a short command over a `.mesh` alias from Windows still hangs when ssh.exe's
stdout is a pipe, and a large output stalls even to a file. The 2026-10-29 spike (below) found that trigger in Win32-OpenSSH's client itself:
it hangs with no dial and no ProxyCommand, against a real OpenSSH sshd too. None of the relay I/O
shapes it tried made ssh.exe exit 0; ending the dial frees it, with exit 255. The operator
set the fate on 2026-10-29: promoted here. **Next (ruling `rr-ph8-04-spike-3`):** the upstream
Win32-OpenSSH report ("Upstream report" below), due now that the newer client is measured. It waits
for the operator's go and the filing account.

Superseded: #767's round 1 (9d914c6e) made a Windows stdin read error a failure (exit 255) with its
own pins. That split was reverted in 3d5f38c2 (ruling `rr-ph8-04-5`): Rust std reports only some
pipe-gone codes as EOF, so it could fail on this fix's own main path. Its pins went with it.

- **What shipped.** On Windows, local stdin EOF ends `dial`'s relay with exit 0
  (`crates/proxenos-ssh/src/dial.rs`, `relay_directions`). The dial closes its daemon connection on
  that EOF, so the mesh stream and the target's session no longer outlive a dead or stopped ssh.exe.
  No signal reaches a Windows ProxyCommand, and Win32-OpenSSH closes the ProxyCommand's stdin only
  on its way out, then `TerminateProcess`es it (PowerShell/openssh-portable `latestw_all`: `ssh.c`,
  `ssh_packet_free` then `ssh_kill_proxy_command`; `sshconnect.c:340-347`;
  `win32compat/signal_sigchld.c:178-195`). A stdin READ ERROR ends it the same way. That half is not
  new code: it is the stdin reader's `Ok(0) | Err(_) => return`, identical to 439f3d6e's
  (2026-08-24; round 1 changed it, 3d5f38c2 restored it), now ending the relay on Windows. It is
  inherited and UNPINNED by this PR; only EOF is pinned (below).
  (2026-11-10: when the driver also closes the dial's stdout and a write of the target's bytes
  fails, the dial can instead print one `stdout:` line and exit 255; measured with a stub driver,
  not with Win32-OpenSSH: `owed/release-readiness/t13/82`.)
- **The deviation.** The fix is Windows-only (shape B, arbiter PROCEED `rr-ph8-04-2`, provisional
  until #767's review). Unix keeps future/0146's contract that the relay outlives stdin EOF. The
  hang itself is NOT fixed: see the measurement below.
- **The ssh.exe half, measured (2026-10-27 05:25–05:33Z, operator ruling `rr-ph8-04-2` Q2 (ii);
  transcript `../prds/gortyn/results/transcripts/owed-8-04-q2-live-run.txt`).** Through the bridge from
  mjolnir to odin-dev, with mjolnir's fleet key authorized on odin-dev for that run only, the hang
  reproduced 4 of 4: the installed dial and #767's fixed dial, each with ssh.exe's stdin held open
  and with `-n`. ssh.exe printed the output and was still alive with its dial at 30 s. Closing its
  stdin and `-n` changed nothing; stopping the dial ended ssh.exe within ~70 ms. So it is not
  ssh.exe's own stdin (L3's case (a) is ruled out). In the four runs ssh.exe stalls before its
  final DISCONNECT reaches the dial (its `-vvv` ends at `send packet: type 1`, and the write error
  232 is logged only once the dial is gone). In a fifth run with a traced diagnostic dial (never
  committed) it stalls reading: the dial wrote the server's 220-byte reply to ssh.exe's pipe and
  that write completed, its own stdin read pending, but ssh.exe never logged receiving it. The
  candidate cause named here, the dial's Rust std synchronous stdio on Win32-OpenSSH's
  FILE_FLAG_OVERLAPPED pipe ends, was ASSUMED. The spike below does not support it as the cause:
  ssh.exe hangs with no dial at all, and on the ProxyCommand path every relay I/O shape tried hung
  alike, Win32-OpenSSH's own `ssh -W` included. It does not explain this fifth run's read-side
  stall, which matches neither of the spike's stall points, nor why a 1 MiB output stalled earlier
  through the dial (160 KiB) than direct (192 KiB); the alternative relay shapes ran once each,
  with `-n`. So the dial is not needed for the hang, but a part for it on the ProxyCommand path is
  not excluded.
- **The ssh.exe half, localized (2026-10-29 19:10–21:16Z, the stdio spike on mjolnir, no mesh;
  transcript `../prds/gortyn/results/transcripts/owed-8-04-stdio-spike.txt`).** Two targets. The first is a
  spike-only loopback SSH server that answers like a real sshd: output, exit-status, EOF and close,
  then it waits for the client. A Win32-OpenSSH `sshd.exe` run non-elevated could not serve a
  session (SYSTEM was not tried), so it couldn't stand in. The second is a real OpenSSH sshd
  (macOS OpenSSH 10.5p1, a scratch unprivileged instance on mac-dev's loopback), reached from
  mjolnir through an SSH reverse forward, with no dial.
  - **A piped stdout, measured with `cmd` and .NET pipes as the caller.** With
    ssh.exe's stdout a pipe and a short output, ssh.exe hung in every run:
    - 6 of 6 through the REAL dial (built from main 2ca3eabd, against a stub daemon);
    - 5 of 5 through a relay with the dial's own stdio shape;
    - 3 of 3 with NO ProxyCommand, ssh.exe straight to the spike target over TCP;
    - 2 of 2 straight to the real sshd.

    With its stdout a file, the same command exited 0 every time: 49–118 ms against the spike
    target, the real dial 5 of 5, and 153 ms against the real sshd. A piped stderr made no
    difference. PowerShell's own captures (`$x = ssh host cmd`, `ssh host cmd | …`) were not
    measured.
  - **Where it stalls, by path.**
    - With no ProxyCommand, ssh.exe stalls closing its own stdout pipe. Its `-vvv` ends at
      `chan_shutdown_write … wfd 6`, before it sends its channel close. For those sessions the real
      sshd logged "Connection closed" and no "Received disconnect"; for the stdout-file session it
      logged "Received disconnect … disconnected by user".
    - Through a ProxyCommand, ssh.exe gets past that point and stalls after queuing its final
      packets: `send packet: type 97` … `send packet: type 1`, which is Q2's signature. The target
      never sees ssh.exe's channel close.
  - **Large outputs stall too, with stdout a file: a second trigger, so a file is not a full
    workaround.** It is a third stall point: ssh.exe stops writing its own stdout.
    - Against the spike target with stdout a file: 32–128 KiB exited 0; 256 KiB and 1 MiB stalled
      after 192 KiB direct, and 1 MiB stalled after 160 KiB through the dial. Why the dial path
      stalls earlier is not known.
    - Against the real sshd: 256 KiB stalled after 191,488 bytes, although ssh.exe had logged
      `rcvd close`. All the output had reached ssh.exe; it stopped writing its own stdout.
    - Against the spike target, the bytes that arrived matched the pattern (a 16-hex sha256 prefix);
      the real sshd's output was not hashed.
    - One stdout-piped 64 KiB run against the spike target exited 0; its bytes were not checked.
  - **None of the relay I/O shapes tried changes it, and neither did two ssh options.** These all
    hung the same way:
    - overlapped reads and writes with an event per operation;
    - tokio `NamedPipeClient` on both ends;
    - a one-thread control that reads stdin only when `PeekNamedPipe` shows bytes, so no read is
      ever pending during a write; in 15 s not one byte of ssh.exe's close or DISCONNECT entered
      the pipe;
    - a zero-byte stdout write every 500 ms;
    - `-o ServerAliveInterval=2` with the dial-shaped relay;
    - Win32-OpenSSH's own `ssh.exe -W` as the ProxyCommand.

    Re-opening the inherited ends is refused (`ReOpenFile`, 231 ERROR_PIPE_BUSY).
  - **The handles.** ssh.exe gives its ProxyCommand two separate named-pipe ends,
    `W32PosixPipe.<8 hex>.<8 hex>`: `…00000000` is stdin and `…00000001` is stdout, both
    FILE_FLAG_OVERLAPPED. `CompareObjectHandles` says they are not one object.
  - **Ending the dial frees ssh.exe, with exit 255.** Where it was timed, ssh.exe exited 10–17 ms
    after the dial or relay stopped, never with the command's 0. A fix that ends the dial on a guess
    would therefore report every scripted run as failed.
  - **A newer client: the same.** Win32-OpenSSH 10.4p1 (the latest release; every
    release on the project's GitHub is tagged Preview), run portable from a scratch folder with no
    install, behaved as 9.5p2 did:
    - stdout piped, direct: it stalled at `chan_shutdown_write`;
    - stdout piped, through the dial: Q2's signature, freed by stopping the dial;
    - stdout a file: exit 0, direct and through the dial.
  - **Not measured.** The wait inside ssh.exe was not observed: no Process Monitor ran on the live
    seat. The reading that the client's loop misses a wake-up after an I/O completion, and moves on
    only when another descriptor fires (its stdin closing, the ProxyCommand dying), is ASSUMED.
    The real sshd was not run through the dial; its direct runs already settle the question.
- **The pin, proved to discriminate.** `crates/proxenos-ssh/tests/dial_exit.rs`
  `stdin_eof_under_a_silent_target_ends_the_dial_on_windows_only`. It runs the real binary against
  a stub daemon that goes silent after the switch, then closes stdin.
  - On #767's 22f6457d it passed on the windows lane in 0.188 s (run 40439007139, job 121974607125).
  - The splice 3e042a56 (throwaway draft #768) gates the EOF end on an env var nothing sets, which
    restores the pre-fix park. On the windows lane it FAILED, alone of 2943, on both tries at
    10.057 s: "on Windows, stdin EOF must end the dial with exit 0 within 10s: None" (run
    40439193320, job 121975205281).
  - That windows splice proved 22f6457d's version of the test. Since then the test has gained a
    precondition (a target banner must reach stdout before the EOF), which can only make it
    stricter. The EOF branch the splice gated is code-identical at this PR's head (only its
    comment changed). The current test passed on the windows lane at 3d5f38c2 in 0.215 s (run
    40442927033, job 121987384729; 2943 passed), and the code is unchanged since 3d5f38c2.
  - The test's Unix arm asserts the opposite: the dial still relays 500 ms after EOF. Splice,
    local, macOS: EOF forced to end the relay on every platform makes the Unix arm FAIL (the dial
    exited 0 at 0.255 s, inside the hold).

## Upstream report (to file; operator rulings 2026-10-29)

The defect is Win32-OpenSSH's client, so the fix belongs upstream. Ruling `rr-ph8-04-spike-3` makes
the report due once a newer client was measured (done: 10.4p1 behaves the same). Filing waits for
the operator's go and the account to file from.

- **Where:** the PowerShell/Win32-OpenSSH issue tracker on GitHub
  (`github.com/PowerShell/Win32-OpenSSH/issues`), as a bug.
- **Suggested title:** "ssh.exe never exits after a remote command when its stdout is a pipe
  (stalls in chan_shutdown_write); large outputs stall even to a file".
- **Versions:**
  - `OpenSSH_for_Windows_9.5p2, LibreSSL 3.8.2`, the in-box client in `C:\WINDOWS\System32\OpenSSH`;
  - `OpenSSH_for_Windows_10.4p1, LibreSSL 4.3.3`, the latest GitHub release (every release there is
    tagged Preview), run portable;
  - server: OpenSSH 10.5p1 (macOS), unprivileged, key-only.
- **Minimal repro, no proxy:**
  1. Start ssh.exe with its stdout redirected to an anonymous pipe and read it to the end. The
     measured shape is a .NET `Process` with `RedirectStandardOutput = true` (directly, or via
     `cmd.exe /c ssh.exe … 2> file`):
     `ssh.exe -n -o BatchMode=yes user@host hostname`.
  2. The output arrives and ssh.exe never exits. Its `-vvv` log ends at
     `chan_shutdown_write: channel 0: (i3 o1 sock -1 wfd 6 efd 7 [write])`, before it sends its
     channel close. The server logs "Connection closed" only after ssh.exe is killed, never
     "Received disconnect".
  3. The same command with stdout redirected to a file exits 0 in about 0.15 s, and the server
     logs "Received disconnect … disconnected by user".
- **Second symptom:** with stdout a FILE, an output of 256 KiB (`dd if=/dev/zero bs=1024 count=256`)
  stalls after 191,488 bytes. ssh.exe's `-vvv` shows `receive packet: type 97` / `rcvd close`, so
  the whole output reached it; it stops writing its own stdout. 32–128 KiB exit 0.
- **With a ProxyCommand** the stall moves past `chan_shutdown_write` to after
  `send packet: type 1`. Its final channel-close and DISCONNECT never reach the proxy's stdin pipe.
  Killing the proxy frees ssh.exe with exit 255. This holds for Win32-OpenSSH's own `ssh -W`
  as the ProxyCommand too.
- **Not measured:** console (TTY) stdout; interactive sessions; output sizes between 11 bytes and
  64 KiB with stdout piped (one 64 KiB piped run exited 0); PowerShell's own `$x = ssh …` capture;
  a Windows `sshd` server; the wait inside ssh.exe (no Process Monitor trace).
- **Attach:** the `-vvv` tails by path and the run tables from
  `../prds/gortyn/results/transcripts/owed-8-04-stdio-spike.txt`. Leave out the fleet host names and
  the proxenos-specific dial runs, or label them as a ProxyCommand.
