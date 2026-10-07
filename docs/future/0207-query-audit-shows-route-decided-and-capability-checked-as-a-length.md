# future/0207 — `query-audit` shows `route.decided` and `capability.checked` as a length

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. `proxenos-test-client query-audit` decodes 29 audit kinds field by
> field and prints any other kind as `{"raw_payload_bytes": N}`. Two of those others are rows the
> gortyn/6.5 record needed: `route.decided` (which pool and node served an inference request) and
> `capability.checked`; the ceremony's post-check met a third, `mesh.peer_removed`, which it meant
> to read for the detached uuids (`results/M6-fleet-ops.md`, finding 4). The gortyn/6.5 flagship
> (2026-10-06) read its eight `route.decided` rows (two runs) around that gap: a read-only open of
> mac-dev's `state.db`, the payload decoded by a throwaway protobuf reader, the raw hex archived
> beside the decode, and the M6.5 instrument carrying its own pinned decoder (the operator's
> ruling D, 10:56 PDT).
> **Trigger:** the next live record that reads any of the three kinds, or the next change to
> `decode_payload`.
> **Related:** [`0096`](0096-grant-legibility.md) (`query-audit` as today's answer to "why was this
> refused"); `docs/prds/gortyn/results/M6.5-real-fleet.md` (the inference arms).

## What the day did instead

- `transcripts/M6.5/inference/<run>/route-decided.hex`: `<seq> <kind> <payload hex>`, read from
  `state.db` with SQLite's read-only mode while proxd ran.
- `route-decided.decoded`: the same rows through `transcripts/M6.5/rig/tools/pbstr.py`, a reader
  that knows only the wire format, so field numbers stand in for names (`{1: 'proxenos/default',
  2: 'alias', …, 10: 'odin'}`).
- `tools/gortyn-m65` decodes the hex itself and compares it field by field with the `.decoded`
  file, so the record does not rest on the throwaway reader. Against the committed audit span it
  can match only sequence and payload length: the span was read through `query-audit`, so it holds
  `{"raw_payload_bytes": N}` for these rows and nothing else.

Reading `state.db` directly bypasses the daemon's own read path (`query_audit` over IPC) and
depends on the schema, which only proxd should know. It worked because the rows were few and the
operator was at the seat.

## The shape

`decode_payload` (`crates/proxenos-test-client/src/main.rs`) gains the three kinds, rendering every
field. Proto3 `optional` fields keep their presence (`null` for absent), as the agent and grant
kinds already do. Each gets a row in the decode table tests beside
`decode_payload_renders_grant_verdict_kinds`. Not a new IPC surface, no audit change: the bytes
are already on the wire.
