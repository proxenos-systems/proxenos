# owed/gortyn/phase-8/04 — a Windows `ssh.exe` through `proxenos-ssh dial` never exits after its session ends
> **Status:** Follow-up
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-10-22 — gortyn/8.5 L3 arm (3) on mjolnir, numbered by the release-readiness coordinator
> **Follow-up:** the next gortyn phase close (operator ruling, 2026-10-22): one sub-PR that finds which side holds the stream open, with a test on the windows lane

## The gap

L3's arm (3) ran Windows OpenSSH on mjolnir with the include `proxenos-ssh enable --identity-agent`
wrote (`ProxyCommand "…\proxenos-ssh.exe" dial -- "%h"`), against
`dustin@<odin-dev uuid>.mesh 'hostname; date -u +%FT%TZ'`. The session worked: odin-dev admitted it,
the signature was made at mac-dev, and the command's output arrived. Then `ssh.exe` never exited.

Measured (`results/transcripts/M8.5/l3-04-arm3.txt`), 2026-10-22, the seat on `8d58fade`:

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

## As built (PR #767): the dial half only; the hang itself is NOT fixed

Status stays **Follow-up**. #767 fixes only what happens AFTER ssh.exe is dead or stopped: the dial
no longer outlives it. The hang this item records is ssh.exe never exiting WHILE the dial is alive.
It is not reached by this change: a live ssh.exe holds the dial's stdin open, so no EOF arrives, and
a script that runs a command over a `.mesh` alias from Windows still never returns until the deeper
fix lands (the cause is localized below). Setting this item's fate is the operator's.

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
- **The deviation.** The fix is Windows-only (shape B, arbiter PROCEED `rr-ph8-04-2`, provisional
  until #767's review). Unix keeps future/0146's contract that the relay outlives stdin EOF. The
  hang itself is NOT fixed: see the measurement below.
- **The ssh.exe half, measured (2026-10-27 05:25–05:33Z, operator ruling `rr-ph8-04-2` Q2 (ii);
  transcript `../../results/transcripts/owed-8-04-q2-live-run.txt`).** Through the bridge from
  mjolnir to odin-dev, with mjolnir's fleet key authorized on odin-dev for that run only, the hang
  reproduced 4 of 4: the installed dial and #767's fixed dial, each with ssh.exe's stdin held open
  and with `-n`. ssh.exe printed the output and was still alive with its dial at 30 s. Closing its
  stdin and `-n` changed nothing; stopping the dial ended ssh.exe within ~70 ms. So it is not
  ssh.exe's own stdin (L3's case (a) is ruled out). ssh.exe is blocked in its overlapped pipe I/O
  with the dial while the dial is idle and ready. In the four runs it stalls writing its final
  DISCONNECT into the dial (its `-vvv` ends at `send packet: type 1`, and the write error 232 is
  logged only once the dial is gone). In a fifth run with a traced diagnostic dial (never committed)
  it stalls reading: the dial wrote the server's 220-byte reply to ssh.exe's pipe and that write
  completed, its own stdin read pending, but ssh.exe never logged receiving it. The candidate cause
  is ASSUMED, not shown: the dial reads and writes Win32-OpenSSH's FILE_FLAG_OVERLAPPED pipe ends
  through Rust std's synchronous stdio from two threads. The real fix is a new plan with a spike on
  mjolnir first (proxenos-cf writes its kickoff). Admission (d) lapses 2026-10-29T20:07:27Z, so a
  spike after that needs a new mjolnir→odin admission.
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
