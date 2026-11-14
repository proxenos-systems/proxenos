# PRD: the join ceremony (a phone-driven add of a machine)

> **Status:** DRAFT, BOTH PARTS (design, 2026-11-13). **Greenlit for its first step only:**
> the host spike, J1 (`‹cf: ruling id›`). Nothing else is built until the two plans of the session after
> it return to the operator by name, and no rule change in this file is approved. Written by
> the rr-join-ceremony-design session (Fable 5.2). Part 1 is the trust and transfer model;
> Part 2 is the add itself: the screens, grants, the never-installed signing, three plans the
> operator asked for, the size by path and the session plan. The arbiter read both parts and
> the operator answered both sets of questions the same day (§The operator's answers). No
> code exists.
> **Read at:** `main` `7fb7e168e7947024f1fe5ba64e38dec84a4a2393`, and
> `release-readiness/beta-2` `0b80cedaf5b2139e752667cc10ffdcb026a2c734` for the runbooks and
> the iOS app as built. Line numbers are `main`'s unless a line says `beta-2`.
> **Sibling designs, read only:** phone-compose at `design/phone-compose`
> `5c44927a6345763b3de9d47dd8833f5678fb6b37` (`docs/prds/phone-compose/README.md`) and
> phone-endpoint at `design/root-endpoint` `c8dd7fd1f75c224676bd37a1bd7dea79b33d84a8`
> (`docs/prds/phone-endpoint/README.md`, not greenlit). Both branches are unpushed.
> **Track name:** `join-ceremony`, named by the operator (`‹cf: ruling id›`). No generation
> codename is chosen; those are the operator's (`docs/naming.md`).
> **Rulings this plan rests on:** five of 2026-11-12 (`‹cf: ruling ids›`), seven of 2026-11-13
> (`‹cf: ruling ids›`), the six answers to this plan's first questions (`‹cf: ruling ids›`)
> and the answers to its second set (`‹cf: ruling ids›`), all the operator's, relayed by the
> arbiter. None is in the repository's ruling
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
   (`crates/proxenos-mesh/src/keyfile.rs` :186-203).
3. **Only the desktop app shows a seat's root fingerprint**
   (`app/src-tauri/src/ceremony.rs` :357; `FleetPane.svelte` :810). The daemon and the test
   client print none (by search, not a full read). A headless machine has `shasum`.
4. **A fresh machine admits nobody.** With no snapshot the membership set is empty and the
   admission hook rejects every peer, on dials too
   (`crates/proxenos-ipc/src/transport.rs`, `after_handshake`; `config.rs` :187-188). Read as
   coded, a fresh machine therefore cannot fetch its first snapshot from a coordinator. A
   comment at `coordinator.rs` :63-65 speaks of a window in which a fresh seat reaches its
   coordinator over a relay; no test of a first fetch was found. **Unrun: the host spike's
   first item.** Both branches are carried below.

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
| The machine writes its own config at the join | Everyone who adds a machine: three tables are typed by hand today | A wider write surface on the one sanctioned config file; today it is two named keys, written by the app only (`docs/architecture/invariants.md` :3257, :3337) | The join step prints the exact lines to paste. Zero mechanism; this plan's interim |
| The new snapshot reaches the relay without a by-hand copy to an existing machine (three ways compared in §After the join) | Every mesh on a managed relay, at every add | Depends on the way: a second request from the phone (the bounded-egress rule), or a second door into the relay's ingest, which amends ADR 0028 decision 7 and leaves admission unchanged (§Three plans) | The person sends the snapshot file to one machine that is already a member. Zero mechanism; this plan's interim |
| A first-snapshot fetch by a machine that holds only the root key | The same people, if the phone-to-machine transfer is to shrink to the root key alone | A change to what an empty membership set admits; that set is the mesh's one door | The snapshot travels with the root key, as below. Zero mechanism; this plan's interim |
| Peers found from membership on a mesh with no relay | People who run a mesh on one network with no coordinator | A change to how a seat picks whom to dial | Peer entries pasted into each existing machine's config, as today |
| A join code and a list of pending adds on the phone (§The never-installed signing) | Everyone who adds a machine: it is how a forgotten install stops being carried silently | Stored state on the phone, in a new file; a short rendering both sides compute | A name in a list the person has to notice, which is what phone-compose's slice A accepts |
| A sealed envelope for the phone's files (§Keeping the mesh's map away from a mail service) | People who send the join files through a mail service | A file format, permanent once such files exist; a new dependency on the machine side | Keeping the grant set out of the default files, and saying what a service keeps |
| Grant templates, and one signing for a grant whose seat is the new machine (§Grants) | People whose seats enforce grants. Enforcement is off by default, so no outside tester needs it on day one; the operator's own fleet does | Templates: nothing permanent. The rule change: a statement the approval rested on, in a guarded file | Two signings back to back, with one install |
| Grant-set delivery over the wire (§Grant-set delivery) | The same people | A wire addition (append-only tags) and, by one way, a new data stream to a company machine | The file, as today |
| A networked part in the phone (an extension of the root app, or the endpoint app as carrier) | Nobody yet: every payload here is small enough for the share sheet, paste or a code (§The model) | A transport stack in the root app's bundle, or a second app on the join path | The share sheet. This plan's target, per `‹cf: ruling id›` |

