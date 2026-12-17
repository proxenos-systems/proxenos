# owed/release-readiness/t13/39 — A mesh serve can still reach the endpoint arm through its HTTP door

> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** cost
> **Blocking:** None: Nothing today: no code routes a mesh serve through the endpoint's HTTP doors
> (the item's own code read). The gap is that no test would fail if a later change did, and each
> candidate fix is a design question (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — the operator's ruling on rr-audit-attribution-38, after T13h's verifier found splice X9; number reserved by proxenos-cf

## The gap

future/0150 stamps a verdict row's `actor_sandbox` from the ingress's `Attribution`. Since T13h
another crate cannot name a `ServeConsumer`, and `serve_target` always serves as the mesh's. The
endpoint arm stays reachable through two public doors, `serve_connections` and `router` with an
`Attribution` extension. `Attribution::Sandbox` is `pub`, because the daemon constructs it for the
per-sandbox channel (`EndpointInferenceSink`, `crates/proxenos-daemon/src/main.rs`).

So a mesh handler could serve a peer's request through either door with a sandbox id of its choosing.
That would fire this seat's egress gate on a peer's request, name that sandbox on the verdict row and
relabel `credential.resolved`.

Splice X9 at eb66ce11 does this through `serve_connections`. It compiles, and it fails the mesh tests
(`20261031-024455Z-2187-000000`, 843 selected, 568 run, 3 failed under fail-fast), but incidentally, on
the splice's own rough shim. A tidier reroute would pass: no test pins against this.

## Bounds

- **It is a new HTTP client in the mesh path, not a token-level slip.** X9 is a shadow `serve_target`:
  an in-process axum server on a `ChannelListener`, a hand-written HTTP request and a hand-parsed status.
- **Today's code does not do it.** The mesh handler calls `serve_target` (a code read).
- **A source scan is not the fix.** Scanning for who constructs the variant is the level the operator
  ruled wrong on #790.

## Candidate fixes (unverified)

Each is a design question, not a visibility flip, and each moves the fence rather than removing it: the
daemon implements `InferenceConnectionSink` and legitimately owns the authority, so it still holds the
sandbox id.

- **A constructor bound to the channel.** The sandbox attribution comes from a sandbox-bound
  `ChannelListener`, not a `pub` variant (#790's last review), with `router`'s extension closed the same
  way. It needs no new dependency. A daemon caller still chooses the id it binds.
- **A sealed channel identity** that `Attribution::Sandbox` takes in place of a bare `SandboxId`, minted
  only by the sandbox crate's channel-open path (`InferenceConnectionSink::open`). This forces a
  dependency direction that does not exist today: `proxenos-endpoint` and `proxenos-sandbox` do not depend
  on each other, so the endpoint would take the sandbox crate's type, or the type would move somewhere both
  can see.
