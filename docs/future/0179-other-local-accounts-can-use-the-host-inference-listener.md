# future/0179 — Other user accounts on the same machine can use the host inference listener

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking on a single-user machine.
> `docs/user/local-endpoint.md` tells the operator of a shared machine to turn
> the listener off.
> **Trigger:** a shared, multi-account machine becoming a supported
> deployment, or the app being asked to detect one.
> **Related:** ADR 0002 (its second motivation, local multi-user machines),
> `docs/future/0021`, `docs/user/local-endpoint.md`, `LoopbackOnly` in
> `crates/proxenos-endpoint/src/lib.rs`.

## What is true today

The host listener accepts any connection from a loopback address. It serves
any request that carries no `Origin` and a loopback `Host`. Nothing checks which
OS user opened the connection. So another account on the same machine can:

- run prompts on the operator's backends and fleet;
- spend on any hosted provider one of the operator's aliases allows.

Its requests are audited as `host-loopback`, the same as the operator's own.

## Why `future/0021` doesn't settle it

0021 rejects a listener token because a token "authenticates only a process
that can read the file — which on any node is the local operator". That
argument is about telling seats apart, and there it holds. Against another OS
account, though, "is this the local operator?" is exactly the check that is
missing. A token file only the operator can read, or a peer-UID check, would
answer it. ADR 0002 named this threat as its second motivation; the
Origin/Host guard answers only the first, the browser.

## Options (none chosen)

1. **A peer-UID check at accept.** Linux can map a TCP connection to its
   owner, through the socket inode in `/proc/net/tcp`. macOS has no supported
   API for that: `LOCAL_PEERCRED` covers Unix sockets only. So this check would
   be Linux-only, or fragile.
2. **A token file readable only by the operator.** It answers this threat. It
   also brings back what ADR 0002 rejected tokens for: they leak through logs
   and copied client configs. Every client would have to be configured with
   it, and 0021's conclusion would need amending.
3. **Default the listener off on a machine with more than one account.**
   Disclose why in Settings. Today's design stays as it is.
4. **Leave it.** The guide documents it.
