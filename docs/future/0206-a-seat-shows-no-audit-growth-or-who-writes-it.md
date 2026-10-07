# future/0206 — A seat shows no audit growth, or who writes it

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Nothing a seat shows says how fast its audit chain is growing or
> which client is growing it. A loop left running on mac-dev wrote 589,613 permanent rows in 37
> hours (2026-10-04/05) and was found only because a boot got slow enough to roll back an update
> ([`0205`](0205-proxd-re-hashes-the-whole-audit-chain-at-every-start.md)).
> **Trigger:** the next change to the status read or to `selfhost status`; before soft-public
> availability, when a seat's operator is not on this team.
> **Related:** [`0205`](0205-proxd-re-hashes-the-whole-audit-chain-at-every-start.md) (the boot
> cost the rows add); [`0169`](0169-a-sandbox-controls-the-rate-of-its-own-audit-rows.md) (the
> rate a sandbox chooses).

## What would have shown it

The rows were ordinary: `session.opened`, `capability.issued`, `capability.revoked`,
`capability.checked`, `session.closed` and `ssh.stream_closed`, 55 per mesh ssh connection, from
one client name (`proxenos-ssh`) at one cadence (every 12.5 s). What set them apart was that they
never stopped. Measured on mac-dev's chain:

- **Per hour, 2026-09-15 to 2026-10-04 08:00Z (239 hours):** median 1,005 rows, p95 12,694, max
  19,946. The leak ran at about 15,600 an hour, inside that range, so an hourly alarm misses it.
- **Per day, the same span:** 1,962 to 64,265 rows, one day at 141,565. The leak ran at about 375k
  a day, over twice the busiest day, so a daily window separates it.
- **By client:** 852 IPC sessions an hour from `proxenos-ssh`, steady through the night.

## Options, none chosen

1. **On an IPC status read.** proxd reports rows in the last 24 h, and the session count by
   client name, on an owner-session read; `selfhost status` (today it reads only `/healthz` and
   `/v1/models` over HTTP) calls it and WARNs above a threshold set from the numbers above (for
   example 200k in 24 h). The counts are this seat's own data and never leave it, so no relay and
   no ZDR question. Not on `/healthz`: the host listener has no caller auth by design. A new field
   is an append-only proto tag.
2. **On the startup line.** proxd's `audit chain verified` line gains the walk's elapsed time and
   the rows added since the previous start, so every restart says how much the chain grew. It
   costs no new read, but it shows only at a restart.
3. **In selfhost alone.** `selfhost status` queries `state.db` read-only. Cheapest, but selfhost
   then depends on the audit schema, which only proxd should know.

`.claude/hooks/orphan-process-report.py` (SessionStart) names an orphaned loop running in this
repository to the next agent session. It misses a loop that still has a live parent (tmux, an open
terminal), one started from another directory (home, `/tmp`), one inside a sandbox, and one on
another seat: any of those can grow a chain unseen. Only a count on the seat itself sees every
source, which is what this entry is for.
