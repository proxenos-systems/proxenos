# gortyn/1.1 B4 — the v3 transition ceremony (runbook)

The one-time flag-day that re-enrolls every fleet member under a
phone-allocated device UUID (ADR 0030, decisions 5/12; the approved
session-B plan, decision 13). Written and operator-reviewed BEFORE any
fleet touch; executed in ONE sitting with the operator present end-to-end;
every step captures evidence as it happens. The execution record lands in
`results/M1.1-b4.jsonl` + `results/transcripts/` (the byzantion evidence
convention), and ADR 0030 flips Proposed → Accepted at close.

Companion tools (this commit): `spikes/iroh-mesh/examples/dump_members.rs`
(structural decode — the composer's unfiltered view, revocation list
included) and `examples/verify_snapshot.rs` (strict offline verify + the
admitted set with confirmation words). The loopback dress rehearsal rig is
`tools/m105a/` (repaired for v3 in the preceding commit).

## 0. Contract

- **One sitting, whole fleet.** Mixed v2/v3 snapshots stay mutually
  admitted throughout (every member keeps its transport + capability keys,
  so every `EndpointId` is unchanged and admission everywhere is
  EndpointId-keyed) — no step strands connectivity. The only fragile state
  is a daemon restarted on a binary/snapshot format mismatch, and the
  per-seat order below never creates one.
- **Abort at any checkpoint is clean** until the phone signs; after the
  phone signs, §12 governs (fleet rollback exists; the phone never rolls
  back).
- **What changes forever:** member names become UUIDs on the wire; the 8
  retiring names are tombstoned on the phone (never reusable); audit rows
  written before the cutover carry the old names permanently (the
  documented seam); recovery cost changes per §12.
- **Epoch parameterization:** the expected new epoch is **18**
  (`installed = 17`, phone signs `lastSigned + 1`). If a signing retry
  burns an epoch (§6 troubleshooting), the ceremony legitimately lands at
  19 — every check below says `$NEW_EPOCH`, set once when the phone
  displays it. A skipped number is the tolerated signed-but-unpublished
  class (future/0044 precedent); install-iff-greater never required
  contiguity.
- Two verifier-strictness facts drive the whole sequence (both
  code-verified): a v2 binary refuses a v3 snapshot AND a v3 binary
  refuses a v2 snapshot — there is no overlap window; proxd fails SOFT
  (starts memberless, keeps polling), while fsn1's agora fails HARD (will
  not start on a refused boot file).

## 1. Preconditions

- [ ] Tree at the ceremony pin (this branch, ≥ the commit adding this
      runbook); record the SHA as `$PIN`. The pin contains
      `BACKEND_KIND_LLAMA_CPP = 5` (checked — frigg's serving stack
      survives its binary swap).
- [ ] Phone runs the B3 build ON THE REAL DEVICE: run
      `ios/mesh-cert-ffi/build-ios.sh` (the xcframework is a gitignored
      build artifact; without cargo-about on PATH, set
      `PROXENOS_ALLOW_NO_LICENCES=1` for this build of the operator's own
      phone, rr-licence-texts-36), then deploy via Xcode to the iPhone. All prior B3
      testing was simulator — this is the first real Secure-Enclave +
      Face-ID exercise.
- [ ] Bitwarden vault UNLOCKED before any SSH (a locked vault presents as
      a hang, not an error).
- [ ] All boxes reachable: mac (this workstation), odin,
      frigg (user `core`), mjolnir
      (Windows; SSH → PowerShell, `-EncodedCommand` for anything
      non-trivial), fsn1 `ssh root@fsn1.relay.proxenos.systems`. Fleet SSH —
      fsn1 included — is served by the Bitwarden agent (the on-disk
      `proxenos-hetzner` private key is retired; only the `.pub`
      remains), so the unlocked vault gates EVERY remote step.
- [ ] **Config freeze:** NO `config.toml` edit on any seat for the whole
      window. Daemon config refuses unknown keys at startup
      (binary-before-config), so a v3-era key would make the retained v2
      binary refuse the config on rollback — a brick the retained v2
      snapshot cannot fix.
