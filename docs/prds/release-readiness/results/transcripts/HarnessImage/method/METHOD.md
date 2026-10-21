# Harness-image measurement — method (2026-10-19)

Design: `~/workspace/proxenos/.claude/rr-harness-image/rr-harness-image-design.md` §8.
Ported from `docs/prds/release-readiness/results/transcripts/NativeVm-HH-FC/method/` (main).
Splice: worktree `.claude/worktrees/rr-harness-image-splice`, branch `scratch/harness-image-splice`
(never pushed). Measurement only: numbers vs the proposed margin as a REFERENCE; gates pass/fail.

## 0. The instrument (splice)

- `crates/proxenos-sandbox/src/backend/splice_image.rs`: at every VM create, proxd reads the file
  named by `PROXENOS_SPLICE_IMAGE_CTL` (key=value). `mode=on` replaces the harness role's mount
  token by guest path (`/harness`): FC `proxenos.tmpfs.<n>=/harness:<size>`, AVF
  `proxenos.mount.<i>=<tag>:/harness:rw` (+ its virtio-fs share dropped) with
  `proxenos.disk.0=/dev/vdb:/harness:<new|new-nolazy|old>`. No harness token ⇒ create refused
  (an arm never silently runs on the old realization).
- Image open (M2 shape): `O_CREAT|O_EXCL|O_NOFOLLOW` mode 0600, else `O_RDWR|O_NOFOLLOW`; `fstat`
  must show regular file, owner = euid, `nlink == 1`, mode 0600, else refused; `chattr +C` at
  create when `nocow=1` (btrfs); `set_len(8 GiB)` sparse; `flock(LOCK_EX|LOCK_NB)` (std
  `File::try_lock`) unless `lock=off` (the sabotage); `new` iff created or `st_blocks == 0`.
- FC: the locked descriptor is handed to the VMM with `pre_exec` clearing `FD_CLOEXEC` in the
  CHILD only; proxd then closes its own copy (never `LOCK_UN`): the lock lives exactly as long as
  the VMM. `PUT /drives/harness` (`is_read_only:false`, `is_root_device:false`, `cache_type` from
  ctl) with `path_on_host = /proc/self/fd/<n>` (`attach=fd`) or the path (`attach=path`).
- AVF: a second `StorageDeviceConfiguration::disk_image(path, false)`; proxd holds the lock in a
  per-sandbox map, closed at an observed destroy (an unconfirmed destroy returns Err before it)
  and at proxd exit. `attach=fd` tries `/dev/fd/<n>` (recorded; VZ opens in its XPC process).
- Guest (`proxenos-agent-entrypoint` `linux.rs`, after the tmpfs mounts): checks
  `/sys/block/vdb/ro == 0`; `new` → `/usr/sbin/mke2fs -t ext4 -q -F -E lazy_itable_init=<1|0>`;
  ALWAYS `/usr/sbin/e2fsck -p` (rc 0/1 mount; rc > 1 refuses boot with "delete the image to
  reset"); mount ext4 `nosuid,nodev` + `errors=remount-ro`; writes
  `/run/proxenos/proxenos-disk.txt` (`mkfs_ms fsck_rc fsck_ms mount_ms`), which every step's
  prelude prints as `HH_DISK`.
- Guest images: `e2fsprogs` added to the FC and macOS rootfs stages; built from the splice tree;
  archive sha256 recorded. FC landlock: the spec still carries the `/harness` tmpfs mount, so the
  RW set still names `/harness` (the realization changed only in the token) — verified by W5.
- Instrument sanity (the fresh verifier, before ANY sample): `findmnt -T /harness` shows
  `/dev/vdb ext4 rw,nosuid,nodev,…,errors=remount-ro`; `token=off` ⇒ the prelude's
  `HH_WRONG_FS` (exit 97) fires; `mode=off` ⇒ tmpfs (FC) / virtiofs (AVF) as today.

## 1. Arms

All arms put the bench HOME at `$R/home` with `R` = the arm's mount root (prelude refuses the wrong
fs, exit 97). The pi recipe's own setup runs at every launch with `HOME=/harness` exactly as the
product does; its `launch.setup_report.wall_time_elapsed_ms` is recorded per launch (`setup_ms`).

