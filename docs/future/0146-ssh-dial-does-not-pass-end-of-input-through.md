# future/0146 — `proxenos-ssh dial` does not pass end-of-input through

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking OpenSSH, which ends a `ProxyCommand` at
> session end. On Unix, an ssh that dies without signalling its
> `ProxyCommand` ends `dial` too, once no process holds the read end of its
> stdout pipe (owed release-readiness/t13/81, 2026-11-10); stdin EOF still
> does not. On Unix it blocks every other driver: `dial` keeps relaying
> after its stdin reaches EOF, because the `proxenos/ssh/1` wire has no
> half-close frame, so `dial` is not a netcat — a piped client (`… | dial
> host`) never sees the far side close, and a tool that signals "done
> sending" by closing its write half hangs. On Windows since 2026-10-26
> (owed/gortyn/phase-8/04) `dial` ENDS at stdin EOF instead, so such a
> driver does not hang but loses whatever the target sends after its input
> ends, with exit 0. Not on ssh's own path: ssh (and rsync or
> `remote-gate` over it) carries end-of-input inside its encrypted stream, so
> gortyn/phase-5's egress branch does not need transport half-close
> (corrected 2026-09-24 at the phase-5 draft; this item first said it did).
> (2026-11-10: a separate gap on OpenSSH's own path, not a half-close
> need: an ssh killed without signalling its ProxyCommand ended nothing,
> and its dial lingered on Unix until #843; owed/release-readiness/t13/81
> stays open for that fix's Linux mesh leg.)
> **Trigger:** any non-OpenSSH driver of `dial` (a piped tool, a netcat-style
> use).
> **Related:** `crates/proxenos-ssh/src/dial.rs` (module docs, and the
> `CLOSE_EOF` handling in the relay pump); the crate README ("`dial` is not a
> netcat"); [future/0134](0134-the-agent-dial-leg-is-a-copy-of-the-ssh-dial-leg.md).

## As built

The module docs state it: the pump "KEEPS relaying after local stdin EOF: the
wire has no half-close frame, and tearing down on EOF would discard the
target's last bytes for a piped driver." On Unix the choice is right given
the wire — closing on stdin EOF would truncate the reply. The gap is the wire.
On Windows (2026-10-26, owed/gortyn/phase-8/04) stdin EOF (or a stdin read
error) ends the relay instead: no signal reaches a ProxyCommand whose ssh.exe
died, and Win32-OpenSSH closes its ProxyCommand's stdin only at exit.

## The shape of a fix

A half-close frame on `proxenos/ssh/1` (a new body on the stream's framing,
refused by name on a peer that predates it), mapped to `shutdown(SHUT_WR)` on
the target's loopback socket and to EOF on the dialer's stdout. gortyn/phase-5's
egress branch would get the same mapping for free if the frame existed, but
it carries only ssh and does not need it (the PRD's P5-8). A wire change on a frozen
ALPN is its own decision: either a `/1` extension that old peers ignore
safely (they would keep today's behaviour) or a `/2`.