- [ ] No active offload/a2a sessions (each install opens a ≤300 s
      fail-closed window for in-flight capability envelopes; seven
      installs stack). The offload tooling is DOWN during the selfhost
      cutovers — expected.
- [ ] Evidence dir on the Mac: `mkdir -p ~/b4-evidence` — every capture
      below appends there; the close commit distills it.

## 2. Phone preflight hard-gate (before anything else touches the fleet)

The transition request is all-`new` (`existing: []`), which is the ONE
request shape the engine's loss-path/confirmed-epoch fallback also
accepts — so a baseline-lost phone could sign a valid, tombstone-free
artifact under the correct root. This gate exists so that state is
discovered NOW, not rationalized mid-ceremony.

The app is ONE screen ("Proxenos Root") of sections, and the baseline
line renders only AFTER a request is imported — so this gate has a
pre-import half and an at-import half:

- [ ] **Pre-import, Root section:** tap "Show root key QR +
      fingerprint" — the 16-hex fingerprint (first 8 bytes of SHA-256
      over the root public key) must equal the seat-side value:
      `shasum -a 256 <state_dir>/mesh/root-pub.sec1 | cut -c1-16` →
      the fleet's standing value `9ed016bec53df028`. (A silently
      re-minted SE root — team/bundle change at deploy — fails HERE,
      before anything signs.)
- [ ] **Pre-import, Signed artifacts section:** present, newest row =
      "Share epoch 17 (root-pub.sec1 + snapshot-17.bin)" — the signed
      history survived the app update. Screenshot → evidence.
