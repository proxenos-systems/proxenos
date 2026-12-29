# owed/release-readiness/t13/168 — a directory entry over the size limit is refused and only a debug line says so

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None
> **Filed:** 2026-12-17 — agora-deadline, the review of #961; read in the code, not run

## The gap

A coordinator refuses a member's directory entry over 1,024 bytes (`MAX_DIRECTORY_ENTRY_BYTES`,
`crates/proxenos-mesh/src/coord_server.rs`). The entry names the seat's own relay address, and no rule limits that
address's path. A seat whose relay address is many hundreds of bytes long is refused, and nothing says so at the default
log level.

- A client seat logs the refusal at debug and does not publish again in that session (`publish_self`,
  `crates/proxenos-mesh/src/coordinator.rs`). A seat that serves coordination logs the refusal of its own entry at
  debug too (`seed_own_directory_entry`, `crates/proxenos-mesh/src/supervisor.rs`).
- Other seats read a seat's services and relay address from its entry. Without one, they do not open a presence
  connection to it, and their stoa, inference and SSH dials have no relay address for it, unless their own config names
  that seat.

Since 2026-12-26 a client seat logs the first refusal of an entry as a warning and tries again after waits that grow
to about a minute. A serving seat's refusal of its own entry, and the missing limit on the address, are as described.

## Bounds

- Only a relay address with a very long path. A seat's entry takes about 110 bytes today, and under 350 with a relay
  address that has no path.
- The address comes from the relay set the mesh's root signed, or from the seat's own config before a set is installed.
- An earlier entry the coordinator still holds stays. The seat's membership does not change, nor do its snapshot
  fetches, unless the next point applies.
- A request that holds more than 2 KiB beside a snapshot ends the session without an answer (rr-operator-3469-2). So a
  client seat whose entry is that long has no refusal to log: its log says `coordinator_disconnected`, and it dials again
  after waits that grow. It still fetches the snapshot with each new connection, but learns of a new one later than
  before.

## Candidate fix

Unverified, and both parts in one change:

- Limit the address's length where a new relay entry is accepted (`relay_entry_input_error`,
  `crates/proxenos-mesh-cert/src/lib.rs`). The rule that verification shares (`relay_url_canonical`) is never
  tightened, so an address already signed keeps its length.
- Log a serving seat's refusal of its own entry at a level that shows by default too. A client seat now publishes only
  after a fetch that was taken, so a hosted coordinator's `directory before fetch` no longer comes on the client's line.
  `docs/prds/byzantion/results/transcripts/M10.6-paid-voucher-admitted.log` shows it there, from an older build.
