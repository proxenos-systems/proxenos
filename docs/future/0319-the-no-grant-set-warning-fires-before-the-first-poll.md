# future/0319 — "NO grant set is installed" fires at boot on a seat that has one

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. A misleading boot warning only; authorization does not depend on it.
> **Origin:** owed/gortyn/phase-8/05

## The gap

With `serve_ssh_agent = true`, `warn_live_requester_rows` (`crates/proxenos-daemon/src/mesh_ssh_agent.rs`)
warns "serve_ssh_agent is set but NO grant set is installed: the requester rows this seat is about to
serve are unknown" whenever the grant plane holds no set yet. At boot that is every start: the set
on disk is installed by the first poll tick, after the warning.

Measured on both serving seats at L3 (`results/transcripts/M8.5/l3-01-install-mjolnir.txt`,
`l3-02-macdev-serve-on.txt`), each with seq 13 installed on disk:

- mjolnir (`8d58fade`): the warning at 22:15:46.823Z; the requester-row WARN for seq 13's record 88 ms later.
- mac-dev (`d519ce7`): the warning at 22:21:25.292Z; the requester-row WARN 18 ms later.

The code's comment calls this "the honest answer at boot, before the first poll tick lands". On a
seat with a set on disk it reads as a missing set, and the operator gets two contradictory lines
within a second.

## Bounds

A warning only: authorization does not depend on it, and the requester rows are warned once the
set loads.
