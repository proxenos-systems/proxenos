| Id | Date | Decision |
|---|---|---|
| rr-app-daemon-log-1 | 2026-12-22 | Operator: proxd keeps its log file itself, with a small writer of our own instead of a crate, in two files of 25 MiB at most, named by a new option, `--log-file` or `PROXENOS_LOG_FILE`. [§](#rr-app-daemon-log-1--proxd-keeps-its-log-file-with-a-writer-of-its-own) |
| rr-app-daemon-log-2 | 2026-12-23 | Arbiter: on Windows, a log file inside a state directory that does not exist yet or is still empty makes proxd refuse that directory; the limit is stated and not coded around. [§](#rr-app-daemon-log-2--a-log-file-in-a-new-state-directory-on-windows) |
| rr-log-sharing-1 | 2026-12-23 | Operator: whether to share a log with us is the user's own choice. Our texts don't forbid it; they say what a log can hold and offer an email address. [§](#rr-log-sharing-1--sharing-a-log-is-the-users-choice) |

### rr-app-daemon-log-1 — proxd keeps its log file with a writer of its own

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The macOS app's daemon keeps no log (owed release-readiness/t13/208). launchd can write one, but never limits it, so proxd has to. With a small writer of our own and no new crate, or with `tracing-rolling-file` or `file-rotate`, each in a wrapper? And is 2 × 25 MiB right?
- **Decision:** Our own writer, and two files of 25 MiB. proxd gets one new option, `--log-file` (`PROXENOS_LOG_FILE`), and no key in `config.toml`.
- **Why:** The operator gave no reason of their own. The builder's: `tracing-rolling-file` loses its limit when a rename fails and brings `chrono`; `file-rotate` can panic inside a log call and brings a second time library. Either would need a wrapper of our own to mend that, and the last-error file and the panic hook besides. Our writer adds no crate, only writes, and parses nothing.
- **Supersedes:** none

### rr-app-daemon-log-2 — a log file in a new state directory on Windows

- **Date:** 2026-12-23
- **Decided by:** arbiter
- **Status:** in force
- **Question:** On Windows, `--log-file` can name a file inside a state directory that does not exist yet, or is empty and not in custody. The log opens first and makes the directory with inherited access, so the store then refuses it, at this start and at each later one. Found by reading, in the local review; not run. Is the limit stated, is such a path refused, or is the state directory prepared before the log opens?
- **Decision:** Stated, in the option's help, the crate's README and the log module's doc. No code changes.
- **Why:** It fails closed, and the refusal prints the commands that mend the directory. Only a person who sets the option by hand on Windows reaches it; nothing we ship does. Refusing such a path would cover only some of its spellings. Preparing the directory first would change the order that rr-join-j2-startorder-1 keeps.
- **Supersedes:** none

### rr-log-sharing-1 — sharing a log is the user's choice

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The help page on the Mac daemon's log, as first written, told people never to post it, while the bug form asked for lines of it. The log names machines, network addresses, sites and files. Should our texts ask people not to share it?
- **Decision:** No. Sharing a log is the user's own choice. The help page and the bug form say what the log can hold and that an issue is public, and offer an email address for those who would rather not post. Later the product should have a way of its own to send a log or settings, which shows them first; that is not part of this change.
- **Why:** The log is the user's, and somebody who reports a problem may want to share it. Our part is to say what is in it.
- **Supersedes:** none
