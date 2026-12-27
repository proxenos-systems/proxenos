# ADR 0002 — No local TCP boundary, ever

> **Status:** Accepted
> **Date:** 2026-05-21
> **Original decision:** ~May 2026; backfilled 2026-05-21 from conversation history
> **Related:** [architecture/principles.md](../architecture/principles.md) Principle 2, [decisions/0001-language-rust.md](./0001-language-rust.md)
> **Owner:** founder
> **Amended:** 2026-10-01 — decision 4 and the "no exception" row now govern the
> control surface; the v1.0/phase-7 host inference listener is recorded as a
> bounded exception, after the fact (see the Amendment section). 2026-12-24 —
> the exception's bound 3: the listener asks for one key.

## Context

A local daemon needs to expose an API surface for clients (the TUI, a future Mac app, harness recipes, the test client, third-party plugins). The naive choice is HTTP on `127.0.0.1` — it works on every OS, every language can speak it, every developer is familiar with it, and curl-based debugging is trivial.

The naive choice is wrong, and the cost of getting it wrong is severe.

The motivating threat model: **browsers can make requests to `127.0.0.1`.** Any web page the user visits can attempt to drive any local daemon listening on a TCP port. Defenses based on authentication tokens fail because either (a) the token is guessable / discoverable, (b) the token is reachable from a web page through CSRF, DNS rebinding, or service-worker abuse, or (c) the auth scheme checks the bearer token without origin / CSRF protection, in which case any browser tab can pass it.

This is not a hypothetical. The class of attack has been canonically demonstrated by what the security community calls the *ClawJacked* pattern (after the OpenClaw incident of early 2026): a localhost WebSocket hijack from a browser tab, exploiting an auth scheme that only checked bearer tokens without strict origin enforcement. The vulnerability is generic — it applies to any local daemon that listens on a TCP port, regardless of language, regardless of intent, regardless of how "internal" the API is documented to be.

A second motivating consideration: **local multi-user machines.** A `127.0.0.1` listener is reachable by any other user on the same machine (subject to OS-level firewall rules that most users do not configure). A daemon that handles credentials, executes commands, and brokers inference traffic must not be reachable by other UIDs on the same host.

## Decision

**The daemon exposes no TCP listener. Ever.**

Concretely:

1. **IPC over Unix domain sockets (macOS, Linux, WSL) and named pipes (Windows).** Browsers structurally cannot open these. The auth surface is OS-level filesystem permissions and peer-credential verification, both enforced by the kernel.
2. **Peer-credential verification on accept.** `SO_PEERCRED` on Linux, `LOCAL_PEERCRED` on macOS, equivalent on Windows. Any connection not from the daemon's own UID is rejected before any application-level logic runs.
3. **Tight filesystem permissions on the socket file.** `0600` on the socket, `0700` on the directory containing it.
4. **No `127.0.0.1` listener for development, debugging, convenience, or any other reason.** This is enforced structurally: the IPC server type in `proxenos-ipc` does not accept a TCP bind address. The capability simply does not exist in the codebase.
5. **If remote access is ever needed, it goes through a tunnel** — SSH, tailnet (Tailscale), WireGuard. The daemon never opens its own TCP listener. The tunnel transport authenticates the remote peer; the daemon's UDS / named-pipe IPC handles application-level authorization.

## Rationale

**This is the rare security decision that's strictly stronger than the alternatives.** A `127.0.0.1` listener defended by authentication is reachable by browsers and requires the auth implementation to be perfect to be safe; a UDS / named-pipe with peer-credential verification is structurally unreachable by browsers and structurally restricted to the daemon's own UID. The first is "secure if we do everything right"; the second is "secure by construction."

**Browsers are the deciding factor.** No other client class is so universally installed, so universally exposed to untrusted web content, and so capable of making network requests on behalf of arbitrary attackers. A daemon that's reachable by every web page the user visits is a daemon that's effectively reachable by the entire internet.

**Auth schemes against browsers are an arms race.** Bearer tokens leak through logs, error messages, copy-paste, and screen sharing. CSRF protection requires every endpoint to check it correctly forever. DNS rebinding bypasses origin checks unless you also check the Host header. Service workers can persist credentials across page loads. The defensive surface is huge and grows over time. The defense — *don't listen on TCP* — is one line of code that doesn't change.

**The cost is small.** UDS / named-pipe IPC adds maybe 1-2% of complexity vs HTTP on `127.0.0.1`, and that complexity is all on the daemon side. Client libraries in every language can speak UDS. Debugging is slightly less convenient (`socat - UNIX-CONNECT:/path/to/socket` instead of `curl`) but the difference is marginal.

## Consequences

**Structural enforcement, not policy.** The rule is enforced by the IPC layer's type signatures: `proxenos_ipc::Listener::bind()` accepts a `&Path`, not a `SocketAddr`. There is no code path in the daemon that produces a TCP listener. A future contributor cannot accidentally introduce a `127.0.0.1` API because the relevant types do not exist.

**Browser-based UIs require a proxy process.** If a future GUI is browser-hosted (web app embedded in Tauri, Electron, or a true browser tab), the architecture is: the GUI runs as a separate process that authenticates to the daemon over UDS, and the browser talks to the GUI's HTTP server, not to the daemon. The GUI's HTTP server has its own CSRF / origin / auth story; the daemon does not.

**Remote access via tunnels.** Per the decision: SSH and Tailscale are the supported paths. The v2.0 mesh release uses Tailscale (or possibly WireGuard or Noise — decision deferred to the mesh-transport PRD) as the only cross-machine transport; nodes communicate via the tunnel, with the tunnel's authentication serving as the peer-identity boundary. The daemon's per-node IPC remains UDS / named-pipe.

