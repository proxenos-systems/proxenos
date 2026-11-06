# s3-commit5 sweep, classified

Tree: `3679b6bb` (HEAD moved from `f082987d` during this pass; every input hit's line text was re-compared to the tree at `3679b6bb` and none is stale).

## Counts

| Class | Distinct path:line hits |
|---|---|
| KEEP-HISTORICAL | 125 (76 of them under `results/transcripts/`) |
| KEEP-ACCURATE | 20 |
| WORDING | 54 |
| FIX-LIVE | 36 |
| NOTE-CLOSED | 1 |
| NEEDS-RULING | 1 |
| Total | 237 |

Check: distinct path:line hits classified = 237; distinct path:line hits in `.claude/logs/s3-commit5-sweep.txt` = 237; missing 0, extra 0, classified twice 0 (a script compared the `**Hits:**` lines of this file with the input; `avf_start_lock` has no hits).

Separately, section "Outside the input" lists one normative conflict and several false claims that no sweep term catches. They are not counted above.

---

## NEEDS-RULING

### R1. The iroh bullet's blind-spot clause

**Hits:** `docs/architecture/invariants.md`: 4551

- **Claim:** "`cargo deny check advisories` does NOT see a path-patched crate (measured 2026-09-28 … — `arcbox-vz` and `p9` share the blind spot)".
- **Now:** `arcbox-vz` is not in the tree or the lock: `third_party/` holds only `iroh` and `p9`, and `Cargo.lock` has 0 `arcbox` lines. `p9` still shares the blind spot.
- **Why a ruling:** this is normative text in the mesh section, outside wordings (a)-(i) and outside the brief's list. No words are proposed as settled. The mechanical candidate, for the operator to accept or reject, is "— `p9` shares the blind spot".
- **Related:** `docs/future/0121:244` states the same fact and is FIX-LIVE below.

---

## NOTE-CLOSED

### N1. gortyn/phase-3's close paragraph

**Hits:** `docs/prds/gortyn/phase-3-ssh-agent-brokering.md`: 58

- **Claim (lines 58-59, the CLOSED status block, "Process and infrastructure"):** "the **`arcbox-vz` backlog fix lives in our vendored patch** and has not been offered upstream".
- **True now:** the patch is gone (`aa0c82f7`); `proxenos-avf` bounds the backlog (`crates/proxenos-avf/src/listener.rs:135`, `admit`). Upstream dropped the host-side listener (`future/0324`), so there is nothing to offer.
- **Why misleading:** it reads as an open follow-up. A reader acting on it looks for a patch that does not exist and could try to upstream it.
- **Note (a new line at the end of that status block, line ~65, in commit 3's form; removes nothing):**
  `> **Note (2026-11-01):** the vendored patch left with #796; `proxenos-avf` bounds the backlog, and upstream dropped the listener, so there is nothing to offer.`

---

## FIX-LIVE

Comment fixes below change no code. Cargo.toml edits are comment-only and leave the dependency graph unchanged.

### F1. NOTICE's arcbox-vz entry

**Hits:** `NOTICE`: 15, 17, 18, 19, 22, 23

- **False:** "This repository vendors …: arcbox-vz (third_party/arcbox-vz) … version 0.1.6"; the patch path and both license-text paths no longer exist.
- **Tree:** `third_party/` = `iroh`, `iroh-pending-open-paths-dedup.patch`, `p9`, `p9-server-hardening.patch`.
- **Fix:** delete the entry, lines 15-24 (the entry plus its trailing blank line). The section intro stays true for iroh and p9. No replacement entry: NOTICE lists vendored code, redistributed binaries and third-party data, not registry crates. `objc2-virtualization`'s license family (Zlib) is on `deny.toml`'s allow list (`deny.toml:52`). No `scripts/` or `.github/` check reads this entry (the NOTICE hits there are all firecracker's).

### F2. README, the tree comment

**Hits:** `README.md`: 646

- **False:** "vendored arcbox-vz (macOS AVF), patched".
- **Tree:** as in F1.
- **Replacement:** `├── third_party/                    # vendored iroh and p9, patched`

### F3. README, "How it's built"

**Hits:** `README.md`: 665

- **False:** "Virtualization Framework via the vendored `arcbox-vz` crate on macOS".
- **Tree:** `crates/proxenos-sandbox/Cargo.toml:100`; `Cargo.toml:320`.
- **Replacement:** "Virtualization Framework via `proxenos-avf` (over the registry crate `objc2-virtualization`, pinned `=0.3.2`) on macOS; the Host"

### F4. The "arcbox-vz analog" manifest comments

**Hits:** `Cargo.toml`: 471
**Hits:** `crates/proxenos-sandbox/Cargo.toml`: 105

- **False:** the HCS crate is "the arcbox-vz analog"; that crate no longer exists. `Cargo.toml:476` already calls `proxenos-avf` "the macOS twin of the entry above".
- **Replacement, both:** "(the `proxenos-avf` analog"; the rest of each line is unchanged.

### F5. proxenos-hcs names the removed binding

**Hits:** `crates/proxenos-hcs/README.md`: 4
**Hits:** `crates/proxenos-hcs/src/lib.rs`: 5, 11

- **False:** "the Windows twin of the vendored macOS `arcbox-vz` AVF binding"; "the `arcbox-vz` analog"; "exactly as the macOS AVF backend wraps `arcbox-vz`".
- **Tree:** `crates/proxenos-avf/`; `crates/proxenos-sandbox/Cargo.toml:100`.
- **Replacements:**
  - README:4: "sandbox backend — the Windows twin of `proxenos-avf`, the macOS AVF binding"
  - lib.rs:5: "//! sandbox backend — the `proxenos-avf` analog (v1.0/phase-12 M12.2)."
  - lib.rs:11: "//! AVF backend wraps `proxenos-avf`, with HvSocket replacing vsock."

### F6. proxenos-hcs's SAFETY comment

**Hits:** `crates/proxenos-hcs/src/compute_system.rs`: 134

- **False:** "This mirrors the arcbox-vz `VirtualMachine` Send/Sync treatment on macOS."
- **Tree:** the macOS `unsafe impl Send`/`Sync` is now on `OnQueue<T>` (`crates/proxenos-avf/src/vm.rs:37,39`), and its ground differs from this comment's: every access is on the VM's serial queue, where HCS calls are valid from any thread.
- **Replacement:** "sound. The macOS counterpart is `proxenos-avf`'s `OnQueue`, on a different ground: every access is on the VM's serial queue."

### F7. proxenos-ipc's adoption docs

**Hits:** `crates/proxenos-ipc/src/connection.rs`: 107
**Hits:** `crates/proxenos-ipc/src/vsock.rs`: 110

- **False:** the descriptor comes from "`arcbox-vz`'s `VirtioSocketConnection`".
- **Tree:** `Listener::accept` returns `OwnedFd` (`crates/proxenos-avf/src/listener.rs:301`); the backend calls `into_raw_fd` and adopts it (`crates/proxenos-sandbox/src/backend/native_macos_vm.rs:1957-1963, 2141-2146`).
- **Replacements:**
  - connection.rs:107: "/// per-VM listener (e.g., the `OwnedFd` from `proxenos_avf`'s `Listener::accept`)"
  - vsock.rs:110-111: "/// produced by `proxenos_avf`'s `Listener::accept`, via `OwnedFd`'s `into_raw_fd`). Takes ownership: the underlying socket is" (re-wrap)

### F8. The daemon's backpressure doc

**Hits:** `crates/proxenos-daemon/src/agent.rs`: 49

- **False:** "the vendored `arcbox-vz` backlog on the AVF port".
- **Tree:** `crates/proxenos-avf/src/listener.rs:27,135`.
- **Replacement:** "//! IPC descriptor reserve on the Unix listeners, the `proxenos-avf`" (line 50 is unchanged).

### F9. The integration binary's link list

**Hits:** `crates/proxenos-daemon/tests/integration/main.rs`: 10

- **False:** present-tense "statically links … arcbox-vz".
- **Tree:** `Cargo.lock` has no `arcbox`; `crates/proxenos-sandbox/Cargo.toml:100`.
- **Replacement:** "//! proxenos-avf, …), so collapsing them is a three-way win: ~15× less e2e link"

### F10. The Windows backend's comparisons

**Hits:** `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`: 10, 151

- **False:** "Where AVF wraps `arcbox-vz` over vsock"; "the AVF twin's `abort_accept_tasks`". Line 151 was not on the left-on-purpose list.
- **Tree:** `ActiveVm` owns `AcceptTasks` and dropping it aborts the loops (`native_macos_vm.rs:159,175`; test at `:2474`); no `abort_accept_tasks` remains in that file.
- **Replacements:**
  - :10: "//! Where AVF wraps `proxenos_avf` over vsock, this wraps [`proxenos_hcs`] over"
  - :150-151: "`accept`; both cleanup owners (`close_uvm` and the wall-clock arm) call this; the AVF twin's `AcceptTasks` aborts its loops on drop."

### F11. sandboxing.md

**Hits:** `docs/architecture/sandboxing.md`: 21, 45, 317, 323

- **False:** present-tense naming of the crate and the vendored patch, in a live architecture doc.
- **Tree:** `crates/proxenos-avf/src/config.rs:237` (the virtio-fs device); `listener.rs:135`.
- **Replacements:**
  - :21: "- **macOS** — an Apple Virtualization Framework VM (`proxenos-avf`), reached over"
  - :45-46: "each `Bind` becomes a virtio-fs share (`VZVirtioFileSystemDeviceConfiguration` through `proxenos-avf`, tag `proxenos_mount_<i>`; …" (re-wrap)
  - :317: "(`proxenos-avf` holds at most the depth its consumer passes per"
  - :322-323: "integers, leaked at teardown; fixed then in the vendored patch and by construction in `proxenos-avf` since #796 (invariants.md, the `objc2-virtualization` bullet)." This depends on wording (a) landing in the same commit.

### F12. future/0012 (Open)

**Hits:** `docs/future/0012-youki-loopback-bring-up.md`: 37, 54, 55

- **False:** "à la the `arcbox-vz` vendor under `third_party/`"; the comparison to "the small `arcbox-vz` queue-affinity patch" as a standing thing.
- **Tree:** `ls third_party`.
- **Replacements:**
  - :37: "patch `libcontainer`** (à la the `p9` vendor under `third_party/`"
  - :54-55: "materially bigger maintenance + audit burden than the small queue-affinity patch the `arcbox-vz` vendor carried until #796, and each vendor is \"a security review\" per" (re-wrap)

### F13. future/0053 (Open; a live trigger)

**Hits:** `docs/future/0053-vmm-convergence.md`: 94, 95

- **False:** "if the `arcbox-vz` vendoring pain recurs (the pinned `=0.1.6` queue-affinity patch is the standing AVF-side irritation)".
- **Tree:** as in F1.
- **Replacement:** "macOS is the natural first leg if the AVF binding's upkeep becomes a pain (the vendored `arcbox-vz` and its queue-affinity patch, the irritation when this was written, left with #796)."

### F14. future/0054 (Open)

**Hits:** `docs/future/0054-macos-native-bonjour-lan-discovery.md`: 76

- **False:** "(as we do for `p9`/`arcbox-vz`)".
- **Tree:** `ls third_party`; the root `[patch.crates-io]` serves `p9` and `iroh` (`future/0172`).
- **Replacement:** "`p9`/`iroh`) — and it *still* would not fix the Darwin reuse-port unicast"

### F15. future/0121 (Open)

**Hits:** `docs/future/0121-iroh-upstream-path-open-spin-and-relay-token-refresh.md`: 244

- **False:** "`arcbox-vz` and `p9` share the blind spot."
- **Tree:** `arcbox-vz` is gone; `objc2-virtualization` is a registry dependency the lane sees.
- **Replacement:** "stay visible to the lane). `p9` shares the blind spot." Keep it consistent with whatever R1 rules.

### F16. future/0177 (Open)

**Hits:** `docs/future/0177-running-sandboxes-memory-is-never-checked-against-the-host.md`: 37, 39, 89

- **False:** the vendored crate and its path; line 35-36 (not a hit) is also stale, since `config.set_memory_size` is no longer in `native_macos_vm.rs`.
- **Tree:** `crates/proxenos-avf/src/config.rs:183` (`setMemorySize`); the balloon class is generated (`objc2-virtualization-0.3.2/Cargo.toml:251`) and `proxenos-avf` neither enables nor calls it (no `Balloon` in its manifest or source).
- **Replacements:**
  - :35-40: "- **AVF (macOS).** `config.setMemorySize(spec.memory_bytes)` (`crates/proxenos-avf/src/config.rs`), with no balloon device. `objc2-virtualization` generates `VZVirtioTraditionalMemoryBalloonDeviceConfiguration`, but `proxenos-avf` neither enables nor calls it." (re-wrap)
  - :89: "AVF's traditional balloon through `proxenos-avf` (a new call), or Firecracker's `/balloon`."

### F17. owed t4/09 (Owed, gate RELEASE)

**Hits:** `docs/prds/release-readiness/owed/t4/09-a-host-crash-durability-test-of-the-avf-image-sync-mode.md`: 14

- **False:** "so a re-vendor can change the mode silently": there is no vendor left to re-vendor.
- **Tree:** `crates/proxenos-avf/src/config.rs:191` names no mode (`initWithURL:readOnly:error:`), the same initializer the vendor used (`third_party/arcbox-vz/src/device/storage.rs:92` at `aa0c82f7~1`).
- **Replacement (lines 14-15):** "Note: the vendor left with #796, so no re-vendor can change the mode; `proxenos-avf` names none (`initWithURL:readOnly:error:`, `crates/proxenos-avf/src/config.rs`), so a change to that call can."
- **Not verified (line 10, not a hit):** see X5 below.

### F18. This PR's own note on the refusal pin

**Hits:** `docs/prds/gortyn/phase-3-code-security-review.md`: 860

- **False:** "its wording is before the operator with the S3 kickoff." Wording (g) is already ruled (`rr-avf-port-s2-5`), and commit 5 lands it. Every other claim in the note is accurate.
- **Tree:** the line was added by this PR (`de760bb5`), so it is not yet a closed record's line and can be edited before merge.
- **Replacement of that last clause:** "its wording is invariants.md's listener-backlog text, as the operator ruled it."

---

## WORDING

**Hits:** `CLAUDE.md`: 301
- The §Sandboxing pin line, wording (c).

**Hits:** `docs/architecture/invariants.md`: 2164, 2784, 2790, 2793, 2795, 2798, 2804, 2805, 2832, 2838
- 2164 and 2784 are wording (b). 2164 is the brief's "near line 2159": it is literally "the vendored `arcbox-vz`\n  bullet below", so it is NOT a separate decision.
- 2790-2805 are wording (a). 2832 and 2838 are wording (g). See X1: (a) and (g) target one bullet at this tree.

**Hits:** `docs/future/0172-advisories-cannot-see-a-vendored-crate.md`: 10, 13, 34, 46, 56
- A note, per the brief. Lines 10 and 13 are in the `Blocking` header; see X2.

**Hits:** `docs/future/0244-pre-release-dependency-refresh.md`: 16, 38
- 38 is the row. 16 is the `Related` header ("the libcontainer and arcbox-vz pin reviews"), which a row edit does not reach; see X2.

**Hits:** `docs/future/0323-proxd-leaks-three-descriptors-and-a-thread-per-avf-sandbox.md`: 1, 16, 18, 19, 37, 50, 53, 66, 81, 99
- Being closed; keeps its history.

**Hits:** `docs/future/0324-avf-binding-after-arcbox-vz-0-1-6-option-d.md`: 1, 5, 8, 14, 19, 21, 40, 49, 56, 63, 126, 128, 131, 138, 145, 155
- Being closed; keeps its history.

**Hits:** `docs/future/README.md`: 378, 680, 682
- Inside the generated index (`tracker:index`), derived from the 0172, 0323 and 0324 headers. Regenerate with `tracker.mjs index`; no hand edit. See X2 for 378.

**Hits:** `docs/prds/repo-correctness-hardening.md`: 97, 393, 409, 410, 675, 702, 809
- All are the R23 item (M6's `arcbox-vz` item): the dated annotation covers them. The PRD is closed at `0.24.1` and these lines stay.

---

## KEEP-ACCURATE

**Hits:** `Cargo.toml`: 305, 306
- "upstream dropped …; the vendored `arcbox-vz` 0.1.6 left with #796" is true.

**Hits:** `crates/proxenos-avf/src/pins.rs`: 350
**Hits:** `crates/proxenos-avf/src/vm.rs`: 16, 82, 192, 299, 347
- Apple's `VZVirtualMachineState`, matched by substring; not the retired type.

**Hits:** `crates/proxenos-sandbox/src/backend/fc_supervisor_task.rs`: 333
**Hits:** `crates/proxenos-sandbox/src/backend/firecracker.rs`: 453, 1783
**Hits:** `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`: 152, 1349
**Hits:** `crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs`: 236
- The Firecracker and HCS backends' own live `abort_accept_tasks`. Only AVF's retired.

**Hits:** `docs/prds/gortyn/phase-3-code-security-review.md`: 698, 714, 749, 908
**Hits:** `docs/prds/gortyn/phase-3-ssh-agent-brokering.md`: 963, 1285
- Commit 3's dated notes. Each new name was checked: `AcceptTasks`, `dropping_the_accept_tasks_aborts_every_loop`, `admit_table`, `admit_matches_a_bounded_queue`, `console_ends_close_with_the_configuration`, `a_failed_build_leaves_no_console_descriptor`, `avf_listener_backlog_per_port_is_the_consumers_admission_depth` all exist. (The fifth code-security-review note, 860, is F18.)

---

## KEEP-HISTORICAL

### Code and manifests

**Hits:** `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`: 28
- Confirmed: "until the port of `future/0324`, `proxenos-avf` … since".

**Hits:** `crates/proxenos-sandbox/Cargo.toml`: 91
- "4.5c wired the vendored `arcbox-vz`", followed by "`proxenos-avf` … is the binding since #796".

### Superseded or design-artifact architecture docs

**Hits:** `docs/architecture/strong-isolation-linux-microvm.md`: 90, 211
**Hits:** `docs/architecture/strong-isolation-windows.md`: 78
- Status: pre-ADR proposals dated 2026-06-03, not normative, superseded by ADRs 0023 and 0013.

**Hits:** `docs/architecture/strong-isolation-windows-milestone-scaffold.md`: 36, 110, 177, 179, 226
- A design artifact for the closed v1.0/phase-12; the PRD is the authority.

### ADRs and foundation

**Hits:** `docs/decisions/0001-language-rust.md`: 64
- Accepted 2026-05-21. Outdated example only: the rule (pin security-sensitive deps, review bumps) stands, with `objc2-virtualization` as the pin now. Nothing can be done wrongly by following it. Closest to the NOTE-CLOSED bar in the ADRs; kept.

**Hits:** `docs/decisions/0006-platform-with-sandboxed-harnesses.md`: 16
- Dated code-review context.

**Hits:** `docs/decisions/0009-agpl-open-core-and-cla.md`: 37
- "closes the prior arcbox attribution gap": true at the decision. `third_party/` still keeps upstream licenses.

**Hits:** `docs/decisions/0023-linux-microvm-firecracker-backend.md`: 39, 82, 190
- Comparison and precedent at ratification (2026-07-16). The posture argument (AVF carries FFI, Firecracker does not) still holds.

**Hits:** `docs/decisions/0027-9p-symlink-creation-containment.md`: 60, 180
- Precedent.

**Hits:** `docs/foundation/phase-4-summary.md`: 28, 56
- A shipped summary. 56 sits under "Normative invariants that landed", so it is dated by its heading; there is nothing left to bump and `invariants.md` is the authority. Closest to the NOTE-CLOSED bar overall; kept as outdated, not misleading. Overrule if the arbiter reads it otherwise.

### Open docs/future items, dated or past-tense lines

**Hits:** `docs/future/0011-macos-security-probe-parity.md`: 91, 92
- The done option C's reason ("was needed").

**Hits:** `docs/future/0024-macos-nextest-syspolicyd-thrash.md`: 48
- A dated measurement ("measured, before Option B").

**Hits:** `docs/future/0049-firecracker-host-shares.md`: 58
- Precedent.

**Hits:** `docs/future/0240-the-advisories-lane-scans-two-of-nine-lockfiles.md`: 28, 58
- 28 is in the "At filing" list; 58 is in the "One-off check (2026-10-12)" table. Both hits stay, but the current count elsewhere in this file is now wrong; see X3.

### Closed PRDs

**Hits:** `docs/prds/byzantion/phase-7-windows-seat.md`: 299
**Hits:** `docs/prds/byzantion/phase-8-firecracker-microvm.md`: 279
- Plan-time design and precedent.

**Hits:** `docs/prds/gortyn/phase-3-code-security-review.md`: 639, 679, 702, 717, 719, 726, 827, 828, 871, 873
- A dated review record. The retired-pin lines already carry commit 3's notes; 828's `listener_registry_is_locked` is covered by the note at 860.

**Hits:** `docs/prds/gortyn/phase-3-ssh-agent-brokering.md`: 890, 903, 955, 1275, 1281, 1845
- As-built, past tense. 903 and 1281 carry commit 3's notes.

**Hits:** `docs/prds/v1.0/phase-3-design-notes.md`: 99
**Hits:** `docs/prds/v1.0/phase-3-network-policy.md`: 733
- Closed phase design.

### Release readiness

**Hits:** `docs/prds/release-readiness/README.md`: 2469
- A dated operator ruling (2026-10-20, D3).

**Hits:** `docs/prds/release-readiness/owed/t13/41-a-panic-on-the-delegates-path-unwinds-through-apples-frames.md`: 21
- Past tense, written by this PR: "The vendored `arcbox-vz` logged on the same path".

**Hits:** `docs/prds/release-readiness/results/T7i.jsonl`: 1
- An evidence record; never edited.

### Captured records under results/transcripts/ (never edited): 76 hits

**Hits:** `docs/prds/byzantion/results/transcripts/M10.6-ee-absent-check.log`: 272
**Hits:** `docs/prds/gortyn/results/transcripts/M3.3-pins.txt`: 397
**Hits:** `docs/prds/gortyn/results/transcripts/M3.3-thor-nextest.txt`: 1
**Hits:** `docs/prds/gortyn/results/transcripts/M5.4-remote-linux-manifest-7d72e465.sha256`: 2786-2821
**Hits:** `docs/prds/gortyn/results/transcripts/M6.1-driver-dryrun-lid-closed.txt`: 284
**Hits:** `docs/prds/release-readiness/results/transcripts/EmudhraGuest/avf/r1-avf-nextest.log`: 376, 380, 394, 398, 439, 443, 520, 580, 656, 657, 717
**Hits:** `docs/prds/release-readiness/results/transcripts/EmudhraGuest/avf/r1-gate-avf.log`: 387
**Hits:** `docs/prds/release-readiness/results/transcripts/EmudhraGuest/avf/r2-avf-nextest.log`: 376, 380, 394, 398, 439, 443, 520, 580, 656, 657, 717
**Hits:** `docs/prds/release-readiness/results/transcripts/HarnessImage/RULINGS.md`: 21
**Hits:** `docs/prds/release-readiness/results/transcripts/T13c/avf-live-50387a18.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T13c/avf-live-b9ab223e-code.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T13c/r1-S1-avf-run.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T13c/r1b-S1-avf.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run0-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run0p-cad77539-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run1-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run1p-cad77539-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run2-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run2p-cad77539-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run3-test.log`: 3
**Hits:** `docs/prds/release-readiness/results/transcripts/T7g/avf-run4-postrestore-test.log`: 3

---

## Outside the input (not counted)

### X1. NEEDS-RULING: wordings (a) and (g) target ONE bullet, and (g)'s anchor text does not exist

- At this tree, the pin bullet and the backlog text are a single bullet: `invariants.md:2790` is the only `- ` line between 2785 and 2843. Lines 2832 and 2838 are inside the bullet whose bold lead is "`arcbox-vz` is pinned to exactly `=0.1.6`".
- "the callback backlog is bounded per port" appears nowhere: `scripts/prose-grep.sh` finds no hit in `invariants.md`, and `git log --all -S` finds no commit that ever had it. The nearest text is 2815, "The vendored source bounds the backlog PER PORT".
- Both instructions cannot apply literally. (a) replaces the bullet wholesale, which removes 2810-2842, including (g)'s two targets and the reviewed per-port numbers and limits (2817-2829). (g) requires "the bullet's text before and after is untouched", and that retained text says "upstream's … callback", "The vendored source bounds", which would be false after the port.
- This is normative text, so no resolution is proposed here. The question for the operator: where does (a)'s replacement stop, and does the "second fix" text (2810-2842) survive as its own bullet, with what words for the sentences (g) leaves alone?

### X2. "A note" and "a row" leave present-tense false text in headers

- `future/0172` lines 10 and 13 (`Blocking` header): "an advisory for `arcbox-vz`, `p9` or `iroh` … shows up in no lane"; "`arcbox-vz` and `p9` have none". The index line `docs/future/README.md:378` is generated from it. A note in the body leaves both false.
- `future/0172:14` (not a hit): "a re-vendor of any of the three" is now two.
- `future/0244:16` (`Related` header) names the arcbox-vz pin review; a row edit does not reach it.

### X3. `future/0240`'s current lockfile count is off by one

`third_party/arcbox-vz/Cargo.lock` left with `aa0c82f7`. `git ls-files '*Cargo.lock'` now gives 11, not twelve.
- Line 1, "two of twelve lockfiles" (the title; the index regenerates from it), and line 19, "twelve are now", are present tense and false.
- Line 64-67 is dated 2026-10-30 and stays.
- Minimal fix: line 1 "two of eleven lockfiles"; line 19 "and eleven are now (twelve from 2026-10-30 until #796 removed the vendor's; see the update below)". Then eleven tracked, nine get no cargo-deny run.

### X4. `unsafe` count and crate-list claims no term catches

`crates/proxenos-avf/src` has `unsafe` in 5 files. Wordings (d) and (e), and the README:675 fix, do not reach these:
- `Cargo.toml:333` and `:338`, "the four allowed-`unsafe` crates"
- `crates/proxenos-hcs-helper/src/service.rs:23`
- `crates/proxenos-hcs-helper/Cargo.toml:32-33`

Each is present tense and false at five; the minimal fix is "one of the allowed-`unsafe` crates". "the 4th allowed-`unsafe` crate" (`Cargo.toml:472`, `proxenos-hcs/src/lib.rs:8`, its README) is the ADR 0013 ordinal, true at ratification, and wording (f) already says so; keep.

Also `README.md`'s crate tree (lines ~618-619, beside `proxenos-hcs`) does not list `proxenos-avf`.

### X5. `owed t4/09:10`'s "Today's attach uses `.full`" could not be verified here

- The SDK header for `initWithURL:readOnly:error:` states no mode, and `proxenos-avf` names none.
- `config.rs:191` attaches only the read-only root disk; I found no harness-image attach in `proxenos-avf` (D3 keeps the virtio-fs folder on AVF).
- The port did not change this (same initializer as the vendor), so it is not a #796 correction, but the item's premise deserves a look before the test is built.

### X6. Smaller brief differences

- README:675 has no hit in the input (no term on it), so nothing there is counted as WORDING. README's actual hits, 646 and 665, are not spoken for and are F2 and F3.
- `abort_accept_tasks` is removed from AVF only; Firecracker and HCS keep live methods.
- Dependency graph: no hit requires a graph change. All manifest edits are comments.

## Corrections after the second pre-check lens (2026-11-02)

- Missed hit: `docs/prds/release-readiness/results/transcripts/T13i/splices/BATCH.md:310`, keep-historical (the sweep's input predates it).
- `docs/decisions/0001-language-rust.md:64`: keep-historical -> note-closed (present-tense claim now false; the kickoff's bar).
- `docs/foundation/phase-4-summary.md:56`: keep-historical -> note-closed (same bar).
- `docs/future/0011-macos-security-probe-parity.md:91`: keep-historical -> fix-live (Open item, present tense).
- Counts now: 238 hits: 123 keep-historical (77 under `results/transcripts/`), 20 keep-accurate, 54 wording, 37 fix-live, 3 note-closed, 1 ruled by the operator.
