# PRD: the join ceremony (a phone-driven add of a machine)

> **Status:** DRAFT, BOTH PARTS, WITH THE TWO PLANS (design, 2026-11-13; plan 1 rewritten
> 2026-11-14; the operator's picks on plan 1 and the base folded 2026-11-15; plan 2
> rewritten 2026-11-17 after the relay builder's first run). **Released
> to build:** the host spike, J1 (`‹cf: ruling id›`), which has
> run, and the base part of the seat's join step (`‹cf: ruling id›`), which writes no
> settings and submits nothing. **Approved by name** on 2026-11-15, at
> `e1196670d62294a0c7a47da3db831df736bb1b84` (`‹cf: ruling ids›`): the base contract's
> wording and plan 1's. **Approved as behaviour** on 2026-11-17 (`‹cf: ruling ids›`):
> plan 2, its exact lines subject to the arbiter's line check. No other rule change in this
> file is approved. **Plan 1** (the
> join's own settings file) is the text a direction of 2026-11-14 asked for in place of
> its first form. The operator picked every choice in it and in the base on 2026-11-15.
> **Plan 2** (the relay door) was rewritten to the relay builder's first run (R2, merged as
> #857) and the operator's picks after it, and approved as behaviour on 2026-11-17 from
> the plain words given with each normative text; still open in it: rule 8, choice 5, the
> per-source cap's default and absent key, and the debug lines' destination and retention
> (§Three plans, 2; §The operator's answers). The onboarding hold no longer waits for the
> door (§Size). Written by
> the rr-join-ceremony-design session (Fable 5.2); the two plans and the fold of the spike's
> findings by the rr-join-p1 session (Fable 5.2; its later returns on Opus 5.5). Part 1 is
> the trust and transfer model;
> Part 2 is the add itself: the screens, grants, the never-installed signing, three plans the
> operator asked for, the size by path and the session plan. The arbiter read both parts and
> the operator answered both sets of questions the same day (§The operator's answers). No
> product code exists.
> **The cross-model review** of the two plans and the trust model (`‹cf: ruling id›`)
> returned BLOCK on 2026-11-13: seven blocking findings and nine non-blocking. By the
> operator's ruling (`‹cf: ruling id›`) the reviewer (GPT-6 Astra) wrote the fixes into this
> text, and the rr-join-p1 session read them against the rulings and the code, corrected
> them and restated the sizes. The reviewer's second, narrower read said BLOCK again, on
> two sentences; it wrote the corrections itself, and they were committed unchanged at
> `a56c544ae631a3412c6e8ec1e96bcc3950b2ca83`. The arbiter then declared the verdict CLEAR
> at that commit under its own rule, with no further outside read. The operator then
> answered the choices those fixes had opened (§The operator's answers).
> Plan 1 as rewritten after that was read by the same reviewer at
> `5e26e729e5520255bd56602144223b658b10f66c`: BLOCK, six blocking findings and seven
> non-blocking. By the same ruling it wrote the fixes into this text, and the rr-join-p1
> session (Opus 5.5) read them against the rulings and the code, corrected them and
> restated the sizes. The fixes add two choices to the base part of the join step
> (E, exclusion among join, leave and the daemon's start; G, trust destinations and
> install ownership), on which the base part's launch waited, and two to plan 1's
> re-join (F and H). The reviewer's read of that fix, at
> `694fe653e9787420aef9c9f76c2d0974d832b147`, was CLEAR with three non-blocking points,
> folded here. On 2026-11-15 the operator picked every choice in the base and plan 1
> (§The operator's answers): picks among the proposed options, not approval of any
> sentence. H's pick is H2, not the plan's recommended H1. E and G are answered. The
> reviewer's read of that fold was CLEAR, with five non-blocking points folded at
> `e1196670`, the head the operator approved by name. Plan 2's rewrite of 2026-11-17 has
> not been read by the reviewer; one read-only outside round reads it before the operator
> does (§Three plans, 2).
> **The host spike (J1):** `spikes/join-ceremony/RESULTS.md` at
> `ec20d556dfe1be768fd7ddb3ac1699f9f82e02a6` on `spike/join-j1` (a backup branch, not
> merged). It found no contradiction of this plan. Where a line below says **RUN**, the spike
> ran it on one machine over loopback: a demonstration, not a pin. No test of the spike has
> been shown to fail on weakened code.
> **Read at:** `main` `7fb7e168e7947024f1fe5ba64e38dec84a4a2393`, and
> `release-readiness/beta-2` `0b80cedaf5b2139e752667cc10ffdcb026a2c734` for the runbooks and
> the iOS app as built. Line numbers are `main`'s unless a line says `beta-2`. On
> 2026-11-14 `origin/main` was `09a8ab520ccc902b5b55761a3ba7d6ad454cd8ed`; no path the two
> plans cite differs between it and that base (`git diff --stat`).
> **Sibling designs, read only:** phone-compose at `design/phone-compose`
> `5c44927a6345763b3de9d47dd8833f5678fb6b37` (`docs/prds/phone-compose/README.md`) and
> phone-endpoint at `design/root-endpoint` `c8dd7fd1f75c224676bd37a1bd7dea79b33d84a8`
> (`docs/prds/phone-endpoint/README.md`, not greenlit). Both branches are unpushed.
> **Track name:** `join-ceremony`, named by the operator (`‹cf: ruling id›`). No generation
> codename is chosen; those are the operator's (`docs/naming.md`).
> **Rulings this plan rests on:** five of 2026-11-12 (`‹cf: ruling ids›`), seven of 2026-11-13
> (`‹cf: ruling ids›`), the six answers to this plan's first questions (`‹cf: ruling ids›`),
> the answers to its second set (`‹cf: ruling ids›`), those of 2026-11-14 on the two
> plans (`‹cf: ruling ids›`), the picks of 2026-11-15 on plan 1 and the base
> (`‹cf: ruling ids›`), their approval by name the same day (`‹cf: ruling ids›`), and the
> picks of 2026-11-15 after the relay builder's first run (`‹cf: ruling ids›`), all the
> operator's, relayed by the arbiter. None is in the
> repository's ruling
> rows at this file's base, so each id reads `‹cf: ruling id›` until the coordinator fills it
> in; an id already in the ledger at the base is written out. Every ruling
> is paraphrased here.
> **What this plan does not do:** it picks nothing. The operator's directions are targets;
> each rule change or normative step they imply returns to the operator as its own plan with
> a Warrant before any code. It writes no release gate.

## Decision

A person adds a machine to their mesh from the phone that holds the root, without any
private key leaving the machine that owns it and without a composing machine or a spike tool.
The machine makes its own keys and shows its public identity. The phone takes that identity,
the person compares it, names the machine and signs. The phone hands back the root's public
key and the signed snapshot, and installed software on the machine has the person confirm the
root key before it trusts anything. Part 1 fixes what moves in each direction, what each move
has to prove, and which mechanisms are compared for carrying it.

### What the operator ruled (paraphrased; inputs to this plan)

- The join ceremony is its own plan-first track, held by one session (`‹cf: ruling ids›`).
  It owns the phone-driven add from the machine's own key to the machine serving as a member
  (`‹cf: ruling id›`).
- **Footing:** a stance taken during development is an input with its reason, not a
  constraint. The goal is the phone driving the add, ergonomic and secure by default.
- **The machine's key (`‹cf: ruling id›`, a direction):** a new machine makes its own
  capability key and shows its public identity with eight words to compare.
- **How files travel (`‹cf: ruling id›`, a direction):** the system share sheet is the one
  mechanism; both comparisons (the machine's eight words on the phone, the root's
  fingerprint on the new machine) are required steps; the root app registers its file type;
  a camera scan of a machine's identity is weighed; a phone upload to the coordinator is
  sized as its own decision; no iroh sender in the root app.
- **Both carrier shapes are compared (`‹cf: ruling id›`):** the endpoint app as the networked
  carrier, and a nearby transfer straight to a phone. The stated concern is a join that needs
  two apps.
- **The one-app question is answered by this plan (`‹cf: ruling id›`):** default to one app
  that joins machines and manages the root; split only where a named concern cannot be
  addressed in one app. The share-sheet direction does not pre-empt this question.
- **Guarded files (`‹cf: ruling id›`):** every edit to one of the nine ceremony and signing
  files, or to the guard script, goes to the operator by name with its lines and reason.
- **The size is load-bearing (`‹cf: ruling id›`):** outside onboarding waits for phone-compose's
  slice A and for this design's phone-driven add, with no end date until this design has a
  size.

### How a machine joins today (the baseline this replaces)

Assembled from the re-root runbook (`beta-2`, `docs/prds/release-readiness/reroot-runbook.md`
§3 to §8), the beta runbook's add of a relay coordinator (`beta-2`,
`docs/beta/operator-runbook.md` §B3, §B4), the test mesh (`tools/fleet/test-mesh.md` §Setup)
and the sources. No single runbook for adding one seat to a running mesh was found.

| What a person does by hand today | Anchor |
|---|---|
| Builds the composer and the verifiers from the spike workspace; they ship in no download | `test-mesh.md` :38-40; `beta-2` `docs/beta/README.md` :54-57 |
| Makes the machine's keys on a composing machine, or copies the machine's private keys to it. Either way a private key crosses machines | `spikes/iroh-mesh/src/compose_keys.rs` :42-48, :85-91; `test-mesh.md` :65-68, :88, :99; owed t13/83 |
| Composes the request, naming every current member (one left off is removed) | `beta-2` operator-runbook §B3 step 2 |
| Sends the request to the phone, opens the app and picks the file; reviews; signs; sends the signed files back | `test-mesh.md` :79-82; `ContentView.swift` :103, :138-140 |
| Checks the root fingerprint with `shasum`, and the signed files with the spike verifiers | `beta-2` reroot-runbook §4, §6; `RootQR.swift` :13-17 |
| Copies the root key, the snapshot and both key files into the machine's state directory and checks their custody | `test-mesh.md` :85-93; `beta-2` reroot-runbook §8.3 |
| Types the machine's `config.toml`: the mesh table, the coordinator's 64-hex id and relay, the entitlement address | `crates/proxenos-daemon/src/config.rs` :178-262; `beta-2` `docs/beta/seat-config.toml` |
| Gets the new snapshot to the other machines (by file as run; a connected seat can also receive it from its coordinator) | `crates/proxenos-mesh/src/coordinator.rs` :327-358; `test-mesh.md` :124-133 |
| Signs a second ceremony for any grant whose seat is the new machine, and copies the grant set to every seat it concerns | `CeremonyEngine.swift` :374-394; `crates/proxenos-daemon/src/grants/install.rs` :65-82 |
| On a mesh with no relay: adds a peer entry for the new machine to every existing machine's config, and its address to each host firewall | `test-mesh.md` :20-34; `config.rs` :214-217 |

Four facts from that read shape everything below.

1. **No eight-word comparison exists for a new machine today.** The phone's new-machine row
   shows words over the uuid the phone itself just allocated, and 8 hex characters of the
   endpoint id (`ContentView.swift` :572-607). The eight words over the key pair exist in Rust
   and in Swift (`crates/proxenos-mesh-cert/src/lib.rs` :712-728; `DeviceIdentity.swift` :230),
   but the phone shows them only on a key-change row (`ContentView.swift` :535-563), and a seat
   only once it holds a capability key (`crates/proxenos-mesh/src/supervisor.rs` :4773-4784).
   So the required comparison is a build item on both sides, not an existing step made
   mandatory.
2. **A machine cannot state its identity before it holds a root key.** With no mesh table the
   daemon makes no key. With a mesh table and no root key it creates the transport key
   (supervisor :4766), then fails the required root read (:4799), and that failure stops the
   daemon (`crates/proxenos-daemon/src/main.rs` :1915-1917). It never makes a capability key
   (`crates/proxenos-mesh/src/keyfile.rs` :186-203). **RUN** (the spike's row F2), and in
   that state the machine never prints its endpoint id either.
3. **Only the desktop app shows a seat's root fingerprint**
   (`app/src-tauri/src/ceremony.rs` :357; `FleetPane.svelte` :810). The daemon and the test
   client print none (by search, not a full read). A headless machine has `shasum`.
4. **A fresh machine admits nobody.** With no snapshot the membership set is empty and the
   admission hook rejects every peer, on dials too
   (`crates/proxenos-ipc/src/transport.rs`, `after_handshake`; `config.rs` :187-188). A
   fresh machine therefore cannot fetch its first snapshot from a coordinator. **RUN** (the
   spike's cases 1 and 1r, watched for 35 seconds): the refusal is the joining machine's
   OWN hook, on its dial. With a real daemon the relay admitted the machine and its
   connections reached the coordinator; each was then rejected locally. The window the
   comment at `coordinator.rs` :63-65 speaks of is the relay posture (config relays
   honoured, the voucher fetched), not admission.

### Warrant

Answered before any name. Every row is "not a fix": each adds a capability. No released
build produces a state any of them repairs.

| Item | Who needs it | What it commits us to | Cheapest alternative |
|---|---|---|---|
| A machine makes its own capability key, and both keys before a root is installed | Everyone who adds a machine; owed t13/83's requirement that no private key reaches a composing machine | No format or wire change. It reverses a recorded choice in a module comment (`keyfile.rs` :50-58; no invariant states it, by search). Removable: keys already made stay valid | A person makes the key with a separate tool on that machine. It loses: that tool ships nowhere, which is today's gap |
| A join step in the shipped daemon binary (shows the identity; takes the phone's files; confirms the root key) | The same people; a headless machine has no other installed software | A command surface people script against. Its flags and output become a contract once testers use it | The desktop app only. It loses for headless, Linux servers and Windows seats run as a task |
| The machine's identity as the request's own new-member entry | The phone's composer (phone-compose's engine) and the phone-endpoint design, which exports the same entry | Nothing new: the entry is the standing request schema | None needed |
| A registered file type in the root app | Anyone who receives the identity by mail, a message or a nearby transfer (`‹cf: ruling id›`) | A type identifier and extension that other apps and mail clients learn; permanent once files of that type exist in the wild | The person saves the attachment to Files and picks it in the app. Kept as the fallback |
| A link form that opens the root app with an identity (for a code read by the system camera) | People whose machine has a screen or a terminal and no mail client | A registered scheme or link; a new way for other apps and pages to hand the root app input | Paste. Kept as the fallback |
| A camera and a scanner in the root app | The same people, with the read done by the app itself | A permission, a scanner framework in the process that holds the root, and a reversed recorded choice (`RootQR.swift` :8-11; `docs/future/0041` §2) | The system camera and the link form above, or paste |
| The machine keeps its own join settings (a file of the join's own, read under `config.toml`) | Everyone who adds a machine: three tables are typed by hand today | A second source of daemon settings beside the one sanctioned config file, with its own place in the precedence chain, and a second way for the mesh to be on (`docs/architecture/invariants.md` :3257, :3337). A second ring's entitlement address and relay suffix built into the daemon (§Three plans, 1) | The join step prints the exact lines to paste. Zero mechanism; this plan's interim, and the seat's first build |
| The new snapshot reaches the relay without a by-hand copy to an existing machine (three ways compared in §After the join) | Every mesh on a managed relay that keeps a member list (the paid relays, and the testers' ring), at every add. **Not** a mesh on a free relay, which keeps none (§Three plans, 2) | Depends on the way: a second request from the phone (the bounded-egress rule), or a door into the relay's ingest on its own listener, which amends ADR 0028 decision 7, leaves admission unchanged, and adds one protocol name and one inbound port for good (§Three plans, 2) | The person sends the snapshot file to one machine that is already a member. Zero mechanism; this plan's interim |
| A first-snapshot fetch by a machine that holds only the root key | The same people, if the phone-to-machine transfer is to shrink to the root key alone | A change to what an empty membership set admits; that set is the mesh's one door | The snapshot travels with the root key, as below. Zero mechanism; this plan's interim |
| Peers found from membership on a mesh with no relay | People who run a mesh on one network with no coordinator | A change to how a seat picks whom to dial | Peer entries pasted into each existing machine's config, as today |
| A join code and a list of pending adds on the phone (§The never-installed signing) | Everyone who adds a machine: it is how a forgotten install stops being carried silently | Stored state on the phone, in a new file; a short rendering both sides compute | A name in a list the person has to notice, which is what phone-compose's slice A accepts |
| A sealed envelope for the phone's files (§Keeping the mesh's map away from a mail service) | People who send the join files through a mail service | A file format, permanent once such files exist; a new dependency on the machine side | Keeping the grant set out of the default files, and saying what a service keeps |
| Grant templates, and one signing for a grant whose seat is the new machine (§Grants) | People whose seats enforce grants. Enforcement is off by default, so no outside tester needs it on day one; the operator's own fleet does | Templates: nothing permanent. The rule change: a statement the approval rested on, in a guarded file | Two signings back to back, with one install |
| Grant-set delivery over the wire (§Grant-set delivery) | The same people | A wire addition (append-only tags) and, by one way, a new data stream to a company machine | The file, as today |
| A networked part in the phone (an extension of the root app, or the endpoint app as carrier) | Nobody yet: every payload here is small enough for the share sheet, paste or a code (§The model) | A transport stack in the root app's bundle, or a second app on the join path | The share sheet. This plan's target, per `‹cf: ruling id›` |

**Warrant:** the seat-made key, the join step and the registered file type are new capabilities
that this plan targets, each named again in its builder's kickoff. The entry adds nothing
permanent. The operator has since asked for plans for the machine's config, the relay rule and
membership-derived peers (§Three plans). The first returns as a settings file of the
join's own, by the operator's direction; the second has its choices ruled and its wording
held until the relay builder's first run; the third is a later session. None is approved. The camera forms
are deferred to after the first attended add; the phone's upload was sized and not chosen.
The join code with pending adds is taken by the operator's answer. The sealed envelope is
deferred with the camera. The grants work and grant-set delivery wait until the hold's path
has shipped: since 2026-11-17, slice A and the join with the config pasted by hand, not the
relay door (`‹cf: ruling id›`). Each still gets its own plan. The first-snapshot fetch and any networked
part stay on the default.

### The model: two transfers and what each must prove

| Direction | What moves | Size | What a person must be able to check |
|---|---|---|---|
| Machine → phone | The machine's identity: its endpoint id, its capability public key, a proposed name | 64 key bytes plus the name | That the keys the phone is about to sign are the keys on that machine |
| Phone → machine | The root's public key | 65 bytes | That the root the machine is about to pin is this person's root |
| Phone → machine | The signed snapshot that names the machine | 1,581 bytes at 5 members (measured: `docs/prds/gortyn/results/transcripts/M8-ops/e31/artifacts/snapshot-31.bin`) | Nothing: it verifies against the pinned root |
| Phone → machine, enforcing seats only | The signed grant set | 4,224 bytes at 11 records (measured: `grant-set-13.bin`, same folder) | Nothing: it verifies against the pinned root |
| Phone → machine, meshes on a relay | The relay's coordinates: the coordinator's endpoint id and its relay address. Unsigned. (The entitlement address and its relay suffix do not travel if plan 1 is approved: the machine picks them from the signed relay address, §Three plans, 1) | Under 150 bytes of text (computed from the field lengths in `beta-2` `docs/beta/seat-config.toml`) | Nothing by eye. **RUN** (the spike's case 8): a wrong coordinator id that is not a member is refused by the machine's own hook, and the host at that id learns the machine's endpoint id, its address and that it runs a Proxenos mesh, with zero stream bytes; one that is a member and not a coordinator receives a fetch and nothing installs. A wrong entitlement address received the root's full public key and the machine's address at startup and on a forced refresh; the machine kept running and logged a warning. The retry cadence is a source read, not an hour-long run (§Three plans, 1) |

**Where the relay's coordinates come from.** The relay addresses are in the signed snapshot.
The coordinator's id is a member of the snapshot but is not marked as the coordinator there.
The phone holds both from phone-compose's slice A (the per-ring constant, or a presented
file), and they ride the phone's share beside the signed files, so they cost no extra hop.
The entitlement address and the relay suffix it applies to are a pair per ring. **RUN** (the
spike's case 10): the root app can share its entitlement address from a new file, by symbol,
with no guard edit (a literal is refused on `beta-2`); the beta ring's relay suffix is on no
phone and is not the daemon's default. Plan 1 takes neither from the phone:
the join step holds the pairs and picks one by the coordinator's relay address, which the
snapshot signs (§Three plans, 1). The ordinary single-ring case needs no pasted address;
mixed relay sets and missing coordinates refuse the join's settings, by the operator's
answer.

- **Two comparisons authenticate the key bindings: 64 bytes one way and 65 the other.**
  The signed snapshot and grant set verify under the pinned root. The coordinator's role
  remains unsigned, with the availability limit below; a custom entitlement address needs
  its own confirmation (§Three plans, 1). The carrier authenticates neither key binding
  (the lesson of the AirDrop period, `docs/future/0041` §2).
- **The whole payload is under 6 kB in both directions** at the house mesh's size. Growth per
  member and per grant record is not measured; a member certificate vector is 280 bytes
  (`crates/proxenos-mesh-cert/tests/vectors/cert-v3.bin`). A carrier is therefore chosen for
  how few steps it costs a person, not for what it can carry.
- **A fresh machine cannot fetch its first snapshot (fact 4, RUN).** Shrinking the
  phone-to-machine transfer to the root key and the relay's coordinates therefore needs a
  rule change on the joining machine's own admission (the Warrant table). It is not asked
  for: the snapshot travels with the root key.

### The machine's own key and identity (kickoff item 1)

**The recorded stance.** The seat's capability key is "NEVER generated here (a self-minted
key no cert attests can sign nothing anyone accepts; keys are provisioned and enter certs at a
ceremony)" (`keyfile.rs` :54-58). Its reason is that an unattested key is useless, not that
making it on the seat is unsafe: the transport key is made on the seat under the same custody
rules (`keyfile.rs` :4-15, :49-53).

**Why the reason no longer holds.** When a join ceremony follows, the key does enter a
certificate at a ceremony, as the stance requires. What changes is where it is made. Today
that is a composing machine, which is the one place owed t13/83 says it must never be.

**What replacing it costs.**
- A generator beside the existing loader, under the transport key's custody rules (mode 0600
  set at creation; on Windows the owner-only handle).
- The module comment and the two places that describe a seat with no key
  (`keyfile.rs` :186-190; supervisor :4786-4791).
- A step that runs with no root installed, which today's start order does not allow (fact 2).
  The start order has no recorded reason that was found: the root is documented as required
  at start (`config.rs` :184-185) because it anchors every snapshot (supervisor :4792-4796),
  and nothing says why the key is created first.
- It is not one-way. A build without the generator still loads a key that an earlier build
  made.

**Options for the step that makes and shows the keys.**

| Option | What it is | Costs |
|---|---|---|
| I1. A step in the daemon binary that runs without starting the daemon | It makes both keys if absent, and prints the identity and the eight words. It needs no mesh table and no root | A command surface (the Warrant table). The daemon's start order is untouched |
| I2. The daemon starts without a root and waits | The mesh table without a root becomes a waiting state instead of a refusal | Changes a documented start-up refusal on every platform; a daemon that runs with no anchor is a new state every mesh-gated feature has to handle |
| I3. The desktop app only | A pane that asks the daemon for its identity | A new read over the app's channel (a wire tag, permanent). Nothing for a headless machine |

**Recommendation:** I1, with I3 as a later surface over the same step. I2 changes the most and
adds no reach.

**What the machine shows.** The identity as text, as a file and as a code, and the eight
key-binding words over its two keys. These are the existing words
(`key_binding_confirmation_words`, 64 bits, held to the committed vectors
`confirmation-words-keybinding-v1.json`), not a new rendering. The phone shows the same words
on the new machine's row. That needs no guarded edit: the row is drawn in
`ContentView.swift`, the words come from `DeviceIdentity.swift`, and the guarded
`MembershipDiff.swift` already carries both keys in its new-machine row (:72-86). **RUN**
(the spike's row S and cases 4 and 5): with the words added to that row in a scratch copy
of `beta-2`, the guard script passes with the nine files byte-unchanged; and a pair made
on a machine with no root installed renders the same eight words in the Rust library, the
daemon's log line and Swift. How the row renders is unrun (no UI test). The generator has
to own the seed bytes: the capability key type exports none.

### How the identity reaches the phone (kickoff items 2, 3, 4, 6)

Egress classes are the three in the arbiter's analysis of the root app's egress, which the
one-app ruling (`‹cf: ruling id›`) requires this plan to answer with: (1) carried by
the operating system with no socket in the app; (2) one more client to an origin fixed at
build time; (3) a peer transport inside a process.

| Option | Apps a person needs | Egress class in the root app | Reach | Not measured |
|---|---|---|---|---|
| M1. A file, opened in the root app from mail, a message, Files or a nearby transfer. Needs the registered file type | 1 (the root app) plus whatever already delivers files to that phone | 1 | Any machine that can send mail or reach a shared folder. A headless machine needs a second device to send from | Whether a tapped attachment opens the app, on a device. The registration itself is RUN: the type rides a partial Info.plist beside the generated one (the spike's case 7) |
| M2. Pasted text: the identity as one line | 1 | 1 | Every machine, a headless one over ssh included: copy from the terminal, send it to yourself, paste | The paste prompt iOS shows, and whether the system paste control avoids it |
| M3. A code on the machine's screen or terminal, read by the phone's system camera, which opens the root app through a registered link | 1 | 1 | Any machine with a screen, or a terminal on another screen | Whether a link that carries about 200 characters opens reliably; what another app that registers the same scheme can do |
| M4. The same code, scanned by the root app itself | 1 | 1 (a camera permission, no socket) | As M3 | Scanner behaviour on a terminal-drawn code |
| M5. The endpoint app receives the identity over a peer transport and hands the root app a file (shape A) | 2 | 1 in the root app; 3 in the endpoint app | Machines on the same network, or through a relay the machine may use before it is a member (none today) | Everything; the endpoint app does not exist |
| M6. A networked extension inside the root app receives it (§The one-app question) | 1 | 1 in the app process; 3 in the bundle | As M5 | Everything |

- **M1 needs no guard edit. RUN** (the spike's case 7, on `main` and `beta-2`). The
  registered file type rides a partial Info.plist that Xcode merges with the generated one;
  the guard script scans the new plist and passes. The intake reads through a file handle,
  which check 1b admits; the one-call file-read idiom fails it, as phone-compose's spike
  found. **Unrun:** whether a tapped attachment opens the app on a device.
- **M1 to M4 differ in what they prove.** A file, pasted text and a link opened by the system
  camera all arrive as bytes of unknown origin: any app or page can hand them over. They rest
  wholly on the words comparison. Only M4 lets the app say "this is what my camera saw", and
  even that is the machine's screen only when the person stood in front of it: a code drawn in
  an ssh window is as trustworthy as the ssh session.
- **The recorded stance on the camera** (`RootQR.swift` :8-11; `docs/future/0041` §2) resists
  scanning ceremony requests, for the camera and parser surface it puts in the app that holds
  the root "where the file flow already works". A request is about 12 kB of nested JSON with
  grant records (11,765 bytes, measured:
  `docs/prds/gortyn/results/transcripts/M8-ops/e31/request-31.json`). An identity is one fixed shape of
  64 key bytes. The parser argument is therefore much weaker for an identity than for a
  request; the permission and the scanner framework in that process are the same cost either
  way. Reversing it is not one-way: a build can drop the scanner.
- **Recommendation:** M1 and M2 as the target (the ruled direction), M3 weighed as the first
  addition because it costs no camera in the app, M4 put to the operator beside it. M5 and M6
  are not needed to carry 64 bytes and are compared in the next two sections for completeness.
- **Ruled (`‹cf: ruling id›`):** no camera form in the first build, and the words are always
  required. Which camera form, and whether a scan by the app may stand in for the words, are
  decided after the first attended add. The arbiter's argument for that later decision is
  kept beside the caution above: words read from an ssh window carry the same trust as a code
  in that window, so a scan by the app is no weaker than the words.

**Making the comparison a required step.** Three forms (the ruled one is built in §The screens):

| Form | What the person does | What it forces |
|---|---|---|
| W1. A confirmation | Reads both sets of words and taps "they match" | Nothing: a tap can be made without reading |
| W2. Entering the machine's words on the phone | Picks each of the eight words from the list as the machine shows them; the phone accepts only its own computed words | The person has to read the machine. All eight are needed: an attacker who can afford to match some of the words by trying keys is caught only if the unmatched ones are asked |
| W3. The app's own scan (M4) stands in for the comparison | Scans | The keys are read, not compared; whether that meets "required" is decided after the first attended add |

**Ruled (`‹cf: ruling id›`):** W2 on the phone, with all eight words.

**Two ideas of the operator's (2026-11-14; not rulings), routed to this design as
candidates.** They came with an answer on the phone's row for a new member's capability
key, which phone-compose shows as 16 hex characters: the eight key-binding words as a
candidate beside that short form, and a camera opened from the root app to confirm the
match. This plan's W2 already uses those eight words, and the camera is its M4 and W3,
which the operator deferred until after the first attended add. Nothing is chosen for
either here.

### How the root key and the signed files reach the machine

| Option | What the machine needs | Reach | Not measured |
|---|---|---|---|
| P1. The share sheet: the signed files, to mail, a message, a shared folder or a nearby transfer; the join step takes the files | Nothing beyond the daemon binary | Any machine with a mail client or a shared folder; a headless machine through the device the person administers it from | — |
| P2. One block of text from the share sheet, pasted into the join step | Nothing | Every machine. About 2.2 kB of text for the root key and a 5-member snapshot (computed from the measured sizes, base64); about 7.8 kB with the grant set | Pasting that much into a terminal over ssh |
| P3. A code on the phone, scanned by the machine's camera | A camera and a scanner in the desktop app | Machines with a camera and the desktop app; never headless | A 1.6 kB code's readability |
| P4. The root key by hand; the snapshot from the coordinator | The first-snapshot fetch, which a fresh machine cannot make today (RUN; it needs the rule change in the Warrant table), and the relay holding the new snapshot (§After the join) | Machines on a mesh with a coordinator | Fact 4 |

**Recommendation:** P1 and P2 as the target. P3 adds a camera on the machine for no reach.
P4 is the later shape if the operator takes the two rule changes it needs.

**What a Windows or Linux machine can send to a phone through the operating system's own
nearby transfer.** From web search summaries of vendor pages and press reports, read
2026-11-13. **Unverified:** no vendor page was read in full and nothing was measured on our
devices. The attended sessions measure the pairs we support.

| From → to | Nearby transfer built in? | Notes |
|---|---|---|
| Mac → iPhone | Yes, AirDrop | The path used in testing until now |
| Windows → iPhone | No | Phone Link's file sharing is a staged rollout and needs a companion app on the iPhone: a second app |
| Linux → iPhone | No | — |
| Windows → Android | Not built in | Google's Quick Share app for Windows (64-bit Windows 10 or later): one app on the machine |
| Linux → Android | No official client | A community implementation exists; not assessed |
| Mac → Android | On some phones | Quick Share reaches AirDrop on some Android models; the list is still growing |

So the nearby-transfer path covers a Mac and little else. That is why the ruled direction's
share sheet, with mail and paste behind it, is the mechanism that covers iPhone plus Windows
and every headless machine.

### The two carrier shapes, compared against the share sheet (kickoff item 3)

| Shape | What it adds over the share sheet | What it costs |
|---|---|---|
| A. The endpoint app is the networked carrier and hands the root app a file | No retyping or mailing on a machine with no mail client; the same file seam the phone-endpoint design already draws | A second app on the join path, which is the operator's stated concern. A joining machine is not a member, so the endpoint app would talk to a non-member: that reopens the phone-endpoint design's statement that the phone dials only members (its Q16). The managed relay admits only members with a voucher, so the transfer is same-network only unless a new relay rule is made |
| B. A nearby transfer straight to the phone, built by us | The same, without a second app if it lives in the root app's bundle | A peer transport in the bundle that holds the root (§The one-app question), and the same non-member relay limit |
| The third path: the operating system's nearby transfer into the root app's importer | No new code beyond the registered file type | Nothing. Its reach is the table above |

- Shape A is weighed as a possible **later phase**, with the share sheet as the interim (the
  operator's idea of 2026-11-13, recorded by the arbiter). On this plan's numbers it would
  carry under 6 kB that the share sheet, paste or a code already carry, so its case rests on
  ergonomics a device session has to measure, not on capability.
- **What this plan asks of the phone-endpoint design (its Q16): nothing.** With the share
  sheet as the mechanism, both of its open statements can stand as written. They reopen only
  if shape A is taken up later, and then by that plan.

### Apps a person needs, for every option (kickoff item 4)

"Apps" counts what a person must install to join a machine: on the phone beyond the root
app, and on the machine beyond the daemon (or the desktop app that carries it).

| Option | On the phone | On the machine |
|---|---|---|
| I1, I2: the daemon makes and shows the keys | — | 0 more |
| I3: the desktop app shows them | — | The desktop app (already installed where it is used; not an option on a headless machine) |
| M1: an identity file | The root app only. A mail or message app is whatever the person already uses | 0 more. Windows to iPhone by Phone Link would add a companion app on the phone; Windows to Android by Quick Share adds Google's app on the machine. Mail needs neither |
| M2: pasted text | The root app only | 0 more |
| M3: a code and the system camera | The root app only | 0 more |
| M4: a code and the app's scanner | The root app only | 0 more |
| M5 and shape A: the endpoint app as carrier | **2: the root app and the endpoint app** | 0 more |
| M6 and shape B: a networked extension | The root app only (one install; two processes) | 0 more |
| The third path: the system's nearby transfer | The root app only | 0 more on a Mac; a companion app on other pairs, as in M1 |
| P1, P2: the signed files by the share sheet or as text | The root app only | 0 more |
| P3: a code scanned by the machine | The root app only | The desktop app and a camera |
| P4: the snapshot from the coordinator | The root app only | 0 more |
| C1 to C4: the machine's config | — | 0 more |
| D1, D2, D3: the snapshot to the relay | The root app only | 0 more |

Only shape A needs two apps on the phone. Every option in this plan's target needs one.

### The one-app question (kickoff item 5)

**Answer: one app, and for this plan's target no networked part is needed at all.** With
class-1 carriers the root app joins machines and manages the root with its egress unchanged,
on iOS and on Android. The question of a networked part inside the same app only arises if
shape B or the snapshot upload is taken up. For that case:

- **iOS: a networked part can run as a separate process in the same app,** as an app
  extension. Apple documents an extension as code in its own process with its own container
  (from a search summary of Apple's pages, not a full read). Every platform statement in this
  section is **unverified** until a spike runs it on a device. What the split does and does
  not give:

| Concern (the arbiter's analysis; the one-app ruling, `‹cf: ruling id›`, requires each to be addressed) | In one app with an extension |
|---|---|
| Reach into the signing process | Addressed: bytes cross only as a file the person opens, the same door as today |
| Misuse of one approval | Unchanged: the signing process and its one presence check are untouched |
| What can leave | Addressed if the extension shares no app group and no keychain group with the app, the rule the phone-endpoint design sets for its own seam. Unverified on a device |
| Checkability | **Not addressed by the split alone.** No per-process network switch on iOS is known to this session (unverified), so the app process is bounded by the guard script and review, as today; the script reads Swift files in the app target and would need a clause per target and per entitlement file. The script is run by hand, not by CI |
| Dependency surface | Partly: a transport stack ships in the root app's bundle and goes through its App Review, though not in the signing process's memory |
| Which extension point | Open. An extension must be one of Apple's kinds; none is a general background receiver. A file-provider extension that fetches on demand is the candidate. Unverified, and its memory ceiling is not measured |

- **Android: a split inside one app cannot be enforced by the system.** The network
  permission is held per app identity, not per process, so an app with it has it in the
  process that holds the root key. The Android root app's first build holds no network
  permission (rr-android-s0-1). **That is the named concern that would force a second app on
  Android:** checkability of "the signing process opens no socket" there rests on review
  alone. (Whether an isolated service could hold the transport instead was not confirmed.)
- **So:** keep one app. If a networked part is ever wanted, iOS can try the extension first,
  as a spike; Android would need the second app. Neither is proposed here, and either is a
  change to the bounded-egress rule on its own ADR and Warrant.

### Egress by class (kickoff item 6)

| Mechanism | Class | Rule text it touches (`docs/architecture/invariants.md` :4561-4597) |
|---|---|---|
| Share sheet, file importer, registered file type, paste, the system camera with a link, the app's own camera | 1 | None. The camera reverses a recorded choice but opens no socket |
| The phone uploads the signed snapshot to the coordinator | 2 | Two clauses: "one client is the property" (a second request, even from the same file to the same origin, is a second use) and "nothing root-signed leaves except the subscribe-bind proof" (a snapshot is root-signed). Its own ADR and Warrant |
| A peer transport in an extension of the root app | 3 in the bundle | The rule's scope ("the app" becomes "the app process"), as the phone-endpoint design already notes for its test build. Its own ADR and Warrant |
| A peer transport in the root app's process | 3 | Not targeted (`‹cf: ruling id›`) |

No conflict was found between the two carrier-and-one-app rulings and the share-sheet ruling
(`‹cf: ruling ids›`): the target needs class 1 only, and the comparison of the other classes
is what the first two asked for.

### The root-key confirmation on the new machine (kickoff item 7)

The machine is about to pin 65 bytes that arrived over an unauthenticated channel. A wrong
root does more than enroll the machine into someone else's mesh: the machine then admits
that root's members, and a seat serves its audit log to any member on that member's own
grant (owed t13/89, drafted and not yet on `main`). So this confirmation is the security act
of the join on the machine's side. The confirmation is done by installed
software (the daemon binary's join step, and later the desktop app), never by a web page.

**Recorded forms, and the correction to R2 the operator then ruled.**

| Form | What the person does | What it forces |
|---|---|---|
| R1. Show and confirm | The machine shows the fingerprint of the key it received; the person compares it with the phone and answers yes | Nothing: yes can be answered without looking |
| R2. Show, and type what the phone shows | The machine shows the fingerprint and accepts the root only when the person types the 16 characters from the phone's screen | The person has to read the phone. It also works unattended: the fingerprint is given to the step as an argument |

**Ruled (`‹cf: ruling id›`):** R2, with the fingerprint given as an argument for an
unattended install. Two limits are stated, not closed:
- It proves nothing if the fingerprint is copied from the message that carried the key. So the
  phone never puts the fingerprint in what it shares; it is only ever on the phone's screen
  (the existing sheet, `RootQR.swift`, unchanged).
- An unattended install takes the fingerprint from wherever the script got it. That is a
  procedure, not a control.

**Corrected, and ruled (`‹cf: ruling id›`).** The cross-model review found a third limit
of R2 as first ruled: showing the expected fingerprint on the machine lets a person copy
it into that same prompt without reading the phone, and a substituted root and snapshot
naming the machine's genuine keys would then pass. The operator's answer: the machine
shows nothing of its own until the 16 characters from the phone are typed and match. A
wrong entry says only that it did not match. After a match it may show the fingerprint.
The unattended argument is unchanged, and the two limits above still apply.

The fingerprint is the existing one: the first 16 hex characters of the SHA-256 of the key, in
four groups (`RootQR.swift` :13-29), which the desktop app already computes the same way.

### What the machine does with what it receives

**The base join and leave share one exclusion contract (choice E; E1 selected,
`‹cf: ruling id›`; the wording stays PROPOSED until approved by name).** This
comes before the steps below and stands whether or not plan 1 is approved. The base
join writes trust files and prints config lines; it writes no settings file and refuses
ANY already installed root, the same root included, with a message saying that this
build has no re-join. Plan 1's same-root path is a later proposal, not part of the base.

| | The choice | What it costs |
|---|---|---|
| E1 — selected (`‹cf: ruling id›`), as recommended | The person stops the daemon. Join and leave refuse while it or another lifecycle command holds the exclusion | One manual stop/start; no command silently stops a running seat |
| E2 — not selected; planned after, as an owed item (`‹cf: owed id›`) | A command coordinates a shutdown with the running daemon, waits for it to stop, then enters the same excluded sequence | A shutdown protocol and service-manager behavior on each platform, to be designed and returned before approval; no live root switch is proposed here |

Under either answer, daemon startup, join and leave use the SAME exclusion for the
same state directory. The daemon takes it before its first config or trust read, holds
it through the initial reads and for its lifetime; the commands take it before their
config, trust and ownership checks and hold it through every mutation. Contention
refuses before any mutation. Leave against a running daemon therefore refuses under
E1: deleting files would not end that daemon's mesh. Its root is pinned once and an
absent snapshot leaves the installed set in memory (`supervisor.rs` :4799, :5234-5235,
:5374-5415).

**The startup order is build work, not an existing property.** Today config is read at
`main.rs` :197/:224 before `Store::open` at :343 takes `StateLock` (`proxenos-store/src/lib.rs`
:263). The held exclusion must cover that earlier read, with no release/reacquire gap
at store open. Nor does moving today's lock call suffice on a first start: it creates
`daemon.lock` (:91-95, :120-125), and store preparation creates or changes the directory
before locking (:252-263). The builder must establish exclusion before mutable
directory/lock setup too; no creation, chmod or ACL adoption is an exception to the
busy refusal. The platform mechanism for that earlier guard must be demonstrated on
first start before this contract is called implemented. An older daemon does not
participate in the new ordering: stop it before either command, and do not restart an
older binary during the operation.

**Trust destinations and deletion ownership (choice G; G1 and G(b) selected,
`‹cf: ruling ids›`; the wording stays PROPOSED until approved by name).** This also belongs
to the base, independently of plan 1. The daemon honors both `root_pub_path` and
`snapshot_path` (`mesh.rs` :114-119), and, if the join places a grant set (step 3 below
says "any grant set"; whether the base places one is not settled here),
`[grants].set_path` (`crates/proxenos-daemon/src/config.rs` :172-175); the commands
must not quietly install elsewhere.

| | The choice | What it costs |
|---|---|---|
| G1 — selected (`‹cf: ruling id›`), as recommended | Join and leave refuse before mutation if a typed trust path the command would use (the root's, the snapshot's, and the grant set's only when the join places one) is relative or resolves anywhere but its default under `<state_dir>/mesh/`; an absent key or the same absolute default is accepted | People with custom trust paths keep the by-hand path; the commands do not move or delete their files |
| G2 — not selected | Use the effective absolute destinations the daemon will read, with each absent key taking its default; refuse relative paths or an ambiguous destination before mutation | Checks and ownership evidence must follow each actual path, including paths outside the state directory; a default-path fallback is forbidden |

Both answers require the following ownership rule. Leave removes only trust files
the join installed and config keys it wrote, and nothing else. The base and plan 1
write no config keys, so neither removes any. A default pathname, matching root or
matching contents is NOT proof of a prior join. A pre-existing operator-managed file
is never adopted, overwritten or deleted by these commands. If a destination is
occupied without trustworthy evidence of a prior join's install, the command refuses
before any mutation and names the manual handling required. Missing or ambiguous
ownership evidence makes leave refuse too, even at the default paths.

The base builder must supply durable evidence of which exact destinations the join
installed, sufficient to distinguish a completed install, an interruption and a later
replacement the join does not own. Which replacements those are is G's second part,
because the snapshot and a grant set are replaced in place by design: the courier or
ceremony writes them and proxd never does (`config.rs` :172-174; no other writer was
found by search), and the supervisor re-reads the snapshot file on every tick
(`supervisor.rs` :5390-5415).

| | Ownership of a replaced file | What it costs |
|---|---|---|
| G(a) — not selected | By installed bytes: a file whose bytes differ from what the join installed is not the join's, and leave refuses for it | Leave refuses after every membership update the courier delivers, so removal is then by hand |
| G(b) — selected (`‹cf: ruling id›`), as recommended | The root by its bytes. A snapshot or grant set at a recorded destination stays the join's while it verifies under the recorded root | Leave removes a later copy the join did not write itself, a hand-placed copy that verifies under the recorded root included (the scope the reviewer stated). The operator's pick confirms the reading that a snapshot the courier later replaced is within "what the join installed" |

After confirmation, the evidence's creation must precede any install
it will authorize leave to undo; leave keeps the evidence until all owned deletions finish,
and tolerates an owned file already absent on a repeated leave. It never follows a later config edit to an
unrecorded file. The evidence's form, custody and interruption cases belong in that
builder's proposed design before deletion can ship; no existing file supplies this
proof today. **Warrant, PROPOSED:** everyone using leave needs this ownership evidence;
it commits the base to an install record for as long as those installs exist. The
cheapest alternative is an honest refusal and printed by-hand removal, which remains
the fallback when ownership cannot be proved. No record format or new launch setting
is approved here. Its data are local install destinations and ownership evidence,
retained through retries until leave completes; it is never transmitted and must be
read in the same custody as the trust files whose deletion it governs.

The installed-root comparison and, only under plan 1, the snapshot epoch comparison
read the destinations chosen under G, under exclusion: the defaults under G1, selected;
the effective destinations under G2, not selected. A different installed
root still refuses; the base also refuses the same root. A same-root update under
plan 1 may replace only a snapshot whose ownership is established. Leave checks all
destinations before deleting any, then removes the recorded join-installed files; a
typed path to an unrelated file stays untouched. A changed or unverifiable owned file,
as G(b), selected, defines it, requires a refusal and manual
handling, never an inference from its path alone.

**Base builder pins, PROPOSED:** daemon-start versus leave in both orders; join versus
leave; live-daemon refusal with every file unchanged; exclusion before the first
settings read and before first-start directory preparation on all three platforms;
same-root and different-root refusal in the base, each with its own message; custom
and relative trust paths (refused under G1); pre-existing operator-managed files at
default and custom paths; a snapshot replaced in place under the owned root (removed by
leave under G(b), selected; G(a), not selected, would refuse it) and a root whose bytes
differ from the recorded root (refused under both); and ownership and deletion after each interruption. Plan 1
adds its file read, write and deletion under this same exclusion, and adds only its
separately approved same-root path.

1. Verifies the snapshot against the root it was given, and refuses unless the snapshot names
   this machine's own endpoint id and capability key. A snapshot for another machine, or one
   that swapped this machine's capability key, never installs.
2. Runs the root-key confirmation.
3. Places the root key, the snapshot and any grant set at the destinations chosen under G
   (under G1, selected, their defaults under `<state_dir>/mesh/`; under G2, not selected,
   the recorded effective destinations), with the custody the daemon already requires.
   This replaces the by-hand copy and custody checks.
4. **Config.** The machine needs a mesh table, its coordinator's id and relay, and the
   entitlement address. Three ways:

| Way | Cost |
|---|---|
| C1. The join step prints the exact lines; the person pastes them | None. The interim |
| C2. The join step writes those keys itself, into `config.toml` | A normative change to the config file's enumerated write surface; its own plan |
| C3. The seat derives them from the installed snapshot and constants built into the daemon | Reverses "relay names are config, never compiled in" (`config.rs` :196-197); the largest |
| C4. The join step writes a small settings file of its own, which the daemon reads under `config.toml` | A second source of daemon settings and a second way for the mesh to be on: a normative change; its own plan |

   **Ruled (`‹cf: ruling id›`):** C2 is planned now, for the first build; the join step writes
   only the named keys and still prints them; it is approved only when its plan comes back
   (§Three plans). **Then directed (`‹cf: ruling id›`):** when C2's plan came back, the
   operator sent it back as C4. C4 is §Three plans, 1; C2 is its stated alternative. The
   seat's first build is C1.

5. **A mesh with no relay.** Every existing machine needs a peer entry for the new one, and
   each host firewall its address (`test-mesh.md` :20-34). The interim prints the entry to
   paste on each machine. Deriving peers from membership is the alternative (the Warrant
   table). Firewall entries stay by hand: they need the host's administrator.
   **Ruled (`‹cf: ruling id›`):** pasted entries first, and a plan for peers from membership
   (§Three plans).
6. **Leaving.** The join step refuses to replace a root that is already installed; a
   rebuilt mesh is the reverse step and then a join, on each machine (ruled,
   `‹cf: ruling id›`). Its reverse removes what the join installed: the trust files, and
   under plan 1 the join's own settings file, first. It never writes to `config.toml`
   (§Three plans, 1). The machine's keys stay. On the phone, removing the machine is an explicit act in the
   next ceremony, which phone-compose's engine already treats as a removal. Sized inside J2.

   **PROPOSED clarification beside the ruled leaving text above:** the base refuses an
   installed root even when it is the same one. Its leave obeys choices E and G, removes
   only proven join-installed trust files, and changes no config key. A typed mesh can
   therefore remain enabled after a refused leave or when its effective root was never
   owned by the join. Plan 1's additional file deletion and same-root retry do not enter
   the base until that plan is approved.

### After the join: how the others learn of the new machine

On a mesh with a managed relay the new machine is admitted only when the relay's copy of the
snapshot names it (`crates/proxenos-agora/src/slots.rs` :14-39): admission is a paid voucher
and membership, and a non-member on a filled slot is denied. The new machine holds the new
snapshot but is not yet in the relay's copy, so it cannot be the one to deliver it. Someone
already admitted must. **RUN** (the spike's case 2, over real relay connections on
loopback): the first machine is admitted through the empty slot's window and its publish
fills the slot; a machine with a voucher that the relay's copy does not name is denied; the
joining machine is denied until a member publishes the snapshot that names it, and admitted
after.

**This is true of relays that keep a member list.** Those are the paid relays and the
testers' ring (`beta-2` `docs/beta/operator-runbook.md` Part B: the beta relay is also the
ring's coordinator). A free relay, by ADR 0028's amendment of 2026-10-15 (decision 12),
keeps no member list and never coordinates: it admits a machine on its voucher and its own
certificate. Free admission is not in the relay's sources at this file's base (by search;
release-readiness T8 builds it). §Three plans, 2 says what an add costs there.

| Way | What a person does | Cost |
|---|---|---|
| D1. A by-hand copy to one existing member | Sends the snapshot file to one machine that is already a member; it publishes | None. One more transfer per add |
| D2. The phone uploads the snapshot | Nothing | Class 2 on the phone (two clauses of the bounded-egress rule); a new ingest path on the relay or the entitlement service, whose paths are append-only; the Android root app's first build has no network permission |
| D3. The relay admits a voucher-valid machine that presents a newer snapshot, under the slot's root, that names it | Nothing | An amendment to ADR 0028 decision 7, which sets admission as voucher and membership with one bounded relaxation (the warming window) and declined a second admission branch as the precedent for a relay-side allowlist. D3 stays voucher-gated and adds no allowlist. As planned in §Three plans it is a door into the ingest on its own listener, and the admission rule itself does not change. No phone egress; the snapshot is self-authenticating, so the relay learns nothing it would not verify anyway. It costs one protocol name and one inbound port on each relay that keeps a member list, for good |

- **The first mesh is already covered:** an empty slot admits any voucher-valid machine for
  a short window so it can publish (`slots.rs` :19-27; 120 seconds and 2 machines by default,
  `crates/proxenos-agora/src/config.rs` :130-135, `slots.rs` :84).
- **A machine that is not yet a member can hold a voucher.** The seat's voucher request
  carries only the root's public key (`crates/proxenos-daemon/src/entitlement.rs` :357-362),
  so a machine that has pinned the root gets one once the root is subscribed or granted. What
  it lacks is membership in the relay's copy of the snapshot. ADR 0028 decision 7's "no
  exempt path" is about admission without a voucher. This corrects the wording this design
  was handed (a machine not yet a member "holds no voucher").
- **Ruled (`‹cf: ruling id›`):** D1 in the first build, and a plan for D3 (§Three plans). D2,
  the upload the ruled direction asked to be sized, was sized and not chosen: it is not
  planned.
- The grant set travels by file only today (§Grant-set delivery).

### Coverage (kickoff item 11), as hops

Counted for the target (M1 or M2 in; P1 or P2 out; C1; D1). A hop is one act of moving
something between two devices.

| Case | Machine → phone | Phone → machine | Extra by-hand steps |
|---|---|---|---|
| A Mac with the desktop app, iPhone | 1 (AirDrop or a code) | 1 (AirDrop) | Paste config; 1 copy to an existing member |
| Windows, iPhone | 1 (mail to yourself, or paste through a message) | 1 (mail) | The same |
| Linux desktop, iPhone or Android | 1 (mail, or a code read by the system camera if M3 is taken) | 1 (mail) | The same |
| A headless machine | 1 paste: the identity is copied from the ssh window on the device the person administers it from, and sent to the phone | 1 paste into the ssh window (P2) | The same |
| Android phone | As above with Quick Share where the machine has it | The same | The Android root app has no source yet; it takes files from the system picker and shares by the share sheet, so the model fits its first build |
| The first machine of a first mesh | The same | The same | No existing member, so no D1 copy: the relay's warming window admits the first machine. The root must be entitled first |
| A mesh with no relay | The same | The same | A peer entry on every existing machine and a firewall entry per host; the snapshot to every machine by hand |
| A machine not yet a member, on a managed relay that keeps a member list | — | — | It can hold a voucher once it has the root, but the relay denies it until the relay's snapshot names it: D1, D2 or D3 |
| A mesh on a free relay (not built yet; as read of the ADR, unrun) | The same | The same | The relay would admit the new machine on its own certificate, so nothing is delivered to the relay. The other machines still learn of it only from a member: one copy to an existing member, as D1. The relay door does not apply (§Three plans, 2) |

### Development stances this design touches (kickoff item 12)

| Stance | Recorded reason (anchor) | Does the reason still hold? | Cost to replace | One-way? |
|---|---|---|---|---|
| A seat never makes its own capability key | An unattested key signs nothing anyone accepts (`keyfile.rs` :54-58) | No, once a ceremony follows | A generator and a pre-root step (§The machine's own key) | No |
| No identity before a root key | None found for the order. The root is required at start because it anchors every snapshot (`config.rs` :184-185; supervisor :4792-4796) | The anchor reason holds for the running daemon; it does not bear on a step that runs without it | Option I1 leaves the start order alone | No |
| No camera or scanning in the root app | Camera and parser surface in the app that holds the root, where the file flow works (`RootQR.swift` :8-11; `docs/future/0041` §2, about requests) | Partly: weaker for a 64-byte identity than for a request; the permission and framework cost is unchanged | A permission, a scanner, a guarded file's comment (`RootQR.swift` is guarded, so even the comment is an edit by name) | No |
| The root app's bounded network | Ceremony isolation is load-bearing; one client to one build-time origin (`invariants.md` :4561-4571; ADR 0028 decision 5) | Yes | Unchanged by the target. D2 and any extension change it, on their own ADR | D2's server path is append-only |
| Nothing written to a seat's config beyond two named keys, and no other source of daemon settings | The file is the one sanctioned daemon-behaviour addition, written key by key (`invariants.md` :3257, :3337) | Yes for the config file: plan 1 leaves its writers as they are. The "one place" half no longer holds once a join keeps its own settings | C4: a normative change (§Three plans, 1) | No: a later build can stop reading the file, and the lines are still printed |
| Relay names are config, never compiled into the daemon | Stated at `config.rs` :196-197, about the bootstrap relay list; no further reason found. One entitlement address and one relay suffix are already built in as defaults a config key overrides (`crates/proxenos-daemon/src/entitlement.rs` :43-48) | Yes for relay names. Plan 1 adds a second ring's address and suffix beside the built-in pair, and no relay name | A table of rings in the daemon; a new ring is a daemon release (§Three plans, 1) | No: a later build can drop a ring |
| A seat dials only its listed peers and a coordinator's directory | Addressing by directory; membership stays the gate (supervisor :90-92) | Yes on a relayed mesh. On one network with no coordinator it makes every add a config edit on every machine | A change to dial-target derivation; its own plan | No |
| A fresh machine admits nobody | Symmetric admission is structural (`crates/proxenos-mesh/src/endpoint.rs` :17-18) | Yes | P4 only; not in the target | — |
| A grant's seat must be a member the request carries forward | A new member's identity does not exist until allocation (`CeremonyEngine.swift` :374-378) | Not for a request the phone composes after allocating; yes, by construction, for an imported one | One guarded file, both sites, by name (§Grants); or two signings | Not in bytes; the approval statement changes |
| A member must present a capability key (a validation rule; the field is optional at decode) | `CeremonyRequest.swift` :116-118, :167-169, decoded at :576-577; the desktop composer's types require it (`app/src-tauri/src/ceremony.rs` :88, :101) | Yes for a machine: it always makes both keys | Not touched here. The keyless coordinator is phone-compose's | — |
| A file is the only source of a grant set | The other two sources are reserved values; an emission bound must exist before either is wired (`install.rs` :51-82) | Yes: the precondition stands | Its own plan (§Grant-set delivery) | A wire addition is append-only |
| A relay admits only voucher and membership, with one bounded relaxation | ADR 0028 decision 7 declined a second admission branch | Yes. The relay rule adds a door into the ingest and leaves admission alone | An ADR amendment (§Three plans) | No |
| Only a member of the relay's installed snapshot can hand the relay a newer one | A coordinator session publishes only after a fetch binds it, and a fetch is admitted only for a peer the slot knows (`docs/future/0058`, which records this as a structural fact with two accepted residuals) | No, for a machine the newer snapshot names: `future/0058` itself names the guard under which it can be relaxed (the publisher must be in the view it proposes) | The relay door (§Three plans, 2) | The door's protocol name is permanent once seats use it |
| The root app imports a request composed elsewhere, and the standing review is the gate | The app never composes; the phone's diff and replay ledger are the gate (`app/src-tauri/src/ceremony.rs` :7-9) | Less, once the phone composes: an imported request is then the one way a machine is signed in without the words | Ruled: O2 first (about half a session), O3 the end, once phone-compose's next slice composes renewals and relay changes (§The screens) | No: the importer is unguarded code and can return |

### The screens (kickoff item 8)

The forms are the operator's (`‹cf: ruling ids›`): the machine's words are entered on the
phone, the root fingerprint is typed on the machine, and the first build has no camera.

**Add a machine.**

| Step | On the phone | On the machine |
|---|---|---|
| 1. Start | "Add a machine" says to run the join step on the machine | The join step makes its keys if they are absent, and shows the identity (as text and as a file) and its eight words |
| 2. Bring the identity in | Opens the file, or takes pasted text. Checks its shape by the standing rules: two 32-byte keys that differ, neither already in the mesh, a name within its bound | — |
| 3. Compare (required) | Asks for the machine's eight words and does not show its own. Each word is picked from the word list by its first letters. It goes on only when all eight equal the words it computed from the identity it holds; otherwise it says the identity was changed on the way or belongs to another machine, and drops it | Shows the words |
| 4. Name it | A name field on the same screen, filled with the machine's proposal and editable; the standing collision flag | — |
| 5. What it may do (when the grants work ships) | Templates, none chosen by default (§Grants) | — |
| 6. Review and sign | The standing review. The new machine's row shows its allocated identity, the eight words and the name. One presence check | — |
| 7. Send to the machine | Shares the join files by the share sheet, or as one block of text: the root key, the snapshot, the relay's coordinates. Never the fingerprint. Then it shows the root fingerprint, large, with "type this on the machine" | Takes the files, verifies them, asks for the fingerprint, installs, prints the config lines (and under plan 1 writes its own settings file), and reports that it joined |
| 8. Confirm | The add stays "waiting for the machine" until the person enters the short code the machine shows when it has joined (§The never-installed signing) | Shows the code |
| 9. On a managed relay, until the relay rule ships | Says to send the snapshot to one machine that is already a member as well | — |

**A first mesh.** Create the root (unchanged). Choose a relay: the Proxenos relay, which is
phone-compose's slice A (its coordinator row and relay address) and needs the root subscribed
or granted before the relay admits anyone; or no relay, with the standing explicit
confirmation. Add the first machine or machines by steps 1 to 4. The review is a genesis:
every row is new and the epoch is 1. Sign, share, and the machine joins by step 7. On a
managed relay the first machine publishes through the empty slot's window (RUN, the spike's
case 2). Grants cannot ride a genesis under today's rule (§Grants).

**Where "required" is enforced, and what stays outside it.**
- The words step is part of the add flow, in new Swift files and `ContentView.swift`. The
  signing engine is not changed and cannot enforce it: it signs any valid request.
- **An imported request is the old door.** A request file composed elsewhere still reaches
  the standing review, and a machine it adds, or a member whose keys it changes, was never
  compared with anything. A tester who is sent a request file could sign in a machine nobody
  compared. The importer and its model are in `ContentView.swift` (:138-143, :951), which is
  not guarded. The operator asked that removing this path be considered (2026-11-13; design
  thinking, not a ruling). What the importer carries today, and so what each option costs:

  | What arrives by import today | Who uses it |
  |---|---|
  | A renewal with nothing changed, and relay changes, from the desktop app's composer | Every tester, before their certificates lapse: nothing on the phone composes a renewal today, and phone-compose's PRD names no renewal screen (by search) |
  | Grant sets, from the spike composer | Seats that enforce grants: the operator's fleet today |
  | A re-root, an add or a first mesh from the spike composer | The operator's runbooks; machines minted on a composing machine have no join step to read words from |

  | Option | What it closes | Cost |
  |---|---|---|
  | O1. Keep the importer; label an imported new-machine or key-change row "imported: not compared with the machine" | Nothing; it says so | None |
  | O2. Builds that testers install refuse an imported request that adds a machine or changes a member's keys; those go through the add screen. Renewals, relay changes and grant sets still import. Development builds keep the full importer for the runbooks | The uncompared-machine door, for testers | A check in the import model and a build-configuration difference. **RUN** (the spike's case 9): the guard script on `beta-2` admits a check compiled only into development builds with no guard edit, and the testers' build compiles the other arm. About half a session in the phone's builder |
  | O3. Builds that testers install have no request importer at all | The whole class of request composed off the phone: every request a tester signs is composed by the app from its own record | Everything in the first table must first be composable on the phone: a renewal, relay changes, removals, and grants. A renewal and relay edits are phone-compose's engine and are not in its slices as written: a boundary question for the arbiter. Grants are §Grants |

  **Ruled (`‹cf: ruling id›`):** O2 in the first build, and O3 as the stated end. O3 is taken when the
  phone composes a renewal and relay changes, which the operator placed as phone-compose's
  next slice after its first one ships (`‹cf: ruling id›`).
- **On the machine,** the fingerprint step is the join step's. A root key copied into the
  state directory by hand is still trusted at start, as today. By-hand installs are outside
  it by design.
- **The strength of both comparisons is 64 bits per fixed target.** An attacker must
  find a key pair whose eight words equal the machine's, or a root key whose first 16 hex
  characters equal the real root's: about 2^64 trials for one fixed honest target. An
  attacker free to match any of N known honest targets needs about 2^64/N trials for one
  success. Several machines sharing one root are still one root-fingerprint target. This
  is a multi-target reduction, not a birthday attack with two attacker-chosen keys. The words'
  definition calls the 64-bit rendering out of practical reach and "still modest"
  (`crates/proxenos-mesh-cert/src/lib.rs` :691-696). Both are existing renderings; lengthening
  either changes committed vectors. A residual, stated.

**Build notes.** None of the nine guarded files is edited, as read: the word list and both
word functions are in `DeviceIdentity.swift`, the engine already takes the identities and
names the screen chose (`CeremonyEngine.swift` :240-250). **RUN** for the two concrete
hunks (the spike's row S, on `beta-2`); the words-entry screen itself is unbuilt. Every
string a person reads on these screens goes to the operator before it ships. The Android
root app gets the same steps from its shared ceremony crate when it has source; nothing
here is built for it.

### Keeping the mesh's map away from a mail service

What a mail or message service would keep is not secret, but it maps the mesh: the snapshot
lists every machine's ids and public keys and the relay addresses, and a grant set names
hosts, key fingerprints and user names. The gain from any option here is privacy of that map
at a third party, not security of the join. Two of these options are the operator's ideas of
2026-11-13 (recorded by the arbiter as design thinking, not rulings).

| Option | What the third party holds | Cost |
|---|---|---|
| K1. Say so | Everything sent | None: the join screens, the tester notice and the privacy page say what a service keeps |
| K2. The grant set is never in the default join files | The member list and relay addresses; no host names, fingerprints or user names | A second, deliberate share for the grant set, or its delivery over the mesh (§Grant-set delivery). No mechanism |
| K3. Seal the phone's files to a join-only key the machine makes | Ciphertext | An envelope format, permanent once such files exist; a third public key shown beside the identity; sealing code in a new Swift file (the platform's own library; the app's deployment target has it); an opening step on the machine, which needs a crate the main lockfile does not hold today (by search: no HPKE or X25519 crate), so a flagged dependency. About one session across both sides, unmeasured |
| K4. A channel that is encrypted end to end and that the person already has: a password manager's note, or a message to themselves in such a messenger | Ciphertext, by that vendor's design, which we have not verified. It changes who retains the copy, not whether one exists | Nothing to build beyond the one-block text form and a join step that reads pasted or piped text. An optional app, never a required one. Unverified: whether those apps on iOS take text from the share sheet |

- **K3 authenticates nothing.** The sealing key is public and unauthenticated, so both
  comparisons stay. If it is swapped on the way to the phone, the join fails visibly and the
  swapper reads what a mail service would have read.
- The identity going to the phone stays in the clear: two public keys and a name.
- **Ruled (`‹cf: ruling id›`):** K1, K2 and K4 in the first build (none costs a mechanism). K3, whose gain
  over K2 is hiding the member list and relay addresses as well, is decided after the first
  attended add, with the camera.

### Grants as part of the add (kickoff item 9)

**When, and who composes (`‹cf: ruling id›`).** The grants work waits until the path the onboarding hold
waits for has shipped: since 2026-11-17, phone-compose's slice A and the join with the
config pasted by hand, not the relay door (`‹cf: ruling id›`). A grant on the add needs the phone to compose a full replacement
grant set: every standing record carried forward, plus the new ones. That composing belongs
to phone-compose's engine, so there is one composer; it is not designed here. What the
engine has to do, as a requirement on it:

- carry every record in the phone's own grant record, under the same ids: a replacement set
  revokes by omission (`CeremonyEngine.swift` :396-407);
- refuse to compose grants when that record is marked as rebuilt after a loss
  (`Baseline.swift` :87-92): the phone then does not know the standing set, and composing
  would revoke what it cannot see. An imported full set restores it;
- accept that the phone's record is what it signed, not what is installed, on the grant
  plane too.

Whether a record re-emitted from the phone's stored form shows as unchanged in the review was
not read (`Baseline.swift` was read to :136).

**Two shapes of grant for a new machine.**

| Shape | Example | Today |
|---|---|---|
| (a) The new machine is named inside a grant on an existing seat | It may open SSH to an existing machine (`dialer_device_uuids`); it may ask an existing key-holding seat to sign (`requester_device_uuids`) | Not refused: the dialer set is checked as identities, with no membership check. A phone composer can pick the new identity first and write it in, because signing accepts identities the screen allocated (`CeremonyEngine.swift` :240-243, :410-427; `ContentView.swift` :990-1003). **RUN** (the spike's case 6): it signs |
| (b) The new machine is the grant's seat | Others may open SSH to it; its own hosted-model use | Refused: a record's seat must be a member the request carries forward |

**The grant-seat rule: a correction to the cost this design was handed.** The handed cost
was a change to the request schema and several guarded files (`CeremonyRequest.swift`,
`CeremonyEngine.swift`; reported: `Baseline.swift` and the Rust composer), permanent. Read at
`main`:

- **Read:** the rule is enforced in `CeremonyEngine.swift` only, at two sites: the refusals
  listed at import (:108-130) and the check at signing (:374-396). The record's seat is
  decoded as a required canonical uuid with no membership check
  (`CeremonyRequest.swift` :1052-1055). So it is a validation rule in the engine, not the
  request schema.
- **Read:** signing already binds the identities the screen allocated, so a seat that is one
  of this ceremony's allocated identities can be named by a phone composer.
- **Read by the spike, and RUN against the guard script:** neither `Baseline.swift` nor
  `GrantDiff.swift` needs an edit. The grant card names its seat through a map the screen
  builds from stored names (`ContentView.swift` :530), and a new machine's name is not
  stored until signing; extending that map is in an unguarded file, and the guard script
  passes with it (the spike's row S).
- **No Rust twin exists.** The reference composer in the spike cannot express a seat it
  cannot name. The Android root app's shared ceremony crate has no source on any branch
  (checked on `android/s0-plan`); when it is written it carries whichever rule stands, with
  vectors.
- **RUN** (the spike's case 6): shape (a) signs through the unchanged engine, and the dialer
  set carries no membership check at all (a dialer in no ceremony also signs); shape (b) is
  refused at both sites. The spike's record holds the exact lines a change would need:
  `CeremonyEngine.swift` only (both sites and the import-time check's inputs), plus one
  call site in the unguarded `ContentView.swift`; `Baseline.swift`, `GrantDiff.swift` and
  `CeremonyRequest.swift` need none. They are applied to nothing and wait for the grants
  plan (G1).

So the full cost, as run: **one guarded file, `CeremonyEngine.swift`, both sites and the
inputs of the import-time check**, put to the operator by name with the exact lines when the
grants work starts. It is not one-way in bytes: sets signed under the wider rule are ordinary grant
sets, and a later build can narrow it again. What does change for good is a statement the
approval rested on: "a grant's seat was a member before this signing".

- **Why the recorded reason stops holding.** The reason is that a new member's identity does
  not exist until allocation. A phone composer allocates before it composes. For an imported
  request the reason still holds by construction: it cannot name an identity the phone picks
  at random at import.
- **The alternative without a rule change:** two signings back to back, with one install. The
  first adds the machine; the second grants. Seats install the newer snapshot and may skip
  one (`crates/proxenos-mesh/src/supervisor.rs` :1735, reported by phone-compose). One more
  approval and one more epoch per add.
- **One signing is the target** (`‹cf: ruling id›`): shape (a) needs no rule change; shape
  (b) needs the change above.

**Templates.** A template is a preset on the phone that fills a standing record shape from
the machine's identity and what the person picks. It adds nothing to any format. First
candidates, for the grants plan to fix:

| Template | Record | Shape |
|---|---|---|
| These machines may open SSH to the new one | SSH admission, seat = the new machine | (b) |
| The new machine may open SSH to this one | SSH admission on an existing seat, as a new record (grant ids are never reused) | (a) |
| The new machine may use hosted models | Inference egress, seat = the new machine | (b) |

Not templated first: SSH signing, whose binding needs key and host-key fingerprints typed in.
No template sets approval at use; that stays at the seat with the enrolled factor. The
default is no grants: a machine with none works fully on a seat that does not enforce them,
and enforcement is off by default.

### Grant-set delivery

A grant set reaches a seat only as a file (`install.rs` :65-82). With grants on the add, the
new machine and every existing seat whose records changed need the new set.

| Way | Who holds the set on the way | Cost |
|---|---|---|
| File, as today | Whatever channel the person uses | None. One transfer per seat it concerns |
| The relay's coordinator carries it | A company machine holds every mesh's grant bindings in memory: host names, key fingerprints, user names | A wire addition on the coordinator protocol (append-only tags); the emission bound the source names as a precondition (`install.rs` :51-64); the relay's per-mesh copy. A new data stream to a company machine |
| Members carry it to each other over the mesh | Members only | A wire addition between seats; the same emission bound; one member still gets it by hand |

Each is its own plan with a Warrant, and neither is designed here. **Ruled (`‹cf: ruling id›`):** that
plan weighs members carrying it first, because it keeps grant bindings off company machines.

### The never-installed signing (closing it for the add)

The gap: the phone composes from what it signed. A machine added in a ceremony whose files
were never installed is carried into every later request and shown as unchanged. Accepted
for phone-compose's slice A only (`‹cf: ruling id›`); closing it for the add is a requirement
here. The gap is forgetfulness, not an attacker: the person holds the phone.

| Option | Closes or narrows | Cost |
|---|---|---|
| N1. The person types the fleet's installed epoch | Narrows: an unchecked claim | A field |
| N2. The phone reads the installed snapshot | Closes it for membership | A verify entry in the signing library: a guarded file and a rebuilt library, by name; and a snapshot carried back to the phone at each compose |
| N3. A join code: when the join step has verified and installed, it shows a short code computed from the installed snapshot and the machine's own endpoint id; the phone computes the same from the bytes it signed and takes the typed code | Closes it for the machine being added: only a join step that ran to the end on those bytes shows the code. It is not proof against an attacker, and need not be | A short rendering on both sides; a typed code, like the fingerprint in the other direction |
| N4. Pending adds: the phone keeps a list of adds it signed and has not seen a join code for, and every later compose makes the person keep or remove each one before the review | Closes the silent carry: nothing unconfirmed is carried without a decision | Stored state on the phone, in a new file (a Warrant row) |
| N5. A signed receipt from the machine, verified against the capability key the phone just signed in | Closes it cryptographically for that machine | A third transfer, machine to phone |

**Closing it is not optional.** The add does not ship without it. **Ruled (`‹cf: ruling id›`):** N3 with
N4, the join code with pending adds. That makes three entered steps at an add: the eight
words on the phone, the fingerprint on the machine, the code on the phone. A person who
skips the code leaves the add pending and must keep or remove that machine at the next
request. Other seats' installs are not covered; on a relay the coordinator delivers to them.

The phone can compute the code: it keeps each epoch's signed files under its Documents
folder (`ContentView.swift` :1059-1073). The pending record also stores the expected code,
so the check does not depend on those files still being there.

### Three plans the operator asked for

Each returns to the operator before any code. Plans 1 and 2 are written out below; plan 3
is still its own later session (L1). Plan 1 is in its second form; its choices were picked
on 2026-11-15, and its wording was approved by name the same day (`‹cf: ruling ids›`).
Plan 2 was rewritten on 2026-11-17 to the relay builder's first run and the picks after
it, and approved as behaviour the same day (`‹cf: ruling ids›`), with rule 8, choice 5 and
three smaller items still open (§Still open). The relay rule is no longer on
the path the onboarding hold waits for (`‹cf: ruling id›`), and neither is the join's
settings file (`‹cf: ruling id›`; §Size).

**1. The join's own settings file (`‹cf: ruling id›`).**

- **Warrant:** not a fix. Needed by everyone who adds a machine: three tables are typed by
  hand today. It commits us to a second source of daemon settings beside `config.toml`,
  with its own place in the precedence chain; to a small file format that the join step
  writes and the daemon reads; and to a second way for the mesh to be on. Cheapest
  alternative: printed lines to paste, which stay (the step still prints them, and the
  seat's first build ships exactly that).
- **Status:** every choice picked by the operator on 2026-11-15 (`‹cf: ruling ids›`),
  among the proposed options; the wording was approved by name the same day, at
  `e1196670` (`‹cf: ruling id›`). It replaces this plan's
  first form, in which the join step was a second writer of `config.toml`. The operator
  sent that form back with a direction (`‹cf: ruling id›`): the join writes a small file
  of its own beside the root key and the member list; the daemon reads it under
  `config.toml`, so what a person typed wins; a new join replaces it and the reverse step
  deletes it; whether the mesh is on follows from that file and the trust files, not from
  a table in `config.toml`; and the app stays `config.toml`'s only writer. The stated
  reason is that it is correct by construction, after asking how such state confusion is
  handled when a mesh is rebuilt. A direction is a target for this plan, not an approval
  of any sentence in it.
- **What carried over, and what did not.** The first form's proposed invariant sentence
  and headline were not approved and are withdrawn; that form is kept below as the
  alternative considered. Two of the operator's answers on it carry over as rules on what
  the join may write (`‹cf: ruling ids›`): mixed rings or missing coordinates refuse the
  whole write, and on a built-in ring an entitlement address given as an argument must
  equal that ring's own. The answer on leaving (`‹cf: ruling id›`) is superseded: it was
  about config items the join no longer writes. The question of a config that already
  holds some of the items no longer arises.
- **Review.** A reviewer from another model family read this text before the operator's
  answer (`‹cf: ruling id›`): BLOCK at `5e26e729`, then CLEAR on its fix at `694fe653`,
  with three non-blocking points folded here. It reads this fold before any approval by
  name. Nothing normative is edited: every sentence under "Proposed wording" is proposed.
- **Sites** are `main`'s at `7fb7e168`. `origin/main` was `09a8ab52` when this was written
  (2026-11-14); no path this plan cites differs between the two (`git diff --stat`).

**Choices in this plan, each picked by the operator on 2026-11-15.** A pick selects among
the proposed options; it approves no sentence. The wording returned, and was approved by
name the same day. The text
is written for the selected answers. Every option not selected stays below, marked so,
for the record. A and B had complete alternative wording; C2 and D's `mesh/` alternative
were directions, not approval-ready variants. E and G are the base contract above; F and
H below govern only plan 1's proposed re-join. Eight picks are this plan's
recommendations; H's is not.

| | The choice | Selected | Where |
|---|---|---|---|
| A | How a typed coordinator list and the join's coordinator combine | A1 (`‹cf: ruling id›`), per coordinator id: a typed entry wins for its id and others sit beside the join's. A2 not selected | §Precedence |
| B | Whether the file also names the root it was written for | Yes (`‹cf: ruling id›`): `root_sha256`, and the start refuses on a mismatch | §The file |
| C | The desktop app's relay picker on a machine with no `[mesh]` table | C1 (`‹cf: ruling id›`): keep the writer's refusal in the first build; correct the pane's copy, which goes to the operator before it ships. A picker that needs no `[mesh]` table is planned after, as an owed item (`‹cf: owed id›`). C2 not selected | §The app |
| D | Where the file sits: beside `config.toml`, or in `mesh/` beside the root key as the direction's words had it | Beside `config.toml` (`‹cf: ruling id›`): `<state_dir>/join.toml`. `mesh/` not selected | §The file |
| E | Exclusion for the base join, leave and daemon startup | E1 (`‹cf: ruling id›`): refuse while the daemon or another lifecycle command holds it. E2 not selected; planned after, as an owed item (`‹cf: owed id›`) | §What the machine does with what it receives |
| F | A same-root candidate older than the installed snapshot | F1 (`‹cf: ruling id›`): refuse before mutation. F2 not selected | §Join, a rebuilt mesh, leave |
| G | Typed trust paths and deletion ownership, in the base too | G1 (`‹cf: ruling id›`): refuse non-default paths; delete only proven join-installed files. G(b) (`‹cf: ruling id›`): a snapshot the courier replaced stays the join's while it verifies under the recorded root. G2 and G(a) not selected | §What the machine does with what it receives |
| H | A re-join that would change the snapshot while an earlier join file exists | H2 (`‹cf: ruling id›`), not the plan's H1: refuse the whole command before mutation; the person leaves, then joins fresh. An identical-snapshot settings repair stays allowed. H1 not selected | §Join, a rebuilt mesh, leave |

**The file.**

- **Where (choice D, selected `‹cf: ruling id›`):** `<state_dir>/join.toml`, beside
  `config.toml`. The path is fixed:
  no config key moves it. The direction's words put the file beside the root key and the
  member list, which is `<state_dir>/mesh/`. **Selected, as recommended:** beside
  `config.toml` instead, for a reason found in the Windows custody code.
  - A file below the state directory's own level is read through a reader that also
    judges its directory and, when the file is absent, the first directory above it that
    exists (`crates/proxenos-ipc/src/file_acl.rs` :857-917;
    `crates/proxenos-ipc/src/dir_custody.rs` :441-461).
  - The daemon has to know whether the mesh is on before it opens the store
    (`crates/proxenos-daemon/src/main.rs` :226-326, against :343), and the store's open
    is what creates and judges the state directory.
  - So in `mesh/` the read would run, on every Windows machine with no join file, where
    no such read runs today; and on a first start it would judge the state directory's
    parent, which nothing says is in custody (as read, not run).
  - `config.toml` avoids this by sitting at the state directory's own level. It is read
    on its handle, an absent one is simply absent, and the store then judges the
    directory and that file by name (`crates/proxenos-daemon/src/config.rs` :377-388;
    `crates/proxenos-store/src/lib.rs` :343-349). Beside it, the join file takes that
    rule whole. With no join file, an uncontended start keeps the same config and
    default behavior on every platform; the base exclusion changes concurrency, not
    those settings.

  **Not selected: the alternative, a direction and not an approval-ready variant:**
  `<state_dir>/mesh/join.toml`. It needs a
  read in two steps (on the handle before the store opens; its directory judged after),
  which is not designed here, including absence before the state directory exists.
  Its path and custody wording must return with that design. To a person the two are
  the same: one small file the join owns, replaced by a join and deleted by a leave.
- **Who:** the join step writes it and the leave step deletes it. Both are subcommands of
  the daemon binary that a person runs on the machine as the daemon's account. The running
  daemon never writes it and never re-reads it. The app neither reads nor writes it.
  G's ownership evidence covers this file too, including an interrupted replacement;
  its mere presence is not permission for leave to delete unrelated by-hand state.
- **What it holds, exactly.**

  | Item | Present when | Where the value comes from | Checked before the file is written |
  |---|---|---|---|
  | `[coordinator]`: `endpoint_id` and `relay_url`. At most one | The phone sent complete coordinates | The relay's coordinates from the phone, which are unsigned | The id is 64 hex characters, is a member of the snapshot the join just verified, and is not this machine. The relay address equals, in the canonical form the snapshot uses, an entry of that snapshot's signed relay set |
  | `[entitlement]`: `url` and `managed_suffixes`, always both. At most one pair | The join resolved a pair (the cases below) | A pair built into the join step, picked by the coordinator's signed relay address; or a pair the person gave and confirmed | The pair and the effective relay set are checked together; below |
  | **Choice B:** `root_sha256`, 64 hex characters | Always | The SHA-256 of the root public key the person just confirmed | — |

- **Nothing else, by name:** no key of the `[mesh]` table (`root_pub_path`,
  `snapshot_path`, `relay_urls`, `relay_selection`, `verifier_policy`, `lan_discovery`,
  `[[mesh.peers]]`, any `serve_*` key, the entitlement table's `refresh_secs`) and nothing
  from outside it. The direction names the coordinator entry and the entitlement pair
  only. A file with any other key refuses the daemon's start, so a later item is a change
  to the invariant's list, deployed binary first.
- **A join can write a file with neither item:** a mesh with no relay, where no
  coordinates were sent and the default pair stands. The file is still written, because
  its presence is what turns the mesh on (below).
- **A narrowing kept from the first form.** For a mesh with no relay, the local-discovery
  key and this machine's peer entries are printed, not written. A person who pastes them
  types a `[mesh]` table of their own. The path the onboarding hold waits for has a relay
  and needs neither.
- **It is settings, not trust.** The file is unsigned and has the standing `config.toml`
  has: whoever can write it is already inside the daemon's account. It authorizes
  nothing. A coordinator it names must still be a member at the daemon's own admission; a
  relay outside the signed set is still stripped. Its one consequential value is the
  entitlement address, which is where the root's public key is sent; that is why the
  checks below run before it is written.
- **Choice B, the root it was written for.** The direction's reason was state confusion
  across a rebuilt mesh. One such state is reachable without the join step: a person
  replaces the root key and the snapshot by hand (today's way) on a machine that still
  holds an earlier join's file. The daemon would then ask the earlier mesh's coordinator
  for snapshots and, for a custom pair, send the NEW root's public key to the earlier
  mesh's entitlement address. **Selected (`‹cf: ruling id›`), as recommended:** the file
  names its root, and the daemon refuses to start when that is not the root it pins, naming re-join or leave when G's
  ownership contract permits them, otherwise the by-hand repair required.
  The cached voucher is already judged against the pinned root in the same way
  (`crates/proxenos-mesh/src/endpoint.rs` :204-211). The comparison is with the root the
  daemon actually pins, a typed `root_pub_path` included. Cost: one field in the file,
  one in the supervisor's config, and one comparison (where it sits is step 5 below).
  **Not selected: the alternative,** no such field: the direction's two items only, and the
  state above a stated residual of by-hand installs. Under it, the three clauses that name
  the root would be dropped from the proposed wording (listed there) and nothing else
  would change.

**Precedence.**

- **The chain** is `flag ▸ env ▸ config.toml ▸ the join file ▸ default`, for these two
  items only. Both are file-only today (no flag and no environment variable,
  `crates/proxenos-daemon/src/config.rs` :73-78), so in practice it is `config.toml`, then
  the join file, then the default.
- **The entitlement pair is one item.** If `config.toml`'s `[mesh.entitlement]` sets
  `url` or `managed_suffixes`, the typed table supplies both, a missing one resolving to
  the daemon's default exactly as today (`crates/proxenos-daemon/src/entitlement.rs`
  :77-87), and the join's pair is not used. If it sets neither, the join's pair applies.
  The pair is never split across the two files: an address and its relay suffix belong to
  one ring, and a split would send one ring's voucher request to another ring's address.
  `refresh_secs` is never in the join file and is read from `config.toml` as today.
- **Choice A, the coordinator.** `[[mesh.coordinators]]` is a list, so "the typed value
  wins" has two readings.

  | | The rule | What it gives | What it costs |
  |---|---|---|---|
  | A1 — selected (`‹cf: ruling id›`) | Per coordinator id. The join's entry is one more configured coordinator. A typed entry with the same `endpoint_id` wins for that id (its `relay_url` is used); other typed entries are polled beside the join's | A typed entry for a different id does not hide the join's entry. The merge compares decoded ids and omits the join's entry if any typed id matches, leaving the typed list unchanged; static entries then win over directory-learned twins (`crates/proxenos-mesh/src/supervisor.rs` :2676-2680, :2714) | A stale typed hint for the same id still wins and can prevent contact. A person cannot remove the join's configured id from `config.toml`; they leave, or join again with other coordinates (under H2, only with an export identical to the installed snapshot; otherwise leave, then join) |
  | A2 — not selected | The whole configured list. A typed `coordinators` key, an empty array included, replaces the join's entry | A person can suppress the join's configured bootstrap entry or supply their own static set. Directory-derived coordinators remain possible | A typed entry left from an earlier mesh can hide the only useful bootstrap coordinator. With no other reachable or directory-learned coordinator, later adds and removals do not arrive until the lines are repaired |

  **Selected: A1,** as recommended. A2's one changed sentence of the proposed wording stays
  there as the not-selected variant.
- **The daemon says which source supplied each item:** one line at start for the
  coordinator list and one for the entitlement pair, naming the source (`config.toml`, the
  join file, or the default) and not the value. A list drawing from both files names
  both sources; a typed entry that overrides the join's only entry names the typed
  source. This line describes the configured list, not later directory discovery.

**How the daemon's start-up reads it.**

1. The base contract's exclusion is already held, before any settings read or mutable
   state preparation. `config.toml` then uses today's loader
   (`crates/proxenos-daemon/src/main.rs` :197; `config.rs` :385-404).
2. The join file is read at the same point and through the same reader
   (`proxenos_ipc::read_trusted_file`, `config.rs` :387), before tracing is up and before
   the store opens, so a failure prints on standard error as a bad `config.toml` does.
3. One merge produces the effective mesh table, the value `main.rs` :224 holds: the typed
   table when there is one, with the join's items placed by the precedence above; or a
   table made from the join file alone.
4. The later mesh-setting readers consume the merged value with their existing semantics:
   every test of whether the mesh is on
   (`main.rs` :226, :233, :241, :255, :326, :366, :738, :802, :902, :1785),
   the entitlement settings (`main.rs` :1790; `mesh.rs` :57) and the coordinator list
   (`mesh.rs` :91-112). As read; the daemon's other readers of the mesh table were
   searched for and none was found outside `config.rs`, `mesh.rs`, `entitlement.rs` and
   `main.rs`. The base exclusion changes startup/store lock ownership, and the
   diagnostics named below change too; neither is an unchanged-code claim.
5. **The root check under choice B.** The comparison needs the pinned
   root, which the daemon first reads in the supervisor's start
   (`crates/proxenos-mesh/src/supervisor.rs` :4799). The comparison sits there, beside the
   cached voucher's own check against that root (:4805 on), and the expected value
   reaches the supervisor as one more field of its config. That is before the endpoint
   binds (:4989) and before the entitlement task starts (`main.rs` :1992, after the start
   returns at :1915). So under a file written for another root no coordinator is dialed
   and no voucher is asked for: the start fails first.

| The join file | `[mesh]` in `config.toml` | At start |
|---|---|---|
| Absent | Absent | The mesh is off, as today |
| Absent | Present | Today's mesh settings and defaults, with the base contract's earlier exclusion. In an uncontended start the mesh behaves as before; a concurrent lifecycle operation now refuses before any stale settings read. The builder pins both |
| Present | Absent | The mesh is on. The join's items, then defaults. The pinned root is required, as it is under a `[mesh]` table |
| Present | Present | The mesh is on. Typed settings win as above; every other `[mesh]` key is the typed table's |
| Unreadable, not UTF-8, malformed, holding an unknown key, or (Windows) out of custody | Either | The daemon refuses to start, naming the file and recovery: re-join or leave if ownership permits, otherwise repair the by-hand state. It is never dropped: dropping it would turn the mesh off, or change where the root's public key is sent, without a word. This is the config file's own doctrine (`config.rs` :372-375) |
| Present, and the effective root key is absent | Either | The daemon refuses to start, as it does today for a `[mesh]` table with no root (`crates/proxenos-mesh/src/supervisor.rs` :4799; `main.rs` :1915-1917). Under E and G, a stopped, serialized join writes the file after installing its root, and leave deletes the file before its owned root. That order prevents this state from an interrupted command alone. A by-hand deletion or later typed-path change can still create it; power-loss durability needs the builder's own evidence |
| **Choice B:** present, written for another root | Either | The daemon refuses to start, naming re-join or leave subject to G's ownership checks, or the necessary by-hand repair |

**What "the mesh is on" means.** Today: `config.toml` has a `[mesh]` table. Proposed: it
has a `[mesh]` table, OR the join file exists. Either way the pinned root is required at
start, as today, and a build without the mesh refuses either loudly (`config.rs` :841). A
machine joined this way needs no `[mesh]` table, and a leave leaves none behind.

Considered and not proposed: "the mesh is on when a root key is installed". It needs no
file at all, but a machine whose owner turned the mesh off by deleting the table, leaving
the trust files in place, would turn on at the upgrade.

**Windows custody.** Written for choice D as selected (beside `config.toml`).

- The join file takes `config.toml`'s rule whole. It is judged by the file rule on the
  handle it is read through, before the config layer uses it (owner the account, SYSTEM
  or Administrators; allow entries naming only the account and SYSTEM;
  `crates/proxenos-ipc/src/file_acl.rs` :821; `docs/architecture/invariants.md` :264-273).
  It becomes a sixth name in the store's checked files, so the store's open judges it by
  name as well (`crates/proxenos-store/src/lib.rs` :343-349).
- **What refuses:** a file that fails that rule, and any read failure other than NotFound.
  Only NotFound is absent, and its absence is trusted on the ground `config.toml`'s is:
  the state directory's own custody, which the store judges by the directory rule. A
  refusal refuses the daemon's start.
- It is read once at start and never polled, so the invariant's later-poll clauses do not
  apply to it.
- **Creation is in custody from birth:** a temporary file in the state directory, made
  through `proxenos_ipc::create_custody_file` (`file_acl.rs` :504-507), then renamed over
  the target. That creator grants the daemon's ACCOUNT and SYSTEM, which is what the
  store's check by name requires of `config.toml` and would require of this file
  (`crates/proxenos-store/src/lib.rs` :225-229); it exists for a file proxd writes and
  later trusts. The transport key's creator (`create_owner_only_file`, :493) grants the
  file's OWNER instead, which differs for an elevated process and would then be refused.
  As read of those functions' own descriptions; the builder pins a file made this way
  against the store's open. The
  join step may run before the daemon ever has, so, after obtaining the base
  exclusion, it makes the state directory in the custody the store would give it;
  its install of the trust files needs that already.
- **On macOS and Linux no rule is added.** The read is a plain read, as `config.toml`'s
  is there (`crates/proxenos-ipc/src/dir_custody.rs` :326-328), and the file is created
  with the mode the join step gives the trust files.

**The entitlement address** (the direction, `‹cf: ruling id›`: a short built-in list, one
per ring; any other address shown and confirmed). Unchanged from the first form except
where a line says ruled.

- **What a wrong one costs. RUN** (the spike's case 8): the wrong host received the root's
  full public key and the machine's address at startup and on a forced refresh: two
  requests beside eleven relay denials in thirty seconds. **As read, not run for an hour:**
  transport failures and unusable answers retry hourly by default; a mint or typed
  refusal uses the configured refresh cadence, daily by default (`entitlement.rs`
  :218-228). Only an entitlement-class denial from a relay the resolved suffixes call
  managed triggers a forced fetch (:1942), at most once per relay per ten minutes, with
  pending requests coalesced (`crates/proxenos-mesh/src/supervisor.rs` :1117-1121,
  :1938-1970). A wrong relay suffix can hand the voucher to a relay that is not
  Proxenos's; the voucher is not a secret, and is useless without membership.
- **The list is pairs:** each ring is one entitlement address with the one relay suffix its
  vouchers go to. Today the daemon builds in one pair, production's, as defaults a config
  key overrides (`entitlement.rs` :43-48). The beta ring's pair is disjoint from it on
  purpose (`beta-2` `docs/beta/seat-config.toml`). Keeping them as pairs settles the
  spike's open point: the beta ring's suffix comes from the list.
- **The ring is picked from a signed relay address.** The coordinator's relay address has
  just been checked against the snapshot's signed relay set. If its host ends, label by
  label, in a listed ring's suffix, that ring's pair is used. The phone's unsigned
  coordinates can only choose among relay addresses the snapshot signs, so where the
  root's public key is sent is always a built-in pair or an address the person typed to
  confirm. The phone does not share the entitlement address at all.
- **The file records the pair the join resolved,** a built-in ring's included, even when
  it equals the daemon's defaults. The file then says what this join chose, and the
  daemon derives nothing.
- **The relay set matters as well as the coordinator.** The daemon fetches a voucher when
  ANY effective relay matches the resolved managed suffixes (`entitlement.rs` :193-201).
  Effective means the verified signed set intersected with a typed `relay_selection`;
  absent selection means all authorized relays (`config.rs` :199-203). So the join step
  reads `config.toml`, and only reads it. An unlisted coordinator host alone proves no
  dormancy. A suffix match classifies credential use, not who operates a host;
  authorization still comes from the signed set.
- **Mixed sets and missing coordinates: ruled (`‹cf: ruling id›`).** The settings are
  refused whole when effective relays exist but complete coordinator coordinates are
  missing; when the coordinator has no relay address, or its relay is excluded by the
  typed selection; when effective relays match more than one built-in ring; or when the
  coordinator matches no ring while another effective relay does. The join step never
  changes `relay_selection`.
- **The narrowing: ruled (`‹cf: ruling id›`).** On a built-in ring, an entitlement pair
  given as arguments must equal that ring's pair, or the settings are refused; one
  argument without the other is refused too. The typed confirmation remains for a relay
  of the person's own with their own entitlement service. Its reason is the voucher's
  issuer: a voucher signed by an issuer the relay does not pin is refused
  (`crates/proxenos-mesh-cert/src/voucher.rs` :486-519), and a different service address
  alone does not establish a different issuer.
- **What a refusal of the settings does.** Once the command has passed the base
  contract's exclusion and ownership checks (§What the machine does with what it
  receives) and the re-join preconditions below, the trust files are already verified and
  confirmed, and they are installed. No join file is written, so this join does not turn
  the mesh on. The step prints what is unresolved and the exact lines for the person to
  type into `config.toml`, the `[mesh]` table's own line included. A machine finished
  that way runs on a typed table, as machines do today. Under plan 1's proposed re-join,
  joining again with the same root after the cause is removed writes the file, subject
  to F1 and H2. The base build refuses that same-root retry. If a join file already
  exists, H2 has admitted only a snapshot identical to the installed one, so neither the
  snapshot nor the root changed (a re-join never replaces the root): a settings refusal
  leaves the earlier file and the installed snapshot as they were. A refusal of a precondition (the base contract's, F1's or H2's) comes before
  all of this and installs nothing.
- **Cases.** A pair is resolved even when it equals the defaults.

  | The effective relay posture and supplied coordinates | `[coordinator]` | `[entitlement]` |
  |---|---|---|
  | The complete coordinator's relay matches one built-in ring; no effective relay matches another ring | Written | That ring's pair. Other authorized relays outside the suffix receive no voucher |
  | No effective relay matches a built-in ring; complete coordinates and both custom entitlement arguments were supplied | Written | The supplied pair, after the typed confirmation |
  | No effective relay matches a built-in ring; complete coordinates and no entitlement arguments | Written | None: the defaults stand. Dormancy holds only when no effective relay matches the default suffix |
  | The effective relay set is empty and no coordinates or entitlement arguments were supplied | None | None. The file is written with neither item, and the no-relay lines are printed. A signed but deselected relay is not evidence that the signed set itself is empty |
  | Mixed rings, missing or incomplete inputs, or any case not above | No file is written | The refusal above |

- **The typed confirmation,** for a pair the person gave: the join step shows the address
  and the suffix, says in one sentence what that host will receive, and goes on only when
  the person types the address's host back. The address must be an `https` origin: a
  host, an optional port, and no user, path or query. For an unattended install the
  confirmation is an argument, as the fingerprint is; the same limit applies (a
  procedure, not a control).
- **What stays unsigned: the coordinator's id.** The snapshot does not mark which member is
  the coordinator. A wrong id that is not a member is refused before the write. A wrong id
  that is a member and not a coordinator passes the check; the machine then asks that
  member for snapshots and gets none, so later adds do not reach it until the person
  joins again with the right coordinates. When repairing with the phone's newer export,
  H2 requires leave, then join; an export identical to the installed snapshot still
  permits settings repair. It discloses nothing new: a member already
  holds the root key (RUN, case 8).

**The direction's cost, stated as asked.** The recorded choice (`config.rs` :196-197) is
"relay names are config, never compiled in"; it is written about the bootstrap relay list.
One entitlement address and one relay suffix are compiled in already. What this adds:

- a second ring's address and suffix in every daemon build, the released one included;
- a table of rings in the daemon, so a new ring means a new daemon release before a
  machine on it can join without the typed confirmation;
- no relay name: a relay is still named only by the signed snapshot.

The alternatives are: only production's pair built in, with every beta machine typing the
confirmation once (no new constant; one more typed step per tester machine); or the pairs
in a file shipped beside the daemon (nothing compiled in, but then a file on disk chooses
where the root's public key goes, which is weaker than a constant).

**Join, a rebuilt mesh, leave.**

- **The base contract comes first.** Choices E and G in §What the machine does with
  what it receives apply before any mutation, with or without this settings plan.
  Plan 1 adds the join file to the reads and mutations under that exclusion. It does
  not make deletion of disk files a way to stop a running mesh.
- **The order at a join, PROPOSED.** Take exclusion; read config and establish the
  actual trust destinations and ownership; refuse a different installed root; verify
  the incoming snapshot and this machine's keys; run the root-key confirmation. On
  a same-root retry, select the snapshot under F1 and apply H2 before any mutation.
  Check the coordinator, effective relay set and entitlement pair against that selected
  snapshot, with the arguments and typed selection; install only the permitted trust
  changes; then write the join file, last. A refused fingerprint writes nothing. A
  whole-command precondition refusal writes nothing either; an admitted command's
  settings refusal still installs trust as described above. Under H2, a command admitted
  while a join file exists has no snapshot change to install, and no re-join replaces
  the root.
- **The write is one atomic replacement:** a temporary file in the same directory, created
  in custody, synced, then renamed over the target, so a reader sees the old file or the
  new one and never a part (the idiom of `keyfile.rs` :298 and of
  `app/src-tauri/src/config_write.rs` :29-33). On an initial join with neither a typed
  `[mesh]` table nor a prior join file, the rename is the enablement commit point:
  until it, this join has not turned the mesh on. It is not an atomic commit of the
  trust files and settings together. Under H2 a command that finds a join file changes
  neither the snapshot nor the root. This command does not create a
  newer-snapshot/earlier-join-file combination; a mismatch already created outside the
  command can remain after refusal. H1's residual, not selected, is stated under H.
- **A new join replaces the whole file.** It never merges with the one before. With the
  same root, subject to F1 and H2, that covers a join whose settings were refused the
  first time (no file exists then) and, while a file exists, a coordinator that moved or
  a ring that changed with no newer snapshot. A change that comes with a newer snapshot
  while a file exists is leave, then join (H2).
- **A same-root re-join is PROPOSED only with plan 1.** It does not replace the root,
  and asks for the fingerprint again. The base refuses both the same root and a
  different one; its first build carries none of the retry rules below. Approval of
  this path would narrow the same-root refusal only. The ruled refusal to replace a
  different root, preserved below, does not change.
- **Choice F, which snapshot a re-join checks (F1 selected, `‹cf: ruling id›`).** Under exclusion, read and
  verify the installed snapshot at the effective path against the installed root and
  the same verifier policy used for the candidate. Only NotFound is absent; unreadable,
  out-of-custody or unverifiable installed bytes refuse the command before mutation.
  An absent snapshot permits the verified candidate (under H2, only when no join file
  exists). A higher candidate epoch selects
  the candidate. At equal epoch, identical signed bytes keep the installed snapshot
  and permit a settings retry; different bytes refuse before mutation, never choose a
  fork. The choice is the lower-epoch case:

  | | The rule | What it costs |
  |---|---|---|
  | F1 — selected (`‹cf: ruling id›`), as recommended | Refuse an older candidate before any trust or settings change; ask for the current or a newer export | A stale phone export cannot repair settings until the person obtains the current one |
  | F2 — not selected | Keep the verified installed snapshot when the candidate is older; resolve and check every setting against the snapshot that will remain | More checking and a clear report that the old export was not installed; its coordinates may no longer qualify |

  Under BOTH answers, the selected snapshot must name this machine's own endpoint id
  and capability key. Its membership judges the coordinator id, its signed relay set
  intersected with the typed selection judges the relay and ring, and that same set
  judges a custom pair. The settings are never validated against a discarded candidate.
  F2 does not permit a newer snapshot to be bypassed just because an older one names
  this machine. When F2 retains a newer installed snapshot, a settings refusal leaves
  that snapshot and any old join file as they were.
- **Choice H, an existing file during a trust update (H2 selected, `‹cf: ruling id›`;
  the plan had recommended H1).** One root hash does
  not bind a snapshot generation. With root R, an old file J1 and snapshot S1, a
  same-root retry could install S2 before a settings refusal or interruption prevents
  J2's rename. The two answers:

  | | The rule | What it costs |
  |---|---|---|
  | H1 — not selected (the plan's recommendation) | Accept S2 with J1 as a stated residual of an admitted same-root retry; report it on a returned settings refusal and give the repair below | A matching root hash can pass while the old coordinator or entitlement pair prevents the new mesh posture from working |
  | H2 — selected (`‹cf: ruling id›`) | If a join file exists and the selected snapshot would change the installed bytes, refuse the WHOLE command before mutation; require leave and then a fresh join | Even a harmless newer snapshot takes an explicit leave/join through this command; an identical-snapshot settings repair remains allowed |

  **Under H2, as selected.** While a join file exists, the command compares the
  snapshot selected under F with the installed snapshot's bytes before any mutation. If they
  differ, the whole command refuses: it installs nothing, the earlier file stays, and the
  message names the way on: keep the daemon stopped (E1), leave, then join fresh. That
  refusal is a precondition, not a settings refusal. An absent installed snapshot counts
  as a change (a reading of H2, for the operator to confirm at the approval by name):
  with a join file present and the snapshot deleted by hand, the command refuses, and the
  person leaves, then joins fresh. Leave completes in that state under G(b): it tolerates
  the owned snapshot already absent, as it does on a repeated leave, and removes the
  owned join file and the other owned files. If they are identical, the command
  is a settings repair: the snapshot and the root stay as installed, the file is
  replaced only when the settings pass, and a settings refusal leaves the earlier file and the installed
  snapshot as they were. This command does not create a
  newer-snapshot/earlier-join-file combination; a mismatch already created outside the
  command can remain after refusal. With no join file, H2 does not apply: a same-root re-join may
  install a newer snapshot and, if its settings are refused, writes no file (§What a
  refusal of the settings does). A by-hand or courier change made outside the command
  can still make an existing file stale beside a newer installed snapshot; an export
  identical to the installed snapshot repairs it by the settings repair above, and
  otherwise the person leaves and joins fresh. Wherever this plan names re-join as a
  recovery while a join file exists (choice B's refusal, the start-up table's refusals,
  A1's cost, a wrong coordinator id), H2 limits it to an export identical to the
  installed snapshot; otherwise the recovery is leave, then join.

  Under H1, not selected, if S2 changes to a ring disjoint from J1's suffix, the daemon starts with
  the mesh on but fetches no voucher for that ring, withholds any cached voucher there,
  and may fail to reach J1's coordinator. If an active relay still matches the old
  suffix, requests can instead go to the old entitlement address. This occurs without
  any typed override. A returned refusal prints that the earlier file remains; a crash
  cannot print it, so the recovery instructions must cover that case too.

  **H1's exact repair, not selected (kept for the record):** keep the daemon stopped, or stop it; obtain a current or newer verified
  export under the installed root with complete coordinates and the matching pair;
  correct any typed selection that caused the refusal; run re-join under exclusion;
  then restart. F's equal-epoch, identical-bytes rule (under either answer) allows the
  current snapshot to repair J1 without rolling trust back. Alternatively run leave to remove the owned
  join state and keep the daemon stopped until a fresh join; typed settings still need
  their stated manual handling. Neither answer governs a by-hand or courier change made
  outside the command; those can still make existing settings stale.
- **A rebuilt mesh** (a new root): ruled (`‹cf: ruling id›`). The join step keeps refusing
  to replace a root that is already installed, so on each machine a rebuild is the leave
  step and then a join. The leave deletes the file with the earlier mesh's trust files,
  and the join writes a fresh one. A rebuild in one command is flagged as an ease-of-use
  item to weigh with the restore and rebuild work (`‹cf: owed id›`); it does not block the
  public release. No one-step form is designed or sized here.
- **Leave.** Under the base exclusion, it first checks G's paths and ownership for all
  files it would remove. A failed check refuses without deleting even the join file.
  Once admitted, it deletes the owned join file first, then only the trust files the
  join installed. It does not write to `config.toml`. If it is interrupted after the
  first deletion, the mesh is off at the next start on a machine with no typed table,
  and running it again
  finishes. The machine's keys stay. Under H2 it is also the first half of a re-join
  that would change the snapshot while a join file exists: with the daemon stopped
  (E1), leave, then join fresh, then start the daemon. Where leave's ownership checks
  refuse, the by-hand handling it prints comes first.
- **What this retires.** In the first form, a machine that had left did not start its
  daemon until a person deleted a table by hand (RUN, the spike's row F2). A machine
  joined this way has no such table. A machine joined with the seat's first build does:
  its person pasted the printed lines, so it has a typed `[mesh]` table, and the row
  below applies to it until those lines are deleted.
- **What a person's typed settings do across a rebuild or a leave: they stay in force,**
  and the join and leave steps read `config.toml` and say so, printing the exact lines.
  They never change them.

  | Typed in `config.toml` | After a leave, or a join into a rebuilt mesh |
  |---|---|
  | A `[mesh]` table (with any key, or none) | The table still enables the mesh. If a successful leave removed the effective root because the join owned it, startup refuses for the missing root (the state demonstrated by RUN, row F2) until the person removes or repairs the typed table. A refused leave removes nothing. A pre-existing operator-managed root or a later typed path to one is never deleted on the table's say-so and can keep the mesh running at the next start; leave names that fact |
  | A coordinator entry naming the earlier mesh's coordinator | Under A1 a different id is polled beside the join's coordinator; a typed entry for the same id overrides its hint. If the old id is not a member, the machine's admission refuses its dial. A reachable host at that id can learn the machine's endpoint id, its address and that it runs a Proxenos mesh (RUN, the spike's case 8). Under A2, not selected, the typed list would hide the join's configured entry; later changes would stop arriving only if no other reachable or directory-learned coordinator supplied them |
  | An entitlement pair naming the earlier ring | It wins over the join's pair. A stale suffix disjoint from every active relay leaves fetching dormant and withholds the voucher (`entitlement.rs` :193-201, :442-451; `endpoint.rs` :118-123). Only when the configured suffix matches an active relay do requests go to the old address, with possible issuer rejection if its voucher reaches a relay that does not pin that issuer. The machine can remain unable to use its new ring. The join writes its checked file all the same, so deleting the stale typed pair and restarting is the repair |

**The app.** The app core stays `config.toml`'s only program writer, with its two keys,
and the invariant's sentence about the app's write surface is not edited. Its other read
of the mesh table finds the root key for the Fleet pane's fingerprint, and with no table
it uses the default path (`app/src-tauri/src/ceremony.rs` :305-333), which is right for a
joined machine. The default config the app writes at launch-at-login holds `http_listen`
only (`launchd.rs` :129-136; `systemd.rs` :666-673).

- **Choice C, the relay picker.** As read: the Fleet pane's relay picker reads and writes
  `[mesh].relay_selection`, and both treat a `config.toml` with no `[mesh]` table as the
  mesh being off. The write refuses with "mesh isn't configured in this file"
  (`app/src-tauri/src/mesh_config.rs` :93-99, :162-172), and when the daemon reports a
  mesh the pane says "No [mesh] table in (the path); the running daemon read a different
  config" (`app/src/lib/panes/FleetRelays.svelte` :163-165). On a machine joined this way
  there is no such table, so the picker is unavailable although the mesh is on, and that
  second sentence would be untrue.

  | | What | What it costs |
  |---|---|---|
  | C1 — selected (`‹cf: ruling id›`) | The first build keeps the app core's writer and its refusal; the pane's copy changes. An absent selection means every authorized relay, which is what a machine on one ring wants. A person who wants to choose relays types a `[mesh]` table with that key | The picker does not work until a table is typed, and that table keeps mesh enablement after leave; removing its effective root then stops startup (the row above). The pane must describe the missing editable table without claiming the daemon read a different config; its wording goes to the operator before it ships |
  | C2 — not selected; a direction, not approval-ready | The app core creates the `[mesh]` table to hold its key | A table nobody typed can then stop startup after a leave removes its effective root. This changes the app writer's standing refusal and needs its own design and wording before approval; neither is supplied here |

  **Selected: C1,** as recommended, as a stated limit of the first build; the pane's
  corrected copy goes to the operator before it ships. A selection that does not need a
  `[mesh]` table is planned after, as an owed item (`‹cf: owed id›`), with a design of its
  own; it is not attempted here.

**Rollback.** A daemon from before this change does not know the file. With no `[mesh]`
table it starts with the mesh off and says nothing about it, or refuses to start if grant
enforcement is armed (`crates/proxenos-daemon/src/grants.rs` :102-110). Rolling a joined
machine back therefore means pasting the printed lines into `config.toml` first. The join
step still prints them.

**What it removes from the build, and what it adds.** No number here is measured.

- **Removed, with the first form:** moving the app's guarded writer to where two binaries
  can call it; the daemon crate's edge to `toml_edit`; the shared config-writer lock; the comparison of
  whole existing items against resolved defaults, with its pinned cases (a partial
  entitlement table, an id-only entry, two entries); the config-item leave policy and
  its receipt; and that writer's byte-for-byte preservation pins. The app core's writer
  stays unchanged; C1 changes the relay picker's explanatory copy. G's trust-install
  ownership evidence is separate base work, not the withdrawn config-item receipt.
- **Added:** the file's parser and its atomic write; the merge at start and its seven
  cases; one more name in the store's checked files; choice B's comparison; the line naming each item's
  source; F's candidate selection with F1's older-candidate refusal, and H2's
  whole-command refusal; and the wording changes listed
  below. The base carries E's exclusion, the earlier startup ordering and G's
  destination/ownership contract even if this settings plan is not approved. Its
  guard mechanism and ownership evidence need the builder's design and demonstrations;
  they are not already supplied by `StateLock` or by a trust file's pathname.
- **Unchanged:** the ring table, the checks on the coordinator and on the pair, the typed
  confirmation, and the refusals the operator ruled.
- **The seat's builder is now two sessions** (§Size). The base part, which the operator
  has released, writes no settings and prints the lines. This plan is built by a later
  session with the submit to the relay door. The attended adds exercise the chosen
  lifecycle policy and the corrected picker copy. Neither join nor leave may change
  a person's `config.toml`; that remains a pin even without the second config writer.

**The alternative considered: a second writer of `config.toml`** (this plan's first form:
the three items written into the person's file under the app writer's lock, with
whole-item comparison). It loses on four counts.

- The join cannot tell an item it wrote from a matching item a person typed, so a leave
  can remove nothing safely, and a machine that has left does not start its daemon until
  a person edits the file.
- A rebuilt mesh meets the earlier join's items as if a person had typed them, and must
  refuse or compare.
- It needs rules for every partly filled table, each a refusal to pin.
- A second program writes a file a person edits, which needs a shared lock and a moved
  writer.

What it has that this plan lacks: one file to look at, and a relay picker that works
without a typed table. A marked block inside `config.toml` was also weighed: it is still
a second writer of the person's file.

**What this file needs from the coordinator-roles design.** That design (the
coordinator on by default in the daemon; what a member with no capability key means on a
seat) is another session's, under two directions of the operator (`‹cf: ruling ids›`). It
has been told, through the arbiter, that the join's one coordinator entry lives in this
file. Its default-on part does not hold this plan. Four questions for its text:

1. On a hosted relay, does a seat still need one static coordinator entry, and is that
   entry first contact only or the lasting source?
2. Does the coordinator's identity become checkable against signed data? Today the
   snapshot does not mark it, so the join can only check membership. If it becomes
   checkable, the join checks the phone's coordinate against it and that residual closes.
3. Does a default-on coordinator, or a bound on how many a seat polls, need more than one
   entry in this file, or any other item the join writes? Either is a change to the list
   in the proposed wording.
4. A switch on one host (coordinate here or not) is a person's setting. It belongs in
   `config.toml` and never in this file.

That design's first read (a report of its own session, 2026-11-14, not re-read here) bears
on three of these. The member set has no public way to ask whether a member has no
capability key, so question 2's check cannot be made as built. A coordinator client made
from a static entry is not closed when its coordinator is revoked, and the join's entry is
a static one in that sense. And a relay box of the basic tier runs no coordinator.

**A mesh on a basic-tier relay** (the tier ADR 0028's text calls free; not built). The
relay box runs no coordinator there (that ADR's amendment, decision 12), so the file
holds no hosted coordinator. It holds a `[coordinator]` only if one of the mesh's own
machines coordinates and the phone names it, and the entitlement pair of that tier's
ring once that ring has one. The ruled refusal for missing coordinates was written for
relays that keep a member list. What it does on a basic-tier ring, and that ring's pair,
belong to that tier's plan, with the by-hand copy the operator placed there
(`‹cf: ruling id›`). This plan decides neither.

**Proposed wording.** None is edited until the operator approves it by name. The text
below is written for the answers selected on 2026-11-15: A1, B (its three clauses that
name the root are in the text, no longer in brackets), D beside `config.toml`, E1, F1,
G1, G(b) and H2. Each not-selected alternative is stated beside it, for the record;
selecting an answer approved no sentence. C2 and D's `mesh/` direction never had
completed wording. The base contract's approval stands separately from plan 1.

1. `docs/architecture/invariants.md`, the launch-defaults bullet (:3257-3343), four edits.

   (a) Its headline (:3257-3258) becomes:

   > **The daemon's launch defaults come from two files and no third: the config file,
   > which is the ONE sanctioned daemon-behaviour addition outside 8.1/8.2 (v1.0/8.6),
   > and, under it, the join's own settings file (join-ceremony).**

   (b) "Precedence is **flag ▸ env ▸ file ▸ default**" (:3260) becomes:

   > Precedence is **flag ▸ env ▸ file ▸ join file ▸ default**

   (c) "`[mesh]` (presence IS enablement)" (:3267-3268) becomes:

   > `[mesh]` (presence IS enablement, as the join file's is, below)

   (d) A new paragraph before "Impl:" (:3343). The sentences about the app's write
   surface (:3336-3343) stay as they are.

   > **The join's own settings file** (`<state_dir>/join.toml`, a fixed path beside the
   > config file) is the ONE other source of launch defaults, and it sits UNDER the
   > config file: flag ▸ env ▸ `config.toml` ▸ the join file ▸ default. Only the join
   > step writes it, replacing it whole, and only the leave step deletes it; both are
   > subcommands of `proxd` that a person runs on the machine as the daemon's account,
   > never the running daemon and never the app. It holds at most ONE `[coordinator]`
   > (`endpoint_id`, `relay_url`) and at most ONE `[entitlement]` pair (`url` with
   > `managed_suffixes`, always both), and `root_sha256`, the SHA-256 of the root key it
   > was written for, and nothing else; an unknown key refuses startup. Its presence IS
   > enablement, as the `[mesh]` table's is: the mesh is on when either exists, and the
   > pinned root is then required as before. What a person typed wins. A
   > `[mesh.entitlement]` table that sets `url` or `managed_suffixes` supplies the whole
   > pair; the pair is never split across the two files. A `[[mesh.coordinators]]` entry
   > wins over the join's for the same `endpoint_id`, and other typed entries are used
   > beside it. The join step writes the file LAST, after the root-key confirmation, the
   > selected snapshot's verification and the permitted trust files' install, and only
   > values it has checked against the snapshot that will remain installed: the
   > coordinator's id is a member of it and not this machine; its
   > relay address is in that snapshot's signed relay set; the entitlement pair is a
   > built-in ring's, picked by that signed relay address, or one the person typed to
   > confirm. Mixed built-in rings in the effective relay set, missing coordinates when
   > effective relays exist, or incomplete coordinates, a coordinator
   > relay excluded by `relay_selection`, an unlisted coordinator with a built-in ring
   > elsewhere in the effective set, and an argument pair that disagrees with the
   > selected built-in ring refuse the settings whole: no file is written. With no
   > effective relays, no coordinates and no entitlement arguments, an otherwise empty
   > file is written, naming its root, and enables the mesh. An absent file
   > is ordinary. A file that is unreadable, malformed, written for another root or
   > (Windows) out of custody refuses startup; it is never dropped. The daemon reads it
   > once, at start, and gains no write and no re-read. No new authority, no audit kind.

   **PROPOSED base contract, separately approvable even without the paragraph above.**
   It is inserted, as written for the selected answers, before "Impl:" (:3343) in the
   launch-defaults bullet named in 1, even if plan 1 is not approved (after (d)'s
   paragraph when that is approved too):

   > Join, leave and daemon startup share exclusion over the same state directory.
   > Startup takes it before the first settings or trust read and any mutable state
   > preparation, and holds it for the daemon's lifetime without a gap at store open.
   > Join and leave hold it from their checks through their mutations. A busy refusal
   > precedes every mutation; the person stops the daemon before either command. The
   > base join refuses ANY installed root, including the same root, and writes no
   > config keys. The commands refuse relative or non-default root or snapshot paths,
   > and the grant set's when the join places one.
   > Leave removes only files proven installed by the join and config keys the join
   > wrote; absent or ambiguous ownership evidence refuses before deletion. A snapshot
   > or grant set replaced at its recorded destination stays the join's while it
   > verifies under the recorded root; the root stays the join's only while its bytes
   > are the recorded root's. A
   > pre-existing operator-managed file is never adopted or deleted. The builder's
   > ownership evidence must survive interruption and later commands; its format and
   > custody require their own explicit design before deletion ships. With no such
   > evidence, the fallback is refusal and printed by-hand handling.

   Under E2, not selected and planned after as an owed item (`‹cf: owed id›`), the stop
   sentence would be a direction to design coordinated shutdown before the same
   excluded sequence, not permission to mutate a live daemon's trust. Under G(a), not
   selected, replace the sentence "A snapshot or grant set replaced … the recorded
   root's." with: "A file the join installed stays the join's only while its bytes are
   the ones the join installed; leave refuses, before any deletion, when an owned
   file's bytes have changed." Under G2, not selected, replace the non-default-path refusal with:

   > The commands use the daemon's effective absolute trust paths, refusing
   > relative or ambiguous destinations.
   > Installed-root and snapshot checks use those paths; only recorded join-installed
   > destinations may be changed or deleted, never an unrelated file named by a later
   > config edit.

   **PROPOSED addition only with plan 1's re-join:**

   > A same-root re-join verifies the installed and candidate snapshots under one
   > policy and refuses an older candidate before mutation. At equal epoch it retains
   > identical signed bytes and permits settings repair; different bytes refuse.
   > An unreadable or unverifiable installed snapshot refuses; only NotFound is absent.
   > Every settings check uses the selected snapshot that will remain installed,
   > including its binding of this machine's own keys. A different root still refuses.
   > The final settings rename commits initial enablement only when no typed mesh table
   > or prior join file exists; it is not a transaction over trust and settings together.
   > If a join file exists and the selected snapshot would change the installed bytes,
   > the whole command refuses before mutation and requires leave followed by a fresh
   > join. An absent installed snapshot also counts as a change while a join file
   > exists; leave tolerates a proven-owned snapshot already absent, subject to its
   > other checks. An identical-snapshot settings repair remains allowed. This refusal
   > installs nothing.

   Under F2, not selected, replace the older-candidate refusal with: "For an older
   candidate, retain the verified installed snapshot and validate every setting and
   this machine's keys against that retained snapshot; never use the discarded
   candidate for those checks."
   Under H1, not selected, replace the four sentences "If a join file exists … This
   refusal installs nothing." with H1's residual and repair: "On an admitted retry, a
   settings refusal or interruption can leave a newer snapshot with the previous join
   file. The root hash does not detect that mixed generation; its old coordinator or
   pair can prevent relay use. Keep the daemon stopped, obtain the current or a newer
   export and complete matching inputs, repair any conflicting typed selection,
   re-join, then restart; an equal, identical snapshot permits that repair. A returned
   settings refusal names the old file that remains."

   Under choice A2, not selected, the sentence "A `[[mesh.coordinators]]` entry wins …
   beside it." becomes: "A `coordinators` key in `[mesh]`, an empty array included,
   replaces the join's configured coordinator; directory-derived coordinators remain
   possible." Under choice B's alternative, not selected, the three clauses that name
   the root are dropped: ", and `root_sha256`, the SHA-256 of the root key it was
   written for," ", naming its root," and ", written for another root". Choice D's
   other location has no approval-ready replacement paragraph here.

2. `docs/architecture/invariants.md`, the mesh bullet (:4756-4758). "Mesh configuration is
   the `[mesh]` table in `<state_dir>/config.toml` (file-only launch defaults; table
   presence = mesh on; a mesh-less build refuses a `[mesh]` config loudly)" becomes:

   > Mesh configuration is the `[mesh]` table in `<state_dir>/config.toml` and, under it,
   > the join's settings file (file-only launch defaults; the presence of either = mesh
   > on; a mesh-less build refuses either loudly)

3. `docs/architecture/invariants.md` (:4629-4630). "runtime enablement stays config-gated
   (`[mesh]` table presence = mesh on)" becomes:

   > runtime enablement stays file-gated (the `[mesh]` table's presence, or the join
   > file's, = mesh on)

4. `docs/architecture/invariants.md`, the Windows custody bullet, three phrases
   (:264-273). "and `config.toml` are judged by the file rule before SQLite or the config
   layer uses them" becomes "`config.toml` and the join's settings file are judged by the
   file rule before SQLite or the config layer uses them". "`config.toml`, the mesh root,"
   becomes "`config.toml`, the join's settings file, the mesh root,". "`config.toml`'s
   directory is the state directory" becomes "`config.toml`'s and the join file's
   directory is the state directory". "The four mesh and ssh files" stays four.

   Under choice D's other direction the file would be a fifth mesh and ssh file there.
   Its two-step read, including first-start absence, needs a sentence written with that
   design before approval. Any durable ownership evidence chosen by the base builder
   also needs its own custody wording; the current four-file list does not silently
   cover a new record.

5. `CLAUDE.md`, two checklist headlines under Audit & identity, each given as it would be
   wrapped (that file holds a bullet to four lines):

   > ```
   > - Daemon launch defaults live in exactly TWO files: `<state_dir>/config.toml`
   >   (flag ▸ env ▸ file ▸ join file ▸ default; the app core its only program
   >   writer, KEY-SCOPED: `http_listen` + `[mesh].relay_selection`) and, UNDER it,
   >   the join's own `join.toml` (one coordinator + the entitlement pair).
   > ```

   > ```
   > - Windows state-dir custody: the state dir and store files (by name), and
   >   `config.toml`, the join file, the mesh trust chain and `ssh\host-pins` (on
   >   the read handle) are judged (owner + DACL) before use; only NotFound is absent.
   > ```

   **PROPOSED base headline, separately approvable without plan 1** (with the base
   contract's paragraph in 1), under Audit & identity, wrapped as it would be:

   > ```
   > - Join, leave and daemon startup share exclusion before reads or mutations;
   >   base join refuses installed roots and uses default trust paths; leave
   >   removes only proven join-owned files.
   > ```

6. `.claude/rules/mesh.md`, three phrases. "runtime `[mesh]`-table-gated" becomes "on at
   runtime by the `[mesh]` table or the join file". "`[mesh]` config is file-only" becomes
   "mesh config is file-only (`[mesh]`, and under it the join file)". "arming without
   `[mesh]` refuses startup" becomes "arming with the mesh off refuses startup".

7. `docs/architecture/invariants.md`, three more sentences that name the table where they
   mean the mesh being on. In the launch-defaults bullet (:3282-3284), "startup refuses on
   a non-canonical uuid, without `[mesh]`, when it names THIS seat" becomes "startup
   refuses on a non-canonical uuid, with the mesh off, when it names THIS seat". In the
   grant plane's bullet (:5756), "`enforce != "off"` with no `[mesh]` table REFUSES
   STARTUP" becomes "`enforce != "off"` with the mesh off REFUSES STARTUP". In the Fleet
   pane's bullet (:3383-3384), "a daemon without `[mesh]` renders the friendly empty
   state" becomes "a daemon with the mesh off renders the friendly empty state".

8. **Read and left as they are, because they stay true:** `invariants.md` :4886, :4898, :4977 and
   :5297, which already say "mesh off";
   `.claude/rules/app-distribution.md`'s "their one write", which is about the app.

9. **Text in code, for the builder, not normative:** the two refusals that tell a person
   to add a `[mesh]` table (`grants.rs` :104; `config.rs` :606-608) should name the join
   as well; the comments that say table presence is enablement (`config.rs` :54, :73-78,
   :835, :985; `main.rs` :220, :898). The mesh-less refusal (`config.rs` :844-846) must
   name the actual enablement source and offer a mesh-enabled build or the applicable
   leave/by-hand repair, never removal of a typed table that does not exist.

- **Starting the daemon is still an act.** On macOS and Linux it is the service manager's
  verb. On Windows a seat is a hand-built task today (`tools/fleet/test-mesh.md` :100-112;
  the stop order in the re-root runbook §3), so a Windows join is not one step until that
  seat has an installer. Stated, not solved here; ruled not a condition of the hold and
  filed as an owed item (§Deferrals).
- **What the builder pins,** each proved to discriminate:
  - the base E and G cases named above, without any join settings file: startup versus
    leave in both orders, join versus leave, busy refusal before any mutation, first
    directory creation under exclusion and custody, and no release/reacquire gap;
    the base refuses a same-root join even if plan 1 is never approved;
  - G1's path policy and G(b)'s deletion ownership, default paths included: a
    pre-existing operator-managed file survives, an unrecorded later path is never
    deleted, missing/ambiguous ownership refuses before any deletion, and an
    interrupted owned leave can finish without touching unrelated files;
  - every refusal of the settings (a non-member id, this machine's own id, a relay
    address outside the signed set, mixed rings, missing coordinates, a deselected
    coordinator relay, an argument pair against a built-in ring, an unlisted address
    without the typed host, a non-`https` address), and that a refusal writes no new
    file; the no-effective-relay/no-coordinate/no-argument success writes a file
    containing `root_sha256` and neither settings item instead;
  - each row of the start-up table, the unknown key and (choice B) the other root
    included; a mesh-less build with only the join file refuses and names that source;
  - under B, a typed root override is the root actually compared, and a mismatch
    refuses before any coordinator dial, endpoint bind or voucher request;
  - that a machine with a `[mesh]` table and no join file keeps today's settings and
    defaults on an uncontended start, alongside E's changed contention behavior;
  - the pair's precedence for typed `url` alone, `managed_suffixes` alone,
    `refresh_secs` alone and neither pair key; typed cadence stays separate. Under A1,
    selected, a typed match by decoded id omits the join's entry without changing the
    typed list (A2's empty-list pin, not selected, is not owed);
  - the two source lines at startup name only sources, never values, and a configured
    coordinator list with contributions from both files names both;
  - F1's older-candidate refusal before mutation (F2's retained-snapshot checks, not
    selected, are not owed); equal-epoch identical bytes permit repair, different bytes
    refuse; an unreadable or invalid installed snapshot is not treated as absent;
  - H2, with a join file present: a re-join whose selected snapshot would change the
    installed bytes refuses the whole command before any mutation, with every file
    unchanged, the old join file included; an identical-snapshot settings repair
    succeeds and replaces the file, and its settings refusal leaves the file and the
    snapshot unchanged. A join file present with the installed snapshot absent refuses
    the same way (the reading under H), and leave then completes. With no join file, a
    same-root re-join that installs a newer snapshot and is refused its settings writes
    no file. (H1's residual pins, not selected, are not owed);
  - that an interrupted settings write leaves the old file or none. On an admitted
    leave, interruption AFTER the first deletion leaves the mesh off at the next start
    only when there is no typed `[mesh]` table. With a typed table, pin the effective-root
    outcome and the required manual handling instead;
  - on Windows, a file out of custody, by the read and by the store's open;
  - C1's copy no longer blames a different config for a joined machine without a table;
  - and that neither step changes a byte of `config.toml`.

**2. The relay rule: a snapshot door (`‹cf: ruling id›`).**

- **Warrant:** not a fix. Needed at every add by every mesh on a managed relay that keeps a
  member list: the paid relays and the testers' ring. Not by a mesh on a basic-tier relay
  (the tier ADR 0028's text calls free; below). No longer on the onboarding hold's path
  (below). It commits us to an amendment of ADR 0028 decision 7; one protocol name in an
  append-only registry; one request and its reply; one inbound port and one more key on
  each such relay box, the key's id told to every joining machine; a third intake on the
  slot's install gate, beside publish and re-evaluation; one final decision with pruning
  for every intake of that gate (built in the first run, below); a signature-only check in
  the certificate crate; a per-source limit in the transport, which also reaches the
  coordinator endpoint that relay boxes run today; and a relay behaviour that seats come
  to rely on. Cheapest alternative: the by-hand copy to an existing member, which is the
  first build and stays as the fallback.
- **Status: approved as behaviour on 2026-11-17** (`‹cf: ruling ids›`), from the plain
  words given with each normative text, with the debug-log escape hatch and the join
  step's refusal text added; the exact lines take effect once the arbiter's line check
  passes. The operator answered this plan's choices on 2026-11-14
  and, after the relay builder's first run, picked again on 2026-11-15
  (`‹cf: ruling ids›`; §The operator's answers): the door under its own key (2b); the
  root's signature checked before the epoch, through a signature-only check in the
  certificate crate; a per-source cap in the transport before the handshake, unsized, and
  (by a later answer) a relay setting of its own; and three more memory measurements, at
  the door's build, before rule 8 is picked. **Still open:** rule 8 (a bound on the
  transport's memory, or the residual); choice 5 (where a joining machine gets the door's
  id); the per-source cap's default and what an absent key means; and where the debug
  lines go and how long they are kept. No ADR, invariant, rule file or code is edited by
  this plan: the door's build lands them.
- **Review.** The text before the first run was read by a reviewer from another model
  family (`‹cf: ruling id›`); after its corrections were committed unchanged at
  `a56c544ae631a3412c6e8ec1e96bcc3950b2ca83`, the arbiter declared the verdict CLEAR under
  its own rule. On 2026-11-17 this plan was rewritten to the first run's results and the
  picks; that CLEAR covers none of the rewrite. A read-only outside round then read it
  (`‹cf: ruling id›`): BLOCK on one finding, fixed by hand; a follow-up round on the fix:
  BLOCK on one line, fixed; the arbiter checked that last fix by its own diff.
- **The onboarding hold no longer waits for the door** (`‹cf: ruling ids›`): it ends when
  phone-compose's slice A and the join with the config pasted by hand and the by-hand copy
  have shipped (§Size). The door continues as its own track.
- **Preconditions, ruled:** a dedicated security review of the door's listener, once its
  builder's change is complete, before any relay runs it, the beta relay included; the
  door's config is turned on nowhere before it. And one outside review round, once, at the
  door's build, whose brief also covers the slot fence the first run built
  (`‹cf: ruling id›`).
- **Why the first wording changed.** The operator was first shown "the relay admits a
  machine that presents a newer snapshot". The voucher reaches the relay as a bearer token
  on the relay connection, and admission decides from that token and the endpoint id
  (`crates/proxenos-agora/src/access.rs` :223-256, :417;
  `crates/proxenos-mesh/src/endpoint.rs` :95-103). A snapshot cannot ride that exchange.
  So the rule is a door into the existing ingest, and admission does not change.
- **Sites** in this plan are `origin/main`'s at `024850cbf1668655c44e17f4d3e847180e78a39b`,
  after the first run merged. Only `crates/proxenos-agora/src/{lib,slots,store}.rs` and the
  new `door.rs` differ from this PRD's base among the paths this plan cites (`git diff
  --stat 7fb7e168 024850cb`); `lib.rs` moved by three lines.

**What the spike ran (its case 3), and what it left unrun.**

- **A route on the relay's own server is closed** without a fork of the relay library. Read:
  its routes are fixed, its route builder is not public, and a handler cannot await a
  request body. Run: every would-be door path answers 404.
- **A door on its own listener works, with admission unchanged.** The joining machine
  submitted the snapshot that names it; the slot installed it; the machine then connected
  in the ordinary way and was admitted. Run beside it, each refused: an oversized request,
  an undecodable voucher, a voucher whose root has no slot, another root's snapshot, an
  older snapshot.
- **Unrun then:** anything off loopback (the spike dialed by loopback address); that the
  other members then receive the installed snapshot from the coordinator; a read deadline;
  a connection bound. The first run below took up the last two; off loopback is still
  unrun.

**What the relay builder's first run ran (R2).** Merged into `main` as #857
(`1b6d51ec09eb35e5e75d6aef44fe856b0b470b3d`) on 2026-11-16. Its report is a local record;
the figures here are the ones #857's description and commit messages also carry.

- **The instrument, for every figure in this plan unless a line names another:** the
  development Mac only (18 cores, arm64, Darwin 27.2.0); loopback addresses; a loopback
  relay; discovery by mDNS on that machine's LAN under a per-process test service name,
  never the production one; other work running on the same host (load averages 2 to 22
  during the final set; one control started at 122). The door was a vehicle that only
  test code constructs, at the run's commit `1fa1538b`, and it served nowhere. These are
  that rig's figures: none is a relay box's cost.
- **Built and merged:** the slot fence, a fix that makes every intake's final decision one
  step with pruning (below); the door as the run's vehicle, steps 1 to 9, with its pins;
  and the run's instruments, ignored by default, so the gate never runs them.
- **Not built, and not run:** each placed below (§The first run's carried list).

**The rule, in one sentence.** Today only a member of the snapshot the relay HOLDS can hand
it a newer one. The door also takes a newer snapshot from a machine that the SUBMITTED
snapshot names, once that snapshot verifies under the mesh's root.

`docs/future/0058` already records the first half as a structural fact with two accepted
residuals, and names the guard for relaxing it: a seat correcting the relay's view must be
in the view it proposes. The door is that relaxation, on its own listener, for a slot that
is already filled. Admission is not relaxed.

**How one submission is decided,** in this order, cheapest first. Steps 5 to 9 are the
door's intake of the standing gate. Written for the selected form and order; where the
first run's vehicle differs, the paragraph after the steps says so.

1. **Before the handshake,** the transport refuses a new connection from a validated
   source address that already holds its share of live connections (the per-source cap,
   a relay setting of its own with its own off; choice 3). **After the handshake,** the
   connection counts against one bound for the whole relay box; over it, the connection
   is refused. One request per connection, under one read deadline from accept to a
   complete request. The answer's write and the
   stream's shutdown are under a deadline too. The connection's permit is released on
   every exit path.
2. The request is a voucher and a snapshot. Its size is capped before anything is parsed.
3. The voucher verifies against the relay's pinned issuers: the standing check for a paid
   voucher.
4. The voucher's root names a slot that EXISTS. The door never creates a slot. Whether it
   is still registered and FILLED is decided at step 5, under the decision lock, so a slot
   pruned after this lookup is refused once, as detached.
5. Under the slot's decision lock, the one prune also takes, the gate reads the installed
   bytes and their current verified member set as one coherent state. A slot no longer
   registered, or empty, is refused. If the bytes are identical, it answers "already
   current" only when that set names the handshake-proven submitter; otherwise it refuses.
   This branch needs no verification: the raw bytes already live in the store.
6. For different bytes, the gate decodes them and checks the version and the authority
   claim, then verifies the root's signature under that slot's own root, and nothing
   more: a signature-only check in the certificate crate, before any member certificate.
   It uses the gate's policy and one clock sample for this candidate.
7. The signed epoch must be strictly greater than the installed epoch and not below the
   slot's epoch floor. Only bytes the root signed reach this comparison. This early check
   precedes the certificate pass; the final decision repeats it against the then-current
   state.
8. The gate completes the standing verification at the same clock sample, including
   revocation and duplicate-binding rules. Invalid certificates still drop. The resulting
   verified set must name the handshake-proven submitter. That set is the exact candidate
   the gate may commit; no second set is verified.
9. The final decision is the gate's one serialized decision, shared with every other
   intake, not a second copy of it: serialized with installs, re-evaluation and pruning.
   The slot must still be registered and filled. If another install made the bytes
   current, step 5's rule applies. Otherwise the candidate must still be strictly above
   the installed epoch and not below the floor, and the gate commits the exact set from
   step 8. Only that commit answers "installed". Every other outcome, a detached or newly
   empty slot and a concurrent newer epoch included, is the common refusal; the gate's
   internal reason and epoch never ride it.

**Where the first run's vehicle differs, and what the build changes**
(`crates/proxenos-agora/src/door.rs`; `store.rs` :749-837):

- **Steps 6 and 7 are in the other order.** The vehicle compares the payload's epoch
  before any signature: the certificate crate has no signature-only check, and that run
  could not add one. It never changed an answer, but it is a timing signal: a holder of a
  valid paid voucher, with no root signature, could learn the installed epoch and the
  floor by trying epochs. Accepted for the vehicle only (`‹cf: ruling id›`). The operator
  picked the order written above (`‹cf: ruling id›`), so the build adds the check.
- **Step 9 is a second copy.** The vehicle's final decision re-implements the publish
  path's serialized decision (`store.rs` :475-670) instead of sharing it, and its epoch
  refusal logs no `snapshot_rollback_refused` line. The build makes it one decision.
- **The answer has no deadline.** The vehicle writes its one answer byte and shuts the
  stream with no deadline (`door.rs` :292-293). In a reading of QUIC flow control, not
  run: a member holding a paid voucher who advertises a zero stream window holds its
  permit without bound, and the bound's worth of such members fill the door. The build
  puts both under a deadline.
- **Step 9's floor half is unpinned.** For a filled slot the floor never exceeds the
  installed epoch: a refill must reach the floor, and the fence stops a detached slot
  raising it. So no input tells that half apart, and no pin can. It is kept as defence.
  That reading is the arbiter's, provisional pending the build's review
  (`‹cf: ruling id›`).

**The gate's final decision: one step with pruning, for every intake. Ruled
(`‹cf: ruling id›`); built and merged in the first run.** The operator chose the widest of
the three ways this plan had put. It was the small addition the ruling allowed for, so
nothing returned to the operator.

- **Where:** the slot's one entrance to the gate (`crates/proxenos-agora/src/slots.rs`
  :316-350), so it covers the boot seed, a same-epoch re-evaluation and a member's publish;
  the door's intake takes the same lock (:368-378).
- **What:** "still registered" is decided under the gate's install mutex; the root's
  epoch floor is read there and raised inside the commit (`store.rs` :143-185, :475-670,
  :691-693); prune takes the slot's decision lock before it detaches a slot
  (`slots.rs` :814-865). Before this, a prune could land between the check and the
  commit, install into a slot no longer registered, and advance the root's shared floor
  from a set nothing sweeps (owed t13/95, closed by #857).
- **A publish's condition stays "still registered", not "filled":** an empty slot still
  fills by a publish during its warming window, under its self-inclusion check. Who may
  publish, and what installs, do not change.
- **Prune never waits.** It takes the decision lock without waiting and keeps a slot
  whose decision is in flight for the next tick, so one tenant's decision never holds the
  registry lock against every other tenant's admission. Nothing yet bounds how many ticks
  in a row a busy slot is skipped (owed t9/47). The door's step 5 takes that lock for
  every voucher-verified request, refusals included, so a holder of a paid voucher, not
  necessarily a member, could keep an empty slot from being reclaimed. That bound is due
  with the door's build (§The first run's carried list).
- **Proved:** each pin below was shown to discriminate in #857's proof table, re-run at
  its final code head `32ed6ef8`, with both orderings where a race is pinned: a prune that
  lands before the decision refuses the publish and moves neither the set nor the floor
  (`a_prune_mid_publish_refuses_the_publish`); a prune that meets a decision in flight
  skips the slot and does not block admission (`prune_skips_a_slot_mid_publish_decision`,
  `prune_skips_a_slot_mid_door_decision`,
  `prune_does_not_block_admission_during_a_decision`); the floor equals the committed
  epoch inside the decision (`the_floor_rises_inside_the_decision`); a member still
  publishes its own removal (`a_filled_slot_lets_a_member_publish_their_own_removal`); and
  a re-evaluation still heals a slot and skips a detached one
  (`the_registry_reevaluate_heals_a_slot_and_skips_a_detached_one`).

**There are two answers that say anything: "installed" and "already current".** Each goes
only to a machine the snapshot in question names, and each tells it an epoch it already
holds. Every refusal, at any step, is one identical answer: as built, the connection closed
with one code and an empty reason, and no bytes on the stream (the code is a placeholder
until the wire is approved). So the door never says whether a root has a slot, and never
says what epoch a slot holds. A machine the mesh has removed still holds an older snapshot
that the root signed and that names it; it gets the same refusal as a stranger, at step 7.

**Timing between refusals is closed for one signal only.** Under the selected order, bytes
the root did not sign are refused at the signature, before any epoch comparison, so no one
without the root's signature learns the installed epoch or the floor by timing. Stated,
not closed: a refusal at step 4 or 5 comes sooner than one after a signature check, so a
holder of a root's voucher (anyone who knows its public key) can tell by timing whether
that root has a slot on this box and whether it is filled, and a holder of the installed
bytes can tell that they are the installed ones.

**What a refused submission costs the relay, measured.** Instrument: mean elapsed time over
200 in-process, CPU-bound door decisions, in the release build on the development Mac above,
with the vehicle's epoch-before-signature order.

| Request | Refused at | Time |
|---|---|---|
| Malformed | 2 | 22 ns |
| A bad voucher | 3 | 27 ns |
| No slot | 4, after the voucher's check | 95 µs |
| A genuine older snapshot | 7, after the voucher's check and a decode, with no root signature in the vehicle's order | 98 µs |
| Another root's snapshot | the authority claim | 108 µs |
| This root's snapshot, its signature failing | the signature (8 in the vehicle) | 199 µs |
| A genuine newer 45-member snapshot that does not name its sender | 8, the full certificate pass | 5.3 ms |

- Under the selected order, a genuine older snapshot also pays the root's signature before
  its epoch is compared: about 0.1 ms more, computed from the gap between the two measured
  rows (98 µs, 199 µs), not measured in that order.
- The non-full-pass floods reported about 0.23 to 0.73 ms of total child-process CPU per
  completed flood connection. This does not isolate handshake CPU.
- The connection bound caps live connections, not CPU: each connection completes its
  QUIC/TLS handshake before the door counts it. Until the per-source cap, the only limit
  ahead of the handshake is the transport's 64 handshakes in flight
  (`crates/proxenos-ipc/src/transport.rs` :452).
- Any holder of a genuine snapshot NEWER than the slot's can incur the full pass,
  regardless of when it obtained the file: this relay may lag another relay or the mesh
  (`docs/future/0058`). A racing install can make a candidate stale after the early epoch
  check, so that refusal can also follow a certificate pass. The final decision still
  refuses it.

An install is followed by nothing of the door's own: the standing hook notifies the
members (`store.rs` :713), the standing sweep evicts anyone the new snapshot removed, and
the submitter connects in the ordinary way.

**What the door never does.** It admits nobody, to the relay or to a coordinator session.
It never creates a slot (that stays purchase-gated on the relay's own path). It never fills
an empty slot (the warming window is the path for that, with its own guard). It never
extends a slot's entitlement. It never answers a read: no fetch, no directory, no epoch
that the submitter does not already hold. It never dials. It keeps nothing durable. It does
not exist unless the relay's config turns it on, and by the operator's answer no relay's
config turns it on before the listener's security review.

**The spike's four inputs, answered.**

- **(a) A route or a listener:** its own listener. The fork is declined: a patched pin of
  the relay library is a security review at every version move, by the standing rule, and
  a route's handler could not read the request anyway.
- **(b) The standing gate alone installs from anyone:** choice 1 below.
- **(c) A rate charged before the signature can be spent by anyone:** choice 3 below, with
  the per-source cap.
- **(d) No read deadline and no connection bound:** both are steps of the rule (1 and 2),
  with a deadline on the answer added. Their numbers are in §Bounds, measured on the
  loopback rig where the run could.

**Five choices in this plan.** Choices 1 to 4 are ruled (`‹cf: ruling ids›`): 1a; 2b,
picked after the first run ran both forms; 3a, with a per-source cap in the transport,
picked after the run measured the flood; and 4a. Each pick was the recommendation put to
the operator. Choice 5 is new, and open.

*Choice 1: who may submit.*

| | The rule | What it gives | What it costs |
|---|---|---|---|
| 1a, selected | Only an endpoint the submitted snapshot names, proven by the handshake | The root vouches for the submitter in the very bytes submitted. A copy of the join files sitting in a mail service cannot be played into the relay by whoever reads the mailbox. It is `future/0058`'s guard. It is what lets the door say "installed" or "already current" to someone: the machine those bytes name | An authenticated submitter (choice 2), and the gate intake and serialized checks described above |
| 1b, not selected | Anyone who holds the bytes: the standing gate alone | Any transport will do | **RUN:** an outsider's newer, root-signed snapshot installed. What installs is still only what the root signed; who may trigger it is anyone who saw the file |

*Choice 2: how the submitter is proven, and how a machine the relay refuses reaches the
door.* A joining machine has no relay path, and a coordinator entry carries no direct
address, so the door needs an address of its own in every form.

- **2b, selected (`‹cf: ruling id›`):** a second endpoint of the mesh transport on a fixed
  UDP port of the relay host, under a key of the door's own, with one protocol name. It
  is a member of no mesh. Its handshake accepts any endpoint (as built, `door.rs`
  :180-190), and the handshake proves the submitter's id with no new signed format. The
  key is injected by the deployment and loaded, never generated, as the coordinator's is
  (`crates/proxenos-agora/src/config.rs` :147-151). On the joining side 2b needs three
  things: the door's id for each relay box (choice 5), one more unsigned coordinate; a
  join endpoint whose hook admits that one id beside the members, for its own dial of the
  door on the door's protocol only; and that endpoint's relay off (both forms needed it).
- **2a, not selected (`‹cf: ruling id›`):** the same endpoint under the coordinator's own
  identity. It needs no new coordinate. The run showed it works only with all five of:
  the door direct-only (relay off); the door's discovery off; the joiner submitting from
  a separate, short-lived join endpoint that keeps its ordinary hook; that endpoint's
  relay off; and no member ever dialing the door from its long-lived endpoint. It also
  made the joining machine dial a member with no capability key for a second protocol,
  against a direction the coordinator-roles design plans; under 2b that does not arise.
- **2c, not selected:** an HTTPS listener on its own TCP port, taking a request signed by
  the machine's transport key. It needs a new signed format with its own label and
  vectors, and a certificate for a second listener: the relay's is obtained inside the
  relay library (`crates/proxenos-agora/src/relay.rs` :37-48), and whether another
  listener can use it was not read. Not run.

**Both forms across the matrix the review named** (the instrument above; each leg 10
tries unless a cell says otherwise):

| Leg | 2b, own key (selected) | 2a, the coordinator's key (not selected) |
|---|---|---|
| A fresh, short-lived join endpoint | Installed; the joiner then reaches the coordinator 10/10 | The same |
| A reused seat endpoint (it submits, then serves as the seat's coordinator connection) | The seat's ordinary hook refuses the door: no snapshot names it. With the hook widened by the door's id: installed, coordinator 10/10 | Installed, then the coordinator is unreachable through that endpoint, 0/10 ("peer doesn't support any known protocol"): the endpoint keeps the door's socket as its path to the coordinator's id. It recovered by itself in 20 to 60 s (three runs) |
| Both protocol names from one seat endpoint, 10 each, in sequence and at once | 10/10 in all four cells | In sequence: door 1 to 2 of 10, coordinator 0/10. At once: door 0 to 1 of 10, coordinator 0 to 6 of 10. A coordinator connection already held kept serving while 5/5 door dials failed |
| Discovery on, both announcing | 10/10 either way | Coordinator dials without an address hint 0/10: the door shadows the coordinator. With the door's discovery off, 10/10 |
| Relay registration | The door cannot register at the relay (`entitlement: missing voucher`); coordinator 10/10 | The door registers under the coordinator's id and replaces its relay forwarding: the coordinator still reports itself connected, yet relayed dials to it reach the door, 0/10. With the door's relay off, 10/10 |
| A submission and its retry while the daemon holds the joining key, join endpoint relay off | Installed, then already current; the daemon is admitted at the relay about 2 s after the install | The same |
| The same, join endpoint relay on | After the install the join endpoint registers at the relay under the joiner's key, and the daemon's relayed coordinator dial times out until the join endpoint closes; the post-close coordinator probe succeeds within the reported milliseconds, but its timer starts after a one-second sleep and a relay-status read; recovery time from closure was not measured | The same |
| A rebuild of the door's endpoint (rebind to a new port) | Rebind 3.7 ms; permits 16/16 back; a member reaches the coordinator after it; a fresh join endpoint installs at the new address and times out at the old; that join endpoint then reaches the coordinator. A submission in flight sees close code 0, not the refusal | Rebind 2.3 ms; the same, except that the join endpoint then fails to reach the coordinator (the reused-endpoint hazard above) |

**How a forgotten step fails, under each form.**

- **2b:** at the join step, which then prints the by-hand copy. A missing or wrong door id
  fails the handshake, since the door proves its key. A join endpoint whose hook was not
  widened refuses the door (run, above). A join endpoint left on the relay delays the
  daemon's relayed coordinator dial until the join endpoint closes, then recovers (run,
  above). None changes what any member's endpoint dials.
- **2a:** on the coordinator path, two of them silently. With the door's relay on, relayed
  dials to the coordinator reach the door while the coordinator reports itself connected.
  With its discovery on, hintless dials reach the door. A member that dials the door
  loses its coordinator path for 20 to 60 s. Two of the five mitigations would have lived
  in the join step.

**Two reads the run turned into measurements:**

- Under the relay's shipped journal filter, the door's endpoint logged no client: 14
  lines across both forms, none carrying an address or an endpoint id.
- The relay server keeps no client-table entry for a client it refused: a non-member with
  a valid voucher, refused as not in the membership, had no entry; an admitted member had
  one (the control).

Both forms share two costs. The transport needs a fixed bind address (it binds an
operating-system-chosen port today, `crates/proxenos-ipc/src/transport.rs` :583-622). And
a machine on a network that blocks outbound UDP cannot reach the door; it falls back to the
by-hand copy. Under 2b the door cannot use the relay at all, so a joining machine reaches
it only directly. How common a blocking network is: unmeasured.

*Choice 3: the rate, and a limit per source.* **3a, selected (`‹cf: ruling id›`):** no
charge per root. After the first run measured what a flood costs, the operator also picked
a per-source cap in the transport (`‹cf: ruling id›`), below. Nothing before the root's
signature tells a member from a stranger: anyone who knows a root's public key can fetch
that root's voucher (the request carries only the key,
`crates/proxenos-daemon/src/entitlement.rs` :357-362).

| | The scheme | What a stranger can deny, and how cheaply |
|---|---|---|
| 3a, selected | No charge per root. The per-source cap, the box-wide connection bound and the read deadline bound live submissions | Measured (below): sixteen silent connections, the bound, hold every door slot until the read deadline, and a legitimate submission is refused meanwhile. It needs no voucher. The per-source cap bounds one address's share; many addresses still defeat it. The separate listener and bound do not isolate shared CPU, memory, networking or scheduling from the relay and coordinator (CPU measured below) |
| 3b, not selected | The spike's: a charge per root once a slot is named, before the signature | One chosen mesh's door for the rate's window, with as few submissions as the rate allows (two in the spike), by anyone who knows that root's public key. And everything in 3a, since the listener still accepts strangers |
| 3c, not selected | A charge per root only after the root's signature verifies | The same lockout as 3b, by anyone who holds any genuine snapshot of that mesh, old ones included. A removed machine holds one |

**The per-source cap, picked, unsized, and a relay setting of its own.**

- **What was picked:** the transport refuses a new connection before its handshake when its
  validated source address already holds its share of live connections. It counts live
  connections only and keeps nothing after they close. Being in the transport, it also
  covers the coordinator endpoint that relay boxes run today. It applies to direct paths
  only: a relayed connection arrives with no source address of its own. Many addresses
  defeat it. The pick sets no number. A later answer (`‹cf: ruling id›`) REQUIRES that
  number to be a relay configuration value of its own: separate from the door's table,
  with its own off, and changeable without a new build. The door's build proposes the
  default from its measurements. Owed t9/43 (the relay's coordinator endpoint
  completes a stranger's handshake before it refuses it) names this cap as its fix; the
  door's build closes it with the cap's pins.
- **What the transport offers for it, read and not run:** the locked iroh 1.4.1 hands each
  inbound attempt to the application before any handshake work, with its remote address,
  whether that address is validated, and a choice to accept, refuse, ignore, or answer
  with a retry that makes the sender prove it receives at that address
  (`iroh-1.4.1/src/endpoint/connection.rs` :175-219). Today's accept loop starts a
  handshake for every attempt it polls (`crates/proxenos-ipc/src/transport.rs` :844-900).
  Seats dial the coordinator by id and relay address with no address hint
  (`crates/proxenos-daemon/src/config.rs` :360-370), so their connections start relayed
  and would not be counted; as read, not run.
- **Open at the build, each with its fail direction:**
  - *The default, and what an absent key means.* Both are the build's to propose and the
    operator's to decide. The default's value comes from the build's measurements: too
    low, and machines behind one address are refused; too high, and one source holds
    more of the door. An absent key either turns the cap on at the default, so a relay
    upgraded without a config edit gets it (a flood is bounded; a too-low default refuses
    real connections at once), or leaves it off, so such a relay keeps today's accept
    behaviour until someone sets it (nothing changes at the upgrade; a flood stays
    unbounded, silently, until the key is set).
  - *Which endpoints.* The pick names the door and the coordinator endpoint of a relay
    box. Every seat binds the same transport; whether a seat's endpoint carries the cap is
    not picked. A cap on a seat could refuse members behind one NAT.
  - *What a source is.* A port is the sender's to change (the run's clients each bound
    their own: 64 in a flood, one per handshake in the memory cycles), so a cap per
    address and port bounds nothing. A cap per IPv4 address is the least that bounds
    anything. For IPv6, a cap per full address is defeated by any holder of a prefix; a
    cap per prefix shares one share among a prefix's hosts.
  - *An unvalidated address.* Counted, a spoofed source spends a real one's share; the
    transport's retry makes the sender prove the address first, at one more round trip per
    new direct connection (unmeasured).
  - *Shared addresses.* Machines behind one NAT share one address, so a flooder there
    also refuses a real joiner there.
- **The flood figures, the cap's evidence.** Instrument: the development Mac above; one
  child process held the relay, its coordinator and the door (2b), connection bound 16,
  read deadline 10 s; 64 flooding workers (128 in one case) on the same host, each a
  client endpoint with its own key and port, reused for every connection, all on one
  loopback address; 20 s per case; the coordinator's service a member's fetch every
  200 ms, on a thread and runtime of its own; at mid-flood, the door's free slots read
  once and one legitimate submission of the current bytes. At the default worker count,
  one per CPU:

  | Refusal case | Refused at | Connections in 20 s | Door process CPU | Free slots mid-flood | The legitimate submission | Coordinator p95 during (baseline) |
  |---|---|---|---|---|---|---|
  | Silent, held to the deadline | 1, the read deadline | 122,546 | 326% | **0** | **refused** | 0.81 ms (2.4 ms) |
  | Refused before the voucher | 2 | 116,231 | 336% | 6 | already current, 11 ms | 0.79 ms (1.9 ms) |
  | A valid voucher, an old epoch | 7, in the vehicle's order | 111,589 | 396% | 13 | already current, 11 ms | 0.74 ms (1.8 ms) |
  | A valid voucher, a bad signature | the signature, in the vehicle's order | 101,068 | 366% | **0** | **refused** | 0.77 ms (1.9 ms) |
  | A valid voucher, the full certificate pass, 45 members | 8 | 76,406 | **937%** | **0** | **refused** | 1.5 ms (1.9 ms), max 4.2 ms |
  | Refused before the voucher, 128 workers, past the 64 handshakes in flight | 2 | 113,655 | 335% | 4 | already current, 29 ms | 0.79 ms (2.4 ms) |

  At two child workers (a small box's runtime; the host's other cores still served the
  flooders):

  | Refusal case | Connections in 20 s | Door process CPU | Free slots mid-flood | The legitimate submission | Coordinator p95 during (baseline) |
  |---|---|---|---|---|---|
  | Silent | 145,035 | 162% | **0** | **refused** | 3.8 ms (2.4 ms) |
  | Refused before the voucher | 129,528 | 165% | 6 | already current | 3.2 ms (2.5 ms) |
  | An old epoch | 111,422 | 184% | 5 | already current | 4.1 ms (2.7 ms) |
  | A bad signature | 105,307 | 182% | **0** | **refused** | 3.3 ms (2.8 ms) |
  | The full pass | 16,040 | 199%, the two-worker ceiling | 5 | **refused**, 32 ms | **32 ms (2.9 ms), max 55 ms** |

  - Every run had 0 coordinator failures and 0 dial failures. The CPU figures are lower
    bounds: the flooders shared the host. The coordinator's p95 fell during the
    default-worker floods; the runs do not say why, so read it as "not degraded", nothing
    more.
  - Sixteen are enough: the reported two-worker case had 32 deadline refusals and 145,004
    over-bound refusals across 145,035 completed flood connections plus the one legitimate
    probe. A shorter deadline alone does not help the joiner.
  - Under the bad-signature and full-pass floods each request is about 12 KB, so reading
    a request and verifying it are confounded: these runs cannot say which held the slots.
  - Each case had one legitimate probe. In the two-worker full pass, 5 slots were free when
    read, yet the probe was refused: the two reads are separate instants.
  - Every flood came from one address, and the legitimate submission came from that
    address too. Under a per-address cap a flood from one address would hold one share,
    not every slot; this rig cannot show it, and the run neither built nor measured the
    cap.
  - The child's memory rose 0.60 to 1.14 KiB per connection completed during a case (2.42
    in the two-worker full pass) and had not fallen when read at the case's end. Whether
    that persists is one of the three memory measurements (rule 8).
- **What these figures cannot show about a relay box:** its core count; a real network
  interface and path; flooders on other hosts; a fresh-key flood at full rate; and, for
  the cap, how many addresses a flooder holds. Whether the full pass's 9.4 cores is
  material depends on the relay boxes' core counts, which this plan has no data on.

A door that is flooded, locked or unreachable degrades to the by-hand copy. It never
blocks the join itself: the machine has already installed its files.

*Choice 4: when the seat submits.*

| | Who submits | Failure path |
|---|---|---|
| 4a, selected | The join step, once, after it has installed the files. It reads the coordinator and the entitlement pair exactly as the daemon will at its start: from the join's own settings file, under anything the person typed in `config.toml` (plan 1). The join step has just written that file. If plan 1 is not approved (the two plans are approved separately) there is no such file: the person pastes the printed lines into `config.toml` first, and then runs the submission as its own command, which reads them from there. The retry command reads the same way. It takes the door's id as choice 5 picks. It fetches the voucher itself (the request the daemon would make at its first start: the root's public key to that address) and saves it where the daemon reads it. It resolves the relay host, submits from a short-lived endpoint with its relay off whose hook admits the door's id for that one dial, and prints the answer. The daemon never submits | A root with no subscription: it says so and stops; there is no managed relay to tell. The entitlement service or the door unreachable, UDP blocked, no door id, or a refusal: the join stands, and the step prints the by-hand copy and one command that retries the submission alone. "Already current" is success. Nothing retries by itself |
| 4b, not selected | The daemon, when a relay refuses it for membership while it holds a snapshot that names it | It retries by itself and covers a join made offline. It costs a new state in the running daemon and a bounded retry; under 2b the daemon's own hook would also have to admit the door. The later upgrade, if attended adds show the retry command is needed often |

**What the join step prints on a refusal** (approved 2026-11-17, `‹cf: ruling id›`;
client-side text only: the door's one refusal does not change). The join step names what
it checked before it submitted: the member list verifies under the root and names this
machine; the voucher was issued; the door was reached and answered. It names what that
leaves: the relay holds no filled slot for this mesh; it holds a newer list, or a
different one at the same version (a relay holding this exact list answers "already
current"); its clock or policy refuses a certificate this machine accepted; a concurrent
change at the relay; or the door was full. Then it prints the by-hand copy and the one
command that retries the submission alone. A door it could not reach (UDP blocked, the
per-source cap, no door id, an entitlement service down) is said as not reached, not as
refused.

*Choice 5 (new, open): where the joining machine gets the door's id, and where the retry
command finds it.* Under 2b the joining machine must be told the door's id for each relay
box. The join step needs it once and the retry command needs it again. The id is unsigned.
Every option fails closed the same way: a missing or stale id fails the handshake, and the
step prints the by-hand copy. They differ in what each changes and in who must act when a
door's key changes.

| | Where the id comes from, and where the retry finds it | What it changes | When a door's key changes |
|---|---|---|---|
| 5a | The phone carries it in the relay's coordinates, per relay box; the join step writes it into `join.toml` as one more item, and the retry reads it there | It reopens plan 1's approved wording: the item list and the invariant's list of keys. If the operator picks 5a, that is a stop to the arbiter, and nothing in plan 1's section changes before the changed wording is approved by name; the new item is then deployed binary first (§Three plans, 1). The phone's coordinates gain the id | Each joined machine holds the old id until its next join; its retry fails closed |
| 5b | The phone carries it, per relay box; the join step uses it and prints it inside the retry command's line, which takes it as an argument | No approved text. The phone's coordinates gain the id | A retry needs the phone's current coordinates or a corrected line |
| 5c | Built into the join step, per relay box of a built-in ring, picked by the coordinator's signed relay address as the entitlement pair is | No phone change and no approved text. Each new relay box, and each door key change, is a release of the seat. A relay outside the built-in rings has no door | Machines on the old release fail closed until updated |

**Bounds.** A number marked provisional is the builder's to set and the ADR's to record; a
number that moves from the one below is named in that session's close text.

| Bound | Value | Basis | Measured on the loopback rig | Still to measure |
|---|---|---|---|---|
| Request size, before any parse | 16 KiB, provisional | The spike's number. The coordinator's own publish accepts a frame of 4 MiB (`crates/proxenos-mesh/src/coord.rs` :47) | The voucher token is 215 bytes. A member costs 236 bytes in a snapshot, 270 with a capability key (270 with two relays). The largest mesh at 16 KiB: 67 members, 59 with capability keys; at 32 KiB, 137 and 120; at 64 KiB, 276 and 241 | — |
| Read deadline, accept to a complete request | 10 s, provisional | None. The coordinator's two deadlines are 30 seconds (`crates/proxenos-mesh/src/coord_server.rs` :67, :78) | Dial to refusal for a request at the cap: p50 0.66 ms, p95 0.73 ms, max 1.3 ms. Under the silent flood the deadline is how long real joiners are refused | A submission over a real relay path |
| Answer deadline, its write and the stream's shutdown | None built | Owed at the build (above) | — | — |
| Concurrent door connections, box-wide | 16, provisional | None. The coordinator's accept loop has no bound (`crates/proxenos-agora/src/coord.rs` :102-141); a warming slot holds 2 endpoints | Sixteen silent connections hold every slot (choice 3) | — |
| Live connections per source, before the handshake | Picked, unsized; a relay setting of its own, with its own off | Choice 3 | — | Its default, what an absent key means, and what a source is |
| Handshakes in flight, per endpoint | 64, today | `crates/proxenos-ipc/src/transport.rs` :452 | At 128 flooding workers, 4 door slots free and the legitimate submission answered | — |
| Rate per root | None (3a) | — | — | — |
| Application refusal record | A count per refusal step (17 steps, as built); no entries | The spike kept the last 32 refusals as entries; counts hold less. This excludes transport state | — | — |
| Retained transport state | Open: rule 8 | A live-connection bound bounds neither the per-id state nor the residual | One record, its life and its growth (rule 8 below) | The three measurements at the door's build |

**What a new listening port on the relay means for the fleet and for retention.**

| | What |
|---|---|
| It receives | Per connection: the source address and port; the submitter's endpoint id (the handshake); the voucher (the root's full public key, the tier, the expiry); the snapshot (every member's device uuid, endpoint id and capability public key, the relay names and addresses, validity dates). A member's publish already brings the same snapshot to this relay. New: the address and id of a machine the relay has not admitted, and bytes for a root with no filled slot, which are dropped |
| Application state | Memory only. An install replaces the slot's snapshot and advances the existing maximum-epoch map, keyed by a hash of the root's public key, as after any publish (`crates/proxenos-agora/src/store.rs` :673-746). The snapshot ends at replacement, slot pruning or restart; the floor survives pruning and clears at restart or SIGHUP (`slots.rs` :812-813, :883-892). An application refusal retains only a box-wide count per refusal step, with no submitter, address, root or request bytes |
| Transport state | Memory only, but not counts-only. Measured (rule 8): about 16 KB per endpoint id while its state lives, which ends 30 to 60 s after the connection closes; and a residual of about 2.0 to 2.8 KB per handshake that outlives that, kept accumulating with no plateau, and is not kept per endpoint id. The per-source cap, as picked, adds a count per validated source address while it has live connections, and nothing after |
| It logs | One line per decision in the relay's standing event stream. Such a line names an endpoint and a slot, and may name the source address too, so it stays at `debug`. Debug is off by default; turning it on is the relay operator's deliberate act for a diagnosis (`‹cf: ruling id›`). The JSONL sink stays opt-in (`crates/proxenos-agora/src/events.rs` :4-24; `docs/future/0188`). At `info`: counts only. A new source value tells a door install from a member's publish. Not built yet. **Where debug lines go, and their retention, are open:** today an event goes to the opt-in JSONL sink, which names endpoints and slots, and to the process log, whose journal prints no identifying field at any level and is widened only by a rebuild (`crates/proxenos-agora/src/logging.rs` :4-30, the close of `docs/future/0188`). So today, turning debug on would not show an address in the journal: the hatch has to be built. Two routes: the opt-in event sink gains the source address on door lines; or the journal's allow-list is loosened, which reopens the close of `docs/future/0188` (a release gate for the free relay tier) and weakens the "relay keeps nothing" claim it protects. Which route, the switch that turns the lines on, and how long they are kept are the operator's to decide. **Deferred to an owed item** (`‹cf: owed id›`), by the operator's word (`‹cf: ruling id›`): the door's build ships its debug lines as today's events are, naming the endpoint and the slot; the source address, the route, the switch and the retention come with that item, proposed due before the door serves testers (R3). Measured: under the relay's shipped journal filter the transport logged no client address or id for the door's endpoint |
| The fleet | Each relay box that keeps a member list (the house fleet's and the beta ring's) opens one more inbound UDP port, a rule on the host and at the provider, run by the operator, and holds one more key, the door's, injected like the coordinator's; its id reaches joining machines by choice 5. The relay's config gains one table for the door; absent, no door listener starts, and existing configuration files stay valid. That config refuses unknown keys, so the new binary is deployed before the table is written; rollback is removing the table. The per-source cap is not behind that table: it is a relay setting of its own, with its own off and changeable without a new build (`‹cf: ruling id›`), and it covers the coordinator endpoint the box already runs. Rolling the cap back is that setting, not the door's table. Its key is new to the same config, which refuses unknown keys, so the same order holds for it: the new binary first, then the key. Seats need no inbound firewall opening for this path: the join makes one outbound voucher fetch and then one door submission |

**Transport retention, rule 8: measured, three more measurements owed, still open.** Ruled
first (`‹cf: ruling id›`): measure, then the operator picks a bound or the residual. After
the first run's figures, the operator asked for three more measurements before picking
(`‹cf: ruling id›`). The door serves nowhere meanwhile. Instrument for the figures below:
the development Mac above, one child process, refused handshakes, the child's resident
memory read in counts, not timings.

- **One record's size.** The child grows about 16 to 17 KB per refused handshake with a
  fresh key while the per-id state lives (22 to 23 KB for the first 1000 of a fresh
  process).
- **How long it lives.** For 50 refused fresh ids, the transport's own record held all 50
  at 0, 10 and 30 s, and 0 to 1 of 50 at 60, 120 and 240 s (three runs). So it ends 30 to
  60 s after the connection closes.
- **Growth under repeated attempts.** Each cycle is 4000 refused handshakes and then 90 s
  idle, read after the idle; each run about 12 minutes, as the bare test binary inside the
  development Mac's heavy-work lock. Rise per cycle, fresh ids: 9.9, 8.3, 11.3, 8.3, 8.1,
  8.1 MB (an earlier pass: 9.7, 9.2, 11.3, 8.2, 8.3, 8.1). The control repeats the same
  4000 ids each cycle, and started at load 122: 8.5, 8.4, 8.9, 8.1, 8.1, 8.2 MB. So about
  2.0 to 2.8 KB per handshake outlives the expiry; it kept accumulating with no plateau in
  7 cycles; and it is not kept per endpoint id. It is either state keyed by the client's
  address (each client bound a fresh port) or allocator growth: these instruments cannot
  separate the two. Either way, growing it needs no flood of fresh keys.
- **Live memory, computed and not measured:** about 16 KB × the fresh-id rate × about
  60 s, plus the residual. At 1,000 fresh ids a second that is about 1 GB live. A timer
  alone is not a numerical cap: the 30 to 60 s expiry is already a timer.
- **The close-and-rebuild.** A rebuild of the door's endpoint frees the live per-id state
  at once: the next 4000 fresh-key handshakes cost about 0.1 KB each, against about 16 KB
  without it. A rebind to the same fixed port fails while any clone of the old endpoint
  lives and succeeds once every clone is dropped; the new generation holds none of the old
  one's records; a close with 20 connections in flight takes 0.5 ms, and each submitter in
  flight sees close code 0, not the refusal. It holds under both forms (the matrix above).
  Whether a rebuild frees the residual is unmeasured: the run rebuilt once, straight
  after the growth, not after cycles of expiry.
- **Owed before the pick, at the door's build:** cycles with a rebuild in every cycle
  (does a rebuild free the residual?); a control with one client address reused for every
  handshake (is the residual keyed by address, or allocator growth?); and a longer flood
  with a memory sample 90 s after it ends (does a flood's growth per connection persist?).
- **Rule 8's open sentence under each answer,** so the amendment can be approved as text.
  A bound: "Their bound is measured at the build and recorded here, and the door serves
  only while it holds." The residual accepted: "Their accumulated memory is an accepted
  residual, cleared by a restart." A bound built by rebuilding the endpoint also needs the
  rebuild to drain submissions in flight, so they get the one refusal and not code 0. If
  the measurements show a rebuild does not free the residual, the choice narrows to the
  residual or another form (2c, with its own state inventory), and rule 8 is rewritten
  with rule 9.
- **Today's coordinator and seat transport endpoints do the same, as read.** Registration
  precedes the transport's admission hook (`iroh-1.4.1/src/endpoint/connection.rs`
  :346-358), so the relay box's coordinator endpoint and each seat's transport endpoint
  also keep state for an endpoint id their hook then refuses. The run measured the door's
  endpoint, not those. The door adds a listener meant to be reached by strangers; it does
  not add the behaviour. The relay server's own client table keeps nothing for a refused
  client (measured, above). A measurement of the coordinator's transport state on a running
  relay, and a check of what the privacy text says about a refused machine, are asked
  through the arbiter as a cross-track question: neither is this plan's to run or to word.

**What this means for the relay's zero-retention position.** With debug off, nothing
durable is added: no file, no accounting per address, nothing new at `info`. Debug, off by
default, is the escape hatch the operator asked for (`‹cf: ruling id›`): while a relay
operator has it on to diagnose a problem, each door line the build ships names the
endpoint and the slot, and is a record in the log; the source address comes with the
deferred owed item, and the retention is open. In memory, the door's
application state holds counts only; its transport holds per-id state for 30 to 60 s after
each connection, a refused one included, and a residual per handshake that grew with no
plateau on the loopback rig. So "nothing is kept about a refused machine" holds for disk
with debug off and for the application, and does not hold for the transport's memory until
rule 8 is picked and demonstrated. The per-source cap holds addresses of live connections
only. The door's own event line is still to be built at `debug`.

**What is permanent.**

- One protocol name in the append-only registry (`crates/proxenos-mesh/src/lib.rs` :37-48).
  Proposed: `proxenos/submit/1`. A name is forever once a seat speaks it, so it is the
  operator's to change now.
- One request and one reply. The reply is one of three: installed, already current, or
  the one refusal.
- A fixed UDP port number that seats derive the address from, chosen by the relay
  builder and recorded in the ADR. Unrun: whether UDP 443 on the relay's address is free
  (the relay's HTTPS is TCP, and its QUIC address discovery is deliberately off,
  `crates/proxenos-agora/src/relay.rs` :10-12).
- Not permanent, but costly to change: each relay box's door key. Joining machines hold
  its id as choice 5 picks; a key change fails their submissions closed until they learn
  the new one.
- ADR 0028's consequence "zero new wire surface" (:306) is revised for relays that keep a
  member list. Audit kinds, IPC tags, grants and migrations are untouched.
- Two event names and one source value in the relay's operational event stream, which is
  not the audit chain.
- A public signature-only check in the certificate crate: an interface, not wire. The
  per-source cap changes no wire.

**Proposed amendment** to ADR 0028, as a dated section after the 2026-10-15 one. Written for
the picks: 1a, 2b, 3a with the per-source cap, 4a, the signature before the epoch, and
rule 4 as built. **Approved as behaviour on 2026-11-17** (`‹cf: ruling id›`), from the
plain words below the amendment; the arbiter checks that the exact lines say that and
nothing else. **Rule 8 holds two OPEN brackets:** the memory pick, with the sentence for
either answer, and where the debug lines go and how long they are kept. The text between
the brackets is the only part of the amendment that depends on those answers.

> ## Amendment: a snapshot door on relays that keep a member list
>
> Where this section and decision 7 disagree, this section governs. Decision 7's admission
> rule does not change.
>
> 1. **What it is.** In hosted mode a relay box may run a snapshot door: a second endpoint,
>    under a key of its own, whose one service takes a paid voucher and a signed snapshot
>    for that voucher's root, and offers the snapshot to that root's slot through the
>    slot's standing install gate. The door is off unless configured. Existing
>    configuration files remain valid without its table; the per-source cap of rule 7 is
>    set by its own key, independently of that table, and covers the box's coordinator
>    endpoint too.
> 2. **It admits nobody.** Admission stays voucher AND membership, with the warming window
>    and the entitlement horizon as its only relaxations. A submission grants no relay
>    transit and binds no coordinator session; the submitter connects afterwards in the
>    ordinary way and is admitted, or not, by the standing rule. This is not the second
>    admission branch decision 7 declined: no endpoint is admitted that the slot's verified
>    snapshot does not name, and none without a paid voucher.
> 3. **Who may submit.** An endpoint that the SUBMITTED snapshot, verified under the slot's
>    root, names as a member, proven by the door's own handshake. The gate checks inclusion
>    in the exact verified candidate it commits, under one policy and clock sample;
>    a separate precheck followed by a different verification is insufficient. A publisher on the
>    coordinator path must be a member of the INSTALLED snapshot; the door asks the same of
>    the candidate (`future/0058`'s guard).
> 4. **What installs.** Only what the standing gate installs: verified against the slot's
>    own root, at a strictly greater epoch and not below the standing epoch floor. For
>    EVERY intake of that gate (the boot seed, re-evaluation, a member's publish and the
>    door) the final decision is ONE step at the slot's one entrance, serialized with
>    installs, same-epoch re-evaluation and slot pruning: "still registered" is decided,
>    and the floor is read and raised, inside it, and pruning detaches a slot only under
>    the same lock. A member's publish commits only into a slot still registered at that
>    step; it may still fill an empty one during its warming window, as before. The door
>    commits only into a slot still registered AND FILLED, through that same decision.
>    Early checks do not establish that final state. The door never creates a slot and
>    never fills an empty one.
> 5. **What it never does.** Serve a read (no fetch, no directory, no epoch a submitter
>    does not already hold); extend an entitlement horizon; relay; dial; keep anything
>    durable.
> 6. **Two answers, one refusal.** "Installed" answers only a successful commit.
>    "Already current" requires a coherent read of identical installed bytes and the
>    current verified set naming the submitter, while the slot remains registered and
>    filled; the same check handles a concurrent install of those bytes. Every other
>    outcome is ONE identical refusal: a bad
>    voucher, no slot, an empty slot, a signature that fails, an equal or older epoch, a
>    submitter the snapshot does not name, or a final gate refusal after a concurrent change.
>    No internal gate reason or epoch is returned. So the door is no oracle for a slot's existence
>    or its epoch, to a stranger or to a removed member holding an older snapshot.
> 7. **Order and bounds.** Before any handshake, the box's door and coordinator endpoints
>    refuse a new connection from a validated source address that already holds its share
>    of live connections; the cap counts live connections only, keeps nothing after they
>    close, and does not count a relayed connection. The share is a relay configuration
>    value of its own, independent of the door's table, with its own off, and changeable
>    without a new build; this section records its default and the default's basis. After
>    the handshake: the request's
>    size is capped before any parse; one request per connection, under a read deadline,
>    and the answer under a deadline; one bound on concurrent door connections for the
>    box. The root's signature alone, and then the epoch, are checked before any
>    certificate, so only a root-signed snapshot strictly newer at that early check costs
>    the per-certificate pass, and bytes the root did not sign never reach the epoch
>    comparison; a concurrent install may still make a candidate stale before the final
>    decision. There is NO per-root charge, before or after the signature. Before it, any
>    holder of the public root can exhaust a charge; after it, any holder of a genuine old
>    snapshot can do so. The door's own numbers (the size cap, the deadlines and the
>    connection bound) are measured at the build and recorded here.
> 8. **Logging and state.** A line that names an endpoint, a slot or a source address is
>    `debug` only. Debug is off by default; turning it on is the relay operator's
>    deliberate act, for a diagnosis, and while it is on each such line is a record of that
>    machine in the log. At `info`, counts only. The JSONL sink stays opt-in. Application
>    refusals retain reason counts only: the relay's application state keeps no submitter
>    or address record. [OPEN, debug lines: where they go and how long they are kept;
>    an owed item.]
>    This is not a claim about transport state: per-endpoint
>    state remains in RAM for a time after a refusal, further state per handshake
>    accumulates beyond it, and a live-connection bound bounds neither. [OPEN, rule 8. If
>    the operator picks a bound: "Their bound is measured at the build and recorded here,
>    and the door serves only while it holds." If the operator accepts the growth: "Their
>    accumulated memory is an accepted residual, cleared by a restart."] Installs also
>    advance the existing root-keyed epoch floor, which survives pruning until restart or
>    SIGHUP. No new durable state is introduced, except debug lines while debug is on.
> 9. **Wire.** The door's endpoint has a key of its own, is a member of no mesh, and offers
>    one protocol name, append-only, with one request and one reply; a joining machine is
>    told its id, which is unsigned. This revises "zero new wire surface" for hosted
>    relays; audit kinds, IPC tags, grants and migrations are untouched.
> 10. **Free boxes** hold no slot and so have no door. Decision 12 stands.

**In plain words, rule by rule** (what the operator approved, 2026-11-17):

1. A relay box that keeps member lists may run a second, separate listener, under its own
   key, that takes a newer signed member list for a mesh and hands it to that mesh's
   existing slot. It is off unless configured; the per-source limit of rule 7 is a
   setting of its own and covers the coordinator endpoint either way.
2. A submission lets nobody onto the relay: the machine connects afterwards and is let in,
   or not, by today's rule (a paid voucher, and listed in the slot's member list).
3. Only a machine that the submitted member list itself names may submit it, proven by the
   key its connection uses.
4. Nothing installs that today's install gate would not install. Every way into that gate
   takes its final decision in one step that removing the slot cannot interleave with. The
   door only updates a slot that exists and already has members.
5. The door never answers a read, never extends a subscription, never relays, never dials
   out, and keeps nothing on disk.
6. The door gives two answers, "installed" and "already current", each only to a machine
   the list names. Every refusal looks the same, so it tells no one whether a mesh has a
   slot there or which version it holds.
7. Before any handshake, one source address may hold only a limited number of open
   connections to the door and to the coordinator (a relayed connection is not counted).
   That number is a relay setting of its own, with its own off, changeable without a new
   build; the ADR records its default. Then size, time and count limits apply, and the
   root's signature is checked before the version and before any per-member work. There
   is no per-mesh rate limit.
8. Lines that name a machine, a mesh or a source address are debug-only, and debug is off
   unless the relay's operator turns it on to diagnose a problem; while it is on, each such
   line is a record in the log (where it goes and how long it is kept: an owed item). At
   `info`
   there are counts only, and refusals are otherwise kept only as counts. The transport's
   memory of refused machines is either bounded, or accepted as a residual that a restart
   clears: the operator's choice, after three more measurements.
9. The door has its own key and is in no mesh. Joining machines are told its id, unsigned.
   It adds one protocol name, one request and one reply.
10. A relay that keeps no member lists has no door.

Rule 10 keeps the ADR's own word for the tier; this plan's text says basic tier, and the
ADR's wording is that tier's track to change. Rule 9 is written for 2b; 2a's sentence ("The
door's endpoint presents the coordinator's identity and offers that one name; the
coordinator's own endpoint and its admission are unchanged.") is withdrawn with 2a.

**Invariant wording.** None is edited before the door's build. **Approved as behaviour on
2026-11-17** (`‹cf: ruling id›`), each written for every intake of the gate, the door and a
member's publish both. Each carries the plain sentence the operator approved; the arbiter
checks the lines against it.

1. `docs/architecture/invariants.md`, the hosted-relay bullet (:5084-5142), after "the
   coordinator only ever fills an existing one" (:5108):

   > Every intake of a slot's install gate (the boot seed, re-evaluation, a member's
   > publish and the snapshot door) takes its final decision as ONE step at the slot's one
   > entrance, serialized with installs, re-evaluation and slot pruning; pruning detaches
   > a slot only under that step's lock, and the epoch floor is read and raised inside it.
   > A member's publish commits only into a slot still registered at that step, and may
   > still fill an empty one during its warming window. A hosted relay may also run the
   > **snapshot door** (ADR 0028's door amendment): a second endpoint, under its own key
   > and a member of no mesh, that admits NOBODY. A paid voucher plus a root-signed,
   > strictly newer snapshot that names the handshake-proven submitter in the exact
   > verified set committed installs through that same step, only into a slot still
   > registered AND FILLED, under the current epoch/floor checks. The door never creates
   > or fills a slot and never serves a read. It has two answers, "installed" and "already
   > current", each only to a submitter the corresponding verified set names; equality is
   > checked over one coherent installed state. EVERY refusal is one identical answer, an
   > equal or older epoch included. It checks the root's signature alone, then the epoch,
   > before any certificate, and charges nothing per root. Before any handshake, the
   > box's door endpoint caps live connections per validated source address, and so does
   > its coordinator endpoint when its own key sets a share (off by default), keeping
   > nothing after they close; the cap is a relay setting of its own, with its own off.
   > The relay's own refusal state is counts only; with the opt-in event file on, a
   > refusal's event names the endpoint and the slot, never an address, a record like a
   > debug line. Transport state and the standing epoch floors are separate RAM state,
   > with retention stated in the ADR.

   *In plain words:* every way a member list reaches a hosted relay's slot decides in one
   step that removing the slot cannot interleave with; and the relay may run a door, under
   its own key, that lets nobody in, installs a newer root-signed list only into a slot
   that has members and only from a machine that list names, answers only that machine,
   refuses everything else identically, checks the root's signature before the version,
   charges no per-mesh rate, limits each source address's open connections before any
   handshake on the door and the coordinator by a relay setting of its own with its own
   off, and keeps only counts of refusals, bar debug lines, which are off by default.

2. `.claude/rules/mesh.md`, a new headline under Mesh coordinator & device identity, after
   the hosted-relay headline (:84-85):

   > A hosted slot's install gate decides in ONE step with pruning for every intake: a
   > member's publish (still registered), the snapshot door (still registered AND FILLED).
   > The door, under its own key, admits nobody: paid voucher + a root-signed, strictly
   > newer candidate naming the handshake-proven submitter, signature before epoch; one
   > refusal; no per-root charge; a per-source cap before the handshake, its own relay
   > setting; RAM-only bar debug lines, off by default.

   *In plain words:* the invariant above, in short, for the rule file read when mesh code
   is touched. It requires nothing the invariant does not.

3. The registry table in `crates/proxenos-mesh/src/lib.rs` (:41-48) gains the door's row,
   after `proxenos/agent/1`:

   > | `proxenos/submit/1` | **bound** (join-ceremony, `SUBMIT_ALPN` — the hosted relay's snapshot door, ADR 0028's door amendment: one request (a paid voucher and a signed snapshot) and one reply per connection, on the door's own endpoint under its own key, a member of no mesh; offered only by `proxenos-agora` IFF the door's config table is present (fail-closed); spoken only by the join step's short-lived endpoint, never by the running daemon) |

   *In plain words:* the protocol name `proxenos/submit/1` is reserved for the door for
   good; only a relay with the door turned on offers it, and only the join step speaks it.

   The headline "paid voucher AND verified-snapshot membership, NO exempt path" is not
   edited: it stays true.

**Where the door does not apply.**

- **A mesh on a basic-tier relay** (the tier ADR 0028's text calls free). Such a relay
  keeps no member list, so there is nothing to deliver to it: it admits the new machine
  on its voucher and its own certificate. The other machines learn of the new one from a
  coordinator that is one of the mesh's own machines, and that machine's admission
  refuses the new one until it holds the new snapshot: the hook of fact 4, from the other
  side. **So on such a mesh one by-hand copy to an existing member remains at every
  add.** As read of the ADR and that hook; unrun, since no such relay is built. Closing
  it means changing what a seat's own admission accepts, which is the mesh's security
  boundary and not a relay rule. Ruled (`‹cf: ruling id›`): it is decided when that tier
  is built, and nothing is designed for it now.
- **A relay of one's own, in single-mesh mode.** It takes no vouchers, and the door as
  proposed is hosted-mode only. The by-hand copy remains.
- **The first machine of a first mesh** needs no door: the empty slot's window admits it
  (RUN, the spike's case 2).
- **After a relay restart, non-boot slots** are absent until the voucher path recreates
  them. The door cannot create or fill them. The standing warming path can admit a
  joining voucher holder, subject to its capacity and expiry, and its publish must name
  itself. As read; unrun for a joining machine after restart.
- **The boot-seeded slot is different.** Startup re-installs its configured snapshot
  (`crates/proxenos-agora/src/lib.rs` :389-413). If its verified set is nonempty, the slot
  is filled and the door still applies; a joiner absent from that set gets no warming
  exception. The boot slot never warms, including when verification drops every member
  (`slots.rs` :234-238). Restart alone does not solve that case.

**Stated, not closed.**

- A snapshot the root signed and the person never sent out can be installed at the relay
  by a machine it names. Today that needs a member. It is the never-installed signing seen
  from the relay.
- `future/0058`'s second residual (a seat stranded outside a relay's stale view) would be
  correctable through the door by a seat the newer snapshot names. Unrun, and not claimed.
- The timing signals named above: whether a root has a slot on the box, whether it is
  filled, and whether submitted bytes are the installed ones.
- The door's id is unsigned. A wrong id fails closed. A substituted id, together with
  control of the UDP path to the relay host's signed address, hands its holder the
  voucher and the snapshot: the mesh's map, which §Keeping the mesh's map away from a mail
  service keeps from a mail service. Nothing installs from it.
- The per-source cap counts direct paths only, many addresses defeat it, and machines
  behind one NAT share one share.
- A busy slot's reclaim has no bound until the door's build closes owed t9/47.

**The first run's carried list (#857): where each goes.** No owed numbers here; the
coordinator assigns any. SR reviews R2b's whole change, so every R2b row below is also in
its review.

| | Item from #857 | Where it goes |
|---|---|---|
| Not built 1 | The config table and agora's start-up wiring | R2b |
| Not built 2 | P1 item 6's event line and its source value | R2b, with the event names and source value approved as text |
| Not built 3 | P1 item 8's remaining pins: a submitter not named, through the wiring; eviction; a member installing the door's epoch; a relay without the door's table (no door listener starts; the coordinator's existing admission and install semantics remain, with the per-source cap as its own setting gives it) | R2b (§What the builder pins) |
| Not built 4 | P1 item 2's fixed bind address and port | R2b; the port is recorded in the ADR at the build |
| Not built 5 | A rebuild that drains submissions in flight (they see close code 0, not the refusal) | R2b if rule 8's pick is a bound by rebuild. Otherwise a stated open item: a submission in flight at a close or shutdown sees code 0 |
| Not built 6 | One decision for the door and the gate; a step-9 refusal logs no rollback line | R2b (step 9 above) |
| Not built 7 | A Linux port of the measurements' host and CPU readers (they refuse to run off macOS) | A stated open item. Needed only for a measurement on Linux, as one on a relay box would be, which needs the operator's separate word. R2b's three memory measurements need it only if run on Linux |
| Not built 8 | A bound on reclaiming a slot whose decision is in flight at every prune (owed t9/47) | **R2b closes it:** its plan proposes one of t9/47's candidates (a count of skipped ticks, then a bounded wait; a prune-pending mark that refuses new intakes; or a wait outside the registry lock) and closes the item with its pin, proved to discriminate: a slot whose decision lock is held at every prune is still reclaimed within N ticks. The door's step 5 is the case it is owed for |
| Not built 9 | A deadline on the door's answer write and stream shutdown | R2b builds it, with a pin whose client never reads; SR checks the flow-control reading it rests on |
| Not run 1 | The read deadline over a real relay path | A stated open item: the door's live leg (§Size), or a relay-box run on the operator's word |
| Not run 2 | UDP 443 on a relay's address | A stated open item: the door's live leg. R2b proposes the port |
| Not run 3 | The relay boxes' core counts | A stated open item, outside this track; it decides whether the full pass's CPU is material |
| Not run 4 | A fresh-key flood at full rate | R2b, on the loopback rig, with the per-source cap's pins (many keys from one address). From many hosts at full rate: a stated open item, the door's live leg |
| Not run 5 | The three memory instruments | R2b, before the rule 8 pick (the operator's) |

**The coordinator-roles design and the door's paths.** Read at `design/coordinator-roles`
`bee63571509cb67a0bc7f795593486481650a742`. Its three normative texts are approved by name
there; its other text is PROPOSED; its choices H, I and J are marked selected there, and C
is open. Every dependency below is open.

- Under its A1-default, every endpoint built through the transport's constructor carries
  its rule about members with no capability key unless its bind names an exemption, and
  every membership view states its answer to the rule's question, with no default. The
  join step's short-lived endpoint carries the rule with no extra step.
- **Its choice C** (the dial side's protocol list) does not bear on 2b: that design's own
  text says that with form 2b the list stays one name, since the door is a member of no
  mesh. Nothing here depends on C.
- **The door's accept path.** The door's endpoint is a third acceptor in agora, beside the
  single-mesh and hosted coordinator routes, and its view admits any endpoint
  (`door.rs` :180-190). Under that design's approved text, that view must state its
  answer. Under its H (incoming connections), an accepted connection is a candidate with
  no stream methods until a named route promotes it; agora's routes are explicitly
  exempt and bound to their persona; and a missing exemption fails closed. So the door
  needs its own named, exempt route. Whichever of the two builds lands second adds it.
  Forgotten, the door refuses every submission: closed, to the by-hand copy.
- **The join step's dial.** Under its J (outbound first use), a dial returns a candidate
  that only the registrar or a named route makes usable. The join step has no registrar
  and is not a coordinator client, so its dial of the door needs a named route of its own:
  outbound only, to the door's id, on the door's protocol. Forgotten, the submission fails
  closed. Open, with J2b's submit.
- **The rule's local half.** A joining machine with no capability key would dial only for
  coordination, so its join step could not reach the door. The join step makes both of
  the machine's keys, so a joining machine is keyed and this does not bite. Were it ever
  keyless, the submission fails closed to the by-hand copy.

**What the builder pins,** each proved to discriminate.

- **Proved in the first run, re-proved where the build changes their code:** the fence's
  pins above; and the vehicle's: the set committed is the one verified at its one clock
  (`the_door_commits_the_set_verified_at_its_one_clock`); a publish that empties the slot
  mid-intake refuses the door (`a_publish_that_empties_the_slot_mid_intake_is_refused`); a
  concurrent install at the candidate's epoch, or a newer one, refuses it
  (`a_concurrent_install_at_the_same_epoch_refuses_the_candidate`,
  `a_concurrent_newer_epoch_refuses_the_stale_candidate`); a concurrent identical install
  answers "already current" (`a_concurrent_identical_install_answers_already_current`),
  including after a same-epoch re-evaluation
  (`already_current_follows_same_epoch_re_evaluation`); a prune before or during the
  intake refuses it, as detached (`a_prune_mid_intake_refuses_the_door`,
  `a_slot_pruned_before_the_door_is_refused_as_detached`,
  `a_slot_pruned_for_being_empty_is_refused_as_detached`); every case is refused and none
  fills (`the_door_refuses_each_case_and_never_fills`); every refusal is one identical
  answer (`every_door_refusal_is_one_identical_answer`); and the bound's permit and the
  read deadline are released on every exit path
  (`the_bound_and_the_deadline_are_released_on_every_exit_path`).
- **Owed at the build:** the order of steps 6 and 7 (bytes the root did not sign, at any
  epoch, are refused at the signature and never reach the epoch comparison); step 9 as the
  gate's one decision, its epoch refusal logging the rollback line; the answer's deadline
  (a client that never reads); the per-source cap (a validated address over its share is
  refused before any handshake; an unvalidated one is asked to retry; a closed connection
  frees its share; the coordinator endpoint is covered; a relayed connection is not
  counted); owed t9/47's reclaim bound; P1 item 8's remaining pins (a submitter the
  snapshot does not name, through the wiring; a machine the new snapshot removed is
  evicted; a member connected to the coordinator installs the epoch the door installed;
  with the door's table absent, no door listener starts, and the coordinator's existing
  admission and install semantics remain, with the per-source cap as its own setting gives
  it); the cap's own setting (with it off, the coordinator's accept behaviour is today's;
  a changed value takes effect without a new build); that the join endpoint admits the
  door's id only for its own dial on the door's protocol; and transport retention under
  the policy rule 8 picks, including sequential refused handshakes with fresh ids.

**Size per answer.** Sessions; every figure is an estimate, unmeasured.

- **The form.** 2b, selected: R2b is 3 to 4 (was 2 to 3), the relay builder's estimate
  after its run. Its drivers: the per-source cap in the transport; the signature-only
  check in the certificate crate; the door's key, config table and fixed bind; the one
  decision; the answer's deadline; owed t9/47's bound; and the three memory
  measurements. On the joining side, J2b's submit gains the widened hook and the door's
  id inside its 1 to 2. 2a, not selected, would have carried five mitigations, two of
  them in the join step, and no phone change.
- **The memory, rule 8.** The residual accepted: no change. A bound by rebuild: about one
  more session in R2b (a fixed-port rebuild that drops every clone and drains submissions
  in flight), if the three measurements show a rebuild frees the residual. If they show
  it does not, the choice narrows to the residual or another form, and plan 2 returns.
- **Choice 5.** 5a: about half a session in the phone's builder for the id in the
  coordinates, a small addition to J2b, and plan 1's wording by name again. 5b: the same
  half session; nothing in J2b beyond the argument. 5c: nothing in the phone; a small
  addition to J2b; a seat release for each new relay box or door key.
- **What moves SR's row (1 to 2, unchanged):** the per-source cap reaches the coordinator
  endpoint every relay box runs today, so the review reads a change to a live path, not
  only the new listener. With one outside round at the same build, the upper end is the
  likelier. A judgment.
- **What moves R2b's further:** the rule 8 pick (above); a cap that must count IPv6 by
  prefix; and anything the security review or the outside round finds.

**3. Peers from membership on a mesh with no relay (`‹cf: ruling id›`).**

- **Warrant:** not a fix. Needed by people who run a mesh on one network with no coordinator;
  the test mesh is one. It commits us to a change in how a seat picks whom to dial. Cheapest
  alternative: pasted peer entries, which is the first build. Not on the hold's path.
- **Shape:** with no coordinator configured and local discovery on, a seat dials the members
  of its verified snapshot, and discovery finds their addresses. A listed peer still wins.
  Membership stays the gate at both ends.
- **Limits:** local discovery is off by default on macOS (`config.rs` :222-229), so a Mac
  must opt in; firewall entries stay by hand.

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| The machine's identity | Two public keys and a proposed name (often the hostname) | From the machine to the phone by whatever the person chooses: a nearby transfer, mail, a message, the clipboard, a code on a screen | The machine's state directory; the phone, in the composed request; and any mail or message service used | On the machine and phone: until the machine is removed from the mesh. In a mail or message service: that service's retention, which this plan does not control; the join screens say so |
| The root's public key | A public key | Phone to machine, the same channels | On the machine, at the destination chosen under G (G1, selected: its default under `<state_dir>/mesh/`; G2, not selected: the recorded effective destination, which may lie outside the state directory); under plan 1, its SHA-256 also in `join.toml` (choice B); any service used | On the machine: until it leaves the mesh; the hash in `join.toml`, until the next join replaces the file or leave deletes it. In a service: that service's retention |
| The signed snapshot | Every member's device uuid, endpoint id and capability public key, the relay names and addresses, validity dates | Phone to machine, the same channels; then seat to coordinator as today | On the machine, at the destination chosen under G (G1, selected: its default under `<state_dir>/mesh/`; G2, not selected: the recorded effective destination, which may lie outside the state directory); the coordinator's memory (unchanged); any service used | On a seat: until a newer snapshot replaces it. Coordinator: memory only, as today. In a service: that service's retention. It maps the mesh but holds no secret |
| The signed grant set (enforcing seats) | Grant records: seats, subjects, bindings such as host names and key fingerprints | Phone to machine, the same channels | On the machine, at the destination chosen under G if the join places a grant set (G1, selected: its default under `<state_dir>/mesh/`; G2, not selected: the recorded effective destination, which may lie outside the state directory); any service used | On a seat: until a newer set replaces it. In a service: that service's retention. It is never in the default join files (§Keeping the mesh's map away from a mail service) |
| The fingerprint a person types | 16 hex characters | Phone screen to the machine's keyboard | Nowhere; compared and discarded | The length of the step |
| The relay's coordinates | The coordinator's id and its relay address | Phone to machine with the signed files | Under plan 1, the join's settings file in the machine's state directory (`join.toml`), with the entitlement pair the join resolved; in the seat's first build, wherever the person pastes the printed lines (`config.toml`); any service used | On the machine: until the next join replaces the file or the leave step deletes it; pasted lines, until the person edits them. In a service: that service's retention |
| Join installation ownership evidence (PROPOSED base contract, choice G) | Exact install destinations and evidence sufficient to distinguish join-installed files from pre-existing files and from replacements the join does not own under G(b), selected (G(a), not selected, would own installed bytes only); format still requires the base builder's design | Local only, join to leave; never transmitted | In local custody at every read and write; the builder's proposed form must name its storage and custody before deletion ships | Through interrupted installs and leaves until owned deletion completes; absent or ambiguous evidence makes leave refuse |
| The join step's voucher request (once the door is built; approved as behaviour 2026-11-17; with or without plan 1) | The root's full public key; the machine's address as the sender | Machine to the entitlement address the daemon would use: the join's settings file, under anything typed in `config.toml`. With plan 1, the address is selected or confirmed as above; without it, the person pastes the printed lines before the standalone submission | The voucher, in the machine's state directory. At the service: whatever it records of a fetch today (`docs/future/0189`); this plan adds nothing there | The voucher: until it expires or is refreshed. The same request the daemon makes at its first start |
| A submission to the relay's door (once the door is built; approved as behaviour 2026-11-17) | The voucher; the signed snapshot; the submitter's endpoint id; its address as the sender | Machine to the relay that keeps the mesh's member list, directly by UDP to the relay host's address: the door cannot use the relay | Application RAM: the installed snapshot, the existing root-keyed epoch floor, and refusal counts. Transport RAM: per-endpoint-id state, and a residual per handshake (§Three plans, 2, rule 8); while a connection is live, a count for its validated source address (the per-source cap). With debug on (off by default): debug lines naming the endpoint and the slot, as the build ships them; the source address only with the deferred owed item, where its answer puts them | Snapshot: until replacement, slot pruning or restart. Floor: until restart or SIGHUP, surviving pruning. Counts: until restart. Transport per-id state: measured to end 30 to 60 s after the connection closes; the residual per handshake outlived that and grew with no plateau on the loopback rig, and a bound or the accepted residual is rule 8's open choice. The per-source count: until that address's last live connection closes. No new durable state, except debug lines while debug is on; their retention is open, not a number. No line above `debug` names a machine, a mesh or an address |
| The door's id (2b; once the door is built) | The id of the door's public key, per relay box | From the relay's operator to joining machines, by choice 5: in the phone's coordinates (5a, 5b) or built into the join step (5c) | Under 5a, `join.toml`; under 5b, the printed retry line; under 5c, the seat's binary; the phone under 5a and 5b | Until the next join replaces the file, the person discards the line, or a release replaces the binary. It is public and unsigned |
| The entered join code | A few characters derived from the installed snapshot and the machine's endpoint id | Machine screen to the phone's keyboard | The entered copy is compared and discarded; the expected value is stored with the pending add below | The entered copy: the length of the step |
| Pending adds | For each add signed and not yet confirmed: the machine's identity, its name, the epoch and the expected join code | Nowhere: it stays on the phone | The root app's storage, in a new file | Until the person enters the matching join code or removes the machine; the expected code survives loss of the exported epoch files |
| A join file in a password manager or a messenger (if the person chooses one) | The same bytes as the mailed files | To that vendor, encrypted by its design | That vendor | That vendor's retention; outside our control and unverified by us |
| A sealed join file (only if the envelope is built) | Ciphertext of the root key, snapshot and coordinates | The same channels | Any service used | That service's retention; it holds no readable map |
| A grant set carried by the relay's coordinator (only if that way is planned) | Grant bindings: host names, key fingerprints, user names | Seat to a company relay to seats | The relay's memory | While the relay runs and the mesh is connected; a new stream to a company machine, which is why the other way is recommended first |

The phone's own copies of what it signed are unchanged by this plan (the iOS app's retention of
exported epochs was not read).

### Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| The machine's transport and capability keys: generation | The machine's memory, from the system's random source | Plaintext seed, zeroized after use, never logged | The join step's process, as the daemon's account |
| The machine's keys: at rest | `<state_dir>/mesh/` on that machine | Plaintext hex, owner-only from creation (mode 0600; on Windows an owner-only DACL), as the transport key is today | The daemon's account and the machine's administrators |
| The machine's keys: transit | **Never.** Only the public halves leave | — | — |
| The machine's transport key: use at the join (once the door is built) | The join step's memory, for one outbound exchange with the relay's door, under the machine's ordinary admission widened by the door's id for that one dial (2b) | As loaded from the key file; never sent | The join step's process, as the daemon's account. On a first join the daemon is not running the mesh yet. On a retry while it is, two processes each hold an endpoint under the key for that exchange (unrun) |
| The machine's keys: backup and recovery | Wherever that machine is backed up, as today | Plaintext in the backup: the standing named residual for the transport key now covers both (`keyfile.rs` :28-36) | Whoever holds the backup. Recovery is retirement: a new identity, never the old one (ADR 0030) |
| The public identity | The machine, the channel, the phone | Public | Anyone on the channel; substitution is bounded by the comparison only |
| The root key | The phone's secure hardware | Hardware-held, unchanged | The root app, with the person present |
| The root's public key | The phone, the channel, the machine | Public | Anyone on the channel; substitution is bounded by the confirmation only |
| The door's own key (2b), on each relay box that runs the door | The relay box, at the path the door's config table names | Plaintext hex, owner-only (mode 0600), injected by the deployment and loaded, never generated, as the coordinator's transport key is (`crates/proxenos-agora/src/config.rs` :147-151) | The relay's service account and the box's administrators. Its id is public and unsigned. A holder of the key who also controls the path to the relay host receives submissions meant for the door; nothing installs from them (§Three plans, 2) |
| A join-only sealing key (only if the envelope is built) | The machine: made by the join step, deleted when the join completes | Plaintext, owner-only, like the other keys; its public half travels with the identity | The daemon's account. It protects privacy of the files in transit and nothing else |

No private key is on any composing machine at any step. That closes owed t13/83's requirement
for seats; the relay coordinator's case stays in phone-compose's slice A.

### Approval surface

| Question | Answer |
|---|---|
| What exactly does the approver see? | The standing review. A new machine's row gains the eight key-binding words over the two keys being signed, beside the phone-allocated identity it shows today, and the name the person gave |
| Can a compromised composer change what is signed without changing what the approver sees? | The composer is the app that holds the root (phone-compose's engine), so the question moves to the input. A substituted identity changes the words the row shows, because the words are computed from the same keys the certificate is minted from. It is caught only if the comparison is made, which is why its form (W1 to W3) is a decision and not a detail |
| Is it a diff or an inventory? | A diff against the phone's record, unchanged |
| Where does human-readable naming come from? | The phone's local names. The machine's proposed name is untrusted input shown as an editable suggestion, as today |

On the machine the person authorizes one thing: pinning a root. The machine asks for the
16 characters the phone shows and shows nothing of its own until they match (ruled,
§The root-key confirmation). Under plan 1, a person supplying a custom service
authorizes a second thing: the address that will receive the root's public key. They see
the address and suffix and type the address's host. The ordinary built-in-ring case needs
no such confirmation; mixed sets and missing inputs refuse the join's settings (ruled).

**With grants on the add** (when that work ships): a template produces an ordinary grant
record, so it renders as the standing grant card, marked added, through the same diff as an
imported record; nothing is signed that a card does not show. The card names its seat from
the phone's local names. A new machine's name is not stored until signing, so the screen
adds the name the person just gave to that map (an unguarded file; RUN, the spike's row S:
no guarded edit is needed). **An imported request's new-machine or key-change row**
is refused in builds testers install, and labelled as not compared with the machine in
development builds, which keep the importer for the runbooks (§The screens).

### Disclosure

**Disclosure:** user-visible on both sides. A changelog entry for the daemon's join step,
for the join's settings file as a second source of daemon settings (plan 1), and
for the root app's file type and new-machine row; a user guide page for adding a machine
(`docs/user/` has no page on adding a machine); the beta tester notice's "Joining" section
(`beta-2` `docs/beta/README.md`) changes when the path ships. The join screens state that a
mail or message service keeps a copy of what is sent through it. The tester notice's table of
what the beta records and the website's privacy page may each need a line for that copy;
both go through the coordinator, and the website is not this track's to edit. If the door
is approved, what a relay receives from a machine it has not admitted yet (its address and
endpoint id, with the snapshot) is one more line for the same two texts, and so is that a
relay with debug on to diagnose a problem logs those ids, and those addresses once the
deferred owed item lands: the trade-off the operator named for free relay access in
testing.

### Evidence

**Evidence:** the host spike carries a record under clause 2 (its findings decide the size
and which rule changes are asked for). Each attended device session carries one under clauses
1 and 4 (real phones and machines; a ceremony leaves no code), and the relay door's leg on a
live relay one under clause 1. The builders carry none beyond what their pins need under
clause 3, named in their kickoffs.

### Deferrals

Four, by the operator's rulings. The relay door's debug-log hatch, past debug lines
naming the endpoint and the slot: the source address, the route (the opt-in event sink, or
the journal's allow-list, which reopens `docs/future/0188`'s close), the switch and the
retention, deferred to an owed item (`‹cf: owed id›`) by the operator's word
(`‹cf: ruling id›`), proposed due before the door serves testers (R3). A Windows join is
not one step until that seat has an installer and a service (`‹cf: ruling id›`). It is
not a condition of the onboarding hold; it is an owed item, due before any Windows tester
is admitted (`owed/release-readiness/t13/90`, filed by the coordinator). Two more follow
from the picks of 2026-11-15 and are planned after, as owed items the coordinator files: a
join or leave
that stops the daemon itself (E2, `‹cf: owed id›`), and a relay picker that needs no
`[mesh]` table (beside choice C's C1, `‹cf: owed id›`). The limits stated above are residual lines, accepted by design if the
operator agrees: the two limits of the fingerprint step; 64 bits for each comparison; an
imported request's rows are not compared wherever the importer stays; a root copied in by
hand is trusted at start; firewall entries by hand; the services' retention; and, with the
two plans, the coordinator's id as an unsigned coordinate, the door's id as another
(2b), a door that a network blocking UDP cannot reach, the timing signals the door does
not close, the per-source cap's limits (direct paths only; many addresses defeat it; one
NAT shares one share), and the by-hand copy on a free relay.

Same-screen copying of the fingerprint, the review's third limit, is closed by the
operator's answer (§The root-key confirmation). The comparison's work estimate is per
fixed target, with the stated multi-target reduction. The door's retained transport
state was measured on the loopback rig; three more measurements come in the door's build,
and then the operator chooses (§Three plans, 2, rule 8); its application counters do not
describe all retained state. Until the door's build closes owed t9/47, a busy slot's
reclaim has no bound. Under plan 1, two more are
stated: the desktop app's relay picker does not work on a joined machine until a `[mesh]`
table is typed (choice C's C1; the owed picker above), and a person's own typed `[mesh]`
table still stops the daemon after a leave. In the base, the person stops the daemon
before a join or a leave (E1; the owed E2 above).

## Alternatives considered

- **A page that hands a machine its join files (the first idea of 2026-11-12).** It lost on
  the compose session's six checks, which the arbiter spot-checked and which stand: nothing
  can be pre-signed before the machine has keys; a sender inside the root app is against the
  bounded-egress rule; a page, or a lookalike, would choose the root a machine trusts, so the
  root confirmation must be shown by installed software; any automatic write on the seat is
  normative; a browser transport and its default relays are unverified; and it must hold for
  a first machine, a headless one and a mesh with no relay. One of its notes is not designed
  here and stays open: an existing member machine could be the sender to a new one.
- **Keep making keys on a composing machine, behind a better tool.** It lost to the ruled
  direction and to t13/83: a private key still crosses machines.
- **A daemon that waits without a root (I2).** It lost to I1: it changes a start-up refusal
  on every platform to save one command.
- **A code from the phone to the machine's camera (P3).** It lost: a camera and a scanner on
  the machine, no headless reach, for 1.6 kB that mail or paste carries.
- **A peer transport to carry the join (shapes A and B) as the first build.** It lost to the
  share sheet on this plan's numbers: under 6 kB in total, and a non-member cannot use the
  managed relay. It stays as a later phase to be measured, not as a rejected idea.
- **A confirmation instead of reading the other device** (W1, R1). It lost by the operator's
  answer: a tap forces nothing.
- **The phone uploads the snapshot** (D2). It was sized, as asked, and not chosen: it changes
  two clauses of the bounded-egress rule and does not fit the Android root app's first build.
- **Printed config lines only.** It lost by the operator's answer to planning the write for
  the first build; the lines are still printed, and the seat's first build ships them.
- **The join step as a second writer of `config.toml`.** This plan's first answer to the
  line above. It lost by the operator's direction: a join cannot tell what it wrote from
  what a person typed, so a leave can remove nothing and a rebuilt mesh meets stale items
  (§Three plans, 1, where it is the stated alternative).
- **A join that replaces an installed root in one step.** It lost by the operator's
  answer: a rebuilt mesh is the reverse step and then a join. A rebuild in one command is
  flagged as an ease-of-use item for the restore and rebuild work.
- **The by-hand copy to an existing member as the lasting answer.** It lost to planning the
  relay rule; it stays as the first build.
- **Labelling an imported request and stopping there** (O1). It lost by the operator's
  answer: it leaves the ruled comparison optional for anyone handed a file.
- **Other forms for the never-installed signing** (a tap, a typed epoch, a signed receipt, the
  phone reading the installed snapshot). They lost by the operator's answer to the join code
  with pending adds; the last two stay available as stronger forms.
- **Grants before the hold's path ships, and a second composer for them.** Both lost by the
  operator's answer: grants wait, and phone-compose's engine is the one composer.
- **Asking for only some of the eight words.** It lost: an attacker who can match some words
  by trying keys is caught only if the others are asked.
- **A route for the door on the relay's own server.** Closed by the spike: it needs a fork
  of the relay library, and a patched pin is a security review at every version move.
- **The door on the coordinator's existing endpoint, by protocol name.** It would change
  that endpoint's admission, which decision 7 calls recast and not weakened, and it would
  still need a fixed address. A second endpoint leaves that admission byte for byte.
- **The door under the coordinator's identity (2a).** Run beside the own-key form in the
  relay builder's first run: it works only with five mitigations, two of them in the join
  step, and its forgotten steps fail on the coordinator path, two of them silently. Not
  selected by the operator after the run.
- **The epoch compared before the root's signature.** The first run's vehicle did this,
  for want of a signature-only check; it lets a voucher holder learn the installed epoch
  and the floor by timing. Not selected.
- **A door that takes a snapshot from anyone, a rate charged per root, and a daemon that
  submits by itself.** Each is a row in §Three plans, 2, with what it costs; each lost by
  the operator's answer.
- **The entitlement address from the phone's share, and the ring table in a file.** The
  first lets unsigned text name any address for the root's public key; the second lets a
  file on disk name it. A signed relay address picks a built-in pair instead.

## Risks

- **A person skips or fakes a comparison.** Noticed only afterwards, as an unknown machine in
  the mesh or a machine in the wrong mesh. W2 withholds the phone's answer, and the machine
  shows nothing of its own before a matching entry (ruled). Removal at the next ceremony
  remains recovery. A machine that joined the wrong
  mesh serves that mesh's members until its root is replaced: the join step has a reverse
  (§What the machine does with what it receives, 6).
- **The as-coded facts are wrong.** Facts 2 and 4 and the relay's admission are now RUN, on
  loopback, as demonstrations: none is pinned by a test shown to fail on weakened code, and
  none ran on a public relay. The builders pin what they build on; the attended sessions
  run the live legs.
- **The registered file type does not behave as assumed** under the project's generated
  Info.plist or the guard script on `beta-2`. The build and the guard script are RUN (the
  spike's case 7) and pass. What is left is the tap on a device; the fallback is the
  importer as today.
- **The command surface freezes too early.** Bounded by keeping the join step's output
  human-read in the first build and promising no script contract until a tester needs one.
- **The size is read as a date.** Every number below is an unmeasured estimate in sessions,
  and the device sessions wait on phones that are in use by the release track.
- **A phone-composed grant set revokes by omission.** If the phone's grant record is behind
  or was rebuilt after a loss, composing a replacement set would revoke records the phone
  cannot see. Bounded by refusing to compose grants in that state, and by the standing
  review, which shows removals when the record is intact (§Grants).
- **The relay door is abused.** Anyone can get a voucher for a root they know, so anyone can
  submit. Nothing unsigned installs, and nothing installs that does not name its
  submitter. A submission the root did not sign costs the voucher's check and one
  signature check after its handshake. On the loopback rig, the signature-failure case
  took about 0.2 ms elapsed per in-process decision. The separate non-full-pass floods
  reported 0.23 to 0.73 ms of total child-process CPU per completed flood connection; those
  figures are not additive. There, sixteen silent connections from one address
  held every slot until the read deadline and refused a real joiner; the per-source cap,
  picked and unsized, bounds one address's share, and many addresses still defeat it. The
  listener does not isolate shared resources from the relay and coordinator: the
  full-pass flood used 9.4 cores, a lower bound. The transport's per-id state ends 30 to
  60 s after a connection, but a residual per handshake grew with no plateau; the
  operator picks a bound or the residual after three more measurements. A join falls back
  to the by-hand copy; refusal counts alone do not measure retained transport state.
- **The door's id must reach every joining machine.** The own-key form was picked after
  the first run. Its id is unsigned and per relay box; where a machine gets it is choice 5,
  open. A missing or stale id fails closed to the by-hand copy, and a change of a door's
  key costs every holder that copy until it learns the new id.
- **The per-source cap changes a path that runs today.** It also covers the coordinator
  endpoint every relay box runs. Set too low, or counted per address where many machines
  share one, it refuses real connections there. Seats reach the coordinator through the
  relay with no address hint, so their connections start relayed and are not counted (as
  read, not run). Bounded by its pins, the listener's security review, and its own
  setting, which can turn it off or change it without a new build.
- **The door is unreachable where UDP is blocked.** Then that add needs the by-hand copy.
  How many testers' networks block it is unmeasured; the attended adds are the first data.
- **A new listener on a company machine.** It reads one request from a machine the
  coordinator's standing admission refuses. That endpoint's hook closes such a machine
  after the handshake, before any stream (the handshake itself completes on
  both, as read, `iroh-1.4.1/src/endpoint/connection.rs` :346-360). Bounded by one
  protocol name, one request, and the bounds above. The operator ruled a dedicated
  security review of the listener before any relay runs it, the beta relay included.
- **The gate change reaches the publish path.** The door's intake is added to the gate
  every member's publish goes through, and by the operator's answer the gate's final
  decision is one step with pruning for the publish path too. That touches a path that
  works today. Who may publish and what installs do not change. Built and merged in the
  first run (#857), as a small addition. Bounded by its pins, each proved to discriminate:
  a member still publishes its own removal, and a same-epoch re-evaluation still heals.
  That with the door's table absent no door listener starts, and the coordinator's
  existing admission and install semantics remain with the per-source cap as its own
  setting gives it, is pinned at the door's build. A
  busy slot's reclaim has no bound until the door's build closes owed t9/47.
- **The join step picks the wrong ring.** The unsigned coordinates choose among signed
  relay addresses. By the operator's answer the join refuses its settings on mixed
  effective rings and on missing coordinates, rather than inferring dormancy from the
  coordinator. A relay host matching a listed suffix still needs the person's root to
  authorize it; the suffix alone does not establish its operator.
- **A second place for settings is misread.** Under plan 1 a machine's coordinator and
  entitlement address can come from the join's file while `config.toml` shows nothing. A
  typed entitlement pair left from an earlier ring wins over the join's and can keep the
  machine off its relay. Bounded by the daemon naming each item's source at start, by
  the join and leave steps printing every typed line that is in force, and by the lines
  still being printed for a person who prefers to type them.
- **A machine joined under plan 1 is rolled back to an older daemon.** That daemon does
  not read the file, so the mesh is off and it says nothing. The printed lines, pasted
  into `config.toml`, are the way back.
- **The pending list is lost** (a restored or replaced phone). The adds it held are then
  carried without a decision, which is the gap again for those machines. The standing
  restore path already asks the person for the fleet's installed epoch; the compose screen
  says the list was lost and names every member signed after that epoch.
- **Rollback.** The generator, the join step, the screens and the row can each be removed,
  and identities already enrolled stay valid. The join's settings file can stop being
  read: its two items are the same lines the step prints. Two things are not removable once used: the
  file type's identifier, once such files exist, and the ADR amendment's door, once seats
  rely on it.

## First milestones

1. **The host spike** passed on 2026-11-13 (its record is named in the header). It passes
   when it has run, on one machine with no phone: a key pair made
   with no root installed, carried through a certificate and an envelope; the words equal on
   the Rust and Swift sides for that pair; a first-snapshot fetch attempted by a machine with
   only a root key; a non-member's admission at a filled relay slot and the first machine's at
   an empty one; and the file-type registration built and checked against the guard script.
2. **The seat's join step** passes when a machine with nothing installed but the daemon makes
   its keys, shows its identity, takes the phone's files, refuses a wrong fingerprint and a
   snapshot that does not name it, and installs with correct custody on macOS, Linux and
   Windows.
3. **The phone's add flow** passes when a tapped identity file opens the root app, the add
   cannot reach the review until all eight of the machine's words are entered, the new
   machine's row shows the words and the name, and the add stays pending until the join code
   is entered.
4. **The relay door** passes when a machine that is not yet in the relay's copy submits the
   snapshot that names it, the relay installs it, the members connected to the coordinator
   receive it, and the machine is then admitted; and when a snapshot under another root, an
   older one (from a machine it names too), an oversized one, one that does not name its
   submitter, and any submission for an empty or absent slot are each refused, all with
   one identical answer.
5. **An attended add** passes when a person adds a Windows machine and a headless Linux
   machine from an iPhone with no composing machine, no spike tool and no private key leaving
   either machine (J4, with the config pasted by hand and the by-hand copy); and, with the
   door (R3), on the managed relay, no by-hand copy to another member.

### Size (kickoff item 10)

Sessions are about four commits each, and a plan round counts as one session. **Every
number is an estimate, unmeasured.** This table was restated on 2026-11-14, after the
operator's answers on the two plans; the earlier figures are kept beside the new ones.
It was re-stated on 2026-11-15 after the picks on plan 1 and the base: no figure moved.
What the picks change inside the J2 and J2b rows is said in those rows. It was re-stated
again on 2026-11-17, after the relay builder's first run and the operator's picks on it
(§Three plans, 2): the relay rows moved, and the hold no longer waits for the door
(below).

| Session | What it is | Sessions | Waits on |
|---|---|---|---|
| J1 | The host spike (no device): the as-coded facts, both grant shapes, the file type against the guard script | 1 (done) | — |
| P1 | The plans that return to the operator. First written 2026-11-13 (done); reviewed by another model family and fixed twice (never in a number). Then two returns that the first figures did not have: plan 1 as the join's own settings file, with plan 2's text brought to the rulings (done: plan 1's wording and the base contract's approved by name 2026-11-15), and **this one**, plan 2's return after the relay builder's first run (the form as picked, the memory measurements, choice 5, and the wording for approval by name) | 1 (done) + 1 (done) + 1 (done: approved as behaviour 2026-11-17) | — |
| J2 | The seat's join step, **base part**: the keys, the identity, the intake, the fingerprint prompt as ruled, the install, the join code, the printed config lines, the reverse step for the trust files, and the exclusion and install-ownership contract (choices E and G). It writes no settings and submits nothing | 2 to 3 (was 1 to 2: E's earlier exclusion on three platforms, with its first-start demonstrations, and G's install record, with its own design; its builder re-estimates in its own plan). Unchanged by the picks: E1, G1 and G(b) are the answers this figure was estimated for | Released by the operator; E and G, on which its launch waited, answered 2026-11-15 |
| J2b | The join's settings file and the daemon's read of it (plan 1), and the submit to the relay door (plan 2, choice 4a: the voucher fetch, the dial, the retry command); with plan 1, F's snapshot selection with F1, and H2's whole-command refusal | 1 to 2 (unchanged). F1 was the recommended answer. H2 is not: it replaces H1's residual report, its crash-recovery text and its dormancy and voucher-withholding pins with one refusal before mutation and its pins, so the earlier lean to the upper end, given for F and H, is withdrawn (a judgment, not a measurement). Under 2b the submit also builds a join endpoint whose hook admits the door's id, and takes that id as choice 5 picks; that stays inside the range. Not on the hold's path, by the operator's answer of 2026-11-17 (below) | Plan 1's approval by name (given 2026-11-15); for the submit, plan 2's approval, choice 5's answer, and R2b's door |
| J3 | The phone: the file type, the intake, the words entry, the add and first-mesh screens, sharing, the fingerprint screen, pending adds and the join code | 2 to 3; plus about half under choice 5's 5a or 5b, for the door's id in the relay's coordinates | J1; phone-compose's engine and emitter (its S1 and S2); the iOS base, which is `beta-2` today |
| R2 | The relay door, **first part**: the first run of BOTH door forms across the matrix the review named; three measurements (what a flood of refused submissions costs; one transport record's size and its growth under repeated fresh-key attempts; the close-and-rebuild); and the gate work, the final decision as one step with pruning for the door and for the publish path. The measurements run on a loopback rig on the development machine, not on a relay box. **Done:** merged as #857 on 2026-11-16 | 2 to 3 (done) | — |
| R2b | The relay door, **the build**, in the selected form (2b): the per-source cap in the transport; the signature-only check in the certificate crate; a fixed bind address, the door's key and its config table; the door's steps, with step 9 as the gate's one decision; the answer's deadline; owed t9/47's reclaim bound; the three memory measurements, then the bound if rule 8 picks one; the counts and events; the approved ADR and invariant text; and the pins | 3 to 4 (was 2 to 3), the relay builder's estimate after its run; about one more if rule 8 picks a bound by rebuild | Plan 2's approval by name. Rule 8 may stay open at that approval: the build runs the three measurements first, and the operator picks after them |
| SR | A dedicated security review of the door's listener, ruled as a precondition before any relay runs it, and its fixes. It also reads the per-source cap, which changes the coordinator endpoint every relay box runs today | 1 to 2 (unchanged; the upper end the likelier, a judgment) | R2b's change complete |
| R3 | The relay door's live leg, its own later session by the operator's answer of 2026-11-17: on devices, the join's settings file and the door's submission on the beta relay, deployed there by the operator; and what the loopback run could not measure (the read deadline over a real relay path, UDP 443 on a relay's address, flooders on other hosts) | About 1, attended (a judgment) | J2b, R2b, SR; the debug-log hatch's owed item (proposed); the operator's word for the port and the config table; the phones |
| J4 | Attended adds on devices, with the config pasted by hand: iPhone with a Mac, with Windows, with a headless Linux machine; a first mesh. The door's leg left J4 for R3 by the operator's answer of 2026-11-17 | 1 to 2, attended (estimated with the door's leg in it; a judgment) | J2, J3; the release track's use of the phones |
| L1, L2 | Peers from membership: the plan, then its builder | 1 + 1 | L1 after J1; L2 after the operator's answer |
| G1 | Grants on the add: the plan, then the templates and the rule change. The engine's carry-forward of the standing set is phone-compose's, and is not in this number | 1 + 2 | The hold's path shipped (slice A and path A, not the door); phone-compose's engine composing a replacement grant set; J1's exact lines |
| G2 | Grant-set delivery: the plan, then the seat and the other end | 1 + 2 | G1's plan |
| G4 | An attended add with grants on an enforcing seat | 1, attended | G1, G2 |
| K3 | The sealed envelope, only if chosen | 1 | Decided after the first attended add |

**By path, with each sum shown:**

| Path | What a person still does by hand at each add | Sum | Sessions |
|---|---|---|---|
| A. The join alone (J1, J2, J3, J4) | Pastes the config; sends the snapshot to one existing member; on a mesh with no relay, a peer entry on every machine | 1 + (2 to 3) + (2 to 3) + (1 to 2) | 6 to 9 (was 5 to 8) |
| **B. No by-hand step on a relay that keeps a member list**, counted as before (J1, P1's first writing, J2 and J2b, J3, R2, R2b and R3, J4) | Nothing beyond the join itself on a Proxenos ring. On a network that blocks outbound UDP, the by-hand copy to one member. On a basic-tier relay, when one exists, the by-hand copy to one member at every add (as read of the ADR, unrun) | 1 + 1 + (3 to 5) + (2 to 3) + (5 to 7) + (1 to 2) + 1 | **14 to 20** (was 13 to 19 before R3 split from J4, then 12 to 18 and 11 to 17; first 11 to 14); plus about half under choice 5's 5a or 5b, and about one if rule 8 picks a bound by rebuild |
| **B, with what is now on its path** (adds the two plan returns and the ruled security review) | The same | B + 2 + (1 to 2) | **17 to 24** (was 16 to 23, 15 to 22, then 14 to 21); the same additions |
| C. B and the mesh with no relay (adds L1, L2) | Firewall entries only | B + 2 | 16 to 22 counted as before; 19 to 26 with what is now on the path (were 15 to 21 and 18 to 25) |
| Grants, on top of any path (G1, G2, G4) | — | 3 + 3 + 1 | + 7 |
| The sealed envelope, on top of any path | — | 1 | + 1 |

- **The onboarding hold no longer waits for path B** (`‹cf: ruling id›`). On 2026-11-15,
  after the relay builder's first run, the operator ended the hold without the door: it
  ends when phone-compose's slice A and the join with the by-hand copy have shipped. The
  door continues as its own track and does not gate onboarding. The cost stated with the
  answer: an outside tester makes one by-hand copy per added machine until the door lands.
  This supersedes the end point of 2026-11-14 (`‹cf: ruling id›`), and the decision of
  2026-11-15 to decide after the run (`‹cf: ruling id›`). Grants and the mesh with no
  relay are not conditions of the hold.
- **Which sessions the end point names** (`‹cf: ruling id›`, 2026-11-17): phone-compose's
  slice A and the join with the config pasted by hand (path A: J1, J2, J3, J4). The join's
  settings file (plan 1, built in J2b with the door's submit) is NOT part of it, so J2b is
  wholly off the hold. J4, the attended adds, no longer waits on the door, and the door's
  live leg became its own later session, R3, after R2b and SR. Path A is 6 to 9.
  - *The whole hold,* adding slice A at four, as counted before (its PRD at
    `e42be891f867e418aaaec6a20e84fb0b3050edf1`): 10 to 13 (was 19 to 26 with the door).
    Done so far, as this PRD last counted on 2026-11-15: J1, and slice A's first session
    and plan round.
- **The grants work follows the new end point** (`‹cf: ruling id›`, 2026-11-17): it may
  start once slice A and the join with the config pasted by hand have shipped, not after
  the door. The answer of 2026-11-13 had tied it to the hold's path, which was then path B.
- **How the relay builder's first run moved it.**
  - *The form.* The own-key form was picked. The build grows to 3 to 4 (was 2 to 3), with
    the cap, the signature-only check and the other drivers in its row. The joining machine
    must be told the door's id: about half a session more in the phone's builder under 5a
    or 5b, none under 5c (§Three plans, 2, choice 5).
  - *The memory.* Not picked: three more measurements come first, in the build. The
    residual accepted moves nothing; a bound by rebuild adds about a session; if a rebuild
    does not free the residual, the choice narrows and plan 2 returns.
  - *The flood.* Material: sixteen silent connections refuse every real joiner. The
    operator picked a per-source cap in the transport, unsized; it sits inside the build's
    3 to 4.
  - *The gate.* One step with pruning for every intake was a small addition, built and
    merged in the run; nothing returned to the operator.
  - *A relay-box measurement.* The run's figures come from a loopback rig. If the
    operator wants them from a relay box, that is a separate go and is in no number here.
- **Not in any number:** review rounds on a plan beyond the two returns; a review round
  that says BLOCK; the outside rounds on this text and at the door's build; the release
  steps below.
- **Path B's "no by-hand step" has two stated exceptions:** a network that blocks outbound
  UDP, and a mesh on a basic-tier relay (§Three plans, 2).
- **J3's 2 to 3 sessions include the importer's refusal** (O2, about half a session) and
  the join code with pending adds, both by the operator's answers. Removing the importer
  altogether (O3) is not in any path here: it waits on phone-compose's next slice.
- **"The join itself" still has acts on the machine:** running the join step, typing the
  fingerprint, and starting the daemon, which on Windows is not one step today.
- **What "shipped" needs beyond these sessions, none of it sized here:** the daemon in a
  released bundle on each platform; a root-app build that testers can install, with slice A
  in it; a user guide page and the tester notice's new text. For path B, not the hold: the
  relay door deployed on the relay the testers use, after its security review.
- **How the figure got here.** Part 1's clarification gave path B as 8 to 11; Part 2's
  sessions summed to 8 to 10, the number the operator was first given. The spike's
  findings made it 9 to 12 (a door on its own listener with an authenticated submitter;
  the ring table and the voucher fetch in the seat). The cross-model review's fixes made
  it 11 to 14 (the staged intake in the slot's gate; the whole first-run matrix; the
  transport's retained state; the whole-item comparison). The answers of 2026-11-14 made
  it the figures above.
- **No date follows from these numbers.** Session length is not measured, and the attended
  sessions wait on phones the release track is using.

### Session plan

Each session is its own branch and PR, with no stacked PRs. The first session that pushes
opens its PR. An evidence record is collected only after every lane is green on the head it
pins. No session starts a background loop. Each kickoff is written by this session, amended
by the session before it, and carries its Warrant line; the coordinator holds them.

| Session | Commits | Starts | Why the cut is here |
|---|---|---|---|
| J1: the host spike | The spike's cases and their record; the findings as text; the exact lines the plans need | Done 2026-11-13. No device | It runs every "as coded" fact before anything is built on it |
| P1: the plans | No code: this PRD amended with the spike's findings, the machine's settings and the relay rule's amendment; each put to the operator by name after a cross-model review. Returned twice more: plan 1 as the join's own file (2026-11-14; its wording approved by name 2026-11-15), and plan 2 after the relay builder's first run (2026-11-17, this text). The grant-seat lines stay in the spike's record for G1 | Written 2026-11-13; plan 1 rewritten 2026-11-14; plan 2 rewritten 2026-11-17 | Normative changes get their own approval, early. The relay rule was on the hold's path when this cut was made; it no longer is |
| J2: the seat's join step, base part | The generator and the keyfile comment; the identity and intake; the fingerprint step and join code; the config print; the reverse step for the trust files; the exclusion and install-ownership contract as the operator answered it (E1, G1, G(b)) | After J1, on the operator's release | One reviewable change to the daemon binary, on all three platforms' lanes |
| J2b: the join's settings and the submit | The settings file, its write, replacement and deletion; the daemon's read and merge at start; F1 and H2 as picked; the wording as approved; then the submit to the door | After plan 1's approval by name; the submit after plan 2's approval and R2's handoff | The settings change how the daemon starts on every platform; it is reviewed apart from the keys and the root confirmation |
| J3: the phone | The file type and intake; the words entry; the add and first-mesh screens; sharing and the fingerprint screen; pending adds | After J1 and phone-compose's S2 | One reviewable change to what a person reads and does on the phone |
| R2: the relay door, first part | The run of both door forms across the matrix the review named; the three measurements, on a loopback rig; the gate's final decision as one step with pruning, for the door and the publish path. It edits no ADR, invariant or rule text | Done: merged as #857 on 2026-11-16 | What the operator picked next (the form, the order, the flood) needed these results; the memory pick waits on three more measurements in R2b |
| R2b: the relay door, the build | The per-source cap in the transport; the signature-only check; the transport's fixed bind address; the door under its own key, its steps (step 9 the gate's one decision), bounds, answer deadline and refusals; owed t9/47's reclaim bound; the three memory measurements, then the transport's retained state under the policy rule 8 picks; the ADR and invariant text as approved | After the operator approves the amendment by name (rule 8 may be picked during it) | A relay change is deployed and proved on its own. Nothing is deployed by this session: the port and the config table are the operator's, in R3, and only after the security review |
| SR: the listener's security review | A dedicated review of the door's listener, and its fixes | After R2b's change is complete; before any relay, the beta relay included, runs it | Ruled by the operator as a precondition |
| R3: the door's live leg | The record of the door and the join's settings file on devices, on the beta relay | After J2b, R2b and SR, the operator's word for the port and the config table, and the phones. Attended | Split from J4 so that the door does not gate the onboarding hold (ruled 2026-11-17) |
| J4: attended adds | The record, with the config pasted by hand | After J2, J3 and the phones are free. Attended. The door's leg is R3's | The record pins an accepted head |
| L1, G1, G2: the later plans | No code | L1 after J1; G1 after the hold's path has shipped (slice A and path A); G2 after G1 | Each is a plan with a Warrant before its builders exist; their builders' kickoffs are written by those sessions |

## The operator's answers (2026-11-13)

Part 1's six questions went to the arbiter as one batch and were ruled by the operator the
same day (`‹cf: ruling ids›`). Paraphrased; the arbiter's record holds the words.

| Question | Answer | Where it lands |
|---|---|---|
| What makes each comparison "required" | Reading the other device, both ways: all eight words entered on the phone; the 16 characters typed on the machine, or given as an argument for an unattended install | §The screens |
| Whether a scan by the app counts as the comparison; which camera form | No camera in the first build. The words are always required. Both questions return after the first attended add | §How the identity reaches the phone |
| How the new snapshot reaches a managed relay | By hand in the first build; a plan for the relay rule, which returns to the operator. The phone's upload is not planned | §After the join; §Three plans |
| The machine's config | Plan the write now, for the first build. The join step writes only the named keys and still prints them. Approved only when its plan comes back | §Three plans |
| A mesh with no relay | Pasted entries first; a plan for peers from membership | §Three plans |
| The onboarding hold, given the sizes by path | It ends when phone-compose's slice A and this plan's path B have shipped. Grants and the mesh with no relay are not conditions | §Size |

**The second set, the same evening** (`‹cf: ruling ids›`):

| Question | Answer | Where it lands |
|---|---|---|
| The plan's greenlight | The host spike, J1, only. Nothing else is built until the two plans of the session after it return by name. No rule change is approved | The header; §Session plan |
| The never-installed signing | The join code with pending adds | §The never-installed signing |
| Mailed join files | The options that cost no mechanism in the first build. The sealed envelope is decided after the first attended add | §Keeping the mesh's map away from a mail service |
| The request importer | Restricted in builds testers install; removal there is the stated end | §The screens |
| The config write's entitlement address | A direction for that plan: a short built-in list per ring; any other address shown and confirmed. The plan still returns by name | §Three plans |
| Grants on the add, and who composes them | After the hold's path has shipped; then phone-compose's engine composes the replacement grant set. One composer | §Grants |
| Grant-set delivery | Members carry it to each other is weighed first, when that plan is written | §Grant-set delivery |
| Renewals and relay edits on the phone | Phone-compose's next slice, after its first one ships | §The screens |

**The third set, 2026-11-14,** on the two plans after their review (`‹cf: ruling ids›`).
None approves a plan's normative wording.

| Question | Answer | Where it lands |
|---|---|---|
| The fingerprint prompt (the review's third limit) | The machine shows nothing until the 16 characters from the phone are typed and match; a wrong entry says only that it did not match; afterwards it may show; the unattended argument is unchanged | §The root-key confirmation |
| The onboarding hold, at 11 to 14 sessions | It stands: it ends when slice A and the path with the relay door have shipped. That figure has since moved, and the hold is asked again with the restated one | §Size |
| The by-hand copy on a basic-tier relay | Decided when that tier is built; nothing is designed for it now | §Three plans, 2 |
| The config write: a config that already holds some items | Not ruled. The operator asked how such state confusion is handled, a rebuilt mesh included, and then gave the direction below | §Three plans, 1 |
| The config write: mixed rings or missing coordinates | Refuse the write whole. Carried over as a rule on what the join may write | §Three plans, 1 |
| The config write: an entitlement address given as an argument on a built-in ring | It must equal that ring's own (the named narrowing). Carried over | §Three plans, 1 |
| The config write: leaving | Manual in the first build, a receipt later. Superseded by the direction | §Three plans, 1 |
| **A direction on the config write** | The join writes a small file of its own beside the root key and the member list; the daemon reads it under `config.toml`; a new join replaces it and the reverse step deletes it; the mesh being on follows from it and the trust files; the app stays `config.toml`'s only writer. The plan returns by name | §Three plans, 1 |
| A rebuilt mesh | The join step keeps refusing to replace an installed root: the reverse step, then a join. A rebuild in one command is flagged for the restore and rebuild work | §Three plans, 1 |
| The door: who may submit | Only a machine the submitted snapshot names | §Three plans, 2 |
| The door: its form | The relay builder's first run covers both forms; the operator chooses after it and after the coordinator-roles design's first read | §Three plans, 2 |
| The door: the rate | No charge per mesh. The first run measures what a flood of refused submissions costs; a limit per source address returns only if that is material | §Three plans, 2 |
| The door: when the machine submits | The join step, once. The daemon never submits | §Three plans, 2 |
| The door: the gate's final decision | One step with pruning, for the door and for the existing publish path. Unsized; it returns if it is more than a small addition | §Three plans, 2 |
| The door: what the listener remembers of strangers | Measure first (one record's size, its growth, the close-and-rebuild), then the operator picks a bound or the residual | §Three plans, 2 |
| The door: a security review | A dedicated review of the listener before any relay runs it, the beta relay included | §Three plans, 2 |
| The seat's join step | Its base part may be built now: it writes no settings and submits nothing | §Size; §Session plan |

Two things the operator said that are not rulings and decide nothing here: that the
voucher model stays as it is, and that the basic tier was meant to come with a one-time
purchase and not be strictly free. ADR 0028's own text is unchanged by this plan.

**The fourth set, 2026-11-15,** on the base and plan 1 after the reviewer's CLEAR read
(`‹cf: ruling ids›`). Picks among the proposed options; none approves wording, which
returns by name after the reviewer reads this fold.

| Question | Answer | Where it lands |
|---|---|---|
| E: exclusion among join, leave and the daemon's start | E1: the person stops the daemon. A command that stops it itself (E2) is planned after, as an owed item | §What the machine does with what it receives |
| G: typed trust paths | G1, defaults only | §What the machine does with what it receives |
| G: ownership of a replaced snapshot | G(b). The pick confirms the reading that a snapshot the courier later replaced is within "what the join installed" | §What the machine does with what it receives |
| A: a typed coordinator list and the join's coordinator | A1, per coordinator id | §Three plans, 1 |
| B: whether the file names its root | Yes; the start refuses a file written for another root | §Three plans, 1 |
| C: the relay picker with no `[mesh]` table | C1 in the first build. A picker that needs no table is planned after, as an owed item; the pane's corrected copy goes to the operator before it ships | §Three plans, 1 |
| D: where the file sits | Beside `config.toml`: `<state_dir>/join.toml` | §Three plans, 1 |
| F: an older same-root candidate | F1: refused before any change | §Three plans, 1 |
| H: a snapshot-changing re-join while a join file exists | H2, not the plan's H1: the whole command refuses before mutation; the person leaves, then joins fresh. An identical-snapshot settings repair stays allowed | §Three plans, 1 |
| The hold, asked again at the restated figures | Decided after the relay builder's first run; the hold stays in force meanwhile | §Size |

**The fifth set, 2026-11-15, after the relay builder's first run** (`‹cf: ruling ids›`).
Picks among the options put with the run's results; none approves plan 2's wording, which
returns by name.

| Question | Answer | Where it lands |
|---|---|---|
| The door: a flood of silent connections holds every slot | A per-source cap in the transport, before the handshake, by validated source address, counting live connections only; it also covers the coordinator endpoint relay boxes run today. Unsized | §Three plans, 2 (choice 3) |
| The door: its form, after both ran | Its own key (2b) | §Three plans, 2 (choice 2) |
| The door: the order of the signature and the epoch | The root's signature first, through a signature-only check in the certificate crate, built in the door's build | §Three plans, 2 (the steps) |
| The door: memory, after the first figures | Three more measurements first, in the door's build: a rebuild in every cycle, a one-address control, and a sample after a flood. Then a bound or the residual | §Three plans, 2 (rule 8) |
| The onboarding hold, after the first run | It ends without the door: when slice A and the join with the by-hand copy have shipped. The door is its own track | §Size |
| The outside review round on the door's code | Once, at the door's build; the first run's change merged on the ordinary round | §Three plans, 2 |

Two readings these answers left open were answered on 2026-11-17 (the sixth set, below).
Not the operator's: that step 9's floor half is kept as defence, unpinned, is the
arbiter's provisional reading (§Three plans, 2).

**The sixth set, 2026-11-17,** on the two readings the fifth left open (`‹cf: ruling ids›`).

| Question | Answer | Where it lands |
|---|---|---|
| The hold's end point: which sessions "the join with the by-hand copy" names | Slice A and the join with the config pasted by hand only. The join's settings file (plan 1, built with the door's submit) is not part of it. The attended adds stop waiting on the door, and the door's live leg becomes its own later session | §Size |
| The grants work's start, after the hold moved | It follows the new end point: it may start once slice A and the join with the config pasted by hand have shipped, not after the door | §Size; §Grants |

**The seventh, 2026-11-17,** on the per-source cap after the outside rounds
(`‹cf: ruling id›`). A condition of plan 2's approval, not the approval.

| Question | Answer | Where it lands |
|---|---|---|
| Does the per-source cap get its own relay setting | Yes: its number is a relay configuration value of its own, separate from the door's table, with its own off, and changeable without a new build. The door's build proposes the default from its measurements. The default's value and what an absent key means are not decided | §Three plans, 2 (choice 3, rule 7) |

**The eighth, 2026-11-17,** a direction on the door's logs (`‹cf: ruling id›`). Not an
approval of plan 2.

| Question | Answer | Where it lands |
|---|---|---|
| Debug logs that name meshes and addresses | Wanted as an escape hatch, at least for the early testing period, to diagnose issues; in general not enabled. It may persist afterwards, as the trade-off for free relay access for testers | §Three plans, 2 (rule 8; what a new listening port means) |

**The ninth, 2026-11-17: plan 2 approved as behaviour** (`‹cf: ruling ids›`).

| Question | Answer | Where it lands |
|---|---|---|
| Plan 2's normative texts, as behaviour, with the debug-log hatch folded in | Approved. It takes effect at the head that carries the two additions, once the arbiter's line check passes | §Three plans, 2 |
| The debug-log escape hatch | Yes: debug lines may name the source address with the endpoint and the slot; off by default, turned on only by the relay operator for a diagnosis; at `info`, counts only. Where they go and how long they are kept are open | §Three plans, 2 (rule 8) |
| The hatch's source address, route, switch and retention | Deferred to an owed item, if that made sense (the operator, in the plan's session); this plan judged it does, and the arbiter confirmed (`‹cf: ruling id›`): the door works without it, testers reach the door only at R3, and one route reopens a release gate's close. Proposed due before R3 | §Three plans, 2 (what a new listening port means); §Deferrals |
| The join step's text on a refusal | Yes: it says what it checked locally, which causes remain, and prints the by-hand copy and the retry; the door's answer does not change | §Three plans, 2 (after choice 4) |

Still open after it: rule 8's memory pick, choice 5, the per-source cap's default and
absent key, the debug lines' destination and retention, and the coordinator-roles
design's choice C.

## Still open

**Approved by name on 2026-11-15: plan 1's wording and the base contract's** (§Three
plans, 1; §What the machine does with what it receives), at `e1196670`
(`‹cf: ruling ids›`). Every choice in them was picked the same day (§The operator's
answers): A1, B, C1, D beside `config.toml`, E1, F1, G1, G(b) and H2. Not covered by that
approval: the pane's corrected copy under C1, which goes to the operator before it ships.

Still open in the base: whether the join places a grant set at all (G's grant-set clauses
stay conditional); and the early guard and ownership-evidence designs, which its builder
supplies. Planned after, as owed items: E2, a command that stops the daemon itself
(`‹cf: owed id›`); and a relay picker that needs no `[mesh]` table (`‹cf: owed id›`).

**The hold** ends without the door, by the operator's answer after the relay builder's
first run, when slice A and the join with the config pasted by hand have shipped; the
join's settings file is not part of it, and the grants work follows that end point
(§Size). Nothing about the hold is open.

**Plan 2 was approved as behaviour on 2026-11-17** (`‹cf: ruling ids›`; §Three plans, 2):
the ADR amendment, both invariant texts, the rule file's headline, the registry row and
the protocol name, from the plain words given with each, with the debug-log escape hatch
and the join step's refusal text added. The exact lines take effect once the arbiter's
line check passes, and land with the door's build. Still open:

- rule 8 (a bound on the transport's memory, or the residual), picked after three more
  measurements in the door's build;
- choice 5 (where a joining machine gets the door's id); its 5a reopens plan 1's approved
  wording;
- the per-source cap's default and what an absent key means, the build's to propose (the
  cap being its own relay setting is required);
- the door's debug lines (off by default): the source address on them, where they go, the
  switch that turns them on, and how long they are kept, deferred to an owed item
  (`‹cf: owed id›`), proposed due before R3;
- the coordinator-roles dependencies: a named route for the door's accept path and one for
  the join step's dial, under that design's H and J; its choice C stays open there.

Cross-track, through the arbiter:

- for the coordinator-roles design: the four questions in §Three plans, 1;
- for the basic-tier track: on such a relay one by-hand copy to an existing member remains
  at every add, and the join's settings there are that tier's to plan;
- today's coordinator and seat transport endpoints keep an entry for a machine their hook
  refuses (as read, unmeasured), so a measurement on a running relay and a check of the
  privacy text were asked for.

What returns later, each by name:

1. **After the first attended add:** the camera forms (the operator's idea of a camera
   opened from the root app is one of them), whether a scan by the app may stand in for
   the words, and the sealed envelope.
2. **When the grants work starts:** the grant-seat rule's change, with the host spike's exact
   lines; then the delivery plan.
3. **Peers from membership,** as its plan.
4. **A rebuild in one command,** with the restore and rebuild work.

## Before submitting — hard-requirement check

- [x] Warrant: answered per item before any name; items on the default are listed as
      questions with their cheapest alternative; the three plans carry their own lines.
- [x] Data inventory: one row per stream, each with a retention.
- [x] Custody table: every step of the machine's keys, and the sealing key if built.
- [x] Approval surface: all four questions for the new-machine row; the template-made grant
      card; the imported row's label.
- [x] Disclosure line.
- [x] Evidence line.
- [x] Session plan: the first pushing session opens its PR; records follow green lanes.
- [x] No background loop is started.