**Auth token machinery is still present for some clients.** Adapter processes that the daemon spawns (the test client subprocess, harness sandboxes' control channels) receive a one-time auth token via env var or inherited file descriptor. The token is rotated on every daemon start and treated as a secret of the same class as an API key. This is belt-and-suspenders on top of peer-credential verification, useful for distinguishing different *kinds* of caller within the same UID.

**Debugging tools shipped.** `proxenos-test-client` provides CLI access to every IPC operation; it speaks UDS and is the canonical way to drive the daemon by hand. No `curl`-equivalent for the daemon's surface is shipped; `socat` works if absolutely needed.

**v2.0 mesh extension.** Per [Amendment 03](../architecture/amendments/03-fleet-product-v1.md), v2.0 adds cross-machine traffic over a direct mesh. The daemon's *mesh* listener binds to the mesh interface only (Tailscale's interface, or equivalent), never to loopback or external interfaces. This preserves the structural commitment: an attacker who lands a process on the user's machine without mesh credentials cannot reach the daemon over the network, only over the local IPC where peer-credential verification still applies.

## What this rules out

- **A "convenience" HTTP API for development.** Every developer who's worked on this kind of system has wanted this at some point. The answer is no, even temporarily, even behind a feature flag. The flag becomes permanent; the API becomes load-bearing; the threat model breaks.
- **A web-based admin UI hosted by the daemon directly.** The GUI runs as a separate proxy process, per "Browser-based UIs require a proxy process" above.
- **Direct cross-machine inference traffic in v2.0** that bypasses the daemon. v2.0 forwards inference traffic through the daemon-to-daemon mesh channel; the inference backend itself binds to `127.0.0.1` on its host machine and is reached *via* the daemon on that machine, not directly from peer nodes. See [Amendment 02](../architecture/amendments/02-inference-backends.md) §"Cross-machine reachability".

## Related decisions

- **Inference backends bind to `127.0.0.1` on their own host** ([ADR-0003](./0003-inference-backends.md), [Amendment 02](../architecture/amendments/02-inference-backends.md)). The daemon talks to them over loopback HTTP; the inference backend is not exposed off the host. This is consistent with this ADR: the inference backend is a separate process that the daemon happens to use HTTP to talk to, not a TCP API the daemon exposes.
- **Capability machinery** ([Amendment 05](../architecture/amendments/05-capability-framework-as-foundation.md)). Once a connection is accepted, capability checks gate every operation. Peer-credential verification establishes "this connection is from the daemon's UID"; capabilities establish "this caller is authorized to do *this*."
- **Sandboxed harness execution** ([Amendment 06](../architecture/amendments/06-platform-with-sandboxed-harnesses.md)). Sandboxes reach the daemon via a bind-mounted UDS (Linux) or a per-VM virtio-vsock listener (macOS). Both preserve the no-TCP rule.

## Amendment (recorded 2026-10-01): the host inference listener

v1.0/phase-7 shipped an HTTP listener on `127.0.0.1`: the inference endpoint's
host listener, `http_listen`. v1.0/8r turned it on by default in the packaged
app. This ADR was not amended at the time, and the listener is the alternative
its table rejects as "better but still wrong": HTTP on `127.0.0.1` with origin
enforcement. This section records the exception, and its limits.

**What still holds.** The decision holds in full for the daemon's control
surface. The IPC is a Unix socket or named pipe with peer-credential checks,
and `proxenos_ipc::Listener::bind()` still takes a path. Nothing on the host
listener reaches the IPC, capabilities, credentials, sandboxes or the mesh's
control plane.

**The exception.** The inference data plane alone may listen on loopback TCP.
The product promise needs it: unmodified OpenAI- and Anthropic-API clients use
the endpoint (Amendment 03's "unified OpenAI-compatible endpoint"; Amendment
04's "point Open WebUI at Proxenos"), and those clients don't speak Unix
sockets. Its bounds:

1. Loopback only, checked three times: at startup, at bind, and by an
   accept-time peer filter. Never off-box, never TLS.
2. A request carrying an `Origin` header, or a non-loopback `Host`, is refused
   before dispatch. That is the answer to this ADR's browser threat, and the
   `Host` check is the DNS-rebinding defence the rejected alternative lacked.
3. One key, on by default, that only the operator's account can read
   (`future/0179`). It names no caller; per-principal authentication lives at
   the mesh ingress (`future/0021`).
4. The routes are the inference routes only. Adding a control or management
   route to this listener needs its own ADR.
5. The operator can see it and turn it off, in Settings.

**Other user accounts.** This ADR's second motivation, other user accounts on
the same machine, is answered for this listener by the key (`future/0179`),
unless the operator turns the key off. One gap stays: an account that takes the
port before proxd starts gets what clients send to it, the key included.

**This ADR's text now reads:** decision 4 and the "no exception is granted"
row apply to the control surface. The Context and Rationale stand, as the
reason the exception is this narrow.

## Alternatives considered

| Alternative | Why rejected |
|---|---|
| **HTTP on `127.0.0.1` with bearer token auth** | The canonical wrong choice. Browsers can reach it; auth tokens leak; CSRF/origin enforcement is an arms race; multi-user machines are exposed. This stands for the control surface. The inference listener's key is a second check behind the Origin/Host guard, not a replacement for it (Amendment). |
| **HTTP on `127.0.0.1` with strict origin enforcement** | Better but still wrong. DNS rebinding bypasses origin checks if Host header isn't also validated; service workers can persist credentials; the defensive surface grows over time. |
| **gRPC on `127.0.0.1`** | Same problems as HTTP — browsers can reach it via gRPC-web, and the auth story has the same failure modes. |
| **UDS + HTTP semantics via a `127.0.0.1` proxy for "convenience"** | Convenience is the path through which this decision gets violated. No exception is granted. |
