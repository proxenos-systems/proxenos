# PRD: the join ceremony (a phone-driven add of a machine)

> **Status:** DRAFT, PART 1 OF 2, NOT GREENLIT (design, 2026-11-13). Written by the
> rr-join-ceremony-design session (Fable 5.2). Part 1 is the trust and transfer model and a
> first-cut size. Part 2 (the phone screens, grants as part of the add, the never-installed
> signing, the full size and the later-session kickoffs) is not written yet and starts only
> after the arbiter has read Part 1. No code exists, and nothing below is built before the
> operator's greenlight.
> **Read at:** `main` `7fb7e168e7947024f1fe5ba64e38dec84a4a2393`, and
> `release-readiness/beta-2` `0b80cedaf5b2139e752667cc10ffdcb026a2c734` for the runbooks and
> the iOS app as built. Line numbers are `main`'s unless a line says `beta-2`.
> **Sibling designs, read only:** phone-compose at `design/phone-compose`
> `5c44927a6345763b3de9d47dd8833f5678fb6b37` (`docs/prds/phone-compose/README.md`) and
> phone-endpoint at `design/root-endpoint` `c8dd7fd1f75c224676bd37a1bd7dea79b33d84a8`
> (`docs/prds/phone-endpoint/README.md`, not greenlit). Both branches are unpushed.
> **Track name:** open. Generation codenames are the operator's (`docs/naming.md`); this
> directory is named for what it builds until one is chosen (`‹cf: ruling id›`).
> **Rulings this plan rests on:** five of 2026-11-12 (`‹cf: ruling ids›`) and seven of 2026-11-13
> (`‹cf: ruling ids›`), all the operator's, relayed by the arbiter. None is in the repository's ruling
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
| The new snapshot reaches the relay without a by-hand copy to an existing machine (three ways compared in §After the join) | Every mesh on a managed relay, at every add | Depends on the way: a second request from the phone (the bounded-egress rule), or a third admission case at the relay (ADR 0028 decision 7) | The person sends the snapshot file to one machine that is already a member. Zero mechanism; this plan's interim |
| A first-snapshot fetch by a machine that holds only the root key | The same people, if the phone-to-machine transfer is to shrink to the root key alone | A change to what an empty membership set admits; that set is the mesh's one door | The snapshot travels with the root key, as below. Zero mechanism; this plan's interim |
| Peers found from membership on a mesh with no relay | People who run a mesh on one network with no coordinator | A change to how a seat picks whom to dial | Peer entries pasted into each existing machine's config, as today |
| A networked part in the phone (an extension of the root app, or the endpoint app as carrier) | Nobody yet: every payload here is small enough for the share sheet, paste or a code (§The model) | A transport stack in the root app's bundle, or a second app on the join path | The share sheet. This plan's target, per `‹cf: ruling id›` |

**Warrant:** the seat-made key, the join step and the registered file type are new capabilities
that this plan targets, each named again in its builder's kickoff. The entry adds nothing
permanent. The link form, the camera, the config write, the three relay-delivery ways, the
first-snapshot fetch, membership-derived peers and any networked part are each on the default
(the cheapest alternative) until the operator is asked with that alternative beside it; none
has a design below, only a description and a size.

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
they ride the phone's share beside the signed files, so they cost no extra hop; until a
builder shows the root app can export them without a guard-script edit, the fallback is the
ring's published snippet, as today. Which of the two is Part 2's bundle design.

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

Egress classes are the three the arbiter's risk answer drew (`‹cf: ruling id›`): (1) carried by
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
  grant records (11,765 bytes, measured: `request-31.json`). An identity is one fixed shape of
  64 key bytes. The parser argument is therefore much weaker for an identity than for a
  request; the permission and the scanner framework in that process are the same cost either
  way. Reversing it is not one-way: a build can drop the scanner.
- **Recommendation:** M1 and M2 as the target (the ruled direction), M3 weighed as the first
  addition because it costs no camera in the app, M4 put to the operator beside it. M5 and M6
  are not needed to carry 64 bytes and are compared in the next two sections for completeness.

**Making the comparison a required step.** Three forms, for Part 2's screen design:

