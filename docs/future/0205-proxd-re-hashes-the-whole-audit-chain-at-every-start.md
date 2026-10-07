# future/0205 — proxd re-hashes the whole audit chain at every start

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A proxd started without `--fast-start` re-hashes every audit entry
> before `/healthz` answers, and the chain has no retention path, so a seat's boot gets slower for
> as long as the seat runs: 16 s for 1,248,095 entries on mac-dev (2026-10-05). selfhost now waits
> 120 s for the restarted daemon, about 9.4 million entries at the measured rate.
> **Trigger:** a seat's startup verify passing 60 s (half of selfhost's window); or before
> soft-public availability, when the seats with long histories are no longer ours.
> **Related:** [`0169`](0169-a-sandbox-controls-the-rate-of-its-own-audit-rows.md) (who controls
> the row rate); [`0104`](0104-policy-scoped-audit-compliance-record.md) and ADR 0033 (checkpoints
> of an accepted prefix); `docs/architecture/invariants.md` §"Mesh coordinator & device identity"
> (the `mesh.snapshot_rejected` bullet: the chain has no retention, prune or vacuum path).

## What happens

`crates/proxenos-daemon/src/main.rs` calls `verify_chain(args.fast_start)` before it binds a
listener. With `fast` false (the default) `crates/proxenos-audit/src/sqlite.rs` walks from sequence
0 and recomputes each entry's hash. `--fast-start` walks only the last 1,000 entries, and its help
text says what that costs: weaker tamper detection at startup. Nothing else logs while the full walk
runs; since #516 one INFO line says it is happening.

## Measured (mac-dev, Apple M5 Max, 2026-10-05)

- **Boot.** The 9f1e98f install's proxd was still verifying 1,248,095 entries when selfhost's old
  15 s window expired, and the update rolled back; its predecessor took 16 s to `ready`. A restart
  at 21:06:16Z logged `audit chain verified entries_checked=1257178 fast_start=false` at 21:06:31Z.
  About 12.8 µs per entry, an upper bound, since the boot does other work too.
- **Growth.** 2026-09-15 to 2026-10-03, mac-dev's chain grew 2k–65k entries a day (one day 142k).
  From 2026-10-04 08:20Z to 2026-10-05 21:19Z it grew about 15.6k an hour (15,620 in 12:00–13:00Z on
  10-05), about 375k a day. At that rate the walk reaches 120 s in about 22 days; at the earlier
  rate, months.
- **Why it grew.** A sampler left running after a closed session ran `ssh odin-dev` every 10 s.
  Each mesh ssh connection opened three IPC sessions (two `ssh_known_hosts` reads, one `ssh_dial`)
  and wrote 55 permanent rows (that hour: 284 connections, 852 sessions): three `session.opened`
  and three `session.closed`, 22 `capability.issued` and 22 `capability.revoked` (seven per
  session, one more in the dial's), four `capability.checked` and one `ssh.stream_closed`.
  Stopping the sampler (21:19:36Z) stopped it: no session opened in the next minute. Its rows
  stay. The sampler's window holds 589,613 rows (10,670 mesh connections), 47% of the chain's
  1,260,860, so about 7.5 s of every later boot at the measured rate.

The per-session rows are the capability framework as specified (a fresh owner session issues seven
capabilities), not a defect here. What follows from them is that a client that dials often (a
monitor, a poller, `ssh` in a loop) writes about 55 rows per connection forever. A multiplexed
session never runs the ProxyCommand, so it writes none of them; the ssh include written by
`proxenos-ssh enable` carries `ControlMaster` lines, commented out, with its trade: a refused dial
shows only on the master's terminal.

## Options, none chosen

1. **Verify from a trusted checkpoint.** Persist the last fully verified `(sequence, entry_hash)`
   and walk only what follows. Whoever can rewrite `state.db` can rewrite a checkpoint stored
   beside it, so it needs protection the database does not have (a key outside it, or ADR 0033's
   off-box checkpoints). This changes what a startup check promises, so it is an ADR, not a patch.
2. **Serve first, verify in the background.** `/healthz` answers at once and a failed walk raises
   later. The daemon then runs, and audits, on a chain it has not checked yet.
3. **A faster full walk** (batched reads, parallel hashing). Still linear in the chain's length.
4. **Retention or compaction.** The chain has none by design; adding one is its own ADR.
5. **`--fast-start` by default.** The flag exists; making it the default is the weaker-detection
   trade, which is the operator's call, not a default.

## The operator's lean (2026-10-05): seal and roll over, with a person present

A supported operation, gated by the enrolled approval factor (one touch), that seals the chain at
a verified head (its sequence and entry hash) and archives, or by the operator's choice deletes,
the rows behind it. The next row already chains to the sealed head, so the hash format does not
change and the sequence keeps counting (a peer's `since_sequence` cursor on the tag-96 read
survives); the startup walk starts at the newest valid seal. This is options 1 and 4 together, and
it is an ADR: it adds the retention path the chain has never had.

**Approve with the factor; sign with a key that lasts.** The macOS factor is enrolled with the
`biometry_current_set` policy: adding or removing a fingerprint invalidates it (gortyn/6.0's G3),
it does not carry from the selfhost helper to the DMG's (M6.1: the DMG's helper read the selfhost
enrollment as `key_invalidated`; no cause established), and re-enrolling replaces the factor file
with a new key. A seal
signed by that key could still be checked against a stored public key, but a seal that carries its
own key vouches for nothing, so its trust must come from a key that outlives re-enrollment: the
seat's device key, or the phone at a ceremony. The factor's touch is the approval the seal
records. The gate is any enrolled approval factor, not Touch ID by name: a hardware token with
a PIN (a YubiKey, once that factor kind exists) is portable across seats and helpers and does not
follow the fingerprint set.

What it does not cover: a raw delete with proxd stopped is still undetectable on the seat; only
an off-box anchor catches that (ADR 0033).

**Sequencing (the operator, 2026-10-05):** the local seal comes first. It bounds the boot, records
the approval and needs no ceremony change. The ceremony anchor is a later, separate step that
anchors the newest local seal. Open, for that design discussion:

- **Ceremony-anchored seals (later).** Each fleet ceremony could carry every seat's newest sealed
  head, making the phone the off-box anchor. That changes the ceremony request schema (Proxenos
  Root accepts v5 only), needs a ZDR pass (a head's sequence reveals a seat's activity to every
  member), and anchors nothing for a seat offline at the ceremony; ceremonies are irregular, so
  they set no fixed segment length.
- **The capabilities table grows the same way.** It keeps every revoked row: 463,908 on mac-dev,
  463,759 of them revoked, about 210 MiB with indexes beside the audit table's 620 MiB.

