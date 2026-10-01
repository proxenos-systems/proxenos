# The `future/0069` restore drill (2026-09-30)

> **What ran:** the on-device restore drill of `docs/future/0069`, on a spare
> iPad holding a throwaway root. The root belongs to the iPad-rooted test mesh
> (`tools/fleet/test-mesh.md`), whose seats frigg, fulla and saga are real proxd
> seats. The production phone was not touched.
>
> **Transcripts:** `transcripts/restore-drill-*`. The screenshots are downscaled
> JPEGs of the iPad and Finder screens. The `*-notes.txt` and `*-timing.txt`
> files are the running logs, timestamped in UTC as each event was recorded. The
> table at the end maps each log reference to its committed file.
>
> **Short answer.**
> - **Witness death:** matched the documented expectation. After a same-device
>   restore, the records came back and the witness did not, and the
>   reconciliation banner appeared on import. This held for both an encrypted
>   and an unencrypted backup.
> - **SE-key survival without an erase:** could not be run. On this macOS and
>   iPadOS, Finder's **Restore Backup** erased the device before restoring (both
>   backup kinds). That did not match the documented premise that Finder's
>   restore does not factory-erase.
> - **After Finder's erase-then-restore**, the restored Secure Enclave root
>   failed at Sign every time. This is consistent with erase being the SE
>   anti-replay boundary.
>
> This record does not close `future/0069`.

## Setup

| Item | Value |
|---|---|
| iPad | iPad Air 11-inch (M2), iPadOS 27.0.1, Touch ID, passcode set, Find My off for the drill |
| Mac | macOS 27.0 (26A428), Finder 27.0, Xcode 27.0 (27A266a) |
| App | Proxenos Root built from `12e10882`, reinstalled from the same sha after every restore and erase |
| Root before the drill | root-1, fingerprint `1452 40df 682a 7602`; last signed epoch 2, grant seq 1 |
| Seats | frigg (Linux), fulla (macOS), saga (Windows); LAN-only, direct paths; installed epoch 2 and grant seq 1 on all three, read from each seat (`restore-drill-seats-before.txt`) |

## Leg A: an encrypted Finder backup, the phantom epoch, then Finder "Restore Backup"

| Time (UTC) | Step | Observed |
|---|---|---|
| 19:15 | Encrypted Finder backup at epoch 2, archived | Finder 27 archives by renaming the one backup in place (the date is appended), not by adding a second row |
| 19:23 | Signed epoch 3 from a certs-only request; never installed | "Signed epoch 3: 3 certs + the snapshot in 1.3 s"; verified offline against root-1 |
| 19:25 | Finder → **Restore Backup…** → the archived backup → password → Restore | Finder showed «Erasing "…iPad"…» first (A03). The operator confirmed that the backup picker and the password prompt had appeared, so the button was Restore Backup, not Restore iPad |
| ≤19:39 | Restore finished | Setup asked for Touch ID enrollment again, and Developer Mode was off. The Xcode-installed app was absent |
| 19:44 | App reinstalled, opened, nothing imported (A05) | "Secure Enclave root ready"; the pubkey line came back (UserDefaults restored); Signed artifacts listed epochs 2 and 1, not 3 (the app container rolled back to the backup) |
| 19:46 | Imported the same request that was signed at 19:23 (A06) | **The banner showed**: "This phone's ceremony records exist, but their restore witness is missing…". No replay refusal, so the replay ledger had rolled back with the baseline |
| 19:47 | Probe: typed epoch 3 and seq 1, then Sign (A07) | Refused with "…the fleet already runs installed epoch 3 — this phone's records are BEHIND the fleet…". **No Touch ID prompt**: the floors refuse before the SE is touched. Matched |
| 19:49 | Typed the true floors, epoch 2 and seq 1, then Sign (A08) | `Error Domain=CryptoTokenKit Code=-10 "<sepk:p256(d) kid=0e76214600d64ffe>: unable to sign digest" … AKSError=-536363001`. **No Touch ID prompt.** The error came at Sign, not at load, and "Secure Enclave root ready" was still shown |

- **Floor after reconciliation:** epoch 2 (the request said 2, and so did the operator); grant seq 1.
- **Witness re-armed after a completed ceremony:** not observable, because no ceremony could complete.
- **Leg B** (a Settings erase, then a restore of the same backup) was not run separately. Leg A's restore had already erased.

## Leg C: an unencrypted Finder backup

The iPad had been set up as new for root-2, which turned its backup encryption off.

