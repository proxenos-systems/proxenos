# Verifier report — B20 F2 odin batch S5–S7 (non-author)

- Predictions file `.claude/verifier-predictions-odin.md`: sha256
  `d8cefb934658c928c86190c12d8c3b40baa160ade32e7003c9bf1682f745415f` (Mac copy, mtime
  2026-11-03T22:19:13-0800) — equals the frozen value; the odin copy hashes the same. Checked
  before any run.
- `panoptest --version` on odin: `panoptest 0.6.0-dev`.
- Head: `8de54fb8485b4908d0c9d697b82d066780aa71db` (odin tree `.staged-head` = `8de54fb8`; the
  Mac worktree HEAD is the same commit). Each spliced file's orig sha256 in `odin-hashes.txt`
  equals `git show 8de54fb8:<file> | sha256sum` on the Mac.
- Patch sha256 on odin = the Mac worktree's `.claude/splices/` copies (full hashes:
  S5 `d19cca73450d340e76ef…`, S6 `5a6ac4676bf045e83617…`, S7 `51c92ad6ad3a103b7034…`).
- Box run: one `fleet-lock.sh --name rr-main-findings-verifier --eta 30 --wait 1800` run. It
  queued about 1 min behind `rr-seccomp`, then held the lock 06:25:28Z–06:27:09Z. The script was
  my own, `~/fleet/rr-main-findings-verifier/verifier-odin.sh` (sha256 `27a79d56…`), and its log
  is `~/fleet/rr-main-findings-verifier/run.log`. Env: `. ~/.fleet-toolchain-env`,
  `PROXENOS_REQUIRE_SSH_TOOLS=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1`.
- Filter (unchanged, all four runs): `test(/(^|::)g1_container_clone_push_refusal_and_revocation$/)`.
- Per splice, the script checked: orig sha256 → `git apply` → the spliced sha256 equals
  `odin-hashes.txt` → run → `git apply -R` (also run by an EXIT/INT/TERM/HUP trap) → orig sha256
  again. All checks passed. Each splice run's stderr shows `Compiling proxenos-sandbox` and
  `Compiling proxenos-daemon`, so the spliced code was rebuilt.

## Rows

The failing test in every splice run, from junit, is
`proxenos-daemon::integration` `ssh_e2e::g1::g1_container_clone_push_refusal_and_revocation`.

- splice S5 (`d19cca73450d340e`) at 8de54fb8: discriminate `20261104-062528Z-857517-000000` MET, 1 selected / 1 failed; control `20261104-062651Z-876257-000000` VIOLATED
  - junit failure message: `Error: git clone ssh://dustin@<odin-lan-address>:46735/tmp/.tmpjKjw9x/repo.git inside the sandbox: exit 128: Cloning into '/harness/repo'...`
  - prediction: MET 1/1, the in-sandbox `git clone ssh://…` fails (exit 128). **Matches.**
- splice S6 (`5a6ac4676bf045e8`) at 8de54fb8: discriminate `20261104-062543Z-863271-000000` MET, 1 selected / 1 failed; control `20261104-062651Z-876257-000000` VIOLATED
  - junit failure message: `Error: ssh -G printed no identityagent: host <odin-lan-address>`
  - prediction: MET 1/1, "ssh -G printed no identityagent". **Matches.**
- splice S7 (`51c92ad6ad3a103b`) at 8de54fb8: discriminate `20261104-062557Z-868761-000000` MET, 1 selected / 1 failed; control `20261104-062651Z-876257-000000` VIOLATED
  - junit failure message: `Error: waiting for the agent socket to close`
  - prediction: MET 1/1, "waiting for the agent socket to close". **Matches.**
- control (no patch): `20261104-062651Z-876257-000000` VIOLATED, 1 selected / 1 passed / 0 failed
  (prediction: VIOLATED, 1 / 0). **Matches.**

## Mismatches

None. Every verdict, count and failure text matched the frozen prediction. Nothing was re-run and
the filter was not changed.

## Final per-file sha256 on odin (tree left unspliced)

| File | sha256 | = orig |
|---|---|---|
| crates/proxenos-sandbox/src/egress/proxy.rs | `1865d5f93c3ccf6aa91d9ee7b7aa9d6bbaa3d125dd2fa5870fa299dd0b49a811` | yes |
| crates/proxenos-sandbox/src/ssh_plumbing.rs | `1c589905ff14dad7669490bfabaac86cd8fad044dc197ec66f5f1d0f4f007c25` | yes |
| crates/proxenos-daemon/src/agent.rs | `d4f72b29583620db4271d88d3a76bcd8ca6d1afe5cf2e97d6fa8b710d2b9b719` | yes |

## Kept runs

Each run's `meta.json` and `junit.xml` were copied to
`.claude/runs/odin-verifier-<run id>/`. On odin the junit sits at
`artifacts/nextest/panoptest_isolated/junit.xml`, not at the brief's `artifacts/nextest/junit.xml`.
The run dirs:

- `.claude/runs/odin-verifier-20261104-062528Z-857517-000000/` (S5)
- `.claude/runs/odin-verifier-20261104-062543Z-863271-000000/` (S6)
- `.claude/runs/odin-verifier-20261104-062557Z-868761-000000/` (S7)
- `.claude/runs/odin-verifier-20261104-062651Z-876257-000000/` (control)