**Warrant:** the seat-made key, the join step and the registered file type are new capabilities
that this plan targets, each named again in its builder's kickoff. The entry adds nothing
permanent. The operator has since asked for plans for the config write, the relay rule and
membership-derived peers (§Three plans); each still returns before any code. The camera forms
are deferred to after the first attended add; the phone's upload was sized and not chosen.
The join code with pending adds is taken by the operator's answer. The sealed envelope is
deferred with the camera. The grants work and grant-set delivery wait until the hold's path
has shipped, and each still gets its own plan. The first-snapshot fetch and any networked
part stay on the default.

### The model: two transfers and what each must prove

| Direction | What moves | Size | What a person must be able to check |
|---|---|---|---|
| Machine → phone | The machine's identity: its endpoint id, its capability public key, a proposed name | 64 key bytes plus the name | That the keys the phone is about to sign are the keys on that machine |
| Phone → machine | The root's public key | 65 bytes | That the root the machine is about to pin is this person's root |
| Phone → machine | The signed snapshot that names the machine | 1,581 bytes at 5 members (measured: `docs/prds/gortyn/results/transcripts/M8-ops/e31/artifacts/snapshot-31.bin`) | Nothing: it verifies against the pinned root |
| Phone → machine, enforcing seats only | The signed grant set | 4,224 bytes at 11 records (measured: `grant-set-13.bin`, same folder) | Nothing: it verifies against the pinned root |
| Phone → machine, meshes on a relay | The relay's coordinates: the coordinator's endpoint id, its relay address, the entitlement address and its relay suffixes. Unsigned | Under 300 bytes of text (computed from the field lengths in `beta-2` `docs/beta/seat-config.toml`) | Nothing by eye, as read: a wrong coordinator id is refused unless it is a member of the verified snapshot (admission applies to dials), and a wrong entitlement address yields no voucher, which fails visibly. It does disclose the root's public key and the machine's address to that host. Unrun |

**Where the relay's coordinates come from.** The relay addresses are in the signed snapshot.
The coordinator's id is a member of the snapshot but is not marked as the coordinator there.
The phone holds both from phone-compose's slice A (the per-ring constant, or a presented
file), and the entitlement address is the root app's own build constant. The target is that
they ride the phone's share beside the signed files, so they cost no extra hop. **That is
not shown yet.** Nothing read here shows the phone holds the relay suffixes, or that the root
app can export its entitlement address past the guard script, which pins that constant on
`beta-2`. The suffix can be derived on the machine (attach the voucher to the coordinator's
relay host only). The entitlement address cannot. Until the host spike shows the phone can
share it, the person pastes it once per machine from the ring's published snippet, and that
is counted as a by-hand act (§Size).

- **Only two things need a person: 64 bytes one way and 65 the other.** Everything else is
  self-authenticating once the root is pinned. The comparisons are the security; the channel
  is not (the lesson of the AirDrop period, `docs/future/0041` §2).
- **The whole payload is under 6 kB in both directions** at the house mesh's size. Growth per
  member and per grant record is not measured; a member certificate vector is 280 bytes
  (`crates/proxenos-mesh-cert/tests/vectors/cert-v3.bin`). A carrier is therefore chosen for
  how few steps it costs a person, not for what it can carry.
- **If a fresh machine can fetch its first snapshot (fact 4, unrun),** the phone-to-machine
  transfer could shrink to the root key and the relay's coordinates. If it cannot, that needs
  a rule change (the Warrant table). This plan's interim sends the snapshot with the root key
  either way.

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
on the new machine's row. As read, that needs no guarded edit: the row is drawn in
`ContentView.swift`, the words come from `DeviceIdentity.swift`, and the guarded
`MembershipDiff.swift` already carries both keys in its new-machine row (:72-86). The host
spike confirms it against the guard script on `beta-2`.

### How the identity reaches the phone (kickoff items 2, 3, 4, 6)

Egress classes are the three in the arbiter's analysis of the root app's egress, which the
one-app ruling (`‹cf: ruling id›`) requires this plan to answer with: (1) carried by
the operating system with no socket in the app; (2) one more client to an origin fixed at
build time; (3) a peer transport inside a process.

