# The iPad-rooted test mesh (frigg · fulla · saga)

A mesh for test infrastructure, kept apart from the personal (production) mesh.
Its root is the Proxenos Root app on a spare iPad, and it has one seat per
platform:

- **frigg**: Linux, ucore;
- **fulla**: macOS;
- **saga**: Windows.

A throwaway root makes destructive work cheap. A restore drill, an erase or a
full re-pair costs the personal mesh nothing. Stood up 2026-09-30 for the
`docs/future/0069` restore drill.

## Topology

- **The beta ring's relay and coordinator (since W2, 2026-11-11).** The
  signed relay set names the beta relay `usw1-1`
  (`usw1-1.relay.beta.proxenos.systems`), and agora-beta, a member, is the
  coordinator; the seats carry `docs/beta/seat-config.toml`'s tables with
  agora-beta's endpoint id. The root is the LLM Root Beta app on the same
  iPad (development-signed), re-rooted in W2's rehearsal. Each seat still
  sets `lan_discovery = true` and finds LAN peers over mDNS. Before W2 the
  mesh was LAN-only (`--lan-only`, an empty relay set, no coordinator).
- **Static peers.** Dial targets come only from `[[mesh.peers]]` and a
  coordinator's directory, and mDNS resolves addresses for a dial that
  something else starts. The seats keep naming each peer by `endpoint_id`
  (no `relay_url`, no `direct_hints`) from the LAN-only days; without a
  coordinator they would be the only dial targets.
- **Admin access is LAN ssh on :22, by FQDN,** not the mesh: a re-pair takes
  the whole mesh down, so the mesh is never the admin path.
- **frigg enforces grants and serves ssh; the others don't.** frigg sets
  `serve_ssh = true` and `[grants] enforce = "on"`, and keeps them: it is a
  standing grant-admission check (operator, W2). The grant set carries one
  record, `test-ssh-frigg-from-saga-r1`: saga may ssh to frigg over the mesh,
  until 2027-02-09. saga's key on frigg is restricted to one forced command
  that prints a fixed word, and stays so. fulla and saga set
  `serve_ssh = false` and `[grants] enforce = "off"`.
- **Firewalls admit the peers explicitly.** iroh picks a random UDP port, and
  on the personal mesh the relay hole-punched around the host firewalls.
  - frigg's firewalld admits `mdns` plus UDP from the other seats' addresses.
  - saga's inbound rule is scoped to `proxd.exe`: UDP, Private profile, from
    the other seats' addresses only.
  - A new LAN seat needs its address added to both.

## Tools

- **The composer and verifiers** live in the spike workspace:
  `cd spikes/iroh-mesh && cargo build`, then `target/debug/mesh-root` and
  `target/debug/examples/{verify_snapshot,dump_members,verify_grant_set}`.
- **The app** is built and installed from the Mac with Xcode, targeting the
  iPad by UDID:
  1. `ios/mesh-cert-ffi/build-ios.sh`. Set
     `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` if
     `xcode-select` points at the command-line tools. Without cargo-about it
     refuses unless `PROXENOS_ALLOW_NO_LICENCES=1`, which a test-mesh build
     may set: it never leaves the PBC.
  2. `xcodebuild -project ios/ProxenosRoot/ProxenosRoot.xcodeproj -scheme
     ProxenosRoot -destination id=<udid> -allowProvisioningUpdates build`.
  3. `xcrun devicectl device install app --device <udid> <.app>`.

  Build from a sha you record. After a restore or a re-pair, the root under
  test must be the only variable.

## Setup, as run

1. **The root.**
   - Set the iPad's passcode **before** Create root. The restore witness is a
     passcode-class keychain item, so records saved without a passcode have no
     witness.
   - Install the app and Create root.
   - Record the fingerprint that "Show root key QR + fingerprint" displays.
     Compare it with the first 16 hex characters of `shasum -a 256
     root-pub.sec1` once the file reaches the Mac.
2. **Seat keys.** `mesh-root compose-request --installed <any snapshot> --new
   <petname> --mint <petname>… --artifacts <dir>` writes each seat's `endpoint-id`,
   `secret`, `capability.key` and `capability.pub` into `<dir>`. Only the key
   files are used; the request is thrown away.