| tier | arm | R | fs | realization |
|---|---|---|---|---|
| FC | IMG-U | /harness | ext4 | splice on, `cache=Unsafe`, `attach=fd`, `nocow=1` |
| FC | IMG-W | /harness | ext4 | splice on, `cache=Writeback`, `attach=fd`, `nocow=1` |
| FC | TMPFS | /harness | tmpfs | splice off — today's product (1 GiB tmpfs) |
| FC | 9P (drift, 1 round) | /workspace | 9p | splice off, workspace bind — the FC half's arm |
| AVF | IMG | /harness | ext4 | splice on (default sync mode = what the pinned initializer gives) |
| AVF | VFS | /harness | virtiofs | splice off — today's managed harness folder |
| AVF | HOST | host dir | apfs | the official node v24.16.0 darwin-arm64 (SHASUMS-verified), unpinned |
| HCS | IMG / NATIVE / NVM | — | — | only on the coordinator's go (§6) |

FC TMPFS is the design's comparator ("today's tmpfs, empty home"); AVF VFS is the comparator
there. Per-round fresh state: IMG arms start from a NEW image (the previous round's image is
`mv`ed to `$RUN/img-archive/` — purge = delete per design Q2; the bench moves instead of deleting,
so evidence is kept); VFS's managed folder is moved aside the same way; TMPFS is fresh per VM.

## 2. Workloads (per round, per arm: launch A then launch B; arm order rotated per round)

Unchanged from the FC method unless noted: W1 cold (network) install CC + pi; W2 warm offline
reinstall; W3 `--version` first + 4 repeats (resolve check under `$R/home`); W4 node in-process
ops + find/du/statwalk/npm ls; W5 locks/atomic/symlink/socket; W6 manifest A → B; W3s (seeded
setup verbatim on THIS home); W3p. Launch B order as in the FC method (TMPFS: W3s before W3).
New:
- **W3s-skip** (launch B, populated arms): `w3s-skip.sh` = for each of CC / pi, compare the
  installed `--version` with the pin, install only on mismatch; timed per tool and total. On
  TMPFS (empty home) it degenerates to W3s (reported, not compared).
