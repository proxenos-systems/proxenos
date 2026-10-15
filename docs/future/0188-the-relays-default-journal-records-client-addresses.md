# future/0188 — The relay's default journal records client addresses with endpoint ids

> **Status:** Open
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
