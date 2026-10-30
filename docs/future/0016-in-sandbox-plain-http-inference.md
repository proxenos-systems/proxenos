# future/0016 — In-sandbox harness → host-local plain-HTTP inference

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** v1.0/phase-7 (2026-06-12) — the brokered path, the designed
> resolution, live-proven on both backends; the direct in-sandbox plain-HTTP
> path stays a documented non-goal.
> **Blocking:** Not blocking v1.0 (v1.0 ships with the limitation, fully
> diagnosed); phase-7 brokered endpoint is the designed resolution.
> Component-hosted orchestrators are unaffected (`future/0017`).
> **Note:** **RESOLVED for the brokered path (v1.0/phase-7, 2026-06-12)** — the
> seeded `claude-code` recipe routes through the daemon's per-sandbox inference
> channel, live-proven on both backends (the recorded 7.4 flagship runs). Both
> prongs below die *structurally* on that path: the proxy is not on it (no
> absolute-form-vs-CONNECT question) and guest-loopback is the design, not the bug
> (prong 1's bypass is now deliberately **injected** as `NO_PROXY` — live-found at
> 7.4, the clients do NOT bypass by default). The **direct** path — an in-sandbox
> harness to a host-local plain-HTTP backend, i.e. `claude-code-local` —
> **remains refused, and that is posture, not gap**: the CONNECT-only invariant
> stands, and the brokered channel is the designed way in. The direct-path
> resolution options below stay recorded for v1.x. **As of v1.0/0.10.5 there is
> no `claude-code-local` recipe at all** (neither seeded nor a builder): shipping
> a recipe that is non-functional in-sandbox only lured operators away from the
> working brokered default. A direct-to-backend recipe is now an explicit
> operator choice (`claude_code_variant` / `recipe register --base-url`, which
> works for HTTPS backends); this DIRECT-to-host-local-plain-HTTP path's status
> is unchanged — still refused, still posture, not gap. Severity (historical):
> functional limitation of the v1.0 flagship path, fully diagnosed and bounded;
> the flagship now ships brokered.
> **First flagged:** 2026-06-09, during the v1.0/4.7 live Claude Code validation.
> **Owner:** founder
> **Related:** `docs/architecture/endpoint.md` (the resolution),
> `docs/architecture/network-policy.md`,
> `docs/architecture/harness-recipes.md`,
> `prds/v1.0/phase-7-*` (the brokered endpoint),
> `crates/proxenos-daemon/tests/integration/recipes_live_e2e_macos.rs`
> (`live_macos_recipe_launch_claude_code_against_omlx`, the DIRECT-path
> probe — since future/0158 (2026-10-29) it asserts that a loopback base URL
> is refused at registration;
> `live_macos_recipe_launch_claude_code_broker_flagship`, the brokered proof).

## The finding (live-validated at v1.0/4.7)

An **in-sandbox** harness cannot reach a **host-local plain-HTTP** inference
endpoint (the seeded recipe's oMLX default) through the v1.0 egress path, for
two independent client-side reasons:

1. **Loopback proxy bypass.** Proxy-aware HTTP clients (Claude Code's included)
   do not route loopback targets through `http(s)_proxy` — they dial
   `127.0.0.1` directly, which inside the sandbox is the GUEST's own loopback
   (connection refused). Workaround proven live: a hostname that resolves to
   `127.0.0.1` on the HOST (where the daemon-side proxy dials), e.g.
   `http://127-0-0-1.nip.io:8000` or an operator hosts-file alias — the client
   then hands the name to the relay via CONNECT and the daemon resolves it
   host-side. **Since future/0158 (2026-10-29) this workaround no longer
   works:** the egress proxy judges the address a name resolves to and refuses
   a loopback answer with no override, and a direct recipe whose base URL is a
   loopback address is refused at registration. A sandbox reaches a host-local
   model server through the broker (`proxenos://broker`, the designed
   resolution), or through the server bound on the host's LAN address with the
   destination's private-address opt-in, which exposes that server to the LAN
   while it runs.
2. **Absolute-form HTTP proxying.** For a plain-`http://` target, Claude Code's
   HTTP stack speaks classic absolute-form proxying (`POST http://host:port/...`),
   NOT a CONNECT tunnel. The v1.0 egress proxy is **CONNECT-only by normative
   invariant** (`allow_http` is lattice-only/inert) and answers a bodyless
   `400 Bad Request` — surfaced by claude as `API Error: 400 status code
   (no body)`.

Everything up to that hop is live-proven on AVF: the recipe launch, the
`npm install -g @anthropic-ai/claude-code` through the proxy, Claude Code
starting under the recipe env (`HOME`/`TMPDIR`/`npm_config_prefix`/`PATH` on
the Work mount), the loud-but-nonfatal telemetry denial
(`api.anthropic.com` not in policy), and the attempted inference call. The
same claude → oMLX request succeeds OUTSIDE the sandbox (host-level,
`ANTHROPIC_BASE_URL=http://127.0.0.1:8000` — note: host ROOT, no `/v1`
suffix; the SDK appends `/v1/messages`), replying correctly.

## Why v1.0 ships with the limitation

- The CONNECT-only posture is the **credential-safety invariant** (the proxy
  never sees request content); plain-HTTP absolute-form proxying inherently
  reads the request line + headers. Activating `allow_http` is a normative
  invariant change, not a bug fix.
- **Phase-7 is the designed resolution**: the brokered inference endpoint
  terminates the harness's API traffic at the daemon (the harness never talks
  to a raw backend), which dissolves both halves of this finding at once — no
  loopback hop and no plain-HTTP egress from the sandbox. The recipe schema
  already carries `endpoint_config` forward-compatibly for that flip.

## Resolution options (in preference order)

1. **Phase-7 brokered endpoint** (planned) — the proper fix; both halves
   disappear.
2. **v1.x `allow_http`** — implement absolute-form HTTP proxying in the egress
   proxy, gated on the policy's existing `allow_http` flag (per-recipe opt-in;
   the lattice and proto already carry it). Requires the invariant text update
   and a documented content-visibility caveat. Does NOT fix the loopback
   bypass on its own (still needs a host-resolving alias).
3. **TLS on the local backend** — out of Proxenos's hands (oMLX is http-only
   today); would make the client CONNECT naturally.

## What "addressed" looks like

- (Superseded 2026-10-29: future/0158 closes the direct loopback route by
  design, and the probe below now asserts the refusal.)
  `live_macos_recipe_launch_claude_code_against_omlx` (and the Linux twin's
  equivalent, when added) passes WITHOUT its documented-limitation skip arm —
  the skip recognizes exactly the bodyless-400 outcome, so the test
  auto-promotes the day the limitation lifts.
- The runbook section of `docs/architecture/harness-recipes.md` drops its
  in-sandbox caveat.

## Second resolution path (future/0017)

For **component-hosted orchestrators** (`strategos` and invocation-shaped plugins),
this finding does not arise: inference is a host import terminating at the daemon,
so there is no proxy-awareness, loopback bypass, or CONNECT-form question. The
limitation **remains live** for native-sandboxed harnesses (Claude Code et al.);
phase-7's brokered endpoint stays their resolution.