| Option | Apps a person needs | Egress class in the root app | Reach | Not measured |
|---|---|---|---|---|
| M1. A file, opened in the root app from mail, a message, Files or a nearby transfer. Needs the registered file type | 1 (the root app) plus whatever already delivers files to that phone | 1 | Any machine that can send mail or reach a shared folder. A headless machine needs a second device to send from | Whether a tapped attachment opens the app once the type is registered, on iOS 27 and with the generated Info.plist the project uses (`project.pbxproj` :419) |
| M2. Pasted text: the identity as one line | 1 | 1 | Every machine, a headless one over ssh included: copy from the terminal, send it to yourself, paste | The paste prompt iOS shows, and whether the system paste control avoids it |
| M3. A code on the machine's screen or terminal, read by the phone's system camera, which opens the root app through a registered link | 1 | 1 | Any machine with a screen, or a terminal on another screen | Whether a link that carries about 200 characters opens reliably; what another app that registers the same scheme can do |
| M4. The same code, scanned by the root app itself | 1 | 1 (a camera permission, no socket) | As M3 | Scanner behaviour on a terminal-drawn code |
| M5. The endpoint app receives the identity over a peer transport and hands the root app a file (shape A) | 2 | 1 in the root app; 3 in the endpoint app | Machines on the same network, or through a relay the machine may use before it is a member (none today) | Everything; the endpoint app does not exist |
| M6. A networked extension inside the root app receives it (§The one-app question) | 1 | 1 in the app process; 3 in the bundle | As M5 | Everything |

- **M1's file read may need a guard edit by name.** The guard script's check 1b allows the
  file-read idiom only in `CeremonyRequest.swift`, on `main` and on `beta-2`. New intake code
  needs a read path that avoids the idiom, or an edit to that check's list, which goes to the
  operator by name. Phone-compose's host spike reports on the same point for its relay file.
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

### How the root key and the signed files reach the machine

| Option | What the machine needs | Reach | Not measured |
|---|---|---|---|
| P1. The share sheet: the signed files, to mail, a message, a shared folder or a nearby transfer; the join step takes the files | Nothing beyond the daemon binary | Any machine with a mail client or a shared folder; a headless machine through the device the person administers it from | — |
| P2. One block of text from the share sheet, pasted into the join step | Nothing | Every machine. About 2.2 kB of text for the root key and a 5-member snapshot (computed from the measured sizes, base64); about 7.8 kB with the grant set | Pasting that much into a terminal over ssh |
| P3. A code on the phone, scanned by the machine's camera | A camera and a scanner in the desktop app | Machines with a camera and the desktop app; never headless | A 1.6 kB code's readability |
| P4. The root key by hand; the snapshot from the coordinator | The first-snapshot fetch (unrun; the Warrant table) and the relay holding the new snapshot (§After the join) | Machines on a mesh with a coordinator | Fact 4 |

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
| C1, C2, C3: the machine's config | — | 0 more |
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

The fingerprint is the existing one: the first 16 hex characters of the SHA-256 of the key, in
four groups (`RootQR.swift` :13-29), which the desktop app already computes the same way.

### What the machine does with what it receives

1. Verifies the snapshot against the root it was given, and refuses unless the snapshot names
   this machine's own endpoint id and capability key. A snapshot for another machine, or one
   that swapped this machine's capability key, never installs.
2. Runs the root-key confirmation.
3. Places the root key, the snapshot and any grant set under the state directory with the
   custody the daemon already requires. This replaces the by-hand copy and custody checks.
4. **Config.** The machine needs a mesh table, its coordinator's id and relay, and the
   entitlement address. Three ways:

| Way | Cost |
|---|---|
| C1. The join step prints the exact lines; the person pastes them | None. The interim |
| C2. The join step writes those keys itself | A normative change to the config file's enumerated write surface; its own plan |
| C3. The seat derives them from the installed snapshot and constants built into the daemon | Reverses "relay names are config, never compiled in" (`config.rs` :196-197); the largest |

   **Ruled (`‹cf: ruling id›`):** C2 is planned now, for the first build; the join step writes
   only the named keys and still prints them; it is approved only when its plan comes back
   (§Three plans).

5. **A mesh with no relay.** Every existing machine needs a peer entry for the new one, and
   each host firewall its address (`test-mesh.md` :20-34). The interim prints the entry to
   paste on each machine. Deriving peers from membership is the alternative (the Warrant
   table). Firewall entries stay by hand: they need the host's administrator.
   **Ruled (`‹cf: ruling id›`):** pasted entries first, and a plan for peers from membership
   (§Three plans).
6. **Leaving.** The join step refuses to replace a root that is already installed. Its
   reverse removes what the join installed and the config keys it wrote, and nothing else;
   the machine's keys stay. On the phone, removing the machine is an explicit act in the
   next ceremony, which phone-compose's engine already treats as a removal. Sized inside J2.

### After the join: how the others learn of the new machine

On a mesh with a managed relay the new machine is admitted only when the relay's copy of the
snapshot names it (`crates/proxenos-agora/src/slots.rs` :14-39): admission is a paid voucher
and membership, and a non-member on a filled slot is denied. The new machine holds the new
snapshot but is not yet in the relay's copy, so it cannot be the one to deliver it. Someone
already admitted must. **Read from the module's documentation and tests, not run: the host
spike's second item.**

