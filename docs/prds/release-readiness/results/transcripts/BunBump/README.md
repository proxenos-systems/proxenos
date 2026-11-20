# BunBump transcripts

Raw logs, scripts and root lists behind `owed/release-readiness/t7/25`'s close and
`owed/release-readiness/t7/26`'s facts (Bun 1.4.2 to 1.4.4, 2026-11-17 to 2026-11-19).
`SHA256SUMS` lists every file. The scripts name the session's scratch paths as they ran.

## The trust check on both donors (docker rig, mac-dev, linux/arm64)

- `trust-check-rig.Containerfile`: the shipped stage's inputs (the pinned debian, ca-certificates from
  trixie, the pinned node, the Bun donor under test) and the check.
- `guest-trust-check.before.sh` (sha256 `9a3a6ab5…`, the script at `5722a34e`) and
  `guest-trust-check.after.sh` (sha256 `15af34dc…`, the shipped script).
- `measure.sh` and `A-C-D-E-measure.log`: the first run, in which the rig's four rows were an
  instrument error (docker looked for a file named `Dockerfile`); kept.
- `measure-b.sh`, `B-trust-check-rows.log` and `B-row-{42,44}-{cur,prop}.log`: the four rows re-run
  with `-f`. `cur` is the check before, `prop` the check after; 42 and 44 are the donors.
- `measure-c.sh`, `C-root-sets.log`, `bun144.roots` and `node24221.roots`: the bundled roots of
  each donor (`require("tls").rootCertificates`), as SHA-256 of the DER; the 118 of Bun 1.4.4 and of
  Node 24.22.1 are the same sorted list.
- `macos-guest-build-evidence.txt`: lines of the macOS guest image's own build output from the full
  gate (`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`) and the archive's SHA-256.

These are docker-rig runs, not panoptest runs: no panoptest suite runs
`assets/guest-trust-check.sh` today.

## The eight intermediates against Bun's root lists (offline)

`verify-chains.sh` and `verify-chains.log`: `openssl verify` of the incident site's 16 test chains
against each Bun binary's bundled roots. 8 verify under 1.4.2's roots, 0 under 1.4.4's. The inputs
are a third party's and are not copied here; each was fetched on 2026-11-19 and is named by URL and
SHA-256:

| URL | sha256 |
|---|---|
| https://emudhra.we-have-a-problem.com/impacted-intermediates.json | f67b3abe9b4879f4e91874ed041beccd71257f1db41c588c724ccf12aa90c59e |
| https://emudhra.we-have-a-problem.com/roots.json | 119f32cd81a6b5a4e3c4c2df5fe07daa90dc43cafa123a62f0394f1895d92380 |
| https://emudhra.we-have-a-problem.com/chains.zip | afb9d69e8e5fc9eb0c08d5fe4baafc67edbcced2d63af2f9deb62edb6431d4a9 |
| https://emudhra.com/en/post/certificate-security-incident | 0f9a9ebf925ac99a81ed848354a5ffa73363945fe475d3349e14773ee03ef0e1 |
| https://kudelskisecurity.com/research/emudhra-intermediate-ca-private-key-compromise | ca34471201fd9751d6b6127fffcd69a0b241f3097d603305c517d1e806674070 |
| https://bun.com/blog/bun-v1.4.4 | 771ef882dc22589fb7a336e888fffbc05f4a14af7233a0e2e2843122a648b408 |

## The image builds and boots (odin, mjolnir, CI, mac-dev)

Run 2026-11-19. The mjolnir run is from a tree that its method script staged from the head
`ad9a6a9a4ceda251ca2a0a9cf4caf9d0b3a06840` (`git archive` of the head), and the CI run is on that
head. The files are as written by the runs; two are declared excerpts
(`ci/run-44522949960-excerpt.log` and `mjolnir/console-run-excerpt.log`); the scripts name the
machines' home paths as they ran.

- `odin/method/`: the two scripts that ran on odin. `odin-bunbump-stage.sh` extracts `git archive`
  of the head into a new directory on odin; the staged tree was not hashed. `odin-bunbump-legs.sh`
  builds and runs from it, with `PROXENOS_CI_APP_CONTAINER=0`.
- `odin/legs-ssh.log`: the first launch of the legs. It never started (`legs ssh rc=127`): the
  launching shell expanded `~` to the Mac's home path. Kept as an instrument error.
