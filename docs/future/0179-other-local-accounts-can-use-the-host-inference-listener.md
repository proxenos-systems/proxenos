# future/0179 — Other user accounts on the same machine can use the host inference listener

> **Status:** Resolved
> **Resolved:** 2026-12-24 — option 2, on by default: the listener asks every
> caller for one key that only the operator's account can read. See "What was
> built" and "What the key does not stop".
> **Kind:** hardening
> **Blocking:** Not blocking on a single-user machine.
> **Trigger:** a shared, multi-account machine becoming a supported
> deployment, or the app being asked to detect one.
> **Related:** ADR 0002 (its second motivation, local multi-user machines),
> `docs/future/0021`, `docs/user/local-endpoint.md`, `LoopbackOnly` in
> `crates/proxenos-endpoint/src/lib.rs`.

## What was built

Behind the Origin/Host guard, every route but `/healthz` answers `401` unless
`Authorization: Bearer <key>` or `x-api-key: <key>` matches
(`crates/proxenos-endpoint/src/host_key.rs`). proxd makes the key at the first
start with the listener on, in `<state_dir>/http-listen.key`, owner-only from
creation. A key file that is loose, unreadable or malformed keeps the listener
shut; proxd itself goes on. Settings and `proxd http-key` show the key and make
a new one, which counts from the next start. `http_listen_require_key = false`
turns the check off. The key names no caller, so every request is still
recorded as `host-loopback`, and the conclusion of `future/0021` holds.

Of what ADR 0002 held against tokens: the browser is answered by the
Origin/Host guard, which runs first; the logs, because proxd never logs the
key. A copied client config stays, below.

## What the key does not stop

- Programs that run as the operator, and administrators: they can read the
  file.
- A key that leaked out of an app that stored it, a backup, a screen, or a
  sandbox that was given proxd's state folder (proxd warns about that).
- A relay that the operator runs, such as a chat UI: whoever reaches it uses
  the operator's key.
- Another account that takes the port before proxd starts. Clients then send it
  their prompts, as before, and now also the key. proxd's log shows that it
  could not bind. The remedy is a new key. Open as `future/0333`.
- Spending by a program that has the key.

## What was true before

The host listener accepted any connection from a loopback address. It served
any request that carried no `Origin` and a loopback `Host`. Nothing checked which
OS user opened the connection. So another account on the same machine could:

- run prompts on the operator's backends and fleet;
- spend on any hosted provider one of the operator's aliases allows.

Its requests were audited as `host-loopback`, the same as the operator's own.

## Why `future/0021` doesn't settle it

0021 rejects a listener token because a token "authenticates only a process
that can read the file — which on any node is the local operator". That
argument is about telling seats apart, and there it holds. Against another OS
account, though, "is this the local operator?" is exactly the check that was
missing. A token file only the operator can read, or a peer-UID check, would
answer it. ADR 0002 named this threat as its second motivation; the
Origin/Host guard answers only the first, the browser.

## Options (the second was chosen)

1. **A peer-UID check at accept.** Linux can map a TCP connection to its
   owner, through the socket inode in `/proc/net/tcp`. macOS has no supported
   API for that: `LOCAL_PEERCRED` covers Unix sockets only. So this check would
   be Linux-only, or fragile.
2. **A token file readable only by the operator.** It answers this threat. It
   also brings back what ADR 0002 rejected tokens for: they leak through logs
   and copied client configs. Every client would have to be configured with
   it, and 0021's conclusion would need amending.
3. **Default the listener off on a machine with more than one account.**
   Disclose why in Settings. The rest of the design stays.
4. **Leave it.** The guide documents it.
