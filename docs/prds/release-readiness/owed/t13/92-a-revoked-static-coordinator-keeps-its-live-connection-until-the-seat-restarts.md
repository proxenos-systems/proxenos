# owed/release-readiness/t13/92 — A revoked static coordinator keeps its live connection until the seat restarts

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Fixed before the first public production release (a gate); the aim is a fix while
> the testing releases are still running (a goal, not a gate) (the operator's ruling
> rr-t13-92-blocking-1, 2026-11-14). The arbiter's reading: the beta and outside testers are not
> held on it.
> **Filed:** 2026-11-14 — proxenos-cf, on rr-arbiter-session's direction (from the
> coordinator-roles design's first read) and the operator's ruling rr-t13-92-blocking-1; number
> assigned by proxenos-cf

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

*Where this gate is listed (2026-11-17, the owed triage): no REL-n in the release plan names this item. It is covered by
REL-9: T13 is a Gate-RELEASE track, and every owed item of such a track needs its fate by the cut. The
plan's lists hold the cut's conditions, not each item, so no line is added there.*

## The gap

Everything below is READ, not run, unless it says RUN. Anchors: origin/main `09a8ab52` (Rust) and
`release-readiness/beta-2` `0b80ceda` (the iOS and desktop apps as testers get them). One item,
two cases: a coordinator removed from the member list, and a relay dropped from the relay set.

### Case 1: a coordinator removed from the member list

A seat keeps two kinds of coordinator client: STATIC ones, from `[[mesh.coordinators]]` in its
config (`crates/proxenos-mesh/src/supervisor.rs` :5049, `static_coordinator_ids`), and DERIVED
ones, learned from members advertising the coordinator service. When a snapshot removes a member,
a derived client whose target no longer qualifies is cancelled, with its session entry and
directory slice (`supervisor.rs` :2714-2734, "derived coordinator dropped"). Static ids are
excluded from that pass (:2714). The every-tick revocation sweep does not reach a static client
either: those connections have no registry entry (`crates/proxenos-mesh/src/coordinator.rs`
:24-27, "deliberately NOT supervised presence connections: no keepalive, no presence machine, no
registry entry"), the sweep acts on the registry (`supervisor.rs` :13-27), and `ConnKind::Coord`
is the INBOUND served connection only (:873-876). Read by the coordinator-roles design session
(its first read, 2026-11-14) and by proxenos-cf; the arbiter spot-checked :2714-2734.

So after the member list drops a coordinator that a seat names statically, until that seat's
connection to it is lost or the seat restarts:
- **What the removed coordinator can still SEND** (read): root-verified snapshots, which the seat's
  one install gate verifies under its own pinned root and accepts only if strictly newer
  (`supervisor.rs` :1717-1746), and advisory, membership-filtered directory rows.
- **What it still RECEIVES** (read): every poll tick and every Notify, a Fetch carrying the root's
  public key and the seat's installed epoch, and the directory query (`coordinator.rs` :230-264,
  `poll_once`); the seat's own address once per session (`publish_self`); and, when the
  coordinator answers that it is behind, the seat's installed snapshot (:339-358, "re-feed it"):
  the newer member list, including the one that removed it.
- **When it ends** (read): a redial after loss is refused, because the admission hook is a
  membership lookup that also runs on the seat's own dials (`proxenos-ipc` `transport.rs`
  :425-447). The poll traffic keeps the connection from idling out.

**The hosted case** (read): a hosted relay's coordinator is agora. A member's newer root-signed
publish installs on a filled slot (RUN by the join design's host spike, the join spike branch at
`ec20d556`, case 2; the self-inclusion check runs only on an empty slot, `store.rs` :270-284,
read). Nothing read in agora refuses a snapshot that no longer names agora itself. So a hosted
coordinator a mesh has removed keeps receiving, and holding in RAM, each newer member list and the
mesh's directory traffic until each seat's connection drops or the seat restarts. ADR 0028
(`beta-2` :292-297) discloses that a departed mesh's root public key and membership linger in RAM
until pruned; continued receipt of newer lists goes past that.

**A tester build can make case 1 happen** (read): the phone signs member removals with no build
gate (`ios/ProxenosRoot/ProxenosRoot/MembershipDiff.swift` :12-14, :151; `CeremonyEngine.swift`
:562-568, at `beta-2`) and imports any `.json` request (`ContentView.swift` :147-151). No composer
a tester holds emits a removal (the desktop composer keeps membership verbatim,
`app/src-tauri/src/ceremony.rs` :4-17, :121-160), but a request edited by hand does.

### Case 2: a relay dropped from the relay set (its coordinator stays a member)

With the tools testers hold, "dropping a relay" is a relay-SET change: the desktop composer can
take a relay out of the signed relay set but keeps the membership verbatim (`ceremony.rs` :4-17).
The relay's coordinator then stays a MEMBER, the seats' static `[[mesh.coordinators]]` entry still
names it, and each seat keeps a normal coordinator session with it (everything listed under case
1) until a person edits the seat's config (or, if the join-owned settings file is approved,
rr-join-q1-dir-1, a direction, that file). No revocation happens, so neither the sweep nor the
admission hook applies. UNREAD: whether losing the relay from the seat's relay ceiling ends a
connection to the coordinator that runs through that relay (the client's relay hint is
ceiling-filtered, `coordinator.rs` :52-60).

## Disclosure meanwhile

Tracked as a known issue; no disclosure line is added for it to the tester notice
(`docs/beta/README.md` on `beta-2`, whose row "The relay's memory | which meshes and machines are
connected | memory only | while the relay runs" is the one that bears on it) or to the website's
privacy page (the operator's ruling rr-t13-92-disclose-1, 2026-11-14).

## What is owed

Run both cases first: a loopback rig with a seat naming a static coordinator, (1) a snapshot that
removes it and (2) a relay-set change that drops its relay, recording what crosses the live
connection afterwards in each direction. Then a plan with its Warrant: close (or stop feeding) a
static coordinator's client when the installed snapshot no longer names it as a member (the
derived path's precedent), and say what a dropped relay's coordinator entry means afterwards (an
entry naming a non-member, or a member whose relay is no longer in the set). Close with pins
proved to discriminate: after a removing snapshot installs, the seat sends the removed coordinator
nothing and accepts nothing from it; after a relay is dropped, the seat's behaviour toward its
coordinator is the one the plan approves.

## Related

- The coordinator-roles design (part 2: the coordinator on by default) and the join-owned settings
  file that would hold the one coordinator entry (to be `<state_dir>/join.toml`, rr-join-p1-d-1; its
  normative wording approved by name, rr-join-p1-approve-1, and landing with its build).
- `owed/release-readiness/t13/89` (what a member can reach over the mesh).
- ADR 0028 (the relay's RAM-only state and what a departed mesh leaves behind).
