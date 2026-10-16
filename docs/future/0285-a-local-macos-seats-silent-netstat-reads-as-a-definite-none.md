# future/0285 — A local macOS seat's silent netstat reads as a definite none

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking: gate mode still fails such a seat (`none` is
> not `loopback`), so the gortyn/2.4 gate stays closed. In record mode the
> exposure scanner reports a definite `none` for a `local` macOS seat whose
> `netstat -an -p tcp` printed nothing with exit 0, so a record can say "no
> listener" for a box whose listener the tool could not see.
> **Trigger:** the next change to `tools/fleet/scan-ssh-exposure.sh`'s
> on-node leg, or a record-mode scan of a `local` macOS seat run under
> panoptest (or any other spawner that sees the same empty table).
> **Related:** the gortyn/phase-8 code security review's fix group F6 (W9,
> W10, W34, W35, W50), which found it; the scanner's own Windows END
> sentinel (W10), the shape a fix would copy.

## What was measured

During fix F6 (2026-10-16, mac-dev), wiring the scanner's self-test into
panoptest's `m24-selftests` suite: a process panoptest spawns on macOS got
ZERO lines from `netstat -an -p tcp`, exit status 0, while `netstat -an` in
the same environment listed the whole table (853 lines). The two
`local seat: listener classifies in place` self-test checks read `none` and
the suite went VIOLATED twice. The self-test now reads the table with the
box's own tool first and SKIPs those two checks (counted) when the tool
cannot see the helper's listener; standalone they still run (108 checks, 0
skipped). The cause of the empty table is not known.

## The gap

The macOS on-node leg runs `netstat -an -p tcp` and classifies its LISTEN
rows; an empty result on a `local` seat is, by the scanner's header, "a
definite `none`". Nothing tells a table with no matching rows from a tool
that printed nothing at all. The Windows leg had the same shape and now
ends with an in-band `END listeners=<n>` sentinel (W10); the macOS leg has
none. Whether a remote macOS seat's leg (over `ssh`) can see the same empty
table is not measured.

## Options, none chosen

1. **An in-band completeness check.** Require netstat's own header line
   (`Active Internet connections`) before any row is classified, and read
   its absence as `error`, never `none`. Needs a check that macOS netstat
   prints the header with no matching rows.
2. **Read the full table.** Run `netstat -an` and filter `tcp` in the
   script, since that form listed the table where `-p tcp` did not. Needs
   the cause understood first, or the filter could hide the same fault.

## Where it came from

Fix F6's working notes (kept outside the tree): the measurement, the two
VIOLATED panoptest runs (`20261016-040608Z-49012-000000`,
`20261016-040836Z-76390-000000`) and the MET run after the precondition
(`20261016-041156Z-754-000000`, 106 checks, 2 skipped).