| Way | What a person does | Cost |
|---|---|---|
| D1. A by-hand copy to one existing member | Sends the snapshot file to one machine that is already a member; it publishes | None. One more transfer per add |
| D2. The phone uploads the snapshot | Nothing | Class 2 on the phone (two clauses of the bounded-egress rule); a new ingest path on the relay or the entitlement service, whose paths are append-only; the Android root app's first build has no network permission |
| D3. The relay admits a voucher-valid machine that presents a newer snapshot, under the slot's root, that names it | Nothing | An amendment to ADR 0028 decision 7, which sets admission as voucher and membership with one bounded relaxation (the warming window) and declined a second admission branch as the precedent for a relay-side allowlist. D3 stays voucher-gated and adds no allowlist. As planned in §Three plans it is a second door into the ingest, and the admission rule itself does not change. No phone egress; the snapshot is self-authenticating, so the relay learns nothing it would not verify anyway |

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
| A machine not yet a member, on a managed relay | — | — | It can hold a voucher once it has the root, but the relay denies it until the relay's snapshot names it: D1, D2 or D3 |

### Development stances this design touches (kickoff item 12)

| Stance | Recorded reason (anchor) | Does the reason still hold? | Cost to replace | One-way? |
|---|---|---|---|---|
| A seat never makes its own capability key | An unattested key signs nothing anyone accepts (`keyfile.rs` :54-58) | No, once a ceremony follows | A generator and a pre-root step (§The machine's own key) | No |
| No identity before a root key | None found for the order. The root is required at start because it anchors every snapshot (`config.rs` :184-185; supervisor :4792-4796) | The anchor reason holds for the running daemon; it does not bear on a step that runs without it | Option I1 leaves the start order alone | No |
| No camera or scanning in the root app | Camera and parser surface in the app that holds the root, where the file flow works (`RootQR.swift` :8-11; `docs/future/0041` §2, about requests) | Partly: weaker for a 64-byte identity than for a request; the permission and framework cost is unchanged | A permission, a scanner, a guarded file's comment (`RootQR.swift` is guarded, so even the comment is an edit by name) | No |
| The root app's bounded network | Ceremony isolation is load-bearing; one client to one build-time origin (`invariants.md` :4561-4571; ADR 0028 decision 5) | Yes | Unchanged by the target. D2 and any extension change it, on their own ADR | D2's server path is append-only |
| Nothing written to a seat's config beyond two named keys | The file is the one sanctioned daemon-behaviour addition, written key by key (`invariants.md` :3257, :3337) | Yes for an app acting on a running daemon; a person-run join step on the machine itself is a different actor | C2: a normative change | No |
| Relay names are config, never compiled into the daemon | Stated at `config.rs` :196-197; no further reason found | Not examined: only C3 touches it, and C3 is not recommended | — | — |
| A seat dials only its listed peers and a coordinator's directory | Addressing by directory; membership stays the gate (supervisor :90-92) | Yes on a relayed mesh. On one network with no coordinator it makes every add a config edit on every machine | A change to dial-target derivation; its own plan | No |
| A fresh machine admits nobody | Symmetric admission is structural (`crates/proxenos-mesh/src/endpoint.rs` :17-18) | Yes | P4 only; not in the target | — |
| A grant's seat must be a member the request carries forward | A new member's identity does not exist until allocation (`CeremonyEngine.swift` :374-378) | Not for a request the phone composes after allocating; yes, by construction, for an imported one | One guarded file, both sites, by name (§Grants); or two signings | Not in bytes; the approval statement changes |
| A member must present a capability key (a validation rule; the field is optional at decode) | `CeremonyRequest.swift` :116-118, :167-169, decoded at :576-577; the desktop composer's types require it (`app/src-tauri/src/ceremony.rs` :88, :101) | Yes for a machine: it always makes both keys | Not touched here. The keyless coordinator is phone-compose's | — |
| A file is the only source of a grant set | The other two sources are reserved values; an emission bound must exist before either is wired (`install.rs` :51-82) | Yes: the precondition stands | Its own plan (§Grant-set delivery) | A wire addition is append-only |
| A relay admits only voucher and membership, with one bounded relaxation | ADR 0028 decision 7 declined a second admission branch | Yes. The relay rule adds a second door into the ingest and leaves admission alone | An ADR amendment (§Three plans) | No |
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
| 7. Send to the machine | Shares the join files by the share sheet, or as one block of text: the root key, the snapshot, the relay's coordinates. Never the fingerprint. Then it shows the root fingerprint, large, with "type this on the machine" | Takes the files, verifies them, asks for the fingerprint, installs, writes or prints the config, and reports that it joined |
| 8. Confirm | The add stays "waiting for the machine" until the person enters the short code the machine shows when it has joined (§The never-installed signing) | Shows the code |
| 9. On a managed relay, until the relay rule ships | Says to send the snapshot to one machine that is already a member as well | — |

**A first mesh.** Create the root (unchanged). Choose a relay: the Proxenos relay, which is
phone-compose's slice A (its coordinator row and relay address) and needs the root subscribed
or granted before the relay admits anyone; or no relay, with the standing explicit
confirmation. Add the first machine or machines by steps 1 to 4. The review is a genesis:
every row is new and the epoch is 1. Sign, share, and the machine joins by step 7. On a
managed relay the first machine publishes through the empty slot's window (as coded; the host
spike runs it). Grants cannot ride a genesis under today's rule (§Grants).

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
  | O2. Builds that testers install refuse an imported request that adds a machine or changes a member's keys; those go through the add screen. Renewals, relay changes and grant sets still import. Development builds keep the full importer for the runbooks | The uncompared-machine door, for testers | A check in the import model and a build-configuration difference; whether the guard script on `beta-2` admits that difference is unrun. About half a session in the phone's builder |
  | O3. Builds that testers install have no request importer at all | The whole class of request composed off the phone: every request a tester signs is composed by the app from its own record | Everything in the first table must first be composable on the phone: a renewal, relay changes, removals, and grants. A renewal and relay edits are phone-compose's engine and are not in its slices as written: a boundary question for the arbiter. Grants are §Grants |

  **Ruled (`‹cf: ruling id›`):** O2 in the first build, and O3 as the stated end. O3 is taken when the
  phone composes a renewal and relay changes, which the operator placed as phone-compose's
  next slice after its first one ships (`‹cf: ruling id›`).
