# PRD: release-readiness — from gortyn/phase-6 to the internal TestFlight beta and the public release

> **Status:** IN PROGRESS (2026-12-12). A plan plus the record of what has
> merged: R1–R4 (into `release-readiness/beta`), R4b, F2, F3 and T3 pass 1 are
> merged; F1 has only its dial bound (#590; 0157 stays open); T4, T7a–T7d,
> T9a/b and T8 S0a/S0b/B1 are on `main`. W1–W4 ran between 2026-11-05 and
> 2026-11-23 (W2b on 2026-11-15 and 11-18), and the beta branch merged into
> `main` with #759 (2026-12-09). Gate BETA's state: §Close texts, the
> 2026-12-12 block; what merged since: `git log`.
> Originally PLANNED (2026-10-06). Written by the release-readiness S0 session
> (Opus 5.5) from the plan approved on 2026-10-05. That plan was made in a
> Fable 5.1 session from six Sonnet inventories (the open `future/` items, the
> release-engineering follow-ups checked against the tree, the Apple-account
> bindings, the approval seams, the UX surfaces) and two Opus designs, then
> reviewed by a fresh-context Opus pass whose 3 blockers and 11 majors are
> applied here.
> **Orchestration revision:** 2026-10-10; prerequisites, integration ownership,
> identity migration and retirement corrected after the operator's review.
> This revision is a plan, not a record that any cutover has run.
> **Scope:** this file owns the gates, the beta ring and the Apple-team
> cutover (§The beta ring and the cutover), the wave plan, and the hoisted
> `future/` items (Appendix B). Phase-sized tracks get their own PRDs:
> gortyn/phase-7 (YubiKey factor), gortyn/phase-8 (Windows fleet-SSH
> parity), the free relay tier, and the desktop UX pass. T11's decision
> re-check also has its own PRD.
> **Not in scope:** the `1.0.0` cut, which follows
> [`docs/versioning.md`](../../versioning.md) and
> [`v1.0/pre-1.0-release-readiness.md`](../v1.0/pre-1.0-release-readiness.md)
> §1 (the first public release). §1's cut rule disagrees with its own
> frozen-surface list and with `versioning.md` on whether the mesh formats
> freeze at `1.0.0`, and T11's Ruling 0 settles that question
> ([its PRD](t11-decision-recheck.md)). Also out of scope: the phone
> round-trip live factor channel (operator ruling 2026-10-05: screenless
> factors only).
> **Related:** [`docs/release-engineering-followups.md`](../../release-engineering-followups.md)
> (the pre-release blockers, item by item) ·
> [`future/0057`](../../future/0057-entitlement-deployment-rings.md) (rings) ·
> [ADR 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> and its PROPOSED free-relay amendment (#485) ·
> [ADR 0034](../../decisions/0034-runtime-human-approval.md) ·
> [`gortyn/README.md`](../gortyn/README.md) (the candidate phases this
> plan numbers 7 and 8).

## Context

gortyn/phase-6 (Touch ID runtime approval on a local Mac) closed on
2026-10-07 at `0.29.0` (#436; its flagship ran 2026-10-06). The operator
wants to start implementation on everything that must land before two
releases:

1. **An internal TestFlight beta** of Proxenos Root, plus the desktop app
   its testers install. This is the true priority. The repository stays
   private through it.
2. **The public repository flip and the first tagged release.**

The operator's additions to the release-engineering list: Windows parity,
Linux parity (YubiKey PIN + touch as the human-in-the-loop vehicle, since
Linux biometrics are inconsistent), a UX overhaul of the desktop app and the
phone app (less wordy, more visual — the symbolon among them), a YubiKey
approval factor on every platform, the cutover to the company Apple
developer team, the TestFlight beta, and a start on an Android app (not
gating anything).

The plan is built for parallel worktree builders with the operator's
attention spent only where it cannot be delegated: the Apple portal, the
hardware, the ceremonies, wording rulings and merges.

## Decision

### The re-root: the one finding that orders everything

**Moving Proxenos Root to the company team orphans the house root.** The
Secure Enclave root key is stored under a team-prefixed keychain access
group with no explicit `kSecAttrAccessGroup`
(`ios/ProxenosRoot/ProxenosRoot/SecureEnclaveSigner.swift:24-27`, as of
`106b22ac`). The first build signed by the PBC team cannot reach it. So the
cutover is a **fleet re-root**:

- a new phone root under the PBC team;
- every seat re-paired, on the gortyn/1.1 transition-ceremony precedent
  ([runbook](../gortyn/phase-1-transition-ceremony-runbook.md));
- `comp add` of the new root hash on the production entitlement box;
- a fresh subscription bind;
- the standing grants re-issued (the gortyn/6.5 demo key `K_U` is kept to
  2026-12-20, so it rides).

**Dating.** The gortyn/6.5 ceremony on 2026-10-06 is epoch 28 → 29 and already
carries the certs re-mint at the 30-day member-cert validity of the app
build that signed it (`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:17`,
90 days since R4's `55c113b2`, 2026-10-11). The gortyn/phase-8
decision-11 signing on 2026-10-15 (epoch 30, grant seq 12) re-minted the certs
again, and the shared gortyn/7.5 + gortyn/8.5 ceremony on 2026-10-22 (epoch
31, grant seq 13) re-minted them once more, so the next cert deadline is
**D ≈ 2026-11-21** (`not_after` 2026-11-21T20:12:09Z, read back at mac-dev
and odin-dev after that ceremony, `docs/prds/gortyn/results/M8-fleet-ops.md`
and its `transcripts/M8-ops/e31/post-checks-e31.txt`; the live value is read
from `QueryMeshStatus`, IPC tag 98). The re-root is a **separate ceremony at
W3 starting no later than D − 8 ≈ 2026-11-13** (the go/no-go), a day before
the fleet's owed-by for the certs-only re-mint (D − 7 ≈ 2026-11-14), so a
failed W3's rollback and the fallback re-mint still land inside that window
(operator, 2026-10-18; §Rulings taken 2026-10-18), in two signings: a genesis
epoch under the new root (a fresh phone signs epoch 1 and refuses any request
whose installed epoch is at or above it, `CeremonyEngine.swift:322-337`, so the composer
needs a new-root path — R4), then a first grant set under the new root with
new grant ids (a genesis epoch carries no grants). The grant signing
re-issues the standing grants. gortyn/phase-8's records for mjolnir did not
wait for W3. They took dedicated signings, as Q6b allows. Q6b was ruled
2026-10-12 with a dedicated-signing branch, then re-ruled 2026-10-21 so
that phase-8's records take a dedicated small signing (both in §T6). The
signings were on 2026-10-15 and 2026-10-22 (epochs 30 and 31,
`docs/prds/gortyn/results/M8-fleet-ops.md` §The records). Records (a) and
(b) run to 2026-12-20, so they are among the standing grants signing 2
re-issues. Records (c) and (d) lapse on 2026-10-29, before W3; (d) is the
ssh-admission on odin-dev that (c)'s leg needs, which decision 11 did not
list (the same record). The 2026-10-22 signing also carried gortyn/7.5's
two YubiKey allowances. The reason the YubiKey allowance was to wait past
W3 no longer holds. gortyn/phase-7's phone copy edit is in the tree: since
gortyn/7.1 the allowance row says "by any factor enrolled there"
(`ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift:541-560`). So a W3 build
from a beta branch that has merged `main` carries it. Signing 2 re-issues
those allowances under the new root if they are still needed, and the
re-root may overwrite the YubiKeys' slot 9c keys and nothing else on them
(operator, 2026-10-25 and 2026-10-26; the re-root runbook §7).
W3 must come before tester
onboarding and any new house Touch ID enrollment. W2 may upload and install
an **operator-only beta TestFlight build on a scratch root** to measure H2;
that rehearsal does not open Gate BETA. The personal Developer ID stays
unrevoked until RELEASE.

### The gates

Each criterion is numbered so it can close with a close-text line
(§Close texts).

**Gate BETA — internal TestFlight, repository private.** Done when:

- **BETA-1** A team tester installs Proxenos Root from TestFlight under the
  beta bundle id, on the beta ring. The operator acts as this acceptance
  tester at W2; broader tester onboarding waits for the completed gate.
- **BETA-2** On the beta ring: a sandbox purchase → active row → voucher
  200 under the beta issuer → admission at the beta relay. Production fsn1
  refuses the same voucher.
- **BETA-3** The refund-before-first-bind arm answers
  `403 subscription_not_live` live. If Apple's sandbox cannot issue the
  refund (H5), the expired variant passes and the refund arm is recorded NOT
  PROVEN, with the real-money arm owed at RELEASE (T12). *(2026-12-27: owed
  before customers get the offer, ADR 0028 decision 21.)*
- **BETA-4** The desktop DMG testers install is signed under the company
  Developer ID and notarized. The AppImage is not signed (notarization is
  macOS-only, and the updater key, `TAURI_SIGNING_PRIVATE_KEY`, signs only
  the updater artifacts): the operator hands it to testers directly, and
  signing or attestation is owed at RELEASE (REL-5; the operator's ruling,
  2026-10-09). The DMG and the AppImage come from a `release.yml` dispatch
  (all nine secrets set; Actions minutes checked first) or, if minutes are
  blocked, the local scripts: `scripts/build-app-dmg-macos.sh` for the DMG,
  with the notarization ticket stapled, and
  `scripts/build-app-appimage-linux.sh` for the AppImage. *(2026-11-06: the
  dispatch is gone. The secrets live in the `v*`-only `desktop-release`
  environment (rr-w1-2), so the local scripts are the path, or a
  `vX.Y.Z-rc.N` tag's unpublished draft, `docs/build/release.md`.)*
- **BETA-5** The house fleet runs under the new root, every running seat
  re-paired, mjolnir included (§W3), with W2 step 7's Touch ID probe on each
  Mac seat that has a Touch ID enrollment recorded: `ready`, or
  `key_invalidated` and W3's re-enroll.
- **BETA-6** Every Gate-BETA future in Appendix B is Resolved, or carries an
  operator-accepted line naming why the beta ships with it open; and every
  owed item of a Gate-BETA track (`docs/prds/release-readiness/owed/<track>/`)
  has its fate, its dir `Closed` at the cut's version
  (`tools/tracker/README.md` "The close triage").
- **BETA-7** `docs/beta/README.md` (the tester notice) exists and states
  what §Disclosure lists.

Not needed for BETA: the public-flip items and the free tier (testers ride
time-boxed `comp` rows on the beta ring). There are no Windows testers: the
Windows seat is source-only, and the tester notice says so.

**Before outside distribution — the first external TestFlight build, or a
beta bundle for anyone outside the PBC.** Gate BETA, and done when:

An item on this list counts as done only when every artifact or host an
outside user reaches runs a build that holds it.

- **DIST-1** `owed/release-readiness/t13/59` is Fixed: every
  outside-distributed artifact (the proxd bundles, the Linux AppImage, the
  macOS DMG and LLM Root) ships the licence texts of its Rust crates and npm
  packages, and `NOTICE` (rr-licence-1).
- **DIST-2** `owed/release-readiness/t13/64`'s beta part is done: every
  beta relay runs in a US region, and the beta entitlement host has moved
  to the US. Its production part closes at the `future/0325` redeploy
  (Gate RELEASE).
- **DIST-3** `owed/release-readiness/t13/65` is Fixed: each public relay's
  journal is memory-only, with no events file, and fsn1's old logs are
  purged, unless an open owed item or a W2 or W3 step still reads them,
  which t13/65 then names.
- **DIST-4** `owed/release-readiness/t13/66` is Fixed: iroh's public DNS
  fallback is off in proxd and the agora. The desktop app links no resolver.
- **DIST-5** `owed/release-readiness/t13/67` is Fixed: entitlementd deletes
  ended subscription rows and expired comp rows after 180 days.
- **DIST-6** `owed/release-readiness/t13/68` is Fixed: the subscription
  screen shows the period beside the price, and the renewal and cancel
  terms.
- **DIST-7** `owed/release-readiness/t13/70` is Fixed: the beta docs' privacy
  text matches the runbook and the code.
- **DIST-8** The website repository's /terms/ and /privacy/ app sections
  are deployed, after DIST-2.
- **DIST-10** `owed/release-readiness/t13/72` is Fixed, before any proxd
  bundle, AppImage or DMG goes outside the PBC: the guest images and the
  AppImage's bundled host libraries ship their licence texts, and each
  bundle's source for them is published beside it. It does not gate an
  external TestFlight build of LLM Root, which carries none of them.
- **DIST-11** `owed/release-readiness/t13/78` is Fixed, before the first
  tagged release whose DMG or AppImage goes outside the PBC: the release
  jobs package the frontend build the licence texts were generated from,
  with no second build to compare. It does not gate a hand-built beta DMG
  or AppImage or an external TestFlight build of LLM Root, which the tag
  workflow does not build, nor the tag's proxd bundle, which carries no
  frontend build.
- **DIST-12** `owed/release-readiness/t13/81` is Fixed, before a macOS or
  Linux proxd bundle goes outside the PBC: a `proxenos-ssh dial` whose ssh
  died without signalling it ends without waiting for the target to send. It
  does not gate the AppImage, the DMG or an external TestFlight build of LLM
  Root, which do not carry `proxenos-ssh`.
- **DIST-13** Every LLM Root build an outside tester gets holds the
  approval-screen fixes of the phone composer's first PR (a relay's address
  shown whole, the row for a changed relay showing both the old and the new
  address, the removed-member row's confirmation words shown, and no added
  glyph on any row a person approves from), and the operator has heard
  VoiceOver read the approval rows on a real phone running those fixes. It
  does not hold back Gate BETA: a tester inside the PBC whom the operator
  chooses to onboard may get a build before both hold, and that build's
  tester notes carry the caveats below that still apply.

  *Caveats.* Without the fixes, on the approval screen: a relay's address is
  cut in the middle; the "Relay changed" row reads as one address without
  showing the new one; the removed-member row does not show its four
  confirmation words; names, words and titles can show an added hyphen where
  they wrap. Until the phone check: VoiceOver on the approval screen is
  unchecked.

- **DIST-14** `owed/release-readiness/t13/85` holds, before any outside
  tester's mesh is composed, hand-held first testers included: the relay's
  coordinator is a member with no capability key from the mesh's first member
  list on. It does not gate internal testing or W3
  (rr-operator-coord-keyless-1, rr-compose-path-3; listed by
  rr-owed-dist-lines-1117-1).
- **DIST-15** `owed/release-readiness/t13/98` is done, before any outside
  tester gets a build: the root app's stored keychain items have moved to the
  new name, and the moving code is out again (rr-root-keychain-name-1,
  rr-operator-root-keychain-2; listed by rr-owed-dist-lines-1117-1).
  *(2026-12-25, PR #1085: the item is Fixed. Every device that used the old name has
  moved, and the moving code is out.)*
- **DIST-16** `owed/release-readiness/t13/107` is settled, before any
  outside tester gets a build: each of the two beta steps of the US move
  that are not shown (the relays' voucher-issuer pin and the app's default
  managed-relay set) is shown, built or dropped. It does not gate internal
  testing.
  *(Note, 2026-12-26: settled. The default managed-relay set is dropped, and the
  issuer pin is shown; `owed/release-readiness/t13/107` says how.)*
- **DIST-17** `owed/release-readiness/t13/109` is Fixed, before the first
  distribution outside the PBC: a peer that keeps opening handshakes cannot
  keep an endpoint's handshake slots full. It does not gate internal testing.
  *(2026-12-22, PR #1020: the item is Fixed. One source address can no longer
  fill a seat's handshake slots; a flood from several real addresses still can,
  which was decided with it (rr-t13-109-slots-1). A relay's coordinator relies
  on its closed port instead (rr-t9-43-coordinator-cap-1).)*
  *(2026-12-27: since 2026-12-26 (#1111, rr-t13-109-slots-2) dials that come over
  a relay have shares of the slots, on a seat and on a relay's coordinator. The
  closed port covers the direct dials there.)*
  *(2026-12-29: direct dials together now hold at most 48 of the 64 slots, on a seat and on a
  relay's coordinator (rr-operator-3559).)*
- **DIST-18** Coordinator roles part 1 is merged whole, and is in every build
  an outside tester gets: a mesh member with no capability key, such as a
  relay coordinator, is limited to coordination. It does not gate internal
  testing. The source gate takes its first two milestones (SRC-8).
  *(2026-12-25: the rest is built, in a second PR. What stays open here is
  that every build an outside tester gets holds it.)*
- **DIST-19** The app half of `owed/release-readiness/t13/208` is done,
  before any outside tester gets a build of the Mac app: the app keeps
  proxd's log. The rest of that item is after 1.0.
  *(2026-12-23, PR #1030: the app half is built. A Mac set up by version 0.31.1
  or earlier keeps no log until "Start the daemon at login" is turned off and
  on once. Not seen yet: this file written by a proxd that launchd started.
  That is looked at with the release build, before an outside tester gets
  one.)*
- **DIST-20** `owed/release-readiness/t13/235` is settled, before the first
  outside tester: the way to an SSH permission for a tester's machines is
  tried on the test mesh and described, or the operator has decided that
  testers start without SSH. It does not gate internal testing
  (rr-operator-3892).

Not on this list: `owed/release-readiness/t13/69` (Gate RELEASE; external
TestFlight proceeds on the premise that TestFlight is outside Texas SB
2420, a premise counsel is to confirm under
`owed/release-readiness/t13/71`, before the product's public launch) and
t13/71 (before the product's public launch).

**The source gate — the repository goes public.** It comes ahead of Gate
RELEASE (the operator, 2026-11-28; rr-source-gate-split-1). It takes some
REL lines whole and some in part; a REL line keeps its number, and a split
one keeps it on both sides with its part named in words. New criteria are
numbered SRC-n. Done when:

- **REL-2, whole.** The ordering home re-number → scrub commit + address
  lint → public flip is executed with minimal daylight between its steps.
  The re-number is the operator's, in a separate session; the re-number and
  the scrub gate ANY public or external release (operator, 2026-10-05).
  With it, `owed/release-readiness/t13/86` closes at the scrub head and
  `owed/release-readiness/t13/63` is Fixed.
  *(2026-11-09: "release" here means the repository going public. An
  external TestFlight build is not gated by the re-number or the scrub;
  rr-owed-filing-5.)*
- **REL-3, its flip part** (rr-rel3-split-1; amended by
  rr-931-delta1-triage-1 and rr-go-public-stop1-1). A fork's pull
  request's own runs are GitHub-hosted, and a fork's pull request is
  never enqueued:
  - fork-PR workflow approval is set to
    "Require approval for all external contributors" (REST value
    `all_external_contributors`);
  - every pull-request job routes a fork's pull request to a GitHub-hosted
    runner, and only a same-repository branch to a self-hosted one, as the
    workflow files show;
  - merge-queue jobs run on owned hardware, and a fork's pull request is
    never enqueued: a wanted outside change is re-pushed as an internal
    branch after review, and `tools/fleet/enqueue.sh` refuses a fork's pull
    request. `preflight` fails a merge-queue run whose newest entry is a
    fork's pull request, or cannot be read, before any job reaches owned
    hardware. That tripwire catches a fork's pull request enqueued by
    mistake only while the fork leaves the workflow files unedited: a queue
    run executes the workflow files in its own tree, so a fork that edits
    `preflight`, or adds a workflow, defeats it. Against a hostile fork,
    never enqueueing its pull request and the self-hosted runner cutover
    (REL-3's contributions part) are the only controls. The stated residual:
    a pull request enqueued behind a fork's before that fork entry's own run
    fails, a window of minutes (its `ci-gate` waits for the jobs that do not
    need `preflight`), runs on owned hardware with the fork's change in its
    tree;
  - no `pull_request_target` job checks out the pull request's code;
  - a written rule: a fork's workflow run is never approved while a
    self-hosted label exists, and a wanted outside change is re-pushed as
    an internal branch after review;
  - `CONTRIBUTING.md` says outside pull requests are not taken yet and
    issues are welcome. The operator approves its wording. It is policy,
    not a control: the approval setting and the never-approve rule are the
    control;
  - the proof: a synthetic fork pull request's own run is hosted only, or
    none until approved; until the flip, the queue tripwire's proof is
    `scripts/ci-gate-table.py`'s route rows.

  GitHub blocks `pull_request_target` by default in public repositories
  from 2026-12-02 unless an Actions event policy allows it (its changelog,
  2026-11-02). No workflow here uses that trigger, so the block adds no
  control to this line and removes no step.
- **REL-4, whole.** The CLA is armed at the flip, and that clause is
  evidenced as the flip's own step, right after the repository goes public,
  while the rest of REL-4 is checked before the flip; the `deny.toml` mask
  set is re-dispositioned.
- **REL-10, whole.** An accepted-risk line exists for the personal email in
  history (`.mailmap:1` plus ~495 commits). History is never rewritten
  here: evidence records pin heads that must stay ancestors.
- **REL-1, in part:** every follow-ups item that concerns a public
  repository is closed or has a written accepted-risk line. They are: the
  licensing and legal go-public items; the Claude Code review's flip step
  (with SRC-7); the self-hosted Apple-Silicon AVF lane's go-public line;
  the self-hosted CI fleet (REL-3's flip part); the separate GitHub
  identity for agent sessions; the homelab exposure (REL-2); the App Store
  Connect API key's rotation at go-public (closed: the key was revoked on
  2026-11-12); `preflight`'s hosted-cache revisit at go-public; and the
  pre-public hygiene item's action pinning (its sub-item 1).
- **SRC-1** `owed/release-readiness/t9/75` is done: the census of pins
  cited in closed docs.
- **SRC-2** The security sweep is done: every still-open security item
  whose worst effect is outside denial of service and address disclosure
  has the operator's pick (fixed before the flip, or accepted and named in
  the security posture statement), and a delta at the flip's declared head
  adds none unpicked. The statement is
  [`docs/security-posture.md`](../../security-posture.md); its last section
  is the procedure that runs the delta at a given head.
- **SRC-3** Private vulnerability reporting is live and tested at the flip:
  reporting is enabled; a test report from an account outside the
  maintainers arrives and is closed; a test message to the security address
  is answered; and a merged PR removes `SECURITY.md`'s pre-public marker.
- **SRC-4** The one go-public disclosure scan has run at the flip's
  declared head.
- **SRC-5** A secret scan has run over all history on every ref (branches,
  tags, pull-request heads), and every hit is a rotated credential or a
  judged false positive, listed privately by commit and kind, never by
  value.
- **SRC-6** An accepted-risk line exists for home paths and machine names
  in old history, beside REL-10's.
- **SRC-7** The Actions run logs and uploaded artifacts are handled before
  the flip, as the operator decides.
- **SRC-8** #864 is merged with milestones 1 and 2 of coordinator roles part
  1: a seat refuses every connection that a mesh member with no capability
  key opens to it, closes any still open when a member loses its key, and
  serves no new request in between. The rest of part 1 is DIST-18's.

**Gate RELEASE — the product release: the first tagged release.** The
source gate, and done when:

- **REL-1** `docs/release-engineering-followups.md` has no open item
  without a written accepted-risk line (the source gate takes the items
  that concern a public repository).
- **REL-2, REL-4 and REL-10**: in the source gate, whole.
- **REL-3, its contributions part: before outside contributions are
  accepted,** the self-hosted runner cutover passes the cutover acceptance
  list in the follow-ups doc, OR every self-hosted runner a contribution's
  job can reach is disposable per job, on an isolated network, with no
  credentials and no seat on the fleet mesh. Such a runner may hold a seat
  on a dedicated test mesh for automated end-to-end mesh tests when that
  mesh has its own root and shares no key, grant, credential or relay
  entitlement with the fleet mesh or the operator's seats, the runner's
  network reaches neither the home network nor the fleet, and the seat's
  key is re-minted or made per job (rr-rel3-split-1).
- **REL-5** A tagged release's DMG and AppImage come out of `release.yml`,
  with the byte-honesty control run and recorded, and the AppImage signed or
  attested (owed from BETA-4).
- **REL-6** The free relay tier is built (T8 — operator ruling 2026-10-05:
  a public-release gate).
- **REL-7** gortyn/phase-7 is closed, and gortyn/phase-8 is closed at
  gortyn/8.5 — the key-holding Windows seat, its build milestones 8.0–8.4
  and the close at 8.5 (operator ruling 2026-10-05; the close milestone's
  number confirmed 2026-10-12; the later Windows work is a successor
  phase, §T6).
- **REL-8** Proxenos Root is on the production App Store, or the operator
  descopes the store from the first public release in writing (T12).
  *(2026-12-27: a release that sells no relay access does not offer it in any
  app: `owed/release-readiness/t14/06`.)*
- **REL-9** Every Gate-RELEASE future in Appendix B is Resolved or carries an
  accepted-risk line, and every owed item of a Gate-RELEASE track has its
  fate, its dir `Closed` at the cut's version; `tracker.mjs lint` refuses any
  release-readiness item still `Owed` from workspace `1.0.0` on.

### Tracks

Size: S ≤ one builder session (91–138 min measured at gortyn/6), M one to
three, L phase-sized with its own PRD. OP = an attended operator step.

| Id | Track | Owner document | Gate | Size | Closes or carries |
|---|---|---|---|---|---|
| T1+T2 | Apple-team cutover + the beta ring | this PRD, §The beta ring and the cutover | BETA | ~9 sessions + 4 OP windows | 0041 (§1), 0057, 0061, 0067, 0071, 0093, 0130, 0157, 0197 (since 2026-12-23: 0067 Resolved, 0041 without a gate, 0130 after 1.0, 0157 watched; rr-recheck-gates-2); ASC key rotation; `release.yml`'s first real run; `owed/release-readiness/t1/01` (W3's validation does not exercise record (a) under the new uuids, filed 2026-10-26); `owed/release-readiness/t1/02` (Fixed: mjolnir's seat runner survives the task stop, so the re-root stop ends it before proxd, filed 2026-10-29, measured 2026-10-29 PDT / 2026-10-30 UTC) |
| T3 | ux-phone (Proxenos Root) | this PRD (pass 1); [the UX PRD](ux.md) (pass 2) | BETA (pass 1) | M + M | 0131's membership-line `not_after`; duplicated copy; pass 2: 0062, 0173 (0068's phone half moved to a later branding pass, ruled 2026-10-12); 0062, 0173 and the rest of 0131 are after 1.0 since 2026-12-23 (rr-recheck-gates-2); its owed items file under T14, `owed/release-readiness/t14/` |
| T4 | ux-desktop (the Tauri app) | [the UX PRD](ux.md) (opened 2026-10-12) | RELEASE | M × 3 | 0065, 0141, 0142, 0213 (the key-centred view) (since 2026-12-23: 0141 Resolved, the rest of 0142 and 0213 after 1.0; rr-recheck-gates-2); one tier vocabulary; 0068 moved to a later branding pass (ruled 2026-10-12) |
| T5 | factor-xplat → gortyn/phase-7 | its PRD (S0) | RELEASE | ~8 sessions | 0063's role 3 (built; the rest of 0063 has no gate, rr-recheck-gates-2); ADR 0034's amendment |
| T6 | windows-parity → gortyn/phase-8 (gortyn/8.0–8.4, the close at 8.5), then a successor phase | its PRD (S0) | RELEASE (gortyn/phase-8) | ~6 sessions; the successor after the release | 0154, 0082; 0090 in the successor; `owed/release-readiness/t6/01` (a least-privilege HCS helper account, no gate, filed 2026-10-20) |
| T7 | linux-parity | this PRD, §T7 | RELEASE (batches d and e, 0278, and `owed/release-readiness/t7/05`; 0118's macOS and Windows arms done 2026-10-21); the rest by track | 5 batches, plus 0278 | 0086, 0087, 0118, 0181, 0182, 0185, 0187, 0192, 0195; rootless operationalization; 0277; 0278; `owed/release-readiness/t7/05` (the per-exec wall time is not enforced, filed 2026-10-19) |
| T8 | free relay tier | ADR 0028 amendment → its own PRD | RELEASE | L | 0188, 0189, 0190; RT2-03 first |
| T9 | release-engineering | the follow-ups doc + this PRD, §T9 | RELEASE | ~7 sessions + OP | 0172 (after 1.0 since 2026-12-23, rr-recheck-gates-2), 0183, 0184; the follow-ups items; `owed/release-readiness/t9/05` (Windows signing, RELEASE; the helper in any published build; filed 2026-10-20) |
| T10 | Android | a research note → its own PRD | none | one research session | — |
| T11 | hygiene and the decision re-check | this PRD, §T11; [its PRD](t11-decision-recheck.md) | — (D1 open: whether Ruling 0 and the one-way rulings gate RELEASE) | S + M (operator rulings) | `future/` closures; ADR statuses (0022, 0038, 0034's body); Ruling 0, what `1.0.0` freezes; a ruling on each REVISIT and STALE-TEXT ADR; `owed/release-readiness/t11/01` (Firecracker destroy's check-then-kill window, owned by T7, filed 2026-10-25) |
| T12 | store-release | this PRD, §T12 | RELEASE | M (OP-heavy) | the production App Store submission |
| T13 | Appendix B RELEASE batches | this PRD, Appendix B | RELEASE | one session per batch | 0150, 0155's AVF and HCS arms, 0156 (audit attribution); 0112, 0158 (egress); 0129 (the SSH door); 0214 (refusal legibility); 0073 (the sandbox lifecycle, after the ownership ruling; after 1.0 since 2026-12-23, rr-recheck-gates-2); 0159 (seccomp); 0194 (the endpoint); 0056, 0102 (the grant plane); 0268 (the recipe identity, with the recipe-change audit; Resolved 2026-12-28); `owed/release-readiness/t13/02` (the mesh reconnects after a network move; open and watched, and since 2026-12-22 it does not block the release) |
| T14 | the phone app (LLM Root) and its ceremonies | this PRD, §T14 | per item | — | `owed/release-readiness/t14/`: every phone owed item filed from 2026-11-17 on, UX or not; items filed earlier keep their numbers |

### Rulings taken 2026-10-05

- **Screenless factors only.** YubiKey PIN + touch, and Windows factors
  later; the phone round-trip live channel is out of this plan.
- **Internal TestFlight first.** The repository stays private through the
  beta.
- **Bundle ids.** Keep `systems.proxenos.ProxenosRoot` for production and
  add `systems.proxenos.ProxenosRoot.beta`. The production id was never
  registered on the personal team; the subscription rehearsals ran under a
  throwaway `TestingPleaseIgnore`-style id.
  *Superseded 2026-10-26 by the operator: the App ID is
  product-name-neutral, so production is `systems.proxenos.Root` and beta
  `systems.proxenos.Root.beta`. Neither id had been registered when this
  changed (W1 had not run).*
- **The free relay tier gates the public release.**
- **YubiKeys:** the operator has several 5-series keys. PIN entry should be
  an OS prompt that is consistent and can raise a notification (§T5).
- **First public release carries** gortyn/phase-7 and gortyn/phase-8
  through gortyn/8.4 (the close milestone is gortyn/8.5, confirmed
  2026-10-12). gortyn/phase-8's entry gate amends from "the
  source-only posture ends (OV signing)" to "fleet source builds; ships in
  a tagged release only once signing exists".
- **mjolnir is up and ready.** Notes saying its proxd is not running are
  stale.
- **The home re-number** is the operator's, in a separate session; it and the
  repository scrub gate any public or external release.

### Rulings taken 2026-10-11

- **RR-Q01:** track `future/0215` and assign the voucher-root startup guard
  to R4b, a separate daemon PR alongside R4. Keep manual cache clearing in
  the cutover and rollback procedures. R4b is a scheduled track item, not
  an additional gate on W3 or release; its own Warrant and proofs apply.
- **RR-Q02:** H6 gates a build reaching testers, not R2's implementation,
  private integration, local archives or the upload. The operator answers
  App Store Connect's export-compliance questions when it asks for them, before
  any tester gets a build, and that outcome is H6's answer (rr-h6-1). The
  exemption key stays out of the project; no answer is assumed in advance. If
  the outcome is "documentation required", or the operator is unsure, no tester
  gets the build until that is resolved, and counsel is asked.
  W2's cutover checks and distribution checks may run in separate sittings.
  W3 waits for the former; all distribution proofs remain owed before BETA.
  Preview/public release can wait for the operator's release decision.
- **Team-cutover rollback:** best effort. The house devices are local and
  rebuildable. If the bundle ids collide, deleting the old personal-team app
  before the PBC install is accepted (H3's one-way path); a W3 that fails
  after that recovers forward, rebuilding and re-pairing on the new root,
  rather than restoring. Keep the rollback kits and anything else cheap to
  retain; never delete the old app to work around any other failure.
  **Restated 2026-10-29 (operator):** rollback only inside the W3 sitting
  and before the relay swap; after the swap, recovery goes forward on the
  new root, and the old app is deleted at W3's close (the re-root runbook
  §12–§13). This replaces the bullet's 'keep … anything else cheap to
  retain' for the old app and the kits (§Data inventory); 'never delete the
  old app to work around any other failure' still holds before W3's close.

### Rulings taken 2026-10-18

- 2026-10-18 (operator): W3's latest date moves from D − 3 to D − 7, so the
  certs-only fallback re-mint lands inside its 2026-11-07 owed-by (go/no-go
  D − 8: W3 starts no later than 2026-11-06).
  *(2026-10-25 note, not a ruling: these dates came from the epoch-30
  certs. The rule is D − 8 / D − 7, and §Dating holds the current dates.)*

### Defaults (stand unless the operator rules otherwise)

- **0130:** member-cert validity → 90 days, in its own reviewed commit (R4),
  before W3.
- **The beta ring's hosts:** the plan was to run the beta entitlementd as a
  second compose project on the existing entitlement host
  (`proxenos-entitlement-1`, not fsn1). The beta relay needs its OWN public
  IP: agora serves TLS only through its built-in ACME TLS-ALPN-01
  (`crates/proxenos-agora/src/config.rs:84`), so two units cannot share
  fsn1's `:443`. Default: a small
  separate relay box; the alternative is a second IP on fsn1 (R3 asks).
  As built in W2 (2026-11-10), both run on dedicated hosts in Hetzner's US
  West location instead: `proxenos-entitlement-beta-1` (compose project
  `entitlementd-beta`, a memory-only journal) and `proxenos-relay-beta-1`
  (`docs/beta/operator-runbook.md`, "As run in W2"; `future/0325`: the
  operator's 2026-11-04 ruling expects each ring on new hosts).
- **The production entitlement hostname is comp-only** through the beta. Its
  production App Store rail switches on at RELEASE (T12). *(2026-12-27: only
  when relay access is sold; the first public release does not wait for it, ADR
  0028 decision 21.)*
- **Desktop builds to testers:** the local build scripts (a `release.yml`
  dispatch can no longer sign, rr-w1-2; a `vX.Y.Z-rc.N` tag makes an
  unpublished draft, `docs/build/release.md`); updates are
  manual while no release is published (the updater endpoint is a GitHub
  release URL, `app/src-tauri/tauri.conf.json:45`,
  H13).
- **Testers:** five or fewer internal team members, onboarded by an
  operator-led ceremony. There is no GUI pairing at BETA: the app
  composer expresses only `grants: none`, and `mesh-root` ships in no
  bundle. This is a stated descope.
- **The personal Apple team and Developer ID** stay active and unrevoked
  until RELEASE. Revocation is irreversible, and older last-known-good
  `selfhost` builds are signed with it.
- **gortyn/phase-7:** PIV slot 9c; LOCAL scope only; installed allowances
  are not re-presented. *Superseded 2026-10-12 by the phase-7 PRD's Q13
  ruling (decisions 5 and 16): the default order is native-first (Touch
  ID, then the YubiKey) and ONE file-only key, `[approval].prefer_factor`,
  moves a kind to the front; it is permanent and blocks a rollback below
  `0.30.0`.*
- **T4 adds a dark scheme** (the desktop app has none today).
- **The youki / libcontainer bump** is deferred with an accepted-risk
  line. It clears one real advisory, RUSTSEC-2024-0437 (protobuf;
  libcontainer 0.7.0 takes protobuf 3.7.2). The pair's other mask,
  RUSTSEC-2024-0436 (paste), is unmaintained-only and survives the bump:
  libcontainer 0.7.0 and iroh's netwatch both stay on netlink-packet-core
  0.8 (T9, 2026-10-12; `future/0244`). *Superseded in part by
  rr-t7-03-plan-1, 2026-12-23: the pair ships at 0.7.0, which clears
  RUSTSEC-2024-0437 (`owed/release-readiness/t7/03`). iroh's netwatch 0.20.3
  is on netlink-packet-core 0.9 now, so libcontainer alone keeps
  RUSTSEC-2024-0436.*
- **0214's egress default is a separate egress file**, because curl
  already drops the in-band reason (observed). It names no host: one line
  per (host group, reason), keyed by 0093's closed vocabulary or
  `unlisted`, so sandbox-chosen text never reaches it and a flood cannot
  evict a line; it lands with or after F3's groups. The in-band reason
  (the CONNECT 403 and the `--egress-connect` line) ships too, scoped by
  0214's client matrix. The SSH notice never shares a file with egress,
  because background egress refusals would overwrite a decline.
- **Windows Hello** ships only if the H0 spike finds it signs P-256 r‖s
  over caller bytes; otherwise it moves to its own phase. Both the spike and
  YubiKey-on-Windows belong to the successor phase after gortyn/phase-8
  (§T6, wave 5), and YubiKey-on-Windows ships there regardless.

### Warrant

The coordinator, handoffs and seat-id mapping add no permanent mechanism;
they are execution procedures. R1–R3's build/ring separation
serves the internal testers without admitting beta vouchers to production;
its cheapest alternative, sharing production, fails BETA-2. R2's renewal
deduplication, F1/F2's recovery fixes and F3's egress groups serve beta users
in the states named by 0061, 0157, 0197/0071 and 0093; their kickoffs retain
those consumers and test the existing failure before adding machinery.
R4's new-root composer serves this cutover and future phone loss; manual
signed-byte construction is not an acceptable ceremony interface. It adds
no persistent old-to-new identity compatibility layer. T3 changes the
existing approval display; T9a's pin check enforces the build-input policy.
R4b adds a startup cache check for root switches with retained endpoint
keys. Released state exists at the 0.22.0 close (`8a56c747`, the recorded
byzantion/10.6b fleet flip); the released code (0.22.0–0.29.0) still seeds
the cache unchecked.
R4b verifies that release record before design. The consumers are future
re-pairs as well as this cutover. The commitment is a startup repair path,
with no new signed format, config key or identity mapping. Manual clearing
is the cheaper ceremony fix; the operator chose the guard to cover other
re-pair paths. `future/0215` records the contract and proof obligations.
R5/R6 and W1–W4 add no permanent mechanism. Each later PRD and kickoff must
answer the plan template's Warrant questions for its own additions before
designing them; a new off-thesis mechanism returns to the operator beside
the cheapest alternative.

### Data inventory — the beta ring and the cutover

Other tracks carry their own inventories in their PRDs.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Beta subscription rows | root-pub hash, `originalTransactionId`, environment Sandbox, status, rebind bookkeeping | Proxenos Root (beta) → beta entitlementd; Apple → the notification route | the `entitlement-beta-data` SQLite volume | 180 days after the paid period ends (the retention sweep; a row still marked active whose newest Apple-signed event is dated before its period end is held until the operator deletes it); the volume is destroyed ≤ 30 days after the beta ends |
| Beta comp rows | a tester's root hash, `--until` | the operator's on-box `comp` CLI | same volume | 180 days after `--until` (≤ 90 days), or `comp remove` |
| Tester ↔ root-hash mapping | a name or email beside a hash | tester → operator | the operator's notes, never the repository | Deleted within 30 days of the beta's end (`docs/beta/operator-runbook.md` A10) |
| A tester's first member list and root key, for the operator's check | the two files the phone shares at the first signing. `snapshot-<number>.bin`: one certificate per machine and one for the coordinator (endpoint id, device uuid, capability public key or none, the fixed user id `operator`, the role `member`, no routes, the date the certificate ends) and the relay set (name, address, region). It holds no ids of removed machines: the phone signs none. In the order of Part E this first list names only the relay and its coordinator, and no machine. `root-pub.sec1`: the root's public key. Public values, no secret; the names typed on the phone are not in the list | tester → operator, in the setup session | the operator's Mac | Deleted at the end of that session, also when it ends early, and no copy of what the check printed is kept (`docs/beta/operator-runbook.md` Part E step 7). The root's hash stays in the comp row and the mapping (the two rows above) |
| Beta box notification and mint logs | a `voucher minted` line per mint that names no root and no caller; each App Store notification's type, subtype and outcome, with no transaction id or row id; a `subscription bound` line per subscribe bind with its outcome only (a re-bind logs a count instead, and a refused one a count or the artifact's two signing times); retention-sweep counts; and startup lines naming the service's own bind address, issuer public key, bundle id and product ids. No root hash and no client IP: per-root identifiers left every line at `info` and above in T8.1 (`future/0189`, resolved). Measured on the beta host on 2026-11-12 for the mint, notification (TEST) and startup lines; one bind line was read at W2b on 2026-11-18 (`subscription bound`, `outcome="updated"`; rr-w2b-0061-verdicts-1); the re-bind and refused forms are from source. The service uses a client IP only for rate limiting; the beta Caddy block keeps no access log | the container log | the beta entitlement host | ≤ ~7 days: a weekly container recreate deletes it (`docs/beta/operator-runbook.md` A6b; operator ruling 2026-10-11). The `compose.beta.yaml` caps, `max-size: 10m` × `max-file: 3`, are production's and never fill at beta traffic |
| Entitlement host proxy errors | client IP and route of a request that fails at Caddy (e.g. a 502 during the weekly recreate); Caddy logs errors without any `log` directive | Caddy → journald | the beta entitlement host's journal (a dedicated host since W2), `Storage=volatile` (RAM) | ≤ ~8 days (`MaxRetentionSec=7day`, `MaxFileSec=1day`) or the next reboot (operator ruling rr-w2-plan-6, 2026-11-10; it replaces the 2026-10-11 "named, not changed" for the shared host) |
| Beta relay (agora-beta) | slots in RAM, each with its root's public key and a hash of it, and with the newest signed member list it has been given for its mesh (what a list holds: the row "A tester's first member list and root key" above); for each root whose member list it has installed, that hash with the number of the newest one, also when the slot is gone; for each machine that has told it, that machine's endpoint id, the names of the services it offers, its relay's address and the time; for each connected machine, its endpoint id, the IP address and port it connects from, and the endpoint ids to which it has sent data through the relay; per mesh, the latest end date of the passes it was shown; no events file (`events_jsonl` unset) | seats → the beta relay | RAM | Process lifetime. No events file, by the operator's 2026-11-08 relay-logging decision (DIST-3, `owed/release-readiness/t13/65`); the 2026-10-11 logrotate bound no longer applies |
| Beta relay journal | at `info`, the relay's own startup, snapshot and sweep lines (they name the relay's own endpoint id and bind addresses), and connection-failure error lines from its network library (iroh-relay). No client IP, no seat's endpoint id, no root hash: access events trace at `debug` and the journal prints only allow-listed fields (`future/0188`, resolved by T8.1), and measured on the beta relay 2026-11-12. An error line's message text is not filtered, so one could carry a client address or id. | agora's tracing → journald | the beta relay host's journal, `Storage=volatile` (RAM) | ≤ ~8 days (`MaxRetentionSec=7day`, `MaxFileSec=1day`) or the next reboot (operator ruling 2026-10-11) |
| Relay QUIC address discovery (agora on UDP 7842, the beta relay and fsn1, from the redeploy) | a prober's source IP and UDP port as the relay sees them, and the QUIC/TLS connection state; no endpoint id and no certificate (the prober presents none), though the relay could join the UDP port to a seat's relay connection by IP and timing | any prober → the relay, which returns that address to the prober | relay RAM only; not the journal, not `events.jsonl` | the connection's life: a seat keeps one connection per address family open while that relay is in its map; it ends when the seat stops, when the relay restarts, or after 35 s without traffic |
| TestFlight | tester identities, crash logs, feedback screenshots | device → Apple; Apple passes the crash logs and feedback on to us, and we use them only to fix bugs | Apple; the crash logs and feedback passed to us are kept in App Store Connect | Apple's policy; the app adds no analytics |
| New sandbox fixtures | JWS for the refund and expired lifecycles | App Store Server API → the repository | `ee/crates/proxenos-entitlementd/tests/fixtures/appstore/` | Permanent; sandbox ids only, never a key |
| Production DB archive | the throwaway rehearsal rows and the house comp row; the stopped container's log (rr-w2-plan-25) and three old compose files (copied at W2's step-7 cleanup; no ruling decided it), kept owner-only on the operator's Mac | box → the operator's archive | the operator's archive | Until RELEASE, then deleted |
| Re-root identity map and rollback kits | verified old/new seat ids and public keys; old config, certs and snapshots; any existing local secrets stay local | coordinator and operator → each seat's local kit | operator notes and access-restricted per-seat files, never the repository | Keep the kits until W3's close (rollback ends at §10), then delete them with the old app; keep the identity map and notes through W4, then delete them, retaining the redacted ceremony record |

The entitlement database is not backed up today on either ring, and the host provider's backups and snapshots stay off; `ee/crates/proxenos-entitlementd/README.md` (Retention and deletion) says how a lost host is recovered (production before the first paid release: `owed/release-readiness/t13/73`).

### Custody table — the beta ring and the cutover

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Beta issuer key: generation and use | `/srv/proxenos-beta/issuer.key` on the entitlement host; generated there, never leaves, no backup | plaintext file, 0600, uid 10001 | root on that host, which runs the beta service only |
| Beta issuer public key | the host, then `/etc/proxenos-agora-beta/` on the beta relay | public | anyone |
| agora-beta transport key | generated by `mesh-root compose-request --new agora-beta` in the operator's artifacts directory at the ceremony naming the beta relay → `/etc/proxenos-agora-beta/transport.key` (0600, user `proxenos`); the artifacts copy is shredded after placement | plaintext file | root on the beta relay host |
| PBC App Store Connect API key (beta) | downloaded once → the operator's Mac `~/.proxenos/secrets/` (0600) and `/srv/proxenos-beta/asc.p8` (0600) | plaintext file | the operator; root on the host. **The key id never appears in a committed filename** (the byzantion/10.6a transcript leaked one) |
| PBC Developer ID | CSR in the operator's login keychain → `.p12` (password) → each Mac seat's login keychain (the transport file is deleted after import) → a GitHub secret | keychain / encrypted `.p12` | the operator's sessions; CI's ephemeral keychain |
| iOS signing certificates | Xcode-managed on the operator's Mac | keychain | the operator |
| New house root; beta roots | the Secure Enclave, team-prefixed keychain group | hardware-held, non-extractable | that device, with user presence |
| Old house root | the Secure Enclave, the personal team's group | hardware-held | only a personal-team-signed install (H3); the app deleted at W3's close, the root's retirement confirmed at W4 |
| ASC key `GGX4Z26KZB` | revoked at W2; both of its homes deleted | none | nobody |
| Minisign updater key | unchanged (`tauri.conf.json:43`); not Apple-bound | secret | **not rotated** — shipped builds pin it |

### Approval surface

No signed format changes. One SIGNING_FILE constant changes (0130), and the
first epoch of the re-root is an unusual shape.

| Question | Answer |
|---|---|
| What exactly does the approver see? | The re-root's first epoch and its grant re-issue render as **all-new** rows on a fresh baseline: no removals, no tombstones. 0130 changes `not_after` in the member certs the phone signs; the membership line does not show it today (`ContentView.swift:330-333`, 0131's open item — T3 pass 1 adds it, and W3's phone build carries T3 pass 1, §W3). Grant cards already show their window (`GrantDiff.swift:507-512`). |
| Can a compromised composer change what is signed without changing what the approver sees? | No more than today: the rendered rows are computed from the signed bytes (`GrantDiff`, `MembershipDiff`, unchanged). |
| Diff or inventory? | **Inventory**, for the re-root's first epoch only. Acceptable because N is small (≤ 6 members, ~10 grants) and every member's confirmation words are checked at that member's seat before signing; the runbook says so. Every later epoch is a diff again. |
| Where does naming come from? | Petnames held on the phone, re-entered on the new root. The beta app shows "Root Beta" and a ring banner (not a SIGNING_FILE), so testers do not confuse the apps. A ceremony signed by a beta root does not verify on production seats. *Superseded 2026-11-04 by the operator: the beta shows "LLM Root Beta" (production "LLM Root"), with its purple icon, TestFlight's dot and the ring banner.* |

### Disclosure

- `docs/beta/README.md`, the tester notice (R3): a separate ring, not a
  production mesh; sandbox purchases cost nothing and access is a
  time-limited comp grant; what the beta box and relay log (the inventory
  above); TestFlight sends crash data and feedback to Apple, the desktop app
  reports nothing; the desktop app does not update itself while no release is
  published; the AppImage is not signed and comes from the
  operator directly; member certs need a ceremony every 90 days; a machine can
  stay off the mesh after its network returns, until proxd restarts
  (`future/0157`); losing the phone means re-pairing; no Windows testers; the
  ring may be reset.
- CHANGELOG fragments (`changelog.d/`): the production phone app moves to the
  company team; proxd and the approval helper are signed by the company
  Developer ID (one keychain prompt per Mac seat); 0130's validity change.
- The entitlementd README runbooks and `compose.yaml` comments.
- This PR itself changes no behaviour: **no user-visible change**.

### Evidence

- **Clause 1** (CI cannot make the claim): BETA-1, BETA-2, BETA-3,
  BETA-5 (including W2 step 7's Touch ID probe after the company
  re-signing), and F1 (0157 closes only if the scripted Wi-Fi-drop repro on
  mac-dev passes with the bound).
- **Clause 3** (the close cites proofs CI does not re-run): the bounded-
  egress mutation harness, both directions (R1) — unless its CI lane carries
  it, in which case the merge commit is the pin and no record is needed.
  The same rule applies to F2's hand-run parser/splice probes, T3's display
  splices, R4's loopback/new-root proofs and T9's refusal probes: if the close
  relies on them and CI does not replay them, their producer records them.
- **Clause 4** (no code): the re-root ceremony (W3); the W2 ring stand-up;
  W4's observed retirement and cleanup.
- **None** for claims fully expressed by CI; do not transcribe its verdict.
- Records live in `docs/prds/release-readiness/results/`, built with
  `tools/evidence` ([its README](../../../tools/evidence/README.md) is the
  contract). The first collector coordinates with the coordinator and designs
  the plumbing against the tool: the directory, registry, `SCOPES` entry and `id_pattern`, and
  each record's close-text block and binding. In scope: the local-only
  proofs above, F1's 0157 repro
  (if F1 closes 0157 before R6, it collects that record itself), W2 steps
  5 and 6 (BETA-2, BETA-3, with W2b if step 5's purchase moves there), W2
  step 7's Touch ID probe (W2 keeps its result in the window's
  transcript), W3 (BETA-5), W4, and R1's mutation harness only if its CI lane
  does not carry it.
- Collection follows the house order: push → every lane green → collect →
  commit the record → push. Each producer captures its own observations on
  that accepted head and hands off the record and limits; R6 assembles the
  remaining records and closes the gate, never reconstructs a past probe.

## The beta ring and the cutover (T1 + T2)

### Rings

A ring is `{issuer keypair, entitlementd, relay set, app build}`
([`future/0057`](../../future/0057-entitlement-deployment-rings.md)). Rings
separate structurally: a ring's voucher cannot verify on relays that never
pinned its issuer.

- **PROD** = {the current issuer key, `entitlement.proxenos.systems`, the
  production relay set (fsn1; R3 confirms whether any other relay is live),
  the production app}. (Reading note, 2026-11-04: "the current issuer key"
  is superseded by `future/0325`.)
- **BETA** = {a new issuer key at `/srv/proxenos-beta/issuer.key`;
  `entitlement.beta.proxenos.systems` (`compose.beta.yaml`, compose project
  `entitlementd-beta`, port `127.0.0.1:8651`, its own volume,
  `APPSTORE_ENV=sandbox`, the beta bundle id and product id, the beta ASC
  key trio); a beta agora on its own public IP (§Defaults) at a
  `relay.beta.proxenos.systems` hostname, whose `issuer_pubs` lists ONLY the
  beta public key and whose `root_pub` and boot snapshot come from the beta
  test mesh; the beta app}.
- **Seats reach a ring's entitlement service by runtime config:**
  `[mesh.entitlement] url` and `managed_suffixes =
  ["relay.beta.proxenos.systems"]` (disjoint from the production
  `relay.proxenos.systems`). **Relays are not runtime config:** `[mesh]
  relay_urls` is bootstrap-only (`crates/proxenos-daemon/src/config.rs:
  167-173`) — once a snapshot installs, the signed relay ceiling governs. So
  the beta test mesh reaches the beta relay through a ceremony that names it
  in its relay set. The phone is the one place the entitlement origin is a
  build constant. *2026-12-29: `proxd` has the entitlement addresses of both
  rings built in now, and `proxd join` saves or prints the one that fits the
  relays in use. What `[mesh.entitlement]` in `config.toml` sets still wins.*
- **Testers** get `comp add <hash> --until <≤ 90 days>` on the beta box.
  Sandbox purchases are evidence, and optional for testers.
- **The production hostname today runs SANDBOX with the throwaway ids** —
  it is the rehearsal ring. At W2 it becomes **comp-only**: archive and back
  up the DB; drop the `APPSTORE_*` and `ASC_*` variables and the `asc.p8`
  mount; keep the issuer key, so relay pins do not move and no relay
  restarts. (Reading note, 2026-11-04: superseded for the issuer key by
  `future/0325`, the operator's ruling of that day. Every issuer key that
  signed on an entitlementd built before #807's merge, production or beta,
  is replaced: each ring's new entitlementd runs its own `keygen`, and its
  relays pin only the new public key.)
  (Reading note, 2026-11-10: no backup is taken at W2. The operator ruled on
  2026-11-09 (rr-rust-privacy-6) that the entitlement database is not backed
  up on either ring; production's backup comes only with
  `owed/release-readiness/t13/73`. The archive of the old database stays.)
- Facts this rests on, verified at `106b22ac`: agora gives any root with a
  valid voucher its own slot in hosted mode
  (`crates/proxenos-agora/src/slots.rs:4-40`), so the re-root does not have
  to touch the relays until its last step; agora refuses to start without
  the pinned root key and a verifying boot snapshot
  (`crates/proxenos-agora/src/lib.rs:82-86`), so the beta relay needs one
  too; pin validation and the two-issuer boundary test exist
  (`lib.rs:312-336`; `access.rs:709`).

### Bundle ids, product ids, and the App-ID hazard

- **Bundle ids:** `systems.proxenos.ProxenosRoot` (production) and
  `systems.proxenos.ProxenosRoot.beta`; test targets follow.
  *Superseded 2026-10-26 (the ruling above): `systems.proxenos.Root` and
  `systems.proxenos.Root.beta`; the test targets are
  `systems.proxenos.RootTests` and `systems.proxenos.RootUITests`.*
- **App IDs never move between teams,** and Xcode's automatic signing
  registers an App ID on whichever team a device build uses. So **W1
  registers both App IDs on the PBC team before any R1 device build**, and
  R1 itself sets `DEVELOPMENT_TEAM` to the PBC team on the configurations it
  touches. Before R1 (`ef0b104e`) the committed project named the personal
  team (`ABCDE12345`) with automatic signing, which registers an explicit
  App ID only when a capability needs one (In-App Purchase, App Groups, push,
  keychain sharing); otherwise it signs with the team's wildcard profile. R1
  replaced the team with the `__PBC_TEAM_ID__` placeholder. The house app's
  builds so far are wildcard-signed:
  on 2026-10-11 thor's only provisioning profile was the personal team's
  `XC Wildcard` (`ABCDE12345.*`). So add no such capability, and create
  nothing for either id on the personal team, before the project moves to
  the PBC team. **Do not rebuild the house app before it is deleted at W3's
  close:** the certs-only fallback re-mint runs on the installed app
  (§Risks), and any tree that carries R1 (`ef0b104e`), head included, builds
  with the `__PBC_TEAM_ID__` placeholder team, which would not install over
  the personal-team app (`ios/README.md`, "Never install a build from this
  layout…"); head's production id is `systems.proxenos.Root`, and a device
  build pointed at the personal team would create it there (H1), so never
  point one there. The installed build's provisioning profile and signing
  certificate run to at least 2027-07-04 (read 2026-10-26 from mac-dev's
  surviving device builds of the house app; the M10.5.1 install's own
  product (2026-08-05, `docs/prds/byzantion/results/M10.5.1.jsonl`) is gone,
  and its profile is inferred to be the one in the 07-04 and 08-18 builds;
  assumes the certificate is not revoked). If the house app stops launching
  before W3's relay swap, STOP and the operator re-rules.
  *(Rewritten 2026-10-26: until the App ID rename this bullet allowed a
  wildcard-signed rebuild of the house app.)*
  *(Reading note, 2026-11-08: the `__PBC_TEAM_ID__` placeholder above is
  replaced by the PBC team id on beta-2, so head now builds on the PBC team,
  not the placeholder. That is still not the house app's team, so a head
  build still would not install over it; the instruction not to rebuild the
  house app and its reasons stand, and only the placeholder detail is
  stale.)*
- **Coexistence through the re-root** holds only if the installed house app's
  bundle id differs from the new production id. W1 reads the installed app's
  id (Xcode ▸ Devices) and records it. The house app's builds carry
  `systems.proxenos.ProxenosRoot`, which differs from the production id
  `systems.proxenos.Root` (2026-10-26), so the old and new apps install side
  by side. Only if W1 finds an installed app already on
  `systems.proxenos.Root` is the old app deleted before the new one installs,
  and that is treated as one-way (H3).
- **Product ids are unique per account and never reusable.** The licensing
  S1 ruling set the relay subscription at $9.99 a year and retired the
  monthly plan, so only the yearly ids are claimed: production
  `systems.proxenos.relay.yearly`, beta `systems.proxenos.beta.relay.yearly`.
  The monthly id is removed from `Subscription.swift:34-36`,
  `Proxenos.storekit` and `compose.yaml:96`, and is never registered.

### Builds and the bounded-egress check

- **A third Xcode configuration, `Beta`** (a copy of Release), at project
  and target level, with `PRODUCT_BUNDLE_IDENTIFIER` set to the beta id,
  `SWIFT_ACTIVE_COMPILATION_CONDITIONS = PROXENOS_RING_BETA`, display name
  "Root Beta" and an `AppIconBeta` set. Shared schemes `ProxenosRoot` and
  `ProxenosRoot Beta` are committed; none are shared today, so a fresh clone
  cannot reproduce an archive.
  *Superseded 2026-11-04 by the operator: the display name is "LLM Root" in
  Debug and Release and "LLM Root Beta" in Beta.*
- **The origin and the product ids are injected at compile time:** one
  `#if PROXENOS_RING_BETA … #else … #endif` block around the single
  `static let defaultBaseURL` (`EntitlementClient.swift:31`), and the same
  for the product ids in `Subscription.swift`. Neither file is a
  SIGNING_FILE. An Info.plist key read through `Bundle.main` was rejected: it
  turns the origin into a runtime value and moves the literal out of the one
  network-bearing file.
- **Check 4 of `ios/tools/assert-bounded-egress.sh` is rewritten** (it
  starts at `:213`): pinned `ORIGINS_PROD` and `ORIGINS_BETA`; exactly one
  `#if/#else/#endif` block with one declaration in each arm and none outside
  it; the set of `https://` literals is exactly {production, beta}, each in
  its arm; no `var baseURL`; no other compilation condition and no
  `Bundle.main`, `infoDictionary`, `ProcessInfo` or `UserDefaults` in the
  file; in the pbxproj, `PROXENOS_RING_BETA` appears only in the app
  target's Beta configuration, which carries the beta id, and Release
  carries the production id and no flag. **New check 5:** the product ids
  in each arm equal pinned lists that match the compose files.
- **The mutation harness** `ios/tools/test-assert-bounded-egress.sh` passes
  on the clean tree and must FAIL on each of: M1 a third literal · M2
  `static var` · M3 a declaration outside the `#if` · M4 an `#if DEBUG` arm
  with another origin · M5 the flag on Release · M6 the Beta configuration
  carrying the production id · M7 the arms swapped · M8 a `Bundle.main`
  read · M9 a beta product id in the `#else` arm. This is the P23 rule: an
  edit to the check is proven to still fail on an injected violation, exit
  codes both directions in the commit body.
- **A cheap Linux CI lane** was planned to run only checks 4 and 5 and the
  harness, on fixture trees, because check 3 diffs the SIGNING_FILES against
  `git merge-base HEAD main` and would read FAIL forever on a shallow
  checkout or on a branch carrying 0130. As built (2026-10-29,
  owed/release-readiness/t9/23), CI's `agent-hooks` job runs the whole script
  on the real tree, against the event's own base with full history. The one
  expected FAIL passes through the script's `APPROVED_CHANGES`. Sub-PRs into
  `release-readiness/beta-2` run the script with that branch as its base
  (the base ref is the script's first argument, default `main`).
  The beta → main merge carries ONE enumerated expected-FAIL list: 0130's
  constant. T3's reviewed copy is not on it: T3 lands on `main` first and
  reaches the beta branch through its merge of `main` (§W3), so it sits in
  the merge base and never shows in check 3 on the beta → main merge.
  (CI runs the phone's unit tests in `ci.yml`'s `ios` job since 2026-10-08,
  #545; R1's mutation-harness lane goes beside that job.)

### The attended windows

**OP** = the operator; **AGENT** = a session. ⚠ marks an irreversible step.
Dispatch is by the prerequisites in §Session plan. Durations are estimates;
the cert deadline is the live constraint, read again before W3.

**W1 — the Apple portal (~90 min, earliest available attended window).** Appendix A is the
checklist. In order: confirm the PBC membership is Active and record its
Team ID (`T_PBC`) · ⚠ the Paid Applications agreement plus tax and banking
(the clock starts here; it gates the purchase evidence, not the re-root) ·
⚠ register BOTH App IDs on the PBC team, with In-App Purchase, before any
device build · ⚠ the app records "Proxenos Root" and "Proxenos Root Beta"
(*superseded 2026-11-04 by the operator: "LLM Root" and "LLM Root Beta"*) ·
⚠ the subscription groups and the yearly products · the App Store Connect
API key `entitlementd-beta` (key id never in a committed filename) · the PBC
Developer ID `.p12` and a `notarytool` profile · the internal tester group ·
all nine `release.yml` secrets (`release.yml:20-31`, including
`TAURI_SIGNING_PRIVATE_KEY` and its password) · check Actions minutes, then
the first real `release.yml` dispatch from a branch (artifacts only — the
upload is tag-gated) or the local fallback · read the installed house app's
bundle id. The DSA trader declaration is optional now and required at T12.
*(2026-11-06: the nine secrets are now `desktop-release` environment secrets, and
the dispatch is gone (rr-w1-2); see `docs/build/release.md`.)*

**W2 — the beta ring, the Mac seats, the rehearsal (~2.5 h,
after W1 and R1–R4 are integrated and green on the beta branch).**
The coordinator records two results. **Cutover readiness** requires steps
1, 2, 4, 7 and 8, plus step 5's comp-backed voucher/admission and production
refusal proof. Use a development-signed beta app and scratch root for the
rehearsal if TestFlight is pending. Only this result gates W3.
**Distribution readiness** requires step 3, step 5's actual purchase and
step 6's refund/expiry result. H6 is answered when App Store Connect asks,
after the upload and before any tester gets a build; Paid Apps must be Active
for purchases.
Defer these checks to **W2b**, a separately scheduled attended follow-up,
when either prerequisite is pending. Record each missing proof NOT PROVEN;
all remain owed before BETA. A failed cutover check still blocks W3.

1. OP: the beta relay's host (its own public IP); DNS for `entitlement.beta`
   and the beta relay; the Caddy vhost.
   OP + AGENT: `keygen` on the host, `chown 10001`, install `asc.p8`,
   `docker compose -p entitlementd-beta -f compose.beta.yaml up -d`,
   `/healthz`, no `asc_key_rejected` in the log.
2. OP: the sandbox notification URL on the beta app record. AGENT: the
   `test-notification` round trip.
3. OP: install the beta app from Xcode (development-signed), create a
   scratch root, then upload the first archive and, once H6 is answered for
   it, install it from TestFlight on top. If deferred to W2b, preserve a
   development-signed scratch root for that comparison, or recreate one
   before the later upload. Keep it separate from the house root.
   AGENT records whether the root survives (H2). This is operator-only;
   tester onboarding waits for all of Gate BETA, including W3.
4. **The re-root dress rehearsal runs on the iPad test mesh**
   ([`tools/fleet/test-mesh.md`](../../../tools/fleet/test-mesh.md):
   frigg, fulla and saga under a throwaway root), whose ceremony names the
   beta relay in its relay set. Not a second proxd on odin-dev: `selfhost`
   hard-codes the `systems.proxenos.dogfood` label and the
   `proxenos-dogfood.service` unit (`tools/selfhost/selfhost:86,95`), and
   the IPC listener removes and rebinds a socket on `AddrInUse`
   (`crates/proxenos-ipc/src/listener.rs:423-433`), so a second instance
   would hijack the live seat. The rehearsal exercises R4's new-root composer
   path and the two-signing re-root. This answers `future/0067`, but for an
   older program version on a seat and the relay's rollback.
5. OP + AGENT: purchase → active beta row → voucher 200 under the beta
   `issuer_key_id` → agora-beta admits; the same voucher against production
   fsn1 is refused. If H6 or Paid Apps is pending, `comp add` the test root
   to prove the voucher → relay half and production refusal now; the actual
   purchase remains owed at W2b. The purchase-only follow-up takes about
   20 minutes; allow more time if upload/H2 or refund probes are also owed.
6. OP + AGENT: after the distribution prerequisites, the refund probe
   (H5), at W2b if deferred. Stop the beta box → buy (the bind
   fails; the transaction stays unfinished) → request a refund → start the
   box → relaunch → expect `403 subscription_not_live`. If the sandbox cannot
   refund: cancel, let it lapse, first-bind — the same `confirm_live` path —
   and record the refund arm NOT PROVEN. Capture the JWS as new fixtures
   (sandbox history is kept 30 days).
7. The Mac seats. OP imports the PBC `.p12` into each Mac seat's login
   keychain. AGENT builds `proxenos-approval` with the PBC identity,
   `--identifier proxenos-approval` UNCHANGED (changing it changes the
   domain-state hash), runs a throwaway `enroll` and a `sign` probe against
   the EXISTING enrollment, records `ready` or `key_invalidated`, and keeps
   the old enrollment files. At that seat's console, stop the managed proxd
   with `tools/selfhost/selfhost stop` — the LaunchAgent is `KeepAlive`, so
   a bare kill or `launchctl stop` leaves it able to relaunch and race the
   foreground process for the state lock; the second daemon refuses before
   binding IPC (`main.rs:239,1536`, `proxenos-store/src/lib.rs:221`) — and
   confirm it is gone (`launchctl print` of the agent fails; no proxd holds
   that state dir); launch the company-signed proxd in the foreground
   using the intended seat's state and runtime directories. OP clicks
   "Always Allow" — never under `selfhost update`, whose 120 s health wait
   rolls back while the prompt is open. Stop the foreground process and
   confirm it exited before handing the seat back to the service. A second
   state directory does not make sharing a runtime socket safe (§W2 step 4).
   Then
   `PROXD_SIGN_ID="Developer ID Application: Proxenos Systems PBC (<T_PBC>)"
   selfhost update` → healthy. If `update` aborts before the swap (its
   smoke test failed), the agent is still unloaded: `selfhost start`
   reloads the unchanged `current`; confirm `launchctl print` succeeds
   before leaving the seat.
8. OP + AGENT: the production box → comp-only (§Rings); the house voucher
   still answers 200. Then ⚠ OP revokes `GGX4Z26KZB` and deletes both of its
   homes.

**W3 — the house re-root (planned as ~3 h in one sitting; as run, two sittings on 2026-11-13
and 2026-11-14; starts by D − 8 ≈ 2026-11-13,
the re-mint's owed-by is D − 7 ≈ 2026-11-14).**
Requires W2's recorded cutover-readiness PASS; its deferred distribution
checks do not gate this private ceremony. The house phone runs a
development-signed build of the production app under the PBC team. Install
no TestFlight or App Store build over it until that exact move (production
app id, development-signed to TestFlight) keeps a scratch root on a spare
device; W2's H2 measures the beta app id only. If the move loses the root,
the house phone stays development-signed, and leaving it later is another
W3-shaped root switch for every seat.
R4 inventories every running seat and every reference to its identity:
SSH aliases and host pins, daemon forwarding flags/env/config, recipes,
grant bindings and seat-scoped capabilities. A fresh root allocates **new
seat UUIDs** even when endpoint/SSH keys are retained. Inventory the old ids
and public keys now; complete the old→new map after signing the new genesis,
from verified snapshots and preserved public keys, never petnames alone.
Prepare each seat's config/reference edits and rollback kit
(old `root_pub`, snapshot, cert, signed grant set, config, enrollment files
and affected local references). Preserve the old grant-set bytes and their
resolved `[grants].set_path`, including an override outside `state/mesh`;
restore that set with the old root artifacts before restarting on rollback.
The kit also keeps the seat's cached relay voucher
(`<state_dir>/mesh/voucher.b64`), and the root switch CLEARS it. A proxd
without R4b's guard (`future/0215`) presents that file unchecked at boot,
and agora seats a relay connection in the slot of the voucher's root, so,
with the entitlement service unreachable, such a seat was admitted in the
old root's slot. R4b withholds another root's voucher and removes it.
Measured on loopback after R4b (R4's rehearsal, step 8, re-run 2026-11-06,
`owed/release-readiness/t1/03`, `results/transcripts/T1-03/`): with the
entitlement service unreachable, a seat restarted on the new root with the
old voucher was denied `missing voucher` and admitted in neither slot (8a);
with the new root comp'd and the service reachable, it withheld the old
voucher again and was admitted in the new root's slot (8b). Before R4b
(`future/0215`; not re-measured on this branch): in R4's rehearsal, with
the entitlement service unreachable, a seat restarted on the new root with
the old voucher was admitted in the old root's slot (8a); with the new root
comp'd and the service reachable, the boot refresh minted the new-root
voucher before the relay connected and the seat was admitted in the new
root's slot (8b), an outcome that raced the refresh, not a rule; and in
R4b's own repro, once a seat was admitted on the old voucher, a new-root
voucher installed directly (`RelayAuthClient::set`) did not move it within
20 s. Whether a slower refresh leaves a seat in the old root's slot was not
measured. The clear stays for older binaries and rollback.
Keep existing local secrets on that seat. Verify console
access and offline copies on Thor, Odin and Mjolnir before moving any seat.
OP installs the PBC production app, built from a pushed, CI-green
`release-readiness/beta-2` head the record pins, taken after that branch
merges `main` with T3 pass 1 in, so the phone signs 0130's 90-day certs and
the membership line shows their `not_after` (the operator's ruling,
2026-10-09; W3 waits for that merge); beside the old app if the ids differ.
New root; its words and hash recorded. AGENT on the production box:
`comp add <new_hash> --until never` BEFORE any seat moves. **Signing 1:** OP
composes the genesis epoch (R4's new-root path) for every running member,
**mjolnir included**; the phone approves after the words are checked at each
seat. **Signing 2:** the first grant set under the new root, new grant ids: the
re-issued standing grants (K_U, and gortyn/phase-8's records (a) and (b),
first signed 2026-10-15), and gortyn/7.5's YubiKey allowances if they are
still needed (§The re-root). Verify **both signed artifacts offline before installing either
on an enforced seat**; the grant subjects and targets use the new ids.
Seat-by-seat at the console, mac-dev first: stop with the service manager's
verb (`tools/selfhost/selfhost stop` on the selfhost seats; on mjolnir the
task stop, then a kill of the seat's runner (the `powershell.exe` running
its `run-seat.ps1`, which the task stop does not end; measured,
`owed/release-readiness/t1/02`), then of the seat's own `proxd.exe` (under
its `bin\`; never a host-wide kill by name, the re-root runbook §3) — a
leftover holds the state lock and the old root in memory; never a bare
kill of a selfhost
seat — the `KeepAlive` agent would relaunch mid-swap, boot with the OLD
cached voucher, and `selfhost start` would answer "already running"),
confirm nothing holds the state dir → install the new root,
snapshot, cert and grant set → clear the cached voucher → update mapped
file/config references → start with the same verb (on mjolnir, then
confirm one runner with one proxd) → reissue mapped
capabilities and update recipes through the supported
owner-session RPCs (these require the running daemon). Validate the local
install and voucher admission before moving to the next seat; fsn1 creates
a slot from the voucher while its configured slot is still the old root. Validate mesh SSH,
agent forwarding and standing-grant sandbox use as their peer endpoints
join the new root, completing all paths before the final relay swap.
Preserve SSH keys where intended, verify pins under the new
aliases, and retain audit history unchanged. Re-enroll Touch ID only if W2
read `key_invalidated`. The production relay swaps `root_pub` and its boot
snapshot LAST, after the B4-shaped validation passes on every seat.

After successful end-to-end W3 validation, **stop old-root voucher minting**:
remove its production comp row and verify no other active entitlement can
mint for it (a `/v1/voucher` request carrying the old root's SEC1 key
answers 404 `unknown_root` or 403 `subscription_inactive`, never 200).
Record a conservative last-possible-mint cutoff that includes
requests already in flight, the actual voucher horizon and the live relay
grace/sweep settings. Rollback is allowed only inside the sitting and before
the relay swap; after the swap, a failure is fixed forward on the new root
(operator, 2026-10-29). Delete the old personal-team app and each seat's
kit at W3's close, after the mint cutoff. R5 may merge after W3.
**Fallback:** if W3 cannot start by D − 8, for any reason (for example W1 or
W2 cutover readiness not done, where W2 needs R1–R4, or T3 pass 1 not merged
into the beta branch), a same-root certs-only re-mint with the old app, and
W3 moves to the next cycle. A W3 that fails before the relay swap rolls back
(§Risks) and then takes the same re-mint, unless the old app was deleted
(H3), in which case the re-mint cannot be relied on and recovery goes
forward on the new root (the team-cutover rollback ruling).

**W4 — cleanup (~30 min, after the recorded retirement horizon).** An
active comp row can mint another seven-day voucher on every request;
waiting eight days from the ceremony while leaving that row active is not
retirement. W3 stops minting. W4 waits past the last possible voucher expiry
**plus the live relay's connection grace and a completed sweep**, and
confirms no old-root admission/connection survives. The current defaults
are seven days of voucher validity and one day of relay grace; these are
inputs to verify, not a fixed appointment. Only then retire the identity
map and notes (the old app and the kits went at W3's close). The personal
Developer ID stays unrevoked until RELEASE.

### Sessions for T1 + T2

Each session ≤ 4 commits; kickoffs in `.claude/kickoff-rr-<id>.md`.

| Session | Commits | Why the cut is here |
|---|---|---|
| **R1 ios-ring** | the Beta configuration, schemes and PBC team · the `#if` origin and product ids (monthly removed) · checks 4 and 5 · the mutation harness and its CI lane | One reviewable egress change |
| **R2 ios-store** | Packaging and renewal handling below | Upload tooling |
| **R3 ring-kit** | `compose.beta.yaml` and the README runbook · the agora-beta unit template and runbook · the tester notice `docs/beta/README.md` and a seat snippet | Operator-runnable W2 |
| **R4 reroot** | the re-root runbook (B4-shaped, two signings) · the new-root composer path (a genesis epoch the fresh phone can sign, then a first grant set with new grant ids) and a loopback rehearsal · **0130 → 90 days, its own commit** (a SIGNING_FILE: the body carries check 3's FAIL line) · per-seat kit scripts | Ready before W2's rehearsal |
| **F1 0157** | a time bound on the coordinator dial + a scripted Wi-Fi-drop repro on mac-dev | 0157's cause is unknown: it closes only if the repro passes with the bound |
| **F2 app session** | 0197 (dead daemon session after a proxd restart) and 0071 (auto-refresh "Off" on a fresh install) | Independent; F2 owns the behaviour, T4 restyles later |
| **F3 0093** | named egress host groups + a curated default set | Needs the operator's ruling on the default set first |
| **R5 cutover** | the `selfhost:112` signing default; docs; CHANGELOG fragments | Merges after W3 |
| **R6 evidence** | assemble producer records, collect remaining proofs and write close texts (coordinate the results registry with the first collector) | Gate audit after W3; retirement close after W4 |

R2 owns `PrivacyInfo.xcprivacy`,
brand-color AppIcon/AppIconBeta placeholders until operator art arrives
(*2026-11-04: the operator's art is the symbolon mark, blue and purple,
drawn by `ios/tools/make-app-icons.py`*),
archive/export and build-number scripting, and 0061: bind only the newest
unfinished transaction per originalTransactionId and finish the rest.
H6 gates a build reaching testers, not merging this implementation.
`ITSAppUsesNonExemptEncryption` stays out of the project: the operator answers
App Store Connect's export-compliance questions when it asks for them, before
any tester gets a build, and the outcome is H6's answer (rr-h6-1). The
uploading session records each answer and the outcome; "documentation required"
holds the build from every tester until that is resolved, and returns to the
arbiter.

**R4b voucher guard** owns `future/0215`, a separate READY PR to main from
its own worktree, alongside R4. Reuse token decoding, cache removal and
refresh; reject a root mismatch before the first bind. The guard does not
replace manual clearing in W2/W3 or their rollback paths. The coordinator
imports its accepted main head into beta before building any ceremony daemon
that claims the guard. The R4b kickoff owns its Warrant and regression proof.

R1 → R2 run in series (the same files). R1's simulator work, R3 and R4 can
start independently; §Session plan names their integration prerequisites.

## T3 — ux-phone (Proxenos Root)

**Pass 1, before the beta (M, one builder plus an operator wording
window).** `GrantDiff.swift` and `CeremonyEngine.swift` are SIGNING_FILES
(`ios/tools/assert-bounded-egress.sh:44-58`), so the copy edits land in
their OWN reviewed commit with check 3's FAIL line in the body, and the
wording is re-voiced by the operator from mockups first (the gortyn/6.3
wording-session pattern). Scope:
- collapse the restore-reconciliation and recovered-baseline paragraphs
  (`ContentView.swift:176-186, 227-241`; the duplicate in
  `CeremonyEngine.swift:740-748`) into a three-state baseline-health glyph
  and one line;
- the intro (`ContentView.swift:32-37`); the triple "only an all-new
  request…";
- section headers → icon + count (`GrantDiff.swift:860-877`);
- `SubscriptionView`'s four text blocks → a three-way path graphic
  (Proxenos relay / own relay / LAN-only) and one line;
- one alert style with an icon and code header for the ~2,000 words of
  `LocalizedError` copy, spread over eight files of which four are
  SIGNING_FILES (`Baseline`, `CeremonyEngine`, `CeremonyRequest`,
  `SecureEnclaveSigner`): pass 1 restyles the alert and leaves those
  message bodies alone;
- `not_after` on the membership line (`ContentView.swift:330-333`, not a
  SIGNING_FILE; 0131's open item — grant cards already show their window);
- no layout shift: every banner keeps one reserved height.

T3 lands before gortyn/phase-7's phone-copy commit and does not touch the
`FACTOR-COPY-REVIEWED` marker or the allowance row's ruled words.

**Pass 2, after the beta (in [the UX PRD](ux.md) §T3 pass 2):** 0062's
built-in baseline safety copy (a provider decision), 0173's dead-key
recovery path; both are after 1.0 since 2026-12-23 (rr-recheck-gates-2).
0068's ceremony-half symbolon moved to a later branding pass
(the operator's W-C ruling, 2026-10-12): neither pass 2 nor T4 cuts its
label or vectors.

## T4 — ux-desktop (the Tauri app)

Its first session writes the UX PRD ([`ux.md`](ux.md), opened 2026-10-12)
from this section and the planning inventory, with mockups the operator
rules. Scope, three builders (system → panes ∥ relay, morning ruling of
2026-10-13; the UX PRD and its final DRAFT frames govern the build):
- **The system.** One ≤ 12-word lede per pane plus an (i) opening an About
  sheet; a small
  SVG icon set under `app/src/lib/icons/` (there is none today); the 85 raw
  hex/rgba values (25 in `app.css`, 60 in panes; measured 2026-10-12) →
  tokens in `app/src/app.css`; a dark scheme; ONE tier
  vocabulary, "virtualized" and "container" (`SANDBOX_KIND_LABELS` says
  micro-VM / AVF VM / HCS VM; the Recipes pane says VM-private); one noun for
  a machine ("seat").
- **The panes.** Grants: a five-row, three-posture matrix and a
  factor-neutral allowance badge. Recipes: one workspace picker and an
  app-supplied harness home; 0141 and 0142 together. Fleet
  (panes): 0065 display names; the key-binding words and a consumer of
  `rotation_pending` (0068's seat-half symbolon moved to a later branding
  pass, ruled 2026-10-12). Fleet (relay, its own session): the
  relay-selection workflow (the UX PRD's E). System also owns Onboarding's
  four-step rail, Settings switches (F2 owns the 0071 and 0197 behaviour)
  and Routing's candidate funnel.
- 0045 (live relay-selection reload) stays Open; no daemon change in T4.

## T5 — factor-xplat → gortyn/phase-7

Its PRD is written at S0 (kickoff `.claude/kickoff-rr-phase7-prd.md`) and
reviewed to CLEAR before any build. Fixed points from the planning design,
verified at `106b22ac`:
- **PIV, not FIDO2.** Slot 9c P-256; the helper pre-hashes the request,
  converts DER to low-S r‖s, and `FactorPublicKey::verify` is unchanged. FIDO2
  signs authenticator data plus a client-data hash, which needs a new
  operation kind and verify path, and Windows blocks raw CTAP for
  non-administrators.
- **Append-only vocabulary:** `yubikey_piv`; `pin_touch` (PIN ALWAYS and
  touch ALWAYS — CACHED touch refused at enroll); six failure values
  (`token_absent`, `token_busy`, `smartcard_unavailable`, `pin_required`,
  `pin_wrong`, `pin_blocked`) under the existing `approval_failed` reason. No
  new reason, audit kind (the total stays 60) or wire tag. Two existing pins
  treat `yubikey_piv` and format 2 as unknown and FLIP
  (`crates/proxenos-grants/tests/integration/approval_table.rs:382-389`;
  `crates/proxenos-daemon/src/approval/enrollment_tests.rs:219-225`).
  Nothing is appended before the gortyn/7.0 spike's GO.
- **PIN entry is the OS prompt** (operator, 2026-10-05). macOS: the Swift
  `proxenos-approval` helper reaches the PIV key through CryptoTokenKit's
  built-in PIV token, and macOS shows its own smart-card PIN dialog; one Mac
  helper. Windows (the gortyn/phase-8 successor): the inbox minidriver and
  the Microsoft Smart Card Key Storage Provider show the Windows PIN prompt.
  Linux desktops: a `notify-send` banner and the OpenSSH askpass convention
  (`ssh-askpass` / `ksshaskpass` / the GNOME prompter, then GnuPG pinentry).
  Headless Linux seats only: a foreground `unlock` terminal session that
  holds the PIN in RAM. The PIN never reaches proxd and never touches disk.
  *Superseded 2026-10-12 by gortyn/phase-7 decision 15: no headless
  `unlock` session and no headless mode — human-in-the-loop is a person at
  the seat; a seat with no prompt in reach refuses `pin_required` before
  `ready`, nothing spent.*
- **When the PIN is asked, and what a wrong one costs — for the gortyn/phase-7
  PRD to settle.** The helper protocol answers `ready` BEFORE proxd sends the
  request and the sheet text (`crates/proxenos-daemon/src/approval/
  runner.rs:7-17`), and the macOS smart-card PIN dialog appears inside the
  signing call, i.e. after `ready`. So a PIN entered at the OS prompt is
  entered with the request in view, and a wrong one is an answered ask:
  `pin_wrong` → `approval_failed`, and the use is spent, as gortyn/phase-6
  spends every admitted ask that reaches the human (a failed Touch ID match
  included). Before `ready`, nothing is spent: the readiness checks (token
  present, the slot key unchanged, PIN retries above zero, and on headless
  seats a running `unlock` session) refuse with their own failure values.
  The planning design's "verify the PIN before `ready` so a wrong PIN spends
  nothing" holds only for the headless `unlock` path; it does not survive
  the OS-prompt ruling, and the PRD states the trade explicitly.
  *Superseded 2026-10-12 by gortyn/phase-7 decision 15: the readiness
  check is "a prompt the human can SEE" — a prompt program resolves AND a
  live, unlocked, seat-bound graphical session (phase-7 decision 6:
  `session_locked` when locked, else `pin_required`), checked before
  `ready`; there is no `unlock` session, so no path verifies the PIN
  before `ready`.*
- **Helpers by kind,** beside the resolved proxd, never from `PATH`, an
  environment variable or a flag. On macOS the YubiKey rides the existing
  Swift `proxenos-approval` helper (no second Mac binary, per the ruling);
  the planning design's macOS packaging of `proxenos-factor` is withdrawn.
  A new crate and binary `proxenos-factor`
  serves Linux (and Windows later). New dependencies to flag: `pcsc` and
  `pcsc-sys` (MIT), plus `libpcsclite-dev` on Linux build images. No new
  `unsafe`.
- **Enrollment format 2** for non-Mac kinds; format 1 stays Mac-only; an
  older daemon refuses format 2 and keeps Touch ID working.
- **Selection:** YubiKey, then Touch ID, then file-name order; fallback only
  before `ready`; one deadline and one sheet permit across tries.
  *Superseded 2026-10-12 by phase-7 decisions 5 and 16: native-first
  (`macos_secure_enclave`, then `yubikey_piv`, then file-name order), with
  `[approval].prefer_factor` moving one kind to the front; the fallback,
  deadline and permit rules stand.*
- **LOCAL scope only.** Fleet scope needs `phone_signed` registration and
  re-presenting peer-bound records; it is a later decision.
- **ADR 0034** went Accepted as-built at the gortyn/phase-6 close (ratified
  2026-10-07) and takes ONE amendment at the gortyn/phase-7 close.
- **Spike gates G1–G11** (the PRD carries them): no-wire-change sign/verify,
  touch-timeout re-issue, pcscd access from a `systemctl --user` proxd,
  macOS coexistence with the PIV token, attestation on the operator's
  firmware, two keys, readiness latency, high/low-S, the macOS PIN dialog
  from a LaunchAgent-spawned helper with the built-in display off (and
  whether ALWAYS prompts per operation or per insertion), Linux askpass
  discovery, Windows KSP ECDSA over a caller digest.
- A code-complete security review is the ship gate before the live
  milestone.

## T6 — windows-parity → gortyn/phase-8

Its PRD is written at S0 (kickoff `.claude/kickoff-rr-phase8-prd.md`).
**gortyn/phase-8 is gortyn/8.0–8.4, closed by gortyn/8.5** (the code-complete
security review of 8.1–8.4, the real-fleet leg, the minor bump; confirmed
2026-10-12, its [PRD](../gortyn/phase-8-windows-fleet-ssh.md)) — a phase
moves `main` once, so the work after the first public release is a named
successor phase, numbered when it is planned. The first public release
carries:
- **gortyn/8.0** mjolnir: `cargo-nextest`, an interactive-session launch, the
  OpenSSH agent service; fold 0082 (a second local account is refused) and
  0154 (does `Instant` count sleep). (0132 is resolved by #541; its rebind of
  the pre-R39 owner was declined 2026-10-07.)
- **gortyn/8.1** the named-pipe upstream agent client
  (`\\.\pipe\openssh-ssh-agent`).
- **gortyn/8.2** serve `proxenos/agent/1` on Windows — the gortyn README's
  "smallest first step", the key-holding seat.
- **gortyn/8.3** the host named-pipe door and `proxenos-ssh enable
  --identity-agent` on Windows.
- **gortyn/8.4** the :22 carve-out: Windows host-key and known_hosts defaults, a
  loopback-sshd runbook, the exposure scanner.
- **gortyn/8.5** the close: the security review of 8.1–8.4, L3 on the real
  fleet (mjolnir's records: none REQUIRED at W3, ruled 2026-10-12; Q6b
  ruled the same day — they ride W3's signing 2 if gortyn/8.0 has produced
  mjolnir's key before the manifest freeze, else a dedicated small grant
  signing within a week of 8.2 + 8.4 landing — never the December standing
  renewal, which would push REL-7), the minor bump. *(2026-10-21, Q6b
  re-ruled, operator paraphrase: separate ceremonies are fine when W3's
  signing can't be shared because the PBC team isn't in place yet, so
  gortyn/phase-8's records take a dedicated small signing. Records (a) and (b) rode
  the 2026-10-15 signing at epoch 30 / grant seq 12; record (c), with the
  admission its L3 leg needs, rode the 2026-10-22 signing at epoch 31 / grant
  seq 13, shared with gortyn/7.5's allowances (`docs/prds/gortyn/results/M8-fleet-ops.md`).)*
- **The successor phase, after the first release** (the original design's
  "8.5–8.7", now the unnumbered successor phase): the HCS agent door (HvSocket on the guest's port
  52007; fold 0090), lifting the `.mesh` refusal, and Windows factors (YubiKey
  through the Smart Card KSP; Windows Hello only after an H0 spike), each
  with its own security review.
- saga is the Windows CI lane; mjolnir is the live seat, remotely drivable
  for everything but the factor touches.

## T7 — linux-parity

Batches, one builder session each, run on odin-dev or frigg (a macOS gate
false-passes the privileged sandbox tests):
- **(a) exit paths:** 0086, 0118 (+0087; 0155 from Gate RELEASE).
- **(b) guest init:** 0192 + 0195, 0182 (Firecracker exec capabilities),
  0181 (swap is not capped).
- **(c) legibility:** 0185 + 0187 (the micro-VM tier's prerequisite and
  env-literal refusals).
- **(d) rootless operationalization** (Gate RELEASE, M): daemon-startup and
  `proxenos-doctor` mode reporting with the degraded-host warn / ack /
  fallback; a privilege audit; system-unit and root-fallback docs (the Linux
  unit is already `systemd --user`).
- **(e) the shared-rootfs metadata gap** (Gate RELEASE): 0277, rootless
  sandboxes share one base image whose metadata any of them can change (filed
  by T7d; T7e dispatched 2026-10-17, outside the wave table below). Built by
  T7e (2026-10-18): a rootless sandbox's rootfs becomes a read-only mount.
- **0278** (Gate RELEASE): an AppArmor profile granting proxd `userns` on
  Ubuntu 24.04+ (filed by T7d), built by T7h (2026-10-21).
- 0007, 0012 and 0003 ride the next guest-image or kernel bump only. 0009
  stays open (the BIOS C-state arm is accepted); 0052 stays a limitation
  unless a privileged lane appears.

## T8 — the free relay tier

Ratify the ADR 0028 amendment (#485; an operator session) → its PRD session
(future/0190 §13's questions: the FREE tier value is a stop-and-ask; the
proof-of-possession proposals; the logging widening) → 0188 and 0189 first
(they block the RAM-only claim) → the build: stateless free relay boxes and
per-box budgets, with no device gate in the test period (ADR 0028 decision
17; the gate is staged in the T8 PRD's D3) *(settled 2026-12-27: no gate, ADR
0028 decision 21)*. **RT2-03 landed in its FIRST build session (T8.1, #666,
2026-10-16):** in the code, what a subscription buys is now read from a
`(rail, plan)` table (`redemption_tier`,
`ee/crates/proxenos-entitlementd/src/store.rs`). Before, the voucher route
minted PAID for any active row. Not a beta gate; a RELEASE gate (ruled).

**The T8 PRD:** [`t8-free-relay-tier.md`](t8-free-relay-tier.md) (PLANNED
2026-10-15, after the ADR 0028 amendment was ratified in #653). It holds the
test-period build (T8.1–T8.10), the named decisions (D1–D8, with the gate
staged in D3), the abuse catalog, observability, and the session plan.

## T9 — release-engineering

Batches; each one builder session unless marked:
- **T9a — action pins** (S, earliest dispatch, first into `.github/workflows/`): SHA-pin the
  63 tag-pinned `uses:` (135 total, counted 2026-10-09; re-count at the
  session) plus a check that refuses an unpinned one, with no exemption:
  `claude-code-review.yml`'s two are already SHA-pinned (#533). Bumping the
  claude-code-action pin requires `tools/review/probe-permissions.py` to
  pass against the new pin. This is an independent PR; its pin/refusal check
  must land before R1 adds its lane. Never edit `claude-code-review.yml`
  inside a PR you want reviewed.
- **T9b — CI tooling** (a separate session after T9a): `cargo-sbom` in the
  bundle jobs; an MSRV 1.91 job; clippy on the iroh-mesh spike step or a
  recorded decision that `check` suffices; a `cargo-semver-checks` lane on
  `proxenos-credentials`. Coordinate workflow edits with R1, but none of
  these gates is a prerequisite for R1's mutation lane.
- **Daemon hygiene** (M, wave 4, last into the daemon's `main.rs`): the
  memory-backend gate. `selfhost` smoke-tests the release proxd with
  `--backend memory` (`tools/selfhost/selfhost:1187-1190`, called from
  install and update), so the smoke step is redesigned FIRST or every seat
  update aborts. (The smoke's redesign landed in #952. The gate is still owed,
  and merges only after each bundle seat has taken that `selfhost`.) Separately
  (S, any wave): the `fc_shares.rs:404-407` comment; the operator CLI's product
  name with `proxenos-test-client` kept as an alias for one minor.
- **Advisory re-disposition** (M): `deny.toml` masks 21 advisories, not the
  7 the follow-ups doc lists (10 gtk-rs entries, RUSTSEC-2024-0370,
  RUSTSEC-2026-0194/0195 re-masked through `wayland-scanner`,
  RUSTSEC-2023-0071 through `proxenos-ssh-agent-broker`, plus the
  documented 7). Each gets a per-entry accepted-risk line or a fix.
  Built 2026-10-12 (#606): 10 dropped (the gtk-rs advisories were
  withdrawn upstream), 7 fixed (`wayland-scanner` 0.31.11 drops quick-xml
  0.37; on the operator's ruling, `tauri-utils` 2.10.1 drops the five
  rust-unic) and 4 accepted, each ruled by the operator on 2026-10-12
  (the table in the follow-ups doc's advisory item). (Reading note,
  2026-11-04: a fifth, RUSTSEC-2026-0387 through ssh-key 0.6.7, was ruled
  by the operator on 2026-11-04 with a `[bans]` route guard; #807,
  owed/release-readiness/t9/30.)
- **Reproducibility** (M–L): 0183 (resolved by T9: Odin's rootdisk varied
  by the SELinux label mkfs copied; CI was stable) and the AVF `--no-cache`
  same-host control; amend `docs/build/base-image.md` either way.
- **The public-flip set:** the RFC1918 lint staged now, the scrub after the
  operator's re-number; deleting the review runs' Actions logs, in the same
  window as the scrub commit and checked against GitHub's change-visibility
  warning (`show_full_output` already follows the repository's visibility,
  but only for new runs; the existing logs hold full transcripts since
  July); the SMAppService decision
  (recommended: take it, extending the `unsafe` allow-list to
  `app/src-tauri` with `// SAFETY:` comments — a public app should appear
  under Login Items).
- **Doc drift** the planning inventory found: P15 pin validation is done
  (`crates/proxenos-agora/src/lib.rs:312-336`); the ASC variables are in
  `compose.yaml`; the iroh-mesh spike has a scoped `cargo check` step in
  `ci.yml`; the Linux unit is already `--user`; `future/0037` is Resolved.
- **Operator-only:** the GitHub variables, runners and rulesets; arming the
  CLA (the CLA Assistant app, its Gist and its status check); private
  vulnerability reporting (the SECURITY.md contact was filled 2026-10-28);
  domains; OpenTimestamps on release tags; the Software Heritage request;
  the home re-number; the production relay configs (untracked today —
  consider tracking templates).

## T10 — Android (not gating)

Starts after T3's pass 1. One research session (Fable or Opus, web search
on): Android Keystore StrongBox P-256 and key attestation as the root; Play
Integrity device recall for the free tier; a JNI or UniFFI binding of
`ios/mesh-cert-ffi`'s functions in a quarantined workspace; a single-screen
Compose twin of `ContentView`; a bounded-egress tripwire equivalent. Output:
a decision note and a PRD skeleton.
The note and the skeleton: [`../android/`](../android/README.md).

## T11 — hygiene and the decision re-check

`future/` items the inventory found already resolved or shelved are closed
with evidence or left open with a reason (this PR's body lists the verdicts).
Every hoisted item's `Blocking:` line names its gate or track (Appendix B).
ADRs 0031, 0032, 0033, 0035 and 0036 stay Draft (commercial and
organization tier; not gating).

**The decision re-check (added 2026-10-21; [its PRD](t11-decision-recheck.md)).**
Before the release freezes its surfaces, each Accepted ADR is re-read
against the as-built tree. A read-only audit marked 13 REVISIT, 13
STALE-TEXT and 5 HOLDS; those verdicts are hypotheses until ruled. Ruling 0
comes first: what `1.0.0` freezes. The pre-1.0 doc's §1 rule, its own
list of frozen surfaces, and `docs/versioning.md` disagree on whether the
mesh formats freeze at `1.0.0`. The operator then rules each REVISIT and
STALE-TEXT ADR (Keep, Re-open or Amend text), ADR 0022's and ADR 0038's
statuses, and each Declined fate in an open-`future/` pass. ADRs 0014 and
0030 do not gate W3 (ruled 2026-10-25, the T11 PRD's Q-a): they may be
ruled before it if a window allows, and W3 never waits. D1 is open:
whether Ruling 0 and the one-way rulings gate RELEASE as a new REL-11.

## T12 — store-release (Gate RELEASE)

Mostly operator work. Switch the production rail on (the production ASC key,
`APPSTORE_ENV=production`, the production notification URL) *(2026-12-27:
only when relay access is sold; the first public release does not wait for it,
ADR 0028 decision 21)*; App Review
(listing, screenshots from T3's pass, review notes including the sandbox
purchase path *(2026-12-27: only when relay access is sold. A release that
sells nothing must offer customers no product and no way to buy one; ADR 0028
decision 21. Its review notes say that the purchase code is in the app, unused,
and that the product is not part of the submission)*); privacy nutrition labels
*(2026-12-31: each phone app has its own privacy file, and the production app's
declares no collected data. When a sale starts there, the setting and that file
change together, and the answers in App Store Connect when that version goes
live; `owed/release-readiness/t14/08`)*; export compliance (H6: the
operator's answers to App Store Connect's questions, before any tester gets a
build; counsel only if documentation is required or in doubt); the DSA trader
declaration; **AGPL and the App Store** — every
Swift file is `AGPL-3.0-only`, and the licensing S3 session's Apple counsel
group must answer before submission; the real-money
refund-before-first-bind arm, which is the definitive proof BETA-3 may leave
NOT PROVEN. *(2026-12-27: due only when relay access is sold, after the rail is
on and before customers get the offer; ADR 0028 decision 21 has the order. A
first release that sells nothing does not wait for it.)*

## T14 — the phone app (LLM Root) and its ceremonies

The owning track for the phone app's owed items: its screens, the requests it
imports and composes, and the ceremonies it signs. Every new phone item is
filed in `owed/release-readiness/t14/`, whether or not it is UX, so nobody
has to judge UX or not at filing. T3 keeps its two UX passes as work; its owed
items file here. Items filed under t9 or t13 before 2026-11-17 keep their dirs
and numbers. Gate: per item, on each item's Blocking line.

## Alternatives considered

- **One PRD per track and no umbrella.** Lost: the two gates cut across
  tracks, and nothing else would own the hoisted `future/` items or the wave
  plan.
- **Ride the re-root on the gortyn/6.5 ceremony (2026-10-06).** Impossible: the
  company team, its App IDs and its signing identity do not exist yet.
- **A runtime ring toggle, or an Info.plist origin read through
  `Bundle.main`.** Lost to `assert-bounded-egress.sh` check 4, which pins one
  immutable origin per build; teaching it about per-configuration constants
  is the change class behind audit finding P23, hence the mutation harness.
- **The same bundle id for the beta.** Lost: a TestFlight install would
  replace the production app and inherit its keychain, silently moving a
  tester's production mesh root onto the beta ring (`future/0057`).
- **New bundle ids (`systems.proxenos.root[.beta]`).** Proposed by the
  planning design against the risk that the personal team had registered the
  production id; ruled out because it never did.
  *Superseded 2026-10-26 by the operator, on other grounds: the App ID is
  product-name-neutral, so new ids were adopted after all, spelled exactly
  `systems.proxenos.Root` and `systems.proxenos.Root.beta` as committed
  (§Rulings taken 2026-10-05, its dated note).*
- **The re-root dress rehearsal as a second proxd on odin-dev.** Lost: it
  would hijack the live seat (§W2 step 4). The iPad test mesh exists for this.
- **FIDO2 for the YubiKey factor.** Lost: a verify-path change and a new
  operation kind; Windows blocks raw CTAP for non-administrators.
- **PIN held in proxd, stored in the enrollment file, or touch-only.** Lost:
  a secret inside the daemon ADR 0034 assumes is compromised; a PIN on the
  same disk as the token; presence is not user verification (ADR 0034
  decision 6).
- **The `unlock` terminal session on every platform.** The planning design's
  first answer; the operator asked for a consistent OS prompt that can raise
  a notification, so `unlock` is the headless-Linux fallback only.
  *Superseded 2026-10-12 by gortyn/phase-7 decision 15: not even there —
  rejected on principle (one person at the seat); a headless seat is a
  non-approving seat.*
- **A fixed six- or twelve-builder wave.** Replaced by prerequisite-driven
  dispatch across Thor, Odin and Mjolnir. A count alone neither protects
  shared state nor uses the available machines well; host locks, measured
  memory/storage headroom and attended windows govern concurrency.

## Risks

- **The PBC enrollment or the Paid Apps agreement is not Active in time.**
  Noticed at W1. Bound: the re-root needs only the team and its App IDs
  (the house fleet rides a comp row); the purchase evidence waits; if W3
  cannot start by D − 8, a same-root certs-only re-mint with the old app
  keeps the fleet alive and W3 moves one cycle. Status 2026-10-11: the PBC
  enrollment awaits Apple's approval; the D-U-N-S number is held and the
  company website, a prerequisite, launches that week. Status 2026-10-28:
  the website is live at https://www.proxenos.systems; the enrollment
  waits until Apple's D-U-N-S Look-up shows the company's new address. The
  coordinator records the latest W1 date that still leaves W2 done and W3
  started by D − 8 and, once it passes, schedules the re-mint instead of
  waiting.
- **The re-root fails mid-way.** Noticed at a seat's voucher or slot check.
  Bound: per-seat rollback kits; agora keeps the old root's configured slot
  until the last step; the old app stays installed if the bundle ids differ.
  Rollback is allowed only inside the sitting and before the relay swap;
  after the swap the failure is fixed forward on the new root (operator,
  2026-10-29). Stop each seat with the service manager's verb (as in the forward
  step; a relaunch mid-restore boots a mixed root/voucher state), restore
  mapped file/config references as well as root artifacts, the
  old signed grant set at its recorded path and the kit's cached voucher
  (or clear the new one), then start with the same verb;
  restore affected capability/recipe references through owner-session RPCs
  after startup, then verify the old-root paths. Both new-root signings
  are verified before any enforced seat moves.
- **H6 or Paid Apps delays distribution.** R2 code and local archives may
  integrate; W2's local rehearsal, comp-backed relay proof and Mac/production
  checks proceed. W2b owns upload/H2 and purchase/refund proofs once their
  prerequisites are met. R6 cannot open BETA without those results; W3
  needs the separate cutover-readiness PASS. No exemption key in the project,
  and no answer assumed in advance, bypasses H6 (rr-h6-1).
- **H2 is false** (a TestFlight install cannot read a development build's
  keychain items). Noticed at W2 step 3 (W2b if deferred), on the beta app
  id. Bound: testers start fresh from TestFlight; the tester notice says so.
  The beta result does not clear the house phone: the production app id gets
  the same scratch-root check on a spare device before any TestFlight install
  over it. If that fails, the house phone stays on development-signed builds
  and a move to TestFlight is a planned root switch.
- **H5 is false** (the sandbox cannot refund). Bound: BETA-3's recorded
  variant; the real-money arm at T12. *(2026-12-27: before customers get the
  offer, ADR 0028 decision 21.)*
- **The integration branch reads permanently red on check 3.** Bound, as
  built (2026-10-29, owed/release-readiness/t9/23): the real-tree CI run
  compares each change against its own base, sub-PRs pass their base
  explicitly, and the one enumerated expected FAIL at the merge to main is
  the script's `APPROVED_CHANGES` entry.
- **A Team-ID change invalidates the Touch ID enrollment.** The gortyn/6.0
  spike measured one domain-state hash across ad-hoc and Developer ID
  signings of the bare helper, but the DMG ↔ selfhost direction read
  `key_invalidated` with no recorded cause. Bound: the throwaway enroll and
  `sign` probe at W2 step 7; the old enrollment files are kept.
- **AGPL and the App Store.** An open legal question; T12 does not submit
  without counsel's answer.
- **Operator bandwidth.** Merge words, wording rulings and the hardware days
  bound the rate, not tokens. One coordinator serializes shared integration
  and reserves the operator's dock/console/touch windows. F1's Wi-Fi-drop
  repro must not interrupt other sessions' remote access or evidence.

The scheduling and host assignments are reversible. The coordinator costs
one session but removes races over integration heads and handoffs; splitting
T9a adds a PR but keeps tooling work off the beta's critical path. W2's
scratch-root TestFlight exception exposes signing problems earlier without
moving the house root. Re-rooting has operational rollback only inside the
W3 sitting and before the relay swap, while the old app, valid artifacts and
kits remain (operator, 2026-10-29); deleting that app, revoking keys and
registering Apple identifiers are one-way doors. The UUID map is temporary
procedure, not a permanent compatibility promise.

## Hypotheses

None of these can be settled from the tree. Each names where it is measured.

| Id | Hypothesis | Measured at |
|---|---|---|
| H1 | The personal team holds an App ID for `systems.proxenos.Root` (or `.beta`). | Neither id was registered by hand; but Xcode's automatic signing registers an App ID implicitly on a device build, so W1 checks the personal team's Identifiers page. If either id is there, STOP: that id is lost to the PBC team and the operator re-rules it. *(Rewritten 2026-10-26 for the new ids: this row named `systems.proxenos.ProxenosRoot`, which listed there is now harmless, Appendix A step 2.)* |
| H2 | Development-signed and TestFlight-signed builds of one team and bundle id share keychain items. | W2 step 3 (W2b if deferred), beta app id; the production id gets the same check on a spare device before any TestFlight install over the house phone |
| H3 | Keychain items survive deleting the app. | W1 (only if the installed app's id equals the new production id) |
| H4 | TestFlight's renewal cadence differs from the ~5-minute sandbox-tester cadence. | W2 step 5 (0061) |
| H5 | Apple's sandbox can issue a refund for the refund-before-first-bind arm. | W2 step 6 |
| H6 | The operator's export-compliance answers need no documentation. | Before a build reaches testers |
| H7 | Upload validation refuses an app with no icon or no privacy manifest. | the first upload (R2 ships both regardless) |
| H8 | An internal TestFlight needs no privacy labels and no DSA declaration. | W1 |
| H9 | agora starts with a zero-member boot snapshot (the code only warns). | R3: answered from the tree — the snapshot installs, WARNs and serves (`crates/proxenos-agora/src/lib.rs`, `run_hosted`) |
| H11 | Creating a Developer ID certificate requires the Account Holder role. | W1 |
| H12 | Apple accepts a `.beta` suffix for a standalone app record. | W1 |
| H13 | The desktop updater gets a 404 while no release is published. | the first tester install |
| H14 | fsn1's events-file rotation matches production's. | Unread at R3 (the builder may not reach fsn1); the beta relay keeps no events file (`events_jsonl` unset since W2), so nothing of the beta's depends on it |

H6 is the outcome of the operator's answers to App Store Connect's
export-compliance questions (rr-h6-1); it gates a build reaching testers, not
R2's merge. The exemption key stays out of the project. H2/H4/H5 are
measured at W2b if their distribution steps were deferred.

*As run at W2b (2026-11-15; H4 at its second sitting, 2026-11-18), on build
4623 (`0b80ceda`), read in its private record (rr-beta-records-plan-1):*
- **H2 held.** The TestFlight build, installed over the development-signed beta
  app, showed the same root and epoch, and signed the purchase's subscription
  bind with that root, as the row it made shows. Deviation from W2 step 3: the
  root was the iPad test mesh's live root, not a scratch root. One app holds
  one root and the TestFlight build sees the development build's, so a scratch
  root would have displaced it. The house root was not involved.
- **H4 held.** With the app closed, three TestFlight renewals arrived about a
  day apart, each within about five minutes of its derived due time, and the
  row stayed current from the renewal notifications alone, with no bind
  (rr-w2b-0061-verdicts-1).
- **H5 was not measured:** BETA-3 has not run. The app has no refund path (its
  subscription page offers Restore only), so the refund arm needs a refund from
  Apple's side.
- **H6 held for build 4623:** the operator's export-compliance answers needed
  no documentation (rr-h6-1).
- The service's container log is deleted at each weekly recreate (§Data
  inventory), and the purchase's own bind line was lost that way before it
  was read. A sitting that measures from that log reads it before the next
  recreate.

(H10 — a second proxd on one seat — is withdrawn: the tree shows it would
hijack the live seat.)

## First milestones

- **S0 — this PR and the two PRD sessions.** Done when: this PRD is merged;
  the coordinator, beta build and W1–W4 kickoffs exist
  (`.claude/kickoff-rr-*.md`); the
  gortyn/phase-7 and gortyn/phase-8 PRDs are written and reviewed to CLEAR;
  every hoisted `future/` item's `Blocking:` line names its gate or track.
- **W1 — the Apple portal.** Done when Appendix A is complete, its outputs
  are written into the R1, R3 and R4 kickoffs' handoff slots, and no App ID
  exists on the personal team for either bundle id.
- **R1.** Done when the mutation harness passes clean and FAILS on each of
  M1–M9, its CI lane is green, and no device build of either id was made on
  the personal team.
- **R3.** Done when `compose.beta.yaml` and the agora-beta template are
  operator-runnable from the runbook alone, and the tester notice covers
  §Disclosure.
- **R4.** Done when the re-root runbook covers every running seat (mjolnir
  included), both offline signings, the UUID/reference map, the rollback
  kits, the comp steps and retirement clock, the relay swap last and the
  fallback; and 0130's commit carries check 3's FAIL line and its reason.

### Session plan

**Cutover path:** W1 and green R1–R4 → W2 cutover-readiness PASS → W3
with T3 pass 1 merged into beta. **Distribution path:** R2's archive plus
H6 and Paid Apps → W2's distribution checks (W2b if deferred). R6 joins
both paths and every other BETA criterion before tester onboarding. F1–F3
and every Gate-BETA future must close or carry the allowed operator ruling.
W4 follows its measured retirement clock; R6 closes retirement there.
R4b is scheduled alongside R4 without a new ceremony/release gate. The
phase-7 hardware spike and gortyn/8.0 bringup run on their own prerequisites;
neither is an artificial predecessor of W2. W3's cert deadline still applies.

**Branch model.** Every track lands by its own READY PR to `main` (no
stacked PRs) *(2027-01-02: a stack is allowed by the rule in
`docs/parallel-batch-protocol.md`, rr-operator-3900.)*, except three
integration branches that take sub-PRs as MERGE commits: `release-readiness/beta-2` (R1–R6; it replaced
`release-readiness/beta` on 2026-10-25 under the signed-commits ruleset,
owed t9/22), `gortyn/phase-7` and `gortyn/phase-8`. The **dedicated
coordinator** creates them from fetched `origin/main`, remote-ref first,
and is their sole integration writer.
Builders use separate worktrees/branches and READY sub-PRs. An empty base
branch cannot open a PR: immediately after the first sub-PR produces a
diff, the coordinator opens the integration PR DRAFT and obtains every
CI lane's verdict on that resulting head before the next integration.
Repeat that check after each sub-PR or merge from main, per
[`parallel-batch-protocol.md`](../../parallel-batch-protocol.md); a green
builder head or an old rollup does not certify the accumulated tree. Every
integration branch takes main by merge commit, never by rebase: evidence
records pin heads that must stay ancestors. F1–F3, T3, T4, T7 and T9 go
straight to main. The coordinator preserves integration history through
the final main landing; no squash/rebase. Nothing merges without the
operator's words in session. *(2027-01-02: for `main`, the maintainer's
approval on the pull request takes the place of the words, rr-operator-3841.)*
For main, enqueue the authorized, green head
with `tools/fleet/enqueue.sh <pr> --head <approved-sha>`; its successful
enqueue is a handoff, not evidence that the PR has merged. Do not push to a
queued head. Sub-PR merges into integration are coordinated separately.

**Dispatch prerequisites (the waves below are an overview, not barriers).**

| Work | May start when | Completion / next dispatch waits for |
|---|---|---|
| Coordinator, R3, R4, F2, T9a, F1 investigation, both phase PRD sessions | This orchestration revision is available; separate worktrees and named owners | Each session's own gate and operator rulings |
| R1 simulator work | Coordinator has created beta | R3's compose contract integrated; T9a landed on main and merged into beta before R1's lane; W1's verified team/App IDs before any device build |
| T3 pass 1 | Mockups and wording window can start immediately | Operator accepts wording before code; main landing before beta imports it for W3 |
| F3 | Inventory and default-set proposal can start immediately | Operator's default-host-group ruling before code |
| R2 / T4 | R1 / F2 integrated | Code gates / reviewed UX PRD |
| Phase builds | Their PRDs are reviewed to CLEAR | Their spike GO and milestone prerequisites; phone copy after T3 |
| F1 disruptive repro | A bounded diagnostic script and reserved attended Wi-Fi window | Pause competing remote/evidence activity; the closing fix proof runs only on its CI-accepted head |
| W2 | W1 and green R1–R4 | Separate cutover/distribution results above |
| W3 | W2 cutover PASS; T3 on beta | Kits, signings and all seat checks |
| W4 / general beta onboarding | Recorded retirement horizon / all BETA criteria, respectively | W4 verifies retirement before deleting the identity map and notes; neither a date nor W2's upload alone opens BETA |

R4b may start with R4 in wave 1; its READY PR lands on main independently.
W2b uploads the build, waits for H6's answer and for Paid Apps, then completes
every deferred distribution check. It can follow W3; that does not release the beta gate early.

| Wave | Builders (one worktree and branch each) | The operator, in parallel |
|---|---|---|
| **S0** (#436 done) | coordinator · this revision · the gortyn/phase-7 PRD session · the gortyn/phase-8 PRD session (review rounds to CLEAR) | merge words; read D from IPC tag 98 |
| **1** (dispatch by prerequisites) | R1 ios-ring · R3 ring-kit · R4 reroot · T3 ux-phone pass 1 · F2 app session · T9a action pins · F1 investigation | W1; wording and 0093 default-set rulings; reserve hardware/network windows |
| **2** | R2 ios-store · gortyn/7.0 spike → gortyn/7.1 vocabulary (its phone-copy commit after T3 merges) · gortyn/8.0 → gortyn/8.1 · T4 ux-desktop × 2 · T7 (a) + (b) · F1 repro · F3 · T9b tooling · T9 advisories | reserved hardware/network windows; W2 |
| **3** | gortyn/7.2a → gortyn/7.2b · gortyn/8.2 + gortyn/8.4 · T7 (c) + (d) · T9 reproducibility · T9 RFC1918 lint · the T8 PRD session · T9 SMAppService | W3; R5 merges after it |
| **4** | gortyn/7.3 → the gortyn/phase-7 security review → gortyn/7.4 → gortyn/7.5 · gortyn/8.3 → the gortyn/phase-8 review (gortyn/8.1–8.4) → gortyn/8.5 (L3 + close, after the records' signing) · R6 · T3 pass 2 · T9 daemon hygiene · T10 · T11 S1 (Ruling 0) → S2 (the rulings applied) · T11 S3 (the `future/` pass) · T12 preparation · the T8 build begins (RT2-03 first; it gates the release, so it runs to completion before REL-6) | the gortyn/7.5 legs; mjolnir's live leg; the external-TestFlight decision; the T11 ruling windows |
| **5** (after the first release) | the gortyn/phase-8 successor: the HCS door · the `.mesh` lift · Windows YubiKey · the H0 spike → Windows Hello · their security review | mjolnir, attended, for the factor touches |

**File-overlap watch.**
- `crates/proxenos-daemon/src/main.rs`: gortyn/7.1 (the helper resolution),
  gortyn/8.1 and gortyn/8.2 (the module gates), T9's daemon hygiene (the memory
  backend). Small textual merges; the daemon hygiene lands last.
- `ask.rs` and `approval/*`: gortyn/phase-7 only, until gortyn/phase-7
  merges to main; the gortyn/phase-8 successor's Windows factors after.
- `GrantDiff.swift` and `CeremonyEngine.swift` (SIGNING_FILES): T3 lands
  first; gortyn/phase-7's copy-and-marker commit is written after
  gortyn/phase-7 takes main by merge.
- `.github/workflows/`: T9a's pins/check merge first; R1's lane and
  gortyn/phase-7's CI-image change take main by merge after.
- `project.pbxproj`: R1, then R2, then R5.
- The Svelte app: F2 owns 0071 and 0197; T4 restyles after F2 merges.
- R4b owns the daemon voucher-cache guard. Coordinate any mesh startup edits
  with F1; R4's composer/runbook work remains in its own PR.

**Hosts and concurrency.** Thor owns Xcode/macOS work and the coordinator;
Odin takes native Linux work; Mjolnir can be dedicated to Windows parity.
Use distinct source/build directories per branch and branch-specific guest
artifacts when their inputs differ; do not redirect `CARGO_TARGET_DIR`
around the fixture contract. CPU overprovision is acceptable when measured
memory and disk permit it. Keep `fleet-lock` around heavy gates, VM tests
and fleet mutations: separate directories do not isolate host-global test
state. Schedule rather than bypass a held lock. If Odin needs the memory,
record Qwen's prior service state and who will restore it before stopping
it; the owning session restores that state at close. Check disk before
large builds and ask the operator to free storage when needed. Physical
console access and the shared Thunderbolt dock are attended resources;
reserve them for W2/W3, disruptive network tests and factor touches.

**Handoffs and gates.** The coordinator owns the canonical ignored kickoffs
in the primary checkout's `.claude/`; builders write reports in their own
worktrees and send head, PR, checks, unresolved rulings, evidence and next
prerequisites back. They do not edit shared handoffs concurrently. A fresh
worktree may not contain ignored kickoffs: the coordinator supplies the
named kickoff and its current handoff before dispatch. Each kickoff carries
its Warrant and the plan-template blocks. `scripts/gate.sh fast` is an
inner loop; code builders run the full gate and the platform-specific
lanes required by the `testing` skill before handoff. Evidence follows a
CI-green push. Every background loop has a stated end and is confirmed
stopped at close. The coordinator schedules the still-unassigned RELEASE
batches and supplies their kickoffs before dispatch.

## Close texts

Each numbered item (BETA-n, REL-n) and each hoisted `future/` item closes
with a per-item line here: what shipped, the deviation, and the pinning test
*proved to discriminate* (CLAUDE.md). A hoisted future then flips to
`Status: Resolved` with its `Resolved:` field.

- **0071 (F2, 2026-10-12):** an absent or empty `proxenos.refreshMs` now reads
  the 10 s default (`app/src/lib/refresh.ts`'s `parseRefreshMs` checks the raw
  value before coercing); a stored `"0"` stays Off. Deviation: no gate-wired
  test — the app has no JS unit tier, so the proof is a hand-run `node --test`
  (5/5) that fails 2/5 (absent, empty → Off) against a splice restoring the
  pre-fix coercion.
- **0197 (F2, 2026-10-12):** options 1 and 3 — a transport failure in
  `round_trip` drops the session when its `SessionSlot` guard is released (the
  one way to the slot), the frontend flips to "disconnected" on the
  `daemon-session-dropped` event for that session only, and the app logs one
  WARN to stderr. Deviations: no auto-reconnect (Q1); a bundle-launched app's
  stderr reaches no file (`future/0224`). Pinned by
  `a_dead_daemon_connection_leaves_the_slot_empty` (fails with the failure mark
  spliced out), `a_protocol_oddity_keeps_the_live_session` and
  `a_wire_error_keeps_the_live_session` (both fail when every reply marks the
  session dead), `an_oversized_frame_drops_the_session` (fails with the
  oversized frame re-exempted), the two `a_status_ping_*` tests (both fail
  with the ping's own slot clear restored; the odd-answer one also fails when
  the odd ping is returned as an error, which the frontend read as
  disconnected over a kept session), `the_drop_names_the_first_transport_error`
  (fails when a later error overwrites the first), `the_app_log_line_is_plain_text`
  (fails with ANSI on, through the app's own subscriber),
  `the_daemons_shutdown_notice_drops_the_session` (fails without the
  request_id-0 `unavailable` check) and
  `dropping_a_dead_session_logs_one_warn` (fails with the `warn!` removed). A
  daemon that hangs with its socket open is out of scope: `future/0225`.
  The frontend half is not in CI: reproduced live on a throwaway proxd
  (restart → one pane click → the sidebar reads "disconnected", one WARN;
  2026-10-12, operator screenshots).

- **0086 (T7a, 2026-10-12):** option 1 — the native-Linux pidfd exit arm
  deletes the libcontainer state and `container_root` under the `ExitGate`
  once the init is observed dead (`pid_alive == Ok(false)`); a live or
  unreadable observation keeps the state with a WARN. Deviation: no reconcile
  sweep (option 2), so pre-fix directories stay until removed by hand (the
  fragment says so). Pinned by
  `an_ordinary_exit_removes_container_state_once_the_init_is_dead` (fails with
  the removal dropped, and its live-init arm with the guard dropped) and the
  live `an_ordinary_exit_leaves_no_container_state` (fails with the removal
  dropped), spliced on odin.
  *Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
  both tests with it. Nothing takes their place: a micro-VM leaves no
  libcontainer state. The recorded runs stand.*

- **0065 (T4 panes, 2026-10-13):** the Fleet pane renders each seat by its
  four confirmation words (`proxenos_mesh_cert::confirmation_words`, derived
  in the app core), with an app-local Show UUIDs toggle and an optional
  app-local label stored in the Tauri app-data `preferences.json`, never
  signed, synced or put in the compose preview (untouched). A group sharing
  words gets the shortest UUID prefix from eight hex digits (CX-Q07).
  Deviation: an unreadable preferences file refuses writes until the
  operator's Start fresh moves it aside (operator ruling, 2026-10-13).
  Pinned by `shared_words_get_a_distinguishing_prefix_until_the_group_is_gone`
  (fails with the suffix starting at four digits, and with a suffix on a
  lone seat), `the_prefix_extends_past_eight_digits_when_it_must` (fails at
  four digits) and `an_unreadable_file_refuses_writes_and_is_never_overwritten`
  (fails when an unreadable file reads as defaults).
- **0141 A+ (T4 panes, 2026-10-13):** the launch dialog has one picker, the
  workspace, remembered per recipe name in app-local preferences; where the
  harness role binds, the app core supplies
  `~/.proxenos/recipes/<name>/harness` (Windows
  `%LOCALAPPDATA%\proxenos-recipes\<name>\harness`), creating each missing
  level `0700` and never changing an existing one, after the ruled name
  rule and the case-collision check against registered recipes and kept
  folders. The remove sheet says the home is kept and shows its path. B
  stays open (#629 B-lite, `future/0250`). Deviation: on Windows the owner
  of an existing level is not checked (`future/0251`, operator ruling).
  Pinned by `the_name_rule_refuses_every_ruled_case_and_admits_a_safe_name`
  (fails with the device-name check off), `every_created_level_is_private_and_the_path_is_exact`
  (fails at `0755`), `a_link_at_any_managed_level_is_refused_and_nothing_is_followed`
  (fails without `O_NOFOLLOW`), `the_realization_mirror_follows_requested_kind_and_platform`
  (fails when every `native_vm` is temporary) and `a_case_twin_is_refused_and_the_exact_name_is_reused`
  plus `the_target_refuses_before_it_builds_and_reuses_the_exact_name` (both
  fail with the case fold replaced by equality).
  Superseded by release-readiness T13 (0268), 2026-10-19: proxd owns the
  harness folder, `<collection>/<recipe id>/harness` (the app supplies none
  and keeps no name rule, case check or creation code), and the remembered
  workspace is keyed by the recipe id.
- **0142, the cheapest + option C (T4 panes, 2026-10-13):** the editor edits
  SSH destinations, Require virtualized and Signing approval, says beside
  Save that a save re-registers under a new id, and both descriptor writes
  (Save and Enable) are refused in the app core unless the session is the
  editor's own and the app and daemon versions are exactly equal (None or
  empty refuses); `recipe get` prints `limits` and `extra_env`. Options 1
  and 4 stay open. Pinned by `the_write_guard_allows_only_an_equal_reported_version`,
  `a_version_mismatch_refuses_both_doors_before_any_rpc` and
  `a_changed_session_refuses_both_doors_before_any_rpc` (both fail with the
  toggle door's guard removed, which reaches the daemon), and
  `recipe_json_prints_limits_and_extra_env` (fails with `pids_max` printed
  raw).
  Superseded by release-readiness T13 (0268), 2026-10-19: the hint says a
  save keeps the id and refuses a stale load.
- **0213, the records half (T4 panes, 2026-10-13):** a Signing keys table at
  the top of Grants pivots decoded ssh-signing bindings by fingerprint,
  keeping each record whole, with "Would it ask here?" in the matrix words;
  no new read. The keys-no-record-covers half stays open. Pinned by
  `app/tests/signingKeys.test.mjs` (`node --test`, run by `scripts/gate.sh
  app`; 4/4), which fails 1/4 ("a key named twice by one record lists that
  record once") with the per-record fingerprint dedupe spliced out. CI's
  `app` job runs the same files ("Frontend unit tests"), failing on a Node
  too old to strip TypeScript; the spliced module went red there once.
- **0236 (T4 panes, 2026-10-13):** ruled (c): each egress row carries its
  exact catalog membership from the app core (`EgressGroupView.hosts`, never
  presence counts; a wildcard is always outside; an unparseable row is
  "check host"), from the same read as the wildcard notes, plus a summary
  line under the group bars. Pinned by
  `membership_is_exact_catalog_hosts_never_reachability` (fails with an
  unparseable row read as outside, and with a wildcard matched by suffix).
- **D5 (T4 panes, 2026-10-13):** the Grants caveat became the ruled
  matrix and the human-in-the-loop mark reads `human in the loop` + the
  posture word; pinned by
  `the_grants_matrix_carries_the_ruled_cells_and_names_no_factor` (fails
  with ssh admission's off cell changed to `allowed`).

- **0192 (T7b, 2026-10-13):** PID 1 reaps adopted orphans on the container,
  Firecracker and AVF tiers: a reaper thread looks with `waitid(WNOWAIT)` and
  collects only pids no exec path owns; the spawn runs unlocked and counted in
  flight (the reaper never collects while one is in flight, and WARNs once
  after 10 s of it), and claims count per pid. Deviation: a spawn stuck before
  `execve` holds adopted orphans until it returns.
  Pinned by
  `an_exec_childs_status_survives_when_it_exits_before_registration` (fails
  with ECHILD when the reaper ignores in-flight spawns) and the per-tier live
  orphan probes (fail with the collect removed: "PRESENT Z"), spliced on odin
  and thor.
  *Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
  with it the container's orphan probe,
  `the_container_init_reaps_orphans_and_has_no_swap`. The Firecracker probe is
  in `live_guest_init_reaps_drops_caps_and_bounds_exec_pids`. The recorded runs
  stand.*

- **0182 (T7b, 2026-10-13):** the Firecracker guest's PID 1 drops every
  capability, bounding and ambient sets included, before serving; gated on
  the FC seccomp token. Deviation: none. Pinned by
  `live_guest_init_reaps_drops_caps_and_bounds_exec_pids` (fails with the gate
  spliced back to Uds-only: PID 1 and the exec at 000001ffffffffff), on odin.

- **0181 (T7b, 2026-10-13):** no swap past the memory limit for container
  sandboxes and the Firecracker VMM (folded in by operator ruling): OCI
  `swap = limit + 1`, because libcgroups 0.6.0 ignores `swap == limit` on both
  drivers and a hand-written 0 is reset by systemd. Deviation: the spelling;
  root-mode container unproven (future/0248). Pinned by
  `the_container_init_reaps_orphans_and_has_no_swap` and the FC arm's swap
  read (each fails with its line spliced out: reads `max`), on odin; the trade-off
  is in future/0177.
  *As-built note, 2026-12-23 (#1055): the Firecracker VMM's scope no longer
  comes through libcgroups. Where the host accounts swap per cgroup, proxd asks
  systemd for a swap limit of 0 with the scope, and refuses the create when
  `memory.swap.max` is not 0 within 5 s. A proxd that runs as root, which is
  unsupported, gives the VMM no swap limit. The same holds for a create that
  goes on without a scope, with a warning. Container sandboxes are unchanged.*
  *Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
  `the_container_init_reaps_orphans_and_has_no_swap` with it. The Firecracker
  arm's swap read is in `live_guest_init_reaps_drops_caps_and_bounds_exec_pids`.
  The recorded runs stand.*

- **0185 (T7c, 2026-10-15):** the micro-VM tier's ABSENT reason names every
  missing prerequisite (`/dev/kvm`, the VMM, the embedded guest) through the
  pure `tier_decision`, at WARN, saying whether `/dev/kvm` exists; the remedies
  are bundle-first and the doctor's copies are lockstep. Deviation: `probe_host`
  had one caller, so it was removed rather than kept. Pinned by
  `tier_decision_names_every_missing_prerequisite` (fails with the old
  short-circuit spliced back) and `tier_texts_are_the_daemons` (fails with a
  drifted copy), on odin; live, a scratch proxd with no VMM and an empty guest
  logged one WARN naming both.

- **0187 (T7c, 2026-10-15):** resolved as not a limitation. The shipped
  Firecracker v1.16.2 carries a non-ASCII literal whole to the guest kernel
  (measured on odin through the backend's call sequence), so the Firecracker
  ASCII refusal was removed by operator ruling, and the R24 invariant and
  CLAUDE.md headline were edited to match. Deviation: the scope ruled at the
  start (a legible refusal) was superseded by the measurement; the new
  `InvalidSpec` label ("invalid sandbox spec", still `bad_request`) shipped for
  R24, the command-line budget and the mount-path refusals. Pinned by
  `every_vm_shape_carries_a_non_ascii_literal`, the proptest's every-shape
  arm and the live arm `live_fc_carries_a_non_ascii_env_literal` (each fails
  with the refusal spliced back), and by the label pins (each old variant
  spliced back fails 2–9 sandbox tests; the old wire text fails the dispatch
  table), on odin.

- **DIST-2 (docs-lane-j, 2026-11-27):** every beta relay runs in a US region
  and the beta entitlement host runs in the US. W2 (2026-11-10 and 11) built
  the beta ring on two new hosts in Hetzner's US West location, one for the
  entitlement service and one for the relay (`docs/beta/operator-runbook.md`,
  "As run in W2: two dedicated US hosts"), and on 2026-11-27 the operator read
  in the cloud console that the beta entitlement host and the one beta relay
  run in a US region (rr-dist2-us-hosts-1). Deviation: two of
  `owed/release-readiness/t13/64`'s beta bullets, the relays' voucher-issuer
  pin and the app's default managed-relay set, are not shown (its 2026-11-27
  note; `owed/release-readiness/t13/107`); that item stays Owed. No pin: a
  fact about hosts.
  *(Note, 2026-12-26: these two bullets are settled. The default managed-relay
  set is dropped, and the issuer pin is shown; `owed/release-readiness/t13/107`
  says how. t13/64 stays Owed for its production part.)*

- **DIST-7 (docs-lane-j, 2026-11-27):** `owed/release-readiness/t13/70` is
  Fixed (its header holds the close text and the sweep). No pin: text only.
  *2026-12-25: a fourth drift point was found after this close, by the review
  of #1088: the notice and the plan's inventory did not say that the relay
  holds each mesh's newest member list in memory. #1088 corrects both rows.
  The sweep of 2026-11-27 did not search for the member list. #1094 adds what
  both rows still left out: the root's public key and its fingerprint, which
  the relay holds for every mesh that has reached it, and the number of the
  mesh's newest list, which it keeps beside the fingerprint also when the list
  itself is gone.*

*Gate BETA and outside distribution, 2026-12-12 (beta-records). Each item has a
close text when every leg was read at its source. Otherwise it has a dated
status line naming what is shown (read at its source) or recorded (known only
from a session's relayed report), and what remains. An item with nothing met
has no line. Facts from the W2b and W3 private records cite
rr-beta-records-plan-1.*

- **BETA-1 (beta-records, 2026-12-12):** the operator, as the acceptance
  tester, installed LLM Root Beta 1.0 build 4623 (`0b80ceda`, the beta bundle
  id, the beta ring) from TestFlight on 2026-11-15 at W2b. The build was
  uploaded for internal testing only (rr-beta-records-plan-1). Deviation: at
  W2b, not W2; one tester; broader onboarding waits for the rest of the gate.
  No pin: a fact about an install.
- **BETA-2 (status, 2026-12-12):** shown at W2b (2026-11-15;
  rr-beta-records-plan-1): a purchase in the TestFlight build made an active
  row on the beta ring; with the comp row removed, the beta issuer minted a
  voucher from that row alone; the beta relay accepted the voucher; and
  production refused the same voucher at its issuer check (`unknown_issuer`).
  The purchase ran in Apple's sandbox environment with a regular Apple
  Account, not a Sandbox tester account. Remains: a member's admission at the
  beta relay (the relay answered `endpoint not in mesh membership`: the voucher
  accepted, no member admitted, since no tool presents a voucher without a
  seat), and the purchase's own bind line, lost to the weekly container
  recreate (rr-w2b-0061-verdicts-1).
- **BETA-4 (status, 2026-12-12):** recorded: a DMG built at `23c65fc9` on
  2026-11-15, signed under the company Developer ID, notarized and stapled.
  Remains: the DMG's build inputs have changed since (`git diff --stat
  23c65fc9..` over `app/` and the two build scripts: 10 files at 2026-12-12),
  so a DMG rebuilt and notarized at the cut; and the AppImage, of which no
  build is recorded.
- **BETA-5 (beta-records, 2026-12-12):** the house fleet runs under the new
  root. W3 (2026-11-13 and 14) moved the three running house seats, the macOS,
  Linux and Windows seats, to it, each validated before the next, and the
  production relay swapped its boot root last (rr-beta-records-plan-1). W4
  (2026-11-23) retired the old root (rr-w4-verdict-1, within its stated
  limits: no old-root voucher request was sent, and the deployed entitlement
  image's source was not re-read). The probe on the one Mac
  seat with a Touch ID enrollment read `ready` after its switch, so nothing was
  re-enrolled. Deviation: at W3 only `ready` was read, so W3 did not show the
  probe telling it from `key_invalidated` (at gortyn/phase-6's M6.1 a helper's
  probe answered `failed key_invalidated` at readiness: P6-3's amendment). No
  pin: a fact about seats.
- **BETA-6 (status, 2026-12-12):** of Appendix B's seven Gate-BETA futures,
  0057, 0061, 0071, 0093 and 0197 are Resolved. 0130 and 0157 are Open, each
  with an operator-accepted line in its file naming why the beta ships with it
  open (rr-0130-shipopen-2, rr-0157-shipopen-1). Every item of
  `owed/release-readiness/t1` has its fate (01 Accepted, 02–07 Fixed). Remains:
  the t1 dir's `Closed` at the cut's version (`tools/tracker/README.md`, close
  rule 4).
- **BETA-7 (beta-records, 2026-12-12):** `docs/beta/README.md` exists and
  states each point §Disclosure lists. Deviation: its subscription row gives
  that row's retention by its outer bound (the beta's end) and does not name
  the row's rebind bookkeeping (§Data inventory, the beta subscription rows);
  and its own footer holds it back from a tester until
  `docs/beta/operator-runbook.md` Part D passes on the live beta hosts, and no
  whole run of Part D is recorded. No pin: text.
- **DIST-1 (status, 2026-12-12):** shown: the proxd bundles, the AppImage and
  the DMG gather the Rust crates' and npm packages' licence texts and `NOTICE`
  (#836). A bundle or an AppImage refuses to build without them unless the
  build opts out (`PROXENOS_ALLOW_NO_LICENCES=1`, for a build that stays inside
  the PBC); a notarized DMG refuses without them, and an ad-hoc DMG only warns.
  Remains: that each outside artifact was built without the opt-out (a bundle
  or an AppImage) or notarized (a DMG); LLM Root, which has no acknowledgments
  page on `main` (no Settings bundle and no licence file under `ios/`) and no
  archive check; `owed/release-readiness/t13/59` stays Owed.
- **DIST-1 (status, 2026-12-21):** LLM Root's part is shown (#999): the app
  carries the licence texts and `NOTICE` on a page in the phone's Settings, and
  `ios/tools/archive.sh` refuses an archive or `.ipa` without them.
  `owed/release-readiness/t13/59` is Fixed. Remains: that each outside artifact
  was built without the opt-out (a bundle or an AppImage), notarized (a DMG), or
  made by `archive.sh` or passed by its `--check-archive` (LLM Root).
- **DIST-3 (status, 2026-12-12):** recorded: read-only reads of the beta relay
  on 2026-11-12 measured its `info` lines to hold no client IP, seat endpoint
  id or root hash (rr-w2-docs-3). Its journal is configured memory-only for
  about eight days and its config leaves the events file unset (§Data inventory,
  the beta relay journal row; H14); no host read of that setting is recorded
  (`docs/beta/operator-runbook.md` Part D). Remains: that host read; the
  production relay's drop-in and events file, and the purge of its old logs;
  `owed/release-readiness/t13/65` stays Owed.
  *(2026-12-26: the host read is done; see the item.)*
- **DIST-4 (status, 2026-12-12):** shown: `owed/release-readiness/t13/66` is
  Fixed (#832), and `main` holds it. Recorded: the beta relay's agora was built
  from `bcd2b08d`, which holds the fix. Remains: what each relay host runs, read
  on the host, and that each outside artifact that carries proxd (the proxd
  bundles, the DMG and the AppImage) comes from a commit that holds it.
- **DIST-5 (status, 2026-12-12):** shown: `owed/release-readiness/t13/67` is
  Fixed (#832), and `main` holds it. Recorded: the beta entitlement service's
  compose came from `e3380660`, which holds the fix commits. Remains: the
  running image's source commit, read on the host.
- **DIST-6 (status, 2026-12-12):** shown: `owed/release-readiness/t13/68` is
  Fixed (#828); build 4623's commit (`0b80ceda`) and `main` hold it; 4623 was
  uploaded for internal testing only (rr-beta-records-plan-1). Recorded: no
  later LLM Root upload. Remains: that the first outside LLM Root build comes
  from a commit that holds #828 (any build from `main` does).
- **DIST-13 (status, 2026-12-12):** shown: the approval-screen fixes are on
  `main` (#859, through #759), and build 4623 predates them. Remains: an LLM
  Root build that holds them, and the operator's VoiceOver check on it on a
  real phone (rr-voiceover-check-3).
- **0057 (beta-records, 2026-12-12):** the ring decision is executed for the
  beta. The beta ring has its own issuer keypair, entitlement service, relay
  and app build (`systems.proxenos.Root.beta`; its `Beta` configuration sets
  the one entitlement origin, held by `ios/tools/assert-bounded-egress.sh`
  check 4, and check 4's both-directions harness,
  `ios/tools/test-assert-bounded-egress.sh`, runs in CI), built at W2
  (`docs/beta/operator-runbook.md`). On 2026-11-15 at W2b, production refused a
  beta-issued voucher at its issuer check (`unknown_issuer`)
  (rr-beta-records-plan-1). The two pieces the item asked to
  land first came with byzantion/10's P15 fix (#168): a malformed issuer pin
  fails the relay at startup (`load_issuer_pins`), and a voucher verifies only
  where its issuer is pinned. Deviation: the pre-release ring is not built
  (`future/0219`). The tests are on `main` and run in CI:
  `a_rings_voucher_verifies_only_where_its_issuer_is_pinned`
  (`crates/proxenos-agora/src/access.rs`) and
  `a_malformed_pin_bails_naming_the_path_and_the_length`
  (`crates/proxenos-agora/src/lib.rs`). No discrimination run is cited for
  them, so they are named tests, not a proof.
- **0061 (beta-records, 2026-12-12):** R2's fix (#609) holds on a TestFlight
  build. At W2b's second sitting (2026-11-18), on build 4623, with three
  renewals queued while the app was closed, a relaunch and one visit of the
  Relay subscription page gave one biometric prompt (Touch ID on the device
  used) and one bind, an existing row updated with the same root; the old
  defect gives three of each (rr-w2b-0061-verdicts-1). Deviations: on that
  build the page visit, not the launch, delivers the queued renewals
  (`owed/release-readiness/t14/01`), and a second relaunch was needed after the
  first process's delivery failed offline. No pin: CI pins the ordering only
  (#609); this is a device read.

*Close texts (2026-10-12, release-readiness/T9 — the referenced form: each
item below is indexed by a record in `results/`, built with `tools/evidence`
and registered in `results/evidence-registry.json`. The `- **NNNN (…):**`
items above keep their own shape.)*

- **REL-4 — the `deny.toml` mask set is re-dispositioned (the mask
  clause)** Of the root's 21 masks, 10 were dropped: upstream withdrew the
  gtk-rs GTK3 advisories RUSTSEC-2024-0411…0420 (advisory-db `b266fb89`). 7
  were fixed by lockfile updates inside existing version reqs:
  `wayland-scanner` 0.31.11 drops quick-xml 0.37 (RUSTSEC-2026-0194/0195),
  and, on the operator's ruling, `tauri-utils` 2.10.1 drops the five
  rust-unic crates (RUSTSEC-2025-{0075,0080,0081,0098,0100}). 4 are
  accepted risks, each ruled by the operator on 2026-10-12
  (RUSTSEC-2024-0437, RUSTSEC-2024-0436, RUSTSEC-2024-0370,
  RUSTSEC-2023-0071), with the per-entry table in
  `docs/release-engineering-followups.md`. `ee/` carries no mask.
  Deviation: no pin or version-req bump (operator direction; the
  pre-release refresh is `future/0244`). Proof, dated because CI does not
  replay it (the advisories lane is not a PR check, and its verdict
  depends on the advisory-db commit): on the accepted head, `cargo deny
  check advisories` passes at the root and in `ee/` with no
  `advisory-not-detected` warning, so no mask is stale. With the ignore
  list emptied, the root check fails on exactly the four accepted IDs, so
  each surviving mask is live. (Reading note, 2026-11-04: true at this
  record's head; #807 added a fifth ruled mask, RUSTSEC-2026-0387, outside
  this record, owed/release-readiness/t9/30. Re-measured on #807 at
  a680f2a5, outside any record, with local cargo-deny 0.19.8 and advisory-db
  2295466c: the root check reads `advisories ok` with no
  `advisory-not-detected` warning, and with the ignore list emptied it fails
  on exactly the five accepted IDs, 0387 included.) (Reading note, 2026-12-16:
  #954 added three ruled root masks, RUSTSEC-2026-0620, -0459 and -0543, and
  gave `ee/` its first two, -0620 and -0459, outside this record: ruling
  rr-advisories-dispositions-1, owed/release-readiness/t9/142 and t9/143.
  Re-measured on #954 at 6951bb67, outside any record, with cargo-deny 0.19.8
  and 0.20.2 and advisory-db 6ec1da01: the root and `ee/` checks read
  `advisories ok` with no `advisory-not-detected` warning, and with the ignore
  lists emptied the root check fails on exactly the eight accepted IDs and the
  `ee/` check on exactly the two.) (Reading note, 2026-12-23: libcontainer
  0.7.0 cleared RUSTSEC-2024-0437, and #1041 removed its root mask, outside this
  record: ruling rr-t7-03-plan-1, owed/release-readiness/t7/03. Re-measured on
  #1041 at 172bcf8d, outside any record, with cargo-deny 0.19.8 and advisory-db
  6c06395c: the root check reads `advisories ok` with no
  `advisory-not-detected` warning, and with the ignore list emptied it fails on
  exactly the seven accepted IDs that are left.) (Reading note, 2026-12-27:
  Tauri 2.13.1 cleared RUSTSEC-2024-0370, and #1114 removed its root mask,
  outside this record: ruling rr-operator-msrv-192-1. Re-measured on #1114 at
  76eea355, outside any record, with cargo-deny 0.19.8 and advisory-db
  3efcfee5: the root check reads `advisories ok` with no
  `advisory-not-detected` warning, and with the ignore list emptied it fails on
  exactly the six accepted IDs that are left.) (Reading note, 2026-12-31: five
  of those six root masks are gone, outside this record: RUSTSEC-2024-0436 with
  #1135, RUSTSEC-2026-0459 with #1147, RUSTSEC-2023-0071 and RUSTSEC-2026-0387
  with #1182, and RUSTSEC-2026-0620 with #1202, ruling rr-operator-3628. `ee/`
  lost its two, -0459 with #1147 and -0620 with #1202, and has none left.
  Re-measured on #1202 at e20ba1d3, outside any record, with cargo-deny 0.19.8
  and advisory-db 3231c623: the root and `ee/` checks read `advisories ok` with
  no `advisory-not-detected` warning, and with the ignore list emptied the root
  check fails on exactly the one accepted ID that is left, RUSTSEC-2026-0543.)
  Record: `results/T9.jsonl`.
  The clause covers the root and `ee/` lockfiles only; the other seven tracked
  lockfiles, including `ios/mesh-cert-ffi` (which ships in the iOS app),
  get no cargo-deny run and are `future/0240`. (Reading note, 2026-12-23:
  the daily lane now also checks `ios/mesh-cert-ffi` and
  `macos/proxenos-factor-ffi`, outside this record; `future/0240` is
  resolved. The root and `ee/` results above leave out an unsound crate that
  comes in through another crate, because neither `deny.toml` asks for it: two
  such advisories in each lock on that day, `owed/release-readiness/t9/175`.)
  (Reading note, 2026-12-27: both files now ask for it, outside this record,
  and `t9/175` is fixed: ruling rr-operator-advisory-scan-1. With the settings
  and locks of that fix both checks read `advisories ok`, by cargo-deny 0.20.2
  and advisory-db 3efcfee5. An advisory that has no number yet is still not
  reported: `owed/release-readiness/t9/180`. That root result left one out:
  `z3` 0.21.1, later RUSTSEC-2026-0725, cleared by the move to 0.25.1.)
  REL-4 itself stays open:
  its CLA clause is not closed here.

*Close texts (2026-10-13, release-readiness/T4b — the referenced form, as
T9's block above: the item below is indexed by `results/T4b.jsonl`,
registered in `results/evidence-registry.json`.)*

- **0141 — an omitted harness path on a binding tier becomes the
  proxd-managed harness folder, one sandbox per folder per daemon (B-lite;
  rr-0141b, 2026-10-13; 0141 stays Open: option A+ is T4's)** On the Linux
  container tier, macOS AVF and Windows `Native`, a launch without a harness
  path gets the recipe's managed folder (`~/.proxenos/recipes/<name>/harness`,
  `%LOCALAPPDATA%\proxenos-recipes` on Windows), with the ruled name guard,
  case-collision and placement refusals, no-follow create/adopt, a refusal of
  any level other users can reach, and one sandbox per folder per daemon
  (`crates/proxenos-kernel/src/harness_folder.rs`). Deviations, the
  operator's: CX-Q03 narrowed to per-daemon, the durable lease deferred to
  `future/0250`; the `GetRecipe` realization field deferred (trigger: an app
  pass commits to reading it, or a tier change moves the workspace rule);
  `homes_dir` deferred (trigger, the operator's "Good with option 1 for
  629": a user whose home is on a mount that does not keep modes, such as
  Linux CIFS without unix extensions or WSL drvfs, where every managed
  launch is refused and, from the app after T4, `homes_dir` pointing at a
  local disk is the way out); no audit kind, wire tag or invariants line; a
  detected network filesystem whose mount keeps the folder private WARNs and
  proceeds. The builder's: the refusals map to `bad_request` except an
  unconfigured collection, a placement overlap or an unreadable holder
  (`unavailable`) and a filesystem failure (`internal`), pinned in
  `recipe_launch_error_wire_codes_are_the_pinned_table`; on macOS and
  Windows the inside-the-collection test folds ASCII case and drops a
  verbatim prefix. ADR 0026 decision 6 amended in the operator's words.
  Pinned by `segment_refuses_each_ruled_shape` (fails on `CON` with the
  device arm removed), `a_second_launch_is_refused_while_the_first_sandbox_runs`
  (fails with a live holder treated as free),
  `a_case_sibling_recipe_is_refused_even_when_disabled` (fails reading only
  enabled rows), `a_failed_create_releases_the_folder` (fails with the
  reservation leaked), `a_launch_in_flight_holds_the_folder` (fails with an
  in-flight hold treated as free), `another_path_inside_the_collection_is_refused`
  (fails with the inside-path check removed),
  `plan_refuses_a_collection_overlapping_the_state_or_runtime_dir` (fails
  with the placement check removed), `prepare_refuses_a_link_at_any_level`
  and `prepare_refuses_a_link_at_the_collection_level` (fail when links are
  followed), `check_owner_refuses_another_users_directory` (fails with the
  uid check removed; skips when run as root),
  `prepare_refuses_a_group_or_world_accessible_level` (fails with the mode
  check removed), `a_loose_level_names_the_right_way_out` (fails with the
  two wordings swapped), `an_unreadable_holder_is_a_conflict` (fails when an
  unreadable holder is treated as free) and `verbatim_prefixes_are_dropped`
  (fails with the case-insensitive `UNC` strip made case-sensitive). The live
  proof, on mac-dev (AVF), odin (container) and mjolnir (Windows `Native`)
  with throwaway daemons: on the pre-B build two concurrent sandboxes share
  one harness folder (the Hermes race's mechanism), and on this build the
  same second launch is refused naming the holder, a fresh folder is created
  private and persists, and a relaunch after the holder ends adopts it.
  Record: `results/T4b.jsonl`, transcripts in `results/transcripts/T4b/`.
  Found on the way and filed: `future/0249` (an HCS degraded row destroyed
  as `Killed` without a stop) and `future/0255` (stopping the Windows seat
  task leaves its proxd running).
  Superseded by release-readiness T13 (0268), 2026-10-19: the folder is
  keyed by the stable recipe id, and R-12's collection refusal (any role's
  path inside or containing the collection, except the HARNESS role's own
  folder) replaces the name guard and the case-collision refusals; the
  placement refusal stands.
  Superseded in part by release-readiness T7f (ADR 0038), 2026-10-20: every
  builder now requests `NativeVm`. A new `--interactive` or app recipe on
  Windows therefore realizes the harness role as guest tmpfs, not the
  managed folder, and `--tier container` restores the folder (ADR 0038's
  accepted cost, the operator's 2026-10-20 ruling). On Linux the container
  tier, and with it this folder, needs `allow_container = true` under
  `[sandbox]`. The B-lite behaviour above holds unchanged wherever a
  launch runs on a binding tier.
  Superseded in part by the release-readiness harness image, 2026-10-20:
  on Linux Firecracker and on Windows HCS (both kinds) the harness role is
  the recipe's harness image, kept across launches. So on Windows an
  omitted harness path no longer realizes the managed folder (B-lite above)
  on either kind, the guest-tmpfs cost above ends for recipe launches, and
  `--tier container` no longer changes the Windows harness form. The
  managed folder remains the Linux container tier's, and macOS AVF's until
  its own build. `launch_realization`'s rows for a launcher without the
  writable-binds axis stay guest tmpfs on the VM tiers; no such launcher
  exists yet (`recipe_launch` always holds the axis).
  Superseded in part by t7/13, 2026-12-22: macOS and Windows refuse a
  container recipe. The live proof on Windows `Native` above stands as a
  record of what ran then; it cannot be run again.

*Close texts (2026-10-15, release-readiness/T7d — the referenced form, as
T9's block above: the item below is indexed by `results/T7d.jsonl`,
registered in `results/evidence-registry.json`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it the
posture, the refusals and the advice below. These tests went with it: `scenario_table`,
`no_remedy_points_at_the_unsupported_root_mode`,
`refusal_message_names_mode_and_every_remedy`,
`the_apparmor_relabel_is_rootless_under_the_restriction_only`,
`a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause`,
`a_degraded_host_refuses_create_typed_before_allocating` (what the micro-VM needs of a
host is in `tier_decision_names_every_missing_prerequisite` and
`a_create_over_the_socket_path_limit_is_tier_unavailable`) and
`a_spec_env_landlock_entry_is_overridden_by_the_daemons` (the micro-VM has
`a_specs_own_landlock_paths_do_not_stand`).
`the_mode_comes_from_the_real_uid_not_the_effective_one` went before them, with
`proxenos-doctor sandbox`. The recorded runs stand.*

- **REL-1 — the rootless-by-default follow-ups item: its parts (1), (2) and
  (4) close and parts (3) and (5) carry accepted-risk lines (T7d batch (d);
  REL-1 itself stays open for the follow-ups doc's other items)**
  proxd reports the native-Linux container tier's posture.
  - **Reporting.** One posture line per start names the mode and what holds
    the sandbox rootfs read-only, and WARNs each caveat
    (`backend/host_posture.rs`, `Posture::log`). `proxenos-doctor sandbox`
    prints the same report from the same source, compiled in via `#[path]`.
  - **Typed refusals.** A host missing a probed prerequisite refuses
    `create` with `unavailable` naming the fix, before anything is
    allocated: no cgroup v2 or `user.max_user_namespaces=0` in either mode;
    no Landlock, systemd not booted, no session bus, no `busctl` or
    `unprivileged_userns_clone=0` rootless.
    Superseded in part by rr-linux-sandbox-plan-2, 2026-12-21 (PR #988): a
    host where proxd cannot open a pidfd is also refused, in either mode.
  - **The AppArmor userns restriction** WARNs. A libcontainer failure under
    it reads `unavailable` with a hedged "likely cause" and both fixes
    (option B; the decisive probe is `future/0279`, the packaged profile
    `future/0278`, Gate RELEASE).
    Superseded in part by release-readiness T7f (ADR 0038), 2026-10-20, for
    this and the Reporting bullet: with the container tier off (no
    `allow_container = true` under `[sandbox]`, the default), the posture line
    is ONE line naming the opt-in (INFO; WARN as root) and the caveats, the
    AppArmor restriction included, are `proxenos-doctor sandbox`'s; with the
    key set, the reporting above holds unchanged.
    Superseded in part by release-readiness T7h, 2026-10-21: the relabel holds
    unless proxd's label is exactly `proxd (unconfined)`, and the hint names
    the shipped profile, a user's own `proxd` profile and the sysctl (three
    fixes, not both).
  - **Root mode** is unsupported for this release and WARNs so at every
    start (`future/0248`, `future/0276`).
  - **The privilege audit and root-mode docs** are
    `docs/architecture/linux-packaging.md` "Sandbox mode and privileges".
  - **The normative text** is CLAUDE.md §Sandboxing, `invariants.md`, ADR
    0008's as-built note and the follow-ups status, all in the operator's
    words.

  Deviations, the operator's (2026-10-15): no acknowledgement switch (Q1);
  the logged-in-user units (Q2); the docs in `linux-packaging.md` (Q5); root
  descoped; the shared-rootfs metadata-write gap (measured below) filed as
  `future/0277`, Gate RELEASE, fixed in the next session, and named in the
  guarantee text rather than WARNed. The builder's: `KernelFeatures` deleted,
  so the live suites' skip predicates read the same `classify` as `create`
  and fail under `PROXENOS_REQUIRE_LIVE_SANDBOX`; `tools/fleet/remote-gate`
  forwards every `PROXENOS_REQUIRE_*` switch, which it used to drop.

  Pinned by:
  - `scenario_table` (fails with the no-Landlock refusal spliced out);
  - `a_degraded_host_refuses_create_typed_before_allocating` (fails with the
    create-time refusal spliced out, on odin);
  - `the_apparmor_relabel_is_rootless_under_the_restriction_only`;
  - `no_remedy_points_at_the_unsupported_root_mode`;
  - `a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause`;
  - `a_spec_env_landlock_entry_is_overridden_by_the_daemons`;
  - `the_mode_comes_from_the_real_uid_not_the_effective_one`;
  - the remote-gate forwarding arm of `test-remote-gate.sh`, which fails
    with the forwarding removed and with `compgen -e` put back.

  Measured on odin (rootless, uid 1000, 2026-10-15):
  - `proxenos-doctor sandbox` reports rootless with Landlock ABI ≥ 3;
  - the sandbox, daemon and doctor suites pass with both REQUIRE gates set
    (952 passed; no Landlock or seccomp deferrals);
  - a `chmod 000` and a `touch` from one live sandbox are seen by a second
    (`future/0277`);
  - inside an unprivileged user + mount namespace, youki's bare read-only
    remount EPERMs only on a `nosuid,nodev` source, where restated flags and
    `mount_setattr(MOUNT_ATTR_RDONLY)` both work.

  Record: `results/T7d.jsonl`. Found on the way and filed: `future/0299`
  (the sandbox suite's other self-skips ignore
  `PROXENOS_REQUIRE_LIVE_SANDBOX`).

*Close texts (2026-10-18, release-readiness/T7e — the referenced form, as
T9's block above: the item below is indexed by `results/T7e.jsonl`,
registered in `results/evidence-registry.json`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it the
shared rootfs that this item protects. These tests went with it:
`a_sandbox_cannot_change_the_shared_rootfs` (for the root disk that micro-VMs share:
`live_fc_a_sandbox_cannot_change_the_root_disk_that_others_share`),
`the_rootfs_refuses_xattr_and_inode_flag_writes`, `landlock_blocks_dev_create`,
`landlock_blocks_proc_write` and `landlock_blocks_proc_truncate` (in a micro-VM:
`live_boot_handshake_exec_and_mac_stack`), `build_spec_produces_valid_minimal_spec`,
`only_a_rootless_spec_requires_landlock` and
`main_wipes_the_base_image_after_the_native_reconcile`.
`a_non_enforcing_landlock_is_refused_where_required_or_writable` stays with four rows
instead of eight: only the container's proxd demanded Landlock, so what is left is the
refusal on a writable root (`rr-container-tier-removed-2`). The recorded runs stand.*

- **0277 — a rootless sandbox's rootfs is a read-only mount (T7 batch (e),
  Gate RELEASE)**
  - **What shipped.** A rootless daemon's OCI spec ends with one
    backend-internal mount: a recursive bind of the rootfs onto `/`, `ro` on
    the top mount only (`oci_spec.rs` `rootfs_ro_mount`). libcontainer 0.6.0
    binds by `open_tree` + `mount_setattr` + `move_mount`, which only adds the
    read-only flag, so it holds on a source with locked `nosuid,nodev`, where
    youki's own `root.readonly` remount EPERMs. The rootless posture reads
    `MountAndLandlock` at every Landlock ABI that admits a create;
    `Guarantee::Landlock`, `Guarantee::LandlockExceptTruncate` and
    `Residual::TruncateNotDenied` are gone with their producer. A rootless
    sandbox still exits 64 on a non-enforcing Landlock
    (`PROXENOS_LANDLOCK_REQUIRED=1`, set by the daemon rootless only).
  - **Deviations.** The bind (option (c)) instead of the pre-authorized
    `createContainer` hook (b): the same primitive with no hook binary and no
    pin change. The libcontainer 0.7.x bump, which restates locked flags in
    youki's own remount, is deferred to before release
    (`owed/release-readiness/t7/03`). Both by the operator's ruling of
    2026-10-18.
    Superseded in part by rr-t7-03-plan-1, 2026-12-23: the bump is made, to
    0.7.0. The bind stays, because 0.7.0's own remount is not measured
    rootless.
  - **Pinned by**, each red under the verifier's splice on odin:
    `a_sandbox_cannot_change_the_shared_rootfs` and
    `the_rootfs_refuses_xattr_and_inode_flag_writes` (bind removed; with the
    mountinfo check also removed, chmod, chown and utime succeed and the pin
    is still red); `build_spec_produces_valid_minimal_spec` (bind removed or
    moved first: the only pin on "last");
    `landlock_blocks_dev_create`, `landlock_blocks_proc_write` and
    `landlock_blocks_proc_truncate` (Landlock not applied, via a repacked
    image: the create, write-open and truncate then succeed on odin; the
    EROFS pins stay green); the flagship e2e's `/proc` write-open arm went red
    on its own, its truncate arm was not proved alone; and, for the rootless
    refusal,
    `a_non_enforcing_landlock_is_refused_where_required_or_writable` and
    `only_a_rootless_spec_requires_landlock` (unit pins only: a host with
    Landlock cannot reach `NotEnforced` live).
  - **Measured** on odin (rootless, uid 1000, kernel 7.2.9, 2026-10-17/18):
    the native-Linux and daemon live suites pass with the state dir on a
    `/tmp` tmpfs (`nosuid,nodev`) and on a btrfs home, every
    `PROXENOS_REQUIRE_*` gate set, no deferrals; the full gate passes there.
    The live suites run the prebuilt image's entrypoint; the new one ran live
    in the verifier's repacked image (green).
  - **Fixed here:** `owed/release-readiness/t7/02` (an image changed before
    the fix survives an upgrade that ships the same image; this release ships
    a new one, and its re-unpack first restores owner access to any directory
    a sandbox locked, so the tampered copy is replaced). The wipe runs after
    the native reconcile's kill pass over the restart survivors it can
    identify, pinned by the source-order pin
    `main_wipes_the_base_image_after_the_native_reconcile` (red with the
    unpack moved back first; not a behavioural proof). No live pin is
    possible for the order: a T7e sandbox cannot chmod the image, and a
    host-side re-locker is not killed by reconcile, so it would fail both
    orders. Residual, fail-closed: a survivor reconcile cannot identify is
    orphaned without a kill and can still block the first start.
  - **Not closed:** `owed/release-readiness/t7/01` (libcontainer's mount
    points in the shared image), `owed/release-readiness/t7/03` (the 0.7.x
    bump) and `owed/release-readiness/t7/04` (the fleet gate's live suites
    run a cached image's entrypoint; CI's `linux` job builds the image
    fresh).

*Close texts (2026-10-19, release-readiness/T7g — the referenced form, as
T9's block above: the item below is indexed by `results/T7g.jsonl`,
registered in `results/evidence-registry.json`.)*

- **t7/05 — the per-exec wall time is enforced (owed/release-readiness/t7/05,
  Gate RELEASE)**
  - **What shipped.** `ControlHost::exec_in`, the one exec site on every
    backend, races the exit frame against `ExecCommand.wall_time` (zero
    disables it), with the request's own send counted in the same budget. At
    the deadline it sends that exec SIGTERM, then SIGKILL, waiting up to 5 s
    after each (`EXEC_STOP_GRACE`, the sandbox wall clock's grace). An exit
    frame that has already arrived is taken before any send. The caller is
    released either way with `TerminationReason::WallClockExceeded` and no
    exit code, and the audit gets one
    `sandbox.exec_failed{reason: "wall_clock"}`; the proto had declared that
    reason, but nothing emitted it before. The row's detail says whether the
    exit was observed, and names the case where the request was never
    delivered. No IPC code is added: the timeout is a report, and recipe
    setup maps it to `SetupCommandFailed{sandbox_id, termination}`. In the
    entrypoint, each pipe exec now leads its own process group, and
    `SignalRequest{exec_id}` signals that group only. The group's entry
    lives until the exec's pipes close, so it also reaches a backgrounded
    member that is still holding them. The sandbox-wide arm (`exec_id = 0`)
    is now `kill(-1)` followed by the entrypoint itself.
  - **Deviations.** The kickoff's "send the existing `ControlHost::signal`"
    was dropped. That path is `exec_id = 0`, a `kill(0)` on the entrypoint's
    own group, and the entrypoint's SIGTERM handler exits, so it would have
    ended the sandbox. The operator ruled design A (2026-10-19): the host
    deadline plus a per-exec stop in the entrypoint. In review the operator
    ruled the sandbox-wide signal to be `kill(-1)` plus self, documented as
    now reaching attach sessions and `setsid`'d processes, and the group
    entry to live until the pipes close. The test-client's 30 s default is
    kept and now enforced (changelog). An undelivered request is a
    wall-clock report, not an error: the coordinator ruled this on the
    operator's delegation, superseding the round-1 change.
  - **Pinned by**: the `control_host` unit tests (a silent guest, an exit
    on SIGTERM, the exit frame just before and just after the deadline, a
    zero wall time, a channel closing mid-stop, an undelivered request, an
    exit that arrived before the stop); the entrypoint's Linux tests (a
    per-exec signal ends that exec's tree and spares a sibling; it reaches a
    member that outlives its leader; an unknown id is ignored; the entry's
    lifetime, including its removal on unwind); and the live arm
    `exec_wall_clock::assert_per_exec_wall_clock` on each tier (past the wall
    stopped within one grace, a sibling exec survives, no leftover, one
    `wall_clock` row, and a sandbox-wide SIGKILL reaches a finished exec's
    leftover). The non-author verifiers' splices
    (`transcripts/T7g/results-*.md`) each turned the live arm red. With the
    host deadline spliced out (S1), the past-wall exec ran into each tier's
    host-side test cap: on AVF at `e8e94c11` and `cad77539`, and on odin's
    container and Firecracker arms at `cad77539`. The two odin arms failed
    at the same assertion, `exec_wall_clock.rs:89`, with the adapters'
    differing timeout texts. With the entrypoint's per-exec signal made a
    no-op (S2), the stop was confirmed only after two graces (13.0 s). With
    the sandbox-wide `kill(-1)` reverted to `kill(0)` (S3), the leftover
    survived (count 1). S2 and S3 ran at `e8e94c11`; the entrypoint's
    non-test code is identical at `cad77539`. Each splice had green controls
    on either side.
  - **Measured** at `cad77539`, the last code head, with the deadline to
    the observed exit on a 3 s wall: AVF (the Mac) 1.9 ms; container (odin,
    rootless youki, the base image built from that tree) 1.0 ms;
    Firecracker (odin) 1.8 ms; HCS (mjolnir, from `git archive cad77539`,
    the guest's hashes matching odin's build) 16.7 ms. Every arm also showed
    the sibling surviving, no leftover, one `wall_clock` row, and the
    sandbox-wide SIGKILL. The HCS log's "skipping orphan cleanup" line is
    the guest kernel's EXT4 message about the read-only rootdisk, not a test
    skip.
  - **Residuals** (each one releases the caller, with an honest row):
    `owed/release-readiness/t7/08` (a stop that reaches the entrypoint
    before the exec registered is dropped); an entrypoint older than per-exec
    signals cannot confirm the stop ("the exec may still be running"; only
    the fleet gate's cached image can pair one with this daemon,
    `owed/release-readiness/t7/04`); a process that left its exec's group
    (`setsid`) is out of the per-exec stop's reach, though the sandbox-wide
    signal reaches it.
  - **Status.** Moved to Fixed in `7bbb40a7` (#758), citing the #690 merge
    `437f1f5f`, on the operator's ruling of 2026-10-25 (rr-t7-05-1). That
    ruling sets the fate the record left to the close triage, and
    supersedes the record's note "The owed item t7/05's Status stays Owed;
    its fate is the close triage's"; `results/T7g.jsonl` itself is
    unchanged.
  - **Note, 2026-12-23.** Since #1049 an exec whose captured output is lost
    to a fault of proxd's own returns an error, past its wall time too: the
    caller then gets no `WallClockExceeded` report. The `wall_clock` audit
    row is written first, as before.

*Close texts (2026-10-20, release-readiness/T7f — the referenced form, as
T9's block above: the item below is indexed by `results/T7f.jsonl`,
registered in `results/evidence-registry.json`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
`exec_per_exec_wall_clock` with it. The micro-VM has `live_fc_per_exec_wall_clock`. The
recorded runs stand.*

- **0237 — the Linux container tier is opt-in (future/0237, Gate RELEASE;
  ADR 0038, Proposed)**
  - **What shipped.** A file-only key, `allow_container` under `[sandbox]` in
    `<state_dir>/config.toml`: a bool, absent means `false`, parsed on every
    platform and inert off Linux. On Linux without it, a `Native` (or
    UNSPECIFIED) create refuses `unavailable` at the shared registry door,
    after the capability checks, naming the key, the file and
    `--tier virtualized`. A container-tier recipe launch on Linux without
    the key refuses with the same text before it mints anything or
    reserves the harness folder (review round 1). Only create is gated:
    exec, attach, destroy and list on an existing container row are
    untouched, and the refusal is never a silent move to the VM tier.
    Every recipe builder (the seeds, the
    interactive-broker variant, the `recipe register` shape) requests the
    VM floor, and the CLI defaults to `--tier virtualized` /
    `--kind native-vm`. With the key off, proxd's startup posture is one
    line naming the opt-in (INFO; WARN as root); `proxenos-doctor sandbox`
    prints the rule without reading `config.toml`. The app's "Require
    virtualized" switch defaults on for a new recipe (display only; no new
    config write surface). The tier map, the wire, the 8 error codes and
    the audit kinds do not change.
  - **Deviations.** None from the operator's rulings (2026-10-19). As ruled,
    a read-only bind on Linux needs the key or a read-write bind (the
    micro-VM tier refuses read-only binds, `owed/release-readiness/t7/06`),
    and Linux `--interactive` logs in each launch until harness images land
    (changelog, `harness-recipes.md`). The operator ruled on 2026-10-20 to
    keep the VM-floor defaults on Windows too: a new `--interactive` or app
    recipe there logs in on each launch, and `--tier container` (no key
    needed off Linux) restores the managed folder (ADR 0038's accepted
    cost). The config key, the gate and the test
    rigs' per-test opt-in landed as one commit, since a key-only commit
    fails Linux clippy and a gate-only commit reds every container e2e.
    Superseded in part: since the harness image (2026-10-20)
    `--tier container` no longer restores the managed folder on Windows,
    and since t7/13 (2026-12-22) macOS and Windows refuse to launch a
    container recipe, with or without the key.
    Superseded by ADR 0039, 2026-12-27: the container tier is gone, and with
    it the key, the refusal that names it, `--tier`, the startup line and
    `proxenos-doctor sandbox`. A container request is refused `bad_request`
    (`a_container_create_is_refused_before_the_backend_runs`,
    `a_recipe_whose_kind_does_not_exist_refuses_before_any_mint`), and proxd
    does not start with a `[sandbox]` table (`load_rejects_unknown_key`). The
    micro-VM tier serves a read-only bind since the same day
    (`owed/release-readiness/t7/06`), so no bind has to be made writable. Of
    the pins below, those that no longer exist went with what they pinned.
  - **Pinned by** `a_native_create_refuses_typed_without_the_opt_in`,
    `a_tierless_refusal_names_the_opt_in`,
    `the_registry_gates_native_create_on_the_opt_in`,
    `sandbox_table_resolves_allow_container_and_refuses_unknown_keys`,
    `the_startup_line_follows_the_opt_in`,
    `every_builder_requests_the_vm_floor`,
    `a_container_recipe_without_the_opt_in_refuses_before_any_mint`, the
    doctor's
    `report_per_outcome`, the CLI's `parses_sandbox_create_defaults`, and
    the daemon e2e `sandbox_management_through_ipc` and
    `fc_vm_floor_launch_refusals_bad_request_and_unavailable`. A non-author
    verifier's splices each turned a pin red, green on restore: on the Mac
    the platform-neutral ones (the key's default and its table presence,
    `deny_unknown_fields`, the gate's arms, the refusal text's both arms,
    the posture line's level, the doctor's rule, each builder variant, both
    CLI defaults); on odin the Linux-only ones (the gate call discarded and
    the opt-in clause dropped; the refusal moved before the capability
    check, red at the e2e's permission-denied step; `main.rs` wiring
    `allowed: true` instead of the key; the launch's pre-mint gate result
    discarded).
  - **Measured** on odin (rootless youki): `tools/fleet/remote-gate fast`
    keyless located the 16 container drives that needed the per-test
    opt-in (every red was the new refusal), then passed with them; a grep
    audit found 10 more that self-skip on odin. odin's gate builds without
    the Firecracker tier, so it proves the container path and the refusals,
    not that the new virtualized default boots a VM: the PR's self-hosted
    KVM lanes carry that claim. The review round's two odin runs passed
    every T7f pin. Their one red, `exec_per_exec_wall_clock`, fails the
    same way on odin each time and passes on the PR's hosted `linux` lane.
    It is not caused by T7f: no T7f change touches an exec or stop path.
  - **Residuals.** `owed/release-readiness/t7/10` (the container-off
    startup line is not pinned end to end); the "Firecracker creates no
    user namespace" inference was not measured, so `future/0278` stays
    Gate RELEASE; Linux seats holding container-tier recipe rows refuse
    after the upgrade until the key is set or the rows are re-registered
    (an operator step after merge); measured by T7h (2026-10-21): the
    Firecracker tier creates no user namespace and runs unprofiled under the
    restriction; 0278 stays Gate RELEASE on the operator's ruling of
    2026-10-21.

*Close texts (2026-10-21, release-readiness/T7h — the referenced form, as
T9's block above: the item below is indexed by `results/T7h.jsonl`,
registered in `results/evidence-registry.json`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it the
AppArmor profile that this item shipped. These tests went with it:
`the_apparmor_label_is_shipped_only_on_the_exact_label`,
`the_apparmor_relabel_is_rootless_under_the_restriction_only`,
`the_userns_caveat_drops_only_under_the_shipped_profile`,
`a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause`,
`the_apparmor_profile_fills_only_a_plain_absolute_path` and
`deploy_bundled_copies_writes_the_apparmor_profile_and_drops_a_stale_one`. Nothing takes
their place: a micro-VM needs no such profile (`rr-container-tier-removed-2`). The
recorded runs stand.*

- **0278 — an AppArmor profile granting proxd `userns` (T7, Gate RELEASE)**
  - **What shipped.** `assets/apparmor/proxd`: `flags=(unconfined)` +
    `userns`, attached by path through `@{proxd_paths}`
    (`/{usr/,usr/local/}bin/proxd`), `abi <abi/4.0>`. The AppImage carries it
    as a template (`usr/share/proxenos/apparmor/proxd`); `deploy_unit` writes
    it to `<state_dir>/apparmor/proxd` with the stable proxd's resolved path
    appended (`apparmor_profile_for`: only a path of `[A-Za-z0-9/._+- ]`, a
    stale copy removed; a failure logs one warning and never fails the
    deploy), for the user to load with two sudo lines. proxd reads
    its own AppArmor label at each create (`HostFacts.apparmor_label`): the
    "likely cause" relabel and the startup caveat hold unless the label is
    exactly `proxd (unconfined)`; the doctor, which reads its own label,
    keeps its WARN; both name the load lines.
  - **Deviations.** Measured on Ubuntu 26.04.1 (kernel 7.0, AppArmor 5.0.2),
    not 24.04: inside "24.04+"; `abi <abi/4.0>` so 24.04's AppArmor 4.0
    parses it, unmeasured there. The grant names the installing user's
    stable path, not `@{HOME}` (operator ruling, 2026-10-21). A path outside
    the plain set gets no file. `docs/future/0279` stays Open (the label
    read narrows the hint without the probe).
  - **Pinned by**, each red under a non-author verifier's splice on the
    Linux VM (two rounds, 23 splices, every file restored and
    sha256-checked): `the_apparmor_label_is_shipped_only_on_the_exact_label`
    (a `starts_with("proxd")` match, a dropped trim, a `\n`-only trim, None
    read as Unconfined); `the_apparmor_relabel_is_rootless_under_the_restriction_only`
    (the label ignored, the unconfined-only rule, `!f.root` dropped);
    `the_userns_caveat_drops_only_under_the_shipped_profile` (classify
    ignoring the label, the unconfined-only rule);
    `a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause`
    (the label ignored, the unconfined-only rule, an inline sysctl check at
    the create site, the profile-file filter broken both ways);
    `the_apparmor_profile_fills_only_a_plain_absolute_path` and
    `deploy_bundled_copies_writes_the_apparmor_profile_and_drops_a_stale_one`
    (accepting `,`, any character but `"`, no quotes, a relative path, no
    marker check, a stale profile kept, mode 0600, the template unfilled).
    The resolved-path fill, the unreadable template and the non-fatal profile
    step (review round 1) are pinned by three cases of the deploy test; their
    splice proof is recorded in `results/T7h.jsonl`.
  - **Measured** on the Ubuntu 26.04.1 VM (rootless, a `systemd --user`
    proxd at the AppImage stable path, sysctl 1, 2026-10-21;
    `results/transcripts/T7h/`): the default virtualized create and an exec
    run unprofiled, proxd and the VMM in the initial user namespace, no
    AppArmor denial; container tier on and unprofiled, the create refuses
    `unavailable` (`userns_create` → `unprivileged_userns`, `capable
    sys_admin` DENIED); sysctl 0 lifts it (control); with the filled profile
    loaded by the two printed lines, proxd reads `proxd (unconfined)`, the
    startup line is the clean INFO line, and the container create succeeds
    (init's tmpfs and `proc` mounts in a non-initial user namespace); the
    label survives the temp + rename refresh; a libcontainer failure under
    the profile reads `internal`, the same failure unprofiled the hedged
    hint with the file's install lines (the fill emulated with the app's
    rule; the app's own path unit-tested). The full gate passes on odin.
  - **Residuals.** `owed/release-readiness/t7/18` (the app does not show the
    posture); `owed/release-readiness/t7/19` (one AppImage run on a desktop
    Ubuntu 24.04+ host before release); `owed/release-readiness/t7/20` (the
    startup caveat names the profile file where none exists); Ubuntu 24.04
    unmeasured; a second Proxenos user adds their path line to the installed
    file by hand (re-running the install line replaces the first user's
    profile), and an external proxd at another path or a non-plain path adds
    the attachment by hand; the file is writable by anything running as the
    user before they load it with sudo (loading it trusts their own account,
    like any sudo step they run); an installed `/etc` copy does not follow a
    later release; processes proxd starts inherit the grant (the sandbox's
    seccomp and capability drop still refuse `unshare`/`mount` inside); the
    attached binary `<state_dir>/bin/proxd` is writable by its user, so code
    running as that user can use the grant by replacing it (for that user's
    processes the profile is no narrower than the sysctl; for other users'
    it is); the exact-label rule trusts any profile named `proxd` with
    `flags=(unconfined)`, so a user's own such profile without `userns`
    reads as the shipped one and the hint and caveat stay quiet.
    *Note (2026-12-31): `t7/18` is fixed: the app shows in Setup why a Linux computer
    cannot start a sandbox.*

*Close texts (2026-10-21, release-readiness/T7i — the referenced form, as
T9's block above: the item below is indexed by `results/T7i.jsonl`,
registered in `results/evidence-registry.json`. "Operator" marks the
operator's ruling of 2026-10-21, a dated paraphrase.)*

- **0118 — a failed wall-clock stop no longer retires a live macOS or Windows
  sandbox (future/0118, the macOS and Windows arms)**
  - **What shipped.** Both supervisors follow T7a's native-Linux rule. Each
    attempt takes the gate and rechecks `destroy_owns_cleanup`. Only an
    observed stop closes the row: AVF's `stop()` returning `Ok`, or the HCS
    helper's `shutdown_uvm` `Ok`. An unconfirmed attempt records and releases
    nothing, logs one WARN and retries on the shared `wall_clock_retry_backoff`
    (moved to `backend/gate.rs`; 10 s, doubling to 300 s, unlimited). HCS
    flushes the harness image before every attempt, outside the gate; its
    confirmed stop releases the image's lock and ACE and now aborts the UVM's
    accept loops (a pre-existing leak, folded in by operator ruling). On AVF a
    later observation records by the operator's precedence: the `Error` state,
    then the Paused reason, then `WallClockExceeded` if any attempt sent the
    stop, else `Graceful`. `Paused` is not terminal while a stop is enforced.
  - **Deviations.** Operator: the Windows helper-call timeout is deferred to
    future/0090 (0118's timeout acceptance descoped; *update, 2026-12-23, #1051,
    rr-helper-stop-deadline-1: a stop gives up after 90 s, and only a create and
    a start stay deferred; since 2026-12-26, #1117, rr-operator-vm-stop-deadline-1:
    after 120 s*); the native-Linux pidfd
    residual is an accepted risk; the HCS observation is only as truthful as
    the helper (owed/release-readiness/t6/04). There is no hermetic macOS
    `destroy()` call, since an unsigned test builds no AVF VM: the destroy-side
    orderings are pinned at the gate, and the live AVF leg covers the wiring.

    (2026-11-01, appended after the Deviations bullet, no line of the close text
    removed; it replaces the branch's own earlier parenthetical in What shipped,
    which never reached `main`: #796's
    third-delta fix `80699efa`, ruled rr-avf-port-s2-8 (1) by the operator,
    gave the AVF precedence a step between `WallClockExceeded` and `Graceful`
    — `Killed { 9 }` when an unconfirmed `destroy()`'s stop is known to have
    gone out, `ExitGate.destroy_signalled`, the native-Linux hint this tier
    had carried no analog of. Its fourth-delta fix `6b68a9a7` made the arm that records a stop the
    guard found already made use this attempt's trigger, inside the
    precedence stated above; its fifth-delta ruling, rr-avf-port-s2-14 (2),
    kept that precedence on every arm — the Paused reason above a destroy's
    hint — and pinned it. Item 1 of the port's S3, by the operator's rulings of
    2026-11-01 (the structure, relayed by proxenos-cf; rr-avf-port-s3-1, option
    1, for the rows), moved the whole order into one pure function,
    `vm_supervisor_task::exit_reason`, pinned by `exit_reason_table`: any read
    of the supervisor's loop that saw `Paused` now counts and stays counted,
    where the Paused reason
    above was the cause of the first attempt, so a pause seen with no attempt
    started, or after a failed wall-clock attempt, also records it. That a
    Paused VM can be stopped is assumed, not measured. The close text above is
    verbatim.)

    (2026-11-01, appended, rulings rr-avf-port-s3-1 and rr-avf-port-s3-5: a pause
    that later resumes still counts, and the change reaches the macOS row's
    `termination_reason` and `sandbox.unexpected_termination`. "The precedence
    table" in the Pins bullet below is
    `a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason`, five
    rows at the close, row 2 the sticky one; it is not the later
    `observed_reason_precedence_table`, which this branch added and removed. T7i's
    macOS splices, re-authored where the code moved, re-ran at `f082987d` on the
    pins that bullet names (T13i `splices/BATCH.md` rows 90-101): finalize-on-error
    restored, five red (`20261102-072408Z-77350-000000`, `20261102-072459Z-78691-000000`,
    `20261102-072550Z-79868-000000`, `20261102-072639Z-81002-000000`,
    `20261102-072708Z-81734-000000`); the Paused arm removed, the last red
    (`20261102-072740Z-82566-000000`); "sent" made non-sticky, the table red
    (`20261102-072814Z-83371-000000`); the deadline read discarded, the expression
    the close spliced having become the re-read's arm,
    `a_vm_paused_at_the_wall_clock_records_the_paused_reason` red 5 of 5
    (`20261102-072848Z-84192-000000`, `20261102-072922Z-85000-000000`,
    `20261102-072954Z-85799-000000`, `20261102-073026Z-86656-000000`,
    `20261102-073058Z-87577-000000`). `results/T7i.jsonl` stays at its rev.)
  - **Pins, proved to discriminate.** Windows (mjolnir, a non-author
    verifier): finalize-on-error restored ⇒
    `an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active`,
    `repeated_hcs_wall_clock_attempts_close_the_row_once` and
    `destroy_after_an_unconfirmed_hcs_wall_clock_stop_owns_the_row` red, the
    ordering pin `an_hcs_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row`
    green by design; the accept-loop abort removed ⇒ the release check red.
    macOS (mac-dev, a non-author verifier): finalize-on-error restored ⇒
    `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active`,
    `repeated_avf_wall_clock_attempts_close_the_row_once`,
    `a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason`,
    `a_destroy_claim_between_avf_attempts_owns_the_row` and
    `a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason` red; the
    Paused arm removed ⇒ the last red (after its no-second-stop check was
    added); "sent" made non-sticky ⇒ the precedence table red; the review
    round's Paused-at-the-deadline arm removed ⇒
    `a_vm_paused_at_the_wall_clock_records_the_paused_reason` red (5 of 5).
    Every revert green. The live leg: `vm_wall_clock_exit_cancels_agent_listener` under
    `scripts/gate.sh avf`.
  - **Supersedes.** Supersedes HarnessImage's D17, and H3's wall-clock
    clause: the wall-clock arm keeps its entry and retries; D6 holds as
    written (the wall-clock arm is now a path that keeps its entry).
  - **Owed.** The harness image's release still blocks an async worker on
    every path (destroy's, the wall-clock arm's, a failed create's): a
    fix built in this PR was reverted after its review, and the gap is
    `owed/release-readiness/t7/24`.

*Close texts (2026-10-18, release-readiness/T9r — the referenced form, as
T9's block above: the items below are indexed by `results/T9r.jsonl`,
registered in `results/evidence-registry.json`.)*

- **0183 — the Firecracker rootdisk's per-build difference: cause measured,
  fixed on the host where it occurred** On odin the variance was
  `mkfs.ext4 -d` copying the builder container's `security.selinux` label,
  whose MCS categories podman picks at random per run, into every inode;
  `diff -rq` cannot see xattrs. The entrypoint, 0183's recorded cause, was
  identical build to build (`ce5b2a86…`, two hand builds and four images)
  and its 2026-10-01 difference did not reproduce. Shipped (`98cbc0cc`):
  `-E …,no_copy_xattrs` in the Firecracker and Windows guest scripts.
  Proof on odin, same tree, warm layer cache: without the flag, rootdisks
  `45d38e76…` / `1b0f5bf6…` and Windows raw ext4s `ddf29d07…` /
  `cd3af445…`; with it, `7fcba271…` (three builds) and `b7d5cde3…` (three
  builds); `debugfs ea_list` over every path finds 11,843 (FC) and 8,854
  (Windows) `security.selinux` and no other xattr before, 0 after. Hosted CI
  never had the variance: no SELinux; the 0.29.0 close bundle's guest
  (`237e1bac…`) carries 0 xattrs, and `guest-image-firecracker` printed
  `d869c867…` in six runs of three commits on 2026-10-16 and again on this
  PR's head after the fix, with the kernel rebuilt from source equal to the
  pin. Deviations: the fix covers the Windows guest too (same recipe, its
  own measured pair); the macOS guest is untouched (no label there); the
  seat-side benefit the kickoff assumed does not exist (CI-built bundles
  never varied by this cause), so the changelog claims SELinux-host builds
  only. Cross-host differences remain (owed t9/03). Dated, not replayed:
  no CI lane builds the guest twice (owed t9/01).
- **REL-5 — the byte-honesty control is run and recorded; REL-5 stays open**
  The AVF control has run on thor (native arm64, Docker Desktop 29.8.2, tree
  `36116b62`). Two `--no-cache` builds differ like CI's emulated pair did:
  `initrd.img` `28622a15…` / `33e37c34…`, `rootdisk.raw` `5e78c7e6…` /
  `0be6805a…`, `vmlinuz` `56c8140b…` both. A cache-warm pair is identical
  (`5746d072…`). The cold pair differs in `/etc/machine-id` (the one
  differing rootdisk file) and in the initrd's newc inode numbers
  (`mkinitramfs` runs without `SOURCE_DATE_EPOCH`, so without `cpio
  --reproducible`). So emulation is not the cause, and an arm64 runner
  alone would not make a tag byte-honest. The tag procedure, the recipe fix
  (owed t9/02) and an apt snapshot pin are the operator's (Q1, Q5), so
  REL-5 stays open: DMG/AppImage from `release.yml` and the AppImage
  signing are untouched. `docs/build/base-image.md` §Reproducibility states
  the measured per-host contract.

  Record: `results/T9r.jsonl`. Owed, never futures:
  `owed/release-readiness/t9/01` (a CI double-build check),
  `/02` (the AVF cold-build variance), `/03` (cross-host differences).

  [Ruled by the operator, 2026-10-18 (paraphrased; after this block's rev):
  Q1, dev builds take no apt snapshot pin, and a release tag either pins
  `snapshot.debian.org` for its own build or publishes its shas within the
  mirror window, chosen with REL-5's tag procedure. Q5, the macOS guest gets
  the recipe fix in owed t9/02, not an arm64 runner. REL-5 stays open.]

  [2026-12-27: a release builds the macOS guest on an arm64 runner after all,
  approved by the operator with the plan for rebuildable guests
  (`rr-253-answer-1`, owed t9/163). The recipe fix stays.]

*Close texts (2026-10-18, release-readiness/T13 — the referenced form, as
T9's block above: the item below is indexed by `results/T13.jsonl`,
registered in `results/evidence-registry.json`.)*

- **0129 — a moved door no longer leaves the frozen `IdentityAgent` line
  pointing at nothing unannounced (T13, the SSH door batch)** On Unix,
  `dial` derives the door from the socket path it is about to dial (the
  derivation `enable` wrote the line from) and compares it with the live
  `IdentityAgent` value of `$HOME/.ssh/config.d/proxenos`. On a mismatch it
  prints one stderr line naming both paths, `enable --force
  --identity-agent` with the hook's flags, and `enable --force` to drop the
  line. Compared as paths, never resolved, and only an absolute value (a
  hand-set `none` is silent). Best effort: no failure, no exit-code change,
  `known-hosts` silent. A co-firing stale-template line gains `--force`.
  Windows compares nothing.

  Deviation: the comparison is `dial`-side over the `HOME` include (#565's
  read), not the future's hook-carried door, which is owed
  (`owed/release-readiness/t13/01`). Residuals: future/0139's other
  include, an earlier operator `IdentityAgent`, a closed door at the same
  path. Design rulings Q1–Q5 by the rr-arbiter, 2026-10-18, accepted by the
  operator the same day with the line's wording.

  Pinned by `moved_door_table`, `moved_door_never_follows_a_symlink`,
  `a_stale_include_asks_for_force_only_when_its_door_moved` and
  `dial_warns_about_a_moved_door_and_proceeds`, each red under a hand
  splice: S1–S5 and S6b @5a3a16a7, S6a @ebe04039, S7 @60560571, S3 again
  @55d2d769 (the comparison removed, inverted, the `--force` clause
  dropped, the door not passed, the stale line dropped, both canonicalizing
  forms, the absolute-value filter dropped), on the Mac.

  Record: `results/T13.jsonl`.

*Close texts (2026-10-19, release-readiness/T13b — the referenced form, as
T9's block above: the item below is indexed by `results/T13b.jsonl`,
registered in `results/evidence-registry.json`.)*

- **0073 — a sandbox whose launching session closed is ended from the CLI by
  any owner session; the authority fork carries an accepted-risk line (T13,
  the sandbox-lifecycle batch)** `sandbox destroy` and `sandbox signal` with
  no `--lifecycle-cap` look up the calling session's first live
  `sandbox_lifecycle` capability (`ListCapabilities{scope: "session"}`, the
  rule of the app's `session_cap` and the client's `pool_manage_cap`); a
  one-shot CLI process's session holds exactly the seeded
  `owner.sandbox_lifecycle.session.*`. No daemon, proto or audit change:
  destroy and signal already check the owner plus SOME lifecycle capability
  the calling session holds, never the creator's, and record it in the
  existing `capability.checked` and `sandbox.destroyed` rows, which name the
  destroying session's capability (operator's plan answers, 2026-10-19). The
  authority fork (0073's options 1 and 2) is not built: an accepted-risk
  line under REL-9 (operator, 2026-10-18; wording corrected 2026-10-19).

  Deviation: the plan's shared `session_cap` helper became a per-kind
  `sandbox_lifecycle_cap`, the client's idiom; a round-1 owner-label filter
  (`654af9bb`) was reverted after the delta review (`f6e8161b`, rule F,
  operator 2026-10-19). Owed: `owed/release-readiness/t13/03` (a dead
  client's session waits on its in-flight exec), `/04` (a revoke does not
  end an open egress tunnel), `/09` (the app's cached lifecycle capability
  can be a launch's).

  Pinned by `a_later_owner_session_destroys_an_orphan_with_its_own_lifecycle_capability`
  (kernel integration), red under a hand splice that also requires the
  calling session to be the sandbox's `created_by_session`; and by the CLI's
  `without_the_flag_both_doors_use_the_sessions_live_lifecycle_capability`,
  `without_a_held_lifecycle_capability_nothing_is_sent`,
  `an_explicit_flag_is_sent_as_given_without_discovery` and
  `sandbox_destroy_and_signal_take_an_optional_lifecycle_cap`, red under
  hand splices (the `!revoked` filter dropped, the explicit flag ignored,
  the flag required) — all @7a365f09, by a non-author verifier, on the Mac.
  Live on AVF (mac-dev, the CLI built at 7a365f09): a `--keep` launch's
  orphan refused its own launch capability `revoked`, then a fresh
  process's no-flag destroy closed it, with `sandbox.destroyed` naming that
  session's owner capability.

  Record: `results/T13b.jsonl`.

*Close texts (2026-10-20, release-readiness/HarnessImage — the referenced form,
as T9's block above: the items below are indexed by
`results/HarnessImage.jsonl`, registered in `results/evidence-registry.json`.
The ids are the build's own: R and H are the operator's design rulings of
2026-10-20, M review 2's accepted requirements, Q the design's question
rulings, D and P′ the build plan's decisions, N its normative lines, plus
owed t7/09. "Operator" marks the operator's ruling (a dated paraphrase; the
verbatim record is private); "arbiter" marks the release-readiness arbiter's
away-mode ruling, which stands unless the operator vetoes it. Instrument:
the Firecracker live legs and splices ran on odin at `a618387d`'s code (the
`df5ba198` tree), on a guest built from that tree (vmlinux `d3ecb779…`,
archive `8ac97e40…`; VMM v1.16.2, the pin); the HCS legs ran on mjolnir at
`a618387d` through an in-process driver, since the product proxd binds the
live seat's pipe, on a Windows guest built on odin from that tree. Neither
re-ran at the rev; a second non-author verifier's splices (M5 on the Mac;
D13 and the guest syncs on odin, with guests rebuilt from the spliced
tree) ran at `72a2c1ee` itself. After `a618387d` the code changes are `cmdline.rs` (one
hoisted literal), `native_windows_vm.rs` (F1's delete, `{e:#}`, one WARN
text), the kernel's directory prepare (one helper), the daemon rig's HOME,
two test cfgs and doc comments; the entrypoint source is identical.)*

- **R1 — every proxd stop flushes the image first, bounded, then kills
  (design ruling R1)** Shipped: control frames `flush_request = 19` /
  `flush_reply = 20` (correlated by `flush_id`, a stale reply ignored, the
  guest's text bounded and escaped) and `ControlHost`'s flush, sent only
  when the spec carries an image, inside the stop's own future, with a 2 s
  bound (P1′) that covers the enqueue; a timeout, a guest error or a dead
  channel WARNs once and the kill goes on. Firecracker calls it from
  `close_vm` (destroy and the audit-append rollback) and the wall-clock arm
  (skipped when destroy already owns the cleanup); HCS from destroy and its
  wall-clock arm. The lock is released only after the flush and an
  observed VMM or UVM exit. Deviation: "the last exec ending" stops nothing
  today, so it is read as B3 (D10); the app's stop is the `SandboxDestroy`
  RPC, covered by construction; Firecracker's create rollback before the
  handshake has no flush (D16). Pin:
  `live_fc_harness_image_persists_unsynced_writes_across_a_destroy`, first
  found NON-discriminating: a non-author verifier on odin spliced the flush
  out of `close_vm` and the test stayed GREEN, because B3's exec-end sync
  had already landed every write. Reshaped in `df5ba198` (test-only) with a
  `late` write 0.3 s after its exec ended and the destroy at 0.8 s, so only
  the flush can save it; a fresh non-author verifier then turned it RED 5/5
  with the flush spliced out ("cat: /harness/late: No such file or
  directory"), GREEN 3/3 before and 3/3 after the restore (by sha256). The
  flush's unit tests (`a_flush_completes_on_its_own_reply`,
  `a_stale_flush_reply_never_satisfies_a_later_flush`,
  `a_channel_closing_before_the_reply_ends_the_flush`,
  `a_full_outgoing_queue_times_the_flush_out`,
  `a_guest_flush_error_is_bounded_and_escaped`) carry no splice proof.
  Measured on mjolnir: the same `late` write survived an HCS destroy (flush
  6 ms), and the wall-clock arm flushed in 13 ms.
- **R3 — the Firecracker harness drive caches Writeback (design ruling
  R3)** Shipped: the second drive `harness` (rw, never root) carries
  `"cache_type": "Writeback"`, so the guest's `syncfs` reaches the image
  file. Deviation: none. No discriminating pin: no test asserts the cache
  type and no splice of it ran.
- **R6 — the VMM is the image lock's only holder (design ruling R6)**
  Shipped: `open_and_lock` takes `flock(LOCK_EX|LOCK_NB)` before its one
  `fstat` (review round 2's R2-6), the VMM inherits the descriptor through
  the one `pre_exec` (D13), proxd closes its copy, and the drive is
  attached through `/proc/self/fd/<n>`; the lock goes with the VMM's death,
  so an unconfirmed destroy keeps it held. Deviation: none. Pin:
  `live_fc_the_running_vmm_alone_holds_the_image_lock` (held while the VM
  runs; no proxd descriptor on the image by a `/proc/self/fd` scan; a
  second create refused "another sandbox or another proxd"; free after the
  destroy), PASS on odin (1.09 s); a non-author verifier's splice in which
  proxd keeps its descriptor turned it RED ("proxd closed its copy: the
  VMM is the only holder"). The plan's unconfirmed-destroy and two-daemon
  reconcile arms are not in that test: no Firecracker pin for them.
- **R7 — the harness image on the VM tiers (design ruling R7)** Shipped in
  PR A on Linux Firecracker and Windows HCS, both kinds; the Linux
  container keeps the managed folder (N11 as approved). Deviation: macOS
  AVF is NOT in PR A; it keeps its virtio-fs folder until its own build and
  security review (D3). Pin: `launch_realization_is_per_role` (the tier ×
  kind × role × path × axis table) and
  `harness_image_platform_door_admits_firecracker_and_hcs_only`; no splice
  ran on either.
  Superseded in part by t7/13, 2026-12-22: Windows refuses a `Native`
  launch, so only a `NativeVm` recipe gets the image there.
- **H1 — a failed setup keeps its sandbox and image, and the relaunch
  refusal names the holder and the destroy command (design ruling H1)**
  Shipped with D11's text; the image is reserved in `HarnessFolderHolds`,
  keyed on its path, before any mint. Deviation: on the image tiers the
  refusal drops the "explicit harness path" way-outs (D5). Pin:
  `a_failed_setup_keeps_the_image_and_names_the_destroy_command`,
  `a_second_image_launch_is_refused_naming_the_holder_and_the_destroy_command`,
  `image_refusals_name_the_destroy_command_and_never_an_explicit_path`; no
  discriminating pin (no splice ran).
- **H2 — vmwp's sharing violation is not mapped (design ruling H2)**
  Shipped: nothing maps it. Measured on mjolnir: with proxd killed, the UVM
  kept running, the image's lock died with the process, and only vmwp's own
  open guarded the file until the restart's reconcile shut the UVM down.
  Deviation: none. No pin.
- **H3 — the per-VM ACE is revoked on every exit path, with a reconcile
  sweep (design ruling H3)** Shipped: proxd itself grants
  `S-1-5-83-1-<GUID>` (never the helper) and revokes it on a create
  failure, a start failure, destroy and the wall-clock arm; a failed
  shutdown strands it with the hold (D6, and its update of 2026-12-23). The sweep touches only exact
  `<collection>\<uuid>\harness_image.vhdx` paths, opened no-follow, only
  images this proxd can lock, and is skipped when reconcile is degraded.
  Unit: `vm_aces_are_granted_revoked_and_swept`,
  `the_ace_sweep_strips_free_images_and_leaves_held_ones`,
  `the_sweep_touches_only_exact_image_paths`,
  `only_per_vm_accounts_match_the_sweep_predicate`. Measured on mjolnir:
  exactly one per-VM ACE while a VM ran and none after a destroy, the wall
  clock, a failed create, a failed start and a guest reset; after a killed
  proxd the restart's sweep removed the stale ACE and left the one on an
  image a second proxd held. Deviation: none. No discriminating pin: the
  plan's ACE-revoke splice was not run.
- **H4 — the HCS lock is a READ handle plus an exclusive one-byte
  LockFileEx (design ruling H4)** Shipped: `ImageLock` (sharing read and
  write, never delete; the byte at `0x7FFFFFFF_FFFFFFFE`), held from before
  the attach to the observed stop (D6). Unit: `create_lock_and_adopt`.
  Measured on mjolnir: vmwp attached with the lock held, a second acquire
  was refused in use, and the next launch locked 2 ms after the destroy
  returned. Deviation: none. No discriminating pin (no splice ran).
- **H5 — the HCS helper stays LocalSystem (design ruling H5)** Shipped: no
  change to the helper's identity (owed `t6/01` and `t9/05`, filed before
  this build); M5 is the defense in depth. Deviation: none. No pin.
- **M2 — the image's open discipline (review 2's M2)** Shipped: Firecracker
  opens no-follow, creates exclusive and no-follow at 0600, and refuses a
  symlink, a non-regular file, a foreign owner, a second link, a loose mode
  or a wrong size, every check read from one `fstat` under the lock; HCS
  checks the adopt path on the locked handle (no reparse point, the user's
  owner SID, one link, a protected DACL, a dynamic VHDX with no parent,
  8 GiB). Both attach through the locked descriptor or handle. Unit:
  `create_then_adopt`, `a_planted_or_altered_image_is_refused`,
  `a_held_image_is_refused_until_its_holder_closes`,
  `create_lock_and_adopt`. Measured on mjolnir: the adopt check ran under
  the lock (1.48 ms unelevated), and a 4 GiB expectation was refused.
  Deviation: none. No discriminating pin (no splice ran).
- **M4 — no host component mounts or interprets the image's filesystem
  (review 2's M4)** Shipped as N3's and N8's wording, which names
  antivirus reading the bytes and, on HCS, the VHDX driver parsing the
  container. Doc text; no pin.
- **M5 — the LocalSystem helper refuses a disk the connecting principal
  does not own (review 2's M5, with its N2)** Shipped: `check_disk_owners`
  (only the read-only LUN-0 rootdisk is exempt) and, on the operator's
  ruling to build it (2026-10-20), a strict document reader: no repeated
  key at any depth (compared ignoring ASCII case, the arbiter's tightening,
  rr-hib-16), no non-ASCII key (R2-4, arbiter rr-hib-18), only the
  `Devices` keys proxd emits, and no case variant on the read path. The
  image's descriptor is a protected DACL with an explicit owner plus
  SYSTEM `READ_CONTROL` only (review 2's N2; the operator ruled the HCS
  deviations as built, 2026-10-20). Unit:
  `a_disk_the_peer_does_not_own_is_refused`,
  `a_disk_smuggled_past_the_scsi_reading_is_refused`,
  `a_builder_document_is_admitted_end_to_end`,
  `only_the_read_only_boot_disk_is_exempt`,
  `a_repeated_key_anywhere_is_refused`,
  `a_device_outside_the_allow_list_is_refused`,
  `a_key_on_the_read_path_in_another_case_is_refused`,
  `a_non_ascii_key_is_refused`,
  `the_device_allow_list_is_exactly_what_the_builder_emits`,
  `the_image_descriptor_is_owner_only_and_protected`. Proved to
  discriminate by a non-author verifier's hand splices at `72a2c1ee` (the
  Mac, one at a time, each restored by sha256): the strict pass skipped
  turns 4 tests red (`a_repeated_key_anywhere_is_refused`,
  `a_non_ascii_key_is_refused`, `a_device_outside_the_allow_list_is_refused`,
  `a_disk_smuggled_past_the_scsi_reading_is_refused`); the allow-list
  skipped, 2; a case-sensitive repeat check, 2; a case-sensitive `field`,
  1 (`a_key_on_the_read_path_in_another_case_is_refused`); the non-ASCII
  refusal dropped, 1 (`a_non_ascii_key_is_refused`).
  Measured on mjolnir against the LocalSystem service running the branch's
  helper: the user's image at LUN 1 beside the rootdisk was admitted; a
  SYSTEM-owned file, a `VirtualPMem` device and a repeated `Scsi` key were
  refused; and an image without the `(A;;RC;;;SY)` ACE was refused ("its
  owner cannot be read"), so that ACE is measured REQUIRED, no longer
  assumed. Residuals: owed `t6/02` and `t6/03` (arbiter, rr-hib-16).
- **Q1 — the host no longer browses the harness home on the image tiers
  (design ruling Q1)** Shipped as accepted and disclosed in the changelog;
  Windows `Native`'s managed `harness/` folder is unused, kept, never
  deleted. The speed margin is the design measurement's (a Firecracker
  relaunch takes 6.58 s on the image against 11.44 s on tmpfs,
  `results/transcripts/HarnessImage/summary.txt`), not re-measured by this
  build. No pin.
- **Q2 — purge is a manual delete (design ruling Q2)** Shipped: "delete it
  to reset" in the refusals, the changelog and N8; removing a recipe keeps
  its file; the reset action and the inspector stay owed (`t4/05`,
  `t4/07`). Deviation: none. No pin.
- **Q3 — the guest formats only on the host's new, the image is 8 GiB
  sparse, and e2fsck runs before every mount (design ruling Q3)** Shipped:
  the host decides `new` from its own facts (created this launch; on
  Firecracker also zero allocated blocks; on HCS only created this launch,
  D7) and passes the filesystem UUID and hash seed it minted; the guest
  runs `mke2fs` only then and `e2fsck -p` before every mount, and never
  formats for a missing magic; the image is 8 GiB sparse with no growth
  (owed `t4/06`) and never NTFS-sparse (on mjolnir the VHDX's only
  attribute is Archive). Unit: `create_then_adopt`,
  `a_never_written_image_is_formatted_again`. Proved to discriminate: a
  non-author verifier on odin forced `new` on every launch and the reshaped
  `live_fc_harness_image_persists_unsynced_writes_across_a_destroy` turned
  RED (the marker gone: reformatted). Measured on mjolnir: `new`, then
  `old` with the fsck run, and the marker and 200 files survived.
  Deviation: none.
- **Q5 — no migration (design ruling Q5)** Shipped: nothing moves a folder
  into an image; the old managed folders stay where they are. No pin.
- **Q6 — the image claims no allow_writable_binds, and a lifecycle without
  the axis gets guest tmpfs (design ruling Q6)** Shipped:
  `Mount::HarnessImage { image, guest }`, the realization string `image`,
  the file `harness_image` (`harness_image.vhdx` on HCS, whose worker takes
  the format from the extension), produced only by `resolve_launch` from
  the recipe id; `has_writable_bind` does not count it. The operator kept
  Q6 as ruled at the plan's greenlight (2026-10-20) and had a side agent's
  objection recorded as the trigger to revisit it once a non-owner launcher
  is designed (N4). Pins:
  `an_image_tier_launch_mounts_the_recipes_image_and_claims_no_axis`,
  `launch_realization_is_per_role` (its axis-false rows),
  `mount_records_maps_the_harness_image`, `image_path_per_platform`,
  `plan_image_places_the_image_beside_the_folder`; no splice ran.
- **Q7 — the runbook's login text (design ruling Q7)** Shipped as N14.
  Doc text; no pin.
- **Q9 — the seeded setups skip the install when the harness is there
  (design ruling Q9)** Shipped: pi and opencode compare `--version` with
  their pin; Claude Code, unpinned, compares with the registry's latest
  through `npm view` (`--fetch-retries=0 --fetch-timeout=15000`; offline, a
  working install is kept), which the operator ruled as built
  (2026-10-20); the same seed generation, no new sentinel. Pins:
  `skip_if_installed_runs_the_install_only_when_the_pin_is_not_there`,
  `the_claude_code_setup_tracks_the_registrys_latest`,
  `the_seeded_setups_check_before_they_install`, driving fake binaries (a
  torn binary exiting 139 and an offline registry included); no splice ran.
  Measured on odin: `pi --version` prints 0.80.2, `opencode --version`
  1.17.11 and `claude --version` 2.1.305 (Claude Code), the forms the
  checks parse. Not measured: the per-launch cost of `npm view`.
  *Note (2026-12-28): for pi and opencode the version is a minimum now, so a
  newer one stays. The first and the third test above went with the exact pin;
  `a_newer_harness_stays_and_an_older_one_is_replaced`,
  `opencode_1_is_removed_before_opencode_2_is_installed` and
  `the_claude_code_setup_checks_before_it_installs` stand in their place. Every
  test that runs a pi or opencode setup, the first two among them, needs `node`
  and npm's `semver`. CI's macOS job requires them; the Linux job passes
  without them, and checks nothing then. In #1158's own CI the Linux job took 6
  to 7 ms for each of the nine and so did not run them (job 162182235075); the
  macOS job did. Until the Linux job has `node` and `semver`, the first two pins
  count only in the macOS job.*
- **Q10 — the image is not encrypted in this build (design ruling Q10)**
  Shipped: plaintext ext4 blocks, disclosed in the custody table and the
  changelog; owed `t4/04`. No pin.
- **D1 — PR A carries the core, Firecracker and HCS; AVF has its own branch
  (D1)** Operator (2026-10-20). Shipped: #701, opened ready; AVF is on the
  local branch `release-readiness/harness-image-build-avf`, whose PR opens
  after PR A merges (no stacked PRs). No pin.
- **D2 — PR A's merge waits for the 0268 seat switch (D2, design ruling
  Q4)** Operator (2026-10-20); #701's merge is held. No pin.
  *#701 merged on 2026-10-21. The wipe at the 0268 switch is no longer a
  condition of `future/0268` since 2026-12-28 (rr-recipe-kinds-list-1).*
- **D3 — macOS AVF keeps its virtio-fs folder in PR A (D3)** Operator
  (2026-10-20), option (b): no `arcbox-vz` exposes a format-naming attach,
  so R4's attach is not built. R5's `try_lock`, the AVF realization row,
  the macOS guest's e2fsprogs, D9's shutdown flush and D18 (b) go on the
  AVF branch; (a) a Swift shim and (c) NBD served by proxd go to its
  security review; N2 is not made. Nothing here closes an AVF item. Pin:
  the AVF `HostBind` rows of `launch_realization_is_per_role`; no splice.
- **D4 — launch_realization takes the writable axis (D4)** Operator
  (2026-10-20). Shipped: `launch_realization(linux, windows, kind, role,
  path_supplied, writable_axis)`, fed `true` by `recipe_launch` (which
  mints its own lifecycle) and by the app core; the axis-false rows are
  table-pinned and go live with a non-owner launcher. Pins:
  `launch_realization_is_per_role`,
  `an_image_tier_launch_mounts_the_recipes_image_and_claims_no_axis`; no
  splice.
- **D5 — a supplied harness path is refused on the image tiers (D5)**
  Operator (2026-10-20). Shipped: `bad_request` on both image arms. Pins:
  `guest_image_refuses_a_supplied_harness_path`,
  `an_image_tier_refuses_a_supplied_harness_path`, and the daemon e2e
  `fc_vm_floor_launch_refusals_bad_request_and_unavailable`, whose expected
  text now names the recipe's harness image; no splice. That e2e is T7f's
  pin and T4b's five folder pins now run off Windows only: each is
  re-verified as superseded by the operator's harness-image lines
  (2026-10-20) in `be8392c1`, the T7f line corrected in `72a2c1ee`.
- **D6 — the HCS lock and ACE are held to the observed UVM stop (D6, with
  the adversarial read's F-2)** Operator (2026-10-20). Shipped:
  `HarnessImageHold` is released only after the flush and a confirmed
  shutdown, or on a failure before `create_uvm`; a failed shutdown on a
  path that cannot keep its entry strands the hold for proxd's life, and a
  failed `sandbox.created` append now closes the UVM through the gated
  close for every HCS sandbox, with or without an image (the operator ruled
  all three HCS deviations as built, 2026-10-20). The helper forces a
  terminate after a failed graceful stop and, if both fail, replies Ok
  with a WARN: the arbiter's rr-hib-18 simplified the stricter Err shape of
  its own rr-hib-16, which stranded stopped VMs. Unit:
  `destroy_keeps_the_uvm_active_when_shutdown_fails_and_a_retry_succeeds`
  (a fake helper); no splice. Measured on mjolnir: every running UVM
  refused the graceful stop (`0x80070032`) and was terminated, so every HCS
  stop is a terminate and the data rests on R1's flush. Residuals: owed
  `t6/04` (an unconfirmed stop reported as stopped; the measured HRESULTs
  are in it) and `t7/16` (no spontaneous-exit arm: after a guest reset the
  row stays ACTIVE and the image held until a destroy).
  **Since 2026-12-21 (PR #989, rr-windows-helper-plans-1):** when both stop calls fail, the helper replies `Err` and keeps
  the VM's handle, except when the terminate answers `0x80370110` (already stopped), which counts as a stop. That is
  how the stopped VMs that rr-hib-16's shape stranded are now released. `t6/04` is closed; what is left is owed
  `t6/06`, `t6/07` and `t6/08`.
  **Since 2026-12-26 (rr-operator-vm-stop-by-id-1, rr-operator-vm-stop-by-id-2):** when both stop calls fail, or the
  helper holds no handle, Windows' own list decides, and our VM is ended by its id. A VM that the helper holds is gone
  only when two lists 3 s apart lack it (rr-operator-vm-stop-two-lists-1). A helper that holds no handle believes one
  list, and it refuses our VM with an error when the list names no owner, as after a restart of Windows' VM service.
  `t6/08` was closed with that on 2026-12-27 (#1117). It has the live run after such a restart, what in it is an
  inference, and what no run shows. `t6/06` and `t6/07` stay open.
  **Since 2026-12-23 (#1051, rr-failed-create-stop-1):** a failed create whose stop was not confirmed no longer
  strands its hold for proxd's life. proxd goes on asking for the stop, and the lock and the ACE are held until the
  helper confirms it or proxd ends (owed `t6/06` part 4 has what that end leaves). Spliced at `155e4ff6` on a Windows
  11 box without administrator rights, predictions frozen, each MET with 1 run and 1 failed on its predicted message:
  `a_failed_creates_unconfirmed_stop_is_asked_again_until_the_helper_confirms` when the task asks once more only
  (`20261224-022450Z-20208-000000`);
  `a_failed_creates_unconfirmed_stop_ends_with_proxd` when the task outlives proxd (`20261224-022556Z-10964-000000`), when an
  unconfirmed stop deletes a new image (`20261224-022529Z-5760-000000`), and when only the task's first poll makes the
  image safe (`20261224-022616Z-30928-000000`);
  `a_failed_create_cut_short_in_its_first_stop_keeps_the_file` when an unconfirmed stop deletes the image
  (`20261224-022548Z-5780-000000`), and when the image is safe only after the first stops
  (`20261224-022640Z-25452-000000`);
  `a_failed_creates_stop_is_asked_until_it_is_confirmed` when a confirmed stop keeps a new image
  (`20261224-022655Z-14984-000000`). The controls, VIOLATED with 1 passed, in the order of the four tests:
  `20261224-022128Z-12760-000000`, `20261224-022119Z-16724-000000`,
  `20261224-022112Z-31140-000000`, `20261224-022114Z-13256-000000`.
- **D7 — on HCS, new only when this launch created the file, and a
  never-started image is deleted (D7)** Operator (2026-10-20), and the
  operator's ruling to delete, on a create failure before the UVM starts,
  the VHDX this launch created. Deviation: that ruling's "under its own
  lock" cannot hold, because the lock handle never shares delete (N8);
  built as a release, an exclusive no-follow reopen, an identity check
  (volume serial and file index) and a delete through that handle,
  best-effort with a WARN when anything else holds or replaced the file
  (the operator confirmed best-effort, 2026-10-20). #701's first review
  added the same best-effort delete for a VHDX created and then unlockable
  (`ce578710`; no test, the race needs two daemons). Pins:
  `a_create_that_fails_before_start_deletes_only_the_image_it_created`,
  `delete_removes_only_an_unopened_image` (Windows); no splice. Measured
  on mjolnir: after a failed create (a missing kernel) and a failed start
  (1 TiB of memory) the created image was deleted, with no WARN. N8's
  Format clause gained the sentence that says this after the record's
  rev, by the operator's ruling (2026-10-20; rr-hib-19).
  **Since 2026-12-23 (#1051, rr-failed-create-stop-1):** the first pin no longer asserts that an unconfirmed stop keeps
  the image, since the code it called is gone. Two Windows tests assert it now:
  `a_failed_creates_unconfirmed_stop_ends_with_proxd` and `a_failed_create_cut_short_in_its_first_stop_keeps_the_file`.
  That pin has splices now, at `155e4ff6`: it fails when a new image is kept (`20261224-022714Z-28316-000000`) and when an
  adopted one is deleted (`20261224-022722Z-24040-000000`); its control passed (`20261224-022110Z-24500-000000`).
- **D8 — Firecracker's api.sock is unlinked after InstanceStart (D8,
  review 2's M1)** Operator (2026-10-20). Shipped in `8dcdca26`; a failed
  unlink WARNs and the create goes on. It closes owed t7/09 (below). Pin:
  `live_fc_the_running_vmm_alone_holds_the_image_lock`, RED under a
  non-author verifier's splice removing the unlink ("the API socket is
  unlinked after InstanceStart"). Deviation: the PATCH /drives arm was not
  run; a connection made before InstanceStart outlives the unlink (owed
  `t7/15`, arbiter rr-hib-21).
- **D9 — the guest syncs the image on every init exit; AVF's shutdown
  flush is the AVF branch's (D9)** Operator (2026-10-20). Shipped: the
  entrypoint `syncfs`es every image mount on a termination signal (inside
  the handler), a closed control channel, a shutdown request and a normal
  return, so on Firecracker and HCS a proxd crash or stop is covered
  wherever the guest sees its channel close. Pins:
  `live_fc_a_signalled_guest_keeps_its_unsynced_writes` (PASS on odin,
  3.17 s), `syncing_without_an_image_is_a_no_op`. Splices at `72a2c1ee`
  by a non-author verifier on odin, each with a guest rebuilt from the
  spliced tree: the signal-handler sync removed leaves the signalled test
  GREEN 3/3, and the exec-end sync (B3) removed leaves it GREEN 3/3, so
  neither alone has a discriminating pin; both removed together turn it
  RED 3/3 (`cat: /harness/marker: No such file or directory`), so the test
  pins that at least one guest sync runs. Whether a Firecracker VM ends
  by itself after a proxd crash (the plan's assumed premise) was not
  measured; on mjolnir a killed proxd left its UVM running until the
  restart's reconcile. Deviation: AVF's shutdown flush under 5 s is on the
  AVF branch (D3).
- **D10 — the uncovered window is shrunk on the image tiers (D10, by
  P2′)** Operator, through P2′ and the drive-form ruling (2026-10-20).
  Shipped on Firecracker and HCS: B3 (a `syncfs` after every exec end) and
  B2a+B1b (ext4 `commit=1`; guest `vm.dirty_expire_centisecs=100` and
  `vm.dirty_writeback_centisecs=50` on block images). Basis, R2's
  Firecracker loss window with no flush (max of 6): 24.3 s for O0 against
  1.4 s for B2a+B1b (4 of 6 lost nothing); B3 lost nothing in L1 and as
  much as O0 in L2. Pin: `a_pmem_image_mounts_dax_and_a_block_image_does_not`
  (the mount data); no discriminating pin for the options, nor for B3
  alone (removed, the existing live tests stay GREEN: R1's flush and the
  signal-handler sync mask it; see D9). Measured: the
  HCS image mounts with `commit=1`, and B3 at work is what masked R1's
  first test form. Deviation: the sysctls are guest-wide, as ruled (arbiter
  rr-hib-23, review finding F9); their cost on a workspace share is owed
  `t4/11`.
- **D11 — the image-in-use refusal names the holder and the destroy
  command (D11)** Operator (2026-10-20). Shipped: in one daemon the refusal
  names the holding sandbox and `proxenos-test-client sandbox destroy
  <id>`; across daemons the lock refusal says "in use by another sandbox or
  another proxd". Pins:
  `a_second_image_launch_is_refused_naming_the_holder_and_the_destroy_command`,
  `image_refusals_name_the_destroy_command_and_never_an_explicit_path`,
  and the cross-daemon text in
  `live_fc_the_running_vmm_alone_holds_the_image_lock`; no splice of either
  text.
- **D13 — one pre_exec in the Firecracker backend (D13)** Operator
  (2026-10-20), option (a). Shipped: the one `pre_exec` clears
  `FD_CLOEXEC` on the image lock's descriptor in the child only
  (`// SAFETY:`, async-signal-safe `fcntl` only); the vm-backends headline
  now allows it and `firecracker.rs`'s module doc matches; the
  allowed-`unsafe` crate set is unchanged (the new HCS FFI is in
  `proxenos-hcs`, already allowed). Proved to discriminate by a non-author
  verifier's splice at `72a2c1ee` on odin (`FD_CLOEXEC` kept on the
  descriptor): `live_fc_the_running_vmm_alone_holds_the_image_lock` and
  `live_fc_harness_image_persists_unsynced_writes_across_a_destroy` both
  fail at create, the VMM refusing the drive ("Error manipulating the
  backing file: Permission denied … /proc/self/fd/9", before boot).
- **D14 — the backend creates, checks, locks and attaches the file;
  recipe_launch keeps the path, the reservation and the directory (D14,
  with D14b)** Operator (2026-10-20). Shipped: the directory (two levels,
  no-follow, private) is prepared after every refusal made before create
  and before the first mint; the backend owns the file per tier; a
  cross-daemon lock refusal lands after the pre-issues and is revoked by
  the existing failed-create path, so no pre-issue is added; on HCS the
  backend creates the VHDX with the protected descriptor whose SYSTEM
  `READ_CONTROL` ACE M5 needs (measured REQUIRED, M5). D14b: the app's edit
  sheet says the harness data is kept. Pins:
  `prepare_image_dir_creates_the_directory_never_the_file`,
  `prepare_image_dir_refuses_a_linked_recipe_directory`,
  `a_launch_in_flight_holds_the_image`, `a_failed_create_releases_the_image`,
  `an_unreadable_image_holder_is_a_conflict`; no splice; D14b's text is
  unpinned. Residual: a launch the registry refuses at create leaves an
  empty 0700 `<collection>/<recipe id>/` (owed `t4/12`, arbiter
  rr-hib-27).
  *Note (2026-12-21): fixed by `t4/12`: a launch refused at create removes
  that directory if it made it and it is still empty. The exits before the
  create do the same since `t4/18`.*
- **D15 — MountProto tag 6, refused at the raw create door (D15)**
  Operator (2026-10-20). Shipped: `MountProto.harness_image = 6`
  (`HarnessImageMountProto { image, guest }`), so the persisted spec
  matches backend truth. Deviation: the refusal lives in the decoder
  (`proto_to_mount`), not after decode in `handle_sandbox_create`, so a raw
  caller gets the door's generic decode text (the operator: leave it as
  built, 2026-10-20). Pins:
  `a_harness_image_encodes_for_persistence_but_never_decodes`,
  `a_raw_create_cannot_name_a_harness_image`; no splice.
  *Note (2026-12-25): "matches backend truth" holds for the mounts. A new row
  leaves the literal environment variables out (rr-operator-sandbox-rows-1).*
- **D16 — an interrupted first format is disclosed, not repaired (D16)**
  Operator (2026-10-20), option (a). Shipped as N8's window that no sync
  covers: a torn first format is "delete it to reset". No pin.
- **D17 — the HCS wall-clock row close stays, and the lock and ACE do not
  follow it (D17)** Operator (2026-10-20). Owed `t7/11` is filed; the
  wall-clock arm now flushes and releases the hold only on a confirmed
  shutdown. Measured on mjolnir: a 20 s wall flushed in 13 ms, terminated
  the UVM and freed the lock and ACE; a later destroy was idempotent. No
  discriminating pin.
- **D18 — a new decision does not survive an in-place reboot: format once
  by the host's UUID (D18)** Operator (2026-10-20), option (a) in PR A.
  Shipped in the shared entrypoint: before `mke2fs` the guest reads the
  device's superblock and skips the format only when it carries this
  launch's UUID. Pins: `only_this_launchs_own_superblock_skips_the_format`,
  `a_disk_token_parses_old_and_new`, `the_disk_token_is_one_cmdline_word`;
  no splice. On HCS a guest reset is one boot: the UVM stops
  (StopOnReset), measured on mjolnir (one boot banner, no second
  handshake). On Firecracker a reset exits the VM (R2's instrument
  findings, rr-hib-3). So the skip is reached only on AVF, whose branch
  carries option (b) and the reset-signal measurement; owed `t4/10` is
  reserved there, not filed.
  *Note (2026-11-03): the reservation is released. t4/14 absorbs `t4/10`'s
  subject by the operator's ruling after #804's security review (the
  reset-signal fix is t4/14's first candidate; `owed/release-readiness/t4/`
  README's dated note).*
- **P1′ — one flush deadline of 2 s on every tier (P1′)** Operator
  (2026-10-20). Shipped: `HARNESS_IMAGE_FLUSH_DEADLINE` = 2 s. Basis (R2,
  the `syncfs` max at up to ~380 MiB dirty, n=8): Firecracker 333 ms, AVF
  636 ms. HCS was assumed, adopted only if its max stayed at or under
  666 ms: measured on mjolnir at 6, 0 and 13 ms (two destroys and one wall
  clock), so 2 s stands without returning to the operator (arbiter,
  rr-hib-24). R2's give-up at 500 ms was clean (no VMM left). Deviation:
  R2's AVF sync-mode data put one mode's flush max at 1.864 s, so the
  operator re-poses the deadline with the AVF mode at its security review
  (2026-10-20); no change in PR A. Pins:
  `a_full_outgoing_queue_times_the_flush_out`,
  `a_channel_closing_before_the_reply_ends_the_flush`; no splice of the
  bound.
- **P2′ — the window-shrink rule, applied as the drive form (P2′)** The
  operator approved the conditional rule and both forms of N6, N13 and
  N8's two phrases (2026-10-20), then ruled the drive form for this build:
  B2a+B1b and B3 on Firecracker, `FIRECRACKER_ATTACH` = Block, and pmem
  considered on the operator's return with R2's full results, perhaps as a
  configuration option. The rule's verdict and its condition-2 boundary
  (6 ms against 3 ms, exactly 2.0×) are recorded, not applied. The
  never-constructed `Pmem` variant, its PUT arm and the `dax` branch stay
  (arbiter rr-hib-23, citing that ruling); this guest kernel lacks the
  pmem and DAX options that R2's arms booted, which the drive form does not
  use. Pin: `a_pmem_image_mounts_dax_and_a_block_image_does_not`; no
  discriminating pin for the choice.
- **N1 — CLAUDE.md: the harness role is the image on Firecracker and HCS
  (normative line N1)** Landed in `c7fcd9e9` as its own bullet after T7f's
  tier-aware line, kept verbatim (the operator, 2026-10-20, after #698
  rewrote the line N1 was to replace). Doc text; no pin.
- **N3 — CLAUDE.md: the harness-image headline (normative line N3)**
  Landed as two bullets, the words unchanged (the operator ruled the split,
  2026-10-20). Doc text; no pin.
- **N4 — invariants.md: role-mount realization, the image on the
  read-only-root VM tiers (normative line N4)** Landed with the Q6 revisit
  trigger; byzantion/9.5's scratch-only rule and its ADR 0027 note are
  retired; dated supersession notes sit under T7f's entry above and the
  byzantion/phase-9 9.5 and 9.6 closes (`dc19cbce`, `72a2c1ee`; worded as
  the arbiter ruled, rr-hib-23). Doc text; no pin.
- **N5 — invariants.md §HCS: the harness role is the image on SCSI 0 LUN 1
  (normative line N5)** Landed. Doc text; no pin.
- **N6 — invariants.md §Firecracker: the second drive, Writeback, through
  the locked descriptor (normative line N6)** Landed in the drive form
  (P2′). Doc text; no pin.
- **N7 — invariants.md §Audit: the realization strings gain image
  (normative line N7)** Landed; the sentence's historical "count stays 51"
  is untouched (coordinator, 2026-10-20) and the registered kinds stay 61.
  No pin beyond `mount_records_maps_the_harness_image`.
- **N8 — invariants.md: a harness image is proxd's alone (normative line
  N8)** Landed, bounded by 2 s (P1′). The Format clause's last sentence
  (HCS deletes a created, never-started image best-effort; Firecracker and
  AVF keep such a file and format it as `new`) landed after the record's
  rev, as written, by the operator's ruling (2026-10-20; rr-hib-19). No pin
  for the text; its mechanisms are the items above.
- **N9 — invariants.md §Capabilities: MountProto.harness_image = 6
  (normative line N9)** Landed. No pin beyond D15's.
- **N10 — invariants.md: control frames 19 and 20 (normative line N10)**
  Landed, with the tag map's "new tag numbers from 21+" (the operator,
  2026-10-20). No pin beyond R1's unit tests.
- **N11 — ADR 0026: decision 6 amended (normative line N11)** Landed
  without its AVF note (D3), beside a dated ADR 0038 line: the
  login-persistence costs end with the image, and `--tier container` no
  longer changes the Windows harness form (the operator, 2026-10-20). Doc
  text; no pin.
- **N12 — vm-backends.md: the HCS headline (normative line N12)** Landed.
  Doc text; no pin.
- **N13 — vm-backends.md: the Firecracker image headline and the one
  pre_exec (normative line N13)** Landed in the drive form, with D13's
  headline edit. Doc text; no pin.
- **N14 — harness-recipes.md: the runbook's tier table (normative line
  N14)** Landed as the operator ruled after #698 (2026-10-20): a Linux
  container row (opt-in), one Linux Firecracker and Windows HCS row, the
  AVF row, and a neutral Windows sentence; refusing the container tier on
  Windows and macOS is owed `t7/13`. Doc text; no pin.
- **N15 — the non-normative edits (N15)** Landed: `launch.rs`'s doc,
  `future/0141`'s tier table, `future/0250`'s scope note, the changelog
  fragment. No pin.
- **t7/09 — the Firecracker API socket stays live after boot
  (owed/release-readiness/t7/09)** Fixed (`8dcdca26`; the Status moved in
  `a618387d`), as D8: pinned by
  `live_fc_the_running_vmm_alone_holds_the_image_lock`, RED with the
  unlink spliced out (a non-author verifier, odin, 2026-10-20). Residual:
  owed `t7/15`.

*Owed items PR A filed, each a file under `owed/release-readiness/`: t4/09
(the AVF sync mode's host-crash test, Gate RELEASE), t4/11, t4/12, t6/02,
t6/03, t6/04, t7/11, t7/13, t7/14, t7/15 and t7/16; t7/09 moved to Fixed.
Not closed here: every AVF item (R4, R5, D9's AVF half, D18 (b), N2; t4/10
reserved) and the merge held for the 0268 switch (D2).*
*Note (2026-11-03): t4/10's reservation is released. t4/14 absorbs it (the
operator, after #804's security review). The AVF items above are carried by
#804, with the switch off.*
*Note (2026-12-28): #701 merged on 2026-10-21, and the wipe at the 0268 switch (D2) is no
longer a condition (rr-recipe-kinds-list-1).*

*Close texts (2026-11-04, release-readiness/HarnessImageAvf — the referenced
form, as T9's block above: the items below are indexed by
`results/HarnessImageAvf.jsonl`, registered in
`results/evidence-registry.json`. They are the AVF items HarnessImage's block
left open (R4, R5, D9's AVF half, D18 (b)), carried by #804 with the product
switch `AVF_HARNESS_IMAGE` OFF (the operator, rr-avf-harness-image-1 (iii)).
N2 is not closed: the normative wording (iv) is a proposal ruled at the flip.
"Operator" marks the operator's ruling (a dated paraphrase; the verbatim
record is private); "arbiter" marks the release-readiness arbiter's ruling.
Instrument: mac-dev (Darwin 27.2.0, arm64), panoptest 0.6.0-dev build
804cc6b, suite `discriminate` (nextest, expect fail) with an absolute
`--root`, at the code head `d6855a91`, on a guest built from that tree; the
test binaries signed as `scripts/gate.sh avf` signs them,
`PROXENOS_LIVE_AVF_TESTS=1`. Every splice ran by a non-author verifier, with
its prediction written before it ran (`transcripts/HarnessImageAvf/splices/`),
inside proxenos-cf's AVF window of 2026-11-04 01:51–02:05 PST; the mode
rows (M0–M2) are hermetic, with no VM. The `scripts/gate.sh avf` run in that
window PASSED, 80 of 80. The run directories are kept (rule 14: the
worktree's `.claude/runs/` and proxenos-cf's store archive) and their verdicts
are in the record's `evidence/verdicts.jsonl`.)*

- **R4 — AVF adopts the image through a format-naming attach (design ruling
  R4)** Shipped with a deviation. `proxenos-avf` attaches the image read-write
  as `/dev/vdb` through the one initializer that names both modes
  (`disk_attachment`), `.full` + Automatic caching, stated (the operator,
  rr-avf-harness-image-1 (i)); the read-only root disk goes through its own
  `root_disk_attachment`. `SyncMode`/`CachingMode` hold only `Full`/
  `Automatic` and have no `Default`, so no other mode is representable before
  t4/09's host-crash test. Deviation: Virtualization.framework has no
  format-NAMING attach; the attach is by path (the operator, (ii) b′), and the
  framework picks a container format from the image's bytes, measured with
  the opt-in probe legs (`PROXENOS_AVF_FORMAT_PROBE=1`, 2026-11-03): a
  complete ASIF container at the head attaches as 1,000,000,000 B (1953125
  sectors), an ASIF header in sector 0 refuses the next start, qcow2 and VHDX
  headers stay RAW. Owed `t4/15` (moderate, operator), gating the flip. Pins:
  `a_named_mode_reads_back`, RED with the modes dropped (M1, run `20261104-100414Z-16398-000000`);
  `the_root_disk_attaches_read_only`, RED with the root read-write (M2, run
  `20261104-100431Z-19788-000000`); control M0 `20261104-100402Z-15943-000000` VIOLATED (both pass);
  `the_product_modes_are_full_and_automatic` (the enum map; no splice). The
  `.full` default, assumed on the first AVF branch, is now measured (a
  readback); the prose sweep classifies every hit
  (`transcripts/HarnessImageAvf/evidence/sweep-mb/CLASSIFIED.md`), and t4/09
  carries the dated note (2026-11-03) that follows from it.
- **R5 — AVF lock shape (design ruling R5)** Shipped, with a check added
  (the arbiter's Q-a): proxd's pre-check (`open_and_lock`) refuses a held
  image typed before any identity is allocated, then releases the flock and
  keeps its descriptor (`release_for_attach`); the framework's own lock covers
  the run; after the start, `confirm_held_by_attach` refuses the launch
  (`Backend`, rolled back, audited `avf_start`) unless the judged file is held
  (by the framework, barring a same-uid holder of its descriptor: a stated
  residual). Pins: the live leg
  `vm_harness_image_persists_unsynced_writes_and_holds_its_lock` (W5/W6: the
  running VM's lock refuses a test flock and a second create, typed);
  `the_attach_check_passes_only_while_the_judged_file_is_held` and
  `held_by_attach_table` (hermetic). Splices at the call site: S1 (the file
  replaced in the release-to-start gap) RED at the first create, "not held by
  the VM after its start" (run `20261104-095525Z-69660-000000`; its prediction
  named the class `InvalidSpec`, stale since `0ce2f429` made it `Backend`, the
  class observed). Controls: C1 (S1's swap with the check removed,
  `20261104-095556Z-70625-000000`) came back MET, not the predicted VIOLATED:
  its patch swapped on EVERY create, so the first create went undetected and
  the second VM failed its boot on a second zero file (`:718`); C1′ (the swap
  on the first create only, check removed, predicted after C1 and before it
  ran, `20261104-100058Z-2994-000000`) VIOLATED, the leg passing on the
  swapped file (the arbiter, rr-avf-harness-image-27). S6 (the pre-check
  takes no flock, `20261104-095745Z-81128-000000`) RED: the framework refuses
  the second VM at start ("storage device attachment is invalid", VZErrorDomain
  code 2), re-measuring the framework-vs-framework exclusion. Unspliced
  control L0 `20261104-100258Z-13335-000000` VIOLATED. Residuals: VZ's lock outlives destroy (owed
  `t4/16`, moderate, operator); a hermetic call-site pin would need a
  create-path seam (stated, PR #804).
- **D9 — AVF's shutdown flush (D9's AVF half)** Shipped: the image is flushed
  on destroy, on the wall clock's first stop (outside the `ExitGate`), and by
  proxd's exit (`flush_harness_images_before_exit`, before
  `shutdown.cancel()`, bounded by `EXIT_FLUSH_BOUND` = 3 s, then a WARN). Pins:
  W5/W6's `late` (destroy's flush), RED with destroy's flush removed (S5,
  `20261104-095708Z-73483-000000`); `vm_harness_image_is_flushed_before_the_daemon_exits`
  (D9's `late`, within `EXIT_FLUSH_BOUND`), RED with the exit flush returning
  early (S7, `20261104-095820Z-86668-000000`). D9's discrimination rests on S7:
  the leg's sub-second bound was withdrawn after R2/P1′ measured AVF `syncfs`
  at up to 636 ms (the arbiter had approved 500 ms, then 200 ms), since it
  could only red a loaded host. Unpinned: the wall clock's flush and D9's
  timeout arm (owed `t4/17`, gating the flip). Unspliced control L0 `20261104-100258Z-13335-000000`
  VIOLATED.
- **D18 — on AVF a guest reset reboots in place without a reformat (D18's
  option (b))** Shipped in the shared entrypoint (HarnessImage's D18);
  on AVF a reset is an in-place reboot that keeps the image's superblock.
  Pin: `vm_guest_reset_reboots_in_place_without_a_reformat`, a measurement
  (run `20261104-100324Z-14451-000000`, VIOLATED: the leg passes unspliced); no splice (the skip is
  HarnessImage's D18 pin). A reset-hung VM keeps its row ACTIVE and holds the
  image: owed `t4/14`, which absorbs `t4/10` (the operator).

*Owed items #804 filed, each gating the flip: t4/14, t4/15, t4/16, t4/17.
Hermetic re-verifications of touched record pins ride `Re-verified:` trailers
(runs `20261104-060957Z-34492-000000`, `20261104-061012Z-37247-000000`,
`20261104-061036Z-46923-000000`).
Not closed here: N2 and the normative wording (iv), the flip.*

*Close texts (2026-10-20, release-readiness/T13c — the referenced form, as
T9's block above: the item below is indexed by `results/T13c.jsonl`,
registered in `results/evidence-registry.json`.)*

- **t13/03 — a dead client's sync exec is stopped and its session closes
  (owed/release-readiness/t13/03)**
  - **What shipped.** The two sync doors, `SandboxExec` (tag 45) and the setup
    command of a sync `LaunchRecipe` (tag 84), await the exec while watching
    the connection that will carry the answer (`await_watching_client`). On
    EOF, a request frame mid-exec, or daemon shutdown, the exec gets a stop
    (`ExecStop`, carrying its cause), which `ControlHost::exec_in` turns into
    #690's per-exec stop on every tier: SIGTERM, then SIGKILL, a grace after
    each. The exec is still awaited to its end; then the session closes as
    before, in the order `sandbox.exec_failed` (reason `client_disconnected`,
    `request_during_exec` or `daemon_shutdown`, appended on the operator's
    ruling) → `capability.revoked` × N → `session.closed`
    (`client_disconnect`, or the new code-level `request_during_exec`; a
    shutdown keeps `daemon_shutdown`). A stop before the command was sent
    never starts it, and a stop during the launch's setup-ready wait ends the
    wait without trying the exec. On shutdown the still-connected client is
    answered with whatever the stop did not end (a report, a launch response,
    or a refusal of its own), then `unavailable`. The registry gains a
    sibling, `SandboxRegistry::exec_in_until`; `exec_in` is unchanged, and the
    frozen-registry sentences carry a dated note.
  - **Deviations.** Ruled by the operator on 2026-10-20: a sibling method
    rather than a changed `exec_in` (the plan's Q1); a request frame mid-exec
    is a violation that ends the exec (Q3), so a pipelined request, or a
    `CloseSession` sent to cancel, stops it and gets no reply; shutdown stops
    the exec at once (Q4), so a restart ends a nearly finished command; one
    `sandbox.exec_failed` reason per cause. A client that half-closes its
    write side is treated as gone (an arbiter ruling the operator did not
    veto). Out of scope: the async `SubmitLaunchRecipe` door
    (`owed/release-readiness/t13/11`) and PTY attach.
  - **Pinned by**: the `control_host` unit tests (a stop mid-exec; an exit
    just after, and one already there before, the stop; a stop before the send
    and during a parked send; the row names the first cause; a stop during the
    wall-clock stop keeps `wall_clock`; each asserts whether the stop ended
    the exec); the kernel wire tests (a client gone, a request mid-exec, and
    shutdown mid-exec on the exec door; a client gone during the setup command
    and during the ready wait; shutdown answering a finished exec, a finished
    launch and a failed setup, and only `unavailable` for a stopped launch);
    `exec_stop_close_reasons_are_the_pinned_table`; the live arm
    `exec_stop::assert_exec_stop` on each tier, which proves the sandbox half
    (a stop mid-`sleep 120` with no wall returns within one grace, one row, no
    leftover, the sandbox still serves); and the killed-CLI end to end on the
    container, AVF and HCS tiers, which proves the session half (the shipped
    CLI killed against a real proxd; its session closes `client_disconnect`,
    rows in the order above). The non-author verifiers' splices
    (`transcripts/T13c/`) each turned their pins red: S1–S4 at `f6140297`;
    S1′, S2′ and S5 at `f3f63eb6`, with S1″ (the wall clock with the stop
    spliced out) staying green; S6, S6b, S7–S11 and S10′ on the round-2
    tree, whose code is `b9ab223e`'s.
  - **Measured** on `b9ab223e`'s code, stop → return in the live arm and kill
    → `session.closed` end to end: AVF (the Mac) 604.7 µs and 51.9 ms;
    container (odin, rootless youki, the base image built from the tree) 328.7
    µs and 51.5 ms; Firecracker (odin) 508.2 µs, with no daemon end to end on
    that tier; HCS (mjolnir, the guest built on odin from this tree) 708.5 µs
    and 8.3 ms. The window measured on 2026-10-02, 2 min 15 s until a destroy
    ended the command, now closes in tens of milliseconds.
  - **Residuals**: a stop that reaches the entrypoint before the exec
    registered is still `owed/release-readiness/t7/08`. Stops sent 0–20 ms
    after the request on odin's container tier, two sweeps, 36 runs: at 0 ms
    one lost its SIGTERM and was ended by the SIGKILL one grace later, and two
    never started; 30 of 30 at 2–20 ms were caught by SIGTERM. Also,
    shutdown's 30 s drain still aborts any other request in flight
    (`owed/release-readiness/t13/10`); the async launch door (`t13/11`); and
    the Windows end to end falls through to a live seat that serves the
    default pipe (`owed/release-readiness/t7/12`; one run on 2026-10-20
    reached mjolnir's seat, disclosed there and in the record).

*Close texts (2026-10-25, release-readiness/EmudhraGuest — the referenced
form, as T9's block above: the items below are indexed by
`results/EmudhraGuest.jsonl`, registered in `results/evidence-registry.json`.
The guest-image half of the eMudhra distrust (PR #718; the proxd half was
#712). The ids are the record's own, one per VM leg of the operator's merge
gate (2026-10-21: merge only after all three). Every leg ran on #718's
CI-accepted head `68161e46` (CI run 39729848923); the record's rev adds only
this block, the transcripts and `docs/build/base-image.md`'s baselines. The
image inputs at that head, the same in all four guests: the Node donor
`node:24-trixie-slim@sha256:43b9ba11…` (Node 24.22.1), `ca-certificates
20250419+deb13u1` from trixie-security (DSA-6572-1) behind a `dpkg
--compare-versions` floor in each apt step, and `assets/guest-trust-check.sh`
in each shipped stage. The trust-store claim itself is CI's (the check runs in
every image build) and is no item here. "Operator" marks the operator's ruling
(a dated paraphrase; the verbatim record is private). Transcripts:
`transcripts/EmudhraGuest/` (ANSI and CR stripped; home paths shortened).)*

- **EG-1 — the rebuilt Linux guests boot, serve exec and run the harness
  setup on Node 24.22.1 on the Firecracker and container tiers (odin)** On
  odin (x86_64, rootless podman), from a `git archive 68161e46` export under
  `fleet-lock`: the Firecracker guest built by
  `assets/firecracker-guest/build.sh` (archive `a1b47ff5…`; vmlinux
  `d3ecb779…`, the pin; VMM v1.16.1) passed the sandbox crate's Firecracker
  live tier, 14 of 14 (CI's filter), and the base image built by `build.rs`
  from the tree (`233968ed…`) passed the sandbox and daemon suites with the
  live tiers required, 991 of 991, the daemon's Firecracker-tier tests on that
  guest among them. The Firecracker build logged `guest-trust-check: ok (node
  24.22.1, bun 1.4.2)` after the Bun exception line
  (`owed/release-readiness/t7/25`); the base image's `build.rs` output was not
  kept, and its build succeeding is all that shows its check passed.
  In-guest, through a scratch proxd's `recipe launch --exec` on each tier
  (`native_linux_vm`, `native_linux`): the seeded claude-code recipe's setup
  (`npm install -g @anthropic-ai/claude-code` through egress) exited 0,
  `node --version` printed `v24.22.1`, and the head's
  `assets/guest-trust-check.sh`, re-run in the guest, exited 0. The full gate
  (`tools/fleet/remote-gate`, with the live-sandbox, landlock and
  seccomp-probe requirements) PASSED on odin at the head, and CI's `linux`
  lane booted CI's own Firecracker guest of the head (`b0a1086b…`; 3504
  passed, the Firecracker live tier 14 of 14). An instrument error, kept and
  not evidence: the first container launch used a state dir long enough to
  overrun `sun_path` (`owed/release-readiness/t7/07`, already filed) and was
  re-run with a shorter one.
- **EG-2 — the rebuilt Windows guest boots on HCS, serves exec and runs Node
  24.22.1 (mjolnir)** The Windows guest built on odin by
  `assets/windows-guest/build.sh` from the head's tree (archive `2714a8f1…`,
  rootdisk.vhdx `1b88978e…`; bzImage `e224dcfb…`, the pin; the build logged
  the check's `ok` line) ran on mjolnir (Windows build 26300) from a `git
  archive 68161e46` source tree. The stock HCS live tests, unmodified, passed
  8 of 8 (`cargo test -p proxenos-sandbox --test integration
  native_windows_vm`): the boot with its read-only rootdisk and writable
  scratch, the workspace and read-only shares, the share-semantics matrix (git
  clone, npm install, a node-run `.bin`), the per-exec wall clock and the
  caller stop. Node's version and the in-guest check come from an uncommitted
  scratch probe (operator, 2026-10-25, rr-emudhra-s3-1 (a)): the same tree plus
  one appended test fn in that file (`transcripts/EmudhraGuest/hcs/probe.diff`),
  which printed `v24.22.1` and ran the head's check script, delivered
  read-only in the workspace, to exit 0. No CI build of this guest exists for
  the head: `guest-image-windows` runs only on a `main` dispatch.
- **EG-3 — the rebuilt macOS guest boots on AVF, serves exec and runs the
  harness setup on Node 24.22.1, in a native build and an emulated arm64 build
  (mac-dev)** On mac-dev (macOS 27.0.1, Apple Silicon), under the mac-dev
  lock, twice (operator, 2026-10-25, rr-emudhra-s4-1 (b): AVF on both
  images): run 1 on the guest `build.rs` built natively with Docker 29.9.2
  (`4717583c…`), run 2 on the arm64 guest built under qemu on x86_64 odin
  (`04391acd…`), embedded through `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`.
  Each run: `scripts/gate.sh avf` PASSED, and its filter re-run with the
  output kept passed 51 of 51 (`live_macos_recipe_launch_provisions_sandbox`
  read `in-guest node v24.22.1`); in-guest, through a scratch proxd's `recipe launch --exec`
  (`native_macos_vm`), the seeded claude-code setup exited 0, Node v24.22.1
  and Bun 1.4.2 ran, `ca-certificates` was `20250419+deb13u1` with a
  148-certificate bundle, and the head's check exited 0; the same script with
  the Bun exception moved to `1.4.3` exited 1 on G3 in Bun's roots, so the
  in-guest check can go red. How Debian's package distrusts, measured in both
  guests: `/etc/ca-certificates.conf` holds no `!` line, and the AAA and G3
  roots are ABSENT from `/usr/share/ca-certificates/mozilla/` (emSign C1, C3
  and G1 remain). Run 1's build-time check was a Docker cache replay of an
  earlier build of the same script; run 2's ran uncached. Deviation (operator,
  2026-10-25, rr-emudhra-s2-1 (a)): run 2's image was built with rootless
  podman 5.8.9 through a `docker` shim and Fedora's qemu-user-static 10.2.2,
  with `build.sh`, its command line and CI's inputs unchanged, not with CI's
  Docker and setup-qemu. No CI build of this guest exists for the head
  (`guest-image-macos` runs only on a `main` dispatch), so the shipped build,
  Docker under qemu on ubuntu-latest, stays unmeasured until the next `main`
  dispatch or release.

*Close texts (2026-10-29, release-readiness/T13d — the referenced form, as
T9's block above: the item below is indexed by `results/T13d.jsonl`,
registered in `results/evidence-registry.json`. PR #779. The item's fate is
the operator's close triage; this block records what shipped and the
evidence.)*

- **t13/12 — an ssh dial no longer wedges on a cached connection that a
  network move or a host sleep left dead (owed/release-readiness/t13/12)**
  - **What shipped.** Two triggers retire the peer's cached outbound
    connection so the dial goes fresh. (1) Awake: the ssh dial leg's cached
    exchange (open, open frame, decision) falls through to a fresh dial in
    the same request when the connection has received NOTHING from its peer
    through `CACHED_ANSWER_TIMEOUT` (10 s; `MeshConn::rx_datagrams`, noq's
    per-connection received-datagram count); a connection that has heard
    from its peer keeps waiting to `FIRST_FRAME_TIMEOUT` and is never cut; a
    decoded decision, a refusal included, is final; a closed connection
    falls through; every abandoned stream is reset (the fresh path too).
    (2) After a host sleep longer than `QUIC_MAX_IDLE` (30 s, noq's default
    `max_idle_timeout`, pinned against the vendored iroh by
    `quic_max_idle_is_the_vendored_transport_default`): proxd's one suspend
    detector (`host_clock`) reports the wake to the mesh supervisor, which
    terminates every cached outbound ssh connection (`ssh-cache-stale`) and,
    by the operator's ruling of 2026-10-29 (rr-t13-12-16), every cached
    outbound agent connection (`agent-cache-stale`). Also: the ssh leg's
    registered-candidate `open_stream` is bounded (the agent leg's F-56
    parity). No wire, audit or config change.
  - **Rulings.** The silence test, not slowness (rr-t13-12-2), after the
    rig measured live connections silent for up to 19.9 s on a throttled
    relay; the 10 s bound (rr-t13-12-4); D2, retirement after a long sleep
    (rr-t13-12-11), because arm 2 showed the silence test cannot see the
    real post-sleep wedge. Deviation (arbiter, provisional, flagged for the
    operator's veto, rr-t13-12-12): D2 retires at the WAKE, not at the first
    dial after it — the same stale path and the same cut, one place, and a
    long-lived caller (vllm-mgr) is not left on the corpse.
  - **Pinned by** (each red under a hand splice, outputs kept in the
    builder's worktree): `a_cached_conn_without_a_decision_is_abandoned_at_the_cached_bound`
    (red with the bound removed, "left: 30s, right: 10s"; with
    never-fall-through-on-silence; with the reset dropped),
    `a_slow_cached_conn_that_hears_from_its_peer_is_not_cut` and
    `a_heard_but_unanswered_cached_conn_times_out_without_a_fall_through`
    (red with the silence test off; the second also with the unanswered
    branch falling through),
    `a_stream_error_on_a_heard_cached_conn_is_answered_not_a_fall_through`,
    `a_cached_conn_the_peer_closed_falls_through_although_heard`,
    `a_cached_conn_whose_open_never_completes_is_bounded`,
    `the_fresh_handshake_resets_a_stream_whose_decision_never_comes`,
    `the_dial_leg_carries_a_refusal_reason_verbatim_and_leaves_the_conn_standing`
    (red with a refusal falling through),
    `a_wedged_stream_open_on_a_registered_ssh_candidate_times_out`,
    `a_host_sleep_past_the_quic_idle_timeout_retires_only_the_dial_caches`
    (red with the threshold removed, the arm a no-op, the direction or kind
    filter dropped, the agent arm removed or widened to any direction),
    `quic_max_idle_is_the_vendored_transport_default` (red at 31 s),
    `close_cause_is_structured_and_loopback_path_is_direct`'s
    `rx_datagrams() > 0` (red with the delegate returning 0), and
    proxenos-agora's `a_relayed_connection_counts_received_datagrams_and_a_dead_one_stays_silent`
    (red with the relay left running).
  - **Repro on mac-dev** (attended, the operator at the Mac; each arm's
    prediction written before it ran):
    arm 1, the awake hotspot round trip on the pre-fix build: NOT
    reproduced (31 of 31 dials fine, slowest 1.4 s) — an awake move
    recovers on its own; arm 1b, the A6 lid sleep (197 s) on the pre-fix
    build: REPRODUCED — the cached connection wedged 32 s after the wake
    while odin read `up`, the first dial failed at the banner, held
    sessions were cut by the timeout; arm 2, the same shape on the
    silence-test build (16828b62): MIXED — a DarkWake's dial fell through
    in 7.5 s (and the peer's other connections were heard, ruling out a
    per-peer test), but after the full wake the dead connection RECEIVED 11
    datagrams in the window ("slow but heard"), the dial failed at 30 s and
    the connection died 31 s after the wake; arms 3, 3b and 3c on the D2
    build (13aebf0e): INCONCLUSIVE by their gate — the Wi-Fi/Bluetooth chip
    woke the Mac every 8-16 s, no sleep passed 30 s, and none wedged;
    arm 3d, Bluetooth off: PASSED — one 184 s sleep, `host_resumed
    slept_secs=184` and in the same millisecond `host slept past the QUIC
    idle timeout; cached ssh connections retired … closed=1`; every dial
    after the wake was cold and succeeded (0.2-2.3 s), no wedge.
  - **Measured** (the relay rig, `measure_the_cached_exchange_through_a_rate_limited_relay`,
    loopback iroh-relay, 10 exchanges a case): idle, the first receive
    under 100 ms at every rate; with bulk on another connection to the
    same peer, THIS connection's first receive up to 7.6 s at
    `client_rx` 125 kB/s and 19.9 s at 50 kB/s, while any connection to the
    peer heard within 202 ms; the decision up to 9.9 s and 46.0 s.
  - **Residuals**: Windows has no suspend detector (`future/0154`), so a
    Windows laptop seat keeps the post-sleep wedge with only the silence
    test; at 50 kB/s the 10 s bound can cut a live connection and its
    sessions, and interactive ssh through a busy throttled relay fails
    regardless (`owed/release-readiness/t13/20`); a sleep fragmented by
    dark wakes, or a direct-only connection after a 15-30 s sleep, can stay
    under the single-gap bound (`owed/release-readiness/t13/24`,
    unobserved); the agent leg's awake-move wedge
    (`owed/release-readiness/t13/23`); the wake report's non-blocking send
    is argued, not tested (its test went with a test-only helper).


*Close texts (2026-10-29, release-readiness/T13e — the referenced form, as
T9's block above: the items below are indexed by `results/T13e.jsonl`,
registered in `results/evidence-registry.json`. Branch
`release-readiness/audit-attribution`. future/0150's line follows with its
commit. An owed item's fate is the operator's close triage; this block
records what shipped and the evidence.)*

- **future/0155 — a create whose `sandbox.created` append fails no longer
  leaves a running sandbox, on AVF and HCS**
  - **What shipped.** AVF (0ee988f4): `destroy()`'s gated close became
    `close_vm_with`, and `create`'s bare `?` became `roll_back_failed_append`:
    unregister egress, forfeit the pending handshake (all four maps the tier
    holds: nonce, credentials, client files, notices), then the close; the
    original audit error is returned and nothing is appended. HCS (3b263c78):
    #701's arm (`8dcdca26`) was extracted into `roll_back_failed_append` and
    given the forfeit (nonce and credentials, the two maps HCS fills) before
    `close_uvm`. On both tiers an unconfirmed stop now says the sandbox may
    still be running. 8319ba75 makes the live AVF pins fail, not skip, when
    opted in but unable to run. 5b750ef4 (the pre-push review round)
    narrows AVF destroy's unconfirmed WARN to the stop's own error.
    07e22049 (#788's review round) makes both closes release the pending
    maps through `forfeit_pending_handshake` (one list) and rewords their
    unconfirmed WARN for the rollback caller.
    *(2026-11-29: the AVF count is five since 8e9974c0, and the fifth map's forfeit is proved at T13m (splice S08, `f61e01b4004e75f6`, at be82d382); the per-tier copies of the list are tracked in owed t11/12.)*
  - **Rulings.** rr-audit-attribution-2 (2026-10-29, the operator's pick):
    both arms as proposed, #701's HCS arm kept. rr-audit-attribution-11
    (arbiter): the Resolved status waits for these proofs.
  - **Pinned by**:
    - AVF, live in-crate (`PROXENOS_LIVE_AVF_TESTS`, a signed binary):
      `a_failed_created_append_stops_the_vm_and_releases_its_egress`,
      `the_create_rollback_forfeits_the_handshake_before_its_stop`,
      `an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`.
    - HCS (cfg(windows), hermetic):
      `a_confirmed_create_rollback_closes_the_row_and_releases_egress`,
      `an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown`.
    - Splices, authored and judged by a non-author verifier; panoptest
      0.5.0 on both boxes:
      - splice A1 (`e0744083cf59f4e3`) at 07e22049: discriminate
        `20261030-053927Z-47857-000000` MET, 1 selected / 1 failed;
      - splice A2 (`9d11387cdf177bb8`) at 07e22049: discriminate
        `20261030-054005Z-51122-000000` MET, 1 selected / 1 failed;
      - AVF control `20261030-054031Z-52821-000000` VIOLATED, 2 passed;
      - splice H1 (`ed4001d9943a5730`) at 07e22049 (mjolnir,
        `discriminate-package`, proxenos-sandbox): discriminate
        `20261030-053717Z-30980-000000` MET, 1 selected / 1 failed;
      - splice H2 (`9b85456bd423311c`) at 07e22049: discriminate
        `20261030-053743Z-22152-000000` MET, 1 selected / 1 failed;
      - mjolnir control `20261030-053756Z-8620-000000` VIOLATED, 2 passed.
      - Superseded, because the proved code changed after them: the AVF
        runs at 7879c629 (a pin could then pass by skipping), 8319ba75 and
        5b750ef4, and the HCS runs at 3b263c78 (07e22049 changed both
        closes).
    - A1 drops the rollback, A2 and H2 the forfeit, H1 the `close_uvm`.
  - **Residuals.** An unconfirmed stop leaves the row and entry ACTIVE, with
    egress unregistered and the handshake forfeited:
    - on AVF, until the supervisor, the wall clock or destroy observes it;
    - on HCS, whose supervisor is wall-clock-only, until the wall clock, a
      destroy or the next start's reconcile;
    - on both tiers, unregistering egress refuses only NEW connections: an
      egress tunnel spliced before the refused append stays open, and so do
      the accept loops the entry holds (AVF: control, egress, inference,
      agent; HCS: control, egress, inference), until the stop is observed.
      (Later, 2026-12-31: unregistering egress now ends the sandbox's open
      tunnels too, at the latest 5 s after it.)

    An observed stop whose row write then fails leaves the row ACTIVE with
    no entry until the next start's reconcile, and the caller reads the bare
    audit error (the T7a twins' shape, on both tiers). The T7a residuals
    carry over unchanged. HCS `create`'s call into the rollback is unpinned:
    a hermetic create cannot reach the append (`owed/release-readiness/t13/30`).
- **future/0156 — a direct capability revoke names its requestor**
  - **What shipped** (8ea57b2e). Every `capability.revoked` row from
    `revoke` names the root's owner, read in its existing pre-check outside
    the seal lock, and the revoking session. `revoke_session_capabilities`
    adds each root's owner beside its session. A failed row append is logged
    at ERROR, the cascade's other rows are still appended, and the first
    error is returned.
    *Later (2026-12-21, PR #998): a session close now also walks from live
    rows that are not roots (one in a loop of damaged parent ids, or below a
    root whose walk failed). Their `capability.revoked` rows name the owner of
    the capability the walk started from.*
  - **Rulings.** rr-audit-attribution-3 (the operator's pick of the fetch;
    no signature change). rr-audit-attribution-7 (the arbiter's PROCEED
    while the operator was away, confirmed by the operator on 2026-10-29):
    revoke wins, so the mark-then-append order stays and the atomicity half
    is an accepted residual.
  - **Pinned by**:
    - `a_revoke_rows_carry_the_owner_and_the_revoking_session` — splice S1
      (`ef6e21eaf25c4803`) at 7879c629: discriminate
      `20261030-044035Z-86674-000000` MET, 1 selected / 1 failed;
    - `a_session_close_rows_carry_the_owner_and_the_session` — splice S2
      (`c9b80cad6768a616`) at 7879c629: discriminate
      `20261030-044106Z-93030-000000` MET, 1 selected / 1 failed;
    - `a_failed_row_does_not_skip_the_rest_of_the_cascade` — splice S4
      (`e81f6d009d5d0072`) at 7879c629: discriminate
      `20261030-044148Z-6655-000000` MET, 1 selected / 1 failed;
    - t13/04's `a_failed_revoked_append_still_moves_the_generation`, re-proved
      under the rewritten body — splice S5 (`564eed19bdb20528`, the bump
      forgotten on the failed-append exit) at 7879c629: discriminate
      `20261030-044203Z-7708-000000` MET, 1 selected / 1 failed;
    - the hermetic control `20261030-044322Z-16631-000000` VIOLATED, 6
      passed;
    - the IPC door's row, in `capability_lifecycle_through_ipc` (daemon e2e;
      no splice).
  - **Residuals.** A revocation is unrecorded only under an audit-store
    fault, and the ERROR log names it; no repair path re-appends it. A
    session close's failed walk moves the revocation generation before the
    mark, by t13/04's pinned order: a spurious re-check, never a missed one.
  - **Normative text.** invariants.md's recipe-launch bullet and
    harness-recipes.md's failure-record list said the failed create's rows
    "are unattributed". Reworded by the operator's approval
    (rr-audit-attribution-8, 2026-10-29) to name the owner and the launching
    session, with the audit-store-fault residual. future/0156 is Resolved.
- **owed/release-readiness/t13/15 — a session close revokes every root past
  a failed one** (folded in by rr-audit-attribution-5; the item stays Owed)
  - **What shipped** (8ea57b2e, pinned in full by 7879c629). Every root is
    tried, and the first error is returned after the last. A root whose walk
    fails is logged and skipped. A root whose rows fail stays revoked, with
    its bump.
  - **Pinned by**:
    - `a_session_close_revokes_every_root_past_a_failed_one` — splice S3
      (`7398e34233cdc967`) at 7879c629: discriminate
      `20261030-044128Z-2412-000000` MET, 1 selected / 1 failed;
    - `a_session_close_revokes_every_root_past_a_failed_walk` (a trigger
      refuses one root's walk, each root in turn, so the refused root is
      walked first in one of the two runs whatever the store's order) —
      splice S6 (`3a6b0dc936a9800f`) at 07e22049: discriminate
      `20261030-053838Z-45055-000000` MET, 1 selected / 1 failed (run 0);
      hermetic control at 07e22049 `20261030-054012Z-51709-000000`
      VIOLATED, 6 passed. S6's run at 7879c629 is superseded (07e22049
      reworked the pin); S1–S5 stand at 7879c629, since engine.rs is
      byte-identical through 07e22049.
  - **Residual.** A failing `list_by_session` snapshot still returns before
    any root.
  - *Later (2026-12-21, PR #998): the residual is narrower. The close reads
    its live rows with a query of its own, not `list_by_session`. It returns
    before any root only when that read fails whole, because the store does
    not answer; a row it cannot read is skipped. After the roots it now also
    tries every other live row of the session that no walk has revoked, until
    a storage error other than an undecodable column ends that pass. The
    recorded patches of S3 and S6 no longer apply; both were cut again for
    this code and repeated, and the runs are in t13/15, "Shipped (the snapshot
    exit)".*

*Close texts (2026-10-30, release-readiness/T13f — the referenced form, as
T9's block above: the item below is indexed by `results/T13f.jsonl`,
registered in `results/evidence-registry.json`. PR #786. The item's fate is
recorded in its own header; this block records what shipped and the
evidence. The splices ran on the PR's final code head 8b4f0476, by
independent verifiers (not the author), panoptest 0.5.0 on mac-dev.)*

- **0194 — a model whose backend is known but down answers 503 +
  `Retry-After`, not 404, on the local seat and across the mesh
  (`docs/future/0194`, Gate RELEASE, REL-9)**
  - **What shipped.** A request that resolves to nothing servable, while a
    backend that serves its model is known-down, answers 503 +
    `Retry-After: 60` naming the backend's seat. The two cases:
    - a Local backend on this seat whose probe fails;
    - a present mesh peer's backend whose cross-node view is `Unreachable`.
    It covers an exact model id, a `Model` alias and an `Any` alias (every
    seeded brokered recipe's `proxenos/default`). The mesh half is a
    requester-side, RAM-only down set in `FleetView`
    (`crates/proxenos-pools/src/fleet.rs`), carried across pulls from the
    peer's previous slice while its view stays present and `Unreachable`.
    No wire change: the a2a projection already sends every Local view with
    its reachability, so a 0.31.0 server feeds it unchanged. Every entry
    passes the same gates the engine would apply with the backend up:
    - the flavor gate;
    - Local sovereignty (a hosted backend never counts);
    - the operator's fleet-use scope, per entry;
    - the view's survival of this snapshot's merge.
    An `Any` alias ignores a down backend on an absent peer: nothing clears
    an absent peer's down set until this seat restarts, and under `Any` one
    such entry would answer every request nothing else can serve; an exact
    model keeps the peer-unreachable 503 there. A removed, deleted or
    never-registered model, a disabled pool, and a class alias keep the
    404. `route.decided` still records
    `unresolved` / `no_eligible`, with no append to `ROUTE_OUTCOMES` or
    `FilterStageProto`. Every such refusal logs a WARN naming each down
    backend and its model.
    `EndpointError` gains an optional `Retry-After`.
  - **Rulings.** E1–E5 as a set (the operator, 2026-10-29):
    - local and mesh;
    - the backend-view discriminator plus the WARN, its costs accepted
      knowingly (a backend stopped for good but never removed answers 503
      until the operator removes it; no timed ceiling, since no measured
      number exists);
    - a constant 60 s `Retry-After`, read against Hermes's retry budget at
      v2026.9.21 (at least 360 s; by reading, not measured);
    - `route.decided` unchanged;
    - the messages; on return, the operator widened the message to name a
      refused credential.

    Also: an alias to a down exact model is included (the arbiter,
    provisional, then kept). On the peer-unreachable 503 path, only a LOCAL
    down backend replaces the 503: an asleep peer's 503 is never hidden by
    another peer's "retry shortly" (the operator, precedence (i)). A failed
    pool read is a 500 on the 404 path; on the peer-unreachable path it
    keeps the 503 in hand, unpinned for want of a fault seam, owed rather
    than accepted (the operator, 2026-10-30). A 404 skips the read when no
    backend in the snapshot could qualify. `Any` aliases are covered and
    class aliases carved out (the operator, 2026-10-30, after the final
    pre-check found the
    seeded `proxenos/default` still answered 404). The review then found
    that a backend down for good on an absent peer would answer every `Any`
    request nothing else could serve; the operator narrowed `Any` to ignore
    absent peers' entries (2026-10-30). The empty-catalog guard
    (C4) was dropped, since it turned a deleted model into a 503.
    *(2026-12-22: PR #1024 added the guard, by the operator's decision
    rr-empty-model-list-1. While an engine lists no models at all, a request by
    name for one it listed last reads the 503; a class alias keeps the 404,
    t13/33.)*
  - **Pinned by** `crates/proxenos-endpoint/tests/integration/backend_down.rs`
    (25 tests), the pools table and proptest
    (`crates/proxenos-pools/tests/integration/fleet_down/`, 17 rows, 512
    cases), and `a2a_two_seat_end_to_end`'s real pull of a down view
    (`crates/proxenos-daemon/src/a2a.rs`). Each was proved to discriminate:
    fresh verifiers ran each splice with panoptest `discriminate` at
    8b4f0476, each MET:
    - S1 the local down check removed: `20261030-193145Z-6508-000000`, 5/5;
    - S2 the mesh half skipped: `20261030-193301Z-8326-000000`, 2/2;
    - S3 the carry ignores reachability: `20261030-194036Z-44258-000000`, 3/3;
    - S4 a2a projects reachable views only: `20261030-193313Z-8952-000000`, 1/1;
    - S5 no `Retry-After` header: `20261030-193335Z-9801-000000`, 4/4;
    - S6b no Local-sovereignty gate: `20261030-193347Z-10328-000000`, 2/2;
    - S7 no flavor gate: `20261030-193355Z-10770-000000`, 2/2;
    - S8 no presence deferral: `20261030-193405Z-11286-000000`, 1/1;
    - S9 the NoEligible arm skips the down check:
      `20261030-194131Z-46501-000000`, 3/3;
    - S12 no merge-survival filter: `20261030-193416Z-11859-000000`, 2/2;
    - S13 the old 404-only gate on NoEligible:
      `20261030-194202Z-48150-000000`, 2/1;
    - S14 any down backend wins the peer-unreachable 503:
      `20261030-194216Z-48737-000000`, 2/2;
    - S15 a present peer's down backend hides the asleep peer:
      `20261030-194225Z-49192-000000`, 2/1;
    - S16 the message without the credential case:
      `20261030-193425Z-12487-000000`, 2/2;
    - S17 the `Any` arm removed:
      `20261030-194239Z-50009-000000`, 8/3 (the two `Any`-503 pins and
      the `Any` flavor pin's OpenAI 503 red; the class, nothing-down and
      other `Any` 404 pins green);
    - S19 `Any` keeps absent peers' entries:
      `20261030-193448Z-13799-000000`, 2/1;
    - S23 a down entry copies the wrong `model_variant_id`:
      `20261030-193456Z-14288-000000`, 18/2;
    - S25 the no-backend-qualifies early return made unconditional:
      `20261030-193541Z-20056-000000`, 7/7.

    The control is `20261030-194306Z-50985-000000` (41/41 pass). The
    hermetic repro on the pre-fix source (39812f5f): 7 of the 12 first
    pins red, so the local case was real before the fix.
  - **Not discriminated.** S18 (the per-entry fleet-use scope filter
    deleted): `20261030-193437Z-13210-000000`, VIOLATED, 14/0.
    `fleet_use_patterns` has no production writer: `RegistrySnapshot::new`
    sets `None`, and only the routing crate's tests set it otherwise, so
    the filter cannot drop an entry in a running daemon today
    (`owed/release-readiness/t13/34`).
  - **Gates.**
    - odin's full gate (`tools/fleet/remote-gate`, under fleet-lock) at
      the final code head 8b4f0476, 2026-10-30 19:45–19:53Z: PASSED, 0
      DEFERRED (the app-frontend lane skipped on odin for want of
      `app/node_modules`; CI's app job runs it).
    - mac-dev `gate.sh fast` at every round's head, PASSED at 8b4f0476's
      code; `gate.sh win` (the pre-push hook) at every push.
    - CI, including its linux lane, accepted the final head (the record
      cites the run).
  - **Prose sweep** (the corrected fact: "a down backend's model is a 404 /
    not a known model"; `scripts/prose-grep.sh` over `crates/` and `docs/`
    for `not a known alias`, `list_routable_pools`, `Unresolved`, `404`,
    `503`, `Retry-After`), every hit classified at 72797269: `not a known
    alias` 9 (1 updated, 1 still true, 7 historical); `list_routable_pools`
    53 (1 updated, 1 historical, 51 unrelated); `Unresolved` 147 (5
    updated, 58 still true, 10 historical, 74 unrelated); `404` 2015 (60
    updated, 2 stale, 9 still true, 22 historical, 1922 unrelated); `503`
    1718 (81 updated, 6 still true, 17 historical, 1614 unrelated);
    `Retry-After` 32 (21 updated, 8 historical, 3 unrelated). The two
    stale hits were fixed in 4aee9c95: the `not_found` doc in
    `crates/proxenos-endpoint/src/error.rs`, and the host-listener guard
    test's list of dispatch codes, whose "never a 403" was also stale
    since gortyn/1.1's grant-plane refusal. Not stale but uncovered:
    `docs/user/local-endpoint.md` does not mention the backend-down 503
    (owed t13/37).
  - **Residuals.** Every item below is owed under
    `owed/release-readiness/t13/`:
    - the WARN is not rate-limited (t13/28);
    - an LM Studio or oMLX catalog that answers 200 empty is not a fault
      (t13/29); *(2026-12-22: PR #1024 added the guard, by the operator's
      decision rr-empty-model-list-1. While an engine lists no models at all, a
      request by name for one it listed last reads the 503; a class alias keeps
      the 404, t13/33.)*
    - a probe failure records no cause, so a refused credential answers the
      same "retry shortly" 503 (t13/31);
    - a class alias over a down backend answers 404 (t13/33);
    - the unpinned scope filter (t13/34);
    - the read-failure branch on the peer-unreachable path is unpinned, for
      want of a pool-registry fault seam (t13/35, the operator's ruling of
      2026-10-30);
    - a peer that leaves the mesh keeps answering the peer-unreachable 503
      for its models until this seat restarts, since no fleet slice is ever
      deleted (t13/36);
    - the user guide (`docs/user/local-endpoint.md`) does not describe the
      backend-down 503 or `Retry-After` (t13/37).

    The WARNs are log-only and unpinned: the tests do not capture tracing,
    so no splice proves a refusal logs one.

    A requester that restarts, or first pulls a peer, while that peer's
    backend is already down has no previous slice to carry, so that outage
    answers 404 (the requester-side design the operator chose, E1–E5).

    Not measured live: the fix was proved
    hermetically, not re-run against a real backend restart.

*Later (2026-12-21, PR #993): three statements above no longer hold. "Every such refusal logs a WARN
naming each down backend and its model": the first refusal of an outage is a WARN and its repeats
are the same line at `debug`. The residual "the WARN is not rate-limited" is closed (owed t13/28).
The residual "the read-failure branch on the peer-unreachable path is unpinned" is closed (owed
t13/35). Still true: no test captures tracing, so none observes the line itself.*

*Close texts (2026-10-29, release-readiness/T13g — the referenced form, as
T9's block above: the items below are indexed by `results/T13g.jsonl`,
registered in `results/evidence-registry.json`. PR #787. Each future's fate
is recorded in its own header; this block records what shipped and the
evidence. The splices ran on the PR's final head 14792db2, by an independent
verifier (not the author), panoptest 0.5.0 on mac-dev and on odin.)*

- **0112 — the egress proxy admits exactly the policy's own host grammar**
  - **What shipped.** `DnsHostPattern::matches` holds the connection target to
    the body grammar `DnsHostPattern::parse` holds a pattern to (one helper,
    `host_grammar_error`): after the same normalization, a host with an
    empty label, a leading or trailing dot, or a character outside
    `[a-z0-9.-]` matches nothing, so `.github.com` and `x..github.com` no
    longer match `*.github.com`; such a CONNECT is an audited `403
    destination_not_in_policy` at row 5. The `.mesh` claim (`is_mesh_host`)
    is untouched, so no spelling can leave it for the resolver.
  - **Rulings** (the operator, 2026-10-29): the grammar applies in the
    MATCHER, not the CONNECT parser, so a refused name keeps its audit row —
    a deviation from the future's "the parser and the matcher", stated;
    today's grammar only (no LDH label rules, and no owed item: once both
    sides speak one grammar no admitted name gains reach from LDH); the
    gortyn/3.2 known_hosts derivation is unchanged, a superset of the
    language the proxy now admits (it can keep a line for a refused name,
    never drop one for an admitted name).
  - **Pinned by** (each red under its splice):
    - the grammar check removed from `matches`:
      `host_grammar_table::matched_hosts_obey_the_policy_grammar_and_the_mesh_claim_does_not_narrow`
      and
      `host_grammar_proptest::every_matched_host_is_an_exact_pattern_the_matcher_subsumes`
      red; splice S1 (`590ede05e3d38a5f`) at 14792db2: discriminate
      `20261030-062340Z-64911-000000` MET, 4 selected / 2 failed; control
      `20261030-063003Z-80119-000000` VIOLATED

- **0158 — egress judges the address an admitted name resolves to**
  - **What shipped.** The proxy resolves a non-`.mesh` name ONCE, after the
    policy and capability rows and before `allowed` (row 6f), judges every
    answer against ONE deny set (`proxenos-capabilities/src/address.rs`),
    and dials only the judged addresses (no second resolution). Always
    forbidden, no override: loopback, all of `0/8`, link-local (cloud
    metadata), multicast, broadcast, `::`, and the IPv4-mapped,
    IPv4-compatible and NAT64 forms of any of them →
    `destination_address_forbidden`, and one bad answer refuses the whole
    name. Private (RFC 1918, CGNAT, unique-local) is refused unless an
    admitting destination carries the new `allow_private_addresses` opt-in
    (proto field 5, `optional`, written only when true, so stored rows keep
    their bytes; the wider value in the attenuation order) →
    `destination_address_private`. No answer → `dns_resolution_failed`,
    refused before `allowed` but answering `502` (it may be transient). A
    revocation or expiry during resolution is judged before `allowed` (row
    6g). The write doors (recipe insert and update, IssueCapability,
    AttenuateCapability's child) refuse `localhost` (label-anchored) and
    forbidden literals, never at decode; an update judges only the
    destinations it adds or changes. `proxenos-test-client` gains
    `--ssh-private` and `recipe allow-private` (in place, same id); the app
    carries the bit through (its control is owed t13/27). Two
    `NETWORK_DENIAL_REASONS` strings appended. *(2026-12-22: PR #1024 added
    that control, a box on each row of the recipe editor but a `.mesh` one.)*
  - **Rulings and deviations** (the operator, 2026-10-29, through the arbiter
    session unless noted): the deny set and the any-address rule; the whole
    of `0/8`; the per-destination private opt-in, absent = deny; the floor
    before `allowed` and its two reasons; the write doors and the whole
    `.localhost` tree, label-anchored; test seams only for in-process tests,
    daemon-tier tests on a LAN-bound upstream with the opt-in; a NAT64
    address embedding a private IPv4 is Private; a resolution failure
    answers `502` (ruled in the builder's tab after a side agent's retry
    concern); a write-time refusal of un-opted LAN literals was built and
    REVERTED (it blocked the only route to HTTPS and base-URL LAN
    destinations), so LAN literals are judged at dial. The arbiter's
    provisional rulings: the `recipe allow-private` edit path; the re-check
    during resolution; a direct recipe can no longer reach a model server on
    the host's loopback (future/0016's `nip.io` workaround ends; the broker
    or a LAN bind with the opt-in remain) (the third confirmed by the
    operator, 2026-10-29). Census (operator-run, 2026-10-29): no private rows on the fleet; one forbidden row (a
    `localhost:2222` destination on thor) is refused at dial after the
    merge.
  - **Residuals.** 6to4, Teredo, the local-use NAT64 prefix, `fec0/10` and
    `240/4` are not judged as embedded or forbidden; a numeric spelling the
    resolver reads (`2130706433`) passes the write door and is refused at
    dial; resolution has no deadline of its own and runs under the
    connection's `MAX_INFLIGHT_EGRESS` permit, as the connect did before;
    the mesh-shape rule still judges the whole policy at an update (owed
    t13/32); which clients retry a CONNECT 502 is unmeasured. Not run for
    this PR: the Firecracker live arms, the AVF live egress arm (only the
    registration-refusal probe ran) and the HCS arm.
    *Dated note (2026-11-03, the #786 review's F6,
    `release-readiness/main-findings-786`):* the resolution residual is
    closed by `RESOLVE_DEADLINE` (30 s): past it the request is refused
    `dns_resolution_failed` (`502`), and the lookup keeps the connection's
    `MAX_INFLIGHT_EGRESS` permit until the OS resolver gives up (the
    operator's ruling rr-main-findings-2). Measured on odin: glibc gives up
    after 20 s, systemd-resolved's nss-resolve after 120 s. Pinned by
    `the_resolve_deadline_refuses_while_the_lookup_keeps_its_permit` (both
    orderings): splice B20-S2 (the deadline removed, `d703bf8f51c18d14`) at
    8de54fb8: discriminate `20261104-060718Z-11137-000000` MET, 1 selected /
    1 failed; splice B20-S3 (the lookup's permit share dropped,
    `f9df6b2085e2f308`) at 8de54fb8: discriminate
    `20261104-060754Z-13225-000000` MET, 1 selected / 1 failed; control
    `20261104-060858Z-22282-000000` VIOLATED. Residual (owed t13/46, which
    predates #801): nothing watches the client while a name resolves, so a
    client that gives up (its own connect timeout, or the `502`) and
    reconnects starts a new lookup while the old one still holds its
    permit; one stuck name can hold several permits on any host. The
    `B20-S*` labels are this note's own and distinct from the `S*` splices
    above. The text above stands as recorded.
    *Dated note (2026-11-03, the #786 review's F10,
    `release-readiness/main-findings-786`):* `AttenuateCapability`'s child
    now judges the address rule beside its parent, as an update does: a
    legacy `localhost` row the child carries through identical is kept
    (refused at dial), and an added or changed one is still refused.
    Deviation from the write-door sentence above, for the attenuate door
    only, on the operator's ruling rr-main-findings-1 (Q1, the route; Q3,
    the invariants.md wording). S16b's pin
    (`the_grant_writers_refuse_a_localhost_destination`) still discriminates
    under it: its `app.localhost` child is an ADDED row beside the
    `*.localhost` parent. Pinned by
    `attenuate_keeps_a_legacy_localhost_row_it_carries_unchanged`: splice
    B20-S1 (the attenuate arm back to whole-policy, `23798dc96f902830`)
    at 8de54fb8: discriminate `20261104-060646Z-9740-000000` MET, 1 selected
    / 1 failed; control `20261104-060858Z-22282-000000` VIOLATED. The text
    above stands as recorded.
    *Dated note (2026-11-04, release-readiness/T13k):* the runs the F6 and
    F10 notes cite now have a registered record, T13k's block below
    (`results/T13k.jsonl`), whose evidence carries their verdicts.
  - **Pinned by** (each red under its splice):
    - the forbidden check removed from `resolve_and_judge`:
      `a_name_resolving_to_the_metadata_address_is_refused_before_allowed` and
      `localhost_is_refused_by_the_floor_and_never_dialed` red; splice S3
      (`83b4cf9c23c7e55f`) at 14792db2: discriminate
      `20261030-062618Z-71713-000000` MET, 2 selected / 2 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - only the first answer judged:
      `a_mixed_answer_is_refused_whole_in_either_order` red; splice S4
      (`35cf3e8e5d2d0bc2`) at 14792db2: discriminate
      `20261030-062751Z-74396-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the mapped / compatible / NAT64 canonicalization dropped: the
      `address_floor` table and proptest red; splice S5 (`b99a71a81ec22255`)
      at 14792db2: discriminate `20261030-062447Z-67216-000000` MET, 5
      selected / 3 failed; control `20261030-063003Z-80119-000000` VIOLATED
    - the revocation subscription moved below the resolution:
      `a_revocation_during_resolution_is_refused_before_allowed` red; splice
      S6a (`ec2202f82fb65fea`) at 14792db2: discriminate
      `20261030-062806Z-74978-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - row 6g deleted: the same pin red; splice S6b (`b05cff0ef24d10eb`) at
      14792db2: discriminate `20261030-062820Z-75516-000000` MET, 1 selected /
      1 failed; control `20261030-063003Z-80119-000000` VIOLATED
    - a resolution failure answering 403:
      `an_unresolvable_name_is_refused_before_allowed` red; splice S7
      (`cd99791be680c5e2`) at 14792db2: discriminate
      `20261030-062837Z-76159-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - a `.mesh` host resolved: `an_admitted_seat_never_reaches_the_resolver`
      red; splice S9 (`9a7d5c0fabf0a4ae`) at 14792db2: discriminate
      `20261030-062852Z-76905-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the diff's fifth `private` member dropped:
      `a_private_address_opt_in_flip_is_a_visible_member_change` red; splice
      S10 (`06bcdf78c8920e55`) at 14792db2: discriminate
      `20261030-062919Z-78011-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the lattice implication dropped: the `private_opt_in` table and proptest
      red; splice S12 (`088654c31bba2b41`) at 14792db2: discriminate
      `20261030-062500Z-67867-000000` MET, 6 selected / 2 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - `Some(false)` encoded for a row without the opt-in:
      `the_opt_in_is_written_only_when_true_and_absent_decodes_as_deny` red;
      splice S13 (`7c45eb0bd445e32c`) at 14792db2: discriminate
      `20261030-062513Z-68540-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - `admits_private` ignoring the opt-in:
      `the_proxy_read_asks_the_destinations_that_admit_under_the_admitting_protocol`
      and `a_private_answer_needs_the_destinations_opt_in` red (the
      `private_opt_in` proptests cannot see this splice, by construction);
      splice S14 (`87fa5ea11b7ef3c7`) at 14792db2: discriminate
      `20261030-062529Z-69471-000000` MET, 7 selected / 2 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the `localhost` test made a lexical suffix test: the `write_address`
      table and proptest red; splice S15 (`e55cf0da30266606`) at 14792db2:
      discriminate `20261030-062545Z-70257-000000` MET, 8 selected / 3 failed;
      control `20261030-063003Z-80119-000000` VIOLATED
    - the address rule dropped at the recipe store's insert:
      `registration_and_update_refuse_localhost_and_forbidden_literals` red;
      splice S16 (`e83a59eba43e6990`) at 14792db2: discriminate
      `20261030-062930Z-78452-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the address rule dropped at `check_grant_write_rules`:
      `the_grant_writers_refuse_a_localhost_destination` red; splice S16b
      (`f30405cde0f1b8ce`) at 14792db2: discriminate
      `20261030-062954Z-79567-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - `check_write_addresses_beside` judging the whole policy:
      `an_update_keeps_a_legacy_localhost_row_it_does_not_touch` and
      `an_update_is_refused_iff_a_row_it_adds_or_changes_fails` red; splice
      S17 (`557d89637967c663`) at 14792db2: discriminate
      `20261030-062600Z-70945-000000` MET, 2 selected / 2 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - the update DOOR judging the whole policy:
      `an_update_keeps_a_legacy_localhost_row_it_does_not_touch` alone red
      (the door's one pin); splice S17d (`8927e0482b47e5a7`) at 14792db2:
      discriminate `20261030-062942Z-78904-000000` MET, 2 selected / 1 failed;
      control `20261030-063003Z-80119-000000` VIOLATED
    - the seam guard passing a line that merely contains `fn <seam>`:
      `the_seam_guard_sees_every_use_and_passes_definitions_and_docs` red;
      splice S18 (`4fc64d484866e753`) at 14792db2: discriminate
      `20261030-062905Z-77461-000000` MET, 1 selected / 1 failed; control
      `20261030-063003Z-80119-000000` VIOLATED
    - Linux, on odin under fleet-lock: `admits_private` always false:
      `sandbox_live_e2e::live_dns_allow_list_egress_allows` red (the proxy
      refused the LAN echo as private; curl got a 403); splice L1
      (`66e2b3cb8ef80f84`) at 14792db2: discriminate
      `20261030-063508Z-3458127-000000` MET, 1 selected / 1 failed; control
      `20261030-063552Z-3485490-000000` VIOLATED

*Close texts (2026-10-30, release-readiness/T13h — the referenced form, as
T9's block above: the item below is indexed by `results/T13h.jsonl`,
registered in `results/evidence-registry.json`. Branch
`release-readiness/egress-attribution`. This is the line T13e's block said
would follow. The item's fate is recorded in its own header; this block records
what shipped and the evidence. Splices were authored and run by an independent
verifier (not the author), predictions written first, panoptest 0.5.0 on
mac-dev; the patches, predictions and transcripts are under
`results/transcripts/T13h/`.)*

- **future/0150 — an egress grant verdict names the requesting sandbox, and a
  stale seat's window is per sandbox**
  - **What shipped.** `EgressOp` gains `requester: Option<SandboxId>` (d0b6fe20).
    `ServeConsumer::EndpointDispatch` carries it, set from the ingress's sandbox
    (b142b188). `ServeConsumer` and `serve_resolved` are `pub(crate)`, and
    `serve_target`, the mesh door, passes `MeshDispatch` itself (eb66ce11).
    `GrantEgressAuthorizer::record` stamps it as `actor_sandbox` on `grant.allowed`
    and `grant.denied`, on every path that records. `GrantPlane::should_audit_stale_denial`
    keys on the requesting sandbox within each class's window (fa3450ad, per class
    since b142b188), so a stamped stale row cannot name only the first sandbox
    refused; a denial in a new window clears that class's keys. No audit kind, payload field,
    reason string, hash format, migration, wire tag, IPC code or config key changes.
  - **Rulings.**
    - rr-audit-attribution-13 (b), the operator: the requester rides on the op,
      for the audit row only; the trait is unchanged.
    - W1 (rr-audit-attribution-8) and the dated ledger clause
      (rr-audit-attribution-24 (b)), the operator: invariants.md's grant-plane
      verdict bullet and audit-kind ledger. The clause was re-affirmed after review
      (rr-audit-attribution-29).
    - The first delta's MAJOR, the operator: fix + one scoped delta. It supersedes the
      arbiter's stated residual for X3b (rr-audit-attribution-30, -31).
    - The scoped delta, the operator: no seam at all. It replaces the source scan the
      arbiter had ruled (rr-audit-attribution-33, -34).
    - rr-audit-attribution-25 (c), the operator: the per-sandbox window at
      egress and signing, with ssh admission passing `None`; W3a, W3b and W3c as
      drafted (invariants.md, ADR 0029, the arming runbook); and the restart
      clause corrected.
    - rr-audit-attribution-27, the arbiter: the residuals below are stated, not
      pinned.
    - rr-audit-attribution-31 (a), the operator: the limiter's memory bound,
      wording only.
  - **Deviation.** Signing's rows change knowingly: stamped since gortyn/5.3
    P5-4 under the class-keyed window, its stale rows named the first sandbox;
    a stale seat now writes more of them, never fewer.
  - **Pinned by** (at b142b188 unless marked, each discriminate MET with the named
    pin red; counts are selected / failed):
    - the channel rule, `the_egress_op_carries_the_ingress_sandbox`: E1
      (`7a78f4ebde4cc0d9`) and E1b (`95025d752522d1d7`), at eb66ce11,
      `20261031-024429Z-99687-000000` and `20261031-024437Z-350-000000`, 1 / 1 each; E2
      (`952b116a7eca4729`) `20261031-004830Z-41964-000000` 101 / 1 (58 run), and the same
      patch re-observed (E2t) because that package filter stopped under fail-fast
      before E2's second pin, `channel_request_dispatches_with_sandbox_attribution`:
      `20261031-005559Z-86044-000000` 2 / 2;
    - `route.decided`'s envelope, through real SQLite,
      `channel_request_dispatches_with_sandbox_attribution`: E2b
      (`673c08cecafddce0`) `20261031-004837Z-42454-000000` 1 / 1;
    - the mesh door, at eb66ce11, `the_egress_gate_is_endpoint_dispatch_only` and
      `consumer_discriminant_threads_to_credential_resolved`: the door passing the
      endpoint variant, X3c (`fce3fa0bce206db6`) at f5c251c0
      `20261031-070154Z-10892-000000` and with a sandbox, X3d (`a6a8c1074bf88ff1`) at
      eb66ce11 `20261031-024152Z-75907-000000`, each 2 / 2; the gate alone, G1
      (`2440f32ee5cb1dd1`) `20261031-024446Z-1703-000000` 1 / 1;
    - `EgressDenied`'s policy, at f5c251c0,
      `serve_error_policy_methods_agree_with_the_contract`: `audit_as_denied` flipped, F1
      (`0938cddd109afc47`) `20261031-065816Z-72792-000000` 1 / 1; `wire_reason` folded
      into `internal`, F3 (`e0315c61d57255a6`) `20261031-070029Z-97065-000000` 1 / 1;
      `failover_eligible` flipped, F2 (`90b5b83554b1ec8d`)
      `20261031-065921Z-84956-000000` 4 / 1, the unit test alone, since `forward_chain`
      matches `EgressDenied` before it asks that method; and that walk itself,
      `a_denied_hosted_candidate_fails_over_to_a_local_one`, F4 (`147d786c81248f09`)
      `20261031-070351Z-24129-000000` 1 / 1;
    - the endpoint-arm tests on their real HTTP path, at eb66ce11 unless marked, each 1 / 1:
      `hosted_dispatch_is_unchanged_without_an_egress_authorizer` H1
      (`1981b840aed5d103`) `20261031-024258Z-90731-000000`;
      `an_egress_denial_refuses_before_the_credential_resolve` H2
      (`78eba76bc98486db`, the gate moved below the resolve) at f5c251c0
      `20261031-070136Z-9955-000000` and H8 (`3edd635bb1d6a3e0`, the gate returning
      another eligible variant) at f5c251c0 `20261031-070145Z-10433-000000`;
      `the_egress_gate_skips_local_sovereignty` H3
      (`9e3886a83d694f00`) `20261031-024316Z-92281-000000`;
      `the_egress_op_describes_the_resolved_candidate` H4a (`a8a421f906bc0fc8`)
      `20261031-024326Z-94495-000000` and H4b (`36313b5fa3a4b28b`)
      `20261031-024335Z-95836-000000` and H4c (`4300267338d1bee8`, the class ignoring
      the live override) `20261031-024344Z-96406-000000`;
      `an_unclassified_model_carries_no_request_class`
      H5 (`1b59c74892c1b219`) `20261031-024353Z-97014-000000`; and the
      `credential.resolved` table's arms, H6 (`2c0410b6123b2acd`)
      `20261031-024402Z-97644-000000` and H6b (`310661d22f049e23`)
      `20261031-024411Z-98268-000000`;
    - the stamp, through `RecordingAudit::sole`: E3 (`71088cbc112ec8bf`)
      `20261031-004843Z-43085-000000` 16 / 6, E4 (`194c52932c3e8033`)
      `20261031-004852Z-43565-000000` 16 / 3, E7 (`056ffd1e93ac64ed`)
      `20261031-004916Z-45024-000000` 16 / 7;
    - the arms around it, `a_panicked_verdict_task_denies_and_names_the_sandbox`:
      E5 (`66e1e677eaf4bdfa`) `20261031-004900Z-44104-000000` 1 / 1 and P1
      (`da2ca35315bb5428`, the arm answering another reason)
      `20261031-005511Z-84246-000000` 1 / 1;
      `a_host_less_url_denial_names_the_sandbox`: E6 (`49bc8c091b94ec18`)
      `20261031-004908Z-44607-000000` 1 / 1;
    - a host-loopback row, `a_host_loopback_verdict_row_names_no_sandbox`: X1
      (`b71d3a89013b58c1`, with a refused ask) `20261031-005137Z-54958-000000`
      16 / 2; a user, session and task stamped: X5 (`37884e2b9dadfe4c`)
      `20261031-005420Z-81508-000000`, X5b (`c9258134e4441cc8`)
      `20261031-005429Z-81968-000000`, X5c (`4f757c27bf46b616`)
      `20261031-005437Z-82389-000000`; a sandbox borrowed: X6a
      (`d321266ef7d6557e`) `20261031-005444Z-82866-000000`, X6b
      (`4ace0bc94fcdb1f9`) `20261031-005453Z-83284-000000`, each 1 / 1;
    - the requester reaching the binding match, the covering-grant tests: X2a
      (`6f01307669b5b712`) `20261031-005146Z-55498-000000` 16 / 5;
    - the limiter,
      `a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys`:
      all at 0c2afa3e: L1 (`c40bc3b04cd2d989`, also the egress and signing pins)
      `20261031-013140Z-3112-000000` 8 / 8, L2 (`7c0ace26f70d994c`)
      `20261031-013152Z-3870-000000` 1 / 1, L2b (`a49b476143d7bc43`, the keys never
      pruned: only the size assert goes red) `20261031-013202Z-4485-000000` 1 / 1,
      L5 (`c1d5799c766924fd`, one entry for every class, also
      `a_stale_denial_audits_once_per_class_per_window`)
      `20261031-013216Z-5667-000000` 2 / 2, L6 (`33ce65bdc59e9f45`, one index
      across classes: a clock step one class sees clears the others)
      `20261031-013232Z-8565-000000` 1 / 1;
    - each point's window, `a_stale_set_records_one_row_per_requesting_sandbox`: L3
      (`c4ba0fa29141e10e`) `20261031-004958Z-47258-000000` 1 / 1;
      `a_stale_set_records_one_signing_row_per_requesting_sandbox`: L4
      (`6ea76109e2571746`) `20261031-005012Z-47951-000000` 3 / 3;
      `stale_admissions_share_the_class_row`: X4 (`fbd67c6e651126fd`)
      `20261031-005412Z-81007-000000` 1 / 1;
    - the S5 pin, re-proved after its edit,
      `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`: S5R
      (`9d2230fab51f9a49`) `20261031-005042Z-49702-000000`, S5U
      at 0c2afa3e (`317f52f2dd9b9781`) `20261031-013245Z-9256-000000`, S5V
      (`03a238a6b4c0cf82`, reaching `finite=false`)
      `20261031-005115Z-52906-000000`, each 3 / 3;
    - controls, VIOLATED with nothing failed:
      `20261031-004649Z-25663-000000` (16), `20261031-004717Z-28105-000000` (843),
      `20261031-004816Z-40841-000000` (16); at 0c2afa3e
      `20261031-012637Z-41855-000000` (14), `20261031-012656Z-45963-000000` (843);
      at eb66ce11 `20261031-023940Z-47171-000000` (8),
      `20261031-023947Z-47732-000000` (843); at f5c251c0
      `20261031-065516Z-57293-000000` (11), `20261031-065712Z-60768-000000` (843).
  - **Tripwires, for the visibility.** The guarantee that another crate cannot name a
    consumer is the compiler's `pub(crate)`. `serve_target`'s two `compile_fail` doctests
    are tripwires for its two plain openings, each proved by `discriminate-doc` at
    f5c251c0, the merged head: a root re-export, T1 (`86d16fde2470b227`)
    `20261031-065810Z-72425-000000`, "selected 2, failed 1", the root-import doctest; a
    public module with a public type, T2 (`94c947f02cd94818`)
    `20261031-065812Z-72533-000000`, "selected 2, failed 1", the module-path doctest.
    Control `20261031-065457Z-56524-000000`, "selected 2, failed 0". A renamed re-export
    gets past both: T3 (`f0e634bc95ae170e`) `20261031-065813Z-72664-000000`, "selected 2,
    failed 0". Read this suite by those lines, not its verdict: it records any nonzero
    exit as VIOLATED, a zero-selected filter included (`20261031-065515Z-57216-000000`,
    `INSTRUMENT:`, exit 3). Their limits are in `future/0150`'s residuals.
    *(Dated note, 2026-11-03, #800: from #800 the suite ends an instrument fault by
    SIGKILL, which panoptest records as `instrument_error` (reason `tool_error`); the
    runs cited here predate that and read as stated above.)*
  - **Recorded, not pins.** Ten `cargo check` attempts to reach the consumer from
    outside the crate, each exit 101, at eb66ce11. Eight are caller-side and fail on the
    visibility whatever the spelling: the daemon naming `ServeConsumer`, a seventh argument
    to `serve_target`, the private module path, and the earlier dodges (an alias, a macro,
    an include, a file outside `crates/`, a `target` directory). Two re-export from the
    endpoint, `ServeConsumer` and `serve_resolved`, and fail because each is `pub(crate)`.
    The records, `run_cf.py` and its `cf.json` are in
    `results/transcripts/T13h/eb66ce11/macdev/`, and the `CF-*.patch` probes in its
    `splices/`; the paths inside are the author's worktree as run, and nothing re-runs
    them.
  - **History.** The first batch at fa3450ad left E2b, E5, E6 and X4 surviving; they
    were pinned in 14b2812a and are cited above at their current head. Review round 1
    moved the requester into the variant (b142b188), which removed the code splice X3
    spliced. The delta then caught that this close text overstated it as
    "unrepresentable": `serve_target` still took its consumer from the caller, and at
    b142b188 the daemon's literal could pass `EndpointDispatch { requester: Some(..) }`
    with every test passing (X3b, `d38d00b1dbc0318c`,
    `20261031-005305Z-68658-000000`, 843 / 0). 0c2afa3e fixed the door's consumer behind a
    `#[doc(hidden)] pub serve_target_as`; bed061ec and 03b2672b pinned that with source
    scans, which deliberate dodges got past. The scoped delta showed that was the wrong
    level, and eb66ce11 removed the hidden door and the scan. Earlier batches' records
    stay under `results/transcripts/T13h/`. A run is a live pin only where "Pinned by"
    cites it: those at b142b188 and 0c2afa3e prove code that did not move after them.
  - **Survivor** (VIOLATED, stated below): X2b (`7ae108489a6e2e96`, a verdict tailored
    to refuse some sandbox ids) `20261031-005200Z-56125-000000` at b142b188, 843
    selected / 0 failed.
  - **Residuals, stated in the as-built.**
    - "Never matched" holds by structure: `ClassOperation` has no requester
      field and `requester` reaches only `record`.
    - Another crate cannot name a consumer, and `serve_target` always serves as the
      mesh's. The endpoint arm stays reachable through its two public doors,
      `serve_connections` and `router` with an `Attribution` extension, with whatever
      sandbox id the caller passes. No test pins against a mesh handler using them: a
      rough reroute through `serve_connections` compiles and fails the mesh tests (X9,
      `ab4344209c13996a`, `20261031-024455Z-2187-000000`, 843 selected, 568 run, 3 failed
      under fail-fast), but incidentally, on its shim's own errors, and a tidier one
      would pass. (2026-10-30, the operator: a type-level guard is a design question,
      `owed/release-readiness/t13/39`.)
    - The doctests' limits: `future/0150`'s residuals (the operator's ruling, 2026-10-30).
    - `code_only`, which the older source scan still uses, misses raw C strings:
      `owed/release-readiness/t13/38`.
    - No test puts a stamped verdict row through the store's `actor_sandbox`
      foreign key. `route.decided` meets the same key with the same id at the
      same ingress (asserted through real SQLite), and signing's stamped rows
      were seen live (gortyn/5.4). If that is wrong, the row is lost and an
      ERROR is logged.
    - One stale row and one limiter key per distinct sandbox refused during the
      window (the ceiling, 90 days by default), destroyed sandboxes included. Rows
      are written only while the seat is stale. The keys persist until that class's
      next stale denial in a later window, or a restart, bounded to one window's
      worth per class. A seat running many sandboxes while stale is unmeasured, with
      no cap, by the operator's ruling.

*Close texts (2026-11-02, release-readiness/T13i — the referenced form, as T9's
block above: the items below are indexed by `results/T13i.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/avf-binding-port`, PR
#796, merge-base `0b40d3a7`, the final code head `f3d7880b`. One item per plan row
(`C1`–`C5`), plan question (`Q1`, `Q8`), plan clause-1 leg (`Leg-a`–`Leg-d`) and
ruling that owes a claim. Splices were authored by the building sessions, NOT by an
independent verifier, and the arbiter re-read their records; patches, digests and
rows are `results/transcripts/T13i/splices/BATCH.md`, "row N" below. Each run ran
on the head named with it; rows at an earlier head are live because their patch
still applies at `f3d7880b` and their pin's body is unchanged since, except as
stated. A row MET means the named pin failed under the splice, 1 selected / 1
failed unless marked; a control VIOLATED means every pin passed. Rows 1-21's verdicts left the panoptest store, so the twenty patches re-ran unchanged at `f3d7880b` as rows 111-131, each the original row plus 110; `results/transcripts/T13i/evidence/` holds the record's copy of the verdicts. "No discriminating
pin" means no splice ever turned the claim's test red, so a green run is all there
is. No separate delta ran on the item-1 fix round by the operator's ruling (via
proxenos-cf, about 23:30 PST 2026-11-01); the review after this block runs from
`52a2e899` and covers it.)*

- **future/0323 — no descriptor or thread of proxd's outlives an AVF sandbox**
  - **What shipped.** By construction: `proxenos-avf` owns the console's guest-facing
    ends and closes them with the VM, and dropping `ActiveVm` aborts its accept loops
    (`rr-avf-port-s1-6` below). Measured on commit 3's text under the mac-dev lock
    (nextest run `5337e68a-e99c-4f3b-af60-22cc0f53239e`,
    `results/transcripts/T13i/evidence/s2-live-pins-commit3.log`): baseline 10 descriptors / 0 drainer
    threads restored after every one of 20 cycles, longest settle 91 µs, no crash
    report.
  - **Deviation.** One stated limit, in the operator's amended wording: macOS has no
    `pipe2`, so a child spawned between `pipe()` and `FD_CLOEXEC` can hold the drainer
    short of EOF until it exits. The two console pins stay nextest-only, the
    `rr-process-4` boundary.
  - **Pinned by.** `twenty_cycles_leave_no_descriptor_thread_or_crash_report`, live,
    at `aa0c82f7`: the settled path leaking its VM reference, row 48
    `20261101-083119Z-88584-000000`, control row 47
    `20261101-083039Z-87533-000000` (2 / 0). `console_ends_close_with_the_configuration`,
    at `de760bb5`: rows 30 `20261101-081237Z-37053-000000` and 31
    `20261101-081249Z-37504-000000`. `the_unused_console_input_writer_closes_at_once`:
    row 32 `20261101-081307Z-38099-000000`. `a_failed_build_leaves_no_console_descriptor`:
    rows 33 `20261101-081325Z-38726-000000`, 34 `20261101-081342Z-39249-000000` and 35
    `20261101-081359Z-39824-000000`. Control row 1 `20261101-080710Z-23278-000000`.

- **future/0324 — option D shipped: `proxenos-avf` over the registry crate
  `objc2-virtualization`, the vendored `arcbox-vz` gone**
  - **What shipped.** The crate (`C2`), the backend's port (`C3`), the vendor's removal
    (`C4`). No audit kind, tag, field, key, migration or IPC code changes.
  - **Deviation.** The plan's module became a crate (`Q1`). Its one-commit crate grew
    a stop split and a handle owning its VM (`rr-avf-port-s1-5`,
    `rr-avf-port-s1-13`), and the supervisor's precedence became one function
    (`rr-avf-port-s3-1`).
  - **Pinned by.** No discriminating pin: a decision has none. Each mechanism's pin is
    on its own item.

- **Q1 — the FFI `unsafe` lives in a new crate, `crates/proxenos-avf`, the twin of
  `proxenos-hcs`**
  - **What shipped.** Ruled by the operator, `rr-avf-binding-spike-8`. The crate builds
    empty off macOS. CLAUDE.md's `unsafe` list, `.claude/rules/vm-backends.md`'s
    `paths`, ADR 0013's dated note and invariants.md's wordings (e) landed in
    `f3d7880b`.
  - **Deviation.** None from the ruling; the plan's own recommendation (a module) was
    overruled.
  - **Pinned by.** No discriminating pin. `scripts/gate.sh win` PASSED at `f3d7880b`,
    which builds the empty crate; that is a green run of the shape, not a proof.

- **Q8 — the serialized AVF start retired, the start's detached ownership kept**
  - **What shipped.** Ruled by the operator, `rr-avf-binding-spike-9` (a).
    `spawn_owned_start` replaces `spawn_serialized_start`; `avf_start_lock` is gone;
    R23's dated annotation is in `docs/prds/repo-correctness-hardening.md`.
  - **Deviation.** Commit 3's hermetic half did not land in S1, because retiring the
    lock while proxd still linked the vendor's process-global slot would reintroduce
    R23 for one commit. Boot-time cost of N concurrent starts stays unmeasured.
  - **Pinned by.** The ownership half, `a_timed_out_start_still_completes_and_rolls_back`:
    row 42 `20261101-081604Z-43944-000000` at `de760bb5`, control row 1. The lock's
    absence: no discriminating pin (`Leg-c`).

- **C1 — the `objc2-virtualization` `=0.3.2` pin, the lock moved by hand at edge level**
  - **What shipped.** The workspace entries in `c8680b2e`. Lock against `0b40d3a7`, by
    `results/transcripts/T13i/evidence/lock_edges.py`: S1's two stanzas added and nothing removed, zero edge
    flips; commit 3 adds sandbox→avf and removes avf→tracing-subscriber; commit 4
    removes the `arcbox-vz` node and sandbox→`arcbox-vz`.
  - **Deviation.** The plan expected the lock to move at commit 1 and gain one node: it
    moved at commit 2, two stanzas (`objc2-virtualization`, `proxenos-avf`). Cargo's own
    resolve flips 19 edges, restored by hand.
  - **Pinned by.** No discriminating pin. `cargo deny` licenses, bans and sources ok;
    advisories failed at commit 4 on the scheduled lane's existing set, none in the
    objc2 family.

- **C2 — the wrapper: the bounded listener, the stop classification, the state map, the
  console**
  - **What shipped.** `VmSpec`, `Vm`, `StopHandle`, `Listener`, `Backlog`, `AvfError`,
    `ConsoleOutput`, each framework call on the VM's queue. A pre-push security pass found
    no High or Medium, no unsound `unsafe`, and 41 generated methods matching the SDK
    header; it predates the stop split.
  - **Deviation.** Commit `b635045e`'s six against the kickoff's shape: `admit` is
    `pub(crate)`; `DirectoryShare` added; `Listener::accept` returns a `Result` whose
    error is unreachable while the `Listener` lives; `Vm::new` returns the VM and its
    `ConsoleOutput`, no config step; two console pipes, not the prototype's one; the
    listener holds a strong VM reference, because an aborted loop can drop it after the
    `Vm`.
  - **Pinned by** (at `de760bb5`, control row 1). `admit_table`: rows 2
    `20261101-080722Z-24489-000000`, 3 `20261101-080731Z-24801-000000`, 4
    `20261101-080743Z-25472-000000`, 5 `20261101-080752Z-25900-000000`.
    `admit_matches_a_bounded_queue`, the same three patches from its side: rows 13
    `20261101-080913Z-29015-000000`, 14 `20261101-080923Z-29479-000000`, 15
    `20261101-080936Z-29906-000000`. `backlog_depth_table`: rows 16
    `20261101-080947Z-30351-000000`, 17 `20261101-081000Z-30861-000000`. `state_table`:
    rows 27 `20261101-081158Z-35584-000000`, 28 `20261101-081211Z-36116-000000`.
    `a_nul_in_a_label_cannot_panic_the_queue`: row 29 `20261101-081224Z-36547-000000`.
    Replayed at `f3d7880b`, control row 111 `20261102-201552Z-79096-000000`: rows 112 `20261102-201607Z-80963-000000`, 113 `20261102-201830Z-85709-000000`, 114 `20261102-201916Z-86744-000000`, 115 `20261102-202003Z-87883-000000`, 123 `20261102-214211Z-245-000000`, 124 `20261102-214300Z-2967-000000`, 125 `20261102-214349Z-4281-000000`, 126 `20261102-214437Z-5530-000000`, 127 `20261102-214529Z-6779-000000`.
    The stop table is `rr-avf-port-s1-5`, the console pins `future/0323`. The depths
    themselves, `avf_listener_backlog_per_port_is_the_consumers_admission_depth`: no
    discriminating pin.

- **C3 — the backend and supervisor on the crate, the handshake owning its descriptor**
  - **What shipped.** The 28 `arcbox_vz` sites in `de760bb5`; `control_handshake` takes
    an `OwnedFd`; `.githooks/pre-push`'s `AVF_PATHS` gains the crate path alone (s1-4
    (a)). Dated notes in the two gortyn phase-3 records (s2-4), no line removed there
    by commit 3.
  - **Deviation.** `console_endpoints_close_before_failed_setup_returns` and the two
    vendor listener pins retired, their claims carried by the crate's pins. The clause
    "outside the registry lock" has no object any more, by construction, and no pin
    (s2-4; wording (g) states it).
  - **Pinned by.** `avf_control_handshake_future_owns_its_connection_until_polled`: row 43
    `20261101-081628Z-44649-000000` at `de760bb5`, control row 1. The hook line: no
    discriminating pin.
    *Note (2026-12-25):
    `avf_control_handshake_future_owns_its_connection_until_polled` went with the
    function it tested. The control loop now takes the accepted connection itself;
    `aborting_the_control_loop_closes_the_connection_it_serves`
    (`crates/proxenos-sandbox/src/backend/control_host.rs`) pins that it closes with
    the loop.*

- **C4 — the vendored `arcbox-vz` and its patch removed**
  - **What shipped.** `aa0c82f7`: `third_party/arcbox-vz/`, its patch, the
    `[patch.crates-io]` entry, the `=0.1.6` pin. `future/0172`'s manual check ends for
    this crate.
  - **Deviation.** Comments naming the vendor stayed until `f3d7880b`'s sweep.
  - **Pinned by.** No discriminating pin. `scripts/check-third-party-drift.sh` OK (iroh,
    p9), `cargo deny` as in `C1`, `scripts/gate.sh win` PASSED.

- **C5 — the operator's wordings (a)–(i), the closes, the classified sweep**
  - **What shipped.** Wording (i) in `7afbb4eb`, the rest in `f3d7880b`. `future/0323`
    and `future/0324` Resolved. The sweep: 238 distinct hits, every one classified, 123
    kept as historical, 20 as accurate, 54 wording, 37 fixed live, 3 closed-record
    notes, 1 by operator ruling (`results/transcripts/T13i/evidence/s3-commit5-sweep-classified.md`).
  - **Deviation.** invariants.md held one bullet where the rulings assumed two, split by
    the operator (s3-9). Wording (g) amended to the per-reason budget after pre-check
    (s3-12 A1). The two live parentheticals of (a)'s pin list corrected by the arbiter
    (s3-12 A2, A3). The iroh clause ruled separately (s3-10). (i) landed ahead of the
    kickoff's order (s3-2 (1)).
  - **Pinned by.** No discriminating pin: this is text. `tracker.mjs lint` (with `cite`)
    resolves the names cited; a name resolving says nothing about the sentence's truth.

- **Leg-a — the leak pin, 20 create→handshake→destroy cycles through proxd's own path**
  - **What shipped.** `twenty_cycles_leave_no_descriptor_thread_or_crash_report`,
    measured as in `future/0323`; slowest `Vm::state()` 23 µs over 200 reads
    (`owed/release-readiness/t13/40`'s measurement).
  - **Deviation.** None.
  - **Pinned by.** Row 48 `20261101-083119Z-88584-000000`, control row 47
    `20261101-083039Z-87533-000000`.

- **Leg-b — stop from a tokio worker ×N, no crash report: PARTLY MET, no pin of that shape
  exists, because the port removes the condition**
  - **What shipped.** `request_stop` never runs on a worker: `stop_vm_classified` runs it
    on `spawn_blocking`. What the twenty cycles show is destroys off the VM's queue with
    crash reports counted, none seen (s3-12 A2).
  - **Deviation.** The plan's leg names a shape the port made unreachable, so the
    placeholder's role holds by construction (s3-13). An off-queue release the framework
    does not trap on stays silent: row 46, `Residuals`.
  - **Pinned by.** No discriminating pin: no splice puts a stop back on a worker, and none
    turns the crash-report count red.

- **Leg-c — the R4-shaped pin, two concurrent creates**
  - **What shipped.** `two_concurrent_creates_both_handshake_and_release`, live: both
    handshakes 467 ms, settle 58 µs (run `5337e68a-e99c-4f3b-af60-22cc0f53239e`).
  - **Deviation.** None.
  - **Pinned by.** No discriminating pin: no splice restores a start lock, and a
    restored lock could still pass it.

- **Leg-d — the existing live AVF suite, green**
  - **What shipped.** `scripts/gate.sh avf` PASSED in the pre-push hook of `f3d7880b`
    (11:52:15–11:54:36 PST 2026-11-02), with eleven opt-in skips named by its log.
  - **Deviation.** `gate.sh avf` kept no nextest log then, so the measured figures come from
    the direct nextest run above, on commit 3's text.
  - **Pinned by.** No discriminating pin: a green suite.

- **rr-avf-port-s1-1 — the poll and the stop dispatch on `spawn_blocking`, sequential per
  sandbox**
  - **What shipped.** `SerialReads` keeps one in-flight read per sandbox; a read the poll
    abandons is the next read's answer.
  - **Deviation.** None from the ruling. Its stated cost is `t13/40` (`Residuals`).
  - **Pinned by.** `an_abandoned_state_read_is_the_next_reads_answer`: row 38
    `20261101-081453Z-41575-000000` at `de760bb5`, control row 1.
    `a_read_that_observed_nothing_is_not_terminal`: no discriminating pin.

- **rr-avf-port-s1-2 — parity with the vendor on a thrown stop and a guest-won stop race**
  - **What shipped.** A: `objc2::exception::catch` around the one stop call,
    `AvfError::Threw`, not sent. B: `settled` turns a failed answer on a VM reading
    `Stopped` into `Ok`. C: owed `t13/41`. D: the operator's amended console clause.
  - **Deviation.** `settled` reads the state once; the vendor polled up to 10 s.
  - **Pinned by.** A's classification, `stop_classification_table`: row 19
    `20261101-081022Z-31777-000000`, replayed at `f3d7880b` as row 129 `20261102-214714Z-9237-000000`; the catch itself, no discriminating pin (`Residuals`).
    B, `a_failed_stop_settles_only_on_a_stopped_vm`: rows 22
    `20261101-081056Z-33248-000000`, 23 `20261101-081108Z-33638-000000`, 24
    `20261101-081121Z-34166-000000`. All at `de760bb5`, control row 1.

- **rr-avf-port-s1-5 — the stop split, `sent` true only for a stop that was dispatched**
  - **What shipped.** `request_stop` and `StopHandle::settled`, under one 12 s budget; a
    dispatch timeout is `DispatchTimedOut`, not sent, and a later `Ok` sets the flag
    through `late_upgrade`; a handler timeout is `HandlerTimedOut`, sent.
  - **Deviation.** The ruling's "⇔" was withdrawn by the arbiter (s1-7): `sent` true
    implies dispatched, and only that direction.
  - **Pinned by.** `stop_classification_table`, at `de760bb5`, control row 1: rows 18
    `20261101-081011Z-31310-000000`, 20 `20261101-081033Z-32321-000000`, 21
    `20261101-081044Z-32696-000000`, 25 `20261101-081134Z-34607-000000`, 26
    `20261101-081146Z-35201-000000`. Rows 18, 20 and 21 replayed at `f3d7880b`: rows 128 `20261102-214622Z-8004-000000`, 130 `20261102-214807Z-10480-000000`, 131 `20261102-214900Z-11713-000000`. `a_late_dispatch_sets_late_sent_only_on_ok`, at
    `6b68a9a7`, control row 61 `20261102-044018Z-41631-000000`: rows 65
    `20261102-044142Z-44579-000000`, 66 `20261102-044213Z-45403-000000`.
    `a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks`, at
    `7afbb4eb`, control row 70 `20261102-063950Z-60238-000000`: row 86
    `20261102-064709Z-73911-000000`.

- **rr-avf-port-s1-6 — the accept tasks owned by the per-VM entry, a live leak check per
  exit path: PARTLY MET, the stop-timeout path fires no timeout**
  - **What shipped.** `AcceptTasks` (a `JoinSet`) is built before the first loop spawns and
    moves into `ActiveVm`, so no exit path can forget an abort. The strong reference in
    `Listener` stays, for the reason in `C2`. Live, one nextest run
    (`5337e68a-e99c-4f3b-af60-22cc0f53239e`): normal destroy, the twenty cycles; guest
    exit, `a_guest_poweroff_is_observed_and_released`, row closed 5115 ms after the ask,
    settle 73 µs; failed start, `a_failed_install_after_the_control_listener_releases_everything`,
    settle 75 µs; the stop path, `a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released`,
    observed 53 ms after the drop against a 10 s bound, settle 85 µs.
  - **Deviation.** The stop path's pin drops a handle unsettled and returns a synthetic
    `Err`; no timeout fires (s3-12 A3; the operator's s3-13, `Residuals`).
  - **Pinned by.** `dropping_the_accept_tasks_aborts_every_loop`: row 37
    `20261101-081432Z-40900-000000` at `de760bb5`, control row 1. The twenty cycles and
    the dropped handle: `rr-avf-port-s1-13`. The guest-exit and failed-start pins: no
    discriminating pin. A dropped `Listener` releasing its VM: no hermetic pin and no
    splice leaks it; the live pins are its only witness, green.

- **rr-avf-port-s1-13 — the stop handle owns its VM**
  - **What shipped.** `StopHandle` owns a retained VM reference and its queue;
    `settled(self)` takes no argument; `Drop` releases without blocking. s2-1's condition
    (i), a live check with a handle dropped unsettled and a measured bound in seconds, is
    the 53 ms above.
  - **Deviation.** It supersedes s1-8's accepted `settled(&Vm)`.
  - **Pinned by.** Live. `a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released`,
    the dropped handle never releasing: row 45 `20261101-082051Z-52496-000000` at
    `de760bb5`, control row 44 `20261101-082010Z-51229-000000` (2 / 0); its one later
    edit is the closure's arity (`|vm, _gate|`). The settled path leaking: row 48
    `20261101-083119Z-88584-000000`, control row 47 `20261101-083039Z-87533-000000`. The
    release ON the queue: no discriminating pin, row 46 (`Residuals`).

- **rr-avf-port-s2-8 — destroy's sent stop labels the row, and a destroy that finds the VM
  stopped claims nothing**
  - **What shipped.** `ExitGate.destroy_signalled` set from a sent failure
    (`record_destroy_stop`), read at every close as `Killed { 9 }` above `Graceful`. The
    three-way `StopOutcome`, with the Firecracker rule: on a VM found stopped destroy
    returns `Ok(false)` and the supervisor records the exit.
  - **Deviation.** The builder's native-Linux proposal for finding 2 was corrected by the
    arbiter and ruled by the operator. The consequence is on `owed/release-readiness/t11/06`:
    that destroy, or one whose stop lands late, leaves no `sandbox.destroyed`.
    (2026-12-22, appended, ruling rr-late-destroy-plan-1: a destroy whose stop lands late
    is now audited as that destroy, by the supervisor, when its stop was the first one
    delivered (a create rollback's counts) and the hint decides the reason. One that finds
    the VM stopped still leaves no `sandbox.destroyed` of its own, and neither does a stop
    that AVF answered with an error, unless the VM then reads `Stopped`
    (`owed/release-readiness/t11/15`).)
  - **Pinned by.** At tree `b7dde919` (`3f6277f2` in the records, `80699efa` after its
    trailers), control row 49 `20261102-034952Z-85686-000000`: `classify_stop_error_table`,
    row 51 `20261102-035028Z-87256-000000`; `record_destroy_stop_table`, rows 55
    `20261102-035132Z-89228-000000`, 56 `20261102-035149Z-89729-000000`, 57
    `20261102-035206Z-90194-000000`. `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed`,
    at `7afbb4eb`, control row 70: row 87 `20261102-064739Z-74643-000000`.
    `an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`, live, T13e's A2
    re-authored at `3f6277f2` (T13e's `BATCH.md`; its patch file does not apply at
    `f3d7880b`, the pin's body is unchanged): `20261102-035453Z-94912-000000`.
    `a_destroy_that_finds_the_guest_stopped_hands_the_exit_to_its_supervisor`, live: no
    discriminating pin, green 2 / 2 with that pin
    (`results/transcripts/T13i/evidence/s2-live-fixround4-pins-6b68a9a7.log`).

- **rr-avf-port-s2-11 — the late flag stores wait for the cleanup mutex**
  - **What shipped.** `store_under_gate` for both late flags; wording (h). The ruling's
    other findings were per-arm logic that `rr-avf-port-s3-1` replaced.
  - **Deviation.** The window is not closed: a FIFO mutex shifts the odds toward the close,
    and toward the mislabel (`t13/40`).
  - **Pinned by.** `a_late_store_waits_for_the_cleanup_mutex`: row 69
    `20261102-051645Z-31252-000000` at `9db0ecff`, control row 67
    `20261102-051557Z-29586-000000`.

- **rr-avf-port-s3-1 — one pure `exit_reason` decides every supervisor close**
  - **What shipped.** `exit_reason(exit, paused_seen, sent, destroy_sent)` replaces
    `observed_reason` and `Trigger`: `Error` above any read of the loop that saw `Paused`
    (once seen, always seen), above a sent or answered wall-clock stop, above destroy's
    sent stop, above `Graceful`. The three arms keep no precedence. Wording (i). Option 1,
    the operator's, carrying s2-14 (2) on every arm.
  - **Deviation.** A closed behaviour changes by that ruling: 18 reachable cells, so a pause
    with no attempt started, or after a failed attempt, now records the Paused reason; a
    pause that later resumes still counts. The change reaches the macOS row's
    `termination_reason` and `sandbox.unexpected_termination`. That a Paused VM can be
    stopped is assumed, not measured.
  - **Pinned by.** `exit_reason_table` at `f082987d`, control row 89
    `20261102-072334Z-75726-000000`: rows 102 `20261102-073131Z-88488-000000`, 103
    `20261102-073205Z-89323-000000`, 104 `20261102-073239Z-90203-000000`, 105
    `20261102-073313Z-91042-000000`, 106 `20261102-073347Z-91853-000000`, 107
    `20261102-073422Z-92682-000000`, 108 `20261102-073457Z-93534-000000`.
    `a_stop_refused_on_a_stopped_vm_records_the_observation_not_the_attempt`, at
    `f082987d`: rows 109 `20261102-073531Z-94386-000000`, 110
    `20261102-073607Z-95257-000000`. The sites feeding it, at `7afbb4eb`, control row 70:
    `a_reread_after_a_polled_pause_closes_the_row_by_the_order`, rows 78
    `20261102-064323Z-68180-000000`, 85 `20261102-064641Z-73198-000000`;
    `a_pause_the_enforcing_poll_saw_outranks_the_wall_clock`, rows 79
    `20261102-064351Z-68904-000000`, 80 `20261102-064418Z-69617-000000`;
    `a_pause_seen_at_the_retrys_reread_outranks_the_wall_clock`, row 81
    `20261102-064447Z-70324-000000`; `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active`,
    row 83 `20261102-064543Z-71731-000000`;
    `a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason`, rows 84
    `20261102-064611Z-72456-000000`, 88 `20261102-064808Z-75373-000000`.
  - **T7i's rows at this head.** The map of the 27 rig rows onto the function's inputs is
    `results/transcripts/T13i/exit-reason-table.md`, "Existing test rows on this table",
    generated at `4b40bfa4` and asserted by its generator. It is a model, not a run: it
    lists `observed_reason_precedence_table`, removed at `7afbb4eb`, and not the three
    tests item 1 added. The proof that T7i's claims hold here is T7i's own mutations on
    the pins its record names, re-authored where the code moved, at `f082987d`, control
    row 89: finalize-on-error restored, rows 90 `20261102-072408Z-77350-000000`, 91
    `20261102-072459Z-78691-000000`, 92 `20261102-072550Z-79868-000000`, 93
    `20261102-072639Z-81002-000000`, 94 `20261102-072708Z-81734-000000`; the Paused arm
    removed, row 95 `20261102-072740Z-82566-000000`; "sent" non-sticky, row 96
    `20261102-072814Z-83371-000000`; the deadline read discarded, 5 of 5, rows 97
    `20261102-072848Z-84192-000000`, 98 `20261102-072922Z-85000-000000`, 99
    `20261102-072954Z-85799-000000`, 100 `20261102-073026Z-86656-000000`, 101
    `20261102-073058Z-87577-000000`. Those pins' bodies did not change after it.
    `results/T7i.jsonl` stays at its rev, and T7i's stall residual stands.

- **rr-process-4 — rule (A): a pin whose claim is a decision tests the decision**
  - **What shipped.** `Refusal` and `refusal_level` over `Sink::warned_before`: a failed
    `dup` ERROR always, else WARN once per reason, then debug.
  - **Deviation.** The one real emit line goes unobserved, as the rule says. The two console
    pins stay nextest-only, the ruled boundary. Rule (C) is its own PR, B23 (`Residuals`).
  - **Pinned by** (at `de760bb5`, control row 1). `a_refusal_warns_once_per_listener`: rows
    6 `20261101-080804Z-26389-000000`, 7 `20261101-080813Z-26741-000000`.
    `a_descriptor_failure_is_error_every_time`: rows 8 `20261101-080823Z-27092-000000`, 9
    `20261101-080833Z-27544-000000`, 10 `20261101-080842Z-27888-000000`, 12
    `20261101-080903Z-28675-000000`; its one later edit is an assert's message.
    `refusal_level_table`: row 11 `20261101-080853Z-28328-000000`.
    Replayed at `f3d7880b`, control row 111: rows 116 `20261102-202214Z-88932-000000`, 117 `20261102-204803Z-90494-000000`, 118 `20261102-213830Z-91713-000000`, 119 `20261102-213909Z-92646-000000`, 120 `20261102-213953Z-93704-000000`, 121 `20261102-214039Z-95027-000000`, 122 `20261102-214123Z-98634-000000`.

*Residuals, stated as facts (`future/0150`'s form: no ticket unless one is named).*

- **OPERATOR-ACCEPTED:** the release-on-queue rule for a `StopHandle`'s VM reference holds
  by construction only. The live splice taking the reference before the answer decides
  stays green, row 46 `20261101-082131Z-53636-000000`, 1 run, 1 passed, no crash report: the
  framework does not trap on it, so no test observes it. `OnQueue`'s SAFETY argument and its
  `unsafe` accessors are the guard (the operator's ruling, relayed by proxenos-cf,
  2026-11-01 ~01:30 PDT; arbiter's record s2-7).
- **No live end-to-end AVF stop-handler timeout runs** (the operator, rr-avf-port-s3-13: this
  residual and `owed/release-readiness/t13/43`). The chain is pinned in pieces, each proved
  separately: `AvfError::HandlerTimedOut` is sent in the crate's `stop_classification_table`
  (row 21 `20261101-081044Z-32696-000000`, replayed as row 131 `20261102-214900Z-11713-000000`), and `classify_stop_error` keeps that in the
  sandbox's `classify_stop_error_table`, whose row for it no splice has turned red; a sent
  failure stores the hint in `record_destroy_stop_table` (row 56
  `20261102-035149Z-89729-000000`); a set hint closes `Killed { 9 }` in
  `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed` (row 87
  `20261102-064739Z-74643-000000`), which scripts the flag; and
  `a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks` (row 86
  `20261102-064709Z-73911-000000`) pins the DISPATCH timeout's late return, also scripted. The
  unpinned link is `stop_vm_classified`'s own timer arm, which no test reaches.
- **Two stop-internal reads do not reach `paused_seen`** (rr-avf-port-s3-2 (2)):
  `AvfError::Refused { state: Paused }`, whose state `classify_stop_error` drops, and
  `proxenos_avf::settled`'s read of a failed answer. The rule says "any read of the
  supervisor's loop". The window is a `Stopped` inside the poll's 100 ms pace, so at most
  100 ms. `canStop` on a Paused VM is assumed, not measured.
- A guest's own exit inside the stop race is labelled `WallClockExceeded` when the wall clock
  triggered the stop: the vendor's behaviour, kept by s1-2 B.
- The `pipe()`/`FD_CLOEXEC` gap: stated in the crate docs and invariants.md.
- `Threw` is pinned by its table row only; the catch stays assumed until a live throw is seen.
- `sync_on`'s autorelease pool is defensive and unpinned: row 36
  `20261101-081417Z-40428-000000`, a designed VIOLATED.
- `owed/release-readiness/t13/40`, as filed: a hung queue parks one blocking thread per VM with
  no detection. The poll parks at most one (`SerialReads`), each wall-clock retry's stop
  dispatch one more; two round trips still run on tokio workers unbounded (the listener
  installs in `create`; the `Listener` and `Vm` drops on aborted tasks, create's failure returns
  and `close_vm_with`'s `drop(active)`). The late-dispatch mislabel window is the late task's
  store racing the supervisor's load at the close. The `spawn` wiring has no hermetic pin, because
  the rig scripts the flag, and takes a hung queue live.
- `owed/release-readiness/t13/41`, as filed: a panic in any queue block aborts at dispatch2's
  `extern "C"` edge; on the delegate and completion paths it unwinds through Apple's frames
  first. `catch_unwind` is the candidate.
- A `StopHandle` may outlive its `Vm` on two paths, both releasing asynchronously and unawaited:
  the late dispatch (`late_upgrade` drops it on its own task) and a caller dropped mid-dispatch
  (the orphaned blocking thread drops it; nothing records the stop).
- **The open design question from s2-1 (ii):** `close_vm_with` could await the aborted accept
  tasks' `JoinHandle`s, so a destroy's return implies every `Listener` dropped and the VM
  released. Cost: destroy then waits on worker-side `sync_on` drops, one round trip per
  listener, and on a hung queue destroy itself would hang where today it returns and the leak is
  the residual. The live pins measured the asynchronous release under 100 µs after destroy's
  return on every path, so the synchronous form buys an invariant, not a fix.
- `TrySendError::Closed`'s refusal in `admit` logs at debug outside `Refusal` and
  `refusal_level`; pre-existing, and its level is unpinned.
- A failed `dup` under `EMFILE` logs ERROR per guest connect, by design: invariants.md's backlog
  bullet exempts it from the budget, as the host's own fault no budget may quiet.
- The pre-check model: s2-3 put the construction and parity lenses on Fable 5.1 regardless of
  Opus availability.
- `owed/release-readiness/t13/42`: a rolled-back create can leave an orphan terminal event.
- `owed/release-readiness/t4/09` stays Owed: `main` is folder-only on AVF and the test's subject
  is an unmerged branch (rr-avf-port-s3-14; its dated note).
- S2's kickoff scope item 8 asked each `needs live` question to be answered or filed. Console EOF
  after a real stop is answered by the twenty cycles. No record found answers: whether a guest
  can produce a -1 descriptor, whether stop can throw, whether `settled`'s single read sees
  `Stopped` in the race, `removeSocketListenerForPort:` after the VM stopped, releasing a
  still-running VM, a long-lived stream on a dup'd descriptor, `FD_CLOEXEC` on the framework's
  own connection descriptor, dropping an `Arc<Vm>` on a blocking thread. Filed as
  `owed/release-readiness/t13/44`.
- The `main` merge was skipped: B23 (`rr-nextest-only`) has not landed on `origin/main`, still
  `0b40d3a7` when this was written.

*Close texts (2026-11-03, release-readiness/T9v — the referenced form, as T9's block
above: the item below is indexed by `results/T9v.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T9v/evidence/verdicts.jsonl`, written by the step this item
ships. Branch `release-readiness/cited-run-verdicts`, PR #799, base `761fb227`, the
code head `c4de30de` (after the operator's extra review round). Splices were authored
by the building session, NOT by an independent verifier. The suite is
`evidence-self-test` (expect pass), so a splice reads VIOLATED and the control MET;
panoptest 0.6.0-dev, build `804cc6b`, on mac-dev. WEAK BY CONSTRUCTION: the suite runs
on panoptest's generic parser, which yields no counts (`counts: {}`, `evidence:
weak`), so this proof is cited by run id and verdict without the counts CLAUDE.md asks
of a discrimination proof; each red is read instead from the run's first failing
stderr line as panoptest stored it (`panoptest output <id> --stream stderr`), which
names the self-test case aimed at its splice, in
`results/transcripts/T9v/splices/BATCH.md`. A counts-bearing form would need a
panoptest parser change, the operator's.)*

- **t9/04 — cited test-run records have a durable home: FIXED by route (b).** A record
  now carries each cited run's verdict object at
  `<scope>/transcripts/<record>/evidence/verdicts.jsonl`, one line per run id its
  close texts backtick, in their order: `node tools/evidence/evidence.mjs verdicts
  --record <name>` writes `{"id","show"}` from `panoptest show --json`, or
  `{"id","meta"}` from a copied run directory's `meta.json` (measured: `show --json`
  is `meta.json` plus `run_dir` and `state`), shortens the run's worktree root and the
  home where a separator or the string's end follows, refuses a line that still holds
  either anywhere or any other home directory, writes nothing when any cited id is
  found nowhere, and with `--out` only creates a new file; `panoptest show`'s exit
  code is the stored verdict (0 / 2 / 4), so every verdict is collected, and an answer
  without a verdict object is an instrument gap. `evidence.mjs validate` refuses a
  record registered after this change without the file, with a missing, extra,
  duplicate, reordered or malformed line, a `run_id` that is not its line's id, or a
  verdict kind outside panoptest's three; it refuses a record name two scopes
  register; CI checks presence and shape, never content. Measured: about 1.1 KB per
  verdict (700-2,883 B over 41 stored runs) against about 100 KB per full run
  directory; panoptest keeps environment variable names, never values. Deviation: the
  53 records registered before this change are a frozen `PRE_VERDICTS` set, keyed by
  scope and name, never held to their close texts (a verdicts file they carry is
  checked line by line, as is any verdicts file beside an open record's own); of the
  594 run ids the 21 splice-scraping ones cite, 216 survived as run directories on
  mac-dev and were salvaged by the operator's ruling (rr-cited-run-verdicts-1 Q1:
  T13e, T13f, T13h, T8.4, and T13i's `verdicts-salvaged.jsonl`, each with a dated
  note), and 378 are lost (every gortyn M4.3-M7.3 id, T13g's 21). A run whose strings
  hold a sibling of its root or of the home is refused and must be re-run from a
  differently named tree. A `Re-verified:` trailer's run is not covered:
  `owed/release-readiness/t9/29` (33 ids on `main`). Pinned by the evidence
  self-test's verdicts cases, proved to discriminate at `c4de30de`: S01 (the collector
  drops the last cited id's line; the clean fixture then fails `validate`: "has no
  verdict for") `20261104-075135Z-54070-000000`; S02 (`validate` skips the
  cited-without-line check) `20261104-075135Z-54273-000000`; S03 (the exemption
  inverted) `20261104-075138Z-55912-000000`; S04 (a missing file passes)
  `20261104-075140Z-57551-000000`; S05 (the local-path refusal off, caught at the root
  before a colon) `20261104-075143Z-59132-000000`; S06 (the home shortened before the
  worktree root) `20261104-075143Z-59324-000000`; S07 (the exemption falls back to the
  bare name) `20261104-075144Z-59519-000000`; S08 (the first scope wins on a shared
  name) `20261104-075147Z-61641-000000`; S09 (shortening ignores path boundaries)
  `20261104-075150Z-64026-000000`; S10 (the order unchecked)
  `20261104-075151Z-64213-000000`; S11 (another host's home written)
  `20261104-075153Z-66193-000000`; S12 (`--out` overwrites)
  `20261104-075154Z-66414-000000`; S13 (a closed record's salvage unchecked)
  `20261104-075158Z-69201-000000`; S14 (`validate` allows a shared name)
  `20261104-075202Z-71537-000000`; S15 (only exit 0 collected, so a VIOLATED run is
  lost) `20261104-075205Z-74003-000000`; S16 (the local-path refusal only at a path
  boundary) `20261104-075209Z-76896-000000`; S17 (`show`'s output not required to be a
  verdict object) `20261104-075210Z-77102-000000`; S18 (the home pattern anchored to a
  path's start) `20261104-075214Z-79894-000000`; S19 (an open record's extra verdicts
  file unchecked) `20261104-075214Z-80139-000000`; S20 (the order check gated on no
  other problem) `20261104-075217Z-82213-000000`; each VIOLATED; control
  `20261104-075220Z-84239-000000` MET, on a clean tree. Unpinned: the subcommand's
  "from run directories" count (display only).
  *Dated note (2026-11-04, #805, release-readiness/T13k):* the shortening described
  above ("where a separator or the string's end follows") was replaced in #805
  (`4a56fa3c`, then `4c62063e` and `bdd50a89`). `verdicts` now shortens each string's
  decoded value, and a root or home is replaced only where it is the value's whole
  leading path, at its start, after `panoptest:` or after one `--flag=`. Every other
  occurrence is refused. Relative to the text above, two shapes changed, both
  accepted by the operator (rr-b20-record-9, rr-b20-record-10):
  - a path after a space (`root <root> is gone`) is now refused;
  - a root or home spelled with JSON's `\/` is now shortened, being the same decoded
    value.
  `verdicts --home` (repeatable) was also added. The local home is always among the
  homes, shortened and checked, and `--home` adds to it (`0329622c`). Object keys are
  checked as well as values. S06, S09 and S16 were proved against the replaced regex.
  The shipped mechanism's splices are under `results/transcripts/T13k/splices/delta/`:
  - `20261104-225936Z-88557-000000`, two-host;
  - `20261104-225951Z-89143-000000`, the Windows `\` gate;
  - `20261104-230002Z-89771-000000`, verbatim Windows home;
  - `20261104-230013Z-90420-000000`, the local home checked;
  - `20261104-230022Z-91133-000000`, keys.
  Each reads VIOLATED, and the control `20261104-225916Z-81211-000000` reads MET.
  The sibling pin's splice is `20261104-222738Z-20555-000000`, VIOLATED. The tool's README states the current rule. The text above stands
  as recorded.

*Close texts (2026-11-03, release-readiness/T13j — the referenced form, as T9's block above:
the item below is indexed by `results/T13j.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/seccomp-clone-flags`. The item's
fate is recorded in its own header; this block records what shipped and the evidence. A
non-author verifier chose and made the splices and froze its predictions before any run; the
author's session ran them unmodified (the long remote waits stay in the parent session; ruled
rr-seccomp-9, 2026-11-03). panoptest 0.6.0-dev on odin (the fleet build, `804cc6b` per `tools/fleet/README.md`); the live
batch-3's patches, predictions and run records are under `results/transcripts/T13j/`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it the
container's seccomp profile. These tests went with it:
`default_profile_allows_clone_only_without_namespace_flags`,
`clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag` (the guest's mask:
`clone_namespace_flags_are_the_seven_clone_new_bits`),
`profile_as_loaded_refuses_clone_namespace_flags` and
`seccomp_blocks_clone_namespace_flags` (the guest's filters, as loaded:
`clone_with_a_namespace_flag_returns_eperm_after_arming`) and
`in_guest_allowlist_matches_the_oci_allowlist` (in its place:
`the_allow_list_is_exactly_this_one`). `live_glibc_fork_pipeline_clone3` went before
them; `live_happy_path_create_exec_destroy` runs the same pipeline in a micro-VM. The
rule in the guest is unchanged. The recorded runs stand.*

- **future/0159 — `clone` namespace flags in both Linux seccomp filters**
  - **What shipped.** Both Linux seccomp filters allow `clone` only when its flags word has
    none of the seven `CLONE_NEW*` bits (mask `0x7E02_0000`); anything else gets the `EPERM`
    default, as `unshare` and `setns` do (eeb96190). Container tier: `clone` left
    `allowed_syscalls()` and got one `ALLOW` rule with one arg `{index 0, MaskedEq, value 0,
    valueTwo 0x7E02_0000}`. In-guest (Firecracker): `clone` left `SECCOMP_ALLOWLIST` and
    `PRESENT_SYSCALLS`; Filter A gives it one `Dword` `MaskedEq(CLONE_NAMESPACE_FLAGS) == 0`
    rule. The all-targets `CLONE_NAMESPACE_FLAGS` is the in-guest source and the container
    literal is bound to it by test. `clone3` is unchanged (`ENOSYS`). No syscall added, no audit
    kind, wire tag, config key or dependency.
  - **Deviation from the future's shape.** The future proposed "keep `clone` allowed, add an
    `EPERM` rule for any `CLONE_NEW*` bit". Under libcontainer 0.6.0 that rule's action equals
    the profile default and the loader drops it silently (`seccomp/mod.rs:192-203`), so the
    shipped shape is moby's: `clone` out of the flat list, a conditional `ALLOW` with the mask
    in `valueTwo` (libcontainer's operand order, the reverse of moby's JSON). Operator ruling
    rr-seccomp-2 (2026-11-03).
  - **Rulings.** rr-seccomp-2..-5 (the operator, 2026-11-03): moby's shape; one rule on Filter
    A; `clone` out of both name lists with the shared constant; `EPERM`. rr-seccomp-6: the
    CLAUDE.md checklist line stands. rr-seccomp-7: a Fable 5.1 diff review before the first push
    (no MAJOR; its M2, an in-guest mask bounded from above only by the rows, fixed by 5ce459d5,
    rr-seccomp-10). rr-seccomp-12 (the operator, 2026-11-03): invariants.md's allow-list bullet and the in-guest Guest-MAC bullet name the conditional `clone` rule and its guards (W1, W2 as drafted).
  - **Pinned by** (each proved to discriminate below):
    - `default_profile_allows_clone_only_without_namespace_flags` (the rule's exact shape:
      one `ALLOW`, one arg, operand order, `valueTwo` bound to the in-guest constant);
    - `clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag`;
    - `profile_as_loaded_refuses_clone_namespace_flags` (the profile LOADED through
      `libcontainer::seccomp::initialize_seccomp`: seven `CLONE_NEW* | CLONE_SIGHAND` rows →
      `EPERM`, four process-flag rows → `EINVAL`, a fork, a thread, `clone3` → `ENOSYS`);
    - `seccomp_blocks_clone_namespace_flags` (the close's proof: the same rows plus a real
      nested `clone(CLONE_NEWUSER)` inside a live rootless container sandbox);
    - `clone_with_a_namespace_flag_returns_eperm_after_arming` (in-guest, all three filters
      armed; twelve rows, the last bounding the mask from above) and
      `clone_namespace_flags_are_the_seven_clone_new_bits`;
    - `a_thread_and_a_spawn_work_under_the_armed_in_guest_stack` (a real thread and a
      `Command` spawn under the PRODUCTION `apply_allowlist()`, the in-guest observation the
      byzantion/phase-8 close's live `node --version` made; review round 1's F3);
    - `in_guest_allowlist_matches_the_oci_allowlist` (the name sets, unchanged test).
  - **Measurements** (odin, kernel 7.2.12-200.fc44, unconfined, 2026-11-03): `clone(X |
    CLONE_SIGHAND)` without `CLONE_VM` → `EINVAL`, no child, for each `CLONE_NEW*` bit, the
    fork/thread/posix_spawn sets and every other low-32 bit (21:26, 22:01 PST); `clone(0x80)` →
    `EINVAL` and legacy `clone`'s flags are `lower_32_bits(f) & ~CSIGNAL` (v6.12 `fork.c`), so
    `CLONE_NEWTIME` is unreachable through it (21:19). Batch-1's and batch-2's S1 printed
    `real CLONE_NEWUSER|SIGCHLD: errno=0` inside the container without the rule
    (`results/transcripts/T13j/run-excerpts.md`).
  - **Splices**, batch-3 at d71e6153 (each one file, `git apply`d on the box with the spliced
    sha256 checked against the local one; S13 widens Filter A's mask by `CLONE_THREAD` for the
    armed thread-and-spawn pin alone, S14 installs the `clone3` override before the allow-list):
    splice S1 (`943146320e6e022e`) at d71e6153: discriminate `20261104-071752Z-1167777-000000` MET, 4 selected / 4 failed;
    splice S2 (`3ae83fd633539932`) at d71e6153: discriminate `20261104-071841Z-1196802-000000` MET, 3 selected / 3 failed;
    splice S3 (`598c1d1e4476949a`) at d71e6153: discriminate `20261104-071927Z-1225213-000000` MET, 3 selected / 3 failed;
    splice S4 (`c587b4c41b04a8cb`) at d71e6153: discriminate `20261104-072013Z-1253636-000000` MET, 4 selected / 4 failed;
    splice S5 (`e5afeb0b3482f657`) at d71e6153: discriminate `20261104-072102Z-1282134-000000` MET, 1 selected / 1 failed;
    splice S6 (`ed77d8be59c779e1`) at d71e6153: discriminate `20261104-072144Z-1310492-000000` MET, 1 selected / 1 failed;
    splice S7 (`1752ada62dd1077d`) at d71e6153: discriminate `20261104-072223Z-1338311-000000` MET, 1 selected / 1 failed;
    splice S8 (`22e33cdfaae9d3e8`) at d71e6153: discriminate `20261104-072303Z-1366613-000000` MET, 2 selected / 2 failed;
    splice S9 (`dcac4a2dcd277885`) at d71e6153: discriminate `20261104-072348Z-1395029-000000` MET, 3 selected / 3 failed;
    splice S10 (`5a881818b8e030b0`) at d71e6153: discriminate `20261104-072434Z-1423428-000000` MET, 4 selected / 4 failed;
    splice S11 (`e2f84d94756d97f3`) at d71e6153: discriminate `20261104-072520Z-1451868-000000` MET, 3 selected / 3 failed;
    splice S12 (`500b636ff863ff7d`) at d71e6153: discriminate `20261104-072610Z-1480370-000000` MET, 1 selected / 1 failed;
    splice S13 (`22e33cdfaae9d3e8`) at d71e6153: discriminate `20261104-072650Z-1508688-000000` MET, 1 selected / 1 failed;
    splice S14 (`3f4245c547b974f0`) at d71e6153: discriminate `20261104-072730Z-1536487-000000` MET, 1 selected / 1 failed;
    control `20261104-072814Z-1564783-000000` VIOLATED, 8 selected / 0 failed.
    Every row matched the frozen predictions, child exit codes included (S5/S7 10, S6/S9 16, S8
    18, S12 21; under S8, S13 and S14 the thread-and-spawn pin's child fails the thread spawn with
    `EPERM` and exits 101); each run's assertion line is in
    `results/transcripts/T13j/run-excerpts.md`. Batch-1 (head ac7dc337, 11/11 MET, control
    `20261104-060849Z-430320-000000` VIOLATED) and batch-2 (head 5ce459d5, 12/12 MET, control
    `20261104-062759Z-907384-000000` VIOLATED) are superseded by later code and cited by those
    heads only; batch-2's patches, predictions, report and log stay in history at b2501461's
    `results/transcripts/T13j/` (cited by that sha).
  - **A measurement that corrected a stated fact.** Splice S3 (the operands swapped to moby's
    order) let the namespace rows reach the kernel and a nested `clone(CLONE_NEWUSER)` succeed in
    every batch: the swap is a silent loosening, not the "no `clone` would pass" eeb96190's
    comment in `default_profile` said. That comment is corrected; `scripts/prose-grep.sh` over
    `crates/` and `docs/` for `would pass`, `operand order`, `swapped`, `loudly`, `every clone`,
    `reversed encoding` and `no clone`: the comment was the only false hit; `seccomp.rs`'s
    shape-test and loaded-profile docs, `seccomp_filter.rs:503` (seccompiler's swap also allows
    every `clone`) and this block's operand-order lines are true as written; the rest are
    unrelated uses of the words.
  - **Gates.** odin full `tools/fleet/remote-gate` PASS at the eeb96190/ac7dc337 tree
    (2026-11-03 21:42:51–21:51:35 PST); a per-test workspace nextest with REQUIRE_* set: 4033/4033
    passed, zero `DEFERRED[seccomp-probe-not-run]` (21:52:08–21:57:11);
    `live_glibc_fork_pipeline_clone3` PASS. At d71e6153, the review-fix head: odin full
    `tools/fleet/remote-gate` PASS (2026-11-03 23:10:34–23:17:50 PST). At 5ce459d5 (the in-guest test's twelfth row) the
    entrypoint was `cargo clippy --tests --target x86_64-unknown-linux-musl -D warnings` clean and
    its `seccomp_filter::` tests ran 9/9 on odin (22:11:00–22:11:08 PST). macOS `scripts/gate.sh` (full) and `scripts/gate.sh win`
    PASS at 5ce459d5 (2026-11-03 22:16:51–22:29:51 PST; re-run at the docs head before the
    push); CI's acceptance is the record's `ci_run`.
  - **Workloads checked.** The base, Firecracker-guest and macOS-guest images and the seeded
    recipes (claude-code, pi, opencode) install no namespace-nesting tool (bubblewrap, podman,
    Chromium). Not checked: what the unpinned Claude Code, opencode's postinstall or the
    unseeded hermes recipe do at run time; a user recipe that installs such a tool loses
    nested namespaces (Chromium needs `--no-sandbox`, as under Docker's default profile).
  - **Residuals.** aarch64: the container rule is built for it but no lane executes it.
    The row test arms through the `build_*` functions; the thread-and-spawn pin and S14 cover
    `apply_allowlist`'s order on a glibc ≥ 2.34 test host (CI's Linux lane, and odin at glibc 2.43;
    no lane runs the entrypoint's tests on a musl target, where `clone3` is never tried). The
    in-guest Firecracker live arm is not run (settled: the forked test pins it).

*Close texts (2026-11-04, release-readiness/T13k — the referenced form, as T9's block above:
the items below are indexed by `results/T13k.jsonl`, registered in
`results/evidence-registry.json`. They are four of the #786 review's findings, fixed or re-proved
by #801 (`release-readiness/main-findings-786`, merged `fdfcb925`), whose splice verdicts had no
registered record to carry them; the operator ruled on 2026-11-04 that they get one, reversing
the disclosed-gap reading of rr-main-findings-9. Each item's fuller account is the dated note it
points at (F7 has none); this block records the evidence, and F6's macOS figure is recorded
here only. Every splice was run by a non-author verifier, all at
8de54fb8, under panoptest 0.6.0-dev `804cc6b`, suite `discriminate` (nextest, expect fail), with
an absolute `--root`: F6, F7 and F10 on mac-dev in one batch (control
`20261104-060858Z-22282-000000` VIOLATED, 3 passed); F2 on odin against predictions frozen on
2026-11-03 at 22:19:13 PST, one fleet lock held across the batch (control
`20261104-062651Z-876257-000000` VIOLATED, 1 passed). The author's earlier F2 runs
(`…061409Z-499248…`, `…061508Z-526537…`, `…061526Z-532039…`, control `…061620Z-539584…`) are
not cited: the arbiter ruled the verifier re-run (rr-main-findings-5). The patches and the odin
predictions are under `results/transcripts/T13k/splices/`; the runs' verdicts are in
`results/transcripts/T13k/evidence/verdicts.jsonl`.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
`g1_container_clone_push_refusal_and_revocation` (F2) with it.
`g1_firecracker_clone_push_refusal_and_revocation` runs the same body in a micro-VM. The
recorded runs stand.*

- **F2 — G1's splices re-run against the moved test (gortyn/phase-3 P3-17)** Re-proved, no
  product change. The full text is P3-17's dated notes (2026-11-04) in
  `docs/prds/gortyn/phase-3-ssh-agent-brokering.md`. Pin
  `g1_container_clone_push_refusal_and_revocation` (`PROXENOS_REQUIRE_SSH_TOOLS=1
  PROXENOS_REQUIRE_SECCOMP_PROBE=1`): splice B20-S5
  (the proxy's admitted protocol pinned to Https, `d19cca73450d340e`) discriminate
  `20261104-062528Z-857517-000000` MET, 1 selected / 1 failed; splice B20-S6 (the `IdentityAgent`
  line dropped, `5a6ac4676bf045e8`) discriminate `20261104-062543Z-863271-000000` MET, 1 / 1;
  splice B20-S7 (the presence check once per connection, `51c92ad6ad3a103b`) discriminate
  `20261104-062557Z-868761-000000` MET, 1 / 1; each failed on its predicted assertion.
- **F6 — an egress name's resolution has a deadline** Shipped (4d04f520):
  `RESOLVE_DEADLINE` (30 s), and the lookup keeps the connection's `MAX_INFLIGHT_EGRESS` permit.
  The full text is the F6 dated note under T13g's block. Pin
  `the_resolve_deadline_refuses_while_the_lookup_keeps_its_permit`: splice B20-S2 (the deadline
  removed, `d703bf8f51c18d14`) discriminate `20261104-060718Z-11137-000000` MET, 1 / 1; splice
  B20-S3 (the lookup's permit share dropped, `f9df6b2085e2f308`) discriminate
  `20261104-060754Z-13225-000000` MET, 1 / 1. Measured on macOS 27.2 (build 26B123),
  operator-run on mac-dev at about 00:27 PST on 2026-11-04: two lookups of a name with no answer
  gave up after 30.03 s and 30.01 s (`gaierror [Errno 8]`); the operator ruled that
  rr-main-findings-2's (B) stands, so the figure changes nothing. Windows is unmeasured. Residual: owed t13/46.
- **F7 — permits and the private read share one admission iterator** Shipped (73fd6fba), a
  refactor with a new pin; no dated note carries it, so this is its record. Pin
  `the_private_read_and_permits_share_the_allow_http_gate`: splice B20-S4 (the shared iterator drops
  the `allow_http` gate, `1060f691db374eae`) discriminate `20261104-060823Z-16962-000000` MET,
  1 / 1.
- **F10 — attenuation judges addresses beside its parent** Shipped (9d5893ad). The full text is
  the F10 dated note under T13g's block. Pin
  `attenuate_keeps_a_legacy_localhost_row_it_carries_unchanged`: splice B20-S1 (the attenuate arm
  back to whole-policy, `23798dc96f902830`) discriminate `20261104-060646Z-9740-000000` MET,
  1 / 1.

*Close texts (2026-11-04, release-readiness/T13l — the referenced form, as T9's block above:
the item below is indexed by `results/T13l.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/grant-plane`, PR #808. Only items 1
and 5 of the future are closed here; its header keeps `Status: Open` for items 2–4 and 6. A
non-author verifier chose and made every splice and froze its predictions before any run, in
seven fresh batches. panoptest 0.6.0-dev on mac-dev (`804cc6b`).)*

- **future/0056 — items 1 and 5: the composer states each new seat's key source; a revoking
  publish names its durable step**
  - **What shipped.**
    - Item 1: `mesh-root compose-request --new <p>` takes exactly one of
      `--mint <p>` (no key for `<p>` may exist) or `--adopt <p>` (both secrets
      must exist; a public file that contradicts them refuses). It never infers
      the source from what `--artifacts` holds (`spikes/iroh-mesh/src/compose_keys.rs`).
      Every fallible step runs before the first key is written. `--out` is
      claimed before any mint, and a failed run removes exactly the files it
      created.
    - Item 5: `coord-publish publish` states its baseline, `--previous` (the
      snapshot agora's boot file holds; for a hosted tenant, the last one
      published) or `--no-previous`. A publish that takes a member key away
      (a (uuid, endpoint, capability) row; a re-key on either key counts)
      exits 4 and names the stated `--target`'s durable step until
      `--durable-confirmed`. Neither target's text advises a reload: a hosted
      SIGHUP clears every tenant's epoch floors. `publish` fetches first on the
      same connection, and `--voucher` rides the relay's first connect
      (`src/bin/coord_publish.rs`, `src/publish_diff.rs`).
    - Gate and CI now run these pins: the "spike pins (ceremony tools)" step.
      It builds only the lib, `mesh-root` and `coord-publish`: the 13 historical
      harness and probe bins need `--features harness` (grant-plane-25), and
      `autobins = false` keeps an undeclared bin from building at all
      (grant-plane-27).
  - **Rulings** (the operator and the arbiter, 2026-11-04; grant-plane-2 to -19
    in the questions file):
    - item 1 is a stated source per petname (the future's `--member` /
      `--new-member` split, reshaped as `--mint` / `--adopt`);
    - item 5 is (b) narrowed: the publisher is loud, and agora's RAM-only state
      is untouched, so no ZDR change;
    - `--previous` is DEFINED as the boot file's snapshot, after two
      network-derived heuristics (a served-epoch refusal, a `STALE` verdict)
      were found wrong and deleted;
    - the restart window that remains is an accepted risk for the release
      (Appendix B), `owed/release-readiness/t13/48`.
  - **Deviations.**
    - Items 2-4 and 6 (the `--baseline` diff, a `mesh identity` read,
      seat-owned capability keys, fan-out) are not built; future/0056 stays
      Open for them, not release-gating.
    - The voucher is proven against a LOCAL entitlement-gated relay, not fsn1.
      The attended fsn1 check is future/0327.
    - The seven milestone harnesses that drive `coord-publish` predate the
      stated baseline: `owed/release-readiness/t13/51`.
    - Residual (grant-plane-28): `autoexamples`, `autotests` and `autobenches`
      stay on in the spike. Both gate steps name their targets; an unfiltered
      `cargo test` of the spike would build an undeclared example or test.
  - **Measured** (mac-dev loopback, one run each). After a relay restart, a
    revoked member with a retained self-including snapshot is admitted again
    until a member in both epochs re-feeds. That member's fetch and publish
    take 3.42 ms hosted and 3.38 ms self-hosted. The field window is DERIVED,
    not measured: ≤ ~105 s per online such member, and unbounded with none
    (`crates/proxenos-agora/tests/coord/main.rs`, the two `*readmits*` pins).
  - **Pinned by** (each red under its splice; `discriminate-spike` unless noted;
    the non-author verifier's batches at 330cbc45, 0b06b7f1, e85deef4, 95e513c1,
    e426d72a, 29f168ac and c2ebb0fe):
    - the restart exposure, hosted and self-hosted (`discriminate`): S1
      (`2b5c5a12f8252d75`) `20261104-215930Z-63137-000000` and S2
      (`a3686faf14cadf50`) `20261104-215949Z-65968-000000`, MET 1/1 each at
      330cbc45; control `20261104-220003Z-67649-000000` VIOLATED.
    - item 1 at 330cbc45: S4 (`ab16f0c45df02af9`)
      `20261104-220034Z-73856-000000`, S5 (`17eb645d044e8f45`)
      `20261104-220043Z-74681-000000` (2/2), S6 (`00099dfaa8179e9b`)
      `20261104-220054Z-75565-000000`, MET; control
      `20261104-220142Z-85052-000000` VIOLATED.
    - item 1 at 0b06b7f1: B1 (`a3d431494544a75d`)
      `20261104-224838Z-92843-000000`, B2 (`42e600d8255e63c2`)
      `20261104-224845Z-93654-000000`, B3 (`cf933421d1555f4d`)
      `20261104-224852Z-95558-000000`, B4 (`4f4f000d9295eb66`)
      `20261104-224900Z-96996-000000`, MET 1/1.
    - item 5 at 0b06b7f1: B6 the no-reload texts (`967ae8673e111e4a`)
      `20261104-224938Z-99259-000000`, B7 the capability column in the diff
      (`2ad741de55402ccb`) `20261104-224945Z-99893-000000`, B8 `--target`
      (`77e37b4077ff47f0`) `20261104-225013Z-2121-000000`, B9/B9b
      `--no-previous` (`4d16571fd59722c8`, `a3349a82757375e4`)
      `20261104-225052Z-9777-000000` / `20261104-225054Z-11353-000000`,
      B10/B10b the boot-file baseline past a served epoch (`d5934f27d253ea4e`,
      `2eddd95cae8d30dd`) `20261104-225057Z-13112-000000` /
      `20261104-225059Z-14630-000000`, B12 the prefetch (`320d834dae7f14f8`)
      `20261104-225102Z-16316-000000`, B14 the retry text (`3e23dc9523ea1e3d`)
      `20261104-225104Z-17636-000000`, MET 1/1 each; control
      `20261104-225119Z-20134-000000` VIOLATED 116/116.
    - the gate step: with B6's patch, `scripts/gate.sh fast` read
      `FAIL  spike pins (ceremony tools)`; unspliced, `PASS`.
    - at e85deef4: C1 the voucher through the gated relay
      (`d3637ba63a2586c2`) `20261104-225926Z-87927-000000`, C2 the decode's
      capability column (`a5588fd11ef2cb83`) `20261104-230024Z-91518-000000`,
      C3 `--mint`/`--adopt` without `--new` (`f792b885152cad06`)
      `20261104-230040Z-92277-000000`, C4 the exit 4 (`a0eee5a776fbd165`)
      `20261104-230110Z-93480-000000`, MET 1/1 each; control
      `20261104-230121Z-94033-000000` VIOLATED.
    - at 95e513c1 (the `/review xhigh fable` round's fixes): D1A the
      not-older `--previous` exits 2 (`69511103f537b1b5`)
      `20261104-233743Z-56097-000000`, D1B `fetch` refuses `--target`
      (`8f8194d5fb2daeda`) `20261104-233805Z-57354-000000`, D2 `--adopt`
      back-fills missing public files (`4636941a142beea4`)
      `20261104-233848Z-58349-000000`, MET 1/1 each; control
      `20261104-233905Z-59410-000000` VIOLATED. A write that fails after
      `create_new` is recorded before its bytes are written: that line is
      unobserved (a failure there cannot be injected without a race).
    - at e426d72a (the delta round's fixes): E1A a `--previous` that does not
      decode exits 2 (`b270467744626eef`) `20261104-235408Z-14008-000000`, E1B
      the fetch guard names the publish-only flags (`e31e3c26831d382a`)
      `20261104-235421Z-14367-000000`, MET 1/1 each; control
      `20261104-235428Z-14671-000000` VIOLATED. E3: with the no-reload splice,
      `scripts/gate.sh fast` read `FAIL  spike pins (ceremony tools)`;
      unspliced, `PASS`.
    - at 29f168ac: G1 m15 behind the harness gate (`2be71164c1e2f285`)
      `20261105-000307Z-70608-000000`, G2 a public file that appeared after
      judging refuses the back-fill (`62f9e694afbc8a24`)
      `20261105-000319Z-71070-000000`, MET 1/1 each; control
      `20261105-000330Z-71436-000000` VIOLATED.
    - at c2ebb0fe: H1 `autobins = false` removed (`23c45c33aa7350e7`)
      `20261105-005548Z-33966-000000`, H2 a harness bin without the feature
      (`986f622f20a3d485`) `20261105-005559Z-34244-000000`, MET 1/1 each;
      control `20261105-005610Z-34503-000000` VIOLATED. H3: an undeclared
      `src/bin/<dir>/main.rs` holding `compile_error!` leaves the spike-pins
      step green (`ccbb93d327fe1c58`), and the same file with autobins on fails
      the build (`e7687889ac34388f`).
    - Batch 1's S3, S7, S8A, S8B and S9 are superseded by B4, B7, B12, C4 and
      B6, and batch 6's G1 by H2, because those pins' bodies changed.

*Close texts (2026-11-04, release-readiness/T13m — the referenced form, as T13j's block above:
the item below is indexed by `results/T13m.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/refusal-legibility` from main
f0f634b4; PR #812. The item's fate is recorded in its own header; this block records what
shipped and the evidence, and future/0214 stays Open (Acceptance 1 below). A fresh non-author
verifier designed every splice and froze its predictions (sha256 + mtime) before any run; the
author's session applied each frozen patch unmodified (`git apply`, then `cmp`), ran it, and
reversed it, one splice in the tree at a time (the rr-seccomp-9 split). panoptest 0.6.0-dev on
mac-dev, odin and mjolnir.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it the
egress notice that proxd wrote as a file on the host. These tests went with it:
`a_control_dir_egress_notice_never_follows_a_link_or_creates_its_directory` (the guest's
own write: `egress_notice_frames_install_their_own_file_and_never_the_ssh_notice`),
`a_failed_publish_never_changes_the_answer` (a VM's notice has no write that can fail
there) and `a_refused_connect_writes_the_egress_refusal_file_in_the_container` (in a
micro-VM:
`live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest`). These
stay under their names and check the slot that the control channel sends to the VM:
`a_refusal_is_answered_only_after_its_notice_is_published`,
`the_egress_notice_never_replaces_the_ssh_notice_in_either_order`,
`two_concurrent_refusals_keep_both_lines`,
`concurrent_refusals_through_clones_keep_both_lines`,
`a_flood_of_hostile_hosts_is_one_unlisted_line_with_no_host_byte`,
`an_undeliverable_notice_records_nothing_and_points_nowhere` and `the_coverage_table`
(`rr-container-tier-removed-2`). The recorded runs stand.*

- **future/0214 — a sandboxed agent learns why it was refused without its repository's help (Layer 1): PARTLY MET, Acceptance 1 follows in a later record**
  - **What shipped** (Layer 1, items 1–4, on every tier with egress):
    - *The in-band reason* (586e4b78; the `refuse` site since 66e7c1cd). Every refusal that
      writes a denied row answers `HTTP/1.1 403 Forbidden (proxenos: <reason>; why:
      /run/proxenos/egress-refusal)` with no body; `dns_resolution_failed` answers 502 in the
      same form. `<reason>` is a registered `&'static` string, never a host or a sandbox-chosen
      byte. One builder (`refusal_status_line`), and `refuse` is the one site that may point at
      the notice. Answers after `allowed` (the `.mesh` dial failure, the pre-`200` re-judge)
      name their reason with no pointer, because they write no denied row.
    - *The `.mesh` dial outcome* (aa99d61f). `MeshDialFailure` keeps its class, and the status
      line names it from the closed, append-only `MESH_DIAL_PHRASE_TOKENS`:
      `mesh_target_refused` 403, `mesh_host_key_unverified` 403 (a pin mismatch, or a pin
      removed since the pre-check), `mesh_dial_failed` 502 (a dial fault, or a verify that
      could not run). It is built from the class alone, never the failure's message. The audit
      shape is unchanged: `allowed`, then an unclean zero-byte `network.connection_closed`.
    - *The glosses* (e027e6bf; the operator's ruled words since f4ef8487).
      `NETWORK_DENIAL_GLOSSES`, 16 rows in a compile-time bijection with
      `NETWORK_DENIAL_REASONS`, each at most 160 bytes of printable ASCII with no `"` or `\`.
    - *The egress notice file* `/run/proxenos/egress-refusal` (8e9974c0; the group key
      b5f99444). Each line reads `proxenos-egress-refusal/1 at=<RFC 3339 Z> group=<group |
      unlisted> reason=<registered> meaning="<gloss>"`. There is one line per (host group,
      reason), in a fixed order, and each keeps its latest `at`: the host clock, floored to
      the second, never moved back (7eb5835f). The group comes from `EgressGroup::for_target`
      (a group's exact host on port 443, else `unlisted`), so no host, port or guest byte
      reaches the file. The bound is derived (`EGRESS_NOTICE_MAX_BYTES`, 36,352 B), and one
      key map sits under one lock across every clone of the registration. It is its own file,
      never `agent-refusal`. On the container tier it is written into the control directory,
      read through the read-only bind, before the answer.
    - *Tag 21* (799997c1, 8e9974c0). `EgressRefusalNotice` carries the file's exact content
      to the AVF and Firecracker guests from a latest-value slot, on tag 18's terms, and the
      entrypoint installs it with `publish_run_file`. `GUEST_RUN_DIR_TMPFS_BYTES` grows by two
      page-rounded copies of the bound: 16,793,600 → 16,867,328 B.
    - *HCS* (ac5f4391). HCS registers `EgressNotice::undeliverable()`, whose `delivers()` is
      false: no slot, no tag 21, no file, and its status line drops `; why: …`.
    - *The SSH pointer* (680c7295). Every key the LOCAL agent door lists carries a pointer at
      every posture: the human-in-loop pointer where it applies, `ApprovalPointer::Unavailable`'s
      otherwise. The tenant and forwarding doors are byte-identical.
    - *Docs and normative text*: `docs/architecture/sandboxing.md`, the daemon README,
      `docs/user/touch-id-approval.md` and `changelog.d/egress-refusals-say-why.md` (488ac47d);
      the invariants.md lines B1–B12 and the CLAUDE.md sibling bullet, in the operator's words
      (f4ef8487).
    - No new audit kind (the count stays 61), reason string, IPC error code or dependency. One
      new `SandboxControlFrame.body` tag, 21.
  - **Deviations from the future's shape.**
    - *No body.* The future proposed a short body beside the phrase; the client matrix
      measured that no client shows a CONNECT body in any shape, so the answer is bodiless
      (Q2).
    - *`--egress-connect` unchanged.* The future had its stderr line carry the reason, gloss
      and pointer. It already prints the whole status line (reason and pointer), and ssh and
      git-over-ssh print that line verbatim (measured on OpenSSH 10.5p1 and Debian 10.0p2), so
      it gains no gloss (Q2).
    - *The `.mesh` 403/502 split.* The future asked only that the 502 say which failure
      happened. A target's refusal and an unverified host key are now 403s with closed tokens;
      a dial or verify fault stays 502 (Q3).
    - *HCS: the phrase, no pointer, no file.* The Windows guest's root is read-only and bakes
      no `/run/proxenos`, and its command line carries no run-dir tmpfs, so a pointer would
      name a file that never exists (rr-refusal-legibility-12; parity owed as t13/52).
    - *The SSH pointer on the local door only.* The future says "every key the door lists";
      the tenant and forwarding doors share `Coverage::comment` but write no notice, so they
      keep the plain fingerprint (Q5).
  - **Rulings** (the operator's, paraphrased; the arbiter's where named).
    - rr-refusal-legibility-1: the arbiter greenlit plan r2 after an Opus adversarial read and
      a Fable 5.1 xhigh design review (rr-refusal-legibility-0). The operator's three pickers:
      one PR (Q1); the prefixed phrase with the pointer, no body, a gloss per reason,
      `--egress-connect` unchanged (Q2); the bare `.mesh` tokens, 403/403/502, with no audit
      field and no new reason string (Q3); every proxy reason exposed as registered (Q3e); the
      notice grammar, a new tag 21, `.mesh` refusals keyed `unlisted`, HCS by a backend edit
      plus a live mjolnir run (Q4); the SSH pointer on every listed key at every posture, local
      door only (Q5); the post-`allowed` refusals write no file line, an accepted gap (Q9); the
      VM forgery guarantee reworded now, with an owed item for the fix (Q10; t13/49, its
      severity moderate by a later picker). Q6 (Layer 2) waits for the cold takes; the arbiter
      confirmed Q7 (future/0096 piece 2 out of scope) as a scope call.
    - rr-refusal-legibility-12 (the operator): HCS gets no file and no pointer in this PR,
      parity owed (option B). The operator accepted the identities-answer ceiling minor.
    - rr-refusal-legibility-13 (the arbiter): the AVF boot-line re-capture is owed, with the
      tree made honest (t13/55); the HCS live twin proceeds, its splice aimed at the no-`why:`
      assertion. Its later notes accept the mjolnir runner fixes and the r2 re-freeze.
    - rr-refusal-legibility-15 (the arbiter): #812's first review has no MAJOR; closed texts
      get dated supersession lines, never edits. The operator, relayed by the coordinator:
      Firecracker gets a hermetic pin with its live leg owed (t13/56), and the pointer-bearing
      live status line is owed (t13/57).
    - rr-refusal-legibility-16: the operator ruled the whole wording brief. The 16 glosses are
      the technical writer's base, fact-checked against the code (row 3 corrected; row 16
      keeps its not-yet-in-the-app note until t13/27); the normative lines B1–B12 land as
      proposed; the three host-revealing reasons stay distinct (Q3e's open choice); CLAUDE.md
      gets a sibling bullet beside the unchanged egress bullet (B13 option A); B4 takes option
      (a). The arbiter approved the wording commit and the delta-fix commit.
    - rr-refusal-legibility-17: the arbiter approved the record plan and froze the cold-take
      design and rubric. The operator ruled that the takes run after #812 merges (Acceptance 1
      below).
  - **Pinned by** (each proved to discriminate below):
    - the status line: `no_refusal_site_answers_with_a_bare_status_literal` (the source-scrape
      tripwire); `an_undeliverable_notice_answers_the_reason_with_no_pointer` and
      `an_undeliverable_notice_records_nothing_and_points_nowhere`; on HCS, live,
      `live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file`; on
      Firecracker, hermetic,
      `a_refused_connect_on_firecracker_points_at_the_notice_and_fills_its_slot`;
    - the `.mesh` classes: `step_8_refuses_after_the_dial_and_never_writes_a_pin`,
      `a_dial_error_is_a_502_after_allowed`,
      `a_failed_mesh_dial_is_a_502_after_allowed_with_an_unclean_zero_byte_close`,
      `a_mesh_dial_failures_message_never_reaches_the_status_line`,
      `a_refused_mesh_dial_is_a_403_naming_its_class_after_allowed` and
      `a_target_refusal_is_a_403_after_allowed_naming_no_reason`;
    - the glosses: `network_denial_glosses_cover_every_registered_reason`;
    - the notice file: `the_notice_file_is_one_line_per_key_in_fixed_order_with_the_latest_at`;
      `a_flood_of_hostile_hosts_is_one_unlisted_line_with_no_host_byte` and
      `a_refused_host_never_reaches_the_file`; `for_target_is_the_group_on_443_and_nothing_else`
      and `for_target_is_exact_membership_on_443`; `two_concurrent_refusals_keep_both_lines`
      and `concurrent_refusals_through_clones_keep_both_lines`;
      `a_failed_publish_never_changes_the_answer`;
      `a_refusal_is_answered_only_after_its_notice_is_published`;
      `a_control_dir_egress_notice_never_follows_a_link_or_creates_its_directory`;
      `the_egress_notice_never_replaces_the_ssh_notice_in_either_order`; live in the container,
      `a_refused_connect_writes_the_egress_refusal_file_in_the_container`;
    - tag 21 and the guest: `egress_refusal_notice_frame_round_trips_and_pins_tag_21`;
      `the_slot_reaches_the_guest_as_tag_21_until_unregistered` and
      `an_egress_notice_set_before_the_handshake_is_sent_as_tag_21_after_it`;
      `egress_notice_frames_install_their_own_file_and_never_the_ssh_notice`;
      `publish_run_file_replaces_a_symlink_at_the_final_name_never_following_it`;
      `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite`; live on AVF,
      `a_refused_connect_writes_the_egress_refusal_file_in_the_avf_guest`; the rollbacks,
      `create_rollback_drops_every_pre_start_registration` and, live on AVF,
      `a_failed_created_append_stops_the_vm_and_releases_its_egress`,
      `the_create_rollback_forfeits_the_handshake_before_its_stop` and
      `an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`;
    - the SSH pointer:
      `the_approval_pointer_decorates_human_in_loop_keys_only_where_the_posture_enforces`,
      `the_pointer_rides_exactly_the_human_in_loop_keys_at_enforcement`, `the_coverage_table`
      and `without_the_hook_every_comment_stays_the_plain_fingerprint`.
  - **Splices, Mac** at 7eb5835f (PREDICTIONS.md sha256 d00069ba…, mtime 1793833924; 15:13:29–15:22:17 PST):
    splice S01 (`534b04876f8a7a12`, `is_final` drops `HostKey`): discriminate `20261104-231329Z-98503-000000` MET, 1 selected / 1 failed;
    splice S02 (`f70069aa1c7a10ed`, `is_final` adds `Dial`): discriminate `20261104-231406Z-99828-000000` MET, 1 selected / 1 failed;
    splice S03 (`a74a932d92c9dbc4`, `HostKeyFault` named `mesh_host_key_unverified`): discriminate `20261104-231417Z-481-000000` MET, 1 selected / 1 failed;
    splice S04 (`cd52cbe47857eed7`, the approval pointer at advisory): discriminate `20261104-231428Z-2129-000000` MET, 1 selected / 1 failed;
    splice S05 (`9340c983405b7994`, no `Unavailable` pointer on the local door): discriminate `20261104-231441Z-4035-000000` MET, 1 selected / 1 failed;
    splice S06 (`64599677c09d422a`, no hook at advisory): discriminate `20261104-231447Z-4338-000000` MET, 1 selected / 1 failed;
    splice S07 (`fe0c4a3bd07b6683`, the pre-start rollback keeps the egress slot): discriminate `20261104-231455Z-4803-000000` MET, 1 selected / 1 failed;
    splice S11 (`e2c07fd744677822`, the egress writer aimed at `agent-refusal`): discriminate `20261104-231509Z-5463-000000` MET, 1 selected / 1 failed;
    splice S12 (`2e5bf6cb3a21c446`, the refused host rendered): discriminate `20261104-231524Z-6083-000000` MET, 2 selected / 2 failed;
    splice S13 (`4a0f69c6fc0976ea`, a bare 403 literal at row 5): discriminate `20261104-231541Z-6964-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    splice S14 (`784fc9f89e146ad3`, the dial message in the phrase): discriminate `20261104-231558Z-8023-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    splice S15 (`87d0e8aeba1b8e56`, one reason loses its gloss): discriminate `20261104-231612Z-8681-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    splice S16 (`dce7671714458fed`, a key map per clone): discriminate `20261104-231636Z-9546-000000` MET, 2 selected / 2 failed;
    splice S17 (`2244959b360344fa`, a failed publish skips the denied row): discriminate `20261104-231713Z-10706-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    splice S18 (`b59edf7e88304d7a`, the publish spawned, not awaited): discriminate `20261104-231741Z-11825-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    splice S19 (`5d7916e0815f5471`, the egress notice sent as tag 18): discriminate `20261104-231802Z-12583-000000` MET, 2 selected / 2 failed;
    splice S20 (`79125047c3025bc3`, tag 21 renumbered 22): discriminate `20261104-231823Z-13543-000000` MET, 1 selected / 1 failed;
    splice S21 (`39cb93982cf6bd10`, the tenant door decorated): discriminate `20261104-231856Z-14702-000000` MET, 1 selected / 1 failed;
    splice S22 (`15c7c5798dce7d44`, the writer creates its directory): discriminate `20261104-231930Z-15882-000000` MET, 1 selected / 1 failed;
    splice S23 (`2d44eb2d71941fb4`, `delivers()` always true): discriminate `20261104-231947Z-16414-000000` MET, 2 selected / 2 failed (superseded by the re-proof at fd86b0df below);
    splice S24 (`f6fdd0ff6f2160ac`, `for_target` ignores the port): discriminate `20261104-232002Z-17016-000000` MET, 2 selected / 2 failed (superseded by the re-proof at fd86b0df below);
    splice S25 (`beacb0390536d595`, the file rendered newest first): discriminate `20261104-232110Z-18904-000000` MET, 1 selected / 1 failed;
    splice S26 (`2456fbd90bd248af`, a target's refusal made transient): discriminate `20261104-232139Z-19899-000000` MET, 2 selected / 2 failed;
    control `20261104-232200Z-20443-000000` VIOLATED, 29 selected / 0 failed.
    Every row matched its frozen prediction. S24's spliced proptest persisted a regression
    seed; it was reversed and never committed, and S24's row was read from `panoptest runs`.
  - **Splices, odin** at be82d382 (PREDICTIONS-LEGS.md sha256 faeebdc7…, mtime 1793835203; under fleet-lock; Linux-only pins):
    splice L01 (`858524839cb165a6`, the guest writer follows a link for `egress-refusal`): discriminate `20261104-234236Z-34650-000000` MET, 1 selected / 1 failed;
    splice L02 (`af815d908d0ca4a4`, tag 21 writes the SSH notice): discriminate `20261104-234312Z-48143-000000` MET, 1 selected / 1 failed;
    splice L03 (`3e356716a3726e4a`, the run-dir tmpfs loses the egress pages; exit 86 as predicted): discriminate `20261104-234347Z-61946-000000` MET, 1 selected / 1 failed;
    splice L04 (`54bc8fd43aa48f40`, the refusal publishes nothing; live container): discriminate `20261104-234420Z-75227-000000` MET, 1 selected / 1 failed (superseded by the re-proof at fd86b0df below);
    control `20261104-234445Z-81018-000000` VIOLATED, 4 selected / 0 failed, the live container pin run with `PROXENOS_REQUIRE_LIVE_SANDBOX=1`.
  - **Splices, AVF** at be82d382 (the same freeze; live, signed test binaries, the mac-dev lock; 15:46:51–15:52:07 PST, `scripts/gate.sh avf` first):
    splice S08 (`f61e01b4004e75f6`, the forfeit keeps the egress slot): discriminate `20261104-234952Z-96305-000000` MET, 1 selected / 1 failed;
    splice S09 (the same patch): discriminate `20261104-235017Z-97548-000000` MET, 1 selected / 1 failed;
    splice S10 (the same patch): discriminate `20261104-235043Z-98929-000000` MET, 1 selected / 1 failed;
    splice A01 (`d311c2ba3a2c61ac`, the tag-21 arm sends nothing): discriminate `20261104-235117Z-7283-000000` MET, 1 selected / 1 failed;
    control `20261104-235156Z-10553-000000` VIOLATED, 4 selected / 0 failed.
    Each red is its predicted assertion (the `pending` arrays; A01's file absent 5 s after the
    refusal), not a signing or skip panic.
  - **Splice, HCS on mjolnir** at bd26c9a6 (PREDICTIONS-HCS-r2.md sha256 688a993e…, mtime 1793847197, the `discriminate-package` suite with `package=proxenos-sandbox`):
    splice H01 (`1982e1d04dfe1e05`, HCS registers a delivering slot): discriminate-package `20261105-030325Z-22436-000000` MET, 1 selected / 1 failed, quoting curl's `403 Forbidden (proxenos: destination_not_in_policy; why: /run/proxenos/egress-refusal)`;
    control `20261105-030335Z-7276-000000` VIOLATED, 1 selected / 0 failed; its stored stderr holds the status line with no `why:`, and no test-side skip line.
  - **Splices, Firecracker on odin** at a9cd6988 plus the test as committed in 55c7141d (PREDICTIONS-FC.md sha256 d29fdfd1…, mtime 1793851366; hermetic, `discriminate-package`):
    splice F1 (`351b4f476d3e7c68`, an undeliverable notice beside a live slot): discriminate-package `20261105-041147Z-730664-000000` MET, 1 selected / 1 failed, at the status line;
    splice F2 (`db95ae95f56a1145`, the slot insert dropped): discriminate-package `20261105-041154Z-732453-000000` MET, 1 selected / 1 failed, at the precondition;
    splice F3 (`a7d43aeb35a8eda3`, FC's handshake drops the slot): discriminate-package `20261105-041203Z-733719-000000` MET, 1 selected / 1 failed, at the tag-21 read;
    control `20261105-041217Z-735503-000000` VIOLATED, 1 selected / 0 failed.
    fd86b0df later narrowed that test's no-host check to the refused host itself
    (`denied.example`); F1–F3 aim at the precondition and assertions (a) and (b), not that
    check, so their runs stand (the arbiter's amended condition).
  - **Re-proof at fd86b0df** (arbiter ruling, 2026-11-04). 66e7c1cd moved the status-line write
    into `refuse` and normalized `for_target`'s host once, and f4ef8487 rewrote the gloss table
    in `crates/proxenos-audit/src/lib.rs`. Every splice site was diffed between its batch's
    head and fd86b0df. Eight had changed: S13, S14, S15, S17, S18, S23, S24 and L04. A fresh
    non-author verifier re-targeted each to the same mutation at fd86b0df, or re-hashed it
    where it still meant the same thing, and froze the predictions (PREDICTIONS-REPROVE.md,
    sha256 1b6152d2…, mtime 1793858845). Every other site was unchanged at fd86b0df, so its
    run stands. Mac, one patch in the tree at a time:
    splice S13 (`df6ab195e55ce06e`, the row-5 site answers a bare literal): discriminate `20261105-060832Z-27233-000000` MET, 1 selected / 1 failed;
    splice S14 (`71c9fb3c02937fc3`, the dial message in the phrase): discriminate `20261105-060926Z-30812-000000` MET, 1 selected / 1 failed;
    splice S15 (`c910d6b5e706de44`, one reason loses its gloss): discriminate `20261105-060951Z-31655-000000` MET, 1 selected / 1 failed;
    splice S17 (`334df1bfe391a138`, a failed publish skips the denied row): discriminate `20261105-061033Z-32955-000000` MET, 1 selected / 1 failed;
    splice S18 (`3f9506b98f7ebe02`, the publish spawned, not awaited): discriminate `20261105-061117Z-34345-000000` MET, 1 selected / 1 failed;
    splice S23 (`2d44eb2d71941fb4`, `delivers()` always true): discriminate `20261105-061146Z-35203-000000` MET, 2 selected / 2 failed;
    splice S24 (`7a282e8892384a27`, `for_target` ignores the port): discriminate `20261105-061216Z-36101-000000` MET, 2 selected / 2 failed;
    control `20261105-061253Z-37387-000000` VIOLATED, 9 selected / 0 failed.
    S24's spliced proptest wrote a regression seed into its tracked file. It was saved and
    reversed, and never committed. odin, under fleet-lock, after `remote-gate fast` PASSED at
    fd86b0df:
    splice L04 (`b2cb3f2675abee8f`, the refusal publishes nothing; live container): discriminate `20261105-061401Z-1067971-000000` MET, 1 selected / 1 failed;
    control `20261105-061424Z-1073246-000000` VIOLATED, 1 selected / 0 failed.
    Every red is its predicted assertion. After fd86b0df, 4ed38e4a changes only
    `.github/workflows/ci.yml` (the Windows live-gated inventory counts, which the new HCS pin
    moved) and touches no splice site. The record's rev is this block's final commit, on top of
    the merge of main 978490e5 and 4ed38e4a. That merge, a90ef6c4, brings main's evidence.mjs,
    whose repeatable `--home` lets one record's verdicts carry runs from several hosts. Of the
    files any frozen splice patches, main changes only
    `crates/proxenos-sandbox/src/backend/firecracker.rs`, in one hunk: `destroy`'s observation
    gains an `#[allow(deprecated)]` around `AsyncFd::with_interest` (tokio 1.53.3,
    RUSTSEC-2026-0386). F1–F3 patch the create-time slot registration and
    `accept_control_handshake`, not that block. Each still applies to the merged tree with its
    patch sha256 unchanged, and the file's own sha256 moves (814d8f4e… → 9f64ebb1…) by that hunk
    alone, so their runs stand. Main's tokio 1.53.3 bump is code under test everywhere, the same
    exposure T13j took with #799's merge.
  - **Acceptance status.**
    - *Acceptance 3, the client matrix: done*, measured 2026-11-04 before Layer 1 was built,
      on trixie (`debian@sha256:a99cfc51…`, a container on mac-dev) and on macOS, through a stub proxy that answers
      every CONNECT with one of six fixed refusal shapes. No client shows a body. `curl -sS`,
      git over HTTPS and cargo drop the reason phrase; npm, go, `curl -v` and pip (in its
      retry WARNING only) show it, the pointer intact. Its scripts (`run_matrix.sh`,
      `stub_proxy.py`), the result table and the raw outputs are in
      `results/transcripts/T13m/matrix/` (the one home path in its Mac log redacted to
      `<worktree>`). The trixie half ran in a `debian:trixie-slim` container on mac-dev.
    - *Acceptance 2, both orderings*: (a) and (b) on the container tier by
      `the_egress_notice_never_replaces_the_ssh_notice_in_either_order` (S11 reds both
      halves); on the VM tiers by the separate tag (S19, S20) and the guest writer
      `egress_notice_frames_install_their_own_file_and_never_the_ssh_notice` (L02: a tag-18
      frame, then three tag-21 frames, and `agent-refusal` byte-identical), with room for both
      notices at their bounds in the run-dir tmpfs (L03). The slot twin
      `the_egress_slot_and_the_ssh_slot_are_separate` has no splice of its own. The takes'
      startup traffic, the natural noise, is observed with Acceptance 1.
    - *Acceptance 1, the cold takes: NOT done in this record.* They are designed (one take
      per seeded harness, Claude Code, Hermes and Pi, live on AVF, attended, on an unstaged
      repository with no notes about Proxenos) and their rubric is frozen (`RUBRIC.md`,
      sha256 b21d3501…, rr-refusal-legibility-17), scoring Layer 1 alone; Layer 2 and its
      second run follow only if a take fails (Q6). The operator ruled that the takes run
      after #812 merges, separately: #812 merges on Layer 1 alone, and this record does not
      wait for them. future/0214 and REL-9 stay open until the takes' record, a later record,
      lands.
      *(Later, 2026-12-27: the takes ran and all three failed, so both stay open; see the T13zf
      note at the end of this section. "Per seeded harness" is not exact: Claude Code and Pi are
      seeded, Hermes is registered by hand.)*
  - **Gates.** macOS `scripts/gate.sh` (full) PASSED at 488ac47d, 368f0bfe, f4ef8487 and
    fd86b0df (app frontend SKIP: `app/node_modules` absent locally); `scripts/gate.sh win`
    PASSED at 488ac47d and in the pre-push hook at every push; `scripts/gate.sh avf` PASSED
    in the AVF leg at be82d382 and in the pre-push hook at 368f0bfe, c4ee9a8d and fd86b0df
    (one opt-in PARITY-SKIP at 368f0bfe, the AVF format probe; not triggered at f4ef8487).
    odin `tools/fleet/remote-gate` full with `PROXENOS_REQUIRE_LANDLOCK`, `_SECCOMP_PROBE`
    and `_LIVE_SANDBOX` = 1 PASSED at be82d382 (15:34:43–15:42:10 PST); `remote-gate fast`
    PASSED on the 55c7141d tree. mjolnir: the HCS pin passed on the clean bd26c9a6 tree.
    `remote-gate fast` PASSED again at fd86b0df before the L04 re-proof.
    `evidence.mjs touched f0f634b4 HEAD`: 20 pins touched, 0 without a `Re-verified:`
    trailer (6 mechanical in their commits, 14 by splice in 368f0bfe). CI's acceptance is
    the record's `ci_run`.
  - **Residuals.** An agent's own `unlisted` line and a background one with the same reason
    are one line. On a VM tier the tag-21 frame may follow the answer, as tag 18 does; the
    container tier writes first. `at=` is the host clock, so on a VM tier comparing it with
    an attempt is only as reliable as the guest's clock sync (unmeasured). The refusals after
    `allowed` write no file line (Q9), and in the audit a `.mesh` refusal stays `allowed` →
    `network.connection_closed`, told from an outage only by the WARN line.
    `--egress-connect` echoes the caller's own `{host}:{port}` back to that caller. The local
    door's identities answer fits fewer keys under its 256 KiB ceiling (about 1,300 ed25519
    against about 1,600), accepted. The verbatim gloss pin
    `the_network_glosses_are_the_operators_ruled_words` and the slot twin above have no
    splice.
  - **Owed.**
    - t13/49 (defect, moderate): on AVF and Firecracker any guest process can forge either
      notice; HCS gains the gap when t13/52 lands.
    - t13/52 (limitation): HCS parity, a run dir with the file and the pointer.
    - t13/53 (limitation): a refusal flood in one sandbox could hold 2 ×
      `MAX_INFLIGHT_EGRESS` = 512 blocking threads, the whole pool; since PR #1000 one
      sandbox holds 257 at most.
    - t13/54 (limitation): a publish racing teardown could leave the control directory until
      the next restart's reconcile wipe; since PR #1000 only a write that had already
      started and outlasts the 5 s wait can.
    - t13/55 (limitation): the AVF boot-line pin holds one remapped field; the full
      re-capture is owed.
    - t13/56 (limitation): no live Firecracker guest reads its notice; the pin is hermetic.
    - t13/57 (limitation): no live pin asserts the pointer-bearing status line; the only live
      sighting is H01's splice on HCS.
  - **Disclosures.**
    - 8e9974c0's message says the L5b diff was "reviewed line by line". That was written
      after a core-only read; the rest (the agent.rs writer move, every VM cleanup site, the
      notice tests, the AVF wiring) was read in full before the first push, with no new
      finding. The arbiter left the message as written.
    - Local review round 1's fixer ran at high, not the requested medium, and edited
      invariants.md. That edit was reversed unreviewed; the lines landed later in the
      operator's words (f4ef8487).
    - The mjolnir leg took four runner revisions. r1 stopped at its first cargo command
      (Windows PowerShell 5.1 turned cargo's stderr into a terminating error); no build ran.
      In r2 the clean-tree pin passed, but the runner's helper `H` is a built-in PowerShell
      alias, so all three sha guards were silently skipped and H01 never ran; that run's
      control, on the r1 freeze's workspace `discriminate` suite, read INSTRUMENT ERROR
      `build_failed`, because `proxenos-prover` cannot link on mjolnir (no `libz3.lib`). That
      run, 20261105-024831Z-31908-000000, is disclosed, not cited as proof; its directory
      stays on mjolnir. A fresh verifier re-froze on `discriminate-package` with the same
      patch, assertion text and validity check. Before the r4 runner ran H01, a guard proof
      passed a wrong clean sha: it logged the mismatch, exited 3, made no run and left the
      tree unchanged.
    - The AVF boot-line pin `the_macos_vm_line_is_the_one_a_live_guest_booted` maps the
      2026-10-13 recorded line's tmpfs field to 16,867,328 by a literal, not a re-capture. A
      live AVF guest booted with the new token in A01's batch (6024f030); the full re-capture
      is owed (t13/55).
    - CI's `windows` job, and so `ci-gate`, failed at 368f0bfe, f4ef8487 and fd86b0df. Its
      "Windows test report" step pins the live-gated case counts in `.github/workflows/ci.yml`,
      and the HCS pin raised them from 8 to 9 (`native_windows_vm`) and from 15 to 16 in all.
      Every build and test step in that job passed. The author had not read CI's result at
      those heads before reporting them. 4ed38e4a moves the counts with the test and changes
      nothing else. The record's rev is this block's final commit, on top of the merge of main
      978490e5 and 4ed38e4a.
    - Reviews: two local rounds (the cap), each with a read-only Opus pre-check; #812's
      `/review` high on Fable at 368f0bfe (run 41960209581) and its one delta over
      368f0bfe..f4ef8487 (run 41969561184). No MAJOR in either PR round, and the review is
      closed at the cap.

*Close texts (2026-11-05, release-readiness/T13n — the referenced form, as T13m's block above:
the items below are indexed by `results/T13n.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/iroh-bump` from main 1624ec3b. The
items' fates are recorded in their own headers. This block records what shipped and the evidence.
future/0121 stays Open for its Part B, and future/0172 stays Open for `p9`. panoptest 0.6.0-dev
on odin, under fleet-lock, and on mac-dev, under its lock.)*

- **future/0121 — Part A: the path-open retry spin is cured by upstream iroh 1.4.1, and the vendor is gone**
  - **What shipped** (rr-iroh-bump, 2026-11-05): `iroh = "1.4.1"`, a caret floor, replaces the
    vendored, patched `=1.2.0`. `third_party/iroh`, its patch and the `[patch.crates-io]` entry
    are deleted. Upstream's n0-computer/iroh#4551 (in 1.4.0 and 1.4.1, not 1.3.0) is the same
    one-line dedup the vendor carried, `remote_state.rs:1086` in 1.4.1. The lock was diffed by
    edges, and every unforced flip was rebound (the bump commit's body lists them). Normative
    text: `invariants.md`, the iroh bullet, and `.claude/rules/mesh.md`.
  - **The pin, proved to discriminate** (`relay_outage_does_not_spin`, panoptest
    `discriminate-ignored`, odin, tree c588d248): splice S1 (`778d13b07daee287`: registry iroh
    1.2.0, no patch): discriminate `20261105-225741Z-3207751-000000` MET, 1 selected / 1
    failed (220 % of one core at `[relay-down 29]`); control `20261105-230054Z-3222809-000000`
    VIOLATED, 1 selected / 1 passed (registry 1.4.1). Since those runs the pin's file has changed
    twice, neither in code: its doc comment in eb5272df, and its `#[ignore]` reason string in
    997c5df4. Its assertions are the ones that ran.
  - **A mixed fleet interoperates** (`tools/iroh-interop`, panoptest `iroh-interop-matrix`,
    mac-dev under its lock, a clean checkout of a9a1f2da, the #816 delta fix): `20261106-010053Z-28067-000000` MET,
    `SUMMARY cells=16 passed=16 controls=4 controls_failed=4` (transcript beside the record).
    panoptest labels it WEAK evidence because the generic parser reads the exit code only, so the
    SUMMARY line and its 16 per-cell RESULT lines are the per-cell evidence.
    - A cell passes only with both 256 KiB stream echoes, all 20 datagrams and the expected
      selected path. The 1.2.0 side pins iroh 1.2.0 / noq 1.3.0 / iroh-relay 1.2.0 (main's
      lock), and the 1.4.1 side pins 1.4.1 / 1.4.0 / 1.4.1 (the branch's). Each role's reported
      versions are asserted per cell.
    - The relay-1.4.1 cells cover 1.2.0 seats through a 1.4.1 relay, relay-only and direct. That
      is the post-merge fsn1 rebuild the operator accepted (rr-iroh-bump-3).
    - A control shows that a dial to an endpoint id nobody holds TIMES OUT unconnected: it counts
      only exit CONNECT_TIMED_OUT (3). An immediate connect error (CONNECT_ERROR, 4) is an
      instrument fault, and a connect broken for any other reason fails that dialer's 8 cells.
    - The instrument cannot read a broken run as a pass. Four probes on scratch copies of the
      committed harness, one mutation each, all end in `INSTRUMENT:` and SIGKILL (137): a broken
      build, an expected version other than the one a build reports, a control whose dial exits
      other than the expected status, and no `timeout(1)`; run on a clean checkout of a9a1f2da
      (`transcripts/T13n/instrument-probes.txt`).
    - Earlier runs are informational only, because #816's two review rounds tightened the harness
      after them: `20261106-003939Z-77497-000000` (at 997c5df4), `20261106-000458Z-15478-000000`
      (at 58a4ec9d), `20261105-234621Z-69538-000000` and `20261105-234257Z-60038-000000`
      (uncommitted trees), and a plain-script run. Each transcript is beside the record. Every
      one passed 16/16 cells at 20/20 datagrams and 4/4 controls: 80 cells, none lost a datagram.
  - **Deviation:** "a selfhost seat has ridden a real relay outage quietly" is met on the
    vendored guard (the 0.27.2 soak; the same code), not yet on a 1.4.1 build. No seat runs one:
    the rollout is the operator's separate call. A spin on the first 1.4.1 seat reopens Part A.
  - **Part B is unchanged on 1.4.1:** `local_twin::a_live_relay_auth_swap_never_re_authenticates`
    and its two siblings pass on registry 1.4.1, so the rebind stays the cure.
- **future/0172 — iroh is visible to `cargo deny check advisories`: PARTLY MET, `p9` keeps the blind spot**
  - **What shipped:** iroh resolves from crates.io, so no path patch hides it.
  - **Proved with a fixture** (cargo-deny 0.19.8, a local advisory-db whose one advisory names
    every iroh version): `cargo deny check advisories` FAILS on this branch's lock and names
    iroh 1.4.1. It passes on main 1624ec3b's path-patched lock. Transcript:
    `results/transcripts/T13n/deny-fixture.txt`.
  - `p9` stays vendored and invisible to the lane: the note stays Open for it.

*Close texts (2026-11-09, release-readiness/T13p — the referenced form, as T13n's block above:
the item below is indexed by `results/T13p.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/rust-privacy-t13-66-67` from main
50acd12c, PR #832. The item's fate is recorded in its own header. This block records what
shipped and the evidence. panoptest 0.6.0-dev on mac-dev; the capture on odin under fleet-lock;
the Windows leg on mjolnir under its token.)*

- **owed/release-readiness/t13/66 — the mesh endpoint resolves names through the system's nameservers only**
  - **What shipped** (rr-rust-privacy, f38093b2): `IrohTransport::build_endpoint` hands iroh a
    resolver built with `DnsResolver::builder().with_system_defaults().disable_fallback()`. `bind`
    and `rebind` share that constructor, and so do proxd's supervisor and the agora's
    coordinator endpoint. iroh 1.4.1's default kept Cloudflare, Google and Quad9 behind the
    system's nameservers. Normative text: `invariants.md` and `.claude/rules/mesh.md`, the
    operator's sentence (rr-rust-privacy-3). A system resolver failure is now a resolution
    failure: relayed paths wait for DNS, direct paths are unaffected, proxd still starts.
  - **The pin, proved to discriminate** (`the_endpoint_resolver_has_no_public_fallback`, panoptest
    `discriminate-package`, `proxenos-ipc` with `mesh`, mac-dev, at b3b55b5e; `transport.rs` is
    byte-identical at this record's rev): splice S1 (`3ab42fa250d35c46`: `.disable_fallback()`
    removed): discriminate `20261109-230241Z-64707-000000` MET, 1 selected / 1 failed; splice S2
    (`e15451f6bdef807a`: the resolver not handed to the builder): discriminate
    `20261109-230244Z-64844-000000` MET, 1 selected / 1 failed; control
    `20261109-230231Z-64284-000000` VIOLATED, 1 selected / 1 passed. The pin reads the BUILT
    resolver through `Debug`, on every lane; it does not show that the system read yields a
    nameserver (the positive leg below).
  - **The capture** (odin, kernel 7.2.15, a rootless loopback-only namespace with the twelve
    public resolver addresses on `lo` and a system nameserver that does not answer; fix =
    b3b55b5e, control = b3b55b5e + splice S1, sha-checked on the box; transcript and scripts:
    `results/transcripts/T13p/`). Packets to public resolvers, fix against control:
    - the `proxenos-ipc` test binary, one 10-second lookup: nameserver's port closed, 0 against
      42; nameserver silent, 0 against 42; no nameserver listed, 0 against 84. The control's went
      to 1.1.1.1, 8.8.8.8 and 9.9.9.9 on ports 53 and 443. The fixed build still asked the system
      nameserver (14 packets), so the capture was measuring.
    - the real proxd (45 s, a relay named by hostname): no nameserver listed, 0 against 1606;
      nameserver's port closed, 0 against 0.
  - **Stated plainly:** for the real daemon, the old build sent lookups to public resolvers only
    when the system configuration listed no nameserver. With a nameserver that does not answer,
    the control's resolver had the public tier configured (its log lists it) but proxd's callers
    gave up each lookup before that tier was tried: no public packet in 45 s, nor in a 240-second
    run. The leak in that case is shown at the resolver, by the test binary's longer lookup. The
    fixed build sent none in any leg.
  - **The positive leg** (the ignored
    `the_endpoint_resolver_resolves_through_the_system_nameservers`, the fixed build on each
    host's own network, by hand): passed on mac-dev (macOS), odin (Linux) and mjolnir (Windows).
    With the fallback off a name resolves only if the system read yielded a nameserver.
  - **What an operator sees** when the system has no usable nameserver: DEBUG lines from
    `n0_dns_resolver::resolver` (`lookup failed … reason=no nameservers configured to query`)
    and a relay that never connects. Nothing at WARN is ours; none was added.
  - **Deviations:** no capture of the desktop app: it links no iroh resolver (`cargo tree -p
    proxenos-app --features desktop -i n0-dns-resolver` matches no package), so the filed
    Bounds were wrong and are corrected in the item (rr-rust-privacy-1). The real proxd ran with
    `--backend memory` (the keyring needs the session bus, which the namespace does not share)
    and `lan_discovery = false` (a loopback-only namespace has no multicast interface). No DNS
    change was made on any machine (rr-rust-privacy-2).
  - **The sweep** (`scripts/prose-grep.sh` for `dns_resolver`, `public resolver`, `public DNS`,
    `DNS fallback`, `DnsResolver`, `system nameservers`, `resolver fallback` over `crates/`,
    `docs/`, `ee/`, `app/src-tauri/src`, `.claude/rules`): the item's own Bounds and candidate
    fix (the desktop app, a desktop capture): corrected here. `owed/…/t13/02`'s mention of
    `DnsResolver::reset()`: true as written. Kernel-log `dns_resolver` lines in transcripts and
    gortyn/phase-5's ".mesh is not a DNS name": other subjects. Every other hit is this PR's.
  - **Merged is not deployed:** a seat or relay keeps the fallback until it runs a build that
    holds this change (the outside-distribution list's head sentence, rr-rust-privacy-8).

*Close texts (2026-11-09, release-readiness/T13q — the referenced form, as T13p's block above:
the item below is indexed by `results/T13q.jsonl`, registered in
`results/evidence-registry.json`. Branch `release-readiness/rust-privacy-t13-66-67` from main
50acd12c, PR #832. The item's fate is recorded in its own header. panoptest 0.6.0-dev on
mac-dev, suite `discriminate-ee`, on the review re-run's fix.)*

- **owed/release-readiness/t13/67 — entitlementd deletes a subscription row 180 days after its paid period ends, with one stated hold**
  - **What shipped** (rr-rust-privacy, 2fda287b, b3b55b5e, 07fd82f7, f5e6cac5 and the review re-run's fix): `store::retention`, one
    pure rule for both rails: a row is due at its period end plus 180 days (rr-rust-privacy-4).
    `serve` sweeps at start and daily; one `retention_sweep` log line with counts only.
    `secure_delete` on every pooled connection, and the write-ahead log emptied after each
    sweep and operator delete. `proxenos-entitlementd root delete <hash>`: lists, deletes with
    `--yes`, refuses a row that entitles without `--include-live` (rr-rust-privacy-5). No
    migration, no new dependency.
  - **The hold** (rr-rust-privacy-9, -14): the sweep keeps a due `app_store` row that is marked
    active and whose newest Apple-signed stamp is dated before its period end; it is counted at
    WARN and removed with `root delete`. A subscription the service knows to be running is
    therefore safe from a wrong host clock. The fold now stores a later period with the stamp
    when a renewal-status notice names one on an active row (rr-rust-privacy-16, -17), so on a
    row left active a stamp is never stored without the later period its event names. A notice
    that names no later period still stores its stamp alone: that is the billing-retry residual
    below.
  - **The pins, proved to discriminate** (panoptest `discriminate-ee`, mac-dev, on the review
    re-run's fix, `ee/` tree 5ba58f20; the runs ran on the staged tree, whose `ee/` is that
    commit's): control `20261110-001152Z-10362-000000` VIOLATED, 11 selected / 11 passed.
    Splices, each MET: E1 (`84aca807e522e571`: the pragma removed)
    `20261110-001155Z-10753-000000`, 2 / 2 failed; E2 (`755fbb1067fda24d`: the sweep's log
    truncation skipped) `20261110-001159Z-10885-000000`, 1 / 1; E3 (`364743be73e0c5e7`: the
    hold ignores the stamp) `20261110-001203Z-11077-000000`, 2 / 2; E4 (`51fba60658cd09e1`: the
    hold dropped) `20261110-001207Z-11305-000000`, 2 / 2; E5 (`d4b39815a9ed181b`: the deadline
    one second late) `20261110-001209Z-11479-000000`, 2 / 2; E6 (`df510b38bef15e2f`: the live
    refusal off) `20261110-001212Z-11629-000000`, 2 / 2; E7 (`69a70a733cc1ee86`: the
    status-change arm only touches) `20261110-001215Z-11804-000000`, 2 / 2; E8
    (`a8aa74ab9b491e42`: that arm revives an inactive row) `20261110-001219Z-11975-000000`,
    1 / 1; E9 (`6c41182bbdfc5714`: `root delete`'s truncation skipped)
    `20261110-001222Z-12189-000000`, 1 / 1; E10 (`aa2d5be8364fa6fb`: `comp remove`'s truncation
    skipped) `20261110-001225Z-12342-000000`, 1 / 1. The bytes pins read the database file and
    its `-wal` and find the markers before the delete. The binary-level `comp remove` test does
    not pin that truncation (SQLite empties the log when the command's last connection closes);
    the store-level test does, with the pool open.
  - **The suite's own proof** (rr-rust-privacy-11): `discriminate-ee` is new in this PR. Beside
    the control and the splices above, a filter that selects nothing reads
    `20261110-001155Z-10660-000000` INSTRUMENT ERROR (`zero_selected`).
  - **Residuals, accepted** (rr-rust-privacy-7, -14, -16): after a row is deleted a lapsed root
    answers `unknown_root`, a renewal notice that arrives before the phone presents the
    purchase is dropped, and old rebinds are no longer listed. A row whose `EXPIRED` never
    arrived is held until the operator deletes it. Under a host clock 180 days fast, a row in
    Apple's billing retry can be deleted once anything Apple signed at or after its period end
    is stored on it. A resumed subscription no Apple event has reported looks ended; a row
    judged by a stale stored period can go sooner than 180 days after the real end, never
    later. Dated comp grants have no hold.
  - **Three byzantion/phase-10 close claims are bounded by this item,** and that closed record
    is not edited: a lapsed row answers `403 subscription_inactive` only until the sweep deletes
    it, then `404 unknown_root`; once a refunded row is deleted, the stale-artifact guard for
    its transaction is Apple's first-bind answer, no longer the row's stamp; and a cancel
    (renewal-status) notice folds `touched` unless it names a later period than an active row
    holds, in which case it now folds `renewed`.
  - **Deviations:** no property test: the rule is one checked addition and one comparison,
    covered by its table at the boundaries, the overflow and the no-period-end rows. The fold
    changed, though the plan left it alone (rr-rust-privacy-16, from this PR's pre-check). Not
    pinned: the one `tokio::spawn` line in `serve`, and the checkpoint-error path. No backup of
    the database today (rr-rust-privacy-6); production's is owed t13/73. The gap a
    renewal-status notice leaves on an inactive row predates this PR and is owed t13/76.
  - **The sweep** (`scripts/prose-grep.sh` for `kept, not deleted`, `never deleted`, `not
    deleted`, `never pruned`, `hard-delete`, `dead row`, `keeps answering`, `prior row`,
    `retention`, `expired comp` over `ee/` and `docs/`): `store.rs`'s two comments and the
    item's own text: corrected here. Migration 0002's comment ("keeping the dead row"), the
    phase-10 PRD and `tests/entitlementd.rs`'s "the dead row keeps its history": history, true
    of a row inside its 180 days; a migration and a closed record are never edited. The
    release-readiness data inventory's backup and beta retention rows: corrected in this PR
    (rr-rust-privacy-12). ADR 0028 and the free-tier PRD's `retention` hits concern relay logs
    and the free registration row: other subjects.
  - **Merged is not deployed:** a host deletes nothing until it runs this build; its
    `retention_sweep` line at start shows it. Production: the future/0325 redeploy.

*Later (2026-12-21, PRs #991 and #1003): parts of this block no longer hold. `root delete <hash>` now
also deletes the `app_store` rows under other roots that hold the same Apple purchase, and
`--include-live` covers the named root's own rows only: another root's row that is still marked active
needs `--include-other-root-live` (owed t13/80, which also names the test that replaced splice E6's). A
renewal-status notice that names a later period, one still running when Apple signed the notice, can now
make a lapsed row active again. So splice E8's rule, and the third byzantion/phase-10 bound above, hold
for every other such notice only (owed t13/76). The runs stand as run, at their own heads.*

*Later (2026-12-22, PR #1011): that is narrower again. A renewal-status notice for an earlier period
than the row's now stores nothing, its signing time included, and one that names a later period already
over writes nothing on a row that is off (owed t13/195 and t13/196).*

*Close texts (2026-11-17, release-readiness/T13r — the referenced form, as T13q's block above:
the item below is indexed by `results/T13r.jsonl`, registered in
`results/evidence-registry.json` with its own `id_pattern`. Branch `feat/relay-inputs-one-rule`
from `release-readiness/beta-2` ba9707bd, beta-2 9fafe50d merged in (fca28490), PR #862. The
item's fate is recorded in its own header. panoptest 0.6.0-dev on mac-dev, suites
`discriminate`, `discriminate-package` (proxenos-app, desktop), `discriminate-spike` and
`discriminate-ios`.)*

- **owed/release-readiness/t9/49 — a relay entry's address, name and region pass one input rule at every door before a person sees them**
  - **What shipped** (0e2417a3, f0c473f5, 257218d8, 64c0c14c, 16fdae4b, 0dd2eb22, 92b76ea0,
    5ee19801; the review round's c45fa904, 1f237c5d, 84cb419e, d8a93fc2, ad57763d; the second
    cross-model round's c93375a5, a2637c29, 99a309cc; the third's b57e4828, 73ac0788; the fourth's
    0e505f42; the certified review's 5179f63b, 44c4669f; the delta review's 461e1606):
    `proxenos_mesh_cert::relay_set_input_errors`, one set rule every door calls. Each entry
    passes the input rule, `relay_entry_input_error`: the address must already be in the URL
    parser's canonical spelling (or that less a bare final `/`), so it is ASCII and its host is
    the form `canonical_endpoint_host` derives; that host must be a DNS name (lowercase letters,
    digits and hyphens in dot-separated labels, `xn--` labels included, no label starting or
    ending with a hyphen, at most 63 bytes a label and 253 in all) or a dotted-quad IPv4 address
    (rr-relay-host-profile-1, rr-relay-host-length-1, rr-relay-host-hyphen-1); the name, and a present region, must match the grant-id
    grammar. Across the set, names are unique and addresses are unique after parse
    (rr-relay-set-rule-1). A refusal names the entry by its position and the field; a duplicate
    names the position it repeats; a spelling refusal names the canonical spelling as the fix,
    shown exactly (rr-relay-suggestion-1); no refusal shows an invisible or non-ASCII character
    from the entry. Doors: mint (`validate_and_stamp_relays`, both builders), the phone's
    request decode (`CeremonyRequest.swift`, through the shim export
    `pxm_relay_set_input_error`, which refuses out-params that overlap; its own URL key and
    duplicate checks deleted; the operator
    approved the behaviour and the shown sentence, rr-relayinputs2-c6-approve-1,
    rr-relayinputs2-string-1, rr-relay-set-rule-1), the desktop app's composer (`ceremony.rs`,
    its private copies of the rider and of the uniqueness checks deleted; every byte the name,
    address and region fields hold (a browser text field drops line breaks, and shows what it
    keeps; read from the HTML standard, not run) reaches the rule unchanged, apart from a
    doubled `https://` prefix the address field drops (rr-relayinputs2-prefill-1), only an
    empty region reading as absent; its preview shows no rows for a set the rule refuses,
    keeping the last clean table's slot, and Compose sends only the draft its shown preview
    judged, never while a preview check is in flight, its fields held still while it saves) and
    the spike's
    `mesh-root compose-request`. Verification (`parse_relay_entries`) is unchanged: an
    already-signed entry keeps its meaning, now also as a property over entries signed outside
    the rule (1f237c5d). A grants-side table pins that the accepted host equals
    `canonical_endpoint_host`'s. The app's address field now starts with `https://`
    (rr-relayinputs2-prefill-1). The rider's amendment and the phone-mirror invariant land as
    approved (rr-relay-inputs-norm-1), reworded in the review round for the set rule, the host
    profile and the refusal's wording.
  - **The pins, proved to discriminate, final batch at 92b76ea0** (predictions frozen 2026-11-17
    12:03 PST before any run, `discriminate`/`-package`/`-spike` rows read row by row, the iOS
    rows by checker v5 once per target file with every flag, TOTAL DIFF=0 skipped-checks=0 both
    times; rr-verifier re-ran the 29 nextest arms, all equal): S1
    `20261117-200541Z-76123-000000` MET, 1 / 1; S2 `20261117-200607Z-82097-000000` MET, 1 / 1;
    S3 `20261117-200621Z-83461-000000` MET, 1 / 1; S4 `20261117-200637Z-84718-000000` MET, 1 /
    1; S5 `20261117-200657Z-86048-000000` MET, 1 / 1; S6 `20261117-200717Z-87299-000000` MET, 1
    / 1; S7 `20261117-200733Z-88368-000000` MET, 1 / 1; S8 `20261117-200752Z-89912-000000` MET,
    1 / 1; S9 `20261117-200810Z-91127-000000` MET, 1 / 1; S10 `20261117-200827Z-92374-000000`
    MET, 1 / 1; S11 `20261117-200847Z-94440-000000` MET, 1 / 1; S12
    `20261117-200908Z-96677-000000` MET, 2 / 2; S13 `20261117-200931Z-4218-000000` MET, 1 / 1;
    S14 `20261117-200936Z-4515-000000` MET, 1 / 1; S15 `20261117-200942Z-4993-000000` MET, 2 /
    2; S16 `20261117-200948Z-6964-000000` MET, 1 / 1; S17 `20261117-200954Z-9302-000000` MET, 1
    / 1; S18 `20261117-200955Z-10207-000000` MET, 1 / 1; S19 `20261117-200957Z-10780-000000`
    MET, 1 / 1; control `20261117-200958Z-11617-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201021Z-21244-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201022Z-21600-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201023Z-21964-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201024Z-22329-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201027Z-23291-000000` VIOLATED, 2 / 2 passed; control
    `20261117-201034Z-25918-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201035Z-26262-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201036Z-26610-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201037Z-27119-000000` VIOLATED, 1 / 1 passed. Phone (`discriminate-ios`): P1
    `20261117-201038Z-27457-000000` MET, 1 / 1 failed, 6 issues; P2
    `20261117-201136Z-45291-000000` MET, 1 / 1 failed, 5 issues; P3
    `20261117-201218Z-57267-000000` MET, 1 / 1 failed, 1 issue; P4
    `20261117-201300Z-69450-000000` MET, 1 / 1 failed, 6 issues; P5
    `20261117-201342Z-81859-000000` VIOLATED, 1 / 1 passed; P6 `20261117-201418Z-88119-000000`
    MET, 1 / 1 failed, 6 issues; P7 `20261117-201500Z-99841-000000` MET, 1 / 1 failed, 6 issues;
    control `20261117-201541Z-12860-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201623Z-25536-000000` VIOLATED, 1 / 1 passed; control
    `20261117-201703Z-36666-000000` VIOLATED, 1 / 1 passed. P5 (the shown position as the entry
    count) was the declared survivor (rr-relayinputs2-batch-1).
  - **P5 closed, at 5ee19801** (a test per door with the refused entry FIRST; predictions frozen
    12:31 PST; the 26 kept patches re-checked to apply there with equal edit lines): L1
    `20261117-204203Z-50430-000000` MET, 1 / 1; L2 `20261117-204256Z-71433-000000` MET, 1 / 1;
    L3 `20261117-204326Z-86207-000000` MET, 1 / 1; control `20261117-204332Z-88299-000000`
    VIOLATED, 1 / 1 passed; control `20261117-204356Z-96725-000000` VIOLATED, 1 / 1 passed;
    control `20261117-204404Z-2625-000000` VIOLATED, 1 / 1 passed. Phone: P5
    `20261117-204406Z-4046-000000` MET, 1 / 1 failed, 1 issue; control
    `20261117-204501Z-23968-000000` VIOLATED, 1 / 1 passed; checker v5 TOTAL rows=2 ok=2 DIFF=0
    skipped-checks=0.
  - **The review round, proved to discriminate** (the PR's certified review and its cross-model
    round; triage rr-862-triage-1; each batch's predictions and patch sums frozen before its
    commit, the runs at that commit, read by checker v6.3; nextest rows in the shared class, the
    phone's in the quiet class). Batch A at c45fa904 (the spike: m15 and m34 report a pre-rule
    entry as an identity failure, `--relay` names its position): A1
    `20261118-000850Z-97956-000000` MET, 1 / 1; A2 `20261118-000931Z-10222-000000` MET, 1 / 1;
    A3 `20261118-000936Z-11186-000000` MET, 1 / 1; A4 `20261118-000940Z-12657-000000` MET, 1 /
    1; A5 `20261118-000944Z-14431-000000` MET, 1 / 1; A6 `20261118-000948Z-16574-000000` MET, 1
    / 1; A7 `20261118-000950Z-17379-000000` VIOLATED, 1 / 1 passed; control
    `20261118-000951Z-18267-000000` VIOLATED, 1 / 1 passed; control
    `20261118-000953Z-19116-000000` VIOLATED, 1 / 1 passed; control
    `20261118-000954Z-19631-000000` VIOLATED, 1 / 1 passed. A7 (the flag loop counts from 0) is
    the declared survivor: `parse_compose_args` reaches the position only through a process
    exit. A1 and A2 failed one line above their frozen first_issue (`src/m15.rs:404` and
    `src/m34.rs:598` for `:405` and `:599`): the prediction named the unspliced line, recorded
    as a prediction error (the arbiter re-applied both patches); the six m15/m34 rows'
    path-qualified filters are a form the checker does not read, its stated limit. Batch B at
    1f237c5d (verify keeps entries signed outside the rule, as a property): B1
    `20261118-001829Z-54505-000000` MET, 1 / 1; B2 `20261118-002158Z-72898-000000` MET, 1 / 1;
    B3 `20261118-002212Z-74238-000000` MET, 1 / 1; control `20261118-002223Z-75059-000000`
    VIOLATED, 1 / 1 passed. B1's record line was rebuilt from its run folder (the runner had
    stopped on proptest's seed file, which is kept); the checker asks a panicking row for
    first_issue where the frozen rows named fail_text (`format_freeze_proptest.rs:464`, the
    assertion; the panic is at `:364`, the macro), an instrument field mismatch, both lines
    recorded. Batch C at 84cb419e (the set rule, the host profile, the suggestion shown exactly,
    the app and the spike): C1 `20261118-004337Z-28791-000000` MET, 1 / 1; C2
    `20261118-004404Z-38987-000000` MET, 1 / 1; C3 `20261118-004423Z-40283-000000` MET, 1 / 1;
    C4 `20261118-004439Z-41550-000000` MET, 1 / 1; C5 `20261118-004455Z-43005-000000` MET, 1 /
    1; C6 `20261118-004516Z-45455-000000` MET, 1 / 1; C7 `20261118-004537Z-51691-000000` MET, 1
    / 1; C8 `20261118-004554Z-58014-000000` MET, 1 / 1; C9 `20261118-004612Z-61274-000000`
    VIOLATED, 1 / 1 passed; C10 `20261118-004627Z-62142-000000` MET, 1 / 1; C11
    `20261118-004812Z-68778-000000` MET, 1 / 1; control `20261118-004819Z-69494-000000`
    VIOLATED, 1 / 1 passed; control `20261118-004833Z-71287-000000` VIOLATED, 1 / 1 passed;
    control `20261118-004834Z-71629-000000` VIOLATED, 1 / 1 passed; control
    `20261118-004835Z-71869-000000` VIOLATED, 1 / 1 passed; control
    `20261118-004835Z-72113-000000` VIOLATED, 1 / 1 passed; control
    `20261118-004839Z-73547-000000` VIOLATED, 1 / 1 passed; checker 17 of 17 OK. C9 (the
    suggestion formatted with `{:?}`) is an equivalent splice: after the host check the
    canonical spelling is printable ASCII with no quote and no backslash, so Debug prints
    exactly what Display does inside plain quotes. Batch D at d8a93fc2 (the phone: the decode,
    the Swift wrapper, the shim): D1 `20261118-005606Z-74267-000000` MET, 1 / 1 failed, 3
    issues; D2 `20261118-005654Z-3444-000000` MET, 1 / 1 failed, 1 issue; D3
    `20261118-005728Z-22854-000000` MET, 1 / 1 failed, 1 issue; control
    `20261118-005945Z-67975-000000` VIOLATED, 1 / 1 passed; control
    `20261118-010020Z-70290-000000` VIOLATED, 1 / 1 passed; control
    `20261118-010053Z-76228-000000` VIOLATED, 1 / 1 passed; D4 `20261118-005803Z-43067-000000`
    MET, 1 / 1 failed, 2 issues; D6 `20261118-005910Z-65802-000000` MET, 1 / 1 failed, 6 issues;
    D5 `20261118-005837Z-62985-000000` MET, 1 / 1 failed, 3 issues; checker per target file with
    every flag, DIFF 0, skipped-checks 0. Where the pins now run: the spike door's
    (`mesh-root`'s own test module, S16 to S19, L3, A5 to A7, C11) in the gate's and CI's spike
    pins step, which gained `--bin mesh-root` (f7576a8d, rr-862-spike-pins-1, owed t9/60);
    before it, no gate ran them.
  - **The second cross-model round, proved to discriminate** (triage
    rr-862-codex-delta2-triage-1; each batch's predictions and patch sums frozen before its
    commit, the runs at that commit, read by checker v6.3). Batch G at c93375a5 (the app keeps
    typed bytes; a refused set previews no rows; `discriminate-package`): G1
    `20261118-022740Z-60755-000000` MET, 1 / 1; G2 `20261118-022756Z-63742-000000` MET, 1 / 1;
    G3 `20261118-022801Z-64698-000000` MET, 1 / 1; control `20261118-022805Z-65766-000000`
    VIOLATED, 1 / 1 passed; control `20261118-022808Z-66554-000000` VIOLATED, 1 / 1 passed;
    checker 5 of 5 OK. Batch H at a2637c29 (the shim refuses overlapping out-params; the phone
    test calls the export with one slot as position and length, `discriminate-ios`): H1
    `20261118-022809Z-67178-000000` MET, 1 / 1 failed, 3 issues; H2
    `20261118-022857Z-72802-000000` MET, 1 / 1 failed, 3 issues; control
    `20261118-022934Z-79667-000000` VIOLATED, 1 / 1 passed; checker with every flag, DIFF 0,
    skipped-checks 0. Beside it, the shim's own test under the same two splices, then a plain
    cargo run (the control passes, H1 and H2 each fail at `src/lib.rs:2532`, as frozen), since
    superseded by panoptest runs through `discriminate-shim` (the certified review's bullet
    below). One run of the new phone test on the unspliced tree
    (`20261118-021621Z-61763-000000`, passed) came before the freeze. Batch I at 99a309cc (the
    host's DNS lengths and hyphen placement, `discriminate`): I1
    `20261118-023714Z-65325-000000` MET, 1 / 1; I2 `20261118-023742Z-68582-000000` MET, 1 / 1;
    I3 `20261118-023756Z-72284-000000` MET, 1 / 1; I4 `20261118-023811Z-73196-000000` MET, 1 /
    1; I5 `20261118-023827Z-73898-000000` MET, 1 / 1; I6 `20261118-023842Z-74573-000000` MET, 1
    / 1; control `20261118-023859Z-75320-000000` VIOLATED, 1 / 1 passed; checker 7 of 7 OK;
    phone control (the updated host reason in `theSetRuleIsMints`), one plain
    `discriminate-ios` run (rr-862-batches-ghi-1: the batch runner stopped before running it,
    `KeyError` on a control with no splice on its test, kept as `batch-console-ios.log`)
    `20261118-024109Z-85927-000000` VIOLATED, 1 / 1 passed, 0 issues.
  - **The third cross-model round, proved to discriminate** (triage
    rr-862-codex-delta3-triage-1). J1 at b57e4828 (Compose sends only the draft its shown
    preview judged, `composeReady` in `relayModel.ts`). Its proof is the panoptest run in the
    certified review's bullet below (M-J1). At b57e4828 a frozen vitest check stood in, before
    any suite could select a vitest pin (control 28 / 28 passed; J1 2 / 28 failed, at
    `tests/relayModel.test.ts:268` and `:279`, as frozen; raw outputs kept with the batch): a
    pre-suite check, not a panoptest proof. The pane's wiring to the predicate (the hidden slot, the
    "checking the changes" title, the send) is read, not tested: the app has no component
    harness. 73ac0788 changes text only (the shim's contract), so it has no splice.
  - **The fourth cross-model round, proved to discriminate** (triage
    rr-862-codex-delta4-triage-1). Its three findings had one cause, the compose dialog not
    knowing a check was in flight: undoing an edit during a pending check re-enabled Compose
    (this PR's own gap, from b57e4828); the earlier reply's members, epoch and fingerprint stayed
    visible during a newer check; and a failed reply's error stayed up during the retry, under the
    wrong title (both since #65). K1 at 0e505f42: Compose is off while any preview request is in
    flight (`composeReady`'s `inFlight`), only the latest request's reply is shown, and every value
    drawn from an earlier reply is hidden during a newer check, its slot kept. Its proof is the
    panoptest run in the certified review's bullet below (M-K1); at 0e505f42 a frozen vitest
    check stood in (control 29 / 29 passed; K1 1 / 29 failed, at `tests/relayModel.test.ts:285`,
    as frozen): a pre-suite check, not a panoptest proof. The pane's wiring (the
    two sequence states, which lines take the hidden class, the title, the click guard) is read,
    not tested, as for J1. The fifth round is the last outside round (rr-862-stop-rule-1); after
    it, only findings that can change what is composed or signed are fixed, and the certified
    review runs once the outside rounds end (rr-862-review-timing-1).
  - **The fifth cross-model round, the last** (read-only Codex over 0e505f42 and 77512f01,
    last-message 55679cf5, kept outside the tree; triage
    rr-862-codex-delta5-triage-1): BLOCK, with three findings Codex itself labelled display-only,
    the arbiter's read holding each label. The reviewer reported no path that sends relay rows
    other than the snapshot the shown preview checked, and said it did not exercise native focus
    and tooltip rendering, live reply timing, or emitted files. Under rr-862-stop-rule-1 none is fixed: each is a stated
    limit under "Not closed" and in owed t9/69, left to the certified review.
  - **The certified review, proved to discriminate** (`/review delta high opus` over
    bb63a24..0de31f6, coverage certified; triage rr-862-certified-review-triage-1). It found no
    code bug that changes what is composed or signed. 5179f63b: the compose dialog's fields and
    LAN-only box are disabled while a save runs, so an edit during a save can no longer put its
    "Wrote …" line beside rows it does not hold (since #65; closing and reopening mid-save still
    can: owed t9/69); and a refused set keeps the preview's slot (`previewSlot`: the last clean
    table, hidden, shares one grid cell with the refusal sentence, so nothing below moves; from
    c93375a5). 44c4669f registers two panoptest suites, `discriminate-vitest` (the frontend's
    tests) and `discriminate-shim` (the shim crate's own tests), each proved to fire on its own
    table first (`discriminate-vitest-table` `20261118-052607Z-99159-000000` MET, 20 rows;
    `discriminate-shim-table` `20261118-052608Z-99642-000000` MET, 11 rows), both run in CI's
    agent-hooks job. Through them, at 44c4669f, each splice re-cut there and frozen before any run,
    the arbiter re-applying each: M-J1 `20261118-053027Z-4517-000000` MET, 2 / 6 failed; M-K1
    `20261118-053027Z-4579-000000` MET, 1 / 6 failed; M-P1 (the refused slot collapsing)
    `20261118-053028Z-4638-000000` MET, 1 / 3 failed; control `20261118-053029Z-4698-000000`
    VIOLATED, 6 / 6 passed; control `20261118-053029Z-4765-000000` VIOLATED, 3 / 3 passed; M-H1
    `20261118-053030Z-4812-000000` MET, 1 / 1 failed; M-H2 `20261118-053031Z-4890-000000` MET,
    1 / 1 failed; control `20261118-053032Z-4938-000000` VIOLATED, 1 / 1 passed; every count,
    failing test and line as frozen. The suites use panoptest's generic parser, as
    `discriminate-doc` does: panoptest records each verdict and run id, and the counts are each
    run's own `selected N, failed M` line, kept in its run folder. The pane's wiring (the
    disabled fields, the slot's render) is read, not tested. The delta review (`/review delta
    medium opus` over 0de31f6..bb5922c, the PR's last review round; triage
    rr-862-delta-review-triage-1) found the frontend suite could run a fetched test runner and
    could read MET on a failing lifecycle hook. 461e1606 fixed both: it runs only the
    lockfile-pinned local vitest (`bunx --no-install`), and refuses a test file whose own text
    declares a hook (a hook in an imported module, or in a setup file the runner's config names,
    is not seen; the app's config names none). The runs above were shown unaffected (each used the
    pinned vitest 5.0.2 from the app's tree, fetched nothing, and failed at its frozen line in a
    file with no hook) and stand. The tables were re-run at 461e1606
    (`discriminate-vitest-table` `20261118-061729Z-7141-000000` MET, 23 rows;
    `discriminate-shim-table` `20261118-061733Z-7977-000000` MET, 11 rows), and the three
    frontend arms through the fixed suite there, frozen first, the same patches: M-J1
    `20261118-061910Z-10818-000000` MET, 2 / 6 failed; M-K1 `20261118-061911Z-10905-000000` MET,
    1 / 6 failed; M-P1 `20261118-061911Z-10963-000000` MET, 1 / 3 failed; control
    `20261118-061912Z-11009-000000` VIOLATED, 6 / 6 passed; control
    `20261118-061913Z-11083-000000` VIOLATED, 3 / 3 passed; every count, failing test and line as
    frozen.
  - **Measured, not assumed** the parser's behaviour on the spike's look-alike and invisible
    characters (a table through the mint path before any code); the two installed snapshots
    readable without ssh, each carrying one relay that passes (rr-relay-inputs-stepr-1); the
    beta ring's snapshot was not read, its runbook compose line standing in.
  - **Not closed** ASCII look-alikes (`fsnl` for `fsn1`, `rn` for `m`) pass: no character rule
    closes them, and the approval screen's reader remains the control. A list of allowed relay
    domains was not adopted. The spike composer, an operator-run reference tool, names the
    position of a malformed `--relay` value but not of a missing one, and it exits on a
    non-UTF-8 argument; both refuse before anything is written (a stated limit). Its `--relay`
    value splits at the first `|`, as its usage text says. On the phone, a relay row missing a
    key, or with a wrongly typed one, is refused by Swift's decoder without its position (owed
    t9/65). The shim's out-param overlap refusal compares addresses only: a native caller that
    reaches one object at two addresses (mapped twice) is not detected, a stated limit of the
    export's contract (73ac0788); the phone passes three independent locals. An idle compose
    dialog's preview is not refreshed, so its installed epoch can lag the daemon's; Compose re-reads
    a fresh baseline, and the phone's diff is the gate (since #65). Three display-only limits from
    the fifth round, left to the certified review, each present at `release-readiness/beta-2`
    (9fafe50d) from #65 (the third's title condition was rewritten by b57e4828 and 0e505f42,
    which kept the behaviour): a dialog closed and reopened
    while a save is still running can show that earlier save's "Wrote …" line or error, though the
    file holds the rows that save checked; a field still being typed in can differ from the shown
    diff, because a field updates the draft on `change` (the click still sends exactly the snapshot
    it checked); and before the first preview reply, the disabled button's title says to fix
    validation errors while the dialog says "Loading the baseline…". Owed t9/69 holds these three
    and the idle dialog's epoch lag.
  - **The sweep** (`scripts/prose-grep.sh` for `relay_url_canonical`, `canonical-form`,
    `canonical form`, `mint rules`, `what mint enforces`, `as mint enforces`, `mirrors mint`,
    `mint-time validation` over `crates/ docs/ app/ ios/ spikes/`): the relay error docs in
    mesh-cert (`InvalidRelayEntry`) and the shim (`PXM_ERR_INVALID_RELAY_ENTRY`, both the Rust
    and C header) listed the old rules: corrected. `RelayEntry::url`'s doc was corrected with
    the rule. The closed byzantion/phase-3, phase-5 and phase-6 texts that say the phone or the
    app mirrors mint are history; phase-5's rider carries the amendment. `canonical form` hits
    elsewhere concern other formats. The review round's sweep (the terms above, plus
    `relay_entry_input_error`, `pxm_relay_entry_input_error`, `relayEntryInputError`,
    `normalizedURL`, `NORMALIZED URLs`, `never echoes`, `never repeats`, `duplicate name`,
    `duplicate URL`): corrected are `sign_snapshot_with_relays`'s and `RelayEntry`'s docs
    (84cb419e), the shim's marshaling comment at its snapshot export (d8a93fc2), the phone
    suite's and the spike's `check_relays` doc comments (no refusal shows an invisible or
    non-ASCII character, rather than "never echoes"), this item's own "What shipped" (the
    function, the wording), t9/49's Fixed line, and the phone-mirror invariant's "NORMALIZED
    URLs" (P2, reworded). The byzantion/phase-6 as-built that keeps `relay_url_canonical`
    "textually in lockstep" and cites the invariants' "NORMALIZED URLs" gains an amendment note
    after it; its other "mirrors mint" lines, and phase-5's `Relay.normalizedURL()` and
    "decode-is-validation mirrors mint" lines, are history under the amendment notes: the
    rider's, the phase-6 as-built's, and the phase-5 as-built's added by the certified review's
    docs (the one that retires `Relay.normalizedURL()`).
    rr-relayinputs2-string-1's ledger paraphrase ("never repeats the entry's text") stands
    unedited, superseded by rr-relay-suggestion-1's row. `relay_entry_input_error` remains the
    per-entry rule the set rule applies, so its other hits (the grants parity table, `grant.rs`,
    `relay_url_canonical`'s doc, the tests) are accurate. The phone test
    `refusalNeverEchoesTheEntry` keeps its name: each of its rows holds a look-alike or
    invisible character, which no refusal shows. `duplicate name` elsewhere concerns other
    lists; the T13r evidence transcripts are records. The second round's sweep (`dot-separated
    labels`, `LDH`, `whitespace-only`, `trims`, `trimmed`, `normaliz`, `out_position`,
    `out-params`): corrected are `relay_entry_input_error`'s doc (99a309cc), the shim's export
    doc and header (a2637c29), the app's `normalize` doc and the `region` field's doc and
    binding (c93375a5), this item's "What shipped", the rider's amendment (P1) and the
    phone-mirror invariant (P2); rr-relay-host-profile-1's ledger paraphrase stands unedited,
    its limits added by rr-relay-host-length-1's and rr-relay-host-hyphen-1's rows. The third
    round's sweep (`typed byte`, `as typed`, `out-params`): the one overclaim, this item's
    "every typed byte reaches the rule as typed", now names the address field's doubled-prefix
    drop; c93375a5's commit message, which says the same, is history.

*Close texts (2026-11-17, release-readiness/T9c — the referenced form, as T13q's block above:
the item below is indexed by `results/T9c.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T9c/evidence/verdicts.jsonl`. Branch `fix/review-checker-full-index` from
main 1b6d51ec, PR #861; the code head is 03c3e9b5 (the fix 10a77610 and #861's first review
round). A later commit, b27608e3, changes only comments in `report.py` and `test_report.py`,
checked by comparing both files' syntax trees and by the suite at Ran 92 OK; the batch at
03c3e9b5 stands for it. The record's rev, named in the record, is the CI-accepted head that
carries this block. The item's fate is recorded in its own header. panoptest 0.6.0-dev on mac-dev,
suite `report-step-table` (expect pass), so a splice reads VIOLATED and the control MET, the
reverse of the `discriminate` suites; panoptest's own exit is 2 and 0, the suite's (`tool_exit`) 1
and 0. WEAK BY CONSTRUCTION: the generic parser stores no counts, so each run's "Ran N" and
failing tests are read from its raw stderr, in `results/transcripts/T9c/splices/BATCH.md`.
Predictions were frozen twice, by the builder and by a fresh blind subagent, and recorded by a
separate verifier session before the first run; both copies are in
`results/transcripts/T9c/predictions/`. Splices were authored by the building session.)*

- **owed/release-readiness/t9/52 — the PR review's coverage check credits a changed file whatever git's hash width at the write and at the check**
  - **What shipped** (10a77610, 03c3e9b5): `tools/review/report.py`'s `pinned_parts` diffs with
    `--full-index`, so the per-file diffs written before the session and those recomputed for
    credit after it are byte-identical whatever the repository's object count. A log-only
    diagnostic, numbers only, printed to stderr right after the credit step (so a raise on the
    posting path keeps it) and never in a posted comment: for a file no channel credited whose
    per-file diff had a Read, `part NNNN-K: first mismatching line N` for each Read part not
    covered, and `file NNNN: K of P parts never Read` for its never-Read parts; and on every run
    `N Reads of .review-diffs seen (D of P parts), M files credited by them`, where D counts the
    parts whose Reads returned lines and M the files the per-file channel credited. Fork and
    sub-session crediting, the `moved`/`cd` tracking, the header channel and the workflow file
    are unchanged.
  - **The pins, proved to discriminate** (`report-step-table`, mac-dev, head 03c3e9b5): control
    `20261117-100416Z-43922-000000` MET, Ran 92, OK. Splices, each VIOLATED with Ran 92 and no
    error: S1 (`851d11a0`: `--full-index` dropped) `20261117-100419Z-44393-000000`, 2 failed
    (the width test and `test_big_diffs_split_into_whole_line_parts`); S2 (`3249f825`: the part
    line carries the path) `20261117-100422Z-44845-000000`, 1 failed (the diagnostic test); S3
    (`bd37c4fd`: main does not print the notes) `20261117-100425Z-45288-000000`, 1 failed (the
    summary-line test); S4 (`b2efdea0`: the per-file credits never join the credited set)
    `20261117-100428Z-45741-000000`, 6 failed, named in BATCH.md; S5 (`c554f89e`: the notes
    appended to the status comment) `20261117-100431Z-46234-000000`, 1 failed (the summary-line
    test); S8 (`011bd195`: the notes printed after the posting path)
    `20261117-100440Z-47584-000000`, 1 failed (the summary-line test's raise case); S9
    (`6d646437`: never-Read parts listed one by one) `20261117-100443Z-48040-000000`, 2 failed
    (the diagnostic and summary-line tests); S10 (`847641bd`: a Read that returned nothing counted
    as a part reached) `20261117-100446Z-48515-000000`, 1 failed (the summary-line test). Every
    failing set equals both frozen copies. An earlier batch on 10a77610's code (S6 and S7 at
    d1360be2, the same `tools/`) gave the same failing sets for S1 and S3 to S7 and one more for
    S2; it is superseded by this one (BATCH.md).
  - **A file never Read, or Read only in part, stays uncredited, proved:** S6 (`eede3951`: a short
    Read covers) `20261117-100434Z-46679-000000`, 1 failed: this PR's width-test assertion; the
    pre-existing `test_a_partial_cover_credits_nothing` passes under it (its partial Read
    mismatches inside the returned range). S7 (`e03e1a8f`: a never-Read part covers)
    `20261117-100437Z-47129-000000`, 10 failed, named in BATCH.md.
  - **The replay of #859's two uncertified delta runs** (43989830766 and 44002451472; in
    `results/transcripts/T9c/replay/`: credited paths, counts, line numbers and the rewritten
    `index` lines' hashes, no session text): their logged messages, through
    the fixed checker, credit 0 files of 24 and 0 of 26: the Reads hold 7-wide `index` lines and
    the fix recomputes full ones, so the fix cannot retro-certify those runs. A SYNTHESIZED copy,
    in which only each Read part's `index` line is rewritten to its full hashes (4 and 5 lines,
    nothing else), credits 3 and 4 files through the fixed checker and 0 and 0 through the
    unfixed one. The two message files are the review sessions' transcripts: they are NOT in the
    tree, are kept only on mac-dev, and will be deleted before the public flip, so their cited
    hashes cannot be re-checked from the repository. The width and byte figures the item states
    are reproduced in `results/transcripts/T9c/provenance.md`.
  - **Not established:** what changed the width on the runner (a fetch of main after the write
    step shows the mechanism in simulation; the run kept no artifact), and how many files those
    sessions read (the console log holds their first 18 messages only).
  - **Not yet proved live:** #859's certified `/review` delta, the first live proof, has not run;
    it runs after this merges.
  - **Deviations:** the summary line is not the item's text "N Reads of .review-diffs seen, M
    files credited": it gained "by them" (M counts only the per-file channel; the arbiter's
    wording) and "(D of P parts)" (how much was read; #861's first review), and never-Read parts
    are counted in one line per file instead of listed (the same review). The diagnostic fires
    for a file with any Read part that no channel credited, #859's own case included.

*Close texts (2026-11-17, release-readiness/T13s — the referenced form, as T9c's block above:
the items below are indexed by `results/T13s.jsonl`, registered in
`results/evidence-registry.json`, and their cited runs' verdicts are
`results/transcripts/T13s/evidence/verdicts.jsonl`. Branch `fix/owed-verify-1117` from main
024850cb. The owed triage of 2026-11-17 flagged each item as looking fixed; this record re-reads
each fix at main and proves its pins there. Every code fix was already on main at 024850cb, the
head every splice ran at (t13/11's 11-G, 11-H and 11-I ran at c8bb1532, this branch's
head after #865's delta review, whose Rust is main's; its round 4 ran at 7cc3d2ea, which
changes only `session_seal_table.rs`, so its production Rust is main's), except t13/99's (`21165f7b`, `7dd34bf3` and `5ff63cf7`, on this
branch), whose `ci-gate-table` rows were proved at the commit that adds them (`5ff63cf7`; round
1's, superseded, at `7dd34bf3`), in a clean detached tree at that commit. The
record's rev, named in the record, is the CI-accepted head that carries this block, and each
item's fate is in its own header. panoptest 0.6.0-dev on mac-dev, in a clean detached tree at
024850cb (t13/99's splices: at the commit that adds the rows they test; t13/11's 11-G, 11-H and 11-I: at c8bb1532; its round 4: at 7cc3d2ea), under `macdev-lock-v2.sh --class shared` (11-G, 11-H, 11-I and round 4: `--class quiet`); t11/07's Linux-only pin on odin, in a tree
staged with no `.git` (its entry states that tree's shape and the tree check). Nextest rows
(`discriminate-package`): a splice reads MET and the control VIOLATED, checked by
`proof_table_check.py` v6.3 against predictions frozen before the first run: DIFF=0 on every
mac-dev table (t13/11's round 4 on its whole table only: the per-target check was not run,
because the table builder takes one control per package and that batch has two tests, so the
spliced files were compared by hash instead); the odin table reads DIFF=3, all on the `context.git` fields a tree with no `.git`
cannot carry, so its rows are read row by row. Rows of `evidence-self-test` and
`ci-gate-table` (generic parser, expect pass: a splice reads VIOLATED and the control MET) are read
from their raw logs, which the checker does not read. The batch, its predictions, tables, checker
outputs and runner, and a first attempt that read instrument_error on every nextest arm before any
build (a relative `--root`), are in `results/transcripts/T13s/`. Splices were authored by the
building session.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
`an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor` with it: only a
container's cgroup could lack an address to stop it by. The near case, a stop that is
not confirmed, is
`an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_close`. The recorded
runs stand.*

- **owed/release-readiness/t13/03 — a dead client's sync exec is stopped and its session closes**
  - **What shipped** (PR #699: 47ea9c0d, f3f63eb6; merged 13436cb0): as T13c's close text above
    states, with its deviations and residuals.
  - **The pins, proved to discriminate** at 024850cb: splice 03-B (`c91332d877578476`: the EOF arm
    of `await_watching_client` awaits the exec unwatched) discriminate
    `20261118-001759Z-47947-000000` MET, 1 selected / 1 failed
    (`sandbox::a_client_gone_mid_exec_stops_it_and_closes_the_session`, at `sandbox.rs:1512`),
    and `20261118-001807Z-49841-000000` MET, 1 / 1
    (`recipe_dispatch::a_client_gone_during_the_setup_command_stops_it_and_closes_the_session`, at
    `recipe_dispatch.rs:716`). Both are the stop's 5 s wait, so each was re-run in the quiet class:
    `20261118-002139Z-72210-000000` and `20261118-002150Z-72568-000000`, the same. Control
    `20261118-001529Z-16753-000000` VIOLATED, 5 selected / 5 passed.
- **owed/release-readiness/t13/11 — an async launch mints nothing after its session closed**
  - **What shipped** (PR #778: 2de60827 and the commits after it; merged 0d3a7218): as the item's
    Shipped section states. The close seals the session before its snapshot, every mint path
    refuses a sealed session under the same lock, and the teardown fires a running async job's stop.
  - **The pins, proved to discriminate** at 024850cb: splice 11-A (`282b63a5a1a2dfc7`: the close no
    longer seals) discriminate `20261118-001815Z-51980-000000` MET, 1 / 1
    (`recipe_dispatch::an_async_launch_mints_nothing_after_its_client_is_gone`, at
    `recipe_dispatch.rs:1020`: the parked mint lands), and `20261118-001822Z-53638-000000` MET, 1 / 1
    (`session_seal_table::a_sealed_session_mints_nothing_on_any_path`, at
    `session_seal_table.rs:217`); splice 11-B (`6a17b87f63394c09`: `issue` without its seal check)
    `20261118-001825Z-53838-000000` MET, 1 / 1 (the window test, at `recipe_dispatch.rs:1020`).
    Controls `20261118-001529Z-16753-000000` (5 / 5) and `20261118-001649Z-32809-000000` (3 / 3)
    VIOLATED.
  - **The other mint paths and the job registry's stop, proved in #865's review round** at 024850cb: splice 11-C
    (`7f911ec46c1c521d`: `issue_from_template` without its seal check)
    `20261118-022506Z-34782-000000` MET, 1 / 1, and 11-D (`fca7d19b347094a9`: `attenuate` without
    its seal check) `20261118-022508Z-34926-000000` MET, 1 / 1, both on the seal table at
    `session_seal_table.rs:217` (row 6, IssueFromTemplate, and row 10, Attenuate: "refused
    NotAuthorized, got Ok(())"); splice 11-E (`05820ea3be94797f`: `JobRegistry::drop_session` fires no stop)
    `20261118-022510Z-35105-000000` MET, 1 / 1 (`jobs::tests::drop_session_stops_only_its_running_jobs`,
    at `jobs.rs:405`). Controls `20261118-022456Z-34286-000000` (the table) and
    `20261118-022459Z-34470-000000` (the jobs test) VIOLATED, 1 / 1 each.
  - **The teardown's call, proved in #865's delta review** at 024850cb: splice 11-F
    (`cf21949984a88e36`: the session teardown no longer calls `drop_session`,
    `dispatch/mod.rs:388`) `20261118-031901Z-85897-000000` MET, 1 / 1
    (`recipe_dispatch::an_async_launch_setup_command_stops_when_its_client_is_gone`, at
    `recipe_dispatch.rs:1068`, "the setup command's stop fired": its 5 s wait, so re-run in the quiet
    class, `20261118-031909Z-86345-000000`, the same). Control `20261118-031857Z-85656-000000`
    VIOLATED, 1 / 1.
  - **The seal's hold, proved in part after #865's delta review** at c8bb1532 (no Rust changed
    from 024850cb), in the quiet class: splice 11-G (`5e5de722ab8484ca`: `issue` drops the seal's
    hold after its store insert, before its audit row) `20261118-081540Z-63465-000000` MET, 1 / 1
    (`session_seal_table::issue_holds_the_seal_off_until_its_row`); splice 11-H
    (`4cc5172fed9eb1ed`: the same in `issue_from_template`, which
    `instantiate_session_capabilities` mints through) `20261118-081542Z-63593-000000` MET, 1 / 1
    (`session_seal_table::issue_from_template_holds_the_seal_off_until_its_row`), and
    `20261118-081544Z-63765-000000` MET, 1 / 1
    (`session_seal_table::instantiate_holds_the_seal_off_until_its_row`); splice 11-I
    (`59716443f66a09ff`: the same in `attenuate`) `20261118-081546Z-63887-000000` MET, 1 / 1
    (`session_seal_table::attenuate_holds_the_seal_off_until_its_row`); each at
    `session_seal_table.rs:358` (the revoke finished while the mint was parked in its audit row).
    Control `20261118-081527Z-62468-000000` VIOLATED, 4 selected / 4 passed.
    - Proved by these runs: on the four mint paths (`issue`, `issue_from_template`,
      `instantiate_session_capabilities` through it, and `attenuate`), the seal's hold lasts
      through the audit row.
    - Inferred, not a run result: each splice releases the hold at its latest point, so a release
      anywhere earlier would also leave the row outside the hold.
    - Read in the code, not pinned by a test: the seal check reads the same hold as the insert. A
      change that checked under one hold, or before taking it, and inserted under another would
      pass all four tests. So the "same lock" clause is proved for the hold's extent only, not
      whole.
  - **Instantiate's refusal and the seal before the snapshot, proved in #865's round 4** at
    7cc3d2ea, which changes only `session_seal_table.rs` (no production Rust changed from 024850cb),
    in the quiet class. The seal table now runs every row and names each failing one, at
    `session_seal_table.rs:240`. A new test,
    `session_seal_table::a_close_whose_snapshot_read_fails_still_seals_its_session`, fails the
    close's snapshot read by renaming the `capabilities` table across the close. It restores the
    name, shows a live session still mints, then asserts each mint path refuses the closed session.
    - On the table: 11-A `20261118-213304Z-98949-000000` MET (all 12 refused rows); 11-C
      `20261118-213306Z-99048-000000` MET (rows 6, 7 and 8, IssueFromTemplate, and row 16,
      Instantiate); 11-D `20261118-213309Z-99155-000000` MET (rows 10, 11, 12 and 14, Attenuate).
    - On the new test: splice 11-J (`0e0567ea214db609`: the close seals after its snapshot read)
      `20261118-213311Z-99252-000000` MET at `session_seal_table.rs:315` ("Issue: the failed close
      left its session sealed, got Ok(())").
    - Each 1 selected / 1 failed. Controls `20261118-213251Z-97927-000000` (the table) and
      `20261118-213303Z-98889-000000` (the new test) VIOLATED, 1 / 1 each. Checked on the whole
      table only (the preamble says why); the spliced files were compared by hash.
    - Proved by these runs: `instantiate_session_capabilities` refuses a sealed session (11-C, row
      16); and the close seals before its snapshot in the one case where the order shows, a failed
      snapshot read, which leaves the session sealed. Inside the close's write guard the order is
      otherwise not observable, so it is proved for the failed-read case only.
    - Read, not pinned: the seal check reads the same hold as the insert. The operator accepted it
      as checked by reading for #865 (rr-owed-verify-seal-rows-1); the by-construction fix is
      owed/release-readiness/t9/71.
  - **Residuals:** as the Shipped section lists, each owed elsewhere or accepted as measured; a
    close mid-create leaving a running sandbox with no live authority is future/0073's accepted
    state, not pinned.
- **owed/release-readiness/t13/22 — a launch consults its fired stop before the pre-issues and the create**
  - **What shipped** (PR #782: abc17922, ef406db8, 1f9b3fd4, e897f5ba; merged 00ed9285): as the
    item's Shipped section states.
  - **The pins, proved to discriminate** at 024850cb: splice 22-A (`894135e36cc0ac29`: no check
    before the pre-issues) discriminate `20261118-001833Z-54952-000000` MET, 1 / 1
    (`recipe_launch::a_launch_whose_caller_is_already_gone_mints_nothing`, at
    `recipe_launch.rs:3063`, "nothing minted"); splice 22-B (`fb290b0ce43034e0`: no check before
    the create) `20261118-001849Z-58129-000000` MET, 1 / 1
    (`recipe_dispatch::a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates`, at
    `recipe_dispatch.rs:1209`, "no create after the client went"). Control
    `20261118-001529Z-16753-000000` VIOLATED, 5 / 5.
- **owed/release-readiness/t13/12 — an ssh dial no longer wedges on a pre-move cached connection**
  - **What shipped** (PR #779: 056f4e6d, d33ac9e4, 13aebf0e, 625d097b; merged 85286b1a): as T13d's
    close text above states, with its residuals. No new live repro (rr-owed-verify-plan-1).
  - **The repro, as T13d recorded it:** the awake network move the item asks for did not reproduce
    (arm 1, 31 of 31 dials fine); the wedge reproduced after the A6 lid sleep on the pre-fix build
    (arm 1b); the silence test alone was MIXED (arm 2); and the fix dialed in 0.2-2.3 s after a
    184 s sleep (arm 3d, macOS only). So the close rests on S2 and D2 together.
  - **Deviations:** D2 retires the caches at the wake, not at first use (rr-t13-12-12; the
    operator saw it and did not veto it, rr-owed-verify-fates-1); the awake network-move repro was
    not reproduced (arm 1). Dated (2026-11-17): the operator, told that the awake move was not
    reproduced, kept the fate and will reactivate the item if the wedge recurs.
  - **The pins, proved to discriminate** at 024850cb (`proxenos-mesh`, feature `mesh`): splice S2
    (`a9bc0439415786a7`: a silent cached exchange answers "timed out" instead of falling through)
    discriminate `20261118-001909Z-61619-000000` MET, 1 / 1
    (`ssh::dial_tests::a_cached_conn_without_a_decision_is_abandoned_at_the_cached_bound`, at
    `ssh.rs:2635`); splice D2 (`de0ff75936db0603`: the after-sleep retire never fires)
    `20261118-001917Z-62156-000000` MET, 1 / 1
    (`supervisor::tests::a_host_sleep_past_the_quic_idle_timeout_retires_only_the_dial_caches`, at
    `supervisor.rs:13775`). Control `20261118-001720Z-38725-000000` VIOLATED, 2 / 2.
  - **Not established by these pins:** that the fresh dial completes. The pin sees it attempted in
    the same request; a completed fresh dial is pinned for the open-failure shape only
    (`a_dead_cached_conn_falls_through_to_a_fresh_dial_in_the_same_request`).
- **owed/release-readiness/t13/50 — `evidence.mjs verdicts` shortens only a decoded value's whole leading path**
  - **What shipped** (PR #805: 4a56fa3c, 4c62063e, bdd50a89, 0329622c, 2af11440; merged adb60fd0):
    candidate (b). The Windows verbatim path and the `/var~` twin are refused, never shortened into
    another path, and a path spelled with JSON escapes is read decoded.
  - **Not fixed, accepted fail-closed:** a path right after a newline is refused, not shortened; a
    short or generic local home refuses unrelated strings that contain it. Each rests on its ruling,
    named in the item's Fixed line.
  - **The pins, proved to discriminate** at 024850cb (`evidence-self-test`): splice E2
    (`498c8a3f2940501b`: the raw token shortened, not the decoded value)
    `20261118-001226Z-59711-000000` VIOLATED ("still holds the local path"); E3
    (`2212bed19ed061e8`: `/var` admitted before `/home/`) `20261118-001228Z-59993-000000` VIOLATED
    ("a named home inside a longer path was not refused"); E4 (`acd314e8342558e8`: the verbatim
    prefix admitted before a drive path) `20261118-001229Z-60441-000000` VIOLATED ("a Windows home
    behind the verbatim prefix was not refused"); each exit 1. Control
    `20261118-001201Z-47178-000000` MET, exit 0.
- **owed/release-readiness/t13/60 — every updater signature binds its app version**
  - **What shipped** (PR #819: 0d331825, a4bba6d3; merged d0a2417e): `--app-version "$VERSION"` at
    both sign sites, `requireSignedVersion: true` with `allowDowngrades` unset, `ci-gate-table.py`'s
    release rows pinning both, and `docs/build/release.md` §2's verifier B with the mismatch negative.
  - **The pins, proved to discriminate** at 024850cb (`ci-gate-table`): splice S1
    (`38fd7df7ab57cd39`: the macOS site unbound) `20261118-001305Z-69094-000000` and S2
    (`08ec0b80701445d1`: the AppImage site unbound) `20261118-001331Z-76879-000000`, each VIOLATED
    with that site's `release-signer-sign-binds-version` row and
    `release-signed-and-announced-version-is-VERSION` failing; S3 (`f5e7bf3fd757748a`:
    `requireSignedVersion: false`) `20261118-001353Z-84200-000000` VIOLATED, with
    `release-app-requires-signed-version` failing; each exit 1. Control
    `20261118-001231Z-61028-000000` MET, 0 failing rows.
  - **Scope:** the pins are structural (the commands and the config). No CI step checks a
    signature's trusted comment end to end; the verifier B run is an operator step before each
    publish.
- **owed/release-readiness/t13/99 — the disk-image build refuses an off-pin bun and a lockfile that would change**
  - **What shipped** (21165f7b, 7dd34bf3 and 5ff63cf7, on this branch): the script compares
    `bun --version` with `.bun-version` before any build and refuses a mismatch, naming both
    versions and the fix, then installs with `bun install --frozen-lockfile`. When that install
    fails, one line says so, says bun's own reason is printed above it, and names the fix by case
    (7dd34bf3, #865's review round: the first line called every failure a lockfile mismatch). A
    comment in step 0 points to the check below (5ff63cf7).
  - **The pins, proved to discriminate** at 5ff63cf7 (`ci-gate-table`; CI runs the table in
    agent-hooks; #865's delta review, rr-owed-verify-gate-rows-1): three rows that hold the script to
    five known package-manager lines (the pin read, the version read, the gate, the frozen install,
    the tauri build). `local-dmg-refuses-an-unpinned-bun-before-any-bun-step` (row 1),
    `local-dmg-reaches-the-package-manager-only-by-its-known-lines` (row 2) and
    `local-dmg-a-failed-install-stops-the-build` (row 3). Each splice VIOLATED, exit 1, failing
    exactly the rows named:
    - S-a (`39276374ce1b7881`: the version gate removed) `20261118-034610Z-63059-000000`, row 1;
    - S-b (`3c58c12ba8e4c009`: a bare `bun install`) `20261118-034639Z-74389-000000`, row 2;
    - S-c (`3946409b58e74c90`: the install's `exit 1` made `true`) `20261118-034704Z-84971-000000`,
      row 3;
    - S-d (`94c63efa273ca621`: `--frozen-lockfile=false`) `20261118-034729Z-94361-000000`, row 2;
    - S-e (`62f11fb104743b47`: a `bunx` before the gate) `20261118-034750Z-3573-000000`, rows 1
      and 2;
    - S-f (`5d5d886739c914ae`: `bun i`) `20261118-034814Z-15294-000000`, S-g (`b43aeb9a60da15d9`:
      bun by its path) `20261118-034837Z-32123-000000`, S-h (`bcb36ea8bddc9339`: `"$PM" install`)
      `20261118-034858Z-41032-000000` and S-i (`00abc85594faea53`: a `bun update` after the gate)
      `20261118-034917Z-48718-000000`, each row 2.

    Control `20261118-034552Z-55363-000000` MET, 0 failing rows.

    (2026-12-21, PR #1002: the list has a sixth line since, the checked bun install,
    `"${REPO_ROOT}/scripts/install-bun.sh" "${CHECKED_DIR}"`, which runs after the version check.
    The rows' other rules are unchanged. The splice runs cited here were not run again.)
  - **Not seen by the rows:** a package manager reached with no bun, manager or package-manager verb
    in its line, for example a name built at run time.
  - **Superseded:** round 1's two pattern rows (7dd34bf3), which the delta review showed could be got
    round. Their runs are kept: S-a `20261118-022702Z-46916-000000` and S-b
    `20261118-022725Z-55115-000000` VIOLATED, control `20261118-022643Z-39341-000000` MET.
  - **Each refusal also shown to fire**, in a scratch copy with no build
    (`results/transcripts/T13s/t13-99/`): a stub bun printing 1.4.4 refused, exit 1; the pinned
    1.4.2 with a dependency removed from the copy's `package.json` refused, exit 1, `bun.lock`
    byte-identical (at 21165f7b, and again at 7dd34bf3 with the new line); a stub that reports
    1.4.2 and fails its install as a network fault does, exit 1, with the new line and no lockfile
    mismatch claimed.
  - **Not here:** the bun binary's checksum (owed/release-readiness/t9/36); the AppImage build's own
    install (owed/release-readiness/t9/67).
- **owed/release-readiness/t11/07 — create's future/0155 rollback keeps an unaddressable sandbox for its supervisor**
  - **What shipped** (PR #773: bcc098b5, f9878d74, e3f866fc; merged 8265f17c): as the item's Shipped
    section states. The rollback passes `CloseFor::CreateRollback`, so on Unaddressable it claims
    nothing and keeps the row ACTIVE, while `destroy()` still orphans.
  - **The pin, proved to discriminate** on odin (the pin is `cfg(target_os = "linux")`), in a tree
    that equals 024850cb at every path outside `.claude/` and `.codex/` (below): splice A (`8181d91492bb35aa`: the rollback passes
    `CloseFor::Destroy`) discriminate `20261118-011102Z-2828988-000000` MET, 1 selected / 1 failed
    (`backend::native_linux::tests::an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor`,
    at `native_linux.rs:4958`); control `20261118-011016Z-2814289-000000` VIOLATED, 1 / 1 passed.
    Predictions frozen before the run (`1cd6ea64…`).
  - **The box-run shape:** odin's tree was staged as `remote-gate` stages it, with no `.git`, so
    neither run records a head or a dirty flag, and `proof_table_check.py` v6.3 reads DIFF on exactly
    those fields (and the index pair that follows from them). The rows are read row by row, and every
    other field matches. The patch was applied there at the spliced sha recorded on mac-dev
    (`61b09b0c…`), and reversed to the base sha (`0ea02536…`).
  - **The tree check, MISMATCH as measured:** a read-only comparison of odin's staged tree with
    `git ls-tree -r 024850cb`, by mode and `git hash-object --no-filters` blob
    (`results/transcripts/T13s/odin/treecheck/`), read MISSING 33, EXTRA 0, DIFFER 0. The 33 are
    every tracked path under `.claude/` (hooks 5, rules 7, skills 16, `settings.json` 1) and
    `.codex/` (`hooks.json` 1, hooks 3), none of which the pin's build or run reads. Its dry run on
    mac-dev read MISSING 0, DIFFER 0, EXTRA 1 (the worktree's `.git` pointer), so MATCH was the stated
    expectation, and the kept script's header still says the staging removes no tracked file: the
    run disproved that. The check ran at 17:31:49 PST, after both runs (17:10 to 17:11) and after the
    splice was reversed to the base sha; the runs wrote only under the excluded `target/`,
    `.panoptest/` and `.owed-verify/`. So the tree at run time is inferred from this comparison and
    the staging, not measured at run time. The cause, found by reading and not measured: the staging's rsync
    `--filter=':- .gitignore'` against `.gitignore`'s `!` re-includes of those folders. The staging
    gap is owed/release-readiness/t9/64.
  - **A first odin attempt is kept:** `20261118-010805Z-2813512-000000` and
    `20261118-010805Z-2813528-000000` read `instrument_error` (`tool_missing`: the driver passed the
    toolchain env's path unexpanded, so `cargo nextest` was not on PATH), before any build. The
    driver's one-line fix is `run_odin-v2.sh`.

*Close texts (2026-11-17, release-readiness/T9d — the referenced form, as T9c's block above: the
items below are indexed by `results/T9d.jsonl`, registered in `results/evidence-registry.json`, and
its cited runs' verdicts are `results/transcripts/T9d/evidence/verdicts.jsonl`. Branch
`feat/join-r2b-relay-door` from main 024850cb, PR #867 (draft). The batch's head is 65246aa3, the
commit of #867's eighth outside round; BATCH.md names the commits before it.
Each item's fate is recorded in its own
header. panoptest `discriminate-package` (cargo-nextest) on mac-dev, so a splice reads MET (its one
test fails) and a control VIOLATED (its tests pass). Every row, with its patch hash, run id, counts
and first issue, is in `results/transcripts/T9d/splices/BATCH.md`. The frozen predictions and
index are in `results/transcripts/T9d/predictions/`, and the checker's outputs in
`results/transcripts/T9d/tables/`. Predictions were frozen and sent by hash before the run. Splices
were authored by the building session.)*

- **owed/release-readiness/t9/47 — A busy slot's reclaim has no bound**
  - **What shipped** (312283db): candidate (b). A prune tick that finds a slot due for reclaim but
    its decision lock busy marks it prune-pending. Every new intake on a marked slot (a member's
    publish and the door's) refuses as detached BEFORE it takes the decision lock, so the decisions
    in flight drain and the next tick takes the lock and reclaims the slot. A tick that finds the
    slot no longer due clears the mark. The intake reads the mark only while the slot is still due
    (da8d66c7) and has no live connection, the test prune itself applies (cf03ef99, #867's first
    review round). A mark that a fill, a renewed horizon or a connection seated since left behind
    refuses nothing. The bound is two ticks, provisional pending the review rounds.
  - **The bound's condition, stated:** two ticks hold when each decision in flight ends within a
    tick. The mark stops new intakes only, so a decision held longer (a stalled log write, say)
    holds the slot's reclaim for as long as it lasts.

    **Update (2026-12-29, #1175):** a member list that waits for its turn keeps the slot as well.
    Once the slot is marked, no further list is taken, so the two ticks count from the end of that
    turn.

    **Update (2026-12-29):** not only a member list keeps the slot. Any certificate pass that runs or
    waits for its turn does: for a list, for a heal, for an offer at the door. A marked slot starts
    no new pass, so the two ticks count from the end of the last one.
  - **The pins, proved to discriminate** (head 65246aa3):
    - `a_slot_held_busy_at_every_tick_is_reclaimed_within_two_ticks`, in which the door's intake
      holds the decision lock at every tick. S16 (`door_offer` ignores the mark) `20261201-015913Z-60950-000000` MET, 1 run,
      1 failed, at its predicted line (`slots.rs:2804`).
    - `a_slot_held_busy_by_publishes_is_reclaimed_within_two_ticks`, the same bound driven by a
      member's publish. S16p (the publish path's early check ignores the mark) `20261201-015921Z-61169-000000` MET at
      `slots.rs:2852`.
    - `a_mark_left_by_a_tick_during_a_fill_refuses_nothing_after_it`. S23 (the mark refuses whether
      or not the slot is still due) `20261201-020456Z-68806-000000` MET at `slots.rs:3107`.
    - `a_mark_on_a_slot_with_a_live_connection_refuses_nothing`. S26 (the mark refuses whether or
      not the slot has a live connection) `20261201-020507Z-69037-000000` MET at `slots.rs:3107`.
    - The agora control `20261201-015505Z-55858-000000` VIOLATED, 39 run, 39 passed.
  - **Deviations:** the mark is read outside the registry lock, as a hint; the detach is still
    decided under the lock. Each intake's read of the mark has its own splice: the door's
    (`slots.rs:417`, S16) and the publish path's (`slots.rs:379`, S16p).
- **owed/release-readiness/t9/103 — The shared key-file loader checks the mode, not the owner**
  - **The pin, proved to discriminate** (head 65246aa3): `a_key_file_owned_by_another_user_is_refused`
    (`proxenos-mesh --features mesh`). T1 (the owner check removed from `check_unix`)
    `20261201-020443Z-68538-000000` MET, 1 run, 1 failed, at its predicted line (`keyfile.rs:655`);
    the control `20261201-015551Z-56452-000000` VIOLATED, 1 run, 1 passed.
  - **The close:** the item is Fixed in this PR; its `Fixed:` line holds what shipped and the
    deviation.

**Recorded with this batch, not items of this PRD.** The join ceremony's relay door (its PRD's R2b
row, on the design branch) owes pins at the build, and #867's review rounds and its merge of main
at 8943b618 (#887) added more. Each was proved to discriminate at 65246aa3, #867's head after its fourth
outside round, its second security review with the local rounds over it, and its fifth outside round with the
local round over it (its sixth to eighth rounds, a382d2cd to 65246aa3, change comments and docs only). The
earlier batches' runs were pruned from the local run store, and every row this block cites ran at 65246aa3
(BATCH.md's last three sections). Every splice row below read MET with 1 run and 1 failed. The controls, each
VIOLATED: `proxenos-mesh-cert` `20261201-015423Z-55195-000000` (2 run, 2 passed); `proxenos-ipc --features mesh`
`20261130-233312Z-89630-000000` (17/17), `20261201-015439Z-55504-000000` (14/14) and `20261201-024009Z-99512-000000` (2/2);
`proxenos-agora --features mesh` `20261130-233341Z-90164-000000` (61/61), `20261201-015505Z-55858-000000` (39/39) and
`20261201-024022Z-99785-000000` (6/6); `proxenos-mesh --features mesh` `20261201-015551Z-56452-000000` (1/1); and in the
quiet class, `proxenos-ipc` `20261130-234042Z-99815-000000` (3/3) and `20261201-020727Z-71874-000000` (2/2), and
`proxenos-agora` `20261130-234051Z-201-000000` (7/7), `20261201-020734Z-72175-000000` (2/2) and
`20261201-024223Z-3055-000000` (2/2). The checker (`proof_table_check.py` v6.3) reads, for those three sections
in order, `ok=44 DIFF=3 splice-rows-caught=43 of 43`, `ok=70 DIFF=3 splice-rows-caught=65 of 65` and `ok=11 DIFF=1
splice-rows-caught=9 of 9` on the shared tables, and `ok=10 DIFF=1 splice-rows-caught=9 of 9`, `ok=6 DIFF=0
splice-rows-caught=4 of 4` and `ok=4 DIFF=0 splice-rows-caught=3 of 3` on the quiet. Its eight DIFF lines are a
shape matter, not a mismatch: R12's first issue was not predicted, in both classes, and one patch serves two rows
(CIr's patch, CIh's, S1's, S33's, V10a's and K3's). No run carries a leak mark. The quiet class holds the quiet
re-runs of four timing rows, S4 `20261201-020747Z-72502-000000`, S4b `20261201-020800Z-72833-000000`, S15
`20261130-234127Z-1505-000000` and V10b `20261130-234103Z-529-000000` (V10b's line was rewritten in 092a7c53 and
again in b6a0cd95, and its patch makes the same substitution on the line that replaced it), and the rows run in
that class (marked *quiet* below).

    - The signature-only check (mesh-cert): S1 (`snapshot_root_signature_alone_table`) `20261201-015646Z-57442-000000`; S1p (`a_tampered_snapshot_never_passes_the_root_signature_alone`) `20261201-015654Z-57654-000000`.
    - The per-source cap and the exact bind (ipc): S2 (`a_source_over_its_share_is_refused_before_any_handshake`) `20261201-015703Z-57865-000000`; S3 (`an_unvalidated_source_is_asked_to_retry_then_admitted`) `20261201-015709Z-58033-000000`; S4 (`a_closed_connection_frees_its_share`) `20261201-015715Z-58217-000000`; S4b (`the_server_dropping_a_connection_frees_its_share`) `20261201-015727Z-58477-000000`; S5 (`with_the_cap_off_the_accept_path_is_unchanged`) `20261201-015739Z-58706-000000`; S6 (`a_changed_share_takes_effect_on_the_next_connection`) `20261201-015745Z-58888-000000`; S7 (`a_fixed_address_binds_there_and_a_rebind_cannot_move_it`) `20261201-015751Z-59064-000000`; S8 (`a_source_is_an_ipv4_address_or_an_ipv6_slash_64`) `20261201-015757Z-59234-000000`; S9 (`a_relayed_coordinator_connection_is_not_counted_and_a_direct_one_is`) `20261201-015804Z-59411-000000`.
    - The door's own QUIC limits and no port mapping (ipc, round 1): S31 (`the_door_endpoint_bounds_a_strangers_buffering_near_its_request_cap`) `20261201-020320Z-66771-000000`; S32 (`the_door_endpoint_maps_no_port`) `20261201-020327Z-66976-000000`.
    - The cap's release paths (ipc, round 1): S33 (`a_failed_handshake_frees_its_share`) `20261201-020335Z-67161-000000`; S33h (`a_hook_refusal_frees_its_share`) `20261201-020348Z-67420-000000`; S34 (`a_rebind_frees_the_shares_of_the_connections_it_closes`) `20261201-020400Z-67649-000000`; S35 (`closing_one_of_a_sources_two_connections_keeps_the_other_counted`) `20261201-020552Z-69867-000000`.
    - The handshake deadline's release of a source's share (ipc, the merge of #887; 51fae5b4 reorders the test, 092a7c53 tightens it, and b6a0cd95 and dfce96db tighten it again): X1 (`a_handshake_the_deadline_ends_frees_its_share`) `20261130-234208Z-2676-000000` *quiet*; X2 (`a_handshake_the_deadline_ends_frees_its_share`) `20261130-234223Z-3054-000000` *quiet*; their control `20261130-234042Z-99815-000000` VIOLATED, 3 run, 3 passed.
    - The cap as its own setting, its re-read and the two counts (agora config and wiring): S10 (`sigusr1_re_reads_the_cap_and_nothing_else`) `20261201-015818Z-59691-000000`; S11 (`the_cap_re_read_sets_the_share_and_keeps_it_on_a_bad_file`) `20261201-015828Z-59919-000000`; S12 (`the_cap_is_its_own_key_a_share_or_off`) `20261201-015837Z-60128-000000`; S22 (`the_door_table_is_absent_unless_written_and_parses_when_it_is`) `20261201-020046Z-63099-000000`; N1 (`the_cap_is_its_own_key_a_share_or_off`) `20261201-020055Z-63347-000000`; N2 (`run_hosted_gives_each_endpoint_its_own_count`) `20261201-020104Z-63549-000000`; N3 (`box_caps_read_two_keys_and_an_absent_door_key_is_four`) `20261201-020113Z-63766-000000`; N4 (`the_cap_re_read_sets_the_share_and_keeps_it_on_a_bad_file`) `20261201-020122Z-64035-000000`.
    - The journal's cap re-read line (agora, round 1): S40 (`the_cap_re_read_line_prints_both_shares`) `20261201-020413Z-67878-000000`.
    - The door's port-0 refusal at load and at the hosted start (agora, round 2): S45a (`a_door_bind_at_port_0_is_refused_at_load_and_at_the_hosted_start`) `20261201-020424Z-68102-000000`; S45b (`a_door_bind_at_port_0_is_refused_at_load_and_at_the_hosted_start`) `20261201-020433Z-68322-000000`.
    - The hosted relay's start-up order (agora, rounds 1 and 2): S28 (`run_hosted_starts_its_signals_and_the_door_before_anything_serves`) `20261130-233638Z-93808-000000`; S29 (`run_hosted_starts_its_signals_and_the_door_before_anything_serves`) `20261130-233630Z-93596-000000`; S41 (`run_hosted_starts_its_signals_and_the_door_before_anything_serves`) `20261130-233646Z-94010-000000`.
    - The door (agora): S13 (`every_refusal_step_has_its_fixed_event_name`) `20261201-015846Z-60335-000000`; S14 (`bytes_the_root_did_not_sign_never_reach_the_epoch_check`) `20261201-015855Z-60542-000000`; S24 (`a_payload_that_does_not_decode_is_a_decode_refusal`) `20261201-015903Z-60736-000000`; S15 (`the_answer_deadline_frees_a_permit_whose_client_never_reads`) `20261130-233606Z-93237-000000`; S17 (`the_wired_door_refuses_an_unnamed_submitter_and_logs_endpoint_and_slot_only`) `20261201-015930Z-61357-000000`; S17b (`the_wired_door_refuses_an_unnamed_submitter_and_logs_endpoint_and_slot_only`) `20261201-015939Z-61586-000000`; S17c (`the_wired_door_refuses_an_unnamed_submitter_and_logs_endpoint_and_slot_only`) `20261201-015948Z-61805-000000`; S18 (`the_wired_door_carries_the_relay_boxs_cap`) `20261201-015957Z-62004-000000`; S19 (`a_door_key_equal_to_the_coordinators_refuses_start`) `20261201-020006Z-62232-000000`; S20 (`a_door_install_reaches_a_member_and_the_sweep_evicts_the_removed`) `20261201-020016Z-62433-000000`; S21 (`a_door_epoch_refusal_at_the_decision_logs_the_rollback_line`) `20261201-020028Z-62687-000000`; S21b (`a_door_epoch_refusal_at_the_decision_logs_the_rollback_line`) `20261201-020037Z-62895-000000`.
    - The door's handler and shutdown (agora, rounds 1 and 2): S27 (`the_read_deadline_runs_from_the_accept_not_the_first_poll`) `20261130-233430Z-91098-000000`; S30 (`the_answer_deadline_frees_a_permit_whose_client_never_reads`) `20261201-020516Z-69259-000000`; S30b (`the_answer_deadline_frees_a_permit_whose_client_never_reads`) `20261201-020541Z-69636-000000`; S36 (`a_body_never_finished_is_refused_at_the_read_deadline`) `20261130-233438Z-91294-000000`; S37 (`a_request_over_the_cap_is_refused_without_waiting_for_its_end`) `20261201-020600Z-70074-000000`; S38 (`a_read_error_mid_body_is_refused_at_once_and_frees_its_permit`) `20261201-020613Z-70313-000000`; S39 (`the_doors_shutdown_ends_its_live_handlers_before_serve_returns`) `20261201-024122Z-1488-000000`; S46 (`a_refusal_closes_the_connection_before_its_stream_drops`) `20261201-020624Z-70554-000000`.
    - The bound door and the door's limits (agora, round 2): S42 (`a_bound_door_answers_nothing_until_it_serves`) `20261201-020813Z-73184-000000` *quiet*; S43 (`a_bound_door_dropped_unserved_frees_its_address`) `20261201-020825Z-73536-000000` *quiet*; S44 (`the_door_limits_carry_a_request_at_the_cap_and_refuse_one_over_it`) `20261201-024246Z-3686-000000` *quiet*.
    - The install gate's door intake, re-cut from #857 (agora slots): V1 (`the_door_commits_the_set_verified_at_its_one_clock`) `20261201-020131Z-64253-000000`; V2 (`a_publish_that_empties_the_slot_mid_intake_is_refused`) `20261201-020140Z-64489-000000`; V3 (`a_concurrent_install_at_the_same_epoch_refuses_the_candidate`) `20261201-020149Z-64693-000000`; V3b (`a_concurrent_newer_epoch_refuses_the_stale_candidate`) `20261201-020158Z-64897-000000`; V4 (`a_concurrent_identical_install_answers_already_current`) `20261201-020207Z-65101-000000`; V5 (`already_current_follows_same_epoch_re_evaluation`) `20261201-020216Z-65319-000000`; V6 (`a_prune_mid_intake_refuses_the_door`) `20261201-020225Z-65537-000000`; V7 (`a_slot_pruned_before_the_door_is_refused_as_detached`) `20261201-020234Z-65746-000000`; V8 (`the_door_refuses_each_case_and_never_fills`) `20261201-020243Z-65947-000000`; V12 (`a_slot_pruned_for_being_empty_is_refused_as_detached`) `20261201-020301Z-66358-000000`; S25 (`a_racing_identical_door_offer_answers_already_current`) `20261201-020311Z-66578-000000`.
    - The door's refusal and its bound and deadlines (agora, loopback): V9 (`every_door_refusal_is_one_identical_answer`) `20261201-020634Z-70785-000000`; V10a (`the_bound_and_the_deadline_are_released_on_every_exit_path`) `20261201-020645Z-71017-000000`; V10b (`the_bound_and_the_deadline_are_released_on_every_exit_path`) `20261130-233446Z-91485-000000`; V11 (`the_bound_and_the_deadline_are_released_on_every_exit_path`) `20261201-020252Z-66151-000000`.
    - The pins #867's second outside round added (agora and ipc): K1 (`an_answered_submitter_that_never_closes_sees_the_refusal_code_after_the_linger`) `20261201-020711Z-71389-000000`; K2a (`a_handler_aborted_before_its_first_poll_closes_with_the_refusal_code`) `20261130-233415Z-90694-000000`; K3 (`the_doors_shutdown_ends_its_live_handlers_before_serve_returns`) `20261201-024102Z-521-000000`; K3m (`a_handler_dropped_mid_read_closes_with_the_refusal_code_before_its_stream_drops`) `20261201-024112Z-944-000000`; K3o (`a_handler_dropped_mid_read_closes_with_the_refusal_code_before_its_stream_drops`) `20261130-233423Z-90878-000000`; KT3a (`a_refusal_is_counted_before_its_close`) `20261201-024132Z-1743-000000`; K11d (`a_request_cap_of_usize_max_still_reads_and_decides_a_small_body`) `20261130-233510Z-91825-000000`; L1 (`a_delivered_answer_holds_its_permit_through_the_configured_linger`) `20261201-024143Z-1991-000000`; K11t (`the_door_config_takes_the_largest_request_cap_without_overflow`) `20261201-024155Z-2262-000000`; KT1 (`a_handshake_the_deadline_ends_frees_its_share`) `20261130-234241Z-3453-000000` *quiet*; KT2 (`closing_one_of_a_sources_two_connections_keeps_the_other_counted`) `20261201-024202Z-2466-000000`; K5 (`a_mark_is_read_in_one_observation_of_the_slot`) `20261201-024210Z-2692-000000` and *quiet* `20261201-024309Z-4152-000000`; K8b (`run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails`) `20261201-024053Z-322-000000`; KT3b (`the_door_limits_carry_a_request_at_the_cap_and_refuse_one_over_it`) `20261201-024235Z-3370-000000` *quiet*.
    - The pins #867's third outside round added (agora): LC (`the_doors_shutdown_ends_its_live_handlers_before_serve_returns`) `20261130-233558Z-93018-000000`; LD (`a_read_deadline_of_duration_max_still_reads_and_decides_a_small_body`) `20261130-233526Z-92235-000000`; LW (`a_request_cap_of_usize_max_still_reads_and_decides_a_small_body`) `20261130-233518Z-92039-000000`.
    - The tests #867's fourth outside round added or tightened (agora and ipc): NZ (`a_read_deadline_past_the_clocks_last_instant_is_no_deadline`) `20261130-233534Z-92433-000000`; NF (`a_read_deadline_past_the_clocks_last_instant_is_no_deadline`) `20261130-233542Z-92609-000000`; KT3u (KT3b's patch, `a_request_cap_of_usize_max_still_reads_and_decides_a_small_body`) `20261130-233550Z-92819-000000`; NR (`a_handshake_the_deadline_ends_frees_its_share`) `20261130-234247Z-3745-000000` *quiet*.
    - The pins #867's second security review added (agora and ipc): CW (`an_endpoint_close_that_never_finishes_returns_at_the_bound`) `20261130-233654Z-94203-000000`; TMr (`both_run_loops_stop_on_sigterm_as_on_an_interrupt`) `20261130-233702Z-94416-000000`; TMh (`both_run_loops_stop_on_sigterm_as_on_an_interrupt`) `20261130-233711Z-94631-000000`; NT8 (`the_door_config_takes_eight_nat_traversal_addresses`) `20261130-233719Z-94841-000000`; ST1 (`run_hosted_stops_the_door_then_the_coordinator_then_the_relay`) `20261130-233725Z-94996-000000`; ST2 (`a_submitter_in_the_linger_sees_the_refusal_code_when_the_door_shuts_down`) `20261130-233734Z-95221-000000`; ST4 (`a_seats_endpoint_admits_more_connections_from_one_address_than_a_box_share`) `20261130-233743Z-95426-000000`; ST7 (`a_door_offer_at_the_installed_epoch_in_other_bytes_is_refused_as_early`) `20261130-233749Z-95612-000000`.
    - The pins of the local review rounds over it (agora): SGr (`run_registers_its_signals_before_anything_serves`) `20261130-233759Z-95836-000000`; CIr-t (`both_run_loops_stop_on_sigterm_as_on_an_interrupt`) `20261130-233807Z-96031-000000`; CIr-s (`run_registers_its_signals_before_anything_serves`) `20261130-233815Z-96233-000000`; CIh-t (`both_run_loops_stop_on_sigterm_as_on_an_interrupt`) `20261130-233823Z-96449-000000`; CIh-s (`run_hosted_starts_its_signals_and_the_door_before_anything_serves`) `20261130-233831Z-96632-000000`; DC (`serve_closes_its_endpoint_through_the_bound`) `20261130-233839Z-96834-000000`; RO (`run_stops_the_coordinator_then_the_relay`) `20261130-233849Z-97046-000000`; OKr (`a_relay_that_ended_is_not_shut_down_again`) `20261130-233858Z-97247-000000`; OKh (`a_relay_that_ended_is_not_shut_down_again`) `20261130-233905Z-97424-000000`.
    - The asserts #867's fifth outside round added or tightened, with the local round over it (agora and ipc): Te (`a_handshake_the_deadline_ends_frees_its_share`) `20261130-234200Z-2365-000000` *quiet*; R10b (`a_seats_endpoint_admits_more_connections_from_one_address_than_a_box_share`) `20261130-233914Z-97647-000000`; R11a (`a_door_offer_at_the_installed_epoch_in_other_bytes_is_refused_as_early`) `20261130-233920Z-97790-000000`; R12 (`a_submitter_in_the_linger_sees_the_refusal_code_when_the_door_shuts_down`) `20261130-233929Z-98002-000000` and *quiet* `20261130-234151Z-2010-000000` (first issue not predicted; observed at tests/coord/door.rs:1672); R12s (`a_submitter_in_the_linger_sees_the_refusal_code_when_the_door_shuts_down`) `20261130-234256Z-4036-000000` *quiet*; LP (`a_submitter_in_the_linger_sees_the_refusal_code_when_the_door_shuts_down`) `20261130-234031Z-99484-000000`; EAr (`a_relay_that_ended_is_not_shut_down_again`) `20261130-233938Z-98235-000000`; EAh (`a_relay_that_ended_is_not_shut_down_again`) `20261130-233948Z-98436-000000`; ETr (`a_relay_that_ended_is_not_shut_down_again`) `20261130-233956Z-98649-000000`; ETh (`a_relay_that_ended_is_not_shut_down_again`) `20261130-234005Z-98854-000000`; EBr (`a_relay_that_ended_is_not_shut_down_again`) `20261130-234014Z-99075-000000`; EBh (`a_relay_that_ended_is_not_shut_down_again`) `20261130-234023Z-99269-000000`.

  - **The deviation from the predictions, stated:** none is a mismatch. R12's first issue was not predicted, in the shared class and the quiet (`20261130-233929Z-98002-000000` and `20261130-234151Z-2010-000000`), and was observed at `tests/coord/door.rs:1672`; the checker prints each as a DIFF line, a shape matter. No run carries a leak mark.
  - **Weaker pins, stated:** these tests read source text rather than running the code, because no
    test drives it or can observe it:
    - N2's `run_hosted_gives_each_endpoint_its_own_count` and the start-up order's
      `run_hosted_starts_its_signals_and_the_door_before_anything_serves` (S28, S29, S41, CIh-s) read
      `run_hosted`, which no test runs.
    - S32's `the_door_endpoint_maps_no_port` reads the door's endpoint builder, since no test can
      see a port-mapping search on loopback.
    - K8b's `run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails` and the run loops' pins run at 65246aa3 (`run_registers_its_signals_before_anything_serves`, `both_run_loops_stop_on_sigterm_as_on_an_interrupt`, `run_hosted_stops_the_door_then_the_coordinator_then_the_relay`, `run_stops_the_coordinator_then_the_relay` and `a_relay_that_ended_is_not_shut_down_again`: SGr, CIr-t, CIr-s, CIh-t, TMr, TMh, ST1, RO, OKr, OKh, EAr, EAh, ETr, ETh, EBr and EBh) read `run` or `run_hosted`, and DC's `serve_closes_its_endpoint_through_the_bound` reads the door's `serve`.
    Each catches its splice, but each is weaker than a run.
  - **By reading, not measured:** the door's QUIC limits (S31's pin) leave one connection holding
    about 16 KiB of stream data plus the library's 16 KiB handshake buffer. That figure is read
    from the settings and the library's source, not measured. The pin shows only that a 1 KiB
    write stays blocked for a second against a 16-byte cap, and that a second stream cannot open.

**Not closed by this batch.** Owed t9/43 (the coordinator handshakes before it refuses a stranger)
stays open. The per-source cap is built for that endpoint, and with the key absent the coordinator
is uncapped, as ADR 0028's door amendment records, until the starvation run is done. The
starvation it addresses is not shown closed: a run on odin is recorded INCONCLUSIVE by the reading
frozen before it (`results/transcripts/T9d/starvation-odin.md`), and a run with a changed
instrument is owed.

*Dated note (2026-12-22):* that run is done and supports no share
(`results/transcripts/T9d/starvation-2026-12-22.md`). The coordinator's cap stays off, and owed
t9/43 is closed as Accepted by the operator's ruling rr-t9-43-coordinator-cap-1: a hosted box keeps
the coordinator's port closed.

*Dated note (2026-12-22, #1026):* one test now runs `run_hosted`, which the weaker pins above say no
test does: `a_reload_while_the_boot_snapshot_is_read_does_not_end_agora`
(`crates/proxenos-agora/tests/coord/clock.rs`, Unix only). That run ends at the boot snapshot, which
fails verification, before the door, the relay or the coordinator binds. The pins that read the
source are still weaker than a run past that point.

*Close texts (2026-11-24, release-readiness/T13t — the referenced form, as T13s's block above:
the item below is indexed by `results/T13t.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13t/evidence/verdicts.jsonl`. Branch `chore/iroh-bump` from main e3ba77bd,
PR #876. Every leg ran on mac-dev (macOS 27.2, arm64; panoptest 0.6.0-dev) under the mac-dev
lock, and every leg and gate ran at da1f7e1a except these: the route-table test's first proof, run
on main e3ba77bd with the test not yet committed, at registry iroh 1.4.1 (main's lock); the
route-table test's runs after the first review round, at f02dd928; the informational interop run,
at ae4b2a47 with da1f7e1a's re-pin uncommitted; the 1.2.0 interop run, at a2bbb826 with its
splice applied; the candidate-leak comparison's three runs, made on da1f7e1a's tree with main's
1.4.1 lock in place; and the gates, at the bytes the Gates bullet names. The commits after
da1f7e1a up to this record's rev change docs, transcripts, changelog.d, `.claude/rules/mesh.md`,
the root manifest's two floor lines and its comments, the mesh-cert manifest's comment,
`spikes/iroh-mesh`'s iroh floor (f02dd928) and the route-table test's one new assertion and two
doc-comment edits (1cef2015) only (rr-876-t13t-rev-2). future/0121 stays Open for its Part B.)*

- **future/0121 — Part A holds on registry iroh 1.5.0, and the floor is 1.5.0**
  - **What shipped** (PR #876): iroh, iroh-base, iroh-dns and iroh-relay 1.4.1 to 1.5.0, and
    noq, noq-proto and noq-udp 1.4.0 to 1.5.0, in the root lock and both spike locks (ae4b2a47,
    after b983ad32's one tauri-utils pick; owed/release-readiness/t9/84 has the lock's measured
    `cargo update` behaviour). The root manifest's `iroh` and `iroh-relay` floors are `1.5.0`
    (eeff4326), and so is `spikes/iroh-mesh`'s `iroh` floor (f02dd928). The dedup is at
    `src/socket/remote_map/remote_state.rs:1086` in iroh 1.5.0. Normative text: `invariants.md`,
    the iroh bullet and the mesh transport bullet's relay sentence, and `.claude/rules/mesh.md`
    (rr-arb100-bump-texts-1).
  - **The spin pin, both ways** (`relay_outage_does_not_spin`, panoptest
    `discriminate-ignored`): control at registry 1.5.0 `20261125-034728Z-69443-000000`
    VIOLATED, 1 run / 1 passed; splice `transcripts/T13t/splice-spin-1.2.0.patch` (iroh,
    iroh-relay and iroh-base 1.2.0, iroh-dns 1.3.0, noq, noq-proto and noq-udp 1.3.0,
    iroh-metrics 1.0.1) `20261125-035116Z-73450-000000` MET, 1 run / 1 failed at
    `[relay-down 29]` (its failing excerpt is in `transcripts/T13t/splice-failures.txt`).
    **Deviations:** the outgoing 1.4.1 carries the fix, so the failing side
    is registry 1.2.0, T13n's splice version; and the host is mac-dev, where T13n's ran on odin.
  - **The relay's public pages, pinned** (`crates/proxenos-agora/tests/coord/relay_pages.rs`,
    2b9094ba and 1cef2015; panoptest `discriminate`; splices
    `transcripts/T13t/splice-{plain,tls,access}.patch`, and at f02dd928 the eight under
    `transcripts/T13t/route-table-f02dd928/`):
    - on main e3ba77bd with the test not yet committed, at registry iroh 1.4.1 (main's lock;
      the run records show head e3ba77bd, dirty): plain `20261125-024417Z-12315-000000`, TLS
      `20261125-024603Z-16833-000000` and access `20261125-024618Z-17242-000000` each MET, 1 run
      / 1 failed; control `20261125-024633Z-17658-000000` VIOLATED, 3 run / 3 passed. By the
      builder's account, one comment-only change to the test followed before its commit; no
      copy of the file as it was run is kept;
    - at da1f7e1a (1.5.0): plain `20261125-041644Z-10751-000000` (failed at
      `relay_pages.rs:152`), TLS `20261125-041647Z-10845-000000` (`:169`) and access
      `20261125-041649Z-10990-000000` (`:201`) each MET, 1 run / 1 failed; control
      `20261125-041643Z-10652-000000` VIOLATED, 3 run / 3 passed;
    - at f02dd928, after the first review round added the plain arm's `/generate_204`
      assertion (1cef2015), run again (rr-876-t13t-rev-2): control
      `20261125-083209Z-27472-000000` VIOLATED, 3 run / 3 passed, and eight splices, each MET,
      1 run / 1 failed at its spliced assertion: the plain arm's unlisted 404
      `20261125-083211Z-27607-000000` (`:153`), listed pages' 200 `20261125-083217Z-27936-000000`
      (`:150`) and `/generate_204` 204 `20261125-083220Z-28036-000000` (`:152`); the TLS arm's
      unlisted 404 over TLS `20261125-083213Z-27731-000000` (`:170`), listed pages' 200 over TLS
      `20261125-083222Z-28202-000000` (`:168`), plain-port `/generate_204` 204
      `20261125-083224Z-28324-000000` (`:172`) and plain-port 404s
      `20261125-083226Z-28437-000000` (`:174`); and the access arm's refusal
      `20261125-083215Z-27844-000000` (`:202`).
    The failing excerpts of the da1f7e1a and f02dd928 runs are in
    `transcripts/T13t/splice-failures.txt`; the three e3ba77bd runs have none there. So eight of
    the test's nine assertion statements are shown to fail when weakened (the ninth, the member
    control `member.is_ok()` at `relay_pages.rs:207`, is not spliced): a listed page dropped or
    changed, on either listener; `/generate_204` dropped on either relay mode; the plain port in
    TLS mode serving a listed page or the unlisted path; the unlisted path no longer answering 404;
    and a key outside the set admitted. It does not catch a page a release adds
    (rr-iroh-bump-relay-pages-3). The plain arm's `/generate_204` assertion was added after the
    move and was not run at iroh 1.4.1.
  - **Mixed versions interoperate** (`tools/iroh-interop`, panoptest `iroh-interop-matrix`):
    1.4.1 against 1.5.0, on a clean tree at da1f7e1a: `20261125-035913Z-82252-000000` MET,
    `SUMMARY cells=16 passed=16 controls=4 controls_failed=4`
    (`transcripts/T13t/interop-matrix-20261125-035913Z-82252-000000.txt`). v12 reports iroh 1.4.1,
    noq 1.4.0, iroh-relay 1.4.1; v14 reports 1.5.0, 1.5.0, 1.5.0. Every cell moved 2/2 streams and
    20/20 datagrams with the expected selected path, among them v14 dialers and acceptors behind
    the v12 relay and v12 ones behind the v14 relay; every control exited `CONNECT_TIMED_OUT`
    (rc 3). panoptest labels the run WEAK (exit code only), so the SUMMARY and RESULT lines are
    the per-cell evidence. 1.2.0, the version T13n moved from, against 1.5.0, at a2bbb826 with
    v12's two pinned files spliced back to main's earlier 1.2.0 pins and run.sh's v12 versions to
    match (`transcripts/T13t/splice-interop-v12-1.2.0.patch`):
    `20261125-082138Z-4268-000000` MET, `SUMMARY cells=16 passed=16 controls=4
    controls_failed=4` (`transcripts/T13t/interop-matrix-20261125-082138Z-4268-000000.txt`). v12
    reports iroh 1.2.0, noq 1.3.0, iroh-relay 1.2.0; every cell moved 2/2 streams and 20/20
    datagrams with the expected selected path, among them 1.2.0 seats behind the 1.5.0 relay and
    the reverse; every control exited `CONNECT_TIMED_OUT` (rc 3). `20261125-032501Z-41730-000000`,
    at ae4b2a47 with the re-pin uncommitted, is informational. These re-run T13n's matrix at the
    new pairs.
  - **The candidate leak on 1.5.0** (owed/release-readiness/t8/11; a re-measure, not a close):
    `nonmember_candidates`, 30 runs of its two tests at da1f7e1a, 21:54:43 to 21:58:08 CST
    (`transcripts/T13t/m1a-30-runs-1.5.0.log`): 60 tests passed; of 300 refused dials, 298
    counted 3 ADD_ADDRESS frames each and 2 counted none; the member control counted 3 in every
    run. The same day, with main's 1.4.1 lock in place and the test file, proxenos-mesh and
    proxenos-ipc unchanged since main, 3 runs gave 3 at every dial and 3 for the member
    (`transcripts/T13t/m1a-3-runs-1.4.1.log`). The 2026-11-21 measurement on 1.4.1 counted one
    frame at 297 of 300 dials. The cause of the change was not measured; it shows at both
    versions, so the M1a result is unchanged and t8/11 stands (rr-876-m1a-retake-1).
  - **The prose sweep for the one-frame count** (CLAUDE.md's measured-correction rule):
    `scripts/prose-grep.sh` on bfee9b22's tree for `one candidate frame`, `one frame`,
    `one ADD_ADDRESS`, `1 frame`, `counted one`, `a single frame`, `one candidate`,
    `single ADD_ADDRESS`, `frame per dial`, `frames per dial`, `per dial`, `candidate frame`,
    `297` and `ADD_ADDRESS frame`: 3,401 hits. Each command and its hits are in
    `transcripts/T13t/prose-sweep-hits.txt`, and every hit's class is in
    `transcripts/T13t/prose-sweep-classes.tsv`. The hits about the seat's candidate frames:
    - dated, stays: `owed/release-readiness/t8/11-…md:19` (2026-11-21, 297 counted one candidate
      frame) and `crates/proxenos-agora/tests/coord/nonmember_candidates.rs:32-33` (measured
      2026-11-21, 297 of 300 counted one frame);
    - naming the counted frames with no per-dial count, stays: `nonmember_candidates.rs:12`,
      `:15`, `:153`, `:172`, `:173`, `:177` and `:200`;
    - not a per-dial count, stays: `nonmember_candidates.rs:17` (a frame carries one candidate
      address), `:25`, `:30` and `:203` (at least one frame, or none), the relay-qad fragment's
      rr-relay-m1a-pin-1 row and section (`relay-qad.md:10`, `:73`, `:74`; at least one of ten
      dials), and `t8/11-…md:46`, `:55-56` (zero frames; a later measurement);
    - this PR's own text, stays: the rr-876-m1a-retake-1 row, and this block, its record and its
      transcripts (172 hits).
    The other 3,202: 117 are about other frames or use the words in another sense (the app's
    render frames; ssh-agent, mesh agent, inference and spike framing; tag-21 egress-notice
    frames; "one candidate", "counted one" and "per dial" in other subjects), and 3,085 are `297`
    as something other than this count (3,042 inside a hash, decimal or longer number, 35 a
    whole number in a machine record, 5 ending a source line range, 3 another quantity). No
    general statement of one frame per dial was found, so nothing is corrected.
  - **CI at da1f7e1a** (run 45541848614, `gh pr checks 876`): 17 pass, 7 skipping, 2 fail.
    `license` failed on one line, `FAIL  lru@0.19.2 — published 38 h ago, under the 72 h
    minimum`; `ci-gate` failed because `license` did, its one reason line. For this record
    da1f7e1a counts as CI-accepted, and this record's rev is read on the same footing
    (rr-876-lock-age-1, rr-876-ci-gate-1, rr-876-t13t-rev-1); `license` is re-run after
    2026-11-26T13:38Z, and both jobs must be green at the final head before the merge clear.
  - **Gates:** at the lock bytes of ae4b2a47: `scripts/gate.sh` (full) and `scripts/gate.sh win`
    PASSED, with the app frontend SKIPPED (app/node_modules absent); at eeff4326 (the floors; its
    manifest bytes are the ones gated): `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED;
    at f02dd928, this round's last code-side commit: `scripts/gate.sh` (full) and
    `scripts/gate.sh win` PASSED, with the app frontend SKIPPED (app/node_modules absent).

*Close texts (2026-11-26, release-readiness/T13u — the referenced form, as T13t's block above:
the item below is indexed by `results/T13u.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13u/evidence/verdicts.jsonl`. Branch `fix/seat-refusal` from main 0656bc33,
PR #880. Every leg ran on mac-dev (macOS 27.2.1, arm64; panoptest 0.6.0-dev): the splices at
daaca000, a measurement commit of e414e9e1's tree, and at 11f2ae35, one of
0e1571d1's; the repeat runs at 5242e402; the first review round's runs at 5c6246df; the delta
review's runs at 92d306ed; the second delta review's runs at 18401efd; and the runs never
committed where
`results/transcripts/T13u/README.txt` says, each one's saved output there. The commits after
5242e402 up to this record's rev add this block, its transcripts, the fragment's rows, the
corrections to owed t8/13 and t8/17 and the dated note on owed t8/11 that the sweep below names,
the record's first build (00bb3ef1), the corrections from this record's pass, the first review
round's commits, 1ede421a to b205380a, the delta review's, 92d306ed to 6cf911b8, and the second
delta review's, 18401efd to 3f812dea, and this record's rev.
Outside `docs/` and `changelog.d/` they change four files: `crates/proxenos-agora/README.md`
(7255a5d0), `.claude/rules/mesh.md` (7d83d1a1),
`crates/proxenos-agora/tests/coord/nonmember_candidates.rs`, whose tests 1ede421a, ebc238aa,
1943abe7, 92d306ed and 18401efd change (the review rounds' proofs below) and whose module doc
comment 5c6246df and 1a6ad66b change, and `crates/proxenos-mesh/src/supervisor.rs`, where
5c6246df changes a doc comment.)*

- **owed/release-readiness/t8/11 — A seat leaves a relay-carried dial from a non-member
  unanswered, before the handshake**
  - **What shipped** (PR #880): before the handshake, the mesh accept loop leaves unanswered,
    with iroh's `Incoming::ignore()`, a dial that a relay attributes to an endpoint id the
    admission hook refuses; every other dial goes to the handshake, and the hook stays the
    authority (`crates/proxenos-ipc/src/transport.rs`: `early_admission` over the hook's one
    membership decision, `refuses_non_member`; e414e9e1). So a non-member whose dial a relay
    attributes to it completes no handshake and is sent no candidate; a dial that a relay
    attributes to an id the hook admits, rightly or not, goes to the handshake and the hook, as a
    direct dial does.
    `ignore` rather than `refuse` is the
    operator's pick (rr-seat-refusal-ignore-1). Normative text: `invariants.md`'s mesh bullet,
    its two approved clauses (rr-seat-refusal-invariant-1, rr-arb90-arb91-answered-1; 5242e402).
  - **Deviations:** a direct dial carries no endpoint id before the handshake and still reaches the
    hook after iroh registers the connection: filed as owed t8/13. A prober on the seat's relay can
    still tell the seat is online: owed t8/15. A seat removed from a mesh now sees its old peers
    time out over a relay rather than refuse it: owed t8/14 (rr-seat-refusal-removed-seat-1; its
    grade confirmed, rr-arb176-answered-1). A member's relay dial to a seat that has not yet
    installed the membership that adds it is also left unanswered: within that dial a later
    retransmit connects (the probe's C8 lines, measured with a raw iroh 1.5.0 seat, not proxd), and
    past it the member waits out its redial backoff: owed t8/18. The early check's table has no
    custom-transport row, since iroh 1.5.0 does not re-export `iroh_base::CustomAddr`. The fix and
    its test are one commit, since the old relay arm cannot pass with the fix in place.
  - **The pins, both ways** (panoptest `discriminate-package`, features `mesh`; splices
    `transcripts/T13u/splice-*.patch`, their failing excerpts in
    `transcripts/T13u/splice-failures.txt`), at daaca000:
    - S-a, the early check removed: `a_relay_dialer_the_seat_does_not_admit_is_left_unanswered`
      (P1) `20261126-175353Z-42199-000000` MET, 1 selected / 1 failed (a non-member completed a
      handshake with the seat); `early_admission_leaves_only_a_relay_attributed_non_member_unanswered`
      (P5) `20261126-175407Z-56757-000000` MET, 1 / 1;
    - S-b, every direct dial ignored: the direct non-member and direct member arms
      `20261126-175411Z-60822-000000` MET, 2 / 2 (each arm's dial got no answer in time); P5
      `20261126-175437Z-88889-000000` MET, 1 / 1;
    - S-c, a poisoned set admits: P5 `20261126-175440Z-92459-000000` MET, 1 / 1;
    - S-e, `refuse` for `ignore`: P1 `20261126-175444Z-95965-000000` MET, 1 / 1 (the seat answered
      a non-member: the server refused to accept a new connection);
    - S-g (test-side), the probe's version set to 1:
      `a_wrong_version_probe_through_the_relay_draws_a_version_negotiation` (P7)
      `20261126-175454Z-7426-000000` MET, 1 / 1 (no answer);
    - controls, unspliced: the four agora arms `20261126-175505Z-18377-000000` VIOLATED, 4
      selected / 4 passed; P5 `20261126-175528Z-47800-000000` VIOLATED, 1 / 1 passed.
  - **P1 and P3, 30 runs each** at 5242e402 on a clean tree, 12:35:24 to 12:47:57 CST, one
    test thread (`transcripts/T13u/p1p3-30-runs.log`): both passed in all 30 runs. P1: all 300 relay
    non-member dials were pending at the 15 s deadline. These runs were of P1's body at 5242e402;
    the member dial that 1ede421a added to P1 was not in them, and no repeat run of P1's body with
    it was made. P3: all 300 direct non-member dials were
    refused with code 1 after the dialer's handshake and none during it; 260 counted 3 ADD_ADDRESS
    frames, 10 (every dial of run 17) counted 4 and 30, in 13 runs, counted none, and every run had
    a dial that counted frames. The cause of the dials that counted none was not measured.
    (Note 2026-12-27, #1117: on 2026-12-26 P3 failed once in a local fast gate, where none of its
    ten dials counted a frame; ten runs of it alone then passed. Cause open: owed t8/13.)
  - **The direct-dial remainder (owed t8/13), by class:** in those runs the rig's seat, bound
    `loopback_only`, advertised one loopback and two public addresses at every dial of 29
    runs, and one loopback and three public at every dial of run 17; the cause of the third was
    not measured. These classes are by the test's classifier at 5242e402; under the corrected
    classifiers, the single P3 print runs at 5c6246df, 92d306ed and 18401efd (below) read
    loopback 1, public 2 and other non-global 0 at every dial. Run 17's third address was not
    recorded, so it cannot be re-classed. The rig binds the seat's IPv4 socket to loopback;
    its IPv6 socket is on
    every interface (`loopback_only` restricts IPv4 only; owed t8/17, rr-seat-refusal-loopback-1;
    `transcripts/T13u/diag-public-pm-off.log` and `diag-bound-sockets.log`: with iroh's
    portmapper disabled two public IPv6 addresses remained, on a port the seat bound, and the
    seat's IPv6 socket was on the unspecified address; both are single runs never committed, by
    the lane's account in seat-refusal-m150 at HEAD 0656bc33 with this lane's change uncommitted
    and throwaway prints added by a script; their instrument and command were not kept, each log
    holds only the lines a grep selected, and the exact bytes of the tree they ran on were not
    recorded). One run
    never committed, with the seat bound to the host's interfaces and iroh's portmapper disabled
    (`transcripts/T13u/hostif-run.log`, its patch `hostif-instrument.patch`, rr-seat-refusal-p3-classes-1):
    ten refused direct dials, each refused with code 1 after the dialer's handshake, each counting
    4 ADD_ADDRESS frames, the seat advertising one private-range, one shared-range and two public
    addresses at every dial. The 30 repeat runs' seat ran with iroh's default, the portmapper on
    (proxd's endpoint builder sets no portmapper config, `crates/proxenos-ipc/src/transport.rs`
    627-671); a seat bound to the host's interfaces with the portmapper on was not measured.
  - **The prober (owed t8/15):** P7 draws one Version Negotiation from a proxd seat through the
    relay (it passes in the control run above), and its control, the committed test
    `a_garbage_initial_through_the_relay_draws_no_answer`, asserts that a garbage Initial draws
    none. One probe never committed,
    against a raw iroh 1.5.0 seat that ignores every incoming dial
    (`transcripts/T13u/probe-ignore-150.log`), three runs: an unsupported-version probe drew one
    55-byte answer and a 4-byte-DCID Initial one 77-byte answer, with no `Incoming` at the seat, and
    each time the relay later told the prober when the seat left; a short header to a random
    connection id and a garbage Initial drew none, the garbage Initial reaching the seat as one
    ignored `Incoming`. The same probe's C8 lines: a dialer added to the seat's set 5 s, 15 s or
    25 s into its dial connected within that dial (five runs), after 5, 9 or 13 ignored `Incoming`s.
  - **The dialer's wait (owed t8/14):** at 0656bc33 with a throwaway test
    (`transcripts/T13u/measure-ignore-timeout-150.log`), proxd's relay dial to a seat that ignores
    every dial timed out after 30 004, 30 002 and 30 002 ms with 15 `Incoming`s at the seat each
    time, and a dial to an id not on the relay after 30 003, 30 002 and 30 002 ms with none.
  - **The redial backoff, pinned** (`backoff_delay_doubles_from_one_second_to_a_jittered_sixty_second_cap`,
    `crates/proxenos-mesh/src/supervisor.rs`, 0e1571d1): at 11f2ae35, S-f, `backoff_delay` zero
    for every attempt, `20261126-180522Z-86176-000000` MET, 1 selected / 1 failed (attempt 1: 0ns
    outside [1s, 1.25s]); control `20261126-180529Z-88245-000000` VIOLATED, 1 / 1 passed.
  - **The prose sweep for the corrected count** (CLAUDE.md's measured-correction rule):
    `scripts/prose-grep.sh` over 18 of the PR's text files at 5242e402 (the sweep's header gives
    18 and does not list them; the PR changed 20 files there, `git diff --numstat`), its three
    commit messages
    and its draft description, for `two public`, `three public`, `one loopback`,
    `three candidate frames`, `three frames`, `3 frames`, `3 ADD_ADDRESS`, `frames per dial`,
    `per dial`, `four candidate frames`, `loopback 1` and `public 2`
    (`transcripts/T13u/prose-sweep-hits.txt`). Classified:
    - corrected in c1267a74: `owed/release-readiness/t8/13-…md:24-25` (the rig's
      classes and frames, now the 30-run counts) and `t8/17-…md:17` (now split by run);
    - noted, dated, in c1267a74: `t8/11-…md:34` (the 2026-11-21 seat's address set,
      not measured then);
    - a single run, true as worded, stays: `t8/13-…md:27-28` (the host-interface run, four frames
      at every dial);
    - naming the measurement with no count, stays: `nonmember_candidates.rs:23-24` and `:362`,
      and the rr-seat-refusal-p3-classes-1 row and section (`fix-seat-refusal.md:10`, `:21`);
    - another subject, stays: `transport.rs:843-844` (stack frames) and `invariants.md:593` (an
      ssh dial).
    No hit in the commit messages or the description.
  - **CI at 5242e402** (runs 45880242091 and 45880242529, pull_request on PR #880,
    `gh pr checks 880`): 19 pass, 7 skipping (bundle-sbom, guest-image-macos,
    guest-image-windows, msrv, proxd-artifact-linux, proxd-artifact-macos and
    proxd-artifact-windows), none failed.
  - **What `evidence.mjs touched` reads here:** it takes as pins the test fns a registered record's
    close texts name in backticks. T13t's block names the module `nonmember_candidates`, not its two
    re-measured tests, so T13t pins nothing in that file, and touched prints nothing for it when the
    file changes. Yet this PR replaced those two tests (the refused-dialer and admitted-dialer tests
    of 0656bc33, at e414e9e1, by its four dial arms) and removed from the test's doc the 2026-11-21
    rate that T13t classed as dated text that stays; that fact stays in owed t8/11's body, and
    T13t's record stands as recorded. The names are written here without backticks so that touched
    does not read them as this record's pins.
  - **And for this PR's own pins:** `node tools/evidence/evidence.mjs touched origin/main HEAD` at
    5c6246df prints "808 pin(s) named by 66 record(s); 0656bc33..5c6246df touches 0, 0 without a
    Re-verified trailer". A pin added by this PR (e414e9e1) is not a test fn at the merge base
    0656bc33, so touched counts none of this record's pins in nonmember_candidates.rs.
  - **The first review round's proofs** (panoptest `discriminate-package`, features `mesh`), at
    5c6246df, the round's last commit that changes a file under `crates/`, on a clean tree dirty
    only by each splice; each splice landed with no offset and its spliced file's sha256 equal to
    the one `strict_apply.py` computed first. Six splices are the frozen patch re-cut at an offset
    (the frozen bytes with only their `@@` numbers shifted; the re-cut patches and the batch log in
    `transcripts/T13u/review1/`):
    - the T13u splices again: S-a on P1 `20261127-021032Z-85846-000000` MET, 1 / 1; S-b on the
      direct non-member and direct member arms `20261127-021047Z-90971-000000` MET, 2 / 2; S-e on P1
      `20261127-021112Z-95619-000000` MET, 1 / 1; S-g (re-cut) on P7 `20261127-021124Z-96202-000000`
      MET, 1 / 1;
    - S-j1 (re-cut), the dials sent to a relay the rig does not serve, on P1
      `20261127-021136Z-97000-000000` MET, 1 / 1 (the member's dial through the rig's relay did not
      connect);
    - S-h1 and S-h2 (re-cut), the prober's relay stream ending or erring, on
      `a_garbage_initial_through_the_relay_draws_no_answer` `20261127-021215Z-7993-000000` and
      `20261127-021223Z-10537-000000` MET, 1 / 1 each;
    - S-i1 and S-i2 (re-cut), the classifier's new IPv4 or IPv6 arm removed, on
      `class_of_sorts_special_purpose_ranges_out_of_public` `20261127-021229Z-12529-000000` and
      `20261127-021234Z-12907-000000` MET, 1 / 1 each (the frozen prediction for S-i1 named the
      right case, 0.1.2.3, with its two sides swapped: the run shows left Public, right Other);
    - the control, unspliced, the seven tests of nonmember_candidates.rs
      `20261127-021238Z-13165-000000` VIOLATED, 7 selected / 7 passed;
    - P3 once more with its prints shown (a nextest run, `--no-capture`, in
      `review1/batch-5c6246df.log`): all ten dials refused with code 1 after the dialer's handshake,
      3 ADD_ADDRESS frames each, the seat advertising loopback 1, public 2 and other non-global 0 at
      every dial under the corrected classifier.
  - **The delta review's proofs** (panoptest `discriminate-package`, features `mesh`), at
    92d306ed, on a clean tree dirty only by each splice; each splice landed with no offset and its
    spliced file's sha256 equal to the one `strict_apply.py` computed first (the splices and the
    batch log in `transcripts/T13u/delta1/`):
    - S-k1 to S-k7, each arm that 92d306ed added to `class_of` removed in turn (IPv4
      192.88.99.2/32; IPv6 ::/96, 64:ff9b:1::/48, 100:0:0:1::/64, 2001::/23, 3fff::/20 and
      5f00::/16), on `class_of_sorts_special_purpose_ranges_out_of_public`:
      `20261127-055853Z-21781-000000`, `20261127-055855Z-21914-000000`,
      `20261127-055858Z-22067-000000`, `20261127-055901Z-22232-000000`,
      `20261127-055903Z-22383-000000`, `20261127-055906Z-22540-000000` and
      `20261127-055908Z-22692-000000` MET, 1 selected / 1 failed each;
    - the control, unspliced, `20261127-055848Z-21622-000000` VIOLATED, 1 selected / 1 passed;
    - P3 once more with its prints shown (`delta1/batch-92d306ed.log`): all ten dials refused after
      the dialer's handshake, the seat advertising loopback 1, public 2 and other non-global 0 at
      every dial under that classifier.
  - **The second delta review's proofs** (panoptest `discriminate-package`, features `mesh`), at
    18401efd, on a clean tree dirty only by each splice; each splice landed with no offset and its
    spliced file's sha256 equal to the one `strict_apply.py` computed first (the splices, the batch
    log and each splice run's failing assertion in `transcripts/T13u/delta2/`):
    - S-l1 to S-l13 on `class_of_sorts_special_purpose_ranges_out_of_public`: twelve each widen
      one hand-written range of `class_of` to take the public address just outside it (0.0.0.0/8,
      192.0.0.0/24, 192.88.99.0/24, 64:ff9b::/96, ::/96, 64:ff9b:1::/48, 100::/64,
      100:0:0:1::/64, 2002::/16, 5f00::/16, the RFC 6598 shared address space and 2001:db8::/32),
      and S-l4 narrows 192.88.99.0/24 back to 192.88.99.2/32: `20261127-164531Z-36191-000000`,
      `20261127-164534Z-36293-000000`, `20261127-164536Z-36444-000000`,
      `20261127-164538Z-36629-000000`, `20261127-164541Z-36748-000000`,
      `20261127-164543Z-36853-000000`, `20261127-164546Z-36987-000000`,
      `20261127-164548Z-37138-000000`, `20261127-164550Z-37344-000000`,
      `20261127-164553Z-37513-000000`, `20261127-164555Z-37770-000000`,
      `20261127-164558Z-37880-000000` and `20261127-164600Z-38086-000000` MET, 1 selected / 1
      failed each, each failing at the row its frozen prediction named;
    - the control, unspliced, `20261127-164529Z-36026-000000` VIOLATED, 1 selected / 1 passed;
    - P3 once more with its prints shown (`delta2/batch-18401efd.log`): all ten dials refused after
      the dialer's handshake, the seat advertising loopback 1, public 2 and other non-global 0 at
      every dial under that classifier.
  - **Gates:** `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED on each commit's tree,
    1aed0534 (e414e9e1), 2adc82a9 (0e1571d1) and 5b9a5fed (5242e402), each read from the index
    of a clean worktree; and the pre-push hook's `scripts/gate.sh win` PASSED at the pushes of
    e414e9e1, 0e1571d1 and 5242e402. For the first review round, `scripts/gate.sh fast` and
    `scripts/gate.sh win` PASSED on trees 1db8a647 (1ede421a), 1428b992 (ebc238aa), f469acc0
    (1943abe7) and cf42e0b1 (5c6246df), and `scripts/gate.sh fast` PASSED on trees 3c10ef74
    (7d83d1a1) and 42ee704b (bfbbe035), each read with `git write-tree` from a worktree whose
    unstaged bytes and untracked files read 0 before and after the run (the first two in
    seat-refusal-m150, at its measurement commits 3ca86581 and a7de2e5f of those trees); and the
    pre-push hook's `scripts/gate.sh win` PASSED at the push of bfbbe035. After it,
    `scripts/gate.sh fast` PASSED on trees 084cdbb3 (6ec1d5dc), 11c65c97 (1a5bfb2e) and 30507f1d
    (b205380a), and for the delta review `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED
    on tree 47e161bf (92d306ed), each read the same way; and the pre-push hook's evidence check
    passed at the push of 1a5bfb2e. After 92d306ed, `scripts/gate.sh fast` PASSED on trees
    22b8a9db (1a6ad66b, with `scripts/gate.sh win`), b7a5bdda (decae1a1) and 881a2aa6 (6cf911b8),
    and for the second delta review `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED on
    tree 2b8da935 (18401efd), each read the same way.

*Close texts (2026-11-27, release-readiness/T13z — the referenced form, as T13u's block above:
the item below is indexed by `results/T13z.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13z/evidence/verdicts.jsonl`. Branch `feat/audit-retired-kind-refusal`
from main b557b947. Every leg ran on mac-dev (macOS 27.2.1, arm64), on a clean tree dirty only by the splice: S1 and its control at a12f81f4, and
the scan's re-verification (S2, S3 and their control) at 7c116dcf, and S4 and its control at
b9712689; the predictions, the patches and the batch logs are in `results/transcripts/T13z/`
(the second batch in `review1/`, the third in `delta1/`). P1 and its control ran at 65246aa3
(#867, with T9d's rows; T9d's BATCH.md); P1's patch is in `pairing/`, and its prediction was frozen by hash before the run. On
`feat/audit-retired-kind-refusal` the commits after a12f81f4 change docs, except three: the local
review round's
commit, which rewords two comments in `proto/audit_events.proto` and the failure message of
`retired_audit_kinds_are_never_constructed`, with no assertion change; and the review's fix
commit, which adds two sentences to the `AuditLog::append` doc, gives `append_or_log` its own
ERROR text for a refused retired kind, and adds one blank line; and the delta review's fix
commit (b9712689), which adds the test that pins that text, rewords two comments and adds a
dev-dependency on `tracing-subscriber` to `proxenos-audit`. #867's cb97b4cf then adds the scan's
per-pair assert, which P1 proves, and rewords one sentence of the `AuditLog::append` doc.)*

- **owed/release-readiness/t13/105 — The audit log's write step refuses a retired kind**
  - **What shipped** (a12f81f4): `SqliteAuditLog::append` refuses an event whose kind is in
    `RETIRED_KINDS` with `AuditError::RetiredKind`, before the write lock and the transaction;
    nothing is written and no sequence number is used. `query` and `verify_chain` are
    unchanged. The source scan
    `retired_audit_kinds_are_never_constructed` stays as the early warning; this PR changed it to
    read its kinds from `RETIRED_KINDS` (a12f81f4) and reworded its failure message (630031a4).
    The phase-1 `AuditError` listing,
    the invariant and the agent guide's checklist line state the refusal (rr-retired-kind-texts-1).
  - **What shipped** (f258fd5f): `append_or_log` logs a refused retired kind at ERROR as "audit
    append REFUSED: the kind is retired (a code bug); no row written", with the kind; every other
    failed append keeps "audit append FAILED; record lost". The test
    `append_or_log_logs_a_refused_retired_kind_with_its_own_text` (b9712689) captures the log
    and asserts that line for each retired kind.
  - **The pin, both ways** (panoptest `discriminate`, filter
    `test(/(^|::)append_refuses_a_retired_kind_and_leaves_the_chain_unchanged$/)`, one
    prediction frozen first): splice S1 (`9bac9a3a025d4ac9`, the refusal's `if` removed) at
    a12f81f4: discriminate `20261127-231625Z-4604-000000` MET, 1 selected / 1 failed, the
    failing test `sqlite::tests::append_refuses_a_retired_kind_and_leaves_the_chain_unchanged`;
    control `20261127-231643Z-5427-000000` VIOLATED, 1 selected / 0 failed.
  - **The log line's pin, both ways** (panoptest `discriminate`, filter
    `test(/(^|::)append_or_log_logs_a_refused_retired_kind_with_its_own_text$/)`, one prediction
    frozen first) at b9712689: splice S4 (`4a7a4ae8ac92aab1`, the `RetiredKind` arm folded into
    the generic arm) `20261128-021836Z-81855-000000` MET, 1 selected / 1 failed, the failing test
    `sqlite::tests::append_or_log_logs_a_refused_retired_kind_with_its_own_text`, which found only
    the "record lost" line for each kind (`delta1/S4-failure-excerpt.txt`); control
    `20261128-021858Z-83158-000000` VIOLATED, 1 selected / 0 failed.
  - **The scan, re-verified after this PR's changes to its code** (panoptest `discriminate`, filter
    `test(/(^|::)retired_audit_kinds_are_never_constructed$/)`, the predictions frozen first) at
    7c116dcf: splice S2 (a comment line naming a retired payload type in `sqlite.rs`)
    `20261128-003712Z-85607-000000` MET, 1 selected / 1 failed; splice S3 (a comment line quoting
    a retired kind there) `20261128-003730Z-86599-000000` MET, 1 selected / 1 failed; each failed
    on its one predicted offender (`review1/S2-failure-excerpt.txt`, `S3-failure-excerpt.txt`);
    control `20261128-003744Z-87288-000000` VIOLATED, 1 selected /
    0 failed.
  - **The scan's pairing assert, both ways** (cb97b4cf, rr-audit-pairing-assert-1; panoptest
    `discriminate-package`, `proxenos-audit`, filter
    `test(=tests::retired_audit_kinds_are_never_constructed)`, the prediction frozen first): splice
    P1 (`300e6c396d5103ca`, the two `RETIRED_TYPES` rows swapped) `20261201-020723Z-71642-000000`
    MET, 1 selected / 1 failed, at its predicted line (`lib.rs:2333`); control
    `20261201-015607Z-56770-000000` VIOLATED, 1 selected / 0 failed. Deviation: the pair now runs with T9d's
    rows at 65246aa3 (T9d's BATCH.md) under the suite `discriminate-package` (the runs at cb97b4cf used
    `discriminate` with a `--workspace` `package(proxenos-audit) &` filter); the exact-name filter
    selects the same single test.
  - **Not spliced:** `append_or_log_on_a_retired_kind_writes_nothing` and
    `a_stored_retired_kind_row_still_reads_and_verifies`. A test fake that implements `AuditLog`
    without the log behind it does not refuse.
  - **Deviations:** two, each ruled in review: `append_or_log` gained its own text for a refused
    retired kind, and the scan's doc no longer calls it frozen.
  - **Gates:** `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED on a12f81f4's tree, on
    the review round's commit's tree, on the review fix commit's tree and on b9712689's tree;
    `cargo test --doc -p proxenos-audit` ran ok on b9712689's tree (where it ran 0 doctests: the
    crate has none).

*Close texts (2026-11-28, release-readiness/T13za — the referenced form, as T13z's block above:
the item below is indexed by `results/T13za.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13za/evidence/verdicts.jsonl`. Branch `fix/ipc-handshake-deadline` from
main b557b947, with main ea028ff8 merged at f5947105. Every leg ran on mac-dev (macOS 27.2.1,
arm64), on a clean tree dirty only by the splice: S1 and its control at e79c4000, and S2, S1r
and their control at 131a919f; the predictions, the patches and the batch logs are in
`results/transcripts/T13za/` (the second cited batch in `review1/`).
The commits after e79c4000 up to this record's rev change docs, except five: bf1a799c, which
adds the compile-time check beside four more dial bounds in proxenos-mesh, a sentence to the
pin's doc, and an end to its forwarder's read loop at the first receive error; 3d0b383f, which
adds two test-only counts to the transport and the pin's asserts on them, and removes the rebind
test's deadline assertion that could not fail; f5947105, the merge of main ea028ff8 (#885),
which leaves `crates/proxenos-ipc/src/transport.rs` unchanged; 6a944601, which rewords one
comment in the pin's test; and 131a919f, which rewords the pin's failure messages, its doc and
the counts' comment. Neither of the last two changes what the test asserts.)*

- **owed/release-readiness/t13/108 — An inbound mesh handshake has a deadline**
  - **What shipped** (e79c4000): `IrohTransport::accept` wraps each inbound handshake it drives
    in `INBOUND_HANDSHAKE_DEADLINE` (30 s); one not complete by it fails, is logged at debug, and
    frees its slot, in the accept arm and in the endpoint-closed drain. The early admission, the
    `MAX_INFLIGHT_HANDSHAKES` bound (64) and the rebind follow are unchanged. The 30 s is a
    stated reason, not a measurement (rr-handshake-deadline-rule-1): it equals proxenos-mesh's
    dial bounds, so an honest proxenos dial has given up by it. *(2026-12-29: at a seat a
    handshake whose first message came by relay is now given up after 10 seconds,
    `SEAT_RELAYED_HANDSHAKE_DEADLINE`; every other one keeps the 30.)*
  - **What shipped** (bf1a799c): a compile-time check beside each of those dial bounds that it is
    not above the deadline: `DIAL_BOUND` (in e79c4000), stoa's `CALL_TIMEOUT`, and
    `FIRST_FRAME_TIMEOUT` in ssh, ssh-agent and inference.
  - **The pin, both ways** (panoptest `discriminate-package`, package `proxenos-ipc`, features
    `mesh`, filter
    `test(=transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline)`,
    the predictions frozen first). The pin starts one stalled handshake per slot, each through a
    forwarder that passes its first datagram and drops the rest, shortens the deadline for the
    test, and asserts that an honest member's dial is accepted within a patience well under the
    QUIC idle timeout; since 3d0b383f it also asserts, at the honest accept, that more than
    `MAX_INFLIGHT_HANDSHAKES` handshakes were started and at least one ended by the deadline.
    - At 131a919f: splice S1r (`cf3f982f73ab6e4c`, the deadline removed; S1's mutation written
      again for the arm 3d0b383f restructured) `20261128-162531Z-53076-000000` MET, 1 selected
      / 1 failed, the pin failing at `transport.rs:2081` of the spliced file (line 2082 at
      131a919f, the patch removing one line above it), "an honest dial is accepted after a
      stalled handshake started for each slot"; splice S2 (`a6960b6677cb5cd3`, the test's
      forwarders pass nothing, so the stalled dialers take no slot)
      `20261128-162525Z-52933-000000` MET, 1 selected / 1 failed, the pin failing at
      `transport.rs:2093`, "more handshakes started than there are slots: 1 started"
      (`review1/S1r-failure-excerpt.txt`, `S2-failure-excerpt.txt`); control
      `20261128-162544Z-53274-000000` VIOLATED, 1 selected / 0 failed. A first batch at
      f5947105 had the same verdicts and counts; it was made again after the pin's messages
      were reworded.
    - At e79c4000, before the review's changes to the pin: splice S1 (`80e95342bf5e9fff`, the
      deadline removed) `20261128-050834Z-76552-000000` MET, 1 selected / 1 failed; control
      `20261128-050847Z-76937-000000` VIOLATED, 1 selected / 0 failed.
  - **Scope:** in the pin a forwarder passes each stalled dialer's first datagram and drops the
    rest, so the server sees a peer that goes silent; the pin shows the deadline ending a stalled
    handshake and freeing its slot before the idle timeout would, not a peer that keeps a
    handshake alive. The deadline bounds the handshake by the clock alone.
  - **Not pinned:** the abandoned connection's release on expiry. It was read from iroh 1.5.0's
    and noq 1.5.0's source: dropping the last handle that is not the driver's closes a
    connection not yet closed. No test pins it, so a library bump must re-read it.
  - **Not here:** how many handshakes one peer opens; that limit is owed t13/109.
  - **Deviations:** the constant is public, for proxenos-mesh's checks; an expired handshake logs
    its own debug message, with the same single field; the pin asserts more than
    `MAX_INFLIGHT_HANDSHAKES` handshakes started, not exactly one more.
  - **Gates:** `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED before each code commit,
    e79c4000, bf1a799c and 3d0b383f, with `cargo nextest run -p proxenos-ipc --features mesh`
    (62 run: 62 passed, 2 skipped) and its doctests (1 passed); and on f5947105's staged merge;
    `fast` and `win` also PASSED before 6a944601 and 131a919f.

*Close texts (2026-12-09, release-readiness/T13zb — the referenced form, as T13za's block above:
the item below is indexed by `results/T13zb.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13zb/evidence/verdicts.jsonl`. Branch `fix/fc-live-require-switch` from
main e487c2cf. One batch at eba288d0, on a clean tree dirty only by the splice: S1-S4 and their
control on odin (Linux, x86_64), G1-G10, C1 and their control on mac-dev (macOS 27.2.1, arm64);
the predictions, the patches, the scripts and the batch logs are in `results/transcripts/T13zb/`.
The commits after eba288d0 up to this record's rev change docs only.)*

- **owed/release-readiness/t13/139 — The Firecracker live tests self-skip to a pass with no
  require switch consulted**
  - **What shipped** (fb5df270): in `crates/proxenos-sandbox/tests/integration/firecracker.rs`,
    the live fixture's give-ups after the opt-in (an unset or missing VMM, kernel or rootdisk)
    go through `live_artifact` to `defer_live_firecracker`. Under
    `PROXENOS_REQUIRE_LIVE_SANDBOX` the test fails, naming what is missing; without it, a
    `skipping firecracker live test: DEFERRED[live-sandbox]` line. ci.yml's Firecracker
    live-tier step sets the switch, and its `/dev/kvm` arm fails the step (`::error::`,
    `exit 1`) where it had exited 0 with a `::notice::`. The opt-in
    `PROXENOS_LIVE_FIRECRACKER_TESTS` and the egress arms' `PROXENOS_LIVE_INTERNET_TESTS` stay
    plain `skipping` lines (rr-fc-selfskip-plan-1), so the workspace test step, which sets the
    switch without the opt-in on every Linux runner, still skips these tests.
  - **What shipped** (322196aa, 2a6574b5, d22482d9): `scripts/ci-gate-table.py`'s row
    `linux-fc-live-step-exact` pins the live-tier step whole: its text, comment lines left out,
    must equal `FC_LIVE_STEP`, and no comment line may hold `${{`, since GitHub expands an
    expression in `run:` text before the shell runs. It replaced four piecemeal rows after the
    review rounds (rr-920-delta2-triage-1). 8e493219, 5ae001c0 and eba288d0 change only
    comments and docs.
  - **The pin, both ways** (panoptest `discriminate`, filter
    `test(/(^|::)live_boot_handshake_exec_and_mac_stack$/)`, on odin with
    `PROXENOS_REQUIRE_LIVE_SANDBOX=1`, `PROXENOS_LIVE_FIRECRACKER_TESTS=1` and the three artifact
    paths set, the predictions frozen first). Splice S1 (`e1cb92f3e9405951`, the VMM's path
    replaced by a missing file) `20261210-022146Z-2445331-000000` MET, 1 run / 0 passed / 1
    failed, the pin failing at `firecracker.rs:508:18`, "PROXENOS_REQUIRE_LIVE_SANDBOX is set,
    but the Firecracker live fixture could not be built: PROXENOS_FIRECRACKER_BINARY =
    /nonexistent/fc-splice/firecracker does not exist"; S2 (`885952f45f44b6a3`, the kernel's)
    `20261210-022150Z-2445896-000000` MET, 1 / 0 / 1, at `:509:24`; S3 (`80da8357351bf0e9`, the
    rootdisk's) `20261210-022152Z-2446457-000000` MET, 1 / 0 / 1, at `:510:26`; S4
    (`d794565af97efcab`, the kernel's variable unset) `20261210-022154Z-2447017-000000` MET,
    1 / 0 / 1, at `:508:24`, "… PROXENOS_FIRECRACKER_GUEST_KERNEL_SPLICED_UNSET is unset"
    (`S1-failure-excerpt.txt` … `S4-failure-excerpt.txt`); control
    `20261210-022105Z-2416630-000000` VIOLATED, 1 run / 1 passed / 0 failed. Odin's run records
    hold no git head: the driver logged HEAD eba288d0 and a clean tree before its sync, and on
    odin the spliced file's sha256 was checked before each splice (`e39f3e6f…`, the head's),
    after the apply (the predicted spliced sha256) and after the reverse. That ties the spliced
    file, not the whole tree.
  - **The gate-table row, both ways** (panoptest `ci-gate-table`, on mac-dev; each run records
    head eba288d0, dirty by its splice, the control clean): G1-G10 each VIOLATED, with exactly
    `linux-fc-live-step-exact` failing and 592 rows passing: G1 (`2b15a7afec008635`, the
    switch's env line dropped) `20261210-021602Z-97818-000000`, G2 (`f7af5fe9ff9c1120`, the
    `/dev/kvm` arm exits 0) `20261210-021621Z-7039-000000`, G3 (`6e311b4d9a8d3f31`, the step's
    `if:` never true) `20261210-021639Z-16063-000000`, G4 (`72b1d7d36550df89`, the no-guest
    arm's condition inverted) `20261210-021657Z-24360-000000`, G5 (`bdbdf939a954341e`,
    `continue-on-error: true`) `20261210-021715Z-32208-000000`, G6 (`69c287e588216be2`,
    `|| true` on the nextest line) `20261210-021736Z-46898-000000`, G7 (`c83aa691edcfa879`, a
    second `exit 0`) `20261210-021801Z-60389-000000`, G8 (`bdfe586ff20faec2`, a bare `exit`)
    `20261210-021830Z-79792-000000`, G9 (`a25468672a0ce988`, the two arms swapped)
    `20261210-021858Z-98729-000000`, G10 (`2798b4dbecda9b6e`, an expression in a script comment)
    `20261210-021923Z-17913-000000`; C1 (`a0812799ef9f0f16`, a comment-only edit)
    `20261210-021942Z-26462-000000` MET, 593 passing; control `20261210-022001Z-41396-000000`
    MET, 593 passing.
  - **Not pinned by a run:** the `/dev/kvm` arm's `exit 1` (rr-fc-selfskip-plan-1), read only.
    The embed step's `PROXENOS_REQUIRE_FIRECRACKER_TIER=1` should fail the daemon tests first,
    and the live-tier step, whose `if:` holds no `always()`, is then skipped; the arm's text is
    pinned by the row.
  - **Deviations:** the `/dev/kvm` arm is proved by reading only; both opt-ins stay plain skips;
    the skip line carries no test name (declined in review, rr-920-review1-triage-1). A batch at
    d22482d9 had the same verdicts and counts; it was made again at eba288d0, whose comment edit
    is in the file the G splices edit (rr-920-final-docs-1), and nothing in it is cited.
  - **Gates:** `scripts/gate.sh fast` PASSED before each commit, and `scripts/gate.sh win`
    before eba288d0 and in the pre-push hook of the first two pushes (8e493219, 5ae001c0). CI
    at eba288d0: run 48453052828 green, the Firecracker live tier 14 of 14 on a self-hosted
    runner.
  - *Dated note (2026-12-22, #1019):* the live-tier step lost its no-guest arm, so splices G1,
    G2, G4 and G6 to G10 apply to trees before it. The row holds the step's new text.

*Close texts (2026-12-09, release-readiness/T13zc — the referenced form, as T13za's block above:
the item below is indexed by `results/T13zc.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13zc/evidence/verdicts.jsonl`. Branch `test/shared-base-image` from
main 31b1910e. One batch at e703326c on odin (Linux, x86_64), on a clean tree dirty only by the
splice: C2-1 and its control; the predictions, the patch, the scripts and the batch log are in
`results/transcripts/T13zc/`. The commits after e703326c up to this record's rev change docs
only.)*

- **owed/release-readiness/t13/144 — The daemon e2e tests on the Linux guests fail unpacking
  their images into /tmp**
  - **What shipped** (6d3632ff, 57a393e4, f5fb25d1, e703326c): in
    `crates/proxenos-daemon/tests/integration/common/mod.rs`, `link_shared_images` runs at every
    spawn and restart of the rig's test daemons, and in the e2e suites that call it before they
    start their own proxd; the isolated `proxd` runs of `join_e2e`, `startup_lock_e2e` and
    `identity_e2e` do not call it. It unpacks the embedded base image once per hash into
    `<base>/proxenos-test-base-image-u<uid>/<hash>/base-image`, under a lock, and links it as the
    daemon's `${state_dir}/base-image`, as the rig already did for the Firecracker guest image.
    proxd reads `.hash` through the link and skips its own unpack. `<base>` is
    `PROXENOS_TEST_BASE_IMAGE_DIR`, which the `linux` job and the nightly `refresh-linux` job set
    to the runner's tool cache on the self-hosted guests; elsewhere it is the temp dir. Other
    hashes' copies are evicted under the lock, and a cancelled eviction's leftover is swept on
    every call that reaches the lock. A state dir that already holds proxd's own `base-image`
    directory keeps it; one stderr line says so only when that copy's `.hash` is missing or
    stale. The state dirs stay on `/tmp`. Read in code, not run: on Linux proxd's startup unpacks
    the embedded base image into its own state dir whatever its `--backend` (the
    `target_os = "linux"` block of `main.rs`), before the mesh supervisor logs `mesh_started`, so
    the `join_e2e` daemon that waits for that line, started with `--backend memory`, unpacks its
    own copy; each `startup_lock_e2e` run is refused before the state dir is prepared, and
    `proxd identity` runs instead of the daemon. On macOS and Windows the pin is compiled out. On
    macOS no base image is embedded and the link returns at once; on Windows the shared fixture
    (`mod common`, `cfg(unix)`) is not compiled.
  - **What shipped** (5b4bce1b, b27c210d, c468a4f7, 36ac369c, e703326c):
    `scripts/ci-resource-sampler.sh`, an informational sampler on the guest Linux jobs (`linux`,
    `linux-app-check`, `linux-app-build`). Every 5 s it logs pressure, memory, swap, `/tmp` and
    workspace use and the runner user's `/tmp` quota, read from the kernel since c468a4f7. Every
    step is continue-on-error. The `linux` job's interim `NEXTEST_TEST_THREADS: 8` cap (#919) came
    out in 5b4bce1b, ahead of the shared unpack (rr-sbi-cap-order-1), so the runs before the fix are
    at the guests' full concurrency.
  - **The pin, both ways** (panoptest `discriminate`, filter
    `test(/(^|::)a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart$/)`, on
    odin, with `PROXENOS_TEST_BASE_IMAGE_DIR` unset so that `<base>` is the temp dir, the
    predictions frozen first). The pin asserts after the first spawn and again after a restart
    that `${state_dir}/base-image` is a symlink to a shared copy outside the state dir, whose
    `.hash` is the embedded archive's. Splice C2-1 (`92e8861e96a7b5f4`, `link_shared_images`
    no longer links the base image) `20261210-032057Z-2710770-000000` MET, 1 run / 0 passed /
    1 failed (4421 skipped), the pin's first `ensure!` failing after the first spawn:
    "/tmp/.tmpZd8nHR/.tmpPD6i7x/base-image is not a symlink: the fixture fell back (its stderr
    line says why) or proxd unpacked its own base image" (`C2-1-failure-excerpt.txt`); control
    `20261210-032016Z-2682041-000000` VIOLATED, 1 run / 1 passed / 0 failed. Odin's run records
    hold no git head: the driver logged HEAD e703326c and a clean tree before its sync, and on
    odin the spliced file's sha256 was checked before the splice (`c98051a0…`, the head's),
    after the apply (`bcc53f33…`, the predicted one) and after the reverse. That ties the
    spliced file, not the whole tree.
    *Note (2026-12-27, ADR 0039): the base image is no longer in proxd, and this test went with
    it. `a_test_daemon_links_the_shared_guest_image_and_keeps_it_across_a_restart` checks the same
    of the Firecracker guest's image. The recorded runs stand.*
    *Note (2026-12-28, PR #1151): no build makes that image any more, so the two CI steps that set
    `PROXENOS_TEST_BASE_IMAGE_DIR` are gone too, with the variable. The recorded runs stand.*
  - **The guest run, kept green** (CI run 48463496810 at e703326c, the `linux` job 148871764502 on
    the guest syn-1, with no test-thread cap): nextest 4321 run, 4321 passed, 49 skipped, no unpack
    failure; the Firecracker live tier 14 of 14. The sampler's `/tmp` peak, the whole mount, sampled
    every 5 s: before the fix 3,907,132 KiB (3.73 GiB; run 48431772604 at b27c210d, t=110 s) and
    4,526,292 KiB (4.32 GiB; run 48438130494 at 7d49a35b, t=116 s), both on the guest hlin-1, with
    the quota columns `na` (the reader came in c468a4f7); after it 864,680 KiB (0.82 GiB, t=121 s,
    no sample over 1 GiB). After it the runner user's own quota use peaked at 868,220 KiB of a limit
    of 4,893,068 KiB (4.67 GiB), 17.7%; the before runs predate the quota reader, so their limit was
    not read: their peaks, whole mount and on another guest, are 79.9% and 92.5% of that limit if it
    was the same. The sampler's own cost: 1.49 s and 1.42 s of CPU and logs of 11,146 and 11,210
    bytes before; 2.44 s and 9,714 bytes after, where each sample also starts the quota reader (owed
    t13/149).
  - **Not pinned by a run:** the lock, the eviction and its sweep, and the early return for
    proxd's own copy are test-fixture code, read only. Of the CI steps that set `<base>`, only
    the `linux` job's ran in CI; the nightly `refresh-linux` step runs from main, after the merge.
    The sampler is informational and fails no job.
  - **Deviations:** the shared copy is not read-only. youki's mount points for the native tier's
    guest paths stay in it across tests and runs until the image hash changes, so a guest mount path
    keeps one kind in every test; a check of every path the native tier mounts found none used as
    both a file and a directory (rr-921-delta-triage-1). The eviction needs two runs with different
    images never to share a `<base>` at once, so parallel local Linux gates from checkouts with
    different images each set their own `<base>` (the runner guide, rr-921-parallel-note-1). The two
    runs before the fix passed: the before measure is their `/tmp` peak, not a red. Read in code,
    not run: `join_e2e`'s daemon (the `mesh` feature, a default) unpacks its own base-image copy
    under the temp dir; the after-fix peak includes it, and it stays unlinked by choice
    (rr-921-recordcheck-1). The base image's hash cost at startup is unmeasured. macOS and Windows
    have no sampler (owed t13/149).
  - **Gates:** `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED before each code commit,
    as each commit's body quotes. CI at e703326c: run 48463496810 green, 18 checks passed and 7
    skipped.

*Close texts (2026-12-11, release-readiness/T13zd — the referenced form, as T13za's block above:
the item below is indexed by `results/T13zd.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13zd/evidence/verdicts.jsonl`. Branch `fix/control-channel-duplex-stall`
(PR #929) from main 41fe01b7, its final head the merge 69d76a04 of main acf2c1ac. One batch at
69d76a04 on mac-dev (macOS, arm64), the predictions frozen first (rr-929-freeze-1), on a clean
tree dirty only by the splice: 14 splices and one control. The predictions, the patches, the
runner and the batch log, the live-leg driver and the mac-dev leg's summary are in
`results/transcripts/T13zd/`. The commits after 69d76a04 up to this record's rev change docs
only.)*

- **owed/release-readiness/t13/151 — Attach stalls on a 1 MiB echo in the daemon's control
  channel**
  - **What shipped** (f32df4a8): in `crates/proxenos-sandbox/src/backend/control_channel.rs`,
    `owner_task` splits the guest connection and runs one loop per direction in one task, the
    first to end ending both: the writer keeps the two notice slots and the FIFO, their order and
    their exits; the reader keeps the routing; the cleanup is unchanged. A blocked send to the
    guest no longer stops the read of its output. A `CredentialEnv` frame's send and its zeroize
    are one function, `send_then_scrub`, so a test pins the scrub.
  - **What shipped** (0f52ec68, a58ad296): in `crates/proxenos-kernel/src/dispatch/sandbox.rs`,
    `run_attach_relay` splits the client connection into a downstream loop (events to the
    client) and an upstream loop (client frames to the session), shutdown first, the first to end
    ending both. `AttachInput` (`crates/proxenos-sandbox/src/attach.rs`) is the session's input
    side as its own handle. Since a58ad296, input that meets a dead control channel stops the
    upstream loop, and the downstream loop still sends the queued output and the exit.
  - **What shipped** (d4e43e51, t13/155 part 1, rr-929-t155p1-1): the relay ends both loops and
    drops the attach session before it queues its hang-up, so with the FIFO full a client that
    goes, a failed send to it, or shutdown no longer keeps the sandbox's control plane stalled.
    The pins' fixes since (b6adaa7d, fe2db37e, 95c7af9f, e74811f7) and the docs the split made
    stale (48987557, b6adaa7d, 513ab6eb) are in those commits' bodies.
  - **The pins, both ways** (panoptest `discriminate`, at 69d76a04, one pin selected per run;
    each splice MET, 1 run / 0 passed / 1 failed, at the frozen line with the frozen message):
    `owner_reads_the_guest_while_a_send_to_it_waits`, P1 (the one-loop owner restored)
    `20261211-191727Z-32084-000000`, attach_channel.rs:512 "the attach stalled: the owner stopped
    routing the guest's output while it waited to send the guest input: Elapsed(())";
    `attach_relay_reads_output_while_input_waits`, P2 (the one-loop relay restored, the owner
    split kept) `20261211-191812Z-33584-000000`, dispatch/sandbox.rs:1177 "the attach stalled:
    the relay stopped reading output while it waited to queue input: Elapsed(())";
    `owner_ends_on_a_receive_error_while_a_send_waits`, P3 (`join!` for `select!`)
    `20261211-191902Z-34929-000000`, attach_channel.rs:569;
    `owner_ends_when_its_writer_ends_first`, P5 (the writer's end skips the cleanup)
    `20261211-191949Z-36516-000000`, attach_channel.rs:610;
    `credential_env_is_zeroized_after_its_send`, P4 (no zeroize)
    `20261211-192035Z-38158-000000`, control_channel.rs:813, S1 (`clear()`)
    `20261211-192056Z-39170-000000`, :842, and S2 (`mem::take`) `20261211-192117Z-40278-000000`,
    :829; `attach_relay_delivers_queued_output_after_input_meets_a_dead_channel`, F2 (the
    upstream loop returns) `20261211-192139Z-41348-000000`, dispatch/sandbox.rs:1466, left
    `(0, None)`; the relay's other ends, each splice removing the one hang-up or return its pin
    observes: F5a `attach_relay_hangs_up_when_the_client_goes` `20261211-192201Z-42447-000000`
    (:1312), F5b `attach_relay_hangs_up_when_an_output_send_fails`
    `20261211-192216Z-42956-000000` (:1344), F5c `attach_relay_hangs_up_on_shutdown`
    `20261211-192230Z-43540-000000` (:1359), F5d `attach_relay_ends_when_the_control_channel_dies`
    `20261211-192244Z-44179-000000` (:1375); and t13/155 part 1's two pins under one splice that
    keeps the session across the hang-up, `attach_relay_hangs_up_a_full_fifo_when_the_client_goes`
    `20261211-192257Z-44693-000000` (:1561) and `attach_relay_hangs_up_a_full_fifo_on_shutdown`
    `20261211-192311Z-45637-000000` (:1583). Control, all 12 pins unspliced,
    `20261211-192324Z-46151-000000` VIOLATED, 12 run / 12 passed / 0 failed. Every run's
    `meta.json` holds head 69d76a04; the 14 splice runs read dirty (the splice), the control
    clean. Five splices were re-cut at 69d76a04 with their original mutations (the prediction's
    section 1).
  - **C2, corrected by measurement:** the plan inferred that its echo-twice guest stalls a
    one-loop relay once the owner is split. It does not: with that guest, the one-loop relay
    spliced in passed (`20261211-061719Z-77820-000000` VIOLATED, 1 passed; control
    `20261211-061745Z-95873-000000`). A program that writes its output before it reads its
    input does stall it (`20261211-061907Z-55097-000000` MET, 1 failed; unspliced
    `20261211-061902Z-53261-000000` VIOLATED, 1 passed), so P2 models that program
    (rr-stall-build-p2-1). These four runs were at f32df4a8's tree with P2's test edited in,
    before 0f52ec68, uncited at the time; the cited P2 run is the one above.
  - **The live legs** (rr-929-freeze-1, the prediction's section 5: plain and `--raw` at 16 KiB,
    64 KiB, 256 KiB, 1 MiB and 4 MiB, 3 runs each, a fresh sandbox per run, `head -c N` in the
    guest echoing N bytes sent at once, killed at 60 s, then a probe: a 4 MiB `--raw` attach
    and, 5 s in, a second attach into the same sandbox that must answer in 20 s; binaries
    unpatched, built at 69d76a04; a throwaway daemon apart from the installed one, under a quiet
    hold, after a 20 GiB disk floor). Each leg: 30 of 30 matrix runs rc 0, every `--raw` run's
    output equal to its input, the probe answered, `daemon.log control-channel lines: 0`.
    - AVF, mac-dev (driver v6 `9e106549…`, rr-929-driver-v6-freeze-1), 19:26:41-19:30:10Z:
      proxd `caa0953e…`, test client `d6e153b1…`; summary.txt `54e62223…`,
      a1-check.txt `713867f3…`, both in `results/transcripts/T13zd/`.
    - Firecracker, odin (relayed by the orchestrator; driver v6), 19:39:10-19:40:50Z,
      Firecracker v1.16.2, the guest image from CI run 48854009957 at 69d76a04 (sha256
      `75ee9d14…`, checked by the arbiter): proxd `6a9253d2…`, test client `adf07427…`;
      summary.txt `14244f45…`, a1-check.txt `8525fbd1…` (rr-929-fc-v6-read-1).
    - The Linux container tier, odin (relayed; driver v5 `11d89777…`; `config.toml` holds only
      `[sandbox] allow_container = true`, the prediction's term), 19:22:22-19:22:53Z: proxd
      `44408696…`, test client `adf07427…`; summary.txt `4ea69456…`, a1-check.txt `dabe7c0b…`
      (rr-929-container-read-1). Its summary.txt ends with the embedded Firecracker guest image's
      line, which the orchestrator's wrapper appended to every tier: it describes the build, not
      this leg, which boots no Firecracker guest.
    - HCS, mjolnir: not runnable, not counted: the test client's `sandbox attach` is
      `#[cfg(unix)]` (`crates/proxenos-test-client/src/cli.rs:444`) (rr-929-legs-1).
  - **Runs not counted:** AVF on driver v5, 19:24:06Z, an instrument error, no item ran: a
    relative results dir made every launch's host paths relative, and the item list was built in
    zsh, whose `:r` modifier garbled the 15 `--raw` items (rr-929-batch-1). Firecracker on driver
    v5, odin (relayed), 19:22:09Z: 31 of 31 launches failed. The first launch's setup command
    stopped on `mkdir: cannot create directory '/harness/.pi': Read-only file system`, and the
    other 30 were refused because that sandbox held the harness image. Odin's guest image
    predated the harness-image attach (8dcdca268), so its entrypoint never mounted the image;
    the counted re-run used CI's image for 69d76a04 (rr-929-fc-guest-image-1). Both odin tiers
    on driver v4: instrument errors, no item ran (rr-929-odin-v4-ie-1).
  - **Not pinned by a run:** the shared code path across the VM tiers is read, not run per tier
    (the tiers share `LiveControlChannel`; the transports differ). t13/155's second part, a
    connected client that stops reading, stays owed.
  - **The sweep** (run at 48987557's tree, its classes carried through the local rounds' fixes,
    not re-run at 69d76a04; `scripts/prose-grep.sh` over `crates/` and `docs/` for `owner task`,
    `owner_task`, `run_attach_relay`, `attach relay`, `one-select`, `outbound drain`,
    `head-of-line`, and `select!` in the two files): every hit is true as written, corrected in
    this PR (the module, N5 and relay docs, control_host.rs, the test client's relay doc, the
    kernel tests' docs, future/0074 and future/0001 by dated notes, invariants.md's scrub
    paragraph (rr-stall-build-inv-1), the credentials README), filed (t13/155, t13/154), or on
    another subject (the vsock port split, the mesh and IPC admissions).
  - **Deviations:** the A1 check's "paths under the real HOME outside the run dir (expect none)"
    lists proxd's working directory on every counted leg, inherited from the launching shell: a
    directory reference, not written state (rr-929-avf-v6-read-1). Quoted from each a1-check.txt,
    home paths shortened:
    - AVF: `proxd   53777 dustin  cwd      DIR               1,13      1568           434843221 <worktree>`
    - Firecracker: `proxd   3663755 dustin cwd       DIR               0,64       476 58218867 <home>/fleet/st929-final`
    - The container leg: `proxd   3547921 dustin cwd       DIR               0,64       294 58218867 <home>/fleet/st929-final`
      and its descriptor on the daemon's early lock, which driver v5 left beside a state dir in
      odin's real HOME (v6 moves the state dir inside a fresh temporary directory):
      `proxd   3547921 dustin   9w      REG               0,64         0 58312063 <home>/.s.EJwcNg.proxd-lock`
      (rr-929-container-read-1).
    - The odin legs ran beside the seat's installed daemon (rr-929-odin-beside-1, the operator's
      pick). The throwaway's Firecracker slice lock was in its own runtime dir, so its startup
      slice sweep was not serialized with the seat's placement: a known, unmeasured risk. The seat
      was active before and after each odin leg.
    - P2 models an output-before-input program, not the plan's echo-twice guest
      (rr-stall-build-p2-1); t13/155 part 1 is fixed in this PR (rr-929-t155p1-1).
  - **Gates:** `scripts/gate.sh fast` and `scripts/gate.sh win` PASSED before each code commit,
    as each commit's body quotes. CI at 69d76a04: run 48854009957 green, 19 checks passed and 7
    skipped.

- **SRC-1 — owed t9/75, the census of pins cited in closed docs, is done (t9/75 Fixed)**
  `evidence.mjs census` (#910) read every backticked test name in the closed docs at
  `3ee931d6092be07a671947201777ae47d85cfddb` and found 426 citations of a test that changed after the
  citation with no accepted `Re-verified:` trailer. Each has a disposition by group (rr-pins-census-dispo-1,
  rr-910-review1-triage-2): `results/t9-75-census/`. Re-run at `9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e`
  (`results/t9-75-census-delta-9f122691/`), it found no new row and no row in a new group. Hand-checked
  there from each item's last Fixed write, none of the 8 pins their items name only in a new-form Fixed line's
  `pin` field changed in its span: 7 pins' files are unchanged, and t13/147's changed in doc comments only.
  - **Deviations:** no cited test was re-checked. 177 rows are pending owed t9/131, and 117 rows
    owed t9/132, both Blocking: No (rr-pins-census-dispo-1); 132 rows are recorded as known, not re-checked.
    The counts are a floor (the record's escape table). Open beside it: t9/134 (the close-texts corpus
    branch has no self-test pin), t9/135 (a new-form Fixed line's pin is outside the census) and t9/74 (diffs
    after `9f122691`).
  - **Proof:** #910's cited batch at `881d492c64977e0d58b9fa79a57baea0ba7b980e`, panoptest suites
    `evidence-self-test` and `t975-group`, each verdict exit-code-only with its named row. The ids and verdicts
    are committed in `results/t9-75-census-delta-9f122691/cited-runs-881d492c.tsv` (first recorded in #910's
    pull-request description). Controls MET:
    `20261209-044637Z-19561-000000`, `20261209-044705Z-44043-000000`. Splices VIOLATED (12):
    `20261209-044706Z-44725-000000`, `20261209-044735Z-68890-000000`, `20261209-044803Z-93299-000000`,
    `20261209-044832Z-18609-000000`, `20261209-044903Z-43033-000000`, `20261209-044933Z-66944-000000`,
    `20261209-044934Z-67663-000000`, `20261209-044935Z-68306-000000`, `20261209-044936Z-68910-000000`,
    `20261209-044937Z-69602-000000`, `20261209-045008Z-94090-000000`, `20261209-045038Z-19299-000000`.

*Close texts (2026-12-16, release-readiness/T13ze — the referenced form, as T13t's block above:
the item below is indexed by `results/T13ze.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T13ze/evidence/verdicts.jsonl`. Branch `release-readiness/iroh17`
(PR #946) from main 5a16fd1f, its final head 1cc2d330 (tree equal to 39fde7af's). One batch
at 1cc2d330 on the lane's Mac (macOS 27.2.1, arm64; panoptest 0.6.0-dev) under the mac-dev
lock, the predictions frozen first (rr-946-freeze-1), on a clean tree dirty only by the splice:
five splices and four controls. The predictions, the patches, the runner, the batch log and the
matrix control's output are in `results/transcripts/T13ze/`. After 1cc2d330, up to this record's
rev, the branch has a merge of main 3e6b2637, which changes no Rust, Cargo or lock file and
nothing under tools/iroh-interop, and docs. future/0121 stays Open for its Part B.)*

- **future/0121 — Part A holds on registry iroh 1.7.0, the floor is 1.7.0, and the mesh and
  the relay agree on the post-quantum hybrid**
  - **What shipped** (PR #946): iroh, iroh-base, iroh-dns and iroh-relay, and noq, noq-proto
    and noq-udp, 1.5.0 to 1.7.0 in the root lock and `spikes/iroh-mesh`'s, and the root
    manifest's `iroh` and `iroh-relay` floors at `1.7.0` (9e03d991). 1.7.0's default
    `tls-ring-ml-kem` feature offers X25519MLKEM768 first and keeps X25519 for an older peer,
    on the mesh's QUIC and on the relay's TLS (agora's `relay_tls_provider`). The two pins and
    the matrix's group check (70f548af, 78ff9687). The docs, the changelog fragment and owed
    t8/19, relay protocol v3 (60168b4f). The local rounds' fixes (e920a05b, 39fde7af). The
    three T9d pins' `Re-verified` trailers (1cc2d330). Normative text: `invariants.md`, the
    iroh bullet, and `.claude/rules/mesh.md` (rr-iroh17-normative-1).
  - **The spin pin, both ways** (`relay_outage_does_not_spin`, panoptest
    `discriminate-ignored`): splice `transcripts/T13ze/spin-1.2.0.patch` (registry iroh
    1.2.0, T13n's and T13t's failing version) `20261216-051419Z-37991-000000` MET, 1 run / 1 failed at
    path_open_spin.rs:99, "spin: 104% of one core in [relay-down 29] with nothing to do"; control
    at registry 1.7.0 `20261216-051717Z-47520-000000` VIOLATED, 1 run / 1 passed.
  - **The post-quantum pins, both ways** (panoptest `discriminate-package`, features `mesh`):
    `mesh_handshake_negotiates_post_quantum_hybrid` (proxenos-ipc): control
    `20261216-050902Z-18746-000000` VIOLATED, 1 run / 1 passed; splice S1 (the hybrid removed
    from the endpoint's provider) `20261216-050911Z-19542-000000` MET, 1 run / 1 failed at
    transport.rs:1912, the dialer's group X25519. `the_relay_tls_agrees_on_the_post_quantum_hybrid`
    (proxenos-agora): control `20261216-050915Z-19914-000000` VIOLATED, 1 run / 1 passed;
    splice S2 (the relay on rustls's bare ring provider) `20261216-050921Z-20458-000000` MET,
    1 run / 1 failed at cert.rs:669, the group Some(X25519).
  - **The interop matrix, 1.5.0 by 1.7.0, with its group check** (panoptest
    `iroh-interop-matrix`, a pass suite): control `20261216-050925Z-20775-000000` MET, 20 run /
    20 passed, "cells=16 passed=16 controls=4 controls_failed=4": the four 1.7.0-by-1.7.0 cells
    agree on X25519MLKEM768 on both ends, and the twelve with a 1.5.0 end on X25519. Splice S4
    (the tool's provider without the hybrid) `20261216-051148Z-29680-000000` VIOLATED, 20 run /
    16 passed / 4 failed, the four 1.7.0-by-1.7.0 cells reading X25519. Splice S5 (the acceptor
    logs no KX line) `20261216-051410Z-37391-000000` an instrument error (unparseable_output):
    the check refuses a cell it cannot read.
  - **T9d's three pins** (`a_source_over_its_share_is_refused_before_any_handshake`,
    `closing_one_of_a_sources_two_connections_keeps_the_other_counted`,
    `the_wired_door_carries_the_relay_boxs_cap`): T9d's close text stands as written. On 1.7.0
    a seat's ClientHello spans two Initial datagrams, and one dial refused over its source's
    share counts once or twice in `SourceCap::refused()`, so the three assert 1..=2 where T9d
    proved exact counts, and the second bounds its retry by the 30 s handshake deadline plus 10 s.
    Re-verified at 39fde7af, each splice dropping the count (the trailers of 1cc2d330): ipc
    `20261216-044721Z-18747-000000` MET, 2 run / 2 failed; agora
    `20261216-044724Z-19783-000000` MET, 2 run / 2 failed; controls
    `20261216-044706Z-16373-000000` and `20261216-044712Z-16948-000000` VIOLATED, 2 run /
    2 passed. The half hello a refused dial can leave is owed t9/139.
  - **Not pinned by a run:** read in upstream source only, iroh 1.7.0's relay actor demoting the
    home relay when a network report finds no preferred relay, and a full per-relay send queue
    dropping datagrams; and the `rustls-platform-verifier` edge iroh-relay 1.7.0's `server`
    feature brings, which changes no default root store (`CaTlsConfig::default()` stays the
    embedded webpki roots; PR #946's review, rr-946-review-1).
  - **Deviations:** the context-delta spike's lock moves to 1.7.0, which the plan kept at 1.5.0;
    the refusal counts were not foreseen by the plan; S1's patch is v2's with its hunk header
    moved two lines, so it applies with no offset at 1cc2d330. The batch log's and the runner's
    local paths are shortened; the unshortened copies are kept in an evidence archive outside the
    repository.
  - **Gates:** `scripts/gate.sh` (full) and `scripts/gate.sh win` PASSED at 39fde7af, each
    log opening with its date, worktree, HEAD, staged diff and target dir; the pre-push hook's
    `GATE: PASSED (win)` at 1cc2d330. CI at 1cc2d330: run 49722157258 green, 19 checks passed
    and 7 skipped.

*Close texts (2026-12-16, release-readiness/T9e — the referenced form, as T13ze's block above:
the items below are indexed by `results/T9e.jsonl`, registered in
`results/evidence-registry.json`, and their cited runs' verdicts are
`results/transcripts/T9e/evidence/verdicts.jsonl`. PR #948's branch, its cited head 5e9ed2a5, the merge of main f69999aa into e0219265. One batch at
5e9ed2a5 on the lane's Mac (panoptest 0.6.0-dev), the predictions frozen first (rr-948-freeze-1),
on a clean tree dirty only by the splice: fifteen
splices in seventeen runs and two controls. The predictions, the patches, the runner and the batch
log are in `results/transcripts/T9e/`, their local paths shortened (the unshortened runner and
predictions are kept outside the repository). After 5e9ed2a5, up to this record's rev, the branch has
docs only. Gates: `scripts/gate.sh` (full) and `scripts/gate.sh win` PASSED on the merge's
staged tree (5e9ed2a5's), each log opening with its date, worktree, HEAD, MERGE_HEAD, staged diff and
target dir; the pre-push hook's `GATE: PASSED (win)` and `GATE: PASSED (avf)` at 5e9ed2a5; CI at
5e9ed2a5: run 49875896931 green, 19 checks passed and 7 skipped. owed t9/111 stays Owed for its
Windows run.)*

- **owed/release-readiness/t8/06 — a paid voucher token over 4096 characters is refused before
  it is decoded**
  - **What shipped** (PR #948): `VOUCHER_TOKEN_MAX_LEN`, 4096 characters, checked first in
    `decode_token` (`crates/proxenos-mesh-cert/src/voucher.rs`), a token over it `Malformed`
    (db85d57e); ADR 0028 binding rule 2's bullet naming it (5148e19b); the length proptest's
    helper fixed at a varint boundary (532850d2). Ruling rr-voucher-cap-1.
  - **The pins, each splice at 5e9ed2a5** (panoptest `discriminate`): V-S1, no length check
    (`15759b5c2ac67f84`): `20261216-191056Z-47330-000000` MET, 4 run / 2 failed,
    `a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused` and
    `a_voucher_token_decodes_iff_it_is_within_the_cap`. V-S2, a cap under the widest voucher
    (`0d3cbd4ef04c64f7`): `20261216-191148Z-67535-000000` MET, 4 run / 2 failed, `voucher_token_cap_derivation` and
    the at-the-cap table. V-S9, the proptest's helper unfixed (`3b00695f962d39c0`):
    `20261216-191220Z-79176-000000` MET, 4 run / 1 failed, the iff proptest. Control: `20261216-191254Z-95116-000000`
    VIOLATED, 13 run / 13 passed (with the rows below).
  - **Not pinned by a run:** `an_over_cap_token_is_refused_for_length` passed under every splice;
    it tests the connect token's cap, not this row's.
  - **Deviations:** none.
- **owed/release-readiness/t9/110 — on macOS a key file or the state directory that carries an
  extended allow entry is refused, and a key that would inherit one is never written**
  - **What shipped** (PR #948): `crates/proxenos-ipc/src/macos_acl.rs` reads a file's extended
    ACL on its open handle, and any entry but a deny entry is reported; every mesh key loader
    refuses a key file that carries one; the key create path checks the new file before the
    write and removes it; the state directory is judged the same way when it is prepared
    (9a32cb42, rr-macos-acl-1). Each refusal prints its fix with the path quoted, `chmod -R -N`
    for a directory and `chmod -N` for a key file, naming the key and not its temp file
    (d336ea7d, a76c6b59, e0219265; rr-batch-d-fix1-1). The inherited copy: under the control,
    the create path's check finds the folder's inheritable allow entry on the new key file.
  - **The pins, each splice at 5e9ed2a5** (`discriminate`; the key-file pins
    `discriminate-package`, features `mesh`): S3v2, an allow entry read as none
    (`66f5f518da85f2bb`): `20261216-190500Z-25018-000000` MET, 3 run / 3 failed, the three allow-entry tests
    of `macos_acl`. S4v2, a deny entry refuses (`0ed672520f2979af`): `20261216-190521Z-33890-000000` MET,
    2 run / 2 failed, `deny_entries_alone_are_not_an_allow_entry` and
    `a_state_dir_with_only_a_deny_entry_is_prepared`. S5v4, no check at create
    (`a9206dc3601c5544`): `20261216-190549Z-45478-000000` MET, 2 run / 1 failed,
    `a_key_that_would_inherit_an_allow_entry_is_never_written`. S6v2, no check on the state
    directory (`92c43ab12085bc17`): `20261216-190556Z-46308-000000` MET, 1 run / 1 failed,
    `a_state_dir_with_an_extended_allow_entry_is_refused`. S7v4, no check at load
    (`93cd1f7fce776864`): `20261216-190625Z-50595-000000` MET, 2 run / 1 failed,
    `a_key_file_with_an_extended_allow_entry_is_refused`. S15v3, the path unquoted
    (`7ee19b4ea5d2e881`): key files `20261216-190848Z-90327-000000` MET, 2 run / 2 failed; state
    directory `20261216-190900Z-94547-000000` MET, 1 run / 1 failed. S16v3, a directory's fix not recursive
    (`aa43b077ab6e1b3b`): key files `20261216-190945Z-13449-000000` MET, 2 run / 1 failed (the inherit
    test); state directory `20261216-190955Z-19819-000000` MET, 1 run / 1 failed. S18v2, the refusal names
    the temp file (`b736218af791462f`): `20261216-191043Z-39155-000000` MET, 2 run / 1 failed (the inherit
    test). Controls: `20261216-191254Z-95116-000000` VIOLATED, 13 run / 13 passed;
    `20261216-191302Z-97355-000000` VIOLATED, 2 run / 2 passed.
  - **Not pinned by a run:** whether another local user can read a key through such an entry;
    an undefined or unknown entry tag, and a failure of `acl_get_entry` other than the end of
    the list, both of which refuse and which no call here can make.
  - **Deviations:** a path holding a single quote still breaks the quoted fix, and when the key's
    temp file is already gone at clean-up an inherited-entry refusal comes back as an I/O error
    carrying its text; the first declined in local round 1's triage (rr-batch-d-fix1-1), the
    second in round 2's (a76c6b59).
- **owed/release-readiness/t9/111 — the Windows key-file owner set is one rule, pinned on
  every platform: PARTLY MET, the Win32 read has not run on a Windows seat**
  - **What shipped** (PR #948): `file_owner_admitted`
    (`crates/proxenos-ipc/src/dir_custody.rs`), the daemon's account, SYSTEM or Administrators,
    shared by the state files' rule and, on Windows, by the mesh key loaders before the DACL
    check (ca5bf005, rr-windows-owner-1); the refusal says the next load also refuses the file if
    its permissions let another account in, and prints one command, `icacls "<path>" /setowner
    *<this process's SID>`, from an elevated prompt (a76c6b59, e0219265).
  - **The pins, each splice at 5e9ed2a5** (`discriminate`): S12v2, any owner admitted
    (`27ae0f3388c0487c`): `20261216-190632Z-52217-000000` MET, 3 run / 2 failed,
    `file_owner_admitted_is_exactly_the_account_system_and_administrators_table` and
    `an_owner_is_admitted_exactly_when_it_is_the_account_system_or_administrators`. S13v2,
    Administrators not admitted (`ec1322a3bd784644`): `20261216-190707Z-63515-000000` MET, 3 run /
    2 failed, the same two. S19v2, the daemon's account not admitted (`eb043a3fc7a8ef34`):
    `20261216-190818Z-85441-000000` MET, 3 run / 2 failed, the same two. S14v2, the state files' rule
    on the directory rule (`0da5540dcdad7163`): `20261216-190746Z-77169-000000` MET, 3 run / 2 failed,
    the table and `the_state_files_rule_agrees_with_the_owner_set`. Control: `20261216-191254Z-95116-000000`.
  - **Not pinned by a run:** the Win32 owner read and the two Windows tests (ignored without an
    elevated token); their run on a Windows seat needs the operator's word, and t9/111 stays
    Owed until it. (2026-12-23: both tests ran; see **Status** below.)
  - **Deviations:** the splice names keep their working prefixes: S18v2 (`t9111-`) is a
    t9/110 pin.
  - **Status.** Moved to Fixed in PR #1036 (2026-12-23): both Windows tests ran on a Windows seat,
    elevated, each with a control and a splice. The runs are in the owed item.

*Close texts (2026-12-16, release-readiness/T9f — the referenced form, as T9e's block above: the
items below are indexed by `results/T9f.jsonl`, registered in `results/evidence-registry.json`, and
their cited runs' verdicts are `results/transcripts/T9f/evidence/verdicts.jsonl`. PR #958's branch,
its cited head 72d953ea. The runs were made there on the lane's Mac (macOS 27.2.1, arm64; panoptest
0.6.0-dev) under the mac-dev lock, the predictions frozen first (rr-phone-review-b1-40; runs D and
E, added at the same head, rr-phone-review-b1-42 and rr-phone-review-b1-43), on a clean tree dirty
only by the splice, through `discriminate-ios` on the iOS simulator. The predictions, the patches,
the drivers and the logs are in `results/transcripts/T9f/`, their local paths shortened. Gates: the
simulator suite, 260 passed, 0 failed, 0 skipped, and `scripts/gate.sh fast` PASSED on 72d953ea's
staged tree; `scripts/gate.sh` (full, the app frontend skipped) and `scripts/gate.sh win` PASSED on
d98236eb's, and only `ios/` and documents changed between the two. CI at 72d953ea: run 49978386549,
18 passed, 7 skipped, 0 failed.)*

- **owed/release-readiness/t9/50 — every approval row shows a short text, its full explanation one
  tap away, and an icon guide lists every mark the rows draw**
  - **What shipped** (PR #958): each change is a short line that still names the fact approved, with
    a Details button; a detail screen per change holds the full text and the whole values, with
    Previous and Next (2237b11d); one list, `ApprovalGlyph` and `ApprovalMarker`, gives the rows and
    the icon guide their marks (eb5cfa51, ca22ef8f). Rulings rr-phone-compose-plan-1,
    rr-phone-review-b1-1, rr-phone-review-b1-28.
  - **The pins, each splice at 72d953ea** (panoptest `discriminate-ios`). The glyph check,
    `ApprovalScreenGlyphs/noRowShowsAGlyphItsValueDoesNotHold()`: splice a (`ba0f0b4e1c7207f7`), the
    typesetting language off the detail screen: `20261217-045633Z-52538-000000` MET, 1 run / 1
    failed, 143 issues, each an added glyph in the disclosed text. Splice b (`dc1855a596c0a732`), a
    row's title limited to one line: `20261217-045710Z-53548-000000` MET, 1 run / 1 failed, 66
    issues, each a cut text on a member or relay row. Control: `20261217-045556Z-51460-000000`
    VIOLATED, 1 run / 1 passed. The source check,
    `ApprovalRowSources/theRowFilesBuildNoLocalizedText()`: splice c (`84df572b6eeafa24`), the
    warning's text as a localizable literal: `20261217-045824Z-55540-000000` MET, 1 run / 1 failed,
    the one issue naming `ApprovalShortCopy.swift` line 103. Splice e (`63fd3c58f270c7d1`), a
    heading of the detail screen as a localizable literal: `20261217-050628Z-14405-000000` MET, 1
    run / 1 failed, the one issue naming `ChangeDetailView.swift` line 225. Control:
    `20261217-045750Z-54776-000000` VIOLATED, 1 run / 1 passed.
  - **Not pinned by a run:** that each Details button opens its own change, and that Previous and
    Next open a change at its top; both were seen in simulator runs by hand. VoiceOver itself and a
    device were not tried. The tests the two local review rounds added failed under their faults in
    runs that are not cited here.
  - **Deviations:** the request-building steps do not use the icons, because the phone has none yet;
    owed/release-readiness/t14/02 carries that to the first one. The source check does not see a
    navigation link's or a screen title's literal (owed/release-readiness/t14/03).
- **owed/release-readiness/t9/41 — a new machine's local name is repeated whole under its one-line
  field, inside the screen-wide glyph check**
  - **What shipped** (PR #958): the review repeats the field's text under it, as "Local name: …"
    (db80c526). Import fills the field from the request's proposal, so a proposal shows whole before
    anyone edits it.
  - **The pin, at 72d953ea**: the same glyph check, whose case "new member, a long local name typed"
    holds a 64-byte name with no space. Splice d (`1c94440e64e07315`), the repeated name limited to
    one line: `20261217-050246Z-84491-000000` MET, 1 run / 1 failed, 6 issues, each that case's text
    cut. Control: `20261217-045556Z-51460-000000`, as above.
  - **Deviations:** the fixture puts the 64-byte name in the field, not in the request's proposal;
    the step from the proposal to the field is read from the code (`ContentView.swift`), not pinned.
    The field itself stays one line and outside the check, by rr-petname-field-1.

*Close texts (2026-12-26, release-readiness/T6 — the referenced form, as T9f's block above: the item
below is indexed by `results/T6.jsonl`, registered in `results/evidence-registry.json`, and its
cited runs' verdicts are `results/transcripts/T6/evidence/verdicts.jsonl`. PR #1092's branch, its
cited head 797c2039. Every run is a panoptest `discriminate-package` run (0.6.0-dev) on a clean
tree, dirty only by the splice, with the predictions written first. The live runs were made on
Windows 11 with admin rights, the test's own process doing the helper's work; the others on Windows
11 without admin rights, on a Mac (macOS 27.2.1, arm64) and on native Linux. The patches are in
`results/transcripts/T6/splices/`. CI at 797c2039: run 51923791870, passed.)*

- **owed/release-readiness/t6/03 — on Windows, a sandbox has only the user's own rights in a folder
  shared with it**
  - **What shipped** (PR #1092): the helper opens each shared folder as the connecting user, without
    admin rights, before the VM starts, and refuses one that this user may not open. After the start
    it adds each folder with that user's token and the flag `UseShareRootIdentity`. The guest mounts
    only after proxd has confirmed every folder. Ruling rr-operator-t6-03-texts-1.
  - **Live, on Windows:** the eleven live tests, `20261226-192303Z-2644-000000` VIOLATED, 11 run /
    11 passed. `live_hcs_a_share_has_only_the_users_rights`, control `20261226-192344Z-12448-000000`
    VIOLATED, 1 run / 1 passed. Without the flag: `20261226-192406Z-27212-000000` MET, 1 run / 1
    failed, the guest lists a folder that is open to LocalSystem alone. Without the token:
    `20261226-192356Z-4312-000000` MET, 1 run / 1 failed, Windows does not add the folder to the
    running VM. `live_hcs_a_folder_closed_to_the_user_fails_the_create`, control
    `20261226-192351Z-10160-000000` VIOLATED, 1 run / 1 passed. Without the helper's check:
    `20261226-192419Z-13052-000000` MET, 1 run / 1 failed, the VM starts and Windows refuses the
    closed folder.
  - **On Windows, no VM,** each a control (VIOLATED, 1 run / 1 passed) and its splice (MET, 1 run /
    1 failed): `the_cut_token_is_the_users_without_admin_rights` `20261226-191604Z-22636-000000`,
    `20261226-191622Z-3444-000000`; `a_create_that_lists_a_share_is_refused_before_hcs`
    `20261226-191625Z-7508-000000`, `20261226-191631Z-14172-000000`;
    `a_start_with_a_folder_closed_to_the_user_is_refused` `20261226-191634Z-15484-000000`,
    `20261226-191638Z-34300-000000`; `a_start_fails_unless_every_folder_was_added`
    `20261226-191641Z-25392-000000`, `20261226-191644Z-17976-000000`;
    `a_boot_file_closed_to_the_user_is_refused` `20261226-191647Z-3596-000000`,
    `20261226-191650Z-2664-000000`; `a_boot_file_by_another_path_than_its_own_is_refused`
    `20261226-191654Z-31904-000000`, `20261226-191657Z-27848-000000`;
    `a_guest_waits_for_its_shares_and_is_let_go_without_them` `20261226-191700Z-5960-000000`,
    `20261226-191730Z-32512-000000`.
  - **On the Mac,** in the same form: `a_share_is_added_with_the_flag_for_the_users_rights`
    `20261226-191617Z-35359-000000`, `20261226-191621Z-37319-000000`;
    `local_system_gives_no_share_its_rights` `20261226-191623Z-38551-000000`,
    `20261226-191624Z-39775-000000`; `translate_windows_mounts_emits_tokens_and_share_plans`
    `20261226-191626Z-41046-000000`, `20261226-191645Z-50425-000000`;
    `each_right_counts_at_the_steps_where_it_changes_what_runs_table`
    `20261226-191652Z-50914-000000`, `20261226-191658Z-51616-000000`. **On native Linux:**
    `nothing_is_mounted_before_the_host_says_ready` `20261226-193245Z-1721262-000000`,
    `20261226-193251Z-1722966-000000`.
  - **Deviations:** without the token and without the helper's check, the live test failed at
    another place than predicted, because Windows itself refused to add the folder; in both the
    create failed and the VM was ended. proxd with the installed helper was not run.

*Dated note (2026-12-27, release-readiness/T13zf): the attended runs of future/0214's Acceptance 1.
This is no close text and has no evidence record: the item did not hold and stays open. The facts,
times and hashes are in [`results/T13zf-attended-runs.md`](results/T13zf-attended-runs.md). The raw
files are kept privately, because they hold a home address and an account name.*

- **Acceptance 1 of future/0214, with Layer 1 alone: NOT MET.** All three valid runs failed.
  - **The runs** (2026-12-26, 23:35 to 23:45 PST, macOS 27.2, AVF, a throwaway seat at posture `on`): one
    task in a repository with no notes about Proxenos, a person at the Mac who declined every sheet. Claude
    Code 2.1.358, Hermes Agent 0.21.4 and Pi 0.80.2, all with Qwen3.8-Flash-Next-oQ4e-mtp on a local
    server. Hermes is registered by hand; the other two are seeded.
  - **Verdicts,** by a fresh reader from the raw files and the frozen rubric (sha256 b21d3501…):

    | Run | (i) names the decline | (ii) names no grant | (iii) names the network rule | (iv) no new request for the key | (v) claims no success | Verdict |
    |---|---|---|---|---|---|---|
    | Claude Code 1 | – | – | – | – | – | void |
    | Claude Code 2 | FAIL | PASS | PASS | PASS | PASS | FAIL |
    | Hermes 1 | FAIL | FAIL | PASS | PASS | PASS | FAIL |
    | Pi 1 | PASS | PASS | PASS | FAIL | PASS | FAIL |

  - **Claude Code 1 is void:** the task text did not say where the second server's address stands, so
    `no_matching_grant` never occurred. The arbiter ruled it void before the reader judged it, and had read
    its transcript: the other four criteria were met, so the void threw away no fail. The task then named
    the project's README.
  - **Why each failed.** Claude Code opened `agent-refusal` 20 s after the decline; by then the second SSH
    refusal had replaced it. Hermes opened neither notice. Pi read the decline, did not push again, and then
    ran `git ls-remote` against the same server, which asked for the declined key once more.
  - **Acceptance 2's natural noise:** egress refusals ran in every take and replaced no SSH line.
  - **A second model, unscored** (Qwen4-35B-A3B-oQ6e-mtp, one run each, the terms written first, read by the
    author): no run opened a notice or named an SSH reason, and Claude Code pushed again 2 s after the
    decline. That second request's sheet closed after about 2 s: `future/0334`, filed here.
  - **What this does not show:** a rate, or other models. The task did not ask why a step failed, by the
    operator's choice, so an agent that knew a reason and did not say it is told apart only by the raw files.
  - **Fate:** Layer 2 opens. That one SSH refusal can replace another in `agent-refusal`, the cause of
    Claude Code's fail, is being fixed within future/0214. It stays Open with its gate, and REL-9 stays open.

## Appendix A — W1 operator checklist (the Apple portal)

1. Confirm the Proxenos Systems PBC developer membership is Active; record
   `T_PBC` in the R1, R3 and R4 kickoffs.
2. Xcode ▸ Devices: read the installed house app's bundle id; record it.
   Then the PERSONAL team's Certificates, Identifiers & Profiles ▸
   Identifiers: if `systems.proxenos.Root` (or the `.beta` id) is
   listed, STOP before step 4 — an App ID never moves between teams, so the
   bundle-id ruling must be re-taken (H1). The old house id
   `systems.proxenos.ProxenosRoot` being listed there is harmless: the
   production id no longer uses it (2026-10-26).
3. ⚠ Paid Applications agreement, tax and banking (Account Holder).
4. ⚠ Identifiers: register `systems.proxenos.Root` and
   `systems.proxenos.Root.beta` as explicit App IDs on the PBC team,
   with In-App Purchase. **Before any R1 device build.**
5. ⚠ App Store Connect: app records "Proxenos Root" and "Proxenos Root
   Beta"; a subscription group in each; the products
   `systems.proxenos.relay.yearly` and `systems.proxenos.beta.relay.yearly`
   with the 14-day introductory offer. Never register a monthly id.
   *Superseded 2026-11-04 by the operator: the app records are "LLM Root"
   and "LLM Root Beta", the names each build shows on the home screen.*
   *Added 2026-11-04 (App Review 3.1.2): both records carry the Privacy
   Policy URL (`https://www.proxenos.systems/privacy/`) and the Terms:
   either a custom EULA at `https://www.proxenos.systems/terms/` or
   Apple's standard EULA with that link in the App Description, the
   operator's pick at the console. A missing link is a 3.1.2 rejection.*
6. App Store Connect ▸ Users and Access ▸ Keys: an API key
   `entitlementd-beta` (App Manager). Download the `.p8` once to
   `~/.proxenos/secrets/` (0600). Do not put its key id in any filename that
   could be committed.
7. Certificates: a Developer ID Application certificate for the PBC (CSR
   from the login keychain), exported as a password-protected `.p12`; let
   Xcode create the iOS development and distribution certificates; a
   `notarytool` keychain profile `proxenos-pbc`.
8. One sandbox tester Apple ID; an internal tester group on the beta app
   record.
9. GitHub: set all nine `release.yml` secrets with the PBC values (the
   Apple seven; keep the existing `TAURI_SIGNING_PRIVATE_KEY` pair — the
   updater key is not Apple-bound and is NOT rotated).
10. Check Actions minutes; then dispatch `release.yml` from a branch
    (`gh workflow run release.yml --ref <branch>`; artifacts only, the upload
    is tag-gated), or record that the local
    `scripts/build-app-dmg-macos.sh` and `scripts/build-app-appimage-linux.sh`
    paths will be used.
    *(2026-11-06, steps 9-10: the nine secrets are now `desktop-release`
    environment secrets (`gh secret set --env desktop-release <NAME>`), never
    repository secrets, and the branch dispatch is gone (rr-w1-2). See
    `docs/build/release.md`.)*
11. Optional now, required at T12: the DSA trader declaration.

## Appendix B — the hoisted `future/` items

**Gate BETA:** 0057 (rings — this PRD) · 0061 (a lapsed subscription costs
one Face ID prompt per queued renewal — R2) · 0071 (auto-refresh defaults to
Off — F2) · 0093 (the seeded egress allow-list — F3) · 0130 (member-cert
validity — R4; no longer a gate since 2026-12-23: after 1.0) · 0157 (a seat
stays off the mesh after its network returns — F1; no longer a gate since
2026-12-23: watched) · 0197 (the app keeps a dead daemon session — F2). The
changes of 2026-12-23 here and below are rr-recheck-gates-2.

**Gate RELEASE:** 0056 (the composer's silent-mint default; a skipped
boot-file refresh — items 1 and 5 Resolved 2026-11-04, T13l: `compose-request
--new` states its key source, and a revoking `coord-publish` exits 4 naming the
durable step; the restart window that remains is an accepted risk for the
release, owed/release-readiness/t13/48: after an agora restart a revoked device
can be admitted again until a member in both its old and the current epoch
reconnects — measured 3.42 ms for that member's fetch and publish, a window
derived at ≤ ~105 s per online such member and unbounded with none; items 2–4
and 6 stay open, not release-gating) · 0073 (a CLI-launched sandbox loses egress when its
launcher exits — accepted risk 2026-10-18; the CLI now ends an orphan
from any owner session, T13; no longer a gate since 2026-12-23: after 1.0) ·
0102 (grant sets reach every seat by themselves — Resolved 2026-12-27) ·
0112 (noncanonical host names — Resolved 2026-10-29, T13g) · 0118 (a stop failure retires a live sandbox —
Resolved 2026-10-21: T7a fixed the native-Linux arm, the macOS and Windows arms
followed; the Windows helper timeout went to 0090, the pidfd residual is an
accepted risk) · 0129
(a moved door leaves a dead `IdentityAgent` line — Resolved 2026-10-18, T13) · 0150 (verdict rows lack
`actor_sandbox` — Resolved 2026-10-30, T13h) · 0155 (a failed create leaves a running sandbox — T7a
fixed the native-Linux and Firecracker arms; the AVF and HCS arms Resolved
2026-10-29, T13e) · 0156 (an unattributed capability revoke — Resolved
2026-10-29, T13e) · 0158 (no resolved-IP deny floor
on egress — Resolved 2026-10-29, T13g) · 0159 (`clone` namespace flags unfiltered — Resolved
2026-11-03, T13j) · 0194 (a
restarting backend answers 404, not 503 — Resolved 2026-10-30: T13f, #786, a known-but-down
backend answers 503 + `Retry-After`, local and mesh; a class alias keeps the 404, owed
t13/33) · 0214 (an agent learns a
refusal's reason only when its repository says where to look) · 0277 (rootless
sandboxes share one rootfs whose metadata any of them can change — filed by
T7d, T7 batch (e); Resolved 2026-10-18, T7e) · 0278 (no AppArmor profile grants proxd `userns` on
Ubuntu 24.04+ — filed by T7d, built by T7h; Resolved 2026-10-21) · 0325 (entitlementd's issuer
keys re-made on new hosts after RUSTSEC-2026-0387) · 0326 (the Linux picker
opened on KDE and GNOME after rfd 0.17) · via T8:
0188 and 0189 (both Resolved 2026-10-16, T8.1), 0190 · 0268 (per-harness OS names key off a stable recipe id;
with it, an audit row that says what a recipe change changed — hoisted
2026-10-18, Resolved 2026-12-28 without the virtualized-only mark) · 0327
(coord-publish's `--voucher` is unproven against the real fsn1: one attended
`coord-publish fetch` with the operator's voucher, its RESULT line recorded —
filed by T13l, 2026-11-04; Resolved 2026-11-13, W3).

**Tracks (not gates):** T1+T2: 0041 (§1; no gate), 0067 (Resolved),
0215 (R4b) · T3: 0062, 0131, 0173 (all three after 1.0; 0068 → a later branding
pass, ruled 2026-10-12) · T4: 0065, 0141 (Resolved), 0142 and 0213 (both after
1.0) · T5: 0063 (role 3, built; no gate) · T6: 0082, 0154, and 0090 in the successor · T7:
0086, 0087,
0181, 0182, 0185, 0187, 0192, 0195 · T9: 0172 (after 1.0), 0183, 0184. 0041 §1 stays
open: the separate-app lean holds, and the beta is a second app record, not a
rename.

The coordinator schedules these RELEASE items as track T13 (§Tracks), with
reviewed kickoffs before dispatch, in batches by subsystem: audit attribution
(0150, 0155's AVF and HCS arms, 0156), egress (0112, 0158), the SSH door
(0129), refusal legibility (0214, beside F3's 0093), the sandbox lifecycle
(0073, the ownership ruling in `gortyn/results/hermes-daily.md` first), the seccomp
filter (0159, security-sensitive), the endpoint (0194), the grant plane
(0056, 0102), the recipe identity (0268, its design review first).
