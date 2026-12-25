# future/0021 — Host inference listener: disclosure + the non-loopback / multi-tenant triggers

> **Status:** Open
> **Kind:** hardening
> **Severity:** low
> **Blocking:** Not blocking; the DNS-rebinding-via-browser vector is closed at
> v1.0/8r (Origin/Host guard). Tracks the non-loopback/TLS +
> multi-tenant-propagation revisit triggers, and records why a token per caller
> is the wrong primitive.
> **Note:** v1.0/8r hardened the live gap; this tracks the remaining revisit
> triggers, not an open defect. The DNS-rebinding-via-browser vector is
> **closed** at v1.0/8r (`host_loopback_guard` + the `LoopbackOnly` accept
> filter, `proxenos-endpoint`). What remains here is forward-compat: the
> conditions under which one key that names no caller would no longer be enough.
> **First flagged:** the Fable-5 post-0.7.0 review (Finding A), reconciled and
> re-rated at v1.0/8r (2026-06-14). Supersedes the earlier "deferred
> bearer-token" framing — a listener-local token cannot tell callers apart (see
> below). The one key of `future/0179` does not try to.

## What v1.0 has

The loopback inference listener (`PROXENOS_HTTP_LISTEN`) is **enabled-and-visible
by default** for packaged installs — the launchd flow writes `http_listen` into
`<state_dir>/config.toml`, and the Settings pane discloses it with an OFF switch.
It is *safe* by default, not gated:

- **Loopback-only**, enforced three times: at daemon startup (fail-fast on a bad
  `PROXENOS_HTTP_LISTEN`), again at bind (`ensure_loopback`), and a third time by
  an accept-time peer filter (`LoopbackOnly`) — the last is belt-and-suspenders
  against a future change that lets a non-loopback bind through.
- **One key that names no caller** (`future/0179`), behind an Origin/Host
  allow-list (`host_loopback_guard`, scoped to the `HostLoopback` path): a
  request carrying a browser `Origin`, or a non-loopback `Host`, is `403`'d
  before dispatch. That closes the way in through a browser (DNS rebinding),
  while leaving CLI/SDK harness clients (which send neither) served.

## Why no token per caller (the stable conclusion)

*Since `future/0179` the listener has one key. It keeps other OS accounts out.
What follows still holds: it cannot tell seats apart.*

A token/secret read from a file on a loopback socket authenticates only "a
process that can read the file" — which on any node is **the local operator**.
It cannot distinguish one seat/principal from another, so it buys nothing the
loopback bound + the operator's own trust domain don't already give. The need a
token *seems* to address — per-principal attribution — is real but lives
**elsewhere**: at the (v2) mesh ingress, where a request carries a verifiable
remote principal (`Requestor::FleetPeer`, the signed envelope of
[`docs/future/0022`](0022-cross-host-capability-token.md)). On a shared/multi-seat
node, seat traffic arrives over the mesh/UDS, never this HTTP listener. So a
token cannot stand in for the mesh boundary. This holds across every topology,
which is why it is recorded as a conclusion, not a v1 convenience to revisit.
The per-sandbox inference channel is token-less for the same reason — the
channel *is* the identity.

## Revisit triggers

1. **Non-loopback / TLS listening.** If the listener ever binds off-box (a
   remote-access convenience), the loopback bound — which is *what makes one key
   that names no caller, without TLS, acceptable* — is gone, and real transport
   security + caller authentication become mandatory (TLS, and an actual auth
   scheme). This is explicitly out of scope for v1.x; it would be its own design
   with its own threat model.
2. **Multi-tenant propagation (the IMDS lesson).** This listener is a
   **single-operator convenience that must NOT carry into multi-tenant
   contexts**. A v1-benign "the local host is the operator's own domain" default
   becomes a vulnerability the moment the host serves multiple seats (cf. the
   IMDSv1 trap: a single-tenant-adequate local endpoint inherited into a
   seat-serving role it cannot attribute). The invariant is recorded under
   Capabilities ("the seat boundary is the mesh ingress, not the host
   listener"): multi-seat infrastructure **disables** this listener in favor of
   mesh/UDS channels and authenticates at the mesh ingress — it never extends
   the host listener with a second key or seat/RBAC logic.

## Pointers

- `crates/proxenos-endpoint/src/lib.rs` — `host_loopback_guard`,
  `check_host_loopback`, `LoopbackOnly`, `ensure_loopback`.
- `app/src-tauri/src/endpoint.rs` + `launchd.rs` — the launch-default toggle +
  the Settings disclosure/off-switch.
- `docs/architecture/invariants.md` — the host-listener invariant (Inference
  endpoint) and the seat-boundary invariant (Capabilities).
- `docs/future/0022-cross-host-capability-token.md` — the per-principal
  primitive (`Requestor::FleetPeer` signed envelope) that *is* the right place
  for the authentication a token would wrongly put here.
