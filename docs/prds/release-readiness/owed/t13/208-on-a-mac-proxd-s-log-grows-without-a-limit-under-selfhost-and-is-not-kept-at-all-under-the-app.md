# owed/release-readiness/t13/208 — on a Mac, proxd's log grows without a limit under selfhost and is not kept at all under the app

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Before builds go to outside testers (operator, 2026-12-22; PRD DIST-19), for the app half only: the app keeps
> proxd's log. The rest is after 1.0.
> **Filed:** 2026-12-22 — mesh-client, found while listing what a tester should save when a seat stays off the mesh; number assigned by the orchestrator

## The gap

proxd writes its log to stdout and leaves the rest to whatever started it. On a Mac that goes wrong in two ways.
- **selfhost: no limit.** `write_plist` in `tools/selfhost/selfhost` sends stdout to `logs/proxd.out.log`, and nothing
  rotates or cuts that file. On one seat it was 10,174,847,564 bytes on 2026-12-22, with a first line from 2026-06-17.
- **The app: no log.** The LaunchAgent that the app writes (`app/src-tauri/src/launchd.rs`, `plist_contents`) names no
  file for stdout or stderr. So when a tester's seat fails, there are no lines to read or to send. That launchd discards
  the output is not measured.

**2026-12-23, PR #1030.** The app half is built: the LaunchAgent names a log file, and proxd keeps it itself, in
`~/Library/Logs/Proxenos`, in two files of at most 25 MiB each (rr-app-daemon-log-1). If "Start the daemon at login" was
last turned on in version 0.31.1 or earlier, there is no log until the switch is turned off and on once. Not seen yet:
this file written by a proxd that launchd started. That is looked at with the release build, before an outside tester
gets one. The app's bullet above is the text as filed. What is left is selfhost's file; selfhost does not use the new
option (`--log-file`, `PROXENOS_LOG_FILE`) yet.

## Bounds

- Linux is not affected: selfhost and the app both start proxd under systemd, whose journal keeps the lines and by default
  has a limit of its own.
- About three quarters of the large file, 7.7 GB, came in two hours from one fault. Ordinary days write 16 to
  42 MB. That seat's own `config.toml` sets iroh's log to debug; the default is `info`, which writes far less, so a seat
  at the default grows slowly. A fault that repeats an `info` or `warn` line would still fill it.
- `future/0224` is about the app's own warnings, not proxd's. One answer could serve both.
- Windows was not looked at.
- The app half's tests are `log_file::tests`, `log_file_e2e` and `plist_names_the_log_file_for_the_daemon`. On macOS 30
  splices at 83a49d0518df234a710884dcc8eebd1be7d749b6 were all MET, panoptest runs 20261223-110527Z-13309-000000 to
  20261223-111734Z-99096-000000. Controls: 20261223-111745Z-2804-000000, 23 passed, 3 of them marked leaky by nextest;
  20261223-111758Z-5705-000000, 1 passed. No splice for `a_moved_and_replaced_file_stays_within_the_limit`, which can fail
  only on Windows, nor for the property test `two_files_within_the_limit`, whose table twin has three.

## Candidate fix

- One place for both: proxd writes its own log file in the state directory, with a size limit and one older file kept, and
  the two Mac starters stop deciding. This needs a small writer of our own or a new dependency, which is the operator's.
- Smaller, for selfhost only: `selfhost update` moves the file aside, while proxd is stopped, once it passes a size. That does not
  stop a fault between two updates.
- For the app at the least: name a log file in the LaunchAgent, with the same limit question.
- **2026-12-25, PR #1090.** A refresh now writes the LaunchAgent again, and the log file with it. The app offers one only
  while the old daemon still runs. Once Restart or a new login has started the new one there is no offer, and no log until
  the switch is turned off and on. Read from the code, not run. #1090 leaves it: a fix changes what Restart does, or when
  the app offers a refresh.
- A pin: a proxd whose log passes the limit keeps two files, and their sum stays under it.