- `odin/legs-ssh-2.log`: the run (the legs' own `rc=1`), and `odin/out-ad9a6a9a/` holds the full
  logs it summarizes. `fc-build.log` (line 372) and `win-build.log` (line 302) each log
  `guest-trust-check: ok (node 24.22.1, bun 1.4.4)`. `fc-live-sandbox.log` holds the sandbox crate's
  Firecracker live tier on the odin-built guest (14 passed), on Firecracker v1.16.1
  (`fc-live-sandbox.log:285`). `live-happy-path.log` holds the Linux
  rootfs boot (`live_happy_path: in-guest bun 1.4.4`). The guard files `ci-app-image.*` and
  `shared-base.*` are each identical before and after.
- `suites.log`: nextest's summary is "1258 tests run: 1252 passed, 6 failed, 4 skipped"
  (`suites.log:12010`). The 6 are all daemon Firecracker tests, each failed before any guest ran:
  `PROXENOS_FIRECRACKER_BINARY` pointed at a VMM that reports v1.16.1, below proxd's v1.16.2 floor.
  An instrument error of the batch, so those six were not exercised in that run; CI's `linux` job
  passed them at the same head (`ci/`).
- `odin/vmm-update.log`: odin's `fc-spike` VMM replaced by the pinned one, fetched with the head's
  `assets/firecracker-vmm/fetch.sh` (`Firecracker v1.16.2`, `8227875c…`); the old binary is kept
  beside it as `firecracker.v1.16.1`. `odin/diag-fc-users*.txt`, read before it: no running
  firecracker, and odin's live daemon resolves its VMM beside its own executable, not from that
  path.
- `odin/legs-ssh-3.log` and `odin/out-ad9a6a9a-2/`: the same legs re-run on the updated VMM
  (`odin/method/odin-bunbump-legs-v2.sh`: a new out dir, and a guard that refuses unless the VMM
  reports the pinned version). The legs' own `rc=0`. nextest's summary is "1258 tests run: 1258
  passed, 4 skipped" (`out-ad9a6a9a-2/suites.log:11870`), the six included. In both runs' counts,
  tests that return early without their opt-in variable count as passed; the 14 Firecracker live
  tests return early in `suites.log` and run in `fc-live-sandbox.log` (14 passed, on Firecracker
  v1.16.2, `out-ad9a6a9a-2/fc-live-sandbox.log:22`). The Firecracker guest archive equals the first
  run's (`out-ad9a6a9a/fc-build.log:493`, `out-ad9a6a9a-2/fc-build.log:482`). The Windows guest's
  vhdx and archive differ from the first run's (`legs-ssh-2.log:30,32`, `legs-ssh-3.log:31,33`), and
  its rootdisk.raw is equal (`out-ad9a6a9a/win-build.log:471`, `out-ad9a6a9a-2/win-build.log:465`).
- `odin/diag-*.txt`: read-only reads after the run. The failing tests' blocks from `suites.log`
  (`diag-index.txt`, `diag-blocks.txt`); the sandbox build script's `output` file, which holds no
  trust-check line, so the Linux base image's own check line was not captured
  (`diag-base-output.txt`); the artifacts' sizes (`diag-sizes.txt`).
- `mjolnir/method/`: the stage script and the PowerShell batch that ran on mjolnir.
  `mjolnir/stage.log`: the staged `bzImage` and `rootdisk.vhdx` equal odin's. `mjolnir/run.log`:
  line 1 is a mis-echo of the command. The build passed and `native_windows_vm` failed 9 of 9 in
  0.04 s: the tests' state directory is a TempDir, and `Store::open`'s custody check refused it as
  owned by `BUILTIN\Administrators`, under the elevated ssh session (`diag-hcs-err.txt`,
  `diag-acl.txt`). The end-state checks passed and no compute system was left.
  State left behind outside the folder: the default `CARGO_HOME` registry went from 34816 to 34696
  files. The rustup listing's "active" marker differs between the two readings, which were taken in
  different directories (the folder, then `src`, whose `rust-toolchain.toml` pins 1.98.0); no
  toolchain was added or removed.
- `mjolnir/console-before.log`, `mjolnir/console-after.log`, `mjolnir/console-run-excerpt.log`,
  `mjolnir/diag-acl-console.txt` and `mjolnir/method/*console*`: a second
  attempt from a PowerShell window at mjolnir's console, in a new folder
  `C:\Users\Public\proxenos-bun-bump-console` that the console user created (state left behind, on
  record). The before and after steps ran over ssh: no compute system was left. The build passed and
  `native_windows_vm` again failed 9 of 9, now on "its DACL grants
  BUILTIN\Administrators": the new folder inherits that grant. One judged
  end-state line differed: a link-local UDP 546 (DHCPv6 client) endpoint present at the start was
  gone at the close. No 1.4.4 Windows guest boot is claimed: `owed/release-readiness/t9/79`.
  `console-run-excerpt.log` is an EXCERPT of the console transcript as read off mjolnir after the
  run by `tools/fleet/win-pwsh -c 'Get-Content -Raw
  C:\Users\Public\proxenos-bun-bump-console\console-run.log'` from mac-dev (2026-11-19, 11:27 PST),
  its output saved to a file: 192 lines, 12419 bytes, sha256 `6e79e1de…`, not in the tree.
  `console-after.log` prints the on-box file's sha256 as `801153e2…`. Computed, not read from the
  box: the read's text with a UTF-8 byte-order mark (EF BB BF) in front and without the read's last
  line ending is 12420 bytes and hashes to `801153e2…`. The excerpt keeps each line of the read byte
  for byte with its line number, except line 43 (a link-local IPv6 address), which it leaves out.
- `ci/run-44522949960-excerpt.log`: an EXCERPT of CI's log at the head (each line keeps its line
  number in the full log; the full log's SHA-256 is in the file's header, and the full log is not in
  the tree). `guest-image-firecracker` logs `guest-trust-check: ok (node 24.22.1, bun 1.4.4)`;
  `linux` embeds that artifact (archive `625b0b8d…`) with the pinned VMM v1.16.2, and its nextest
  run passes the six tests odin did not exercise, and its live tier passes 14 of 14.
- `avf/`: the macOS guest's AVF boot on mac-dev (`live_macos_happy_path: in-guest bun 1.4.4`) and
  the script that ran it.
