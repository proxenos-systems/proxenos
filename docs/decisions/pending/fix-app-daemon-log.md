| Id | Date | Decision |
|---|---|---|
| rr-app-daemon-log-1 | 2026-12-22 | Operator: proxd keeps its log file itself, with a small writer of our own instead of a crate, in two files of 25 MiB at most, named by a new option, `--log-file` or `PROXENOS_LOG_FILE`. [§](#rr-app-daemon-log-1--proxd-keeps-its-log-file-with-a-writer-of-its-own) |

### rr-app-daemon-log-1 — proxd keeps its log file with a writer of its own

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The macOS app's daemon keeps no log (owed release-readiness/t13/208). launchd can write one, but never limits it, so proxd has to. With a small writer of our own and no new crate, or with `tracing-rolling-file` or `file-rotate`, each in a wrapper? And is 2 × 25 MiB right?
- **Decision:** Our own writer, and two files of 25 MiB. proxd gets one new option, `--log-file` (`PROXENOS_LOG_FILE`), and no key in `config.toml`.
- **Why:** The operator gave no reason of their own. The builder's: `tracing-rolling-file` loses its limit when a rename fails and brings `chrono`; `file-rotate` can panic inside a log call and brings a second time library. Either would need a wrapper of our own to mend that, and the last-error file and the panic hook besides. Our writer adds no crate, only writes, and parses nothing.
- **Supersedes:** none
