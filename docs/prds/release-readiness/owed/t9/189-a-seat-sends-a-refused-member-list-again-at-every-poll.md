# owed/release-readiness/t9/189 — A seat sends a refused member list again at every poll

> **Status:** Fixed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-29 — local review, 2026-12-28
> **Fixed:** 07b2fe238d7c808a3190608630bc16af9b301685 (2026-12-31) — shipped
> crates/proxenos-mesh/src/coordinator.rs::RefusedList; deviation the wait comes after every
> refusal, `busy` too, because a machine would have to read the reason's words to tell them apart,
> so once a relay has room again and keeps it, a removal can reach it up to about 75 s later than
> before; pin proxenos-mesh::a_list_refused_for_good_is_sent_about_once_a_minute; run
> 20261231-141634Z-31019-000000 MET 0/4; applies when always

## The gap
A seat whose member list is newer than its coordinator's sends the whole list at each poll (every 5 s by
default). It logs the reason of a refusal and does nothing else with it
(`crates/proxenos-mesh/src/coordinator.rs`, `poll_once`). That is right after `busy`. After a refusal that
stays the same, such as `too large` on a hosted relay, each connected seat sends the same bytes every 5 s for
as long as the session lasts, and writes a warning each time.

## Bounds
A hosted relay takes no list over 1 MiB or 2,048 certificates and checks no certificate of a larger one. It
writes one line a minute for each mesh. The bytes still cross the network and are read up to the frame's
limit.

## Candidate fix
After a refusal that does not start with `busy`, wait longer before the same bytes are sent again: the
backoff that the seat's own directory entry has already, up to about a minute. A new list is sent at once.

**Proof runs** (2026-12-31, macOS, at 56a917fd004a7bc57a9aa53087252d48e04b1fc3; each fault is one patch, and every
test chosen for it failed). Control `20261231-141633Z-30843-000000` VIOLATED, 9 passed. No wait, the close line's run.
A newer list waits too, `20261231-141640Z-31198-000000` MET 0/1. A changed reason is no warning,
`20261231-141646Z-31362-000000` MET 0/1.
