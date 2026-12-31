# owed/release-readiness/t13/172 — replacing a machine's keys makes it a new member, and misses no-relay and coordinator meshes

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — mesh-keys-doc, the /review of #964; read in the code, not run

## The gap

The user guide's steps for replacing a machine's keys after a leak (`docs/user/adding-a-machine.md`, "If a copy of the
keys may have leaked") remove the machine on the phone and add it again. Three things they state as limits, not fix:

- **A new member.** Adding it again makes a new member with a new device uuid (ADR 0030, "re-enrollment is `new`,
  which means a new UUID and new authorization from zero"). Grants for the machine, `<device-uuid>.mesh` SSH names and
  `ssh_agent_forward_seat` values that named the old uuid must be set up again.
- **No relay.** In a mesh with no relay, and no coordinator other than this machine, the other machines install a new member list only from their own
  `snapshot.bin` (`crates/proxenos-mesh/src/supervisor.rs`, `on_tick`, `SnapshotSource::File`). Nothing brings them
  the list that drops the old keys, so they keep trusting the leaked keys.
- **The coordinator.** If the machine serves the mesh's coordinator, the other machines' `[[mesh.coordinators]]`
  entry names its old `endpoint_id`, so they stop getting membership updates from it, the revoking one included.

Since future/0102 (2026-12-27) the new list has to be put on one machine only: the others take it from there when they can reach it
and run a version that hands it over. That holds for the mesh with no relay and for the coordinator's case alike.

## Bounds

- Docs and procedure only: how keys are stored, and what `proxd leave`, `identity` and `join` do, are unchanged.
- The guide states each limit, so a person following it is told, not misled.

## Candidate fix

Unverified:

- Keep the uuid: ADR 0030's key-rotation path, an `existing` member with changed keys ("Key rotation re-issues a cert
  for the *same* UUID"; Proxenos Root's `CeremonyRequest.swift` carries it as "the re-cert path"). First check that a
  person can start it today, and what the phone shows.
- No relay: a step that puts the phone's new `snapshot.bin` in each other machine's `mesh` folder. First check that a
  hand-placed file passes the snapshot read's custody check, and that a later `proxd leave` on that machine accepts it.
- The coordinator: a step that changes each other machine's coordinator `endpoint_id` to the new one, and says how
  those machines get the new member list meanwhile (they have lost their coordinator).
