| Id | Date | Decision |
|---|---|---|
| rr-dial-leak-fix-7 | 2026-12-22 | Operator: a test in CI, with two daemons on one Linux machine and real OpenSSH, may stand in for the run on the live mesh that owed t13/81 waited for; the close names what the test does not cover. [§](#rr-dial-leak-fix-7--a-ci-test-stands-in-for-the-linux-run-on-the-live-mesh) |

### rr-dial-leak-fix-7 — a CI test stands in for the Linux run on the live mesh

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-dial-leak-fix-2 keeps owed release-readiness/t13/81, and with it DIST-12, open until a killed ssh and a bulk transfer have run from Linux over the live mesh with real OpenSSH. That needs a grant with a Linux machine as the dialer. #1022 brings a test that runs both in CI's `linux` job, with two real daemons, a real sshd and stock OpenSSH on one machine. May it stand in for the live run?
- **Decision:** Yes. t13/81 closes on the test, passed on Linux, and its close names what the test does not cover: two machines, a relay path and a release build.
- **Why:** The operator gave no reason of their own. The builder's: the dial sees only its own pipe and its local daemon socket, so the code under test does not depend on what is left out, and a test in CI runs again on every later change.
- **Supersedes:** rr-dial-leak-fix-2 (in part: that t13/81 stays open until the Linux run over the live mesh)
