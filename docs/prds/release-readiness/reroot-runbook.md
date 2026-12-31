# release-readiness — the re-root runbook (W2 rehearsal, W3 house)

Moving Proxenos Root to the company team orphans the house root
([README.md](README.md) §The re-root), so every seat moves to a **new phone
root**: a new genesis, new seat uuids for the same keys, a first grant set
under the new root, and the relay swapped last. This runbook is the
procedure, shaped on the gortyn/1.1 B4 transition runbook
([`../gortyn/phase-1-transition-ceremony-runbook.md`](../gortyn/phase-1-transition-ceremony-runbook.md),
"B4" below). It is written before any fleet touch and is executed in ONE
sitting with the operator present; every step captures evidence as it
happens.

It has two **profiles**. W2 runs it on the iPad test mesh as the dress
rehearsal (README §W2 step 4); W3 runs it on the house fleet (README §W3).
Both use the same tools:

- the composer's new-root path, `mesh-root compose-request --new-root`
  (`spikes/iroh-mesh`), and the offline verifiers `verify_snapshot`,
  `dump_members` and `verify_grant_set` (build: `(cd "$REPO/spikes/iroh-mesh"
  && cargo build --bin mesh-root --examples)`);
- the per-seat kits in [`tools/reroot/`](../../../tools/reroot/):
  `kit-capture.sh`, `identity-map.sh`, `references.sh`, `seat-switch.sh`,
  `seat-restore.sh`, and `reroot-kit.ps1` (the same kit format for the
  Windows seat). `test-kits.sh` / `test-kits.ps1` are their self-tests;
- `tools/reroot/rehearse-loopback.sh`, the loopback rehearsal (§15).

