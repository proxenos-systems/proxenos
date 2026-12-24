# owed/release-readiness/t9/70 — The daemon reads and writes under `mesh` without judging the folder as itself

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-17 — rr-join-j2, from the sweep that followed #856's last outside read (finding 3: join and leave read under `mesh` before judging it); older code, outside #856's commands; number assigned by proxenos-cf

## The gap

#856 made `proxd join`, `proxd leave` and `proxd identity` judge
`<state_dir>/mesh` as itself (a real directory, not a link) before they
read or write anything under it. A sweep of every product path under
`mesh` found the daemon's own startup and runtime doing neither:

- `crates/proxenos-daemon/src/mesh.rs`, `config_from_file` (:71): the
  transport key's path, the default root and snapshot paths, and the relay
  voucher, read through `entitlement::read_cached_voucher_at_start` (called
  at :146; on Windows it judges the file, not the folder, and first removes
  a left-over `voucher.b64.tmp` there).
- `crates/proxenos-daemon/src/grants.rs`: the default `grant-set.bin` path
  (:126), and `local_endpoint_id` (:150), which reads `mesh/transport.key`.
- `crates/proxenos-daemon/src/entitlement.rs`, `write_cached_voucher`
  (:215) and `clear_cached_voucher` (:266), which write and remove under
  the mesh folder (no production caller outside entitlement.rs was found;
  a test calls the writer).

The daemon reads its trust files in custody: each file's owner and mode
and those of its directory. A link from `mesh` to another directory the
same user owns passes that check, so the daemon would run on another
seat's keys and trust files, or write its voucher there.

## Why it is owed, not fixed in #856

The code is older than #856 and is not one of its commands. A refusal
here changes how the live daemon starts (a seat whose `mesh` is a link
would no longer start), which is a behaviour for the operator to decide,
not a fix to carry in a join PR.

## What closing it would take

The daemon judges `<state_dir>/mesh` as itself once, early in startup,
before any of the reads above (the same `symlink_metadata` check the
join commands use: a real directory or absent, else refuse, and a lookup
error other than "absent" refuses), with a startup refusal that names
the folder; then the custody reads stay as they are. A pin per entry
point (startup with `mesh` a link refuses before reading a key), and the
operator's word on the startup behaviour.
