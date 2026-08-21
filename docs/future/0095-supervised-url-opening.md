# future/0095 — Supervised URL opening as a mediated capability

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. An interactive harness inside a sandbox cannot
> complete a browser OAuth login, because the browser lives outside the
> boundary and nothing carries an intent across it. Proxenos's answer today is
> a workaround with a recorded cost: the interactive-broker recipe pins the
> container tier, opens two hardcoded preflight hosts, and takes a real
> `ANTHROPIC_API_KEY` — the documented narrow exception to the
> brokered-recipe-takes-no-credential rule. The capability it is substituting
> for is "may ask a human to open a URL, from this origin set".
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment. nono
> solves this directly rather than around it, and its solution is
> capability-shaped in exactly the way the grant plane wants. A concrete
> sub-case of ADR 0034's runtime approval — narrow enough to be worth its own
> entry, and a good first instance if ADR 0034 lands.
> **Trigger:** a second interactive harness needing a browser login, or
> ADR 0034 landing — at which point this is the cheapest real capability to
> build on it.

## What it costs today

`claude_code_interactive_broker_variant` in
`crates/proxenos-recipes/src/defaults.rs` is the shape of the workaround:

- `kind_requested = SandboxKindRequest::Native` — pinned to the container tier,
  because the runbook is the config-dir bind-mount pattern.
- two extra destinations, `api.anthropic.com` and `platform.claude.com`, added
  for what the source calls the harness's "hardcoded startup preflight + auth
  gate".
- a real credential slot, called out in the tests as *"the narrow exception to
  the brokered-recipe-takes-no-credential rule"*.

Each of those is a small, well-reasoned concession. Together they are a recipe
that gave up the VM floor, widened egress, and took a live key — to work around
the absence of one narrow capability.

## What nono does instead

`nono` treats it as supervisor-mediated delegation. `SupervisorMessage` carries
an `OpenUrl(UrlOpenRequest)` variant alongside its capability requests — the
sandboxed child asks, the unsandboxed supervisor decides and acts. On Linux the
approved URL is opened by the parent process; on macOS a temporary
LaunchServices permission is granted for the flow. The profile schema carries
`open_urls` with an origin allow-list, and the description records the
composition rule and the escape hatch:

> *"When present, replaces the base profile's config entirely… To clear
> inherited permissions, provide an explicit empty object with
> `allow_origins: []` and `allow_localhost: false`."*

`docs/cli/clients/claude.mdx` documents the whole login flow end to end,
including the localhost callback the OAuth redirect needs.

## The shape it would take here

"May request that a URL be opened, restricted to this origin set" is a grant in
the ordinary sense: bounded, attenuable by narrowing the origin set, and
mediated by something outside the sandbox. The natural carrier is a new
`SandboxControlFrame` body variant — a control-plane operation, not a data
plane, so no new port is implied and the standing bar for a data-plane port is
not engaged. Tags are append-only and start above the existing range.

The host side has no cross-platform answer for free: the daemon must hand the
URL to a browser in the *operator's* session, which is a per-platform detail on
all three targets and interacts with the macOS app's own launch context.

## The attack, and what bounds it

The obvious one: **the sandboxed process chooses the URL.** A confined agent
that can cause an arbitrary URL to open in the operator's real browser has a
phishing primitive, a CSRF primitive against any locally-bound service, and an
exfiltration channel with the payload in the query string.

Four bounds, and the first two are the load-bearing ones:

1. **An origin allow-list on the grant**, not on the request. The recipe
   declares the origins; the sandbox picks a path within one. This is what
   makes it a capability rather than an RPC.
2. **Exfiltration is bounded by the origin set, not eliminated.** A URL to an
   allowed origin can still carry data in its path or query. If the allowed
   origin is the harness's own vendor, that is a channel to the vendor —
   acceptable for a login flow to that vendor, and worth stating plainly rather
   than implying the allow-list closes it.
3. **Rate and interactivity.** A login is a rare, human-initiated act. A
   request that arrives unprompted, or a second within seconds of the first, is
   the signature of misuse rather than of the flow this exists for.
4. **Human confirmation is available and probably correct.** Under ADR 0034's
   direction rule this is authority-*widening* only in the weak sense that it
   causes an effect outside the boundary; it does not alter any grant. Whether
   it needs a touch-tier acknowledgement or none at all is ADR 0034's
   question, not this entry's — but a first cut that shows the origin and asks
   is cheap and forecloses nothing.

The localhost callback deserves its own thought: an OAuth redirect to
`127.0.0.1` is how these flows complete, and a loopback allowance is a
different risk class from an external origin. nono splits it out as
`allow_localhost` for exactly that reason.

## Open questions if this is built

- Whether the guest asks for a URL or for an *intent* ("begin login for
  harness X"), with the daemon composing the URL from the recipe. The second is
  strictly safer and strictly less general; for the login case it may be
  enough.
- Whether this obsoletes the interactive-broker variant's concessions — the
  preflight hosts are a separate need (the harness reaches them directly) and
  would remain.
- Whether the VM tiers can serve it at all, or whether it stays container-only
  like the variant it would replace.

## References

- `crates/proxenos-recipes/src/defaults.rs` —
  `claude_code_interactive_broker_variant` and its test.
- ADR 0034 — runtime human approval; this is its narrowest useful instance.
- In `~/workspace/nono` @ `11fc2446`:
  `crates/nono/src/supervisor/types.rs` (`OpenUrl`),
  `crates/nono-cli/data/nono-profile.schema.json` (`open_urls`),
  `docs/cli/clients/claude.mdx`.