- **HH_DISK** per step (the guest's mkfs/fsck/mount timings for that boot).
- **W6-img** persistence: the in-guest manifest of A (end) vs B (start) — metadata + content
  digests, cred mode 600, relative link. (No host manifest: the host never mounts the image.)
  Control: TMPFS B must FAIL to match.
- **fsck-n** (end of A and B on IMG arms, and after every W8 recovery):
  `sync; mount -o remount,ro $R && e2fsck -fn /dev/vdb; mount -o remount,rw $R` — record rc
  and output tail; if the remount-ro fails, `e2fsck -n` on the rw mount (labelled `live`).
Rounds: pilot round 1 (excluded) + rounds 2–6 counted (n = 5 per arm; W3/W4 n = 10 via repeats).

## 3. Extras (after the rounds; FC unless stated)

- **Sizes:** host `stat -c '%b*%B'`/`du --block-size=1` of the image: right after create (0),
  after a boot that only sleeps 30 s and then 90 s (lazy inode init, `lazy=1`), the same with
  `lazy=0` (+ its `mkfs_ms`); after W1; after each of W7's 8 relaunches; after deleting the pi
  prefix in-guest + `sync` + `fstrim -v $R` (expected: no shrink; fstrim's answer recorded).
- **W7:** 8 relaunches on one image (W3s + W7 stage), growth per launch (in-guest `du` + host
  allocated bytes).
- **W8a-img:** VM destroyed mid pi install (asserted mid-install), n = 2, then recovery launch:
  `HH_DISK fsck_rc`, w8r (npm ls / cache verify / reinstall / pi runs), fsck-n.
- **W8c-img:** proxd SIGKILLed mid-install (proxd's own pid, matched on the state path); VMM
  survives; proxd restarted (reconcile); recovery launch as above. n = 1.
- **W8v-img:** the VMM itself SIGKILLed mid-install (the abrupt VM death), n = 1, recovery as above.
- **W9:** not run (no disposable host).
- **X1-img** (two daemons D1/D2, own short state dirs, own ctl files, ONE image path):
  1. D1 launch holds the VM (`sleep 60`); D2 launch → expect refused, typed `unavailable`,
     message "in use by another sandbox or another proxd". PASS iff refused.
  2. D1 SIGKILLed with its VMM alive → D2 launch → expect refused; D1 restarted (reconcile kills
     the VMM) → D2 launch → expect success. (Release on reconcile.)
  3. Lock-disabled sabotage (`lock=off` on both, a THROWAWAY image): D1 holds, D2 launches →
     record whether BOTH VMs start and mount rw (expected yes: FC takes no lock of its own).
  4. Release per exit path: after a normal destroy → next launch OK; after a create failure past
     the lock (`cache=Bogus` makes `PUT /drives/harness` fail → configure error → rollback kills
     the VMM) → next launch OK (and the failure was the drive PUT, from proxd.log).
  5. Destroy-Errs: no bench path makes FC `destroy()` return unconfirmed without a product change;
     recorded "not induced". What X1.2 shows instead: the lock follows the VMM, not the row.
  6. PATCH (M1): during a held launch, from a scratch process,
     `curl --unix-socket <state>/fc/<id>/api.sock -X PATCH /drives/harness` with another file's
     path → record HTTP status and whether the guest then sees the other file (`blockdev
     --getsize64`, a marker read); then unlink `api.sock` (my own scratch state) and repeat →
     record (expected: connect ENOENT).
  7. Swap (M2): (a) a symlink planted at the image name → launch refused (ELOOP), (b) a hard link
     → refused (nlink 2), (c) rename-between-lock-and-attach: ctl `pause_ms=8000` (a splice knob:
     sleep after the lock) while the runner renames the image away and plants a fresh sparse file
     at the name; with `attach=fd` the guest must see the ORIGINAL (a marker written beforehand);
     with `attach=path` record what it sees.
- **AVF X1:** 1 and 4 (normal destroy) as above with two scratch daemons; VZ's own lock: with
  `lock=off`, while a VM runs, a host `flock -n` on the image from another process (record);
  **N1 crash arm:** SIGKILL proxd mid-write (a guest loop appending + fsync), restart, relaunch
  at once: record whether the relaunch takes the lock, the time until VZ's XPC process for the
  dead VM exits, and fsck-n on the relaunch.
- **AVF format-sniff:** on a throwaway image, in-guest `dd` an ASIF header (bytes from an
  `hdiutil create -format ASIF` scratch image, first 4 KiB) at offset 0 and a UDIF `koly` trailer
  (last 512 bytes of an `hdiutil create -format UDRW` dmg) at the end of `/dev/vdb`; destroy;
  relaunch with `token=off` (so the guest does not mount it) and a step that reads
  `blockdev --getsize64 /dev/vdb` and the first/last 512 bytes' sha256: RAW = size 8 GiB and the
  planted bytes read back; anything else (refused attach, different size/bytes) = a finding that
  blocks AVF adoption until the attach names the format.

## 4. Host-state records (each tier's table names them)

FC: odin kernel, btrfs + `lsattr` of the image (`C`), `cache_type`, Firecracker v1.16.1, load
average per launch, other fleet-lock holders. AVF: macOS version, the live seat's proxd idle or
not (`ps` CPU of the dogfood proxd over the run; never stopped), APFS. HCS: Defender exclusion
state of the collection, NTFS attributes of the VHDX.

## 5. Analysis

`analyze.py` (ported): per workload × arm, median / min-max / IQR at n ≥ 8, ratios
IMG/comparator; the reference margin per tier: FC IMG ≤ max(1.5 × TMPFS, TMPFS + 1.0 s); AVF IMG
≤ max(1.1 × VFS, VFS + 0.3 s); primary W3s (incl. `setup_ms`) + W3, secondary W1/W2/W4 (flag at
> 2×). Never "adopt"/"reject". Gates: W5 all PASS; W6 5/5; X1.1 + X1.2 refused; W8 recovery
mountable + usable. Known differences from the product: the image path comes from the ctl file
(the runner writes the real `<collection>/<recipe id>/harness_image`), not derived by proxd; the
FC lock is held by the VMM only (proxd closes its copy); AVF releases only at destroy/exit.

## 6. HCS (only on the coordinator's go)

Staged scripts; every mjolnir write is an operator `!` line. Checks: `CreateVirtualDisk`
(VIRTUAL_STORAGE_TYPE_DEVICE_VHDX explicit) of an EXTENSIONLESS `harness_image`, dynamic, 8 GiB,
from the user's context (record privilege needed); NTFS attributes (no sparse/compressed/
encrypted); HCS attach accepted/refused (fallback `.vhdx` recorded); the per-VM ACE set by proxd
(not the helper); M5 SYSTEM-only file attached rw via the helper → expected access denied (a
success blocks HCS); X1-HCS vmwp exclusivity; arms IMG / NATIVE / NVM.

## 7. Safety

odin: every heavy step under `tools/fleet/fleet-lock.sh --name harness-image`; scratch
`~/fleet/harness-image/` only; state path < 32 chars (`~/hi/s1`, `~/hi/s2`); never the live
seat; no `rm` of others' scratch; the lock released at the end. mac-dev: scratch proxd with its
own state dir and socket under the scratchpad, ad-hoc signed; never `~/.proxenos`, never the
LaunchAgent. Throwaway images for every destructive arm (X1.3, format-sniff).

## 8. Round-1 adversarial read (fresh Opus 5.5, 2026-10-19) — 4 MAJOR, 7 MINOR, 4 NOTE; every MAJOR folded before any sample

Also the smoke's own finding (before the read landed): a file written in launch A was ABSENT in
launch B — FC destroy is `killpg(SIGKILL)` (`firecracker.rs` `killpg_sigkill`) and AVF's is
`vm.stop()` force-stop, so dirty guest page cache dies with the VM. This supersedes §2's
end-of-A fsck-n/`sync`.

MAJOR (folded):
1. Scratch daemons on the live collection (`$HOME/.proxenos/recipes`): every scratch proxd runs
   with `HOME=<scratch>/h` (odin `~/hi/h`; mac the scratchpad); the runner computes the image
   path under it only.
2. `sync`/fsck-n at the end of A made W6 vacuous: REMOVED. Launch A ends un-synced, as the
   product would. W6 reports the A↔B manifest diff as measured, plus a `W6-tail` marker written
   as A's very last command (survived / lost). A separate W6-sync variant (extras, n = 3: A's last
   step is `sync`) shows what a pre-destroy flush (a build requirement, posed) would give, and the
   `sync` cost.
3. `token=off` now keeps the harness role's original token (tmpfs/virtiofs) and only attaches the
   device unmounted (splice 3d557170). The sabotage then fails for the right reason
   (`HH_WRONG_FS`, the prelude now requires `-M` mountpoint + SOURCE `/dev/vdb` for ext4 —
   the rootfs is ext4 too). Format-sniff plant + readback both happen in `token=off` launches.
4. Per-boot e2fsck + mount cost: the relaunch metric is a dedicated launch C per arm per round
   (one step: W3s-skip), end-to-end `host_ms` (boot + fsck + mount + recipe setup + step +
   destroy), with `setup_ms`, `fsck_ms`, `mount_ms` reported beside it. W3s / `setup_ms` alone
   remain secondary views.

MINOR (folded): fsck-n only in an unmounted (`token=off`) launch, `e2fsck -fn /dev/vdb`
(landlock permitting — recorded); discard support from `/sys/block/vdb/queue/discard_max_bytes`
(no `fstrim`, exec lacks CAP_SYS_ADMIN); PATCH marker read with `dd iflag=direct` from a
different-size file, HTTP status primary; prelude prints `queue/write_cache` (Unsafe ⇒ write
through, Writeback ⇒ write back) per step; W3 primary = launch B `w3_first` (n = 5), repeats
apart, HH_DISK deduped per launch; host page cache of the image dropped (`POSIX_FADV_DONTNEED`
after sync) before B and C; X1.1 PASS needs the refusal message AND D2's `splice_image` WARN,
X1.3 records D2's failure reason if any; e2fsck killed by a signal now refuses (splice);
W3s-skip compares `claude --version`'s first field and `pi --version`; an IMG launch C that does
not skip is an instrument error.

NOTE (folded): W8 cannot separate Unsafe from Writeback (a VM kill leaves writes in the host
page cache) — host-crash durability stays `still assumed`; W8v dropped (same event as W8a);
after unlinking `api.sock`, exec and destroy are exercised too; AVF: the bench destroys every
sandbox before relaunching an image and restarts the daemon after any self-exited VM (stale
`HELD`); the VZ-lock probe uses `attach=path`; `pause_ms` blocks a tokio worker (stated);
TMPFS 1 GiB cap watched via `w=df`; archived images kept (~0.4–1 GB each, 383 GB free on odin).

Arbiter conditions (PROCEED, 2026-10-19) carried into the report: the deviation line names both
bypassed Q6 doors (path derivation in `recipe_launch`; the raw-door refusal) — nothing here is
evidence for R-12 or the raw-door refusal; the FC lock shape stated verbatim (proxd's copy dropped
after `spawn()`, the VMM's inherited descriptor the only holder, release = VMM exit) as differing
from Q3.4/M3; "destroy Errs" not induced and never reported as M3's rule; the dead-but-unobserved
hold and N4 stay `still assumed`; the shape question posed; both guest digests + the e2fsprogs
size delta recorded; the build's edit list gains `invariants.md:3550-3559`, both Containerfile
headers, and vm-backends.md's FC "no `unsafe`" headline.