| Time (UTC) | Step | Observed |
|---|---|---|
| 21:34 | Unencrypted Finder backup at root-2 epoch 1 | No lock in Manage Backups; the leg A archive was still listed |
| 21:36 | Imported a certs-only request before signing | **No banner**: root-2's genesis ceremony had left the witness in place |
| 21:37 | Signed epoch 2; never installed | Verified offline against root-2 |
| 21:40 | Finder → **Restore Backup…** → the unencrypted backup | «Erasing…» again |
| 21:51 | App reinstalled, opened, nothing imported (C04) | "Secure Enclave root ready"; the pubkey line came back; Signed artifacts listed epoch 1 only |
| 21:53 | Imported the request that was signed at 21:37 (C05) | **The banner showed.** The SE key blob and the baseline and anchor records came back from an **unencrypted** backup, and the witness did not. No replay refusal |
| 21:55 | Typed the true floors, epoch 1 and seq 0, then Sign (C06) | The same `CryptoTokenKit Code=-10 … unable to sign digest, AKSError=-536363001`, with root-2's key id. No Touch ID prompt |

## The re-pairs (ADR 0014), timed

Both re-pairs followed `tools/fleet/test-mesh.md` → "Re-pair after the iPad is lost or erased":
1. Erase, then set up as new.
2. Trust, then Developer Mode.
3. Reinstall the app and Create root.
4. Hand-build a genesis from the seats' existing public keys, sign it, and install the new root and snapshot on each seat.

The phone allocated new device uuids for the same seat keys (R2).

| Re-pair | Clock | Total | Erase through app install | Create root through verify | Seat installs |
|---|---|---|---|---|---|
| root-1 → root-2 | 19:49:21 → 20:12:57 | **23m36s** | 15m44s | ~4m | 36 s |
| root-2 → root-3 | 21:55:07 → 22:11:27 | **16m20s** | 8m39s | ~4m35s | 24 s |

- **Clock start:** the Sign failure. **Clock stop:** every seat at the new root's epoch 1 with every peer `direct` (`restore-drill-seats-root{2,3}-e1.txt`).
- The root-2 run includes a pause to rule on leg B. The root-3 run had its genesis request and seat scripts staged in advance, and includes one wrong import: a fresh root-3 refused a request composed against root-2's snapshot (C08), with "BEHIND the fleet" plus "Existing member … is not in this phone's baseline", before signing anything.

## Other observations

- **The app has no root reset.** A dead key reads "Secure Enclave root ready", because the label checks only that the key's keychain blob exists. The failure appears only at Sign, as raw CryptoTokenKit text.
- **The composer has no genesis path.** Every genesis request was a hand-built v5 JSON.
- **A restore does not bring back** the Touch ID enrollment, the Developer Mode setting or an Xcode-installed app.
- **The iPad UI's header reads** "This iPhone's Secure Enclave…".

## Transcript map

| Log reference | Committed file |
|---|---|
| `preconditions.txt` | `restore-drill-preconditions.txt` (the iPad's UDID removed) |
| `seats-t0-*.txt` | `restore-drill-seats-before.txt` |
| `legA/notes.txt` | `restore-drill-legA-notes.txt` |
| `legA/03-finder-restore-erasing.png` | `restore-drill-A03-finder-restore-erasing.jpg` |
| `legA/05-post-restore-first-launch.png` | `restore-drill-A05-first-launch-after-restore.jpg` |
| `legA/06-post-restore-import-banner.png` | `restore-drill-A06-restore-banner.jpg` |
| `legA/07-probe-refusal-epoch3.png` | `restore-drill-A07-probe-refused-before-se.jpg` |
| `legA/08-real-attempt-se-failure.png` | `restore-drill-A08-se-sign-failure.jpg` |
| `repair/timing.txt` | `restore-drill-repair-root2-timing.txt` |
| `repair/02-genesis-review.png` | `restore-drill-R2-genesis-review.jpg` |
| `repair/status-e1-root2.txt` | `restore-drill-seats-root2-e1.txt` |
| `legC/notes.txt` | `restore-drill-legC-notes.txt` |
| `legC/04-post-restore-first-open.png` | `restore-drill-C04-first-open-after-unencrypted-restore.jpg` |
| `legC/05-import-banner.png` | `restore-drill-C05-restore-banner.jpg` |
| `legC/06-sign-se-failure.png` | `restore-drill-C06-se-sign-failure.jpg` |
| `legC/08-wrong-request-refused.png` | `restore-drill-C08-fresh-root-refuses-foreign-request.jpg` |
| `legC/repair-timing.txt` | `restore-drill-repair-root3-timing.txt` |
| `legC/status-e1-root3.txt` | `restore-drill-seats-root3-e1.txt` |
| the compose and `verify_snapshot` outputs | `restore-drill-requests-and-verifies.txt` |

Not committed:
- screenshots of the home screen and of Finder's backup list, plus the other interim screens (their text is in the notes);
- build and install logs;
- the helper scripts.