- [ ] **At import (§6's first expectation):** the Ceremony section must
      show `Baseline: epoch 17, 8 members — will sign epoch 18` the
      moment the request imports — import is not signing; the aborts
      below still fire before Face ID.
- [ ] Face ID prompts on this build are first-use-expected; a sign
      failure at §6 aborts cleanly (nothing distributes).
- **ABORT, no rationalization:** the app offers the loss-path /
  confirmed-epoch prompt at import; OR (later, §6) any addition row that
  is NOT a "Re-enrollment of X ⟲" continuity row; OR any petname
  collision flag (pre-transition there is no petname map — a flag here is
  structurally wrong).

## 3. Fleet preflight (VERIFY LIVE; each line captured to evidence)

- [ ] **tag-98 capture, two vantages** (mac-dev AND odin-dev):
      `proxenos-test-client fleet status > ~/b4-evidence/tag98-before-<vantage>.json`
      EXPECT: `installed_epoch: 17`, 8 `members[]` under the retiring
      names. This JSON is the name→endpoint join key for §7's alias file.
- [ ] **Offline decode of the installed artifact** (from a seat's live
      `snapshot.bin`, byte-compared against the archive first:
      `cmp <seat copy> ~/m24-artifacts/snapshot-17.bin`):
      `cargo run --manifest-path spikes/iroh-mesh/Cargo.toml --example dump_members -- snapshot-17.bin > ~/b4-evidence/dump-epoch17.json`
      EXPECT `format_version: 2`, `epoch: 17`, `member_count: 8`.
      **Revocation disposition:** record `revoked_device_uuids` verbatim.
      If NON-empty: those certs are ALSO in `members[]` (the composer
      does not read the revocation list) — §5 will emit them as extra
      `new[]` rows; strip each such row from the request JSON by hand
      before AirDrop (the composer is untrusted by design; the phone
      remains the gate) and record why: at v3 the name-scoped list is
      structurally void (ADR 0030 d12c) — a v2-cert device verifies
      nowhere under v3, and the phone's tombstones close identity
      revival. If empty: record confirmed-empty.
- [ ] **Member-count cross-check:** `fleet status` members (revocation-
      FILTERED) vs `dump_members` count (unfiltered). Any delta = the
      standing revocations above, fully accounted for — an unexplained
      delta is an abort.
- [ ] **Per-seat matrix** — fill live (the table's fixed columns are the
      expectation; correct from the box, never from memory):

      | member | box / access | service + state dir (expected) | pre-state |
      |---|---|---|---|
      | mac | this Mac | staged per-run binary + `~/m24-fleet/mac/state` (start-*.sh beside it) | stopped? |
      | odin | `dustin@odin` | staged per-run binary + `~/m24/state` | stopped? |
      | frigg | `core@frigg` | `proxenos-dogfood.service` (tools/selfhost), `~/.proxenos/selfhost/state` | running |
      | mjolnir | `dustin@mjolnir` | staged per-run binary + `%USERPROFILE%\m74\state` | stopped? |
      | mac-dev | this Mac | selfhost (launchd), selfhost state dir, `:8645` | running |
      | odin-dev | `dustin@odin` | selfhost (systemd --user; drive via `tools/selfhost/selfhost`, not raw systemctl) | running |
      | agora | fsn1 | `proxenos-agora.service` — §9, no seat step | running |
      | pub | this Mac | `coord-publish` CLI + `~/m24-artifacts/` keys — §10, no daemon | n/a |

      Per proxd seat, record: the REAL state dir (from the service/unit/
      start-script), `config.toml` presence + `snapshot_path` override +
      which of `use_fleet_inference`/`serve_inference` it carries,
      whether it sets `serve_coordinator` (pre-verified 2026-08-10: NO
      seat does — agora on fsn1 is the fleet's only coordinator), and
      pre-state (running/stopped — restore it after §8 verification).
- [ ] **LISTEN map on the dual-daemon boxes** (mac: mac + mac-dev; odin:
      odin + odin-dev): `{http port, IPC socket path, pid}` per daemon —
      every later probe names ITS seat's port/socket explicitly;
      re-capture after each restart on that box (evidence attribution,
      not connectivity, is the hazard).
- [ ] **Name-consumer re-grep** (expected hits only: `peer audit
      --device` operator muscle-memory; the m34/m55/m74/m105a spike
      drivers = closed-milestone evidence tools, historical, correctly
      untouched; `tools/m105a` already UUID-clean). Two look-alike planes
      are NOT member names and change nothing: `[mesh].relay_selection`
      (relay ceremony names like `fsn1`) and the pool plane's
      `node`/node-name labels — `node: odin` after the cutover is
      CORRECT, do not "fix" it.
- [ ] **fsn1 health:** `systemctl cat proxenos-agora` (capture the
      `Restart=` policy), journal tail clean, current boot line shows
      `members=8 epoch=17 policy=Production`; voucher denies split BY
      ENDPOINT ≈ 0 for house seats. Record `tier_expiry` per seat from
      the tag-98 capture (sample 1 of 2; sample 2 is the D+1 line, §11).
- [ ] **Rollback kits, staged NOW:** per proxd seat `{v2 binary path, v2
      snapshot.bin copy, untouched config.toml copy, the restore
      one-liner}`; on fsn1 write `/root/restore-v2-epoch17.sh`:
      `install -o proxenos -g proxenos -m 0600 /root/snapshot-17.bin /etc/proxenos-agora/snapshot.bin && install -o proxenos -g proxenos -m 0755 /root/proxenos-agora-pre-b4 /home/proxenos/bin/proxenos-agora && systemctl restart proxenos-agora`
      (copy the CURRENT binary to `/root/proxenos-agora-pre-b4` and the
      current boot file to `/root/snapshot-17.bin` first). Selfhost
      seats: confirm `lkg` = the current (v2-era) build so `selfhost`'s
      own rollback agrees with the kits.

## 4. Build matrix (staged BEFORE composing) — then GO/NO-GO

All binaries at `$PIN`. Long pole first.

- [ ] **mjolnir** (Windows, on-box build over SSH `-EncodedCommand`):
      pull `$PIN` (HTTPS clone; gh token already in plaintext hosts.yml),
      `cargo build --release -p proxenos-daemon -p proxenos-test-client`,
      stage beside the m74 layout. Record the SHA the box built.
- [ ] **odin + frigg** (Linux): odin via
      `git push dustin@odin:workspace/proxenos <branch>` then
      remote checkout at `$PIN`; frigg via git bundle from the Mac (its
      clone has no origin auth). Build gotchas that already bit: odin
      `source ~/.fleet-toolchain-env`; frigg needs brew's
      `PKG_CONFIG_PATH=/home/linuxbrew/.linuxbrew/lib/pkgconfig` and
      `SELFHOST_BASE_IMAGE` set (Linux proxd hard-errors on an empty
      base-image archive).
- [ ] **mac** proxd + test-client at `$PIN`; spike workspace built
      (`mesh-root`, `coord-publish`, both examples); fsn1's
      `proxenos-agora` built ON ODIN (`cargo build --release -p
      proxenos-agora --features mesh`), scp'd to fsn1 as
      `/root/proxenos-agora-b4` (§9's install source), NOT installed.
- [ ] **Selfhost lane (mac-dev, odin-dev, frigg):** check out `$PIN` in
      each box's selfhost clone and PRE-WARM the build (`cargo build
      --release -p proxenos-daemon`). `selfhost update` itself runs at
      the seat's §8 slot, NOT here — it builds → smokes → swaps →
      RESTARTS (there is no stage-only verb; run early it would boot a
      v3 binary against the v2 snapshot). Do NOT promote to `lkg`
      before §10 — selfhost auto-rollback keeps pointing at the v2-era
      build until the fleet is proven.
- [ ] **GO/NO-GO with the operator:** preflight evidence reviewed, kits
      staged, phone gate passed. Only a GO proceeds to §5.

## 5. Compose (Mac, the spike composer)

```sh
cd spikes/iroh-mesh
rm -f ~/b4-evidence/transition-request.json    # --out never overwrites: a
                                               # stale file would no-op as
                                               # success and re-ship an
                                               # aborted ceremony
cargo run --bin mesh-root -- compose-request \
  --installed ~/m24-artifacts/snapshot-17.bin \
  --transition \
  --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
  --out ~/b4-evidence/transition-request.json
```

EXPECT on stdout: epoch 17, **exactly 8 member rows** (== §3's count),
every petname = its retiring name. In the JSON: `version: 4`,
`existing: []`, `installed_epoch: 17`, 8 `new[]` rows each carrying
`proposed_petname`, one relay entry. If §3 found standing revocations:
strip their rows now, record the edit. AirDrop the JSON to the phone.

## 6. Phone: approve + sign (operator's hands)

EXPECT at import: **8 removals + 8 additions, EVERY addition a
"Re-enrollment of X — same keys, fresh identity" ⟲ row; NO collision
flags; NO floor banner** (baseline 17 == installed 17 → signs 18).
Petnames arrive prefilled with the retiring names — keep or edit (they
are phone-local only). Record each allocated UUID + its confirmation
words as displayed (photo/screenshot is fine — §7 cross-checks them).

Face ID → sign → **export the signed epoch-`$NEW_EPOCH` snapshot** →
AirDrop back to the Mac. Set `$NEW_EPOCH` from the phone's display.

Troubleshooting (the phantom class, operator-ratified as a runbook line):
a keychain/anchor error at sign → the retry refuses as ALREADY-SIGNED →
compose a FRESH ceremony id (delete the request file first — §5's
`rm`) and sign at the next epoch; the skipped number is normal.
*Amended 2026-12-26: since #1093 the app keeps the files of an epoch that it
recorded. After such an error, close the app, open it again and look at its
list of signed artifacts: an epoch that it shows is signed, so export it. If
it is missing, import the same request again: where nothing was recorded, it
signs. If it is refused as ALREADY-SIGNED, look at the list again, since an
import lists files too. Compose a fresh ceremony id only if the epoch is still
missing and the app does not say that files could not be moved or removed, or
that its list could not be read. The same steps stand in the
[grant ceremony runbook](phase-1-grant-ceremony-runbook.md), §4.*

**Back up the phone only AFTER the ceremony (§11), never between sign
and fleet convergence.**

## 7. Offline artifact check + alias file (before ANY install)

```sh
cd spikes/iroh-mesh
cargo run --example verify_snapshot -- \
  ~/b4-evidence/snapshot-$NEW_EPOCH.bin <any seat root-pub.sec1> production \
  > ~/b4-evidence/verify-epoch$NEW_EPOCH.json
cargo run --example dump_members -- ~/b4-evidence/snapshot-$NEW_EPOCH.bin \
  > ~/b4-evidence/dump-epoch$NEW_EPOCH.json
```

EXPECT: `verified: true`, `epoch: $NEW_EPOCH`, `member_count: 8`, every
`device_uuid` canonical, `format_version: 3`, `revoked_device_uuids: []`.
**Keys byte-diff:** join old (§3) × new dumps on `endpoint_id` — every
member's `endpoint_id` AND `capability_pubkey` identical, 8/8 matched,
none unmatched (jq join; capture the empty diff). **Words spot-check:**
for 2–3 members compare `verify_snapshot`'s `confirmation_words` against
the phone's display (§6 record) — this is decision 4's cross-surface
match, exercised. Archive: `cp snapshot-$NEW_EPOCH.bin ~/m24-artifacts/`.

Alias file (the `--device` muscle-memory bridge):

```sh
jq -r --slurpfile old ~/b4-evidence/dump-epoch17.json '
  ($old[0].members | map({key: .endpoint_id, value: .device_uuid}) | from_entries) as $names |
  .members[] |
  "export \($names[.endpoint_id] | ascii_upcase | gsub("-";"_"))=\(.device_uuid)"
' ~/b4-evidence/dump-epoch$NEW_EPOCH.json > ~/m24-artifacts/aliases-epoch$NEW_EPOCH.sh
```

EXPECT 8 lines (`export MAC=…` … `export ODIN_DEV=…`). `source` it;
`echo $ODIN` sanity.

## 8. Per-seat cutover ×6 — order: mac-dev, mac, odin-dev, odin, frigg, mjolnir

While mac-dev (the primary vantage) is down, watch via odin-dev. mjolnir
goes last (an SSH-driven verify start needs
`$env:PROXENOS_SKIP_BACKEND_DOCTOR="1"` — a key-based logon cannot
reach Credential Manager (DPAPI), so the backend doctor otherwise
exits the daemon before mesh start, and mesh verification does not
exercise credential custody anyway; also mind the PowerShell-over-SSH
trap:
native tools' output lands on powershell.exe's STDERR, so never
`2>/dev/null` the ssh, and verify builds by artifact `LastWriteTime`
when output looks empty; its evidence = the staged start-script's
log redirect + on-box `fleet status`). Per seat:

1. **stop** with the service manager's verb (selfhost seats:
   `tools/selfhost/selfhost stop`; never a bare kill — a managed daemon
   would resurrect the OLD binary mid-swap). On the DUAL-DAEMON boxes,
   any hand-started seat daemon MUST get a private socket namespace —
   and the variable is PER-PLATFORM: macOS derives the per-uid socket
   from `TMPDIR`, Linux from `XDG_RUNTIME_DIR` (set BOTH to a private
   dir to be safe: `TMPDIR=<seat>/tmp XDG_RUNTIME_DIR=<seat>/tmp`).
   The default socket is remove-and-rebind on AddrInUse, so a bare
   start STEALS the selfhost daemon's socket (bit live TWICE at the
   epoch-18 ceremony — mac took mac-dev's via TMPDIR-default, then
   odin took odin-dev's because TMPDIR alone does not move the Linux
   socket; recovery = stop the thief, restart the selfhost).
2. **binary** → the staged `$PIN` build. Selfhost seats run
   `selfhost update` at THIS step — and on Linux it MUST carry
   `SELFHOST_BASE_IMAGE=$HOME/.cache/proxenos-base-image-real.tar.zst`
   (the script's own knob; it unconditionally overrides the inner
   `PROXENOS_PREBUILT_BASE_IMAGE` with an EMPTY temp file otherwise —
   the routing-only hatch — and Linux proxd hard-errors at boot on an
   empty archive, so the smoke fails and update auto-aborts; bit live
   twice at epoch 18 before the knob was identified). macOS (mac-dev)
   stays routing-only by design — leave its knob unset.
3. **snapshot** → `<state_dir>/mesh/snapshot.bin` ← epoch-`$NEW_EPOCH`
   bytes, atomically (copy beside + `mv`; the v2 file stays in the kit).
   After copying, check that proxd's account can read them: a snapshot or
   grant set that is there but unreadable refuses the next start, and at a
   poll it is not installed (a grant set appends
   `grant.set_rejected{read_failed}`).
4. **start**, then verify — ALL of:
   - journal/log: `mesh_started … epoch=$NEW_EPOCH members=8` (the
     failure signature is `epoch=0 members=0` after a single
     `snapshot_rejected` WARN — that means the snapshot step was missed;
     fix the file, it self-heals within one `snapshot_poll_secs`
     interval (default 5 s; the mac seat's config sets 60), no
     restart);
   - `fleet status` (THIS seat's socket, per the §3 LISTEN map):
     `installed_epoch: $NEW_EPOCH`, `members[]` = 8 UUIDs, and its
     `peers[]` re-populating — live peers under mixed epochs is the
     expected mid-flag-day state;
   - audit positive control: `query-audit --kind
     mesh.snapshot_installed` newest row shows `epoch=$NEW_EPOCH` —
     paired with the EXPECTED ABSENCE of `mesh.peer_removed` (the diff
     is over endpoints, all 8 unchanged; zero removals + zero
     `conn_closed reason=revoked` is CORRECT here, not a broken
     pipeline — the positive control in the same window is what makes
     the absence evidential).
5. restore the seat's pre-state (a normally-stopped seat is verified,
   recorded, then stopped again); re-capture the LISTEN map after each
   dual-box start.

Cosmetic, expected: fleet-view (tag 97) ghost rows under old names on
any not-yet-restarted observer — RAM-only, cleared by that seat's own
restart; routing near-miss may list ghost pools as unreachable
meanwhile. Envelope refusals within ~5 min of any install are the TTL
window, not a regression.

## 9. fsn1 cutover (LAST — the fail-hard component)

```sh
scp ~/b4-evidence/snapshot-$NEW_EPOCH.bin root@fsn1.relay.proxenos.systems:/root/
ssh root@fsn1.relay.proxenos.systems \
  'sha256sum /root/snapshot-'$NEW_EPOCH'.bin && \
   install -o proxenos -g proxenos -m 0600 /root/snapshot-'$NEW_EPOCH'.bin /etc/proxenos-agora/snapshot.bin && \
   install -o proxenos -g proxenos -m 0755 /root/proxenos-agora-b4 /home/proxenos/bin/proxenos-agora && \
   systemctl restart proxenos-agora'
```

sha256 must match the Mac-side artifact before the installs run. Boot
file + binary move in the ONE restart deliberately: the v3 agora
HARD-BAILS on a v2 boot file (never stage that pairing), and the swap
window is the only true brick risk of the day — `/root/restore-v2-epoch17.sh`
(§3) is the pre-staged exit.

EXPECT in the journal: `boot-seeded slot loaded (hosted) members=8
epoch=$NEW_EPOCH policy=Production`, relay + coordinator up, house-seat
denies-by-endpoint ≈ 0 (split any deny count BY ENDPOINT — a stranger's
bring-up noise is not a fleet fault). The `[relay.entitlement]` block,
issuer pins, and vouchers are untouched by design (root-keyed,
format-unchanged). Note for FUTURE epochs: boot-file-only refreshes go
back to being `systemctl reload` (SIGHUP re-read, zero downtime; safe
even with a bad file — it keeps installed state); `restart` was needed
here only because the binary changed.

## 10. pub + fleet validation

- [ ] **pub:** the rebuilt spike `coord-publish` (record its build SHA)
      fetch-probe against fsn1 with pub's keys (`~/m24-artifacts/`):
      EXPECT `fetch newer epoch=$NEW_EPOCH verified=true` — pub's cert
      re-minted, admission works, the coordinator serves the new epoch.
- [ ] tag-98 on both vantages: 8 UUID members, `installed_epoch:
      $NEW_EPOCH`, peers converging.
- [ ] **a2a round-trip:** `source ~/m24-artifacts/aliases-epoch$NEW_EPOCH.sh`
      then `proxenos-test-client peer audit --device $ODIN_DEV --limit 5`
      → EXPECT `origin_device_uuid` == `$ODIN_DEV` echoed on every entry
      (proves dial + envelope mint + the serving seat's verify under
      UUID identity). Needs a `SystemMetadata`-holding session and the
      seat's `capability.key` — both standing.
- [ ] **mesh inference:** wait ≥60 s after the last restart (2× the
      fleet-view poll), health-check the serving engine first (frigg
      llama.cpp / odin-dev vLLM — cold-start reads unreachable for
      ~30–60 s and self-heals), then `fleet view` shows peer pools,
      `route <model> --allow-hosted` dry-run names a
      `remote_device_uuid`, and ONE live offload draft completes
      (`mesh.inference_served` on the serving seat is the audit
      evidence).
- [ ] **Selfhost promote:** `selfhost promote` on mac-dev, odin-dev,
      frigg — `lkg` moves to the `$PIN` build only now, post-validation.

## 11. Durability + the phone backup

- [ ] Boot files: fsn1 done (§9); every seat's `snapshot.bin` done (§8);
      archive holds `snapshot-$NEW_EPOCH.bin` + the alias file (§7).
      The future/0056 item-5 discipline (refresh the durable leg at
      EVERY epoch) resumes at the next ceremony — with one B4-specific
      note: across THIS boundary a stale v2 boot file under a v3 binary
      fails CLOSED (memberless and loud), never silently re-admitting.
- [ ] `rm -rf ~/proxenos-m105a` if the rehearsal rig is still standing.
- [ ] **Phone backup NOW** (post-ceremony, epoch-`$NEW_EPOCH` baseline):
      *restore only from a phone backup taken at your current epoch;
      anything older is an identity reset, not a rollback — back up
      AFTER each ceremony.*
      *Added 2026-12-26: a backup saves the phone's records, not the root
      itself. In the drill of 2026-09-30 (`results/restore-drill-0069.md`) a
      restored root could not sign, so a restore is no way back for the root,
      from a backup at the current epoch either.*
- [ ] **D+1 follow-up (deferred criterion in the evidence file):**
      tomorrow's tag-98 shows `tier_expiry` advanced ~86,400 s on every
      seat — the two-sample proof the entitlement rail never noticed the
      transition.

## 12. Rollback vs identity reset

- **Fleet rollback** (any point after the phone signs, before §10
  completes): per-seat kits (v2 binary + v2 `snapshot.bin` + untouched
  config) + fsn1's `/root/restore-v2-epoch17.sh`. Service restores on
  the NAMES; the retained v2 world is complete and self-consistent.
- **The phone never rolls back.** Epoch `$NEW_EPOCH` and the 8
  tombstones stand. Re-entry later REPEATS the binary swaps (a future
  v3 artifact is not a file drop onto v2 binaries) and composes the
  NEXT epoch from the phone's v3 baseline — the fleet's
  install-iff-greater floor is not an obstacle (names world runs at 17;
  the next signed epoch is greater).
- **A pre-ceremony baseline restore is an IDENTITY RESET, never
  rollback.** A restored baseline lists the retired identifiers as live
  with no tombstones; `existing` would accept them; the diff — computed
  against the restored baseline — renders a revived member as
  *unchanged*. That is G5 re-armed, which the `installed_epoch` floor
  and the store's monotonic guard exist to surface loudly.
- **The cost this ceremony buys into, stated plainly:** post-B4,
  baseline loss WITHOUT root loss is no longer recoverable by
  re-supplying names from tag 98 — it is a full fleet re-enrollment
  (all-`new`, fresh UUIDs, every future grant re-issued). "Rare, loud"
  is now also expensive; the §11 backup sentence is the mitigation.
  *Added 2026-12-26: a restore is not. In the drill of 2026-09-30
  (`results/restore-drill-0069.md`) Finder's Restore Backup erased the
  device, and the restored root could not sign. While the root still
  works, do not restore the phone: sign the full re-enrollment instead.*

## 13. Historical notes (so nobody "fixes" them)

- The m34/m55/m74/m105a spike drivers and their recorded `results/`
  evidence stay name-era — closed-milestone artifacts, correctly frozen.
- Audit rows written before the cutover carry the old names forever;
  queries that cross the seam see both shapes (the ADR 0030 documented
  seam — nothing renames the past).
- `proxenos-test-client peer audit --device` takes the UUID now —
  verbatim, no dual-accept window; the alias file + phone petnames +
  confirmation words are the ergonomics.
- Pool-plane `node:` labels (`odin`, `mac`) are a different namespace
  (OS hostname), unchanged by design; `[mesh].relay_selection` names
  relays (`fsn1`), not members.
