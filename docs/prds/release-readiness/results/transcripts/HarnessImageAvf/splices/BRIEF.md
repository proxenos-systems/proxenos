# B24 live splice batch: brief for the non-author verifier

- Worktree: `<worktree>`.
- Branch: `release-readiness/avf-harness-image`; the head is `git rev-parse HEAD` at your start.
- Window: mac-dev's AVF lock is held by the author's session (proxenos-cf granted it 2026-11-04
  01:51 PST; the author's holder releases by ~02:35 at the latest). You run INSIDE that window and
  finish by ~02:30, or report where you stopped.
- **First, the live legs:** `FLEET_LOCK=0 PROXENOS_LIVE_AVF_TESTS=1 scripts/gate.sh avf` from the
  worktree (FLEET_LOCK=0 because the author already holds the lock for you; without it gate.sh
  waits on that holder). Record its `GATE:` line and every AVF harness-image leg's PASS/FAIL, and
  the log path. Then the splices below. The probe legs (PROXENOS_AVF_FORMAT_PROBE) are NOT part
  of this batch: do not set it.
- The guest image in this worktree's target was built from this tree by the author before you
  start. Do NOT unset or set `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`: changing it re-runs build.rs and
  rebuilds the guest (~15 min).

## Predictions (written by the author BEFORE any splice ran)

| id | patch | selected test (nextest filter) | predicted |
|---|---|---|---|
| S1 | `S1-swap-in-gap.patch`: a fresh 8 GiB file is renamed over the image path between R5's release and the start | `test(=native_macos_vm::vm_harness_image_persists_unsynced_writes_and_holds_its_lock)` | MET: the first create is refused `InvalidSpec` "… was replaced while the VM opened it" (the leg panics "create with a harness image failed") |
| C1 | `C1-swap-without-check.patch`: S1's swap, and the post-start check removed | same | VIOLATED (the control): the swap goes undetected, VZ runs on the swapped file (`new` format), and the leg passes |
| S5 | `S5-no-destroy-flush.patch`: destroy no longer flushes | same | MET: `late` is missing on the second VM (the old branch's splice (a)) |
| S6 | `S6-no-precheck-flock.patch`: `open_and_lock` takes no flock | same | MET: the second create is not refused by the pre-check; the framework refuses it at start ("avf start: … storage device attachment is invalid"), so the leg's `ResourceUnavailable` match panics (the old branch's splice (b)) |
| S7 | `S7-no-exit-flush.patch`: `flush_harness_images_before_exit` returns before flushing | `test(=native_macos_vm::vm_harness_image_is_flushed_before_the_daemon_exits)` | MET: the flush leg loses `late` |

Batch control: C1 is this batch's one control (unspliced behaviour except the swap; VIOLATED
expected).

## Procedure (per splice; one at a time; the tree must be clean between)

```
cd <worktree>
git status --short            # only untracked files (.claude/*); no M lines
git apply .claude/splices/<id>.patch
export PROXENOS_LIVE_AVF_TESTS=1
# Build exactly what the discriminate suite will exec (`cargo nextest run --workspace -E …`),
# then sign the sandbox binaries the way scripts/gate.sh avf does (its lines 150-164: list
# with --workspace, sign both the lib and the `::integration` binary).
cargo nextest run --workspace --no-run -E '<filter>'
for b in $(cargo nextest list --workspace --list-type binaries-only --message-format json 2>/dev/null \
    | python3 -c 'import json,sys; b=json.load(sys.stdin)["rust-binaries"]; print("\n".join(b[k]["binary-path"] for k in ("proxenos-sandbox", "proxenos-sandbox::integration")))'); do
  scripts/codesign-proxd-macos.sh "$b"
done
panoptest run discriminate --root "$PWD" --print-run-id --param filter='<filter>'
git apply -R .claude/splices/<id>.patch
git status --short            # clean again
```

- Signing is mandatory. An unsigned binary PARITY-SKIPS the leg ("test binary lacks
  virtualization entitlement"), which PASSES and would read as a false VIOLATED. For every run,
  check the run's output (`panoptest output <run id>`) shows the leg RAN: no `parity_skip` /
  "lacks virtualization entitlement" / "embedded guest image is empty" line. A run that skipped
  is reported as an instrument failure, never as a verdict.
- Do not take or release the mac-dev lock: the author's session holds the window. Nothing in
  this procedure takes it (only `scripts/gate.sh avf` / a `full`/`fast` tier with
  PROXENOS_LIVE_AVF_TESTS does; do not run those).
- The signing must survive into the discriminate run: cargo must not relink. Check with `codesign
  -d --entitlements - <integration binary>` after the run if the leg looks skipped.
- If `scripts/gate.sh avf`'s signing differs from the loop above (read `scripts/gate.sh` lines
  140–170), follow gate.sh's way and say so.
- Rule 14: copy each cited run's directory (`.panoptest/runs/<id>/`, meta.json at least) into
  `.claude/runs/<id>/` as soon as the run ends.

## Report (write `.claude/splices/RESULT.md`, then reply)

For each id: the run id, verdict (`met | violated | instrument_error`), the failing assertion's
text from `panoptest output` (MET) or the pass line (VIOLATED), and whether it matched the
prediction. Note anything you changed in the procedure and why. Do not edit any source file
except by applying and reversing the patches; do not commit.

## Addendum (2026-11-04 02:00 PST, written by the author AFTER the first batch, BEFORE C1′ ran)

The first batch's C1 came back MET, not the predicted VIOLATED (run `20261104-095556Z-70625-000000`).
The cause is in C1's patch: it swaps the file on EVERY create, so the leg's second create also
attached a fresh zero file, which the guest adopted (`old`), fsck refused, and init panicked
(`:718`, no handshake). C1's first create, the one under test, returned OK on the swapped file,
which is the undetected swap; the leg could not pass afterwards. S1's prediction also named a stale
class: the fix round (`0ce2f429`) made the refusal `Backend`, which is what S1 showed.
C1 stays cited as observed. C1′ is the control with the swap on the process's first create only.

| id | patch | selected test | predicted |
|---|---|---|---|
| C1′ | `C1b-swap-first-create-without-check.patch`: S1's swap on the FIRST create only, and the post-start check removed | `test(=native_macos_vm::vm_harness_image_persists_unsynced_writes_and_holds_its_lock)` | VIOLATED (the control): the first VM runs on the swapped file and formats it (`new`), the lock assertions hold (the framework locks the file now at the path), the second create adopts that same file, and the leg passes |