- **On the machine,** the fingerprint step is the join step's. A root key copied into the
  state directory by hand is still trusted at start, as today. By-hand installs are outside
  it by design.
- **The strength of both comparisons is 64 bits against a fixed target.** An attacker must
  find a key pair whose eight words equal the machine's, or a root key whose first 16 hex
  characters equal the real root's: about 2^64 key generations either way. The words'
  definition calls that out of practical reach and "still modest"
  (`crates/proxenos-mesh-cert/src/lib.rs` :691-696). Both are existing renderings; lengthening
  either changes committed vectors. A residual, stated.

**Build notes.** None of the nine guarded files is edited, as read: the word list and both
word functions are in `DeviceIdentity.swift`, the engine already takes the identities and
names the screen chose (`CeremonyEngine.swift` :240-250). The host spike confirms it against
the guard script. Every string a person reads on these screens goes to the operator before it
ships. The Android root app gets the same steps from its shared ceremony crate when it has
source; nothing here is built for it.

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
waits for has shipped. A grant on the add needs the phone to compose a full replacement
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
| (a) The new machine is named inside a grant on an existing seat | It may open SSH to an existing machine (`dialer_device_uuids`); it may ask an existing key-holding seat to sign (`requester_device_uuids`) | Not refused, as read: the dialer set is checked as identities, with no membership check. A phone composer can pick the new identity first and write it in, because signing accepts identities the screen allocated (`CeremonyEngine.swift` :240-243, :410-427; `ContentView.swift` :990-1003). **Unrun** |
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
- **Not read:** whether `Baseline.swift` or `GrantDiff.swift` need an edit. The grant card
  names its seat through a map the screen builds from stored names (`ContentView.swift` :530),
  and a new machine's name is not stored until signing; extending that map is in an unguarded
  file, as read.
- **No Rust twin exists.** The reference composer in the spike cannot express a seat it
  cannot name. The Android root app's shared ceremony crate has no source on any branch
  (checked on `android/s0-plan`); when it is written it carries whichever rule stands, with
  vectors.
- **Unrun:** all of it. The host spike runs both shapes and writes the exact lines.

So the full cost, as read: **one guarded file, `CeremonyEngine.swift`, both sites and the
inputs of the import-time check**, put to the operator by name with the exact lines after the
host spike. It is not one-way in bytes: sets signed under the wider rule are ordinary grant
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

Each returns to the operator before any code. The config write and the relay rule are on
the path the onboarding hold waits for (`‹cf: ruling id›`).

**1. The join step writes its config (`‹cf: ruling id›`).**

- **Warrant:** not a fix. Needed by everyone who adds a machine. It commits us to a second
  writer of the one sanctioned config file, with its keys enumerated in the invariant.
  Cheapest alternative: printed lines to paste, which stay (the step still prints them).
- **What it writes,** only when the key is absent, and never another key:
  - the mesh table. Its presence enables the mesh at the daemon's next start
    (`docs/architecture/invariants.md` :3267-3268), so this is the consequential write;
  - one coordinator entry: the endpoint id and its relay address;
  - the entitlement table: the address and its relay suffixes;
  - on a mesh with no relay: the local-discovery key and this machine's own peer entries.
- **What it checks first:** the coordinator's id is a member of the verified snapshot; its
  relay address is in the snapshot's signed relay set. The entitlement address has nothing
  signed to check against. **Direction (`‹cf: ruling id›`):** a short list of Proxenos's own entitlement
  addresses is built into the join step, one per ring, and any other address is shown and
  must be confirmed. That sets a few addresses into the daemon, against the recorded choice
  that relay names are never compiled in; the plan states that cost when it returns by name.
- **How:** format-preserving, as the app's writer is; it refuses a malformed file; it refuses
  and prints the difference when a key exists with another value; it prints what it wrote.
  The daemon gains no write call and no re-read: the write applies at the next start.
