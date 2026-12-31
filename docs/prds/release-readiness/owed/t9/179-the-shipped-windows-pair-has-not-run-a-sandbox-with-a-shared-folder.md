# owed/release-readiness/t9/179 — The shipped Windows pair has not run a sandbox with a shared folder

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **The first published Windows build** (operator, 2026-12-26): the run below is done before it ships.
> **Filed:** 2026-12-26 — windows-helper, from two findings on #1092's change, in a review of #1101

## The gap

Since `t6/03` (PR #1092) the Windows helper adds a sandbox's shared folders with the rights of the user it works for. The
two programs that ship have not done this together yet: the helper as `install-service` puts it in place, and an ordinary
`proxd` of a user at the desktop.

## Bounds

- Most of the way has run. On 2026-12-25, on Windows 11, the helper of `e9a7909d335f5a54e848fe75a28afb6aba3053c0` ran as a
  LocalSystem service, and a program at the desktop, without admin rights, asked it for a sandbox with two shared folders.
  The guest read the user's file in both, wrote in the writable one and could not write in the read-only one. It tried 24
  times to get into places there that are closed to this user, and was refused each time.
- That service was a temporary one beside the installed helper. The program was a test with proxd's sandbox code in it, not
  `proxd`, and that code changed once more in the same PR (`d07b804f`).
- In the live tests that #1092 cites, the test's own process, with admin rights, does the helper's work.

## Candidate fix

1. One run with the build that is to ship, or with one of the same code: the helper installed with `install-service`, `proxd`
   started as a user starts it, without admin rights, and one sandbox with a writable and a read-only shared folder. It uses
   the user's own files in both and is refused in a place that is closed to this user. After its end no VM is left. In the
   same run, each of the three built-in recipes (`claude-code`, `opencode`, `pi`) is launched through that `proxd` with its
   shared folders and answers one question from a local model (`owed/release-readiness/t4/21`).
2. `tools/m98/run-mjolnir.sh`, line 102, still gives the VMs' own accounts (`S-1-5-83-0`) the right to change the folder that
   its first arm shares (`M98_WORKSPACE_DIR`). #1092 took such grants out of the live tests, because the user's rights have to
   be enough. With this one left, the arm would also pass if a folder were served with the VMs' rights. The line goes, and so
   does the right on the folder itself, which the script uses again on each run. That comes before the script's next use.
