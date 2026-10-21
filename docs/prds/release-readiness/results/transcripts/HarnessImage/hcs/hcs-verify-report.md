# HCS harness-image instrument: verifier report (2026-10-20, ~02:40–02:50 PDT)

Fresh verifier, independent of the author. Binary `bin\9475f217\proxd.exe` (sha256 `7977069E…2731`, the same
bytes as the running copy `state\s1\proxd-hi1.exe`). Guest archive sha256 `463870d0…bd50` matches the handoff.
Run dir `runs\verify\`, daemon D=1 (pid 21232; stopped at the end). Raw output: `runs\verify\j\V1-img.json`,
`V3-tokoff.json`, `V4-nvm.json`, `V4-native.json`, plus `runs\verify\proxd.1.log`. The image smoke6 left was
retired by a MOVE to `img-archive\verify-1.vhdx`. Nothing was deleted, and the live seat, the helper service and
Defender were not touched.

| # | Check | Verdict |
|---|---|---|
| 1 | IMG launch mount / LUN / HH_DISK | PASS |
| 2 | Host file = the named VHDX | PASS (one naming note) |
| 3 | `token=off` → HH_WRONG_FS, exit 97 | PASS |
| 4 | `mode=off`: NVM tmpfs, NATIVE 9p | PASS |
| 5 | Per-VM ACE granted by proxd and revoked at destroy | PASS (minor leak paths, from reading the code) |
| 6 | Isolation from the live seat | PASS (one observation) |
| 7 | Scratch proxd unelevated | PARTIAL: Medium IL with Administrators deny-only, but TokenElevation = 1 |
| 8 | Runner/stage faults | FAIL: `nat_retire` is a silent no-op (wrong folder key), and `CC=unset` in feas/f7/smoke |

## 1. IMG launch: PASS
Launch `V1-img` (ctl `mode=on image=…\5049c0de-…\harness_image.vhdx dev=/dev/sdb lazy=1 lock=on lockopen=r ace=vm`, fresh image):
- `HH_FS arm=img rep=v1 /dev/sdb ext4 rw,nosuid,nodev,relatime,errors=remount-ro`; `findmnt -M /harness` = `/dev/sdb ext4`
- `V blk sdb ro=0 size_sectors=16777216 dev=…/host0/target0:0:0/0:0:0:1`; `V blk sda ro=1 … /0:0:0:0`; rootfs `/dev/sda ext4 ro`
- `V scsi 0:0:0:0 block=sda`, `V scsi 0:0:0:1 block=sdb`
- `HH_DISK arm=img rep=v1 dev=/dev/sdb guest=/harness mode=new mkfs_rc=0 mkfs_ms=127 fsck_rc=0 fsck_ms=6 mount_ms=70` (from `/dev/.proxenos-disk.txt`)
- cmdline tokens: `proxenos.disk.0=/dev/sdb:/harness:new` and `proxenos.tmpfs.0=/workspace:…`. The harness tmpfs token was removed.

## 2. Host file: PASS
Read while the VM was running (02:45:13):
- `SIG vhdxfile` (bytes 0–7); `name=harness_image.vhdx len=675282944 attrs=Archive`; `fsutil: NOT set as sparse`
- `OWNER MJOLNIR\Dustin`. Path: `state\h\AppData\Local\proxenos-recipes\5049c0de-0000-4000-8000-000000000001\`
- proxd log: `CreateVirtualDisk … win32=0 ms=11`; `attrs="0x20" sparse=false compressed=false encrypted=false nlink=1`; `created=true mode="new"`
- Naming note: proxd's own collection keys folders by recipe NAME (`proxenos-recipes\pi-native\harness`;
  `harness_folder.rs` uses `…\proxenos-recipes\pi\harness`). The image dir is keyed by the recipe UUID and is
  made by the runner (`img_dir`), not by proxd. The ctl names the file explicitly, so the measurement holds. The
  image just doesn't sit where the product would put a per-recipe artifact (`…\pi\`).

## 3. token=off: PASS
Launch `V3-tokoff` (the same ctl plus `token=off`, image present): diag step, then the substituted prelude
(ARM=img, ROOT=/harness, FS=ext4).
- Step 0: `findmnt_T tmpfs tmpfs rw,…,size=1048576k`; tokens `proxenos.tmpfs.1=/harness:1073741824` (no disk token); `lsblk sdb … 0 8G` with no mountpoint (attached, unmounted, rw)
- Step 1: `HH_WRONG_FS arm=img fs=tmpfs src=tmpfs want=ext4`, exit 97.

## 4. mode=off: PASS
- `V4-nvm`: `HH_FS arm=nvm rep=v4 tmpfs tmpfs rw,nosuid,nodev,relatime,size=1048576k`; no sdb, only `0:0:0:0`; token `proxenos.tmpfs.1=/harness:1073741824`
- `V4-native` (pi-native 9dcc4cf7, workspace `runs\verify\ws\V4-native`): `HH_FS arm=native rep=v4 9p 9p rw,relatime,aname=proxenos_mount_1,…,trans=fd`; token `proxenos.mount9p.1=564:proxenos_mount_1:/harness:rw`; no sdb.

## 5. ACE: PASS
- While running: one VM ACE, `NT VIRTUAL MACHINE\B5BFB759-1348-4359-A146-B0CB3B0A780A:(R,W)`, non-inherited.
  All other entries are inherited (Dustin, Administrators, SYSTEM, INTERACTIVE, SERVICE, BATCH).
- That GUID is the only VM running: `vmwp.exe B5BFB759-…` and `hcsdiag list` → `VM, Running, B5BFB759-…, proxenos`.
  The SID translates to `S-1-5-83-1-3049240409-1129911112-3417327265-175639099`, which I checked by hand against
  the GUID's DWORDs.
- proxd log: `harness image ACE granted sid="S-1-5-83-1-3049240409-1129911112-3417327265-175639099"` at 09:44:47Z,
  and `ACE revoked … r=Ok(())` plus `released` at 09:46:19Z.
- After destroy, `icacls` shows only the inherited entries, with no NT VIRTUAL MACHINE entry and `vmwp=0`.
- Helper: the service runs `svc\proxenos-hcs-helper.exe` (LocalSystem, `--pipe \\.\pipe\proxenos-hi-helper`).
  `git diff 3d557170 9475f217 -- crates/proxenos-hcs-helper crates/proxenos-hcs` is empty, and
  `git grep SetNamedSecurityInfo|SetEntriesInAcl|SetSecurityInfo|SetFileSecurity|HcsGrantVmAccess` at 3d557170 in
  both crates finds nothing. So the helper has no ACL code, and the grant is proxd's (log line above).
  - I could not tie the svc binary to a specific build artifact: there is no hash-pinned copy, and builds share
    one `CARGO_TARGET_DIR`. Its mtime is 02:16:21, inside the 9475f217 build window, not the 3d557170 one. The
    helper crates are byte-identical between those commits, so that doesn't matter for this check.
- Minor, from reading the code (not observed):
  - `plan()` grants the ACE before helper create/bind/start. On any failure between `plan()` and `hold()`, the
    `ImagePlan` is dropped without a revoke, so a stale VM ACE stays on the image.
  - The same happens if proxd is killed with the VM up (`HELD` is in memory; feas X1.3).
  - Revoke happens only in `destroy()`.
  - Feas's `aclvm` counts would show this; it doesn't affect timing samples.

## 6. Isolation: PASS
- Pipes on the box: `\\.\pipe\proxenos` (live seat), `\\.\pipe\proxenos-hi-1`, `\\.\pipe\proxenos-hi-helper`.
  No other helper pipe exists, so the scratch daemon's VMs could only have come through `proxenos-hi-helper`.
- proxd log: `ready state_dir=C:\Users\Public\proxenos-hi\state\s1 socket=\\.\pipe\proxenos-hi-1`.
- `d1.cmd` sets HOME/USERPROFILE/LOCALAPPDATA/APPDATA to `state\h`, TEMP to `state\s1\tmp`,
  `PROXENOS_SPLICE_PIPE=\\.\pipe\proxenos-hi-1` and `PROXENOS_SPLICE_HELPER_PIPE=\\.\pipe\proxenos-hi-helper`.
- Live seat before and after: pid 21864, `C:\Users\dustin\proxenos-seat\bin\proxd.exe --state-dir …\proxenos-seat\state`,
  start 10/15/2026 13:18:45, unchanged.
- Observation: the scratch helper is installed under the production service NAME `proxenos-hcs-helper`. The
  live seat currently has no helper pipe, so nothing conflicts today. But a live-seat helper install or update
  would collide with that name.

## 7. Unelevated: PARTIAL
P/Invoke from the elevated ssh session (OpenProcess(QUERY_LIMITED) → OpenProcessToken(QUERY) → GetTokenInformation):
- `proxd-hi1 pid=21232 :: TokenElevation=1 ElevationType=1 IntegrityRID=0x2000 user=MJOLNIR\Dustin BUILTIN\Administrators attrs=0x10 privileges=1`
- Control, the ssh session: `TokenElevation=1 ElevationType=1 IntegrityRID=0x3000 … Administrators attrs=0xf privileges=24`

So the token is Medium integrity, with Administrators **deny-only** (0x10) and one privilege. Access checks
behave like a standard user. **But TokenIsElevated = 1**: the Safer NORMALUSER token derived from the elevated
ssh token keeps the elevation flag, with type Default. A real interactive standard session would show
TokenElevation=0 / type Limited. As written, the handoff's "not elevated" criterion fails on that flag.
- Nothing in the splice or daemon branches on elevation: `git grep` finds no TokenElevation, IsUserAnAdmin or
  CheckTokenMembership.
- An OS component that reads TokenIsElevated could still treat this proxd differently from a real user's
  (virtdisk, vmcompute-side checks). I did not test that.
- The token also derives from a NETWORK (ssh) logon, not INTERACTIVE. limited.ps1 / runner-hcs.sh already
  record that consequence for the folder ACL.

## 8. Runner / stages: FAIL (two defects, plus risks)
**D1 (major): `nat_retire` is a silent no-op, so the NATIVE arm never gets a fresh folder.**
- `nat_dir()` = `$COLL/$(nat_id)/harness` = `…\proxenos-recipes\9dcc4cf7-…\harness`, which does not exist.
  proxd keys the managed folder by recipe NAME. The V4-native marker landed at
  `C:\Users\Public\proxenos-hi\state\h\AppData\Local\proxenos-recipes\pi-native\harness\v4natmarker`.
- `nat_retire` returns 0 and prints nothing when the dir is absent.
- The folder already persists earlier runs' state: `V natls` showed `.npm .npm-global .pi home node-compile-cache`
  before my marker, including smoke6's `home`.
- Effect in phase-rounds: from round 2 on, the A-native launch starts on a warm folder. W1's `HH_NOT_COLD` exits
  96, which is detectable. I did not establish whether that launch's later steps still run on the warm folder.
- Round 1 also starts on smoke residue (w5 scratch files, the recipe setup's `.npm`/`.npm-global`).
- Feas's `loss-native-1` retire is affected the same way.
- Fix direction (not applied): key it `$COLL/pi-native/harness`, and make the retire loud when the dir is absent.

**D2: `CC=unset` in phase-feas, phase-f7 and phase-smoke.**
- runner-hcs.sh evaluates `CC=$(cat "$RUN/cc.pin" … || echo unset)` when it is sourced. Those three scripts write
  `cc.pin` only after sourcing, and unlike phase-rounds they never reassign `CC`.
- `runs\feas` doesn't exist yet, so feas would run with `CC=unset`.
- Its `w1.sh` (A-w6sync-*, W8a-*) would then install `@anthropic-ai/claude-code@unset` and fail. smoke and f7 run
  only w5, so they are unaffected.

**Risks (not defects):**
- **Binary change for the samples.** The local runner copy (`.claude/hcs/m/runner-hcs.sh`, edited 02:41) now
  defaults `BIN=$HI/bin/018566fa`, and the branch head is 018566fa. Its only change over 9475f217 is
  `image.exists()` → `try_exists().unwrap_or(true)`. That doesn't affect the IMG arm on a normal file. But any
  access error now means "exists" → no create → format `old`, and the guest e2fsck then refuses. That fails
  loudly, not silently.
  - This verification is of 9475f217; the mjolnir copy still says 9475f217.
- **NVM tmpfs capacity.** NVM `/harness` is a 1 GiB tmpfs and the recipe setup already uses 213 MB (`df avail=834852 KiB`).
  W1 + W2 with claude-code 2.1.303, pi and the npm cache may come close to ENOSPC. The IMG arm has about 7.5 GB.
  Watch the rc in samples.
- **Recipe setup lands on the image.** It runs before every launch with HOME=/harness, so it writes to the image
  or folder (about 220 MB at A). IMGSZ includes it. Bench HOME is `/harness/home`, so W1 is still cold.
- **Deadline guard.** `[ "$(date +%H%M)" -ge 1100 ]` uses `[`, so `0930` / `0859` compare as decimals. Checked:
  both are `lt`, with no octal error.
