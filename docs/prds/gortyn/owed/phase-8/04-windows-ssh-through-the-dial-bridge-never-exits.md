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