3. **Genesis is hand-built.** The composer needs `--installed`, and a new mesh
   has no installed snapshot. (`--new-root`, in the re-pair steps below,
   composes a first request from the snapshot of a mesh that exists.) The
   genesis request is therefore a hand-written v5 JSON:
   - `version: 5`, a fresh `ceremony_id`, `installed_epoch: 0`, and
     `existing: []`;
   - `new: [{endpoint_id, capability_pubkey, proposed_petname}]`, one per seat;
   - `relays: []` and `grants: {"op": "none"}`.

   Genesis can't carry grants, because a grant must name an `existing` seat.
   The first grant set comes at epoch 2 or later.

   LLM Root Beta refuses this file from the build on that can add the managed
   relay: see step 3 of the re-pair steps below.
4. **Sign on the iPad.**
   - AirDrop the request over, then **Import**.
   - Check the review: the baseline epoch, one "Add machine" row per seat,
     LAN-only, and the grant plane untouched.
   - Sign with Touch ID, then **Share** the epoch's files back.
   - Verify on the Mac with `verify_snapshot <snapshot> <root-pub.sec1>`
     before anything is installed.
5. **Cut a seat over:**
   1. stop proxd;
   2. copy `state/mesh` (and `config.toml`) aside, and **never delete them**;
   3. install `transport.key`, `capability.key`, `capability.pub`,
      `root-pub.sec1` and `snapshot.bin` into `state/mesh`. After copying,
      check that proxd's account can read them: a snapshot or grant set
      that is there but unreadable refuses the next start, and at a poll it
      is not installed (a grant set appends
      `grant.set_rejected{read_failed}`);
   4. apply the config deltas: `relay_urls = []`, `lan_discovery = true`,
      `serve_ssh = false`, no `[[mesh.coordinators]]`, `[grants] enforce =
      "off"`, and the `[[mesh.peers]]` entries;
   5. start proxd.

   Copying a seat's **private** keys to it is operator-run.
