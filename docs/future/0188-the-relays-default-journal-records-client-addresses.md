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
> **Resolved:** release-readiness/T8.1 (2026-10-16) — option 1, made
> independent of `RUST_LOG`: below `error` only agora's own targets reach the
> journal (an allow-list), and a line prints no span field and only
> allow-listed, identity-free fields. An identifier inside a message's text is
> not caught; the build-time identifying build is T8.6's. Option 2's bound is ops (N16,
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

- **Shipped:** option 1, in `crates/proxenos-agora/src/logging.rs`, as three
  measures on the journal layer, none of which `RUST_LOG` can move:
  - **An allow-list.** Below `error`, only agora's own targets (`agora`,
    `proxenos_agora*`) reach the journal. iroh, iroh-relay, the QUIC and
    network crates under them (`noq*`, `netwatch`, …) and the shared
    `proxenos-mesh` reach it only at `error`. iroh writes peer addresses
    into its own warnings, and a list of crates to deny does not stay
    complete.
  - **No span context.** The formatter writes the time, level, target and
    the event's own fields, so iroh's `conn{peer=…}` reaches no line. ANSI
    colour is off.
  - **Only listed fields.** A line prints its message and only the fields
    named in `JOURNAL_FIELDS`, an allow-list of identity-free names. `peer`,
    `endpoint_id`, `slot` and `connection_id` are not listed, and neither
    is any field a future line adds. That drops the shared coordinator's
    `peer` at `info`. Agora's own endpoint prints as `coordinator_id` on its
    two startup lines. `proxenos-mesh`'s `coord_server.rs` is unchanged, so
    proxd's embedded coordinator keeps the peer at `info` for the owner's
    own seats (operator rulings, 2026-10-16).
  - Access lines (`events.rs`) are at `debug`. The agora store's
    `snapshot_rejected` warning dropped its peer, and the single-mesh sweep
    lines log counts.
  - The design landed in steps on PR #666, each prompted by the PR's
    reviews:
    - an `iroh_relay` directive;
    - a deny-prefix cap;
    - the target allow-list with a four-name field drop;
    - this field allow-list (operator rulings, 2026-10-16).

    There is no runtime override. The operator's identifying build for
    their own relays is T8.6's.
- **What it does not do:** an identifier written into a message's TEXT
  rather than a field is not caught. The operator's direction (2026-10-16)
  is a build-time gate: release builds carry none, and an identifying build
  serves their own seats, the dev relay or an incident, with no runtime
  toggle. That is release-readiness T8.6's.
- **Deviations:** none from option 1. Option 2's bound (N16) and its place
  in the box contract are ops; `future/0283` carries them with the move of
  the hosting infrastructure. Option 3 is the T8 PRD's data-inventory row
  "Paid relays after `0188`".
- **Pinning tests, proved to discriminate:**
  - `local_twin::the_journal_names_no_client` (a live gated relay under the
    shipped subscriber at its default filter) greps the relay's lines for
    the fixture values: the client IP, both seats' endpoint ids and the slot
    root, each as a hex prefix and as a `[u8]` array. It fails with the
    allow-list spliced out. (With the field drop in place, an access line
    spliced back to `info` names nothing, so the access lines' `debug`
    level is now defence in depth and no longer pinned on its own.)
  - `logging::tests::no_line_carries_an_enclosing_spans_fields` fails with
    the default formatter spliced in.
  - `logging::tests::only_agoras_targets_reach_the_journal_below_error_whatever_rust_log_says`
    (`debug`, `iroh_relay::server=trace`, `[conn]=trace`; iroh-relay, iroh,
    `noq_udp`, `netwatch` and `proxenos_mesh` warnings naming an address)
    fails with the allow-list spliced out.
  - `logging::tests::only_listed_fields_reach_the_journal` (today's
    identifiers, a future `device_uuid`, and `coordinator_id` still
    printing) fails with the field allow-list spliced out.
  - `publish_pushes_notify_and_tears_down_the_revoked_member` (the coord
    binary) captures the coordinator's open, notify and revoke lines and
    judges every captured line. The field allow-list splice fails it too.
