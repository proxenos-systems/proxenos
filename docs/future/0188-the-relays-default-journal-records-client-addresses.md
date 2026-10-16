# future/0188 — The relay's default journal records client addresses with endpoint ids

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **Gate RELEASE** via the free-tier track (T8) of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06; the operator ruled the free tier a public-release gate
> 2026-10-05). Not blocking the shipped relay. The byzantion/phase-2 data
> inventory concedes that the relay sees source addresses, but it names the
> access-event log as their channel, not the journal. It blocks the proposed
> free relay tier, whose "RAM-only" claim fails while the journal keeps these
> lines (`future/0190`).
> **Trigger:** the free-relay-tier phase, or a strict-ZDR deployment of agora,
> whichever comes first.
> **Related:** `docs/prds/byzantion/phase-2-fleet-coordination.md` (the agora
> data inventory, item 3), ADR 0012 §2, the ADR 0028 amendment (ratified 2026-10-15),
> `future/0189` (the same class of gap at the entitlement service).
> **Resolved:** release-readiness/T8.1 (2026-10-16) — at the DEFAULT filter
> only: no span fields on any line, the iroh crates held at `error` by the
> journal layer, every access and coordinator line naming a device at
> `debug`. A `debug` filter still journals device ids; the build-time gate
> (release builds carry none) is T8.6's. Option 2's bound is ops (N16,
> `future/0283`). See the close.

## What is true today

agora logs through `tracing_subscriber::fmt()` at the default `info` filter
(`crates/proxenos-agora/src/main.rs:11-13`). That formatter prints span fields.

iroh-relay 1.2.0 runs every connection inside
`info_span!("conn", peer = %peer_addr)` (`src/server/http_server.rs:499`), and
our `on_connect` runs in a child `handler` span (`:655`). So every access line
agora writes at `info` is journaled with:
- the client's IP and port;
- the device's `endpoint_id`;
- the event and its detail (allow, or a refusal reason).

agora terminates TLS itself, so the address is the real client's. The
byzantion/10.6 transcript shows the shape:
`docs/prds/byzantion/results/transcripts/M10.6-h2-m105a-live.log:11-13`.

iroh adds two more lines in the same span:
- `warn!("error accepting upgraded connection: …")` on every refused
  connection, carrying the refusal reason (`http_server.rs:643`);
- an actor-error WARN carrying the peer address (`client.rs:356`).

## Why it matters

The phase-2 inventory concedes that the relay sees who connects, from which
address. It says the access-event log is where that goes, and that a strict-ZDR
deployment ships that log off-box or disables it. The journal isn't in the
inventory, and turning the event log off doesn't remove these lines.

How long they last depends on the host's journald settings. fsn1's retention
has not been checked.

## Options (none chosen)

1. **Stop printing span fields.** Configure the subscriber to drop them, filter
   `iroh_relay` to `error`, and move slot-less access lines to `debug`. Our own
   lines keep their fields; the client address no longer rides along.
2. **Bound the journal.** A volatile journal, or a stated `MaxRetentionSec`, on
   relay hosts. This is ops configuration, and works with or without option 1.
3. **Name the journal in the inventory** as a retention channel, with its bound.
   This is needed whichever of 1 or 2 is chosen.

## Close (release-readiness/T8.1, 2026-10-16)

- **Shipped:** option 1, in `crates/proxenos-agora/src/logging.rs`.
  - The subscriber's formatter writes the time, level, target and the
    event's own fields. It writes no span context, so iroh's `conn{peer=…}`
    reaches no line. ANSI colour is off.
  - The iroh crates (`iroh_relay` and `iroh`) are capped at `error` by a
    filter on the journal layer, not an `EnvFilter` directive. So no
    `RUST_LOG` (a more specific target, a span-scoped directive) can widen
    it, and widening it takes a rebuild. `iroh` is included because agora's
    own coordinator endpoint pings seats' direct paths and warns with the
    address. (This was first built as an `iroh_relay` directive; PR #666's
    review and pre-check widened it.)
  - Every access line (`events.rs`) is at `debug`, the slot-less ones
    included: a slot-less `entitlement_deny` on a hosted relay names a
    stranger's endpoint id. So is the device id on every coordinator
    lifecycle line (`proxenos-mesh` `coord_server.rs`, shared with proxd's
    embedded coordinator): the event stays at `info`, and its peer moves to
    a `debug` twin. The agora store's `snapshot_rejected` warning dropped
    its peer, and the single-mesh sweep lines log counts.
- **What it does not do:** a `debug` filter still journals device ids. The
  operator's direction (2026-10-16) is a build-time gate: release builds
  carry no device ids at any level, an identifying build is used for their
  own seats, the dev relay or an incident, and it is not runtime-toggleable.
  That is release-readiness T8.6's (the rig/release build split).
- **Deviations:** none from option 1. Option 2's bound (N16) and its place
  in the box contract are ops; `future/0283` carries them with the move of
  the hosting infrastructure. Option 3 is the T8 PRD's data-inventory row
  "Paid relays after `0188`".
- **Pinning tests, proved to discriminate:**
  - `local_twin::the_journal_names_no_client` (a live gated relay under the
    shipped subscriber at its default filter) greps the relay's lines for
    the fixture values: the client IP, both seats' endpoint ids and the slot
    root, each as a hex prefix and as a `[u8]` array. It fails with the
    access line spliced back to `info`.
  - `logging::tests::no_line_carries_an_enclosing_spans_fields` fails with
    the default formatter spliced in.
  - `logging::tests::iroh_relay_is_error_only_whatever_rust_log_says`
    (`debug`, `iroh_relay::server=trace`, `[conn]=trace`; an iroh-relay and
    an iroh warn naming an address) fails with the layer filter spliced
    out, and with the cap narrowed back to `iroh_relay`.
  - `publish_pushes_notify_and_tears_down_the_revoked_member` (the coord
    binary) captures the coordinator's open, notify and revoke lines and
    fails with the peer spliced back onto `notify_pushed`'s `info` line.