6. **saga is a hand-built Windows seat** (there's no selfhost path on Windows):
   - Seat directory `C:\Users\proxenos\proxenos-seat\`, holding a `proxd`
     Windows bundle in `bin\` plus `state\`, `proxd.log` and the
     `run-seat.ps1` / `stop-seat.ps1` scripts.
   - Scheduled task `proxenos-seat`: S4U, at startup, unelevated, no execution
     time limit, and running on battery.
   - The runner loop restarts proxd 10 s after any exit. It sets
     `PROXENOS_SKIP_BACKEND_DOCTOR=1`, because S4U has no DPAPI.
   - Drive it with [`win-pwsh`](README.md#win-pwsh--run-powershell-on-a-windows-fleet-box-mjolnir)
     (`--host saga`).
   - saga is also the `windows` CI runner. The seat passed the lane's kill
     criterion when it was stood up; if it ever hurts the lane, stopping the
     task is the whole rollback.

## Maintenance

- **Re-sign before the certs lapse, or the test mesh goes dark.** Every
  ceremony re-mints every cert: at +30 days from an iPad build before
  `future/0130`'s 2026-10-11 change, +90 days from one after it (the W2
  root's certs run to 2027-02-09T21:46:12Z). A cert lapse darkens the test
  mesh and harms nothing outside it.
- **frigg's grants run out separately, and a certs-only ceremony renews
  neither date.** The test record `test-ssh-frigg-from-saga-r1` ends
  2027-02-09T00:00:00Z; after it, saga's dial is refused at frigg. And the
  installed grant set goes stale 90 days after it was signed
  (2027-02-09T21:46:12Z for the W2 set; `[grants] max_set_staleness_secs`,
  default 90 days, or the set's own refresh interval if shorter); after
  that, under `enforce = "on"`, every new operation at frigg is refused. Only
  a ceremony that carries a renewed grant manifest (`--grants`) moves either.
- A certs-only ceremony keeps the relay set and leaves the grant plane
  untouched (`--grants-none` composes the grants-untouched op,
  `{"op":"none"}`, `spikes/iroh-mesh/src/bin/mesh_root.rs`):
  ```sh
  mesh-root compose-request --installed <installed snapshot> \
    --existing <uuid> … --relay 'usw1-1=https://usw1-1.relay.beta.proxenos.systems|us-west' \
    --grants-none --out request.json
  ```
  Read the installed snapshot's uuids with `dump_members`.
- **Install without a restart.** Copy the new file beside the old one, then
  `mv` it into place; the seat's poll picks it up. After copying, check
  that proxd's account can read the file: a snapshot or grant set that is
  there but unreadable is not installed at the poll (a grant set appends
  `grant.set_rejected{read_failed}`, or on Windows
  `grant.set_rejected{custody_refused}` when the file or `mesh` is owned
  by, or grants, another account) and refuses the next start. `fleet status`
  (`test-client --state-dir <state> fleet status`) is the trusted source for a
  seat's installed epoch. A seat's installed grant seq is in its
  `grant_set_installed` log line.
- **Except on a seat whose certificates had lapsed before the install:
  restart proxd after it.** A seat that started after the lapse has an
  empty membership (its `mesh_started` line reads `members=0`); one on
  0.28.0 took a fresh epoch by hot install and stayed unreachable from both
  peers until it was restarted. The precaution stands until
  `owed/release-readiness/t13/84`'s measurement.
- **Test grant ids carry a `test-` prefix.** `grant_use_ledger` is keyed by
  id, and a test id must never collide with a production one.
- **The grant-set aging WARN fires on every fresh install** while the certs
  are 30-day ones: they sit below half of the grant staleness ceiling. With
  90-day certs it fires from day 45 (`future/0116`).
- **Don't open the Subscription pane on the iPad.** It binds to the device's
  root.

## Re-pair after the iPad is lost or erased (ADR 0014)

A backup does not bring the root back. On iPadOS 27, Finder's **Restore
Backup** erases the device before it restores, and the restored Secure Enclave
key is then unusable (observed 2026-09-30; `docs/future/0069`):
- the app still reads "Secure Enclave root ready", because that label checks
  only that the key's keychain entry exists;
- **Sign** fails with a CryptoTokenKit "unable to sign digest" error.

The app has no root reset, so the recovery is a new root plus the same seat
keys:

1. **The iPad.**
   - Settings → General → Transfer or Reset → Erase All Content and Settings.
   - Set it up as NEW: choose **Don't Transfer Apps & Data**, and decline any
     iCloud or Mac restore.
   - Set the passcode, then Touch ID.
   - Tap Trust on the Mac prompt, and turn on **Developer Mode**. An erase
     turns it off, and its switch appears only after Xcode has tried to use
     the device.
2. **The app.** Reinstall from the recorded sha and Create root. Record the
   new fingerprint.
3. **Genesis for the new root,** composed from the seats' installed snapshot:
   `mesh-root compose-request --installed <snapshot.bin> --new-root
   --lan-only --grants-none --out <file>`. It carries every member's keys
   verbatim at `installed_epoch: 0` and prints the OLD root's fingerprint:
   import it on the new root only. The phone allocates **new device uuids**
   for the same keys (ADR 0030). (Until 2026-10-11 this genesis was
   hand-built as in setup step 3; the house procedure is
   [`docs/prds/release-readiness/reroot-runbook.md`](../../docs/prds/release-readiness/reroot-runbook.md).)

   **LLM Root Beta refuses this file** from the build on that can add the
   managed relay, because the file adds machines. On such a build, make the new
   mesh on the iPad: first **Add the managed relay**, then **Add a machine** for
   each seat, with what `proxd identity` prints there. The seats keep their
   keys. Each signing makes a new list, and the seats need the newest one:
   step 6 then shows its epoch, not 1. The relay lets a new root's machines in
   only with a comp grant for that root
   ([`docs/beta/operator-runbook.md`](../../docs/beta/operator-runbook.md), A9).
4. **Sign, share, and verify** with `verify_snapshot`.
5. **On each seat:**
   1. stop proxd;
   2. copy `state/mesh` aside as `mesh.<old-root>-<ts>`;
   3. move `grant-set.bin` aside, because it's signed by the old root;
   4. **copy** the new `root-pub.sec1` and `snapshot.bin` into `state/mesh`
      (`scp`, `cp`, `Copy-Item`). On Windows never move a mesh file in from
      elsewhere on the same volume: a copy takes `mesh`'s inherited entries,
      but a move keeps the DACL the file had (a file from `Downloads` carries
      a `BUILTIN\Administrators` entry). proxd refuses a root, snapshot or
      grant set, or a `mesh` directory, granting anyone but the seat's account
      and SYSTEM. At startup it refuses to start. At a later poll it keeps the
      installed snapshot or grant set and WARNs (a grant set also appends
      `grant.set_rejected{custody_refused}`), so the new one, a revocation
      included, does not take effect until the file is fixed. After
      copying, check that proxd's account can read them: a snapshot or
      grant set that is there but unreadable refuses the next start, and at
      a poll it is not installed (a grant set appends
      `grant.set_rejected{read_failed}`);
   5. start proxd.

   The seat keys and configs are reused, so the `[[mesh.peers]]` entries
   stay valid unchanged. proxd persists no root. It keeps the newest member
   list and the newest grant set it installed (`mesh/snapshot.kept.bin`,
   `mesh/grant-set.kept.bin`): one of another root is ignored with a WARN, so
   a root switch works in place across a restart, but under the same root an
   older `snapshot.bin` or an older grant set put back is not used.
   - On saga, after copying files in, run `icacls
     C:\Users\proxenos\proxenos-seat /setowner SAGA\proxenos /T /C /Q`.
     Files copied over ssh land owned by Administrators, and proxd refuses keys
     it doesn't own. An Administrators owner is admitted on the root, snapshot
     and grant set; the keys need the account.
   - Then check, read-only, `icacls C:\Users\proxenos\proxenos-seat\state\mesh
     /T`. Every line names only `NT AUTHORITY\SYSTEM` and `SAGA\proxenos`, and
     the copied files' entries are inherited, `(I)`. Any other principal is a
     file that was moved in: copy it in again, or reset it to inherit `mesh`'s
     entries with `icacls <file> /reset`.
   - Then `Start-ScheduledTask proxenos-seat`.
6. **Done** when every seat's `fleet status` shows the new root's epoch 1 and
   every peer `direct`. Grants restart at seq 1 in a later ceremony. Measured
   on 2026-09-30: under half an hour, from the Sign failure to all seats
   direct.

## Moving a seat back to the personal mesh

Enroll it **as new**, from a ceremony on the production phone: `--new
<petname> --adopt <petname> --artifacts <dir>` against the installed production
snapshot, with the seat's CURRENT keys in `<dir>` (copy them there first:
`--adopt` refuses if any is missing, and never mints one the seat doesn't hold). Then
install the production `root-pub.sec1` and snapshot, and restore the
production `[mesh]` config (relays, coordinator, `serve_ssh`).

Don't restore the retained `mesh.prod-*` directory. The seat's old production
uuid was tombstoned when it left, and a `device_uuid` is never re-enrolled
(ADR 0030).

## Traps

- **zsh reads `"$host:path"` as a history modifier** when the text after the
  colon starts with a modifier letter (`t`, `h`, `r`, `e`, …).
  `scp x "$h:tm-stage/"` sends to the wrong place; write `"${h}:tm-stage/"`.
- **`build-ios.sh` builds `--locked`.** A stale `ios/mesh-cert-ffi/Cargo.lock`
  refuses the build instead of being restamped; on main it is always current
  (`scripts/check-lockfiles.sh`), so a refusal means the checkout is not main.
- **The first launch of a fresh install can refuse** with "Developer App
  Certificate is not trusted". Trust the developer under Settings → General →
  VPN & Device Management, or delete and reinstall.
- **iPad screenshots vanish with an erase or restore.** AirDrop each one to
  the Mac as soon as it's taken.
- **fulla is on Wi-Fi.** mDNS crosses between Wi-Fi and wired, and its paths
  run slower than the wired pairs.
