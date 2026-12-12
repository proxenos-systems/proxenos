# T1-02 — mjolnir's seat runner after the task stop (owed t1/02)

Measured 2026-10-30 (UTC) on mjolnir's live seat, from mac-dev over
`tools/fleet/win-pwsh --batch`, in a release-readiness builder session. proxenos-cf granted
the mjolnir token for each read, and the operator said ready in that session
before the stop. The batches wrote no file on mjolnir and bounded their own
waits (the stop batch had a 150 s deadline). The cleanup ended two processes
(28776, 22104), on the operator's words. Every command that produced the
outputs is in `scripts/`, unedited from the runs: the `a-*`/`b-*` files ran
with `-f`, and the `c-*` files hold the inline `-c` commands whose output is
appended to a file (each names which). `tree.ps1` is the tree read that the
`a-*` batches start with.

## The result

**The runner survives `Stop-ScheduledTask -TaskName proxenos-seat`.** The
stop ended only the task's `conhost.exe`. The runner (`powershell.exe …
run-seat.ps1`), its `cmd.exe` and `proxd.exe` all kept running, so the seat
never left the mesh. `Start-ScheduledTask`, issued while that chain lived,
started a second runner beside the first. From 03:09:49Z the second runner
started proxd every 10 s, and each start exited with code 1 within 9–48 ms
(`seat-starts.log`; 48 ms on the first try, 9–21 ms after). That fits proxd
refusing the held `daemon.lock`, but the cause was not read: the proxd.log
tail shows no line for those starts.

| read (UTC) | task | conhost 17732 | runner ps 28776 | cmd 25228 → proxd 22104 | conhost 7804 → runner ps 11660 |
|---|---|---|---|---|---|
| 02:58:28 (`01`) | Running | alive | alive | alive | — |
| 03:09:17 T0 (`02`) | Running | alive | alive | alive | — |
| stop issued 03:09:18.379 | | | | | |
| T+2 … T+30 s (`02`, 6 reads) | Ready | **gone** | **alive** | **alive** | — |
| start issued 03:09:49.252 | | | | | |
| T+5, T+20 s (`02`) | Running | gone | alive | alive | **alive** (no lasting child) |

`a-stop.ps1` takes each time BEFORE its call but labels it "returned @"; the
times above are when the call was issued. The T+N s offsets run from a clock
read just after each call returned.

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
Runner 11660 started proxd 33260 at 03:12:30Z, and it bound its sockets
(`a-cleanup.ps1`). The two `c-04` reads appended after `=== end` show its
standing startup WARN lines and a mesh connection registered at 03:12:43Z.
One runner remains.

## After the kill: what an orphaned runner does (`05`, `06`, `07`)

Today's measurement started the task while the old chain still ran, so it
does not show what the orphaned runner does once its proxd is killed. The
seat's whole `seat-starts.log` (`06`) holds 7 earlier kills (`exit -1`) with
the same shape: one `start` exactly 10 s after the kill, then no further
line from that runner. Two things are inferred, not recorded. First, the log
is shared by every runner and its lines carry no PID, so which `start` is
the old runner's and which the task's comes only from the 10 s offset (the
loop's sleep); on 10-21 the two are 3.3 s apart. Second, a task stop before
the kill is recorded only for 10-22 (`l3-install.ps1`); for the others it is
inferred from the same pattern.

| kill (`exit -1`) | +10 s `start` (old runner, inferred) | other `start` (task, inferred) | lock at +10 s | proxd.log at +10 s (`07`) |
|---|---|---|---|---|
| 10-08 05:43:56 | 05:44:06.25 | 05:44:09.93 | free | no startup; the next is 05:44:09.99, the task's |
| 10-14 06:21:58 | 06:22:08.22 | 06:23:34.62 | free (86 s) | no startup; the next is 06:23:34.68, the task's |
| 10-14 06:25:24 | 06:25:34.59 | 06:30:16.05 | free | not read |
| 10-15 05:49:21 | 05:49:32.01 | 06:07:09.13 | free (17 min) | no proxd line at all, 05:49:20–05:52:59 |
| 10-15 20:18:42 | 20:18:52.07 | 20:18:45.34 | held | not read |
| 10-21 00:20:43 | 00:20:53.71 | 00:20:50.38 | held | one startup, 00:20:50.65, the task's |
| 10-22 22:15:41 (M8.5 L3) | 22:15:51.88 | 22:15:45.92 | held | one startup, 22:15:45.98, the task's |

What this shows, and no more:
- **Lock free (3 read: 10-08, 10-14 06:21, 10-15):** no proxd started from
  the relaunch, and on 10-14 and 10-15 the seat stayed down until the next
  task start.
- **Lock held (10-21, 10-22):** proxd.log cannot tell. A proxd refused by the
  held lock writes no proxd.log line (today's second runner's starts left
  none), so a relaunch that started and was refused looks the same as one
  that started nothing. The missing exit line says only that the runner
  wrote nothing more.
- **The runner afterwards:** host boot was 2026-10-21T20:02:19Z (`05`), so 6
  of the 7 events predate a reboot that would have ended any survivor. Only
  10-22's is covered by today's T0 tree, which held no runner older than
  22:15:45Z.

Why the relaunch fails with the lock free is unverified (a guess: the
runner's console host is gone). The re-root stop therefore ends the runner
explicitly instead of relying on it. One earlier `exit -1` (10-08 00:35:18)
has no +10 s start at all.

**Instrument failures, disclosed.** `b-history.ps1`'s proxd.log pass
(`06`: "lines in window: 0") and the `c-07` probe's `[IO.File]::ReadLines`
("lines=0" on a 29 MB file) are failed reads, not zero-line measurements. The
likely cause is `ReadLines` opening with `FileShare.Read` while cmd's `>>`
writer holds the file, but stderr was not captured, so that is not
confirmed. The `c-07` window reads use `Select-String`, which read the file
(35 matches in M8.5's window). `c-04`'s first read truncates with the
pre-strip line length, so every matched line shorter than 200 characters
after the ANSI strip threw and was dropped to uncaptured stderr: of up to 8
selected lines, only 3 long WARN lines were printed, and shorter ones the
pattern selects (the ready line among them) were lost. The 03:12:43Z mesh
connection comes from its second read, which cuts the long
`conn_registered` lines at a fixed 140 and is unaffected. No batch captured
stderr.

## The prose sweep

`scripts/prose-grep.sh` over `docs tools .claude/rules` for: "seat stopped",
"stopped only the seat", "stops the seat", "stop the seat", "seat is down",
"one runner", "run-seat", "Stop-ScheduledTask", "task stop". Each mjolnir hit
is classified below. The other hits are a different subject (CI runners,
byzantion logs, `future/0194`, `m85`, saga's `test-mesh.md`).

| hit | class |
|---|---|
| `reroot-runbook.md` §3 row, §8 steps 2 and 4; `README.md` (PRD) W3 stop line and the T1+T2 row | corrected in this PR |
| `gortyn/results/M8.5-real-fleet.md` :70 and the ABORT clause | a dated note at each in this PR; both stand as written, the ABORT clause on the 3 lock-free kills |
| `future/0255` | dated note in this PR (the job-object option; the kill acted as the remedy in the lock-free stops) |
| `tools/reroot/reroot-kit.ps1` :20, :172, :182 ("task stop, then any surviving runner or proxd.exe") | consistent |
| `gortyn/phase-8-code-security-review.md` W14 (:584) and :760; `gortyn/phase-2-loopback-sshd-runbook.md` :590; `future/0317` :24 | consistent: a runner whose task is running restarts proxd after proxd's own exit, as today's second runner did; T1-02 concerns a runner orphaned by the task stop |
| `gortyn/results/transcripts/M8.2-mjolnir.txt` :51, :68; `M8.3-mjolnir.txt` :65, :68; `M8.4-mjolnir.txt` :34; `windows-store-upgrade-mjolnir.txt` :50; `M8.5/l3-01-install-mjolnir.txt` :3 and `l3-install.ps1` :44; `T13c/mjolnir-seat-pause.log` :2; `M8.2.jsonl`, `M8.3.jsonl`; `phase-8-windows-fleet-ssh.md` :904 | raw records as run; true when read: each says proxd was gone and the pipe free at that moment, which the kills in the table above made so; what the orphaned runner did 10 s later is the table's |
| `gortyn/results/transcripts/M8.4-mjolnir.txt` :44 ("one runner") | not determined: M8.4's kill (10-15 20:18:42) has a +10 s start at 20:18:52 with the lock held and proxd.log not read, so whether an old runner remained beside the task's is not recorded |
| `owed/release-readiness/t1/02` body | the question as filed; the Fixed line answers it |

## Files

- `01-before.txt`: the pre-gate read, plus the task's action line.
- `02-stop.txt`: T0, the stop, six reads over 30 s, the start, and two reads.
- `03-peek.txt`: `a-peek.ps1` (`run-seat.ps1`, the proxd.log tail, the
  runners' children four times over 15 s), then `c-03-starts-tail.ps1`.
- `04-cleanup.txt`: `a-cleanup.ps1`, then `c-04-after-cleanup.ps1`'s two reads.
- `05-log.txt`: `seat-starts.log` around M8.5, and the creation and boot times.
- `06-history.txt`: `b-history.ps1`, the whole `seat-starts.log`.
- `07-proxd-log-windows.txt`: `c-07-proxd-log-windows.ps1`'s three reads.

The trees list the walked ancestors (wininit → services → the Schedule
svchost) as well. ANSI colour codes and CRs were stripped from the outputs,
and the `c-*` outputs were appended with `tee -a` or concatenated with a
`===` header line; nothing else was edited.