- **Proposed invariant wording,** for the plan to bring by name: the config file's write
  surface has two enumerated writers. The app's is unchanged. The second is the join step,
  run by a person on the machine as the daemon's account, which writes exactly the keys
  above, only when absent.
- **Starting the daemon is still an act.** On macOS and Linux it is the service manager's
  verb. On Windows a seat is a hand-built task today (`tools/fleet/test-mesh.md` :100-112;
  the stop order in the re-root runbook §3), so a Windows join is not one step until that
  seat has an installer. Stated, not solved here.

**2. The relay rule (`‹cf: ruling id›`).**

- **Warrant:** not a fix. Needed by every mesh on a managed relay at every add. It commits us
  to an amendment of ADR 0028 decision 7 and a relay behaviour. Cheapest alternative: the
  by-hand copy to an existing member, which is the first build.
- **A finding that changes the mechanism, flagged to the arbiter.** The operator was shown
  "the relay admits a machine that presents a newer snapshot". The voucher reaches the relay
  as a bearer token on the relay connection, and admission decides from that token and the
  endpoint id (`crates/proxenos-agora/src/access.rs` :223-256, :417;
  `crates/proxenos-mesh/src/endpoint.rs` :95-103). A snapshot cannot ride that exchange. So
  the rule is built as a second door into the existing ingest, and **the admission rule
  itself does not change:**
  - a machine with a valid voucher for a root submits a snapshot to the relay host;
  - the relay runs the standing ingest on it for that root's existing slot: verify against
    the slot's root, install only if greater. It never creates a slot;
  - the machine then connects in the ordinary way, and is admitted because the relay's copy
    now names it.
- **Why that is safe to offer to a non-member.** Vouchers are not secret by ADR 0028's own
  design, so anyone can submit. Only a snapshot signed by that root, newer than the relay's,
  installs. What a submitter can cost the relay is verification work, bounded by a size cap,
  a rate per root and a bounded refusal record.
- **Unread:** whether the relay's server can carry another route or the door is its own
  listener. **Unrun:** the denial this rule answers. Both are the host spike's.