| Form | What the person does | What it forces |
|---|---|---|
| W1. A confirmation | Reads both sets of words and taps "they match" | Nothing: a tap can be made without reading |
| W2. Entering the machine's words on the phone | Picks each of the eight words from the list as the machine shows them; the phone accepts only its own computed words | The person has to read the machine. All eight are needed: an attacker who can afford to match some of the words by trying keys is caught only if the unmatched ones are asked |
| W3. The app's own scan (M4) stands in for the comparison | Scans | The keys are read, not compared; whether that meets "required" is the operator's to say (§Open questions, 1) |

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

| Concern (from the arbiter's list, `‹cf: ruling ids›`) | In one app with an extension |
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

**Recommendation:** R2. Two limits are stated, not closed:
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

5. **A mesh with no relay.** Every existing machine needs a peer entry for the new one, and
   each host firewall its address (`test-mesh.md` :20-34). The interim prints the entry to
   paste on each machine. Deriving peers from membership is the alternative (the Warrant
   table). Firewall entries stay by hand: they need the host's administrator.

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
| D3. The relay admits a voucher-valid machine that presents a newer snapshot, under the slot's root, that names it | Nothing | An amendment to ADR 0028 decision 7, which sets admission as voucher and membership with one bounded relaxation (the warming window) and declined a second admission branch as the precedent for a relay-side allowlist. D3 stays voucher-gated and adds no allowlist, but it is a new case. No phone egress; the snapshot is self-authenticating, so the relay learns nothing it would not verify anyway |

- **The first mesh is already covered:** an empty slot admits any voucher-valid machine for
  a short window so it can publish (`slots.rs` :19-27; 120 seconds and 2 machines by default,
  `crates/proxenos-agora/src/config.rs` :130-135, `slots.rs` :84).
- **A machine that is not yet a member can hold a voucher.** The seat's voucher request
  carries only the root's public key (`crates/proxenos-daemon/src/entitlement.rs` :357-362),
  so a machine that has pinned the root gets one once the root is subscribed or granted. What
  it lacks is membership in the relay's copy of the snapshot. ADR 0028 decision 7's "no
  exempt path" is about admission without a voucher. This corrects the wording this design
  was handed (a machine not yet a member "holds no voucher").
- **D1 is the interim. D2 is the upload the ruled direction asked to be sized:** it is two
  halves (the phone's request and a server path) plus an ADR, sized in §First-cut size. D3 is
  an alternative the operator has not seen; it is listed so the upload is not sized against
  the by-hand copy alone.
- The grant set travels by file only today. Its delivery by the coordinator is Part 2.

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

### Development stances this part touches (kickoff item 12, first half)

Part 2 adds the grant-seat rule, the validation rule that requires a capability key, and the
file-only grant set.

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

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| The machine's identity | Two public keys and a proposed name (often the hostname) | From the machine to the phone by whatever the person chooses: a nearby transfer, mail, a message, the clipboard, a code on a screen | The machine's state directory; the phone, in the composed request; and any mail or message service used | On the machine and phone: until the machine is removed from the mesh. In a mail or message service: that service's retention, which this plan does not control; the join screens say so |
| The root's public key | A public key | Phone to machine, the same channels | The machine's state directory; any service used | On the machine: until it leaves the mesh. In a service: that service's retention |
| The signed snapshot | Every member's device uuid, endpoint id and capability public key, the relay names and addresses, validity dates | Phone to machine, the same channels; then seat to coordinator as today | The machine's state directory; the coordinator's memory (unchanged); any service used | On a seat: until a newer snapshot replaces it. Coordinator: memory only, as today. In a service: that service's retention. It maps the mesh but holds no secret |
| The signed grant set (enforcing seats; Part 2) | Grant records: seats, subjects, bindings such as host names and key fingerprints | Phone to machine, the same channels | The machine's state directory; any service used | On a seat: until a newer set replaces it. In a service: that service's retention. Part 2 weighs keeping it out of mailed bundles |
| The fingerprint a person types | 16 hex characters | Phone screen to the machine's keyboard | Nowhere; compared and discarded | The length of the step |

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

No private key is on any composing machine at any step. That closes owed t13/83's requirement
for seats; the relay coordinator's case stays in phone-compose's slice A.

### Approval surface (Part 1's share; Part 2 completes it with the screens and grants)

| Question | Answer |
|---|---|
| What exactly does the approver see? | The standing review. A new machine's row gains the eight key-binding words over the two keys being signed, beside the phone-allocated identity it shows today, and the name the person gave |
| Can a compromised composer change what is signed without changing what the approver sees? | The composer is the app that holds the root (phone-compose's engine), so the question moves to the input. A substituted identity changes the words the row shows, because the words are computed from the same keys the certificate is minted from. It is caught only if the comparison is made, which is why its form (W1 to W3) is a decision and not a detail |
| Is it a diff or an inventory? | A diff against the phone's record, unchanged |
| Where does human-readable naming come from? | The phone's local names. The machine's proposed name is untrusted input shown as an editable suggestion, as today |

On the machine the person authorizes one thing: pinning a root. What they see is the
fingerprint; what they type is the phone's.

### Disclosure

**Disclosure:** user-visible on both sides. A changelog entry for the daemon's join step and
for the root app's file type and new-machine row; a user guide page for adding a machine
(`docs/user/` has no page on adding a machine); the beta tester notice's "Joining" section
(`beta-2` `docs/beta/README.md`) changes when the path ships. The join screens state that a
mail or message service keeps a copy of what is sent through it.

### Evidence

**Evidence:** the host spike carries a record under clause 2 (its findings decide the size
and which rule changes are asked for). Each attended device session carries one under clauses
1 and 4 (real phones and machines; a ceremony leaves no code). The builders carry none beyond
what their pins need under clause 3, named in their kickoffs.

### Deferrals

None filed. The limits stated above (the two limits of R2; firewall entries by hand; the
services' retention) are residual lines, accepted by design if the operator agrees.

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
- **Asking for only some of the eight words.** It lost: an attacker who can match some words
  by trying keys is caught only if the others are asked.

## Risks

- **A person skips or fakes a comparison.** Noticed only afterwards, as an unknown machine in
  the mesh or a machine in the wrong mesh. Bounded by the forms that make the person read the
  other device (W2, R2), and by removal at the next ceremony. A machine that joined the wrong
  mesh serves that mesh's members until its root is replaced: the join step must make
  leaving as easy as joining (Part 2).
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
- **Rollback.** Nothing in the target is one-way: the generator, the join step, the file type
  and the row can each be removed. Identities already enrolled stay valid.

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
3. **The phone's intake and row** pass when a tapped identity file opens the root app, the
   new-machine row shows the eight words, and signing is impossible until the comparison step
   is done.
4. **An attended add** passes when a person adds a Windows machine and a headless Linux
   machine from an iPhone with no composing machine, no spike tool and no private key leaving
   either machine.

### First-cut size (kickoff item 10)

Sessions are about four commits each. **Every number is an estimate, unmeasured.** The rows
for Part 2's work are brackets for designs that are not written yet, so they are the least
certain numbers here; Part 2 replaces them.

| Session | What it is | Sessions | Waits on |
|---|---|---|---|
| J1 | The host spike (no device) | 1 | The operator's greenlight |
| J2 | The seat's join step: the key generator, the identity, the intake, the root confirmation, the printed config; the keyfile comment | 1 to 2 | J1 |
| J3 | The phone: the file type, the identity intake, the words on the new-machine row, the required comparison, sharing the join files. Part 2's add and first-mesh screens are built here too | 2 | J1; phone-compose's engine and emitter (its S1 and S2); the iOS base, which is `beta-2` today |
| J4 | Attended adds on devices: iPhone with a Mac, with Windows, with a headless Linux machine; a first mesh; a mesh with no relay | 1 to 2, attended | J2, J3; the release track's use of the phones |
| G1 | Grants as part of the add: the grant-seat rule's change put to the operator by name, then templates and the exact change in the guarded files and the Rust definition | 1 plan, then 1 to 2 | Part 2's design; the operator's word on the rule change |
| G2 | Grant-set delivery by the coordinator: the emission bound the source names as a precondition (`install.rs` :51-64), a coordinator request, the relay's per-mesh copy, the seat's new source | 1 plan, then 2 (seat and relay) | Part 2's design; a wire addition, so its own Warrant |
| G3 | The never-installed signing: the phone learns what is installed | 1 | Part 2's design; may need a guarded edit by name |
| G4 | An attended add with grants on an enforcing seat | 1, attended | G1 to G3 |

**First cut for the join without grants (J1 to J4): 5 to 7 sessions, one or two attended.**
**First cut for the whole track (J1 to J4 and G1 to G4): 12 to 15 sessions, two or three
attended, and two more operator decisions by name (G1's rule change, G2's wire addition).**
Both start after phone-compose's first two sessions. No date follows from these numbers:
session length is not measured, and the attended sessions wait on phones the release track
is using.

The J path alone still leaves three by-hand acts per add: pasting the config, copying the
snapshot to one existing member, and (on a mesh with no relay) a peer entry on every machine.
A machine joined that way works fully on seats that do not enforce grants, which is the
default; on an enforcing seat it is refused until G1 and G2 ship or a second ceremony grants
it, as today.

What each open decision would add, if taken:

| Decision | Adds | Notes |
|---|---|---|
| The machine writes its own config (C2) | A plan, then about half a session in J2 | Normative |
| The snapshot reaches the relay without a by-hand copy: the upload (D2) | An ADR and plan; 1 phone builder; 1 server builder; a guard-script edit by name | The largest. Does not fit the Android root app's first build |
| The same, by the relay rule (D3) | An ADR amendment and plan; 1 relay builder | No phone change |
| Peers from membership on a mesh with no relay | A plan; 1 builder | — |
| The link form with the system camera (M3) | About half a session in J3 | A guard-script check on `beta-2` may need a clause |
| The app's own camera (M4) | A plan; 1 builder; a guarded file's comment by name | Reverses a recorded choice |
| A join pane in the desktop app (I3) | 1 builder | A wire tag |
| The Android root app | Not sized here | It has no source yet; its shared ceremony crate carries the logic, and its first build has no network permission |
| A networked carrier (shape A or an extension) | Not sized | A later phase, after a device session measures what the share sheet costs a person |

### Session plan

Part 2 writes it, with one kickoff per session. Its fixed points: each session is its own
branch and PR with no stacked PRs; the first session that pushes opens its PR; an evidence
record is collected only after every lane is green on the head it pins; no session starts a
background loop.

## Open questions for the operator (through the arbiter)

Each is posed in full in the batch that accompanies this part. In short:

1. **Does a scan by the app itself count as the required comparison of the machine's words,**
   or is the comparison required in addition? (W3; decides whether M4 is worth its cost.)
2. **Which form makes each comparison "required":** a confirmation, or reading the other
   device (W2 on the phone, R2 on the machine)?
3. **The camera:** the system camera with a link (M3), the app's own scanner (M4), both, or
   neither for the first build?
4. **How the new snapshot reaches the relay:** the by-hand copy for now (D1), with the upload
   (D2) or the relay rule (D3) to be planned; and which of those two.
5. **The machine's config:** printed lines to paste (C1) for the first build, or a plan for
   the join step to write them (C2)?
6. **A mesh with no relay:** pasted peer entries for the first build, or a plan for peers from
   membership?

## Part 2 (not written)

The add-a-machine and first-mesh screens with the machine's name; grants as part of the add
(templates from the machine's identity, one signing as the target, the grant-seat rule's
change by name with its full cost, a dialer grant on an existing seat); grant-set delivery by
the coordinator; closing the never-installed signing for the add; the remaining stances; the
full size; the session plan and the later-session kickoffs.

## Before submitting — hard-requirement check (Part 1)

- [x] Warrant: answered per item before any name; items on the default are listed as
      questions with their cheapest alternative.
- [x] Data inventory: one row per stream, each with a retention.
- [x] Custody table: every step of the machine's keys.
- [x] Approval surface: all four questions, for the new-machine row; Part 2 completes it.
- [x] Disclosure line.
- [x] Evidence line.
- [ ] Session plan: Part 2.
- [x] No background loop is started.