Every command below runs from any directory: set `REPO` to the checkout
(at `$PIN` on the Mac; the seat's own checkout on a seat) and
`SPIKE="$REPO/spikes/iroh-mesh/target/debug"` once per shell. Nothing
`cd`s, so no later step inherits a changed directory.

Anything below marked **(verify)** is a hypothesis this runbook could not
execute before the sitting; check it live and record what you saw.

## 0. Contract

- **One sitting, whole fleet, seat by seat.** Old- and new-root seats run
  side by side during the sitting. They keep the same transport and
  capability keys, and admission is keyed by endpoint id, so a peer on the
  other root is still admitted on a direct path **(verify)**. Their relay
  slots on agora differ, though: a slot is per root, so an old-root seat
  and a new-root seat cannot meet through the relay until both are on the
  new root.
- **Abort is clean until a seat moves.** Before any seat installs, nothing
  has changed on the fleet: the new root is a second app, `comp add` for it
  is harmless, and both signings are files on the Mac. After a seat moves,
  §13 governs: rollback only inside the sitting and before §10's relay
  swap, forward only after it.
- **What changes forever:** every member gets a new device uuid under the
  new root (a fresh root allocates; ADR 0030), every standing grant is
  re-issued under a new grant id, and the house slot on agora becomes the
  new root's. Audit rows written before the switch keep the old uuids
  (the B4 §13 seam; nothing renames the past).
- **The genesis is an INVENTORY, not a diff.** A fresh phone has no
  baseline, so the approver sees every member as an "Add machine" row (its
  Details, and older builds' rows, say "New machine — keys match no current
  member"): no removals, no continuity marker. That is
  acceptable only because N is small and **each row's endpoint is checked
  at that member's seat before signing** (§5). Every later epoch is a diff
  again.
- **The old phone app must never import the genesis.** It would sign it as
  the next old-root epoch (31 → 32 at the time of writing, above the
  request's floor of 0): an identity reset that removes every member. The
  phone does not refuse this; only the fingerprint check in §4 does.
  (Pinned by the simulator test
  `theOldPhoneWouldSignTheGenesisAsAnIdentityReset`.)
- **No grantless window.** Signing 2 (epoch 2 + grant seq 1) is signed and
  verified BEFORE any seat moves, and each seat installs epoch 2 and its
  grant set in the same switch. A seat never runs the genesis epoch 1, so
  under `[grants] enforce = "on"` (mac-dev and odin-dev) it never holds the
  new root with no grants.

## 1. Profiles

| | **W2 — test mesh (rehearsal)** | **W3 — house** |
|---|---|---|
| Old root | the iPad's test root | the production phone root on the personal-team app, fingerprint `9ed016bec53df028` |
| New root | a scratch root in the development-signed beta app on the iPad (README §W2 step 3) | the PBC production app on the house phone, built from the pinned `release-readiness/beta-2` head (§2) |
| Seats | frigg (Linux), fulla (macOS), saga (Windows) — [`tools/fleet/test-mesh.md`](../../../tools/fleet/test-mesh.md) | mac-dev (macOS, selfhost), odin-dev (Linux, selfhost), mjolnir (Windows, task `proxenos-seat`) |
| Non-daemon members | none | agora (fsn1's coordinator key), pub (`coord-publish`) |
| Relay | the beta relay, named in the ceremony's relay set | fsn1 only — the installed ceiling (B4 §3). Name no other relay unless `dump_members`/tag 98 shows it live |
| Entitlement box | the beta entitlementd | the production entitlementd (comp-only after W2 step 8) |
| Grant enforcement | `off` | `on` at mac-dev and odin-dev, STANDING; `off` elsewhere (CLAUDE.md §Status) |
| Signing 2 carries | the test mesh's grants, ids prefixed `test-` (test-mesh.md) | the standing grants re-issued (K_U and gortyn/phase-8's standing records (a) and (b) among them) + gortyn/7.5's YubiKey allowances if still needed (README §The re-root; §7) |
| Console | LAN ssh by FQDN is enough (`serve_ssh = false` there) | physical consoles on Thor, Odin and Mjolnir, kits already local |

The W2 profile needs a ceremony that names the beta relay; until W2 the
test mesh is LAN-only (test-mesh.md §Topology), so its relay steps (§7
voucher check, §10) apply only once the beta relay is in its ceiling.

## 2. Preconditions (W3; W2 analogues in brackets)

- [ ] W2's **cutover-readiness PASS** is recorded (README §W2). [W2: W1 done,
      R1–R4 integrated and green on the beta branch.]
- [ ] The PBC app build: a pushed, CI-green `release-readiness/beta-2` head,
      taken after that branch merges `main` with T3 pass 1 in, so the phone
      signs 0130's 90-day certs and the membership line shows `not_after`.
      Record its SHA as `$PIN`. Install it beside the old app iff W1
      recorded a different bundle id; if the ids collide, deleting the old
      app first is the accepted one-way path (README §Rulings 2026-10-11,
      H3), and §13's rollback then becomes recovery forward.
- [ ] `D` read from tag 98 on two vantages (`proxenos-test-client fleet
      status` → each member's `not_after`). W3 must start by D − 8 (the
      go/no-go), a day before the certs-only re-mint's owed-by of D − 7, so
      a failed W3's rollback and §14's re-mint still land in time (README
      §Dating holds the current dates; §Rulings taken 2026-10-18). If it
      cannot, take §14's fallback instead and stop here.
- [ ] mjolnir's `config.toml` carries no gortyn/8.5 L3
      `ssh_agent_forward_seat` (it comes out at the seat's next update,
      `../gortyn/results/M8.5-real-fleet.md` §Close-out). If it does, that
      pending seat update is done first, outside the sitting. Checked before
      §3's kit capture, and again after that update: read `config.toml`, the
      line is absent. [W2: none.]
- [ ] **Config freeze** for the sitting (B4 §1): no `config.toml` edit on any
      seat except the reference edits §8 stages. `selfhost update` swaps AND
      restarts, so it is not run during the sitting.
- [ ] Each seat runs a proxd with the stoa change (owed t13/104's cutover
      sitting is done), and no seat's `config.toml` holds `[mesh]
      serve_agent`: that proxd refuses to start on it.
- [ ] No active offload or fleet (stoa) sessions; the offload tooling is
      down for the sitting (B4 §1, where they are called a2a sessions).
- [ ] The Bitwarden vault unlocked before any SSH.
- [ ] Console access verified on Thor, Odin and Mjolnir, and each seat's kit
      (§3) taken on that seat.
- [ ] `python3 -c 1` exits 0 on each Mac and Linux seat: mac-dev and
      odin-dev [W2: fulla and frigg]. The bash kits need python3 and refuse
      without it. On a Mac, an unagreed Xcode licence (after an Xcode or
      macOS update) stops it: `sudo xcodebuild -license`. The Windows kit
      does not use python3.
- [ ] If R4b's voucher guard (`future/0215`) is in the build: it does not
      replace the manual voucher clear — the kits still clear it.
- [ ] Evidence dir: `mkdir -p ~/reroot-evidence` (0700). Every capture below
      goes there; it holds the identity map and stays out of the repository.

## 3. Inventory and kits (before anything signs)

Fill live; the matrix columns are the expectation, corrected from the box,
never from memory.

| member | access | service, stop / start verbs | state dir (expected) |
|---|---|---|---|
| mac-dev | Thor console | selfhost launchd: `tools/selfhost/selfhost stop` / `start` | the selfhost state dir |
| odin-dev | Odin console | selfhost systemd --user: `tools/selfhost/selfhost stop` / `start` | the selfhost state dir |
| mjolnir | Mjolnir console | task `proxenos-seat`: `Stop-ScheduledTask -TaskName proxenos-seat`; then `Stop-Process -Force` the seat's runner, each `powershell.exe` whose `CommandLine` names `<seat profile>\proxenos-seat\run-seat.ps1` (`<seat profile>` is the Windows profile folder of the account the seat's task runs as); then `Stop-Process -Force` each `proxd.exe` whose `ExecutablePath` is under the seat's `bin\`; confirm that no runner and no proxd remains / `Start-ScheduledTask -TaskName proxenos-seat`, then confirm ONE runner with ONE proxd under it. The stop is seat-only, never a host-wide kill by name (`Stop-Process -Name proxd`, or every powershell). The task's chain is conhost → powershell `run-seat.ps1` → cmd → proxd (`../gortyn/results/transcripts/M8.4-mjolnir.txt`), and `run-seat.ps1` is a loop that starts proxd again 10 s after it exits. **The task stop ends only the conhost** (measured 2026-10-29 PDT, 2026-10-30 UTC, `results/transcripts/T1-02/`, `owed/release-readiness/t1/02`): the runner, its cmd and proxd all survive it, and a `Start-ScheduledTask` while that chain lives adds a second runner beside the first. After a kill of its proxd, the surviving runner logs one relaunch 10 s later and then nothing more; in the 3 such stops where the state lock was free and proxd.log was read, no proxd started from that relaunch (`T1-02/06-history.txt`, `07-proxd-log-windows.txt`). Why it dies there is not known, so the runner is ended explicitly rather than relied on. gortyn/8.5's as-built stop (`../gortyn/results/transcripts/M8.5/scripts/l3-install.ps1`) lacked this step. The kits refuse while `daemon.lock` is held (§8 step 2). The same order was run on the test mesh's Windows seat in W2 (2026-11-11): right after `Stop-ScheduledTask` its runner and its proxd were both still running, as on mjolnir; each was ended by PID with `-Force`, the runner first, and a listing 3 s later showed neither. Take each PID from a `Get-CimInstance Win32_Process` listing, and check the runner's `CommandLine` names the seat's `run-seat.ps1` and proxd's `ExecutablePath` is under the seat's `bin\` before stopping it. Trust a listing only if it shows the reading session's own `powershell.exe` (its `$PID`): an empty listing is a broken query, not a stopped seat (a quoting slip in W2 produced one, and a count of 0 from it). A count is not the proof of stopped: the kit's `daemon.lock` check is. Where this order has run: on mjolnir by script over ssh (2026-11-10 PST, the seat update before W2: the task stop, then the runner and proxd by `Stop-Process -Force`, then a wait of up to 10 s until neither remained; it did not count between the task stop and the kills, so whether either outlived the task stop alone was not recorded there, and its listing was not checked for its own session); on the test mesh's Windows seat by hand over ssh, one line (2026-11-11); at mjolnir's console, not yet. | `<seat profile>\proxenos-seat\state` (the same script; its log is `<seat profile>\proxenos-seat\proxd.log`) |
| agora | fsn1 | `systemctl restart proxenos-agora` — §10 only | `/etc/proxenos-agora/` |
| pub | Thor | none (`coord-publish` CLI) — §11 only | `~/m24-artifacts/` |

Per proxd seat:

1. **Tag 98** from that seat: `proxenos-test-client fleet status >
   ~/reroot-evidence/tag98-before-<seat>.json`. EXPECT the installed epoch
   (31 at the time of writing), 5 members, the seat's own `device_uuid` and
   `endpoint_id`.
2. **The decode** of the installed snapshot, byte-compared to the archive
   copy first: `dump_members snapshot.bin > ~/reroot-evidence/dump-old.json`
   (once, from any seat). Record `revoked_device_uuids`: those members are
   still in `members[]` (the unfiltered view), but the new-root genesis
   leaves them out by construction (§5.1) and `identity-map.sh` reports
   them as not carried (§6). Nothing is stripped by hand.
3. **The seat's resolved paths:** `config.toml` presence; `[mesh]`
   `root_pub_path` / `snapshot_path` and `[grants]` `set_path` overrides
   (the kits resolve these the way proxd does; an override OUTSIDE
   `state/mesh` is captured and restored at its own path); `[grants]
   enforce`; whether the seat sets `serve_coordinator` (none did at B4).
4. **Identity references** — every local file or record that names a seat
   uuid:
   - `config.toml` (`ssh_agent_forward_seat`, `[[mesh.peers]]` comments);
   - `<state_dir>/ssh/host-pins` (`<uuid>.mesh` pin keys);
   - `~/.ssh/config` `Host <uuid>.mesh` blocks and `~/.ssh/known_hosts`;
   - recipe files and any operator script naming a uuid;
   - state held in `state.db`, which is NOT a file to edit: the issued
     capabilities naming a seat (`proxenos-test-client cap list`, e.g. the
     `AgentForward` pair `cap arm-agent-forward` issued) and registered
     recipes (`proxenos-test-client recipe list`). Record each; §8 reissues
     them through those owner-session RPCs.
   `references.sh --map <map> FILE…` lists the file hits once the map exists
   (§6); before that, `grep -n -i -F <each old uuid>` over the same files.
5. **The kit**, with the daemon RUNNING (the copy is read-only):
   ```sh
   "$REPO/tools/reroot/kit-capture.sh" --state-dir <state> --kit-root ~/reroot-kits \
     --ref ~/.ssh/config --ref ~/.ssh/known_hosts [--ref <each file from 4>]
   ```
   Windows (mjolnir), in a console PowerShell **as the seat's user**:
   ```powershell
   & "$REPO\tools\reroot\reroot-kit.ps1" -Mode Capture -StateDir <state> -KitRoot $HOME\reroot-kits `
     -Ref $HOME\.ssh\config, <each file from 4>
   ```
   The kit lands in `mesh.<old-root-fingerprint>-<UTC ts>/` (0700; on
   Windows a restricted ACL, inheritance off — the capturing user, SYSTEM
   and Administrators, so run Capture as the seat's user): a copy of
   `state/mesh`, each switched or restored file at its resolved path
   (config, root-pub, snapshot, grant set, voucher, host pins, the approval
   enrollment directory, every `--ref`), and `MANIFEST.tsv` with each file's
   sha256. It holds no private key (the `*.key` files are left out: no
   switch or restore touches them), but it does hold the seat's config and
   cached voucher, so it stays on the seat — never off-box, never in the
   repository (README §Data inventory: local secrets stay local).
   `seat-switch.sh` re-checks the captured digests, so a kit taken before a
   later change refuses (re-capture rather than force).
6. **fsn1's live settings, recorded now** (operator-run from the Mac,
   read-only on fsn1):
   ```sh
   ssh root@<fsn1> 'systemctl cat proxenos-agora' > ~/reroot-evidence/fsn1-agora-unit.txt
   ```
   Its `ExecStart` line names agora's config (`--config <path>`). Read that
   path with the same sed §10 uses (EXPECT one absolute path of letters,
   digits, `.`, `_`, `-` and `/` only; anything else, or none, is refused:
   stop and ask), then the two path lines from that file:
   ```sh
   C=$(sed -n 's/^ExecStart=.*[[:space:]]--config[[:space:]][[:space:]]*\([^[:space:]]*\).*$/\1/p' ~/reroot-evidence/fsn1-agora-unit.txt)
   printf 'C=%s\n' "$C"
   { [ ! -e ~/reroot-evidence/fsn1-agora-paths.txt ] || mv ~/reroot-evidence/fsn1-agora-paths.txt \
       ~/reroot-evidence/fsn1-agora-paths.txt.stale-$(date +%Y%m%dT%H%M%S); } \
   && [ -n "$C" ] && ! printf '%s\n' "$C" | grep -qvE '^/[A-Za-z0-9._/-]+$' \
   && [ "$(printf '%s\n' "$C" | wc -l)" -eq 1 ] \
   && ssh root@<fsn1> 'grep -E "^(root_pub|boot_snapshot) *=" "'"$C"'"' \
     > ~/reroot-evidence/fsn1-agora-paths.txt.new \
   && [ "$(wc -l < ~/reroot-evidence/fsn1-agora-paths.txt.new)" -eq 2 ] \
   && mv ~/reroot-evidence/fsn1-agora-paths.txt.new ~/reroot-evidence/fsn1-agora-paths.txt \
   || { echo 'REFUSED: stop and ask'; false; }
   ```
   EXPECT no `REFUSED` line, and `fsn1-agora-paths.txt` (`cat` it) holding
   two lines, each an absolute path; anything else: stop and ask. The chain
   first renames an earlier record `…stale-<time>`, and the new one takes the
   record's name only when the read returned exactly two lines. A refused
   read leaves no record (its output, if any, stays in
   `fsn1-agora-paths.txt.new`, which nothing reads), so §10 refuses until
   §3.6 passes; only a failed rename leaves the earlier record in place, and
   that prints `REFUSED` too.
   §10 installs the new root and boot snapshot AT THESE PATHS, and checks
   them again before it restarts. Also record the live `[relay.entitlement]`
   voucher/grace settings from the same file (§12 needs them). No restore
   script: rollback stops before §10 (§13), so fsn1 never goes back to the
   old root.

## 4. The new root, and the phone gate

1. Install the PBC app (§2) and **Create root**. Record its fingerprint
   ("Show root key QR + fingerprint") as `NEW_FP`: the app shows the first
   16 hex of the SHA-256 of its public key, in four groups of four. AirDrop
   its `root-pub.sec1` to the Mac once the first export exists.
2. `NEW_HASH` = the full SHA-256 of the new `root-pub.sec1` (`shasum -a
   256`), after §5's first export; its first 16 hex must equal `NEW_FP`
   (a mismatch: STOP). Record both, and the old pair (`9ed016bec53df028…`
   for W3).
3. **Gate, before every import from here on:** the app you are about to
   import on shows `NEW_FP`. The composer prints the OLD fingerprint on
   every `--new-root` run; if the phone in your hand shows that one, STOP.

## 5. Signing 1 (the genesis), then `comp add` the new root

1. **Compose** from the installed snapshot (B4 §5's never-overwrite rule:
   a fresh `--out` path):
   ```sh
   "$SPIKE/mesh-root" compose-request --installed <installed snapshot.bin> \
     --new-root --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
     --grants-none --out ~/reroot-evidence/genesis-request.json
   ```
   (W2: `--relay` names the beta relay.) EXPECT on stdout the `NEW ROOT
   ONLY` banner naming the OLD fingerprint, one `new-root:` line per
   live installed member, and `installed_epoch 0, 0 existing, N new`. The
   request carries every live member — mjolnir, agora and pub included —
   keys verbatim, each with its retiring uuid as the proposed petname. A
   member on the installed revocation list is left OUT and named on stdout
   ("REVOKED in the installed snapshot — left out of the genesis"), so a
   revoked device is never re-enrolled under the new root; check that line
   against §3's record. `--transition` is NOT the tool here: its
   request carries the installed epoch, and a fresh phone refuses it
   (`epochBehindFleet`).
2. **Import on the NEW app** (§4's gate). LLM Root Beta refuses this file
   from the build on that can add the managed relay: see the re-pair steps
   in [`tools/fleet/test-mesh.md`](../../../tools/fleet/test-mesh.md),
   step 3. EXPECT: the fresh root's
   baseline (nothing signed yet; the test mesh's 2026-09-30 genesis went
   through this screen, test-mesh.md §Setup 4 **(verify)** — a fresh root
   that asks for "last signed" numbers is answered 0 and 0, because it has
   signed nothing), one "Add machine" row per member (an older build's row
   reads "New machine — keys match no current member"), each with
   "Will enroll as …<uuid> · <words>" and "endpoint <16 hex>…"; the relay set
   as composed, each relay a "Relay authorized" row that also says "If you
   only expected a renewal, check with the sender first.", with "Close
   without signing" highlighted (a fresh root has no relay yet, so both are
   expected here); the grant plane untouched.
3. **The inventory check, at each member's seat, before signing.** For
   each row, at that seat: `proxenos-test-client fleet status | jq -r
   .endpoint_id` begins with the row's 16 hex. agora's row matches fsn1's
   coordinator key (its `endpoint_id` in `dump-old.json` under agora's old
   uuid), pub's matches `~/m24-artifacts/` (B4 §10). Record each row's
   "Will enroll as" uuid fragment and words (photo is fine). Edit the
   petnames to the names you use (they are phone-local).
4. **Sign** (Touch ID / Face ID), **Share** the epoch-1 files back.
   After a sign failure, close the app, open it again and look at its list:
   an epoch that it shows is signed, so export it. If it is missing, import
   the same request again: where nothing was recorded, it signs. If it is
   refused as already signed, the epoch is still not in the list and the app
   does not say that files could not be moved or removed, or that its list
   could not be read, B4 §6's phantom class applies (a fresh `--out`, the
   next epoch); set `$G` to the epoch the phone signed (1 unless that
   happened).
5. **On the entitlement box, after the first export and BEFORE any seat
   moves** (§8; W3: production; W2: beta). `NEW_HASH` is §4 step 2's hash of
   the `root-pub.sec1` that this export brings back; it does not exist
   earlier. Operator-run (`!` line):
   ```sh
   docker compose exec entitlementd proxenos-entitlementd comp add <NEW_HASH> --until never
   ```
   (W3: `never`; W2 used a 90-day bound, Part A9's beta limit.)
   Check it mints: `curl -s https://<entitlement host>/v1/voucher -H
   'content-type: application/json' -d '{"root_pub_sec1":"<130-hex of the
   new root-pub.sec1>"}'` → 200. (Rehearsed on loopback, §15 step 5.)

## 6. Offline check and the identity map (before ANY install)

```sh
"$SPIKE/examples/verify_snapshot" ~/reroot-evidence/snapshot-$G.bin <new root-pub.sec1> production \
  > ~/reroot-evidence/verify-genesis.json
"$SPIKE/examples/verify_snapshot" ~/reroot-evidence/snapshot-$G.bin <old root-pub.sec1> production  # MUST fail
"$SPIKE/examples/dump_members" ~/reroot-evidence/snapshot-$G.bin > ~/reroot-evidence/dump-new.json
"$REPO/tools/reroot/identity-map.sh" ~/reroot-evidence/dump-old.json ~/reroot-evidence/dump-new.json \
  > ~/reroot-evidence/identity-map.tsv
```

EXPECT: `verified: true`, `epoch: $G`, `member_count` = §3's count less its
revoked members, every uuid canonical; the second verify refuses
("authority claim does not match the pinned authority"). `identity-map.sh`
reports the revoked members as not carried and refuses unless the join is total
and one-to-one on `endpoint_id` with an identical `capability_pubkey` and a
fresh uuid for every member; its rows are `old_uuid new_uuid endpoint_id`,
built from the verified snapshots and the preserved keys, never from
petnames. **Words cross-check:** for every member, `verify_snapshot`'s
`confirmation_words` for its new uuid equal the words recorded at §5.3.

## 7. Signing 2 (epoch 2, grant seq 1), verified before any seat moves

1. **The manifest.** Start from the standing grant manifest the last
   old-root grant ceremony used (W3: seq 13 at epoch 31, 2026-10-22,
   `../gortyn/results/M8-fleet-ops.md`; its manifest is
   `transcripts/M8-ops/e31/grants-seq13.json` beside it), rewritten onto the
   new uuids and given new ids:
   ```sh
   rm -f ~/reroot-evidence/grants-new.json ~/reroot-evidence/grants-new.json.tmp \
   && rm -rf ~/reroot-evidence/manifest-stage \
   && "$REPO/tools/reroot/references.sh" --map ~/reroot-evidence/identity-map.tsv \
     --stage ~/reroot-evidence/manifest-stage <old grants.json> \
   && jq --argjson retire "$RETIRE" '.records |= map(select(.grant_id as $id
         | $retire | index($id) | not) | .grant_id |= . + "-r1")' \
     ~/reroot-evidence/manifest-stage/1.staged > ~/reroot-evidence/grants-new.json.tmp \
   && mv ~/reroot-evidence/grants-new.json.tmp ~/reroot-evidence/grants-new.json
   ```
   `RETIRE` is the JSON list of the grant ids being retired, set per
   profile before this runs. W3:
   `RETIRE='["ssh-signing-mac-dev-odin-dev-from-mjolnir-1","ssh-odin-dev-from-mjolnir-1"]'`
   ((c) and (d), below, plus any other you retire). W2: the test mesh's
   own, or `'[]'`. An unset or empty `RETIRE` makes `jq` fail ("invalid
   JSON text passed to --argjson"). The chain first removes any
   `grants-new.json` and the `manifest-stage` directory left by W2 or an
   earlier run, so `references.sh` always stages afresh and `jq` reads only
   what it just wrote; re-running the whole chain, from shell history too,
   starts clean. A failure anywhere leaves no `grants-new.json`. (Checked
   2026-10-29 by running this block as written, `~` included, under bash
   and zsh with jq 1.7.1: with W2's stage directory and manifest left over,
   with `RETIRE` unset, then re-run.)
   (Any id scheme works if every id is new: grant ids are never reused,
   gortyn/6.3 R2-Q08 — the ledger is keyed by id. W2 keeps the `test-`
   prefix.) Check no old uuid survives (`references.sh` on the result lists
   none) and that the records you meant to retire are omitted (revocation is
   by omission). Re-issue K_U's record under its new id with its window
   unchanged (`not_before_unix` / `expires_at_unix` are carried verbatim by
   the jq above; 2026-12-20 for K_U). What seq 13 holds (11 records,
   `grants-seq13.json`), and what W3 does with each:
   - **The standing set** `ssh-odin-dev-from-mac-dev-incl-sandboxes-3`,
     `offload-hosted-fallback-mac-dev-3`, `ssh-signing-mac-dev-github-2`
     and `ssh-signing-mac-dev-odin-dev-1`, all to 2026-12-20, ride the
     carry. Omit any of them that is no longer wanted, like any retired
     record.
   - **K_U** (`touch-mac-dev-github-unlimited-1`, a `human_in_loop`
     allowance at mac-dev, to 2026-12-20) rides the carry and is NOT
     omitted: README §The re-root re-issues it.
   - **gortyn/phase-8's standing records** (a)
     `ssh-signing-mjolnir-github-1` and (b)
     `ssh-mjolnir-from-mac-dev-incl-sandboxes-1` run to 2026-12-20, so they
     ride this carry like any standing grant (M8-fleet-ops.md §The records).
   - **(c) `ssh-signing-mac-dev-odin-dev-from-mjolnir-1` and (d)
     `ssh-odin-dev-from-mjolnir-1`** lapse 2026-10-29, before W3: W3's
     `RETIRE` omits them.
   - **gortyn/7.5's YubiKey allowances** (`touch-odin-dev-github-finite-1`,
     `touch-mac-dev-github-finite-2`) are re-issued here if they are still
     needed when the manifest is drawn up; else omit them. Under its new id
     a finite allowance starts a fresh budget (6 uses in seq 13), since the
     ledger is keyed by id. PIV slot 9c overwrites are allowed during W3;
     the YubiKeys' FIDO application, PIN and touch policy are NEVER touched
     (a regenerated 9c key is generated with `--pin-policy ALWAYS
     --touch-policy ALWAYS`, phase-7 decision 4's command, which `enroll`
     requires) (operator, 2026-10-26). The phone's allowance card names no
     factor ("by any factor enrolled there",
     `ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift`, since gortyn/7.1), so
     it is true for odin-dev's YubiKey as well as mac-dev's Touch ID.
2. **gortyn/phase-8 adds nothing: none required at W3** (gortyn/phase-8
   decision 11, [`../gortyn/phase-8-windows-fleet-ssh.md`](../gortyn/phase-8-windows-fleet-ssh.md)).
   Mjolnir's records are STANDING, never an allowance, and step 1 already
   carries them. Do not reach for `mesh-root allowance new`: it always mints
   a `human_in_loop` record (`spikes/iroh-mesh/src/allowance.rs`), and the
   2026-10-15 ceremony abandoned exactly that request before any import
   (M8-fleet-ops.md §How each ran). No shipped tool mints a NEW standing
   record (`mesh-root allowance reissue` only copies an installed one, so
   it cannot carry a record onto the new root either). If one must be
   ADDED at W3, hand-build it into the manifest with
   `jq`, as `transcripts/M8-ops/e30/compose-30.sh` (beside M8-fleet-ops.md)
   built (a) and (b): an explicit record with `human_in_loop: false`, its
   binding, `not_before_unix` and `expires_at_unix`.
3. **Compose** against the genesis, every member `existing`, the bootstrap
   floor:
   ```sh
   "$SPIKE/mesh-root" compose-request --installed ~/reroot-evidence/snapshot-$G.bin \
     $(cut -f2 ~/reroot-evidence/identity-map.tsv | sed 's/^/--existing /') \
     --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
     --grants ~/reroot-evidence/grants-new.json --no-installed-grants \
     --out ~/reroot-evidence/grants-request.json
   ```
   EXPECT `installed_epoch $G`, N existing, 0 new, `grants replace(<n>
   records)`, `installed_seq floor 0`.
4. **Import and sign on the NEW app.** EXPECT: membership unchanged (N
   unchanged, a re-mint), every grant card ADDED with its window, no
   REVOKED/CHANGED/REISSUED (the new root has no grant history: an
   inventory again), each subject and seat under the NEW uuids. Share back
   `snapshot-<E2>.bin` and `grant-set-1.bin`.
5. **Verify both offline:**
   ```sh
   "$SPIKE/examples/verify_snapshot" ~/reroot-evidence/snapshot-$E2.bin <new root-pub.sec1> production
   for u in $(cut -f2 ~/reroot-evidence/identity-map.tsv); do
     "$SPIKE/examples/verify_grant_set" ~/reroot-evidence/grant-set-1.bin <new root-pub.sec1> "$u"
   done
   ```
   EXPECT the snapshot at `$E2` with N members, and the grant set at seq 1
   verifying under the new root, each seat seeing exactly the records that
   name its new uuid. Only now may an enforced seat move. `E2` is the epoch
   the phone signed here (`$G` + 1 unless B4 §6's phantom class applied);
   record it once, for §10:
   ```sh
   printf '%s\n' "$E2" > ~/reroot-evidence/E2.txt
   ```

## 8. Per-seat switch — order: mac-dev, odin-dev, mjolnir

While mac-dev is down, watch from odin-dev. Per seat, at its console:

1. **Stage the reference edits:**
   ```sh
   "$REPO/tools/reroot/references.sh" --map ~/reroot-evidence/identity-map.tsv \
     --stage ~/reroot-stage-<seat> <state>/config.toml <state>/ssh/host-pins \
     ~/.ssh/config ~/.ssh/known_hosts <each §3.4 file>
   ```
   Read the diffs. The host-pin rewrite carries each pinned host key to its
   seat's new uuid, so the first dial does not re-pin. Every staged file
   must be in this seat's kit (`--ref`), or the switch refuses it.
   Windows: `reroot-kit.ps1 -Mode Stage -Map … -StageDir … -File a, b, …`.
2. **Stop with the service manager's verb** (§3's table). Never a bare kill
   of a selfhost seat: the `KeepAlive` agent relaunches mid-switch, boots
   the OLD cached voucher, and a later `selfhost start` answers "already
   running". On mjolnir the task stop ends only its conhost (§3's row,
   measured): after it, end the seat's runner (the `powershell.exe` whose command line names
   the seat's `run-seat.ps1`) FIRST, then the seat's own `proxd.exe` (the
   one under its `bin\`), and confirm neither remains. Never a host-wide
   kill by name. A leftover proxd holds the state lock and the old root in
   memory. A leftover runner did not start proxd again after the kill in
   the 3 lock-free stops read (§3's row), but why is not known, so it
   is ended rather than relied on; and a `Start-ScheduledTask` while the old
   chain lives adds a second runner.
   The kits never find, stop or kill a process: they refuse until
   `<state>/daemon.lock` is free, which is the evidence the daemon is gone,
   and then HOLD that lock until they exit, so a service manager that
   relaunches proxd mid-switch or mid-restore finds it taken and cannot boot
   on half-switched files.
3. **Switch:**
   ```sh
   "$REPO/tools/reroot/seat-switch.sh" --state-dir <state> --kit <kit> \
     --root-pub <new root-pub.sec1> --snapshot ~/reroot-evidence/snapshot-$E2.bin \
     --grant-set ~/reroot-evidence/grant-set-1.bin --staged ~/reroot-stage-<seat>
   ```
   Windows: `reroot-kit.ps1 -Mode Switch -StateDir … -Kit … -RootPub … -Snapshot …
   -GrantSet … -Staged …`. On success it prints `switched; the cached
   voucher is cleared. …` and sets no `$LASTEXITCODE` (W2 read it empty,
   with `$?` True, on PowerShell 5.1); the `switched` line is the signal. A
   refusal prints `reroot-kit: <reason>` on stderr and exits 1 (none was
   seen on Windows in W2). Then read the custody of what it installed:
   `(Get-Acl <file>).Owner` for the root-pub, the snapshot and the grant
   set, `(Get-Acl <state>\mesh).Owner`, and `icacls <state>\mesh /T`. PASS:
   the owner of `mesh\` and of each file is the seat's account, SYSTEM or
   `BUILTIN\Administrators`, and `mesh\` and each file grant exactly the
   seat's account and SYSTEM. proxd applies that rule to a file it trusts
   and to the directory holding it, at every read it trusts
   (`crates/proxenos-ipc/src/dir_custody.rs`), and refuses to read it
   otherwise; an Administrators GRANT is refused even though an
   Administrators OWNER is admitted. A wrong owner: `icacls <path>
   /setowner <seat account>`; a wrong entry: `icacls <path> /reset`
   (inherit the directory's entries; proxd's own refusal names this fix).
   In W2 the kit ran over ssh as the seat's account and the three files came
   out owned by `BUILTIN\Administrators`, with only the seat's account and
   SYSTEM granted (inherited): admitted by that rule. At W3 the kit runs at
   mjolnir's console as the seat's user; the owner there has not been
   measured.
   It refuses before its first write unless the lock is free, the kit is
   this seat's and still matches it, the root differs, the snapshot and the
   grant set each CLAIM `--root-pub` as their authority (a root-binding
   check of the signed payload's `authority_key_sec1`, not verification:
   §6/§7 above and proxd at install check the signatures; it does not catch
   a same-root file of the wrong epoch, which step 5's `installed_epoch`
   check does), and every
   staged target is captured and unchanged. Then it installs root, snapshot and
   grant set at their resolved paths, **clears the cached voucher** (moved
   into the kit), and applies the staged references.
   **Why the clear stays:** The root switch clears the cached voucher
   (`<state_dir>/mesh/voucher.b64`). Agora seats a relay connection in the
   slot of the voucher's root, and a proxd without R4b's guard
   (`future/0215`) presents that file unchecked at boot, so, with the
   entitlement service unreachable, it was admitted in the old root's slot.
   R4b judges the cached voucher at boot against the root the seat pinned,
   withholds another root's, and removes it. Measured on loopback (§15 step
   8, 2026-11-06, `results/transcripts/T1-03/`): a seat restarted on the new
   root with the old voucher logged `the cached relay voucher is not
   presented at the first bind` (`it names another mesh root`); with the
   entitlement service unreachable agora denied it `missing voucher`, it was
   admitted in neither root's slot, and the cached voucher was gone (8a).
   With the new root comp'd and the service reachable, it withheld the old
   voucher again and was admitted in the new root's slot (8b). Before R4b
   (`future/0215`; not re-measured on this branch), in R4's rehearsal: with
   the service unreachable, a seat restarted on the new root with the old
   voucher was admitted in the old root's slot (8a); with the new root comp'd
   and the service reachable, the boot refresh minted the new-root voucher
   before the relay connected and it was admitted in the new root's slot
   (8b), an outcome that raced the refresh, not a rule. In R4b's repro, once
   a seat was admitted on the old voucher, a new-root voucher installed
   directly did not move it within 20 s. What a seat held in the old root's
   slot could reach while another seat held the new root's slot was not
   measured. So clear it anyway.
4. **Start** with the same verb. On mjolnir, then confirm ONE runner with
   ONE `proxd.exe` under it (§3's row); a second runner means step 2 missed
   one: end the extra runner by PID, never the task.
5. **Validate this seat before the next one:**
   - its log: the new snapshot installed at `$E2` with N members (B4 §8.4's
     failure signature `epoch=0 members=0` after `snapshot_rejected` = a
     wrong file), and `grant_set_installed` at seq 1. On a seat with
     `[mesh] serve_ssh_agent = true` (mjolnir keeps it while record (a)
     runs, M8.5-real-fleet.md §Close-out) the boot logs "serve_ssh_agent is
     set but NO grant set is installed" at boot, although the set is already
     on disk: the first poll tick loads it after the warning. Misleading,
     not a failure (`future/0319`); the set is loaded iff the
     `grant_set_installed` line follows. On mjolnir, the serve line for
     record (a) names mac-dev's NEW uuid as its requester (`serve_ssh_agent:
     this ssh-signing record names a PEER requester …
     grant_id=ssh-signing-mjolnir-github-1-r1 requesters=…`; gortyn/8.5 L3
     logged the same line under its old name `serve_agent`,
     `../gortyn/results/transcripts/M8.5/l3-01-install-mjolnir.txt`);
   - `fleet status`: `installed_epoch: $E2`, `device_uuid` = its NEW uuid
     (the map's), `members[]` = the new uuids, `coordinator.served_epoch`
     = `$E2`, and fsn1 in `relays.effective[]` with `gated: false` and a
     `tier`;
   - `query-audit --kind mesh.snapshot_installed` newest row at `$E2`;
   - the voucher: `<state>/mesh/voucher.b64` exists again (the refresh
     task's first pass minted it under the new root) and `tier_expiry` is
     about 7 days out. fsn1 creates the new root's slot from that voucher while its
     configured slot is still the old root (rehearsed, §15 step 7).
   - the first bind's lines, once per seat (W2, 2026-11-11, all three seats;
     proxd 0.31.0 and 0.27.2): `relay voucher refreshed` at start; a few
     seconds later `entitlement deny on a managed relay; forcing one voucher
     refresh` and the rebind line (`managed relay gated and the fresh
     credential is unpresentable on the live endpoint; rebinding`); a second
     `relay voucher refreshed`, the forced one; and one `ERROR …
     relay_recv_channel closed` about 3 s after the deny. Two refresh lines
     and one deny per first bind is the normal shape; the rollback seat logged
     it once for each forward bind. The Windows seat logged two of those ERROR
     lines at its earlier first bind on the beta relay the same day. The seat
     on 0.27.2 also logged about ten `WARN … The relay denied our
     authentication (entitlement: missing voucher)` in the same seconds. No
     deny came back through the next day's read. No cause is named for the
     ERROR line. A deny after the rebind, or a `relay_recv_channel` ERROR
     later than the first bind, is a failure: read it before going on.
6. **Reissue the `state.db` references** through the owner-session RPCs
   (they need the running daemon): re-arm agent forwarding for the
   key-holding seat's NEW uuid (`proxenos-test-client cap arm-agent-forward
   <new uuid>`), revoke the old-uuid pair (`cap revoke`), and re-register
   recipes naming a seat (`recipe register`). Record each id. Mjolnir's
   host-door pair (`cap arm-agent-forward <mac-dev>`, gortyn/8.5 L3) was
   revoked at L3's close (M8.5-real-fleet.md §Close-out) and is NOT
   re-armed: with (c) omitted, no record lets mjolnir request a signature,
   so no grant stands behind it (operator, 2026-10-26). A later dedicated
   signing adds records if it is wanted again.
7. **Touch ID** (Mac seats): re-enroll only if W2 step 7 read
   `key_invalidated`; the kit kept the old enrollment directory either way.
   **YubiKey** (`yubikey_piv` enrollments: odin-dev and mac-dev today):
   if the sitting overwrites a YubiKey's slot 9c key (allowed, §7 step 1),
   the operator re-enrolls every seat that enrolled
   that token, per gortyn/phase-7 decisions 4 and 17
   (`../gortyn/phase-7-yubikey-approval.md`), WITH `--replace`: each seat
   already holds `yubikey_piv-<serial>-9c.json`, and `enroll` refuses a
   duplicate slot without it (decision 4). Both steps follow the user
   runbook, [`../../user/yubikey-approval.md`](../../user/yubikey-approval.md):
   the overwrite is its §Generate the key (the key, then its self-signed
   holder certificate), and each seat's re-enroll is its §Enroll at each
   seat with `--replace` added, the Mac's attestation files exported again
   from the regenerated key, into each seat's `<state_dir>/approval/factors`
   (the house YubiKey seats are selfhost, so that runbook's paths apply). A
   §13 rollback restores the old enrollment, which no longer matches an
   overwritten key (`key_invalidated`).

Keep existing local secrets (keys, the seat's credentials) on the seat:
nothing above moves them.

## 9. Cross-seat paths (before the relay swap)

As each seat's peers join the new root, and all before §10:

- mesh SSH under the new aliases (`ssh <new uuid>.mesh`), the pins
  verified (no re-pin prompt; `host-pins` names the new uuid). Mjolnir is
  checked as a TARGET only (record (b), dialed from mac-dev): W3 carries no
  record letting mjolnir dial or request, since (c) and (d) are omitted, so
  no mesh SSH is dialed from it (operator, 2026-10-26). If a later
  dedicated signing adds such records, Windows `ssh.exe` through
  `proxenos-ssh dial` there does not exit after its session ends
  (`owed/gortyn/phase-8/04`): read the output, then end the
  `proxenos-ssh.exe dial` process, which closes the remote session;
- agent forwarding through each pair §8 step 6 re-armed (a `ssh-add -l`
  through it; none at mjolnir). Record (a)'s path, mac-dev asking mjolnir
  to sign, is not exercised at W3 (`owed/release-readiness/t1/01`);
- a standing-grant sandbox use on mac-dev under `on` (the B4 §10 a2a
  round trip's shape: `peer audit --device <new uuid>` echoes the new uuid);
- mesh inference (B4 §10), once the serving engine is warm.

Old-root and new-root seats share no relay slot (§0); a path that needs the
relay passes only once both ends are on the new root.

## 10. The relay swap — LAST (staged `!` lines, operator-run on fsn1)

agora reads `root_pub` at start, so the swap is a restart, and it fails
HARD on a boot snapshot that does not verify (B4 §9). Stage the new files
with a digest file written on the Mac, check them against it on fsn1, then
install both in one restart:

`C`, `R` and `S` are read on the Mac from §3.6's records and `E2` from §7's
record, so none is typed here:

```sh
C=$(sed -n 's/^ExecStart=.*[[:space:]]--config[[:space:]][[:space:]]*\([^[:space:]]*\).*$/\1/p' ~/reroot-evidence/fsn1-agora-unit.txt)
R=$(sed -n 's/^root_pub *= *"\(\/[^"]*\)"$/\1/p' ~/reroot-evidence/fsn1-agora-paths.txt)
S=$(sed -n 's/^boot_snapshot *= *"\(\/[^"]*\)"$/\1/p' ~/reroot-evidence/fsn1-agora-paths.txt)
E2=$(cat ~/reroot-evidence/E2.txt)
printf 'C=%s\nR=%s\nS=%s\nE2=%s\n' "$C" "$R" "$S" "$E2"
```

EXPECT one config path and the two absolute paths §3.6 showed, each made of
letters, digits, `.`, `_`, `-` and `/` only, and `E2` (§7's new epoch)
digits only. An empty `C` means §3.6's unit record is missing or has no
`--config <path>` on `ExecStart`; an empty `R` or `S`, that §3.6's paths
record is missing (a refused §3.6 leaves none) or not in the expected form
(`key = "/absolute/path"`); an empty `E2`, that §7's record (`E2.txt`) is
missing or empty. The chain below refuses each, and any other character: stop
and ask.

```sh
[ -n "$C" ] && [ -n "$R" ] && [ -n "$S" ] && [ -n "$E2" ] \
&& ! printf '%s\n' "$C" "$R" "$S" | grep -qvE '^/[A-Za-z0-9._/-]+$' \
&& ! printf '%s\n' "$E2" | grep -qvE '^[0-9]+$' \
&& [ "$(printf '%s\n' "$C" | wc -l)" -eq 1 ] && [ "$(printf '%s\n' "$E2" | wc -l)" -eq 1 ] \
&& "$SPIKE/examples/verify_snapshot" ~/reroot-evidence/snapshot-$E2.bin <new root-pub.sec1> production \
  | jq -e --argjson e "$E2" --argjson g "$(jq -er .epoch ~/reroot-evidence/verify-genesis.json)" \
      '.verified == true and .epoch == $e and $e > $g' > /dev/null \
&& [ "$(wc -l < ~/reroot-evidence/fsn1-agora-paths.txt)" -eq 2 ] \
&& ssh root@<fsn1> 'systemctl cat proxenos-agora' | diff ~/reroot-evidence/fsn1-agora-unit.txt - \
&& ssh root@<fsn1> 'grep -E "^(root_pub|boot_snapshot) *=" "'"$C"'"' \
  | diff ~/reroot-evidence/fsn1-agora-paths.txt - \
&& ssh root@<fsn1> 'mkdir -p -m 0700 /root/reroot-new' \
&& DR=$(shasum -a 256 <new root-pub.sec1> | cut -d' ' -f1) \
&& DS=$(shasum -a 256 ~/reroot-evidence/snapshot-$E2.bin | cut -d' ' -f1) \
&& printf '%s  /root/reroot-new/root-pub.sec1\n%s  /root/reroot-new/snapshot-%s.bin\n' \
  "$DR" "$DS" "$E2" > ~/reroot-evidence/fsn1-sha256.txt \
&& printf '%s  %s\n%s  %s\n' "$DR" "$R" "$DS" "$S" > ~/reroot-evidence/fsn1-installed-sha256.txt \
&& scp <new root-pub.sec1> ~/reroot-evidence/snapshot-$E2.bin ~/reroot-evidence/fsn1-sha256.txt \
  ~/reroot-evidence/fsn1-installed-sha256.txt root@<fsn1>:/root/reroot-new/ \
&& ssh root@<fsn1> 'sha256sum -c --strict /root/reroot-new/fsn1-sha256.txt && \
  install -o proxenos -g proxenos -m 0600 /root/reroot-new/root-pub.sec1 "'"$R"'" && \
  install -o proxenos -g proxenos -m 0600 "/root/reroot-new/snapshot-'"$E2"'.bin" "'"$S"'" && \
  sha256sum -c --strict /root/reroot-new/fsn1-installed-sha256.txt && \
  systemctl restart proxenos-agora'
```

EXPECT `boot-seeded slot loaded (hosted) members=N epoch=$E2
policy=Production`, the relay and coordinator up, and every new-root seat
re-admitted as a member of the boot slot (rehearsed, §15 step 10). The chain
stops at its first failure. The first links refuse an empty or multi-line
`C`, an empty `R` or `S`, a `C`, `R` or `S` with any character other than
letters, digits, `.`, `_`, `-` and `/`, an `E2` that is not one line of
digits, a `snapshot-$E2.bin` that does not verify under the new root at
exactly `$E2`, above the genesis epoch (the old root's snapshot, or the
genesis, by a slipped digit), and a path record that is not exactly two
lines, then diff the live unit and the live config's two path lines against
§3.6's records, so a unit or config that moved since §3.6 stops the chain
before fsn1 is touched. The three paths and the snapshot's name are
double-quoted in the remote commands as well. `R` and `S` come from that
same record, so the installs and the read-back use the paths the config
names. A mistyped or unreadable file on the Mac stops it at `scp`, before
fsn1 is touched. On fsn1, `sha256sum -c --strict` runs before the first
`install`, so a wrong or partial file, or a malformed digest line, stops it
before anything is overwritten. (Checked 2026-10-29 by running this block as
written under bash and zsh, with `ssh`, `scp`, `install` and `systemctl` as
local stand-ins and macOS's `sha256sum`; GNU's on fsn1 is assumed to behave
the same until its first run on a relay, W2's, §15. Re-checked 2026-11-06
after the path change, the same way, with `sha256sum` also a stand-in: a
config that moved since §3.6 stopped at the diff, a record with a
single-quoted or relative path (no `R` or `S`), an empty `C`, a duplicated
path line, a unit that changed since §3.6, a `$`, `;` or space in `C` or
`R` at the first links, a corrupted staged file before any overwrite, and
wrong bytes at the installed paths at the read-back, with no restart, though
the files at those paths were already overwritten. Re-checked 2026-11-06 for
`E2` in two later stand-in rounds, under bash and zsh: with the `E2` guard,
an empty, two-line or non-digit `E2` (a space, a `;`, letters) stopped at the
first links, fsn1 untouched, where the block without it, given `E2='3 2'`,
installed the new root under zsh and failed the snapshot install with no
restart (a partial overwrite; bash stopped at `scp`); with the verify link,
run as `verify_snapshot … allow-dev-software` because the stand-in roots are
software-custody (this block says `production`), an `E2` naming the old
root's snapshot or the genesis stopped at the first links, fsn1 untouched,
where the block without it installed the new root beside the old root's
snapshot and restarted, in both shells.) There is no exit back to the old
root (§13): recovery goes forward on the new root (operator, 2026-10-29).

If the read-back fails: don't restart or reload. Re-run the two installs from
/root/reroot-new/ and the read-back; the restart waits until it passes. Agora
keeps serving the old root from memory meanwhile, but an unplanned restart
would boot on the bad files.

After the relay's restart each seat dropped its coordinator connection about
30 s later and reconnected within about 1.2 s (W2, all three seats, once
each; two on proxd 0.31.0, one on 0.27.2, which also logged three
relay-connection WARN lines at the restart itself). Expected once per seat.

## 11. Validation (B4 §10) and the phone backup

- **pub:** `coord-publish` fetch-probe with pub's keys against fsn1 → `fetch
  newer epoch=$E2 verified=true` under the new root.
- Tag 98 on two vantages: N new uuids, `installed_epoch: $E2`, peers
  converging; one live offload draft completes. Members missing on one
  vantage only may mean THAT vantage's clock runs more than a day behind
  the phone's, not a failed switch: the new build signs 90-day certs with
  one `not_after`, and such a seat drops them, with no cause on tag 98
  (`owed/release-readiness/t8/01`). Check the vantage seat's log for
  `snapshot cert dropped: verification failed`
  (`behind_signer_at_least_secs`) and fix its clock; it heals on its own.
  A relay's agora member reads presence `gone` on tag 98 while the seat's
  coordinator connection to it is up: presence comes only from
  presence-kind connections, and agora holds none (seen on the test mesh
  and on production, 2026-11-11). Read the coordinator's `connected`, not
  agora's presence.
- Selfhost `lkg` is untouched by this runbook (no binary changed).
- **D+1:** read each seat's `tier_expiry` after its last restart of the
  sitting and record it, with the daemon's start time, as the
  before-figure. A seat fetches a voucher at start and then every
  `[entitlement] refresh_secs` (default 86400), so its next scheduled
  refresh is due about a day after the mint that figure implies. After
  that, tag 98 shows `tier_expiry` moved to about a day past the
  before-figure: the new root's comp row renewing, unattended (W2 read it
  on all three seats, §15). A read before the refresh is due shows the
  same figure and proves nothing. The read counts only from the same
  daemon process as the before-figure; read it per platform. Linux: the
  unit's `ActiveEnterTimestamp` (`systemctl --user show <unit> -p MainPID
  -p ActiveEnterTimestamp`). macOS: the process's start time; in the
  selfhost layout the daemon runs as `selfhost/bin/current`, so a match
  on `proxd` finds nothing (`ps -axo pid,lstart,etime,comm | grep
  "[s]elfhost/bin/current"`; `lstart` is local time). Windows: the proxd
  whose path is under the seat's `bin\`, so a second `proxd.exe` on the
  box is told apart (`Get-Process proxd | Where-Object { $_.Path -like
  "<seat>\bin\*" } | Select-Object Id, StartTime, Path`; `StartTime` is
  local time). Do not restart a seat to force a
  mint: that shows the root mints, which §8 showed, not that the
  scheduled renewal fires. A seat whose figure did not move is read for a
  refusal or an unreachable service first.
- **Phone backup NOW**, on the new app's baseline at `$E2` (B4 §11: restore
  only from a backup at the current epoch). A backup does not save the root
  itself: in the drill of 2026-09-30
  (`docs/prds/gortyn/results/restore-drill-0069.md`) a restored root could
  not sign.

## 12. W3's mint cutoff, then W4's measured retirement

The cutoff is a D+1 step, never the day of the switch: §11 has not passed
until its D+1 read shows `tier_expiry` moving on every seat, and the
removal is one-way. Then:

1. **Stop old-root minting** on the entitlement box: list the comp rows,
   `comp remove <OLD_HASH>` (`!` line), and list them again (the new
   root's row stays), then confirm no other active entitlement mints for
   it — a `/v1/voucher` request with the old root's SEC1 key answers 404
   `unknown_root` or 403 `subscription_inactive`, never 200, while the new
   root's still answers 200 (rehearsed on loopback, §15 step 11: 404; and
   on W2's beta service: 404). Send no old-root request before the
   removal: a 200 there mints a fresh old-root voucher and moves the
   horizon.
2. **Record** the cutoff = the removal time plus the longest in-flight
   request. The service gives a request's content 30 seconds and the request
   as a whole no limit, so bound it from the service's log where the build
   allows. A build from before
   `future/0189`'s fix (production, until `future/0325`'s redeploy) names the
   root on each mint line: read on the box, count and time only, the time of
   the last old-root mint and that none follows the removal, with the new
   root's mint count as the control, and record that time. A build that
   carries the fix (the beta ring) names no root on its mint line, so its log
   cannot date the last old-root mint: record the bound as unmeasured, not as
   a number (W2 did, §15). The voucher horizon = the last old-root mint (or,
   where that is unmeasured, the cutoff) + the voucher validity: 7 days, a
   constant in the service, not config (clamped to the subscription's period
   end + 48 h, which a comp row's `until` does not reach). And the relay's
   live connection grace and sweep settings (`[relay.entitlement]`, 1 day of
   grace by default) — read them from the live config (§3.6), not from these
   defaults.
3. **Delete the old personal-team app and each seat's kit** (W3's close,
   after steps 1 and 2; the kit is §3 step 5's directory). One-way; nothing
   after §10 needs them (operator, 2026-10-29).
4. **W4** waits past the horizon PLUS the grace and one completed sweep,
   then confirms no old-root admission or connection survives. Only then:
   retire the identity map and notes (keep the redacted ceremony record).
   The personal Developer ID stays unrevoked until RELEASE.

## 13. Rollback (inside the sitting, before §10's relay swap)

Rollback is allowed only inside the W3 sitting and before §10's relay swap
begins (its first `install` on fsn1); from then on, a failure is fixed
forward on the new root (operator, 2026-10-29).

- **Per seat, reverse order:** stop with the service verb →
  `seat-restore.sh --state-dir <state> --kit <kit>` (Windows: `-Mode
  Restore`) → start → verify the old-root paths (tag 98 at the old epoch,
  the old uuids, the old pins). The restore returns every file the kit's
  manifest names to its captured bytes and path — config, root, snapshot, the
  old signed grant set at its recorded `set_path`, host pins, the enrollment
  directory, every `--ref` — puts back the newest OLD-root voucher (the one the
  switch moved aside), and moves the new root's files aside, never deleting them.
  Rehearsed on loopback (§15 steps 6 and 9).
  Not rehearsed, and by hand: the restore does not put back the seat's kept
  member list. If the kit holds `mesh/snapshot.kept.bin`, copy it over the live
  one while the seat is stopped (Windows: copy, do not move). The live one is the
  new root's; without this the seat starts on the kit's `snapshot.bin`, which
  can be older.
  The same goes for the seat's kept grant set: if the kit holds
  `mesh/grant-set.kept.bin`, copy it over the live one in the same way; without
  this the live one, the new root's, is ignored with a WARN, and the seat starts
  on the kit's grant set at its recorded `set_path`, which can be older.
- **Then the `state.db` references:** re-arm and re-register under the OLD
  uuids, revoke the new-uuid ones.
- **The new phone root never rolls back.** Its epochs stand; a later W3
  retry composes from the new app's baseline (`--existing`, a normal diff).
  The old app still holds the old root at its last epoch; its next ceremony
  signs the epoch after.
- **If the old app was deleted** (H3's one-way path), there is no restore:
  recovery goes forward on the new root (README §Rulings 2026-10-11).

## 14. Fallback — the same-root certs-only re-mint

If W3 cannot start by D − 8, for any reason, re-mint on the OLD root by
D − 7 (the owed-by; README §Dating holds the current dates) with
the old app (30-day certs: 0130's change bites only when a phone on the new
build signs).

**STOP if §3.2 recorded any `revoked_device_uuids`.** This command passes
every `members[]` uuid as `--existing`, and `members[]` still holds revoked
certs (§3.2), so the composer refuses the request; one built before owed
t9/35 was fixed would take the revoked device into it. Check first:
`jq -e '.revoked_device_uuids | arrays | length' ~/reroot-evidence/dump-old.json`
— EXPECT `0`; any other answer, or no answer: stop and ask.

```sh
"$SPIKE/mesh-root" compose-request --installed <installed snapshot.bin> \
  $(jq -r '.members[].device_uuid' ~/reroot-evidence/dump-old.json | sed 's/^/--existing /') \
  --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' --grants-none \
  --out ~/reroot-evidence/remint-request.json
```

Import on the OLD app; EXPECT "Membership and relay ceiling unchanged — a
re-mint refreshing validity windows". Distribute B4-style (copy beside +
`mv`; fsn1's boot file by `systemctl reload`). W3 moves to the next cycle. A
W3 that fails before §10 rolls back (§13) and then takes this re-mint; after
§10, failures are fixed forward on the new root.

## 15. The rehearsals

**Loopback** (`tools/reroot/rehearse-loopback.sh`, any Mac with the
workspace built; no live seat, no network beyond 127.0.0.1). Two roots: A
from `provision`, B signed from A's installed snapshot by `compose-request
--new-root` and `provision --from-request` (the rig's fresh-phone stand-in:
fresh uuids, same keys, epoch 1). Its steps, each asserted:

1. root A; 2. entitlementd (A comp'd) and agora booted on A; 3. seats 1–2
admitted to slot A, seat 3 on A's snapshot; 4. the genesis verifies under B
only, `--transition` is refused at the floor, the identity map joins all
members; 5. `comp add` B before any seat moves; 6. seat 3 switched with the
kit reports B's epoch and its new uuid, the pin follows the new uuid, and
the kit's restore brings back the A uuid and pin; 7. seat 1 switched
(voucher cleared) opens B's slot from its voucher while agora's configured
slot is still A; 8. seat 2 switched but keeping its A voucher: it withheld
that voucher at its first bind (R4b), and with the entitlement service
unreachable agora denied it `missing voucher`, it was admitted in neither
slot, and the voucher was removed (8a); with it put back, B comp'd and the
service reachable, it withheld it again and was admitted in slot B, and
the re-planted A voucher left its cache (removed or replaced) (8b) —
see §8.3; 9. seat 1 restored with its kit is seated in A, then moves forward
again; 10. agora's swap to B's root and boot snapshot seats both as members
of the boot slot B; 11. `comp remove` A: A's voucher request answers 404,
B's 200.

Steps 12 to 14 rehearse something else, an issuer key change, which is no
part of a re-root: a second entitlementd with its own key takes the first
one's place, agora restarts with only the new key pinned, both seats come
back by themselves, and the old issuer's voucher admits nobody. `--slow` adds
a seat whose first forced refresh still reaches the old service. A seat that
has fetched another voucher from the old service since it last bound its relay,
as each does at its start, can need 10 minutes more: at the first refusal it
binds again at once with that saved voucher, and it binds again at most once in
10 minutes. That is read from the code, and no step asserts it. The steps
rehearse the hard cut (`docs/future/0325`, step 4), with the old key unpinned
at once, and not the rotation of `docs/architecture/invariants.md`: pin both
keys, rotate the mint, unpin the old one.

**Its limits, from the tree:** a plain-HTTP relay can never enter a signed
relay ceiling (mint requires https), and at installed epoch > 0 an empty
ceiling is LAN-only and keeps the voucher fetch dormant. So the relay half
runs its seats in the bootstrap window (the rig moves the switched-in
snapshot aside — a step the house never takes) and the identity half runs
relay-less. It proves the agora and seat halves; the simulator suite's
`ReRootGenesis` proves the phone half (a fresh phone signs the `--new-root`
shape as epoch 1, refuses the `--transition` shape at installed epoch 29,
then signs epoch 2 / grant seq 1 over the new uuids). Neither replaces W2.

**W2 — the test mesh** (README §W2 step 4): this runbook's W2 profile, end
to end, with the beta relay in the ceremony's relay set: the new-root
composer path, both signings, the kits on frigg, fulla and saga, the
rollback on one seat, and the beta relay's swap last, §10's digest check
included (its first run on a relay). It answers
`future/0067` (the rollback drill on a dedicated testing fleet).

*As run, 2026-11-11 and 12:* the switch and the relay swap on 11-11; the
D+1 read on 11-12 after each seat's refresh was due, each `tier_expiry`
one day past its before-figure on the same process: frigg (Linux)
2026-11-18T21:56:18Z → 2026-11-19T21:56:18Z, unit active since
2026-11-11T21:56:13Z; fulla (macOS) 2026-11-18T21:54:01Z →
2026-11-19T21:54:01Z, pid 4207 started 2026-11-11T21:53:54Z; saga
(Windows) 2026-11-18T22:01:29Z → 2026-11-19T22:01:30Z, pid 4076 started
2026-11-11T22:01:23Z. §12 on 11-12: the old test root's comp row was
removed at 22:31:35Z; the old root's voucher request then answered 404 and
the new root's 200; the in-flight bound unmeasured (the beta's mint line
names no root). The rollback (§13) on 11-11: one macOS seat went back to the
old root and then forward again; both passed. Not covered: an older program
version on a seat, and the relay's rollback (`future/0067`).
