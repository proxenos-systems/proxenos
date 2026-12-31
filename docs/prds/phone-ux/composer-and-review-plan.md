# Plan: the phone's "Composer and review" milestone (LLM Root, iOS)

> **Status:** APPROVED by the operator on 2026-12-16 at revision `f332013a` (ruling
> rr-phone-compose-plan-1, relayed by the arbiter; §The operator's answers). Written by the
> phone-compose-plan session (Opus 5.5). This revision records the answers and changes no
> approved scope.
> **Asked for by:** the operator, as the "Composer and review" row of the phone UX draft's
> "First milestones" (the draft is the operator's working copy, outside the repository:
> `spec.md`, `design-language.md`, `tester-guide.md` and the mockups `root-0` to `root-7`).
> **Read at:** `origin/main` `f69999aa7b20ad1ee581dc97d2867a0eebda13b8`. Nothing in the paths
> below changed since `1165b03905366c8c6fe42d9f681a7cef00c95fff`, the kickoff's base.
> **Design inputs, cited by full sha and never pushed by this plan:**
> `design/phone-compose` `0a038893e44414905e0a9d4aa35503dd5fcadcbb` (local only; the
> phone-compose PRD), `spike/phone-compose-s1` `ce877455adb8125d1dde1587026636c943b50673`
> (local only; its spike crate, vectors and Swift emitter), `design/root-endpoint`
> `c8dd7fd1f75c224676bd37a1bd7dea79b33d84a8` (local only), and `design/join-ceremony`
> `612a4a9741818789b8964aa4a2536291162c29c1` (on origin).
> **Out of scope:** adding a machine (the managed-join milestone and the join-ceremony
> design), QR pairing, direct delivery, Android, Desktop, the Home and tab-bar re-layout
> (`root-1`, `root-4`), the symbolon, and the tester-build importer restriction.

## Decision

LLM Root gets one review screen with short rows, a full-screen detail per change, and an
icon guide, for imported requests and for requests the phone composes itself. The phone
gains its first composer. This plan's recommendation is that the first composer is
**Renew**, but that order goes against an earlier ruling, so it is Q1 below. The canonical
grant strings and the render fixture stay byte-identical. The two named screen checks
cover the new text, and a deliberate fault proves each one. This is owed **t9/50**'s whole
scope. The plan **proposes** closing t9/50 with it; an owed item's fate is the operator's.

### What main has today, measured file by file

Measured at `f69999aa`, in `ios/ProxenosRoot/ProxenosRoot/` (23 Swift files). "Guarded"
means listed in `ios/tools/assert-bounded-egress.sh`'s `SIGNING_FILES`: any edit there fails
check 3 unless the operator approved that exact change by name.

| File (lines) | Guarded | What it does today | Mockup screen | This milestone |
|---|---|---|---|---|
| `ContentView.swift` (712) | no | The one screen: a `Form` with Root, Ceremony (Import + the review inline), Signed artifacts, Relays, and the model `CeremonyModel` (import, allocate, sign, export) | `root-3` middle (review), `root-6` (first use, partly) | The review becomes its own pushed screen with a provenance header ("Prepared here" / "From a file"). Compose entry point. The model takes a request from a composer as well as from a file |
| `ApprovalRows.swift` (415) | no | Every review row: refusals, validity line, new / removed / endpoint-changed / key-changed members, the unchanged **count**, relay rows, LAN-only banner, the grant plane, the sign button (`GrantDiff.approveTitle`) | `root-3` middle | Each row gets a short line and an info control that opens its detail. Order, refusals-first, REVOKED-first and the sign button's title are unchanged |
| `MembershipRows.swift` (140) | no | `MemberRow`, `NewMemberSummary` (heading, "Will enroll as", endpoint and key lines, no-key label, re-add warning), `RelayRow` | `root-3` rows | Short form plus detail. Glyphs come from the shared glyph list |
| `NewMemberCopy.swift` (82) | no | The new-member strings the operator ruled on 2026-11-14 and 2026-11-15 (no-key line, re-add lines, 16-hex endpoint and key lines) | — | The ruled strings stay **verbatim** as the disclosed text. The short strings are new and go to the operator |
| `GrantCardView.swift` (173) | no | Grant cards from `GrantCard` rows, non-ASCII emphasis, fingerprint chunking | `root-3` (grant line) | Unchanged on the review (the low-density rule: never clip a canonical value). A card's detail view reuses it |
| `ApprovalCopy.swift` (283) | no | `BaselineHealth`, `RestoreBadge`, `StatusRow`, `GrantSectionHeader`, `ErrorSheet` | `root-3` "Records intact", `root-5` | The status rows move into the review header. Their copy is unchanged |
| `GrantDiff.swift` (914) | **yes** | Grant diff sections **and the canonical row strings** (`seqRow`, `cadenceRow`, `scopeRow`, `untouchedRow`, headers, `approveTitle`) | — | **Not edited.** Its strings are the review's text for the grant plane, short and full alike |
| `MembershipDiff.swift` (225) | **yes** | The membership/relay diff | — | **Not edited** |
| `CeremonyRequest.swift` (1683), `CeremonyEngine.swift` (813), `Baseline.swift` (474), `RootSigner.swift`, `SecureEnclaveSigner.swift`, `MeshCertFFI.swift`, `RootQR.swift` | **yes** | Decode and validation, the replay digest, the engine, the record, signing, the shim, the root QR | — | **Not edited.** A composed request is encoded by a new file and decoded with `JSONDecoder` from `Data` in that file, so it goes through the same `init(from:)`. Check 1b allows `Data(contentsOf:)` only in `CeremonyRequest.swift`, and the composer reads no file |
| `DeviceIdentity.swift`, `PeriodText.swift`, `RingBanner.swift`, `ProxenosRootApp.swift` | no | Words and identity allocation, period text, the ring banner, the app entry | — | Read only |
| `EntitlementClient.swift`, `Subscription*.swift`, `SubscribeBind.swift` | no | Relay subscription, the app's one network file | — | Untouched. The egress checks stay green unchanged |

**What main does not have, by search of those files:** no composer of any kind (a full read
found the phone composes nothing, as the phone-compose PRD and the join-ceremony PRD's line
763 both state); no full-screen detail of a change (only `BaselineDetailsSheet` for the
record's state); no icon guide or legend; no provenance label; no wrapping readback of the
petname field (it is a one-line `TextField`, which the glyph check cannot see); unchanged
members shown only as a count.

**What landed from the phone-compose track:** #859 (merged 2026-11-17) was its S2 first PR:
the keyless change, the 16-hex endpoint and key lines, the no-key line, the re-add
warnings. The compose screen, the relay constant and its guard clause, the Swift emitter
and the Rust definition with its vectors were **never built**. They exist only on the
local-only spike branch.

### Screens and states that ship, mapped to the mockups

| Screen / state | Mockup | Ships in | Notes |
|---|---|---|---|
| Review: provenance header ("Prepared here · Epoch N → N+1" / "From a file · …"), record state, short rows, sign action last, "One approval covers the whole request" / "You're signing this entire request" | `root-3` middle | Session B1 | Refusals and blocking issues first, as today |
| Detail of one change: section and position, the action line, Before/After, the full ruled text, provenance, **Previous / Next change / Back to changes** | `root-3` left and right | B1 | Opening, swiping and closing it approve nothing. Grant detail shows the canonical card rows unchanged |
| An unexpected change in a file request (a relay changed in what was asked as a renewal): the warning beside the fact, **Close without signing** as the prominent action, signing still last and labelled | `root-3` right | B1 | No inference about "what was asked". The warning is per row type (relay change, key change, member removal), not per sender |
| Icon guide: each glyph, its meaning and an example, from the same list the rows use | `root-0` "Icon language", `root-4` right (Help › Icon guide) | B1 | Reachable from the review and the detail. Settings placement waits for the navigation milestone |
| Long-name readback: the full proposed petname, wrapped, beside the field | spec §Symbol and language contract | B1 | Its own glyph-check case |
| Renew certificates, composed on the phone: members kept, validity, relays and grants unchanged, straight into the review | `root-1` "Renew certificates" row, `root-3` middle | B2, **if Q1 picks it** | A missing relay record (`Baseline.relays == nil`) or no readable record refuses with the record-problem state; it is never read as "unchanged" |
| Add a Proxenos relay and its coordinator, composed on the phone | `root-6` middle and right | B3, **if Q1 picks it** | The phone-compose PRD's slice A remainder, exactly as ruled 2026-11-13 and 2026-11-14 |
| Signed add awaiting its code, Keep/Remove, Add a machine, Home with the symbolon, tab bar | `root-1`, `root-2`, `root-5`, `root-7` | **Not here** | Managed join and the navigation milestone |

### Warrant

| Item | Released build produces the state? | Who needs it | What it commits us to | Cheapest alternative |
|---|---|---|---|---|
| The review re-shaped (short rows, detail, icon guide, provenance) | Not a fix: owed t9/50 | Every tester before the public App Store release (t9/50's Blocking line); the operator found the current text too long at #859's head | **No permanent mechanism.** Views and strings only; the signed bytes, the diff and the canonical strings are unchanged | Leave the screen as is until the App Store release (t9/50 allows it). Loses: the composer would be built on the screen it is meant to replace |
| A phone composer (Renew and/or relay add) | Not a fix: a new capability | Every tester whose certificates lapse (renew; the join-ceremony PRD, line 763: nothing on the phone composes a renewal today) and every tester on a Proxenos relay (relay add; owed t13/83's hold) | **No permanent mechanism for Renew.** It emits the standing v5 request; removable with its screen. **Relay add** brings the one guard-script clause the operator approved by name on 2026-11-13 (a pinning clause in `assert-bounded-egress.sh` check 6 for the relay constant's addresses): an edit to a guard script, not a wire, format or rule change | The desktop app's composer for renewals (it exists), and the by-hand relay step for hand-held testers (rr-compose-path-3) |
| The Rust definition of a composed request and its committed vectors (ruled Q7, 2026-11-13) | Not a fix | Both root apps, so iOS and the later Android app compose the same bytes | A test-time definition and vectors to keep in step with the Swift emitter. **A new workspace crate** if Q4 picks that home (no new external dependency: `serde` and `serde_json` are already workspace dependencies) | Vectors only, emitted by the spike and copied in. Loses: the ruling asked for a Rust definition on main, and the spike's crate is off-main and uncompiled by any gate |

**Warrant:** the review work and a Renew composer add no permanent mechanism. The relay
composer adds a guard-script clause already approved by name. The shared definition adds a
crate, or not, by Q4.

### Confirming the spec's baseline ("no new dependency, rule, wire field or signed artifact")

- **Wire field: none.** The composer emits the standing v5 request; the decoder, the digest and the engine are unchanged.
- **Signed artifact: none.** Snapshots, certificates and grant sets are minted as today.
- **Rule: none for Renew and the review.** **Exception if relay add is picked:** the guard
  script gains its pinning clause, approved by name (2026-11-13), with a test that shows it
  fires. Whether extending `ios/tools/test-assert-bounded-egress.sh` to show that falls
  inside the approval was never stated; it is asked by name before it is edited.
- **Dependency: none external.** **Exception by Q4:** a new workspace crate for the shared definition.
- **Also not new: a hand parser.** The source check (`ApprovalRowSources`) is a
  hand-written Swift-source scanner. This plan only adds file names to its list. If a new
  view shape needed teaching to it, that would widen a hand parser. That needs the
  operator's approval first, with SwiftSyntax named as the off-the-shelf option. The design
  below avoids it: new row files use only the shapes the scanner already knows.

### Approval surface

| Question | Answer |
|---|---|
| What exactly does the approver see? | On the review, per row: the action line (subject + verb, e.g. "Studio · Capability key replaced"), and the **fact being approved** on the row itself: which member (local name, or its id fragment), which key change, which relay and its exact address, the grant counts. t9/50's requirement: a row that hides that fact behind disclosure is not done. Behind the info control, the detail: the full ruled text, Before/After values in full, provenance. The grant plane shows the canonical card rows on the review as today, REVOKED first and always expanded, counts on the sign button |
| Can a compromised composer change what is signed without changing what the approver sees? | For an imported request: no more than today. The review reads the same diff, and the short line carries the same identifying fact. The 16-hex endpoint and key lines stay on the row, not only in detail. For a phone-composed request, the composer is the app that signs. Its inputs are the phone's own record (Renew) or the build constant / a presented file (relay add, where the full endpoint id is shown in groups, as the PRD ruled). Both go through the same decoder and diff as an import |
| Diff or inventory? | **A diff, unchanged** (invariants: "The approval surface is a DIFF against the phone's own baseline"). `root-3` draws each unchanged member as a row. That is an inventory on the review, so Q2 asks it. This plan recommends keeping the count, with the unchanged list one tap away, read-only |
| Where does naming come from? | The phone's local names, unchanged. A composed request's names come from the same record |

**Every string a person reads on these screens goes to the operator before it ships**, as one
list per session, with the ruled strings marked as kept verbatim.

### The canonical fixtures and the two checks

- **Preserved exactly:** `grant-approval-render-v1.json` and its consumer
  (`RenderFixtureConformance/theRenderFixtureRowsMatchTheViewModel`), `GrantDiff.swift`'s
  strings, and `NewMemberCopy.swift`'s ruled strings. Proof: `git diff` of those paths is
  empty at each session's head, and the fixture test passes unchanged. android-s1's S3 grows
  the same fixture. This plan adds no fixture rows, so the two do not collide.
- **Glyph check** (`ApprovalScreenGlyphs/noRowShowsAGlyphItsValueDoesNotHold`) today renders
  `ApprovalRows` for its case list at 320 and 393 pt and three text sizes. **Extended:**
  - the same counter renders each case's detail view(s), so the disclosed text is counted;
  - the short line is counted on the review as now;
  - new cases are added: a long petname readback, and a Renew-composed review (B2).

  The detail views take the same `zxx` typesetting language.
- **Source check** (`ApprovalRowSources/theRowFilesBuildNoLocalizedText`) scans a list of
  files. **Extended:** the list gains the new row, detail and short-copy files. No scanner
  change (above).
- **Deliberate faults, each run first UNCITED, then CITED at the final head** through
  panoptest `discriminate-ios` (it exists, #851):
  - glyph: a splice that drops the `zxx` typesetting language from the detail view, and a
    second that puts a line limit on one short line. Each must turn the glyph test red, with
    the failing case named.
  - source: a splice that adds a localizable `Text("…")` literal to the short-copy file.
    It must turn the source test red.

  A zero-selected run reads as an instrument error, never as a pass.
- **Icon guide from the same list:** one `enum` of row glyphs (symbol name, meaning, example)
  that every row and the guide take by value, so a row cannot show a glyph the guide lacks
  without a compile-time edit to that list. A test checks the guide renders every case.
  **Stated limit:** a row file could still call `Image(systemName:)` with a literal. No
  scanner is added to catch that (it would be a new hand parser); review catches it, and
  B1 removes the existing literals in the same commit.

### Data inventory

| Stream | Route | Retention |
|---|---|---|
| A phone-composed request | Phone record → in-memory request → the same review | In memory until discard, sign or process exit, as an imported one. No stored drafts |
| Everything else | Unchanged: the record, the exports, the replay ledger | Unchanged |

### Custody table

No change. The root key stays in the Secure Enclave; the composer reads only public values
from the record; one `.userPresence` evaluation still covers the batch.

### Disclosure

Each build PR adds a changelog fragment: B1 for the review's new shape, B2 for "LLM Root can
renew your machines' certificates without a request from a computer. Grants keep their own end
dates.", B3 for the relay add. B3 also updates the tester notice's "Joining"
section and the build's "What to Test" note, as the phone-compose PRD's §Disclosure
proposed. B1 and B2 change no privacy row, because the composer sends nothing. B3 corrects
one, "The relay's memory" (rr-operator-3608), and adds a sentence to another, "Your first member
list and your root's public key" (rr-operator-3614).

### Evidence

- **t9/50's close cites discrimination proofs** (the glyph and source splices above), which
  CI does not re-run: **clause 3**, one record at the closing PR's final head, after CI is
  green. The run ids and verdicts go in it.
- **B3's relay add on a device, if picked:** clause 1 and clause 4 (real hardware, a live
  test mesh, a ceremony leaves no code), per the phone-compose PRD's S3. Attended.
- Everything else (the composer's unit tests, the emitter equal to the vectors, the fixture
  conformance) runs in CI's simulator lane. **No record**, because the merge is the pin.

### Deferrals

A gap found in a session becomes an owed item under `docs/prds/release-readiness/owed/`,
never `docs/future/`.

## The operator's answers (2026-12-16, rr-phone-compose-plan-1)

Paraphrased; the arbiter's record holds the words. The questions below are kept as posed.

| Question | Answer | Where it lands |
|---|---|---|
| Q1: which composer first | **Renew first.** B1 (the review), then B2 (Renew). Slice A (B3, B4) comes later, under its own plan round | Session plan |
| Q2: unchanged members | **The count stays,** with a read-only "View unchanged" list one tap away | B1 |
| Q3 (D5): the two branches | `design/phone-compose` stays local as the design record, cited by sha. `spike/phone-compose-s1` is folded in selectively in B2. Both retire on the operator's word after B2 | B2 |
| t9/50's fate | **Closes in B1's PR,** with its clause-3 record | B1; Evidence |
| Q4 (the arbiter's): where the definition lives | **No new crate.** The composed-request definition and its vectors go into `proxenos-root-ceremony`, android-s1's new crate that holds the v5 request types, if it has merged when B2's kickoff is written. Otherwise B2's kickoff asks again | B2 |

With Q4 answered, the plan adds **no new crate** and no new dependency. The only possible
exception left is slice A's guard-script clause, and slice A is not in this milestone.

## The operator's questions (through the arbiter, as posed)

**Q1. Which composer comes first?** Ruling rr-compose-scope-2 (2026-11-13) made "composing
renewals and relay edits on the phone" the slice **after** adding the relay (slice A: a
Proxenos relay and its coordinator) ships. The UX
draft of 2026-12-11 leads its short path with **Renew**. That draft is the new fact behind
the re-ask.

| Option | For | Against |
|---|---|---|
| (i) **Renew first** (recommended) | Smallest composer: no new member, no constant, no guard-script edit, no keyless case. Every tester needs it before certificates lapse, and nothing on the phone composes one today. It builds the compose → decode → review path the relay add reuses | It does not move owed t13/83's onboarding hold. Slice A still owes its constant, clause and device session |
| (ii) Slice A first, as ruled | Moves the onboarding hold (with the join path). Its rulings and approvals are already in hand | The guard clause, the constant per ring and the device session sit in front of the review work. Renewal waits |
| (iii) Both, in this milestone (B2 then B3) | One milestone ends with both composers | Longest; B3 adds an attended device session |

**Q2. Unchanged members on the review: count or rows?** `root-3` lists each unchanged member
as a row ("Same machine and keys"). Today's screen and the invariant's wording show a diff
and a count.
- **Recommended: keep the count, with "View unchanged" opening a read-only list.**
  - For: it keeps the review a diff.
  - Against: one tap more to see that North is keyless.
- **Rows:** match the mockup, but turn the review toward an inventory, the shape the
  approval-surface rule warns against.

**Q3 (D5). The two `design/phone-compose` branches.** Recommended, per branch:
- **`design/phone-compose` `0a038893…` (the PRD): keep, as the design record.**
  - Its ruled parts (slice A, the keyless plan and its answers, Q1 to Q11) still govern B3
    and are cited from here by sha.
  - Its review-row text is **superseded** by this plan for the screen's shape only.
  - Do **not** fold its 1448 lines into main as they stand: they cite `beta-2` line numbers
    that no longer hold, and `‹cf›` placeholders.
  - If the operator wants it on main, it goes as its own docs PR, with an as-built header
    naming #859 and this plan.
- **`spike/phone-compose-s1` `ce877455…`: fold in, selectively, in B2.**
  - The definition (`src/lib.rs`) and the vectors Renew needs (`refresh.request.json` and
    its refusals) graduate per Q4.
  - The Swift emitter graduates into the app target from the test target.
  - The loopback runs, the keyless certificate runs and the three "app today refuses
    keyless" tests are **superseded** by #859 and are not carried.
  - The branch stays local and unpushed; it is retired once B2 merges, on the operator's
    word.

**Q4 (for the coordinator, not the operator). Where the Rust definition lives.**
- **Recommended: a small workspace crate** (`serde` and `serde_json` only, both already
  workspace dependencies) holding the definition and the vector generator. Its test checks
  that the committed vectors equal its output.
- **Alternative:** vectors only, copied in from the spike. This misses the ruling's "Rust
  definition".

## Alternatives considered

- **Review only, no composer** (the import path re-shaped, compose later). It closes t9/50
  but misses the milestone's "local compose"; the review would be built without its second
  input.
- **Approve each card on its own.** Rejected by the spec: it misstates batch signing.
- **A new scanner for icon literals.** Rejected: it is a new hand parser.

## Risks

- **Short text that drops the approved fact.** This is t9/50's failure mode. Mitigation: the
  short line's content is listed per row type in B1's strings list for the operator, and a
  glyph-check case per row type shows that line unclipped.
- **The ruled strings change by accident.** Mitigation: `NewMemberCopy.swift`'s ruled
  constants are not edited, and the short strings are new constants beside them.
- **Renew with an old record.** A record without `relays` (pre-relay baselines) or with an
  unreadable blob must refuse into the record-problem state. B2 adds a test per case.
- **Simulator truth only.** The glyph counts run on the simulator. Device-specific layout
  and VoiceOver order are checked by hand on a device in the attended part of B3 (if
  picked), or recorded as not checked.
- **Fixture overlap with android-s1.** android-s1 is live, and the Android PRD's S3 grows
  `grant-approval-render-v1.json` and its iOS conformance. This plan adds **no** fixture rows
  and edits neither the fixture nor `GrantVectorTests.swift`. A conflict could come only from a
  file both edit; none is named today. B1's kickoff re-checks this against android-s1's branch.

## First milestones

1. **B1 acceptance:**
   - every approval row shows a short line with its full text one tap away in a detail view;
   - the icon guide lists every row glyph from one list;
   - the long-name readback ships;
   - the glyph and source checks cover both texts, each proved by a `discriminate-ios` splice;
   - the fixture and the guarded files are byte-unchanged;
   - the egress script is green.
2. **B2 acceptance (if Q1 (i) or (iii)):**
   - Renew composes from the record and opens the same review;
   - the emitter equals the committed vectors;
   - a composed request names every member of the record;
   - missing-record cases refuse;
   - a Renew case is in the glyph check;
   - no guarded file is edited.
3. **B3 acceptance (if Q1 (ii) or (iii)):**
   - the relay constant per ring, its guard clause shown to fire;
   - the coordinator row on the compose screen;
   - the attended device ceremony recorded (the phone-compose PRD's S3).

### Session plan

Each session is its own branch and PR off `main`, with no stacked PRs, in rule 80's order.
The first session that pushes opens its PR. No session starts a background loop. Each
kickoff carries its Warrant line.

| Session | Commits (about) | Starts | Why the cut is here |
|---|---|---|---|
| B1: the review re-shaped | 4: the glyph list and icon guide; the detail view and short lines (strings list to the operator first); the readback; the extended checks and their uncited splices | On this plan's approval and B1's strings approved | It is t9/50, one reviewable change to what a person approves, before any composer depends on it |
| B2: Renew | 3 to 4: the shared definition and vectors (Q4); the Swift emitter and composer; the entry point and the missing-record refusals | After B1 merges | The composer reuses B1's review; a composer PR alone is small enough to review against the vectors |
| B3: relay add (if picked) | 3 to 4, plus the guard clause by name | After B2 (or after B1, if Q1 (ii)) | It carries the guard-script edit, which is reviewed alone |
| B4: relay add on a device (if picked) | The attended ceremony and its record | After B3 merges, CI green | The record pins an accepted head |

t9/50 closes in B1's PR with its clause-3 record (answered). B3 and B4 are not in this
milestone (Q1); slice A returns as its own plan round. Sizes are estimates, unmeasured.

## Before submitting — hard-requirement check

- [x] Warrant answered per item; the review and Renew add no permanent mechanism; the
      guard clause is pre-approved by name; the crate is Q4.
- [x] Data inventory: one new in-memory stream, with its retention.
- [x] Custody table: no change, stated.
- [x] Approval surface: all four questions, including the compromised-composer one.
- [x] Disclosure: changelog fragments per PR, tester notice for B3.
- [x] Evidence: B1's clause-3 record, B4's clause-1/4 record, the rest none.
- [x] Session plan: each session opens its own PR at its first push; the record follows CI green.
- [x] No background loop.

**Notes for the record, not acted on:** `docs/prds/android/README.md`'s S3 note (lines
308-325) still says S3 is based on `release-readiness/beta-2`. That branch merged into main
as #759 on 2026-12-09 and no longer exists on origin. This plan does not edit that file.

## As built: Renew (B2)

"Renew certificates" is a button on LLM Root's main screen, under "Import ceremony request".
It opens the review that a file opens, which says "Prepared here". Four things differ from the
plan above:

- **No shared definition (Q4, rr-operator-3272).** The prepared request never leaves the phone,
  and nobody compares its bytes. So `proxenos-root-ceremony` holds nothing for it, and there are
  no vectors.
- **No emitter was written.** `CeremonyRequest` can encode itself. `Renewal.swift` builds the
  value, encodes it and decodes it in memory, so the checks of an imported file run on it.
- **One message of a guarded file changed (rr-operator-3316-2),** although B2's acceptance says
  that no guarded file is edited. `CeremonyEngine.swift` says what to do when the phone's records
  change while a request is open; it now names a prepared request too. The guard script lists that
  one change.
- **A refusal opens no review.** It does not end in the review's record-problem state: the tap
  says why.

An Android app that composes a renewal follows these rules. "Add a machine" and "Add the managed
relay" follow them too, with the exceptions that rules 1, 2 and 7 name (changed on 2026-12-29 and
on 2026-12-30, with their screens):

1. `existing` holds every member of the phone's own record, with the keys on record; a member
   without a capability key stays without one. `new` is empty in a renewal. "Add a machine" puts
   one machine there, whose eight words the person has entered. "Add the managed relay" puts the
   relay's coordinator there. It has no capability key, and its id is built into the app, so no
   words are entered. One kind of member can be left
   out: a machine that was added on this phone and whose join code was never entered. The phone
   asks about each one before it prepares a request, and leaves it out only on the answer "Take
   it out". The review shows it as a removed member, like any other. It does not say "check with
   the sender" on a request made on this phone, which has none. When the new machine has a key
   that a member gave up, in this request or an earlier one, the review names that member, and
   **Close without signing** is the prominent action.
2. `relays` is the record's list, as it is, an empty one too. A record WITHOUT a list refuses: it
   is never read as "no relays", because the signing would take every relay away. The one
   exception is a new root, which has signed nothing: "Add a machine" and "Add the managed relay"
   start it with an empty list. "Add the managed relay" adds the one relay that its build names,
   and nothing else changes.
3. `grants` is the op `none`. A renewal never moves a grant or its end date.
4. `installed_epoch` is the epoch that this phone last signed. It proves nothing about the
   machines; a restored phone still asks for both installed numbers.
5. `ceremony_id` is new each time.
6. The request passes the same validation as one from a file before the review opens. A record
   that fails it (an old name in the place of an id, one key in two roles) refuses with the same
   words.
7. A record that is missing, unreadable or went backwards refuses, and so does a renewal of one
   without members. A refusal opens nothing, and a request that is open stays as it is, with the
   names typed into it. The same holds for an error later, when the review reads the record again
   (changed on 2026-12-28 by #1165: as #1152 built it, that error left no request open).
8. The review says where its request came from. It goes by what this phone last signed: a change
   that was signed and never installed is renewed with the rest, and the review shows no row for
   it. The line under the button says "this phone's last list".
