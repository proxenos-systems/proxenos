# owed/release-readiness/t13/215 — a restarted seat goes back to an older member list and accepts a removed machine

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (operator, 2026-12-23).
> **Filed:** 2026-12-23 — mesh-client, found by reading while planning future/0102; number assigned by the orchestrator
> **Fixed:** PR #1052 (2026-12-23) — shipped crates/proxenos-daemon/src/kept_list.rs::keep_member_list; deviation wider than the candidate: a kept list that cannot be read refuses the start, a join refuses beside one, and a config path that names the file is refused; pin crates/proxenos-daemon/src/kept_list_tests.rs::a_list_from_a_coordinator_survives_a_restart; run 20261224-023906Z-8201-000000 MET 0/2; applies when always, on a seat whose proxd holds the change

## The gap

A seat reads its member list from `snapshot.bin` at start, and proxd never writes that file. A newer list that came
through a coordinator, or by a publish to a seat that serves one, is installed in memory only. After a restart the seat
is back on the list in the file. If a machine was removed in between, and nobody replaced the file by hand, the seat
accepts that machine again until it fetches the newer list.

The removal is undone without an attacker: a restart is enough. With one it can last: a coordinator that is down,
unreachable or silent keeps the seat on the old list for as long as that is so.

## Bounds

- Shown by a hermetic test on main at 64c6901fa44d6b621cfb8156f1dd49f22e42942a: after the restart the seat is on the
  old list and connects to the removed machine.
- In the usual case the window is short: the seat asks its coordinator soon after it starts. Not measured.
- The removed machine still needs its own key, and the seat must be one whose file is older than the removal.
- What it can then do is what a member can. A seat's grants still name who may use what.
- Seats that were not restarted, or whose file was replaced, keep refusing it.
- The relay's own version of this, after a relay restart, is t13/48.
- What stays with the fix is under Known limits in its PR: a stop before the list is saved, an older proxd or a restored
  backup, two lists with one number, and a completed leave followed by a join with an older package.
- *(Note, 2026-12-26: the rule in `docs/architecture/invariants.md` names two more cases in which it does not hold: a
  kept list removed by hand or one that the root did not sign, and a root switched away and back (t13/216).)*

## Candidate fix

proxd keeps the newest list it installed in a file of its own, `snapshot.kept.bin`, never in `snapshot.bin`. At start
both are checked for the root's signature first and compared by number second, and only the newer one is offered to the
install gate. If the gate refuses it, the seat starts with no members instead of using the older list. The number of the
newest signed list is a floor for the whole run. The file is under the Windows custody rule for the state directory, and
`proxd leave` removes it, after the root key. ADR 0020 decision 1 says "No second boot file", so its words change with this.