- **It returns after the host spike,** with the amendment's text. That is one round trip on
  the hold's path, so the spike runs first.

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
| The root's public key | A public key | Phone to machine, the same channels | The machine's state directory; any service used | On the machine: until it leaves the mesh. In a service: that service's retention |
| The signed snapshot | Every member's device uuid, endpoint id and capability public key, the relay names and addresses, validity dates | Phone to machine, the same channels; then seat to coordinator as today | The machine's state directory; the coordinator's memory (unchanged); any service used | On a seat: until a newer snapshot replaces it. Coordinator: memory only, as today. In a service: that service's retention. It maps the mesh but holds no secret |
| The signed grant set (enforcing seats) | Grant records: seats, subjects, bindings such as host names and key fingerprints | Phone to machine, the same channels | The machine's state directory; any service used | On a seat: until a newer set replaces it. In a service: that service's retention. It is never in the default join files (§Keeping the mesh's map away from a mail service) |
| The fingerprint a person types | 16 hex characters | Phone screen to the machine's keyboard | Nowhere; compared and discarded | The length of the step |
| The relay's coordinates | The coordinator's id, relay and entitlement addresses | Phone to machine with the signed files | The machine's config file; any service used | On the machine: until the person edits the config. In a service: that service's retention |
| The join code | A few characters derived from the installed snapshot and the machine's endpoint id | Machine screen to the phone's keyboard | Nowhere; compared and discarded | The length of the step |
| Pending adds | For each add signed and not yet confirmed: the machine's identity, its name and the epoch | Nowhere: it stays on the phone | The root app's storage, in a new file | Until the person enters the join code or removes the machine |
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
| The machine's keys: backup and recovery | Wherever that machine is backed up, as today | Plaintext in the backup: the standing named residual for the transport key now covers both (`keyfile.rs` :28-36) | Whoever holds the backup. Recovery is retirement: a new identity, never the old one (ADR 0030) |
| The public identity | The machine, the channel, the phone | Public | Anyone on the channel; substitution is bounded by the comparison only |
| The root key | The phone's secure hardware | Hardware-held, unchanged | The root app, with the person present |
| The root's public key | The phone, the channel, the machine | Public | Anyone on the channel; substitution is bounded by the confirmation only |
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

On the machine the person authorizes one thing: pinning a root. What they see is the
fingerprint; what they type is the phone's.

**With grants on the add** (when that work ships): a template produces an ordinary grant
record, so it renders as the standing grant card, marked added, through the same diff as an
imported record; nothing is signed that a card does not show. The card names its seat from
the phone's local names. A new machine's name is not stored until signing, so the screen
adds the name the person just gave to that map (an unguarded file, as read; the host spike
confirms no guarded edit is needed). **An imported request's new-machine or key-change row**
is refused in builds testers install, and labelled as not compared with the machine in
development builds, which keep the importer for the runbooks (§The screens).

### Disclosure

**Disclosure:** user-visible on both sides. A changelog entry for the daemon's join step and
for the root app's file type and new-machine row; a user guide page for adding a machine
(`docs/user/` has no page on adding a machine); the beta tester notice's "Joining" section
(`beta-2` `docs/beta/README.md`) changes when the path ships. The join screens state that a
mail or message service keeps a copy of what is sent through it. The tester notice's table of
what the beta records and the website's privacy page may each need a line for that copy;
both go through the coordinator, and the website is not this track's to edit.

### Evidence

**Evidence:** the host spike carries a record under clause 2 (its findings decide the size
and which rule changes are asked for). Each attended device session carries one under clauses
1 and 4 (real phones and machines; a ceremony leaves no code), and the relay door's leg on a
live relay one under clause 1. The builders carry none beyond what their pins need under
clause 3, named in their kickoffs.

### Deferrals

None filed. The limits stated above are residual lines, accepted by design if the operator
agrees: the two limits of the fingerprint step; 64 bits for each comparison; an imported
request's rows are not compared wherever the importer stays; a root copied in by hand is trusted at start; firewall
entries by hand; a Windows join is not one step until that seat has an installer; the
services' retention.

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
  the first build; the lines are still printed.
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

## Risks

- **A person skips or fakes a comparison.** Noticed only afterwards, as an unknown machine in
  the mesh or a machine in the wrong mesh. Bounded by the forms that make the person read the
  other device (W2, R2), and by removal at the next ceremony. A machine that joined the wrong
  mesh serves that mesh's members until its root is replaced: the join step has a reverse
  (§What the machine does with what it receives, 6).
- **The as-coded facts are wrong.** Facts 2 and 4 and the relay's admission are read, not run.
  The host spike runs them first; a different result changes P4 and §After the join, not the
  target.
- **The registered file type does not behave as assumed** under the project's generated
  Info.plist or the guard script on `beta-2`. The spike reports before the builder starts;
  the fallback is the importer as today.
- **The command surface freezes too early.** Bounded by keeping the join step's output
  human-read in the first build and promising no script contract until a tester needs one.
- **The size is read as a date.** Every number below is an unmeasured estimate in sessions,
  and the device sessions wait on phones that are in use by the release track.
- **A phone-composed grant set revokes by omission.** If the phone's grant record is behind
  or was rebuilt after a loss, composing a replacement set would revoke records the phone
  cannot see. Bounded by refusing to compose grants in that state, and by the standing
  review, which shows removals when the record is intact (§Grants).
- **The relay door is abused.** Anyone can get a voucher for a root they know, so anyone can
  submit. Nothing unsigned installs; the cost is verification work, bounded by a size cap, a
  rate per root and a bounded refusal record. Noticed in the relay's events.
- **The pending list is lost** (a restored or replaced phone). The adds it held are then
  carried without a decision, which is the gap again for those machines. The standing
  restore path already asks the person for the fleet's installed epoch; the compose screen
  says the list was lost and names every member signed after that epoch.
- **Rollback.** The generator, the join step, the screens and the row can each be removed,
  and identities already enrolled stay valid. Two things are not removable once used: the
  file type's identifier, once such files exist, and the ADR amendment's door, once seats
  rely on it.

## First milestones

1. **The host spike** passes when it has run, on one machine with no phone: a key pair made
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
   snapshot that names it, the relay installs it, and the machine is then admitted; and when
   a snapshot under another root, an older one and an oversized one are each refused.
5. **An attended add** passes when a person adds a Windows machine and a headless Linux
   machine from an iPhone with no composing machine, no spike tool, no private key leaving
   either machine and, on the managed relay, no by-hand copy to another member.

### Size (kickoff item 10)

Sessions are about four commits each, and a plan counts as one session. **Every number is an
estimate, unmeasured.** Part 1's first cut is replaced by this table.

| Session | What it is | Sessions | Waits on |
|---|---|---|---|
| J1 | The host spike (no device): the unrun facts, both grant shapes, the file type against the guard script | 1 | Greenlit |
| P1 | The plans that return to the operator: the config write's text, the relay rule's ADR amendment, and (if grants go ahead) the grant-seat rule's exact lines | 1 | J1 |
| J2 | The seat's join step: the keys, the identity, the intake, the fingerprint step, the join code, the printed config, and once approved the config write and the submit to the relay door | 2 (1 to 2 without the write and the submit) | J1; P1's answers for the write and the submit |
| J3 | The phone: the file type, the intake, the words entry, the add and first-mesh screens, sharing, the fingerprint screen, pending adds and the join code | 2 to 3 | J1; phone-compose's engine and emitter (its S1 and S2); the iOS base, which is `beta-2` today |
| R2 | The relay door | 1 | P1's answer |
| J4 | Attended adds on devices: iPhone with a Mac, with Windows, with a headless Linux machine; a first mesh; the relay door's leg on the beta relay | 1 to 2, attended | J2, J3, R2; the release track's use of the phones |
| L1, L2 | Peers from membership: the plan, then its builder | 1 + 1 | L1 after J1; L2 after the operator's answer |
| G1 | Grants on the add: the plan, then the templates and the rule change. The engine's carry-forward of the standing set is phone-compose's, and is not in this number | 1 + 2 | Path B shipped; phone-compose's engine composing a replacement grant set; J1's exact lines |
| G2 | Grant-set delivery: the plan, then the seat and the other end | 1 + 2 | G1's plan |
| G4 | An attended add with grants on an enforcing seat | 1, attended | G1, G2 |
| K3 | The sealed envelope, only if chosen | 1 | Decided after the first attended add |

**By path, with each sum shown:**

| Path | What a person still does by hand at each add | Sum | Sessions |
|---|---|---|---|
| A. The join alone (J1, J2 without the write and the submit, J3, J4) | Pastes the config; sends the snapshot to one existing member; on a mesh with no relay, a peer entry on every machine | 1 + (1 to 2) + (2 to 3) + (1 to 2) | 5 to 8 |
| **B. No by-hand step on a relay** (J1, P1, J2, J3, R2, J4) | Nothing beyond the join itself, if the phone can share the relay's entitlement address (unrun). Otherwise that one address is pasted on the machine at each join | 1 + 1 + 2 + (2 to 3) + 1 + (1 to 2) | **8 to 10** |
| C. B and the mesh with no relay (adds L1, L2) | Firewall entries only | B + 2 | 10 to 12 |
| Grants, on top of any path (G1, G2, G4) | — | 3 + 3 + 1 | + 7 |
| The sealed envelope, on top of any path | — | 1 | + 1 |

- **Path B is the one the onboarding hold waits for** (`‹cf: ruling id›`), together with
  phone-compose's slice A. Grants and the mesh with no relay are not conditions of the hold.
  Part 1's clarification gave this path as 8 to 11; with Part 2's sessions it sums to 8 to 10.
- **J3's 2 to 3 sessions include the importer's refusal** (O2, about half a session) and
  the join code with pending adds, both by the operator's answers. Removing the importer
  altogether (O3) is not in any path here: it waits on phone-compose's next slice.
- **"The join itself" still has acts on the machine:** running the join step, typing the
  fingerprint, and starting the daemon, which on Windows is not one step today.
- **What "shipped" needs beyond these sessions, none of it sized here:** the daemon in a
  released bundle on each platform; a root-app build that testers can install, with slice A
  in it; the relay door deployed on the relay the testers use; a user guide page and the
  tester notice's new text; and the two plans' round trip to the operator after J1.
- **No date follows from these numbers.** Session length is not measured, and the attended
  sessions wait on phones the release track is using.

### Session plan

Each session is its own branch and PR, with no stacked PRs. The first session that pushes
opens its PR. An evidence record is collected only after every lane is green on the head it
pins. No session starts a background loop. Each kickoff is written by this session, amended
by the session before it, and carries its Warrant line; the coordinator holds them.

| Session | Commits | Starts | Why the cut is here |
|---|---|---|---|
| J1: the host spike | The spike's cases and their record; the findings as text; the exact lines the plans need | Greenlit 2026-11-13. No device | It runs every "as coded" fact before anything is built on it |
| P1: the plans | No code: this PRD amended with the config write's text, the relay rule's amendment, and the grant-seat lines if asked for; each put to the operator by name | After J1's report | Normative changes get their own approval, early, because the relay rule is on the hold's path |
| J2: the seat's join step | The generator and the keyfile comment; the identity and intake; the fingerprint step and join code; the config print, then the write and the submit as approved | After J1; the write and the submit after P1's answers | One reviewable change to the daemon binary, on all three platforms' lanes |
| J3: the phone | The file type and intake; the words entry; the add and first-mesh screens; sharing and the fingerprint screen; pending adds | After J1 and phone-compose's S2 | One reviewable change to what a person reads and does on the phone |
| R2: the relay door | The door, its bounds, its refusals | After the operator approves the amendment | A relay change is deployed and proved on its own |
| J4: attended adds | The record | After J2, J3, R2 and the phones are free. Attended | The record pins an accepted head |
| L1, G1, G2: the later plans | No code | L1 after J1; G1 after path B has shipped; G2 after G1 | Each is a plan with a Warrant before its builders exist; their builders' kickoffs are written by those sessions |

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

## Still open

Nothing is waiting on the operator from this file today. What returns later, each by name:

1. **The config write's text and the relay rule's amendment,** from the plans session after
   the host spike. The relay rule is built as a second door into the ingest with admission
   unchanged, which differs from the wording the operator first answered; the arbiter has it.
2. **After the first attended add:** the camera forms, whether a scan by the app may stand in
   for the words, and the sealed envelope.
3. **When the grants work starts:** the grant-seat rule's change, with the host spike's exact
   lines; then the delivery plan.
4. **Peers from membership,** as its plan.
5. **One caveat on the hold's path, for the host spike:** whether the phone can share the
   relay's entitlement address. The built-in list above removes that pasted address for
   Proxenos's own rings if the config-write plan is approved as directed.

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
