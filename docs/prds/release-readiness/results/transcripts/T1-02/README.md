# T1-02 — mjolnir's seat runner after the task stop (owed t1/02)

Measured 2026-10-30 (UTC) on mjolnir's live seat, from mac-dev over
`tools/fleet/win-pwsh --batch -f`, in the rr-t1-02 session. proxenos-cf
granted the mjolnir token, and the operator said ready in that session before
the stop. Each batch ran as `-EncodedCommand`, wrote nothing on mjolnir, and
bounded its own waits (the stop batch had a 150 s deadline). The scripts are
in `scripts/`, unedited from the runs; `tree.ps1` is the tree read that the
other batches start with.

## The result

**The runner survives `Stop-ScheduledTask -TaskName proxenos-seat`.** The
stop ended only the task's `conhost.exe`. The runner (`powershell.exe …
run-seat.ps1`), its `cmd.exe` and `proxd.exe` all kept running, so the seat
never left the mesh. `Start-ScheduledTask` then started a second runner
beside the first. From 03:09:49Z the second runner started proxd every 10 s,
and each start exited with code 1 within about 20 ms (`seat-starts.log`).
That fits proxd refusing the held `daemon.lock`, but the cause was not
read: the proxd.log tail shows no line for those starts.

| read (UTC) | task | conhost 17732 | runner ps 28776 | cmd 25228 → proxd 22104 | conhost 7804 → runner ps 11660 |
|---|---|---|---|---|---|
| 02:58:28 (`01`) | Running | alive | alive | alive | — |
| 03:09:17 T0 (`02`) | Running | alive | alive | alive | — |
| stop returned 03:09:18.379 | | | | | |
| T+2 … T+30 s (`02`, 6 reads) | Ready | **gone** | **alive** | **alive** | — |
| start returned 03:09:49.252 | | | | | |
| T+5, T+20 s (`02`) | Running | gone | alive | alive | **alive** (no lasting child) |

Every process in the 17732 chain was created at 2026-10-22T22:15:45Z, gortyn/8.5
L3's install restart (`../../../../gortyn/results/transcripts/M8.5/l3-01-install-mjolnir.txt`).

**proxd's PID and listeners.** Start: proxd 22104, UDP 0.0.0.0:61093,
:::61095, 0.0.0.0:5353 and :::5353, with no TCP listener. End: proxd 33260
(conhost 7804 → powershell 11660 → cmd 32856), UDP 0.0.0.0:52809, :::52811
and 0.0.0.0:5353, with no TCP listener. The mesh ports are ephemeral and
changed with the restart.

## The cleanup (`04`), on the operator's words

It ran on the operator's words, 2026-10-29 (PDT). The cleanup was adapted to
the measured tree: the task was already Running under runner 11660, so the
kickoff's final "start the task" was dropped. The batch first checked that
28776's command line names the seat's `run-seat.ps1` and that 22104's
executable is the seat's `bin\proxd.exe`. It then stopped 28776 at
03:12:24.191Z and 22104 at 03:12:24.210Z; cmd 25228 ended with them.
Runner 11660 started proxd 33260 at 03:12:30Z, which bound its sockets,
logged its standing startup WARN lines, and registered a mesh connection at
03:12:43Z. One runner remains.

## M8.5's own run (`05`)

`seat-starts.log` holds the same shape for gortyn/8.5 L3's stop of
2026-10-22. The boot-time runner (start 2026-10-21T20:02:46Z) logged
`exit -1` at 22:15:41.87Z, after `l3-install.ps1` force-stopped its proxd. The
task's new runner started proxd at 22:15:45.92Z. The old runner started proxd
again at 22:15:51.88Z, 10 s after its exit line. That start has no exit line,
and by 2026-10-30 only the 22:15:45 runner was alive, so what ended the old
runner is not recorded. Starts 3 s apart with no exit between them also appear
at 2026-10-21T00:20:50/53Z. Host boot: 2026-10-21T20:02:19Z.

## Files

- `01-before.txt`: the pre-gate read, plus the task's action line.
- `02-stop.txt`: T0, the stop, six reads over 30 s, the start, and two reads.
- `03-peek.txt`: `run-seat.ps1`, the proxd.log tail, the runners' children
  four times over 15 s, then the `seat-starts.log` tail.
- `04-cleanup.txt`: the cleanup, then the new proxd's log lines and mesh
  connections.
- `05-log.txt`: `seat-starts.log` around M8.5, and the creation and boot times.

The trees list the walked ancestors (wininit → services → the Schedule
svchost) as well. ANSI colour codes and CRs were stripped from the outputs;
nothing else was edited.
