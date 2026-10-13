# PRD: release-readiness UX — the desktop app (T4) and Proxenos Root pass 2 (T3)

> **Status:** PLANNED (written 2026-10-12/13 by the release-readiness T4
> session 1, Fable 5.1, in `release-readiness/t4-ux-desktop`; the operator
> ruled every item in the design window of 2026-10-12 19:30 – 2026-10-13
> 04:25 PDT, recorded verbatim in the session's board and summarized in
> §Locked decisions). Anchors at `main`
> `e0aaeea667f802a5b0e2e7b38c65c54aca93154e` (after #607; F3 #596 and T3
> pass 1 #594 included). Every mechanism is a HYPOTHESIS until a builder
> measures it; the Fable design review is next (§Session plan).
>
> **Read with:** the release-readiness PRD
> ([README.md](README.md)) §T3, §T4, §Defaults, §Session plan;
> `future/0065`, `0068`, `0141`, `0142`, `0213`, `0236`;
> [`docs/plan-template.md`](../../plan-template.md);
> `.claude/rules/app-frontend.md` and `app-distribution.md` (no-CLS; the app
> has no authority). Mockups: [`ux/`](ux/) (self-contained HTML, light and
> dark, the real `app.css` inlined at the anchor).

## Thesis

The desktop app is correct and unfriendly: ten shipped panes, seven of which
open with a 30–87-word paragraph; three names for one sandbox tier; four
nouns for one machine; no icon set, no dark scheme, 85 raw colour literals;
a Grants pane whose "inert" badge has been false on a Mac since
gortyn/phase-6; a Recipes launch that asks for the same two folders every
time. Before the public release (T4 is Gate RELEASE) the app gets ONE
vocabulary, ONE lede per pane with the long text out of flow, tokens and a
dark scheme, and five pane fixes — all of it restyling and app-local state,
none of it new authority or new wire: every permanent candidate was put to
the operator beside its cheapest alternative and the cheapest won
(§Warrant).

## Why now

- The testers get desktop builds at BETA (README §Defaults) and the public
  gets them at RELEASE; the copy they read is the copy that ships.
- F2 (#593) and F3 (#596) finished the behaviour T4 restyles (the masthead
  dot, the wildcard badge); the Recipes and Fleet panes are now still.
- 0065, 0141, 0142, 0213 each block T4 by their headers; 0068 is re-pointed
  to a later branding pass (ruled 2026-10-12).

## Locked decisions (the operator's rulings, 2026-10-12)

### The Warrant set (mockups `ux/warrant.html`)

1. **0142 — the cheapest, plus a version guard (option C).** The app's
   editor gains the CLI-only fields (model, credential, agent forward
   target, SSH destinations); `recipe get` prints the full descriptor
   (`extra_env`, `limits`); a save still re-registers under a new id and the
   editor SAYS so beside Save (a stated limitation; options 1 + 4, a
   daemon-side update and stable ids, stay in `future/0142` as the
   remaining fix, not a release gate). **Option C, ruled 2026-10-13** ("I
   mean C seems like the right thing to do if we have versioning and
   upgrades are intended to be easy to do"): the app refuses to SAVE a
   recipe while its own version differs from the daemon's — Save disabled
   and a plain line naming which side to update — because a mismatch in
   EITHER direction silently drops fields (prost drops unknown fields, so
   the app cannot even detect them). The guard is exact-version equality,
   compared in the app core from `daemon_version` (Ping,
   `app/src-tauri/src/types.rs:25-26`, `proto/ipc.proto:712`) against the
   app's own version; `daemon_version` absent means refuse. No rule weaker
   than equality is citeable: nothing on the wire versions the recipe
   descriptor, and the app and daemon ship as one bundle, one version. No
   new IPC body. (In session, 2026-10-12: "A: Good with the default.")
   **Stated limitation (2026-10-13):** C guards the save moment only. A
   stored recipe that predates a daemon field is read with that field's
   default, as today (the seeded rows have their reseed rule; older
   operator rows the documented remove-and-register path); no migration of
   stored descriptors is built (a repair path is permanent mechanism, and
   it is needed only if a default ever changes meaning). **Recorded as an
   option, not built:** stamping the daemon version on the recipe row at
   save (a new stored field — permanent) so the app can say "last saved by
   0.28.0" and name the fields to check; it sits in `future/0142` beside
   options 1 and 4.
2. **0213 — the records half only.** A "Signing keys" section pivots the
   tag-99 records the Grants pane already decodes; keys no record covers are
   not listed and the pane says so. No new read. ("B: Good with the
   default.")
3. **0068 — a later branding pass.** T4 renders the key-binding words and a
   `rotation pending` badge on "This seat" (both derivable from the status
   read); the symbolon seam, its domain label and vectors are NOT T4's and
   NOT wave 4's: 0068's Trigger line is re-pointed at "a deeper branding
   pass" after the release. ("C: Good with the default - symbolon will be
   introduced later in a deeper branding pass.")
4. **0141 — option A in the build; B designed here, open.** The Recipes
   pane remembers the last workspace and harness folder per recipe
   (app-local; never in a recipe row, never in `config.toml`). B (a
   proxd-managed harness home) is designed in §Alternatives with its three
   decisions left to the operator. ("D: Good with the default for now as
   long as it's remembered.")
5. **0045 — stays Open.** The relay-selection UI is redesigned (§Fleet, E)
   in a way that does not depend on the mechanism: an A′ build later changes
   one button and one verb. ("E: …" — the workflow itself is pending, below.)

### The framing set (Q1–Q12, "Looks good.")

- Q1 this file, linked from README §Tracks (T3, T4) and `docs/prds/README.md`.
- Q2 nothing hidden on the desktop (its only subscription line is the Fleet
  relay label, `app/src-tauri/src/fleet.rs` `classify_gate`); the phone's
  subscription page is a T3/T8 question (§T3 pass 2), R1's compile-time
  ring named as the cheapest vehicle if hidden.
- Q7 `rotation_pending` derived in the app core from the mesh status read:
  the reply already carries `local_capability_pubkey` (`proto/ipc.proto`
  field 9 of the status reply); the app DTO `MeshStatusView` gains the key.
  No IPC change — a fact, not a hypothesis.
- Q8 the wildcard warning ships in #596 from the app core's
  `wildcard_note`; T4 restyles the badge only (same slot, text, popover).
- Q9 the dark scheme follows the OS (`prefers-color-scheme`); no Settings
  toggle; the Terminal pane keeps its fixed dark host under both themes.
- Q10 two builders: "system" (tokens, icons, dark, ledes, vocabulary,
  Settings, Onboarding, Routing) lands first; "panes" (Grants, Recipes,
  Fleet, 0213) follows by merge.
- Q12 mockups are static HTML on the real `app.css`, committed
  self-contained under `ux/`; PNGs if the operator captures any.

### E — the relay-selection workflow (ruled 2026-10-13; mockups `ux/relay-compare.html`, `ux/relay-task.html`)

Three Opus design passes (truth-first, task-first, reader-first) agreed on
the frame and the operator ruled the flow:

- **Option 2, review-then-commit.** The operator ticks and unticks relays;
  nothing is written. The reserved slot under the table lists the draft
  ("2 changes not saved · Start using beta (Undo) · Stop using fsn1
  (Undo)") with **Save and restart now** (one confirm when sandboxes run),
  **Save, restart later** and **Discard changes**, and the cost line
  "Restarting ends every running sandbox and terminal on this seat" (the
  live counts only if the builder finds the sandbox read cheap).
- **One Status column** replaces the `selected`/`effective` pair; the
  running-health badges keep their byzantion/10.5a words in a Health
  column. Columns: Use · Relay · Status · Health.
- **Pending states render in the relay's own row**, as `Pending addition`
  and `Pending removal`; BOTH use the warn colour, never the error colour
  (red means a fault in `app.css`; a pending-removal row may carry a real
  red Health badge; the ceremony dialog's red marks a signed fleet-wide
  change). The edge cases from the truth-first pass are Status values too:
  `Not authorized` (a saved name the fleet dropped; a restart changes
  nothing), `Waiting for relay list` (the bootstrap window), `Pending
  restart` (a seat that started with no relays, the 0→n floor).
- **A later visit** shows `Relay changes pending` with "N saved changes
  take effect at the next restart", **Restart now** and **Undo saved
  changes** (a write of the running selection back, no restart); the Fleet
  nav item carries a dot meanwhile. The state is the file compared with
  the running daemon's echo, so it survives closing the app.
- The Restart button exists only for an app-managed daemon; otherwise the
  slot says the app cannot restart this daemon. The "Named selection"
  radio goes: every box ticked means the key stays absent.
- A′ (0045) would change only the primary button's verb and drop the cost
  line, so this UI does not depend on the mechanism; 0045 stays Open.

### The design rulings (2026-10-13; mockups `ux/system.html`, `ux/nav.html`, `ux/panes.html`)

- **D1.** Each pane opens with one ≤ 12-word lede and an **(i)** bubble
  that opens a right-hand **About** sheet carrying the pane's long text
  verbatim; no inline paragraph under the h1.
- **The (i) rule (general).** Explanatory text beside a badge, cell,
  control or heading goes into an (i) glyph with hover and screen-reader
  text; a pane's long form lives in its About sheet; inline hint paragraphs
  go. Every mockup was re-cut to this rule.
- **D2.** Nav icons plus status glyphs, hand-authored SVGs under
  `app/src/lib/icons/`, each with an accessible name. The logo is a plain
  filled circle `#007BA7` (no split, no diamond) in `Symbolon.svelte`,
  `favicon.svg` and the Tauri icon; iOS the same circle; the symbolon
  artwork stays in `proxenos_branding/`.
- **D2b, the nav.** Grouped by what the operator does: **Run** (Sandboxes,
  Terminal) · **Models** (Pools, Routing) · **Fleet** (Fleet, Grants,
  Credentials) · **Daemon** (Status, Settings). "Sandbox Recipes" becomes
  "Sandboxes". ("Host" was rejected for the group name: it collides with
  egress hosts.) **Setup leaves the nav**: the rail's bottom slot shows a
  prominent **Setup** button while no daemon connection exists and the
  connection dot once one does; a fresh install still lands on Setup, and
  Status offers "Run setup" until onboarding is marked done.
- **D3.** OS-follow dark scheme; the draft tokens stand (the light
  ok/warn/brand text darkens to clear 4.5:1; the dark badge tints are
  `color-mix`, not fixed `rgba`); one `--changed` token for the ceremony
  diff.
- **D4.** "virtualized" / "container" / "seat". The **Kind column is
  removed everywhere**; on Linux a sandbox running in a container carries a
  warn glyph in a reserved slot with hover and screen-reader text ("Runs in
  a container, sharing this seat's kernel. A virtualized sandbox needs
  /dev/kvm and Firecracker."); nothing on macOS or Windows. Whether the
  container tier becomes opt-in on Linux is `future/0237`'s question for T7
  or an ADR session, not T4's.
- **D5, the Grants matrix.** The 109-word enforcement string becomes a
  matrix read positively, "A covering grant is …": rows inference egress ·
  ssh admission (a serving seat) · ssh signing, this seat's key · ssh
  signing, forwarded from a peer seat · **Human in the loop** (an
  allowance); columns off · audit · on; cells `allowed` (grey: goes
  through, the grant plays no part) · `logged only` (blue) · `required`
  (green), coloured like the posture badges; the human-in-the-loop row
  reads `no ask` · `logged, no ask` · `ask`. In-cell asides are (i)
  glyphs. The `off` cell of that row comes from the code
  (`approval.rs`: "posture off, signing is not evaluated and nothing
  asks"), not from the ruled string; the one line kept under the matrix
  is "The set read back here is what those seats enforce."
- **D5, the inert badge.** The stale "approval unavailable — inert" text
  goes. A record with `human_in_loop` shows `human in the loop` plus the
  matrix word for this seat's posture (`ask` / `logged, no ask` / `no
  ask`) and an (i): "At on, a sign this record covers asks the person at
  this seat to approve, with whatever factor this seat has enrolled; if
  none is enrolled the sign is refused. This pane does not read which
  factor, if any, is enrolled here." **Factor-neutral copy everywhere:**
  no badge, gloss or cell names Touch ID, YubiKey, Windows Hello or a
  platform (gortyn/phase-7 and the phase-8 successor read the same). Cards
  show the full grant id; the card header is a wrapping row (one line when
  wide, badges reflow below when narrow, nothing overflows).
- **D6, the launch dialog.** One picker: the **workspace** (remembered per
  recipe, app-local; placeholder "no folder chosen"; optional on the
  Firecracker/HCS tier per its (i), where leaving it gives the sandbox its
  own empty folder). **The harness home is not a dialog field**: the app
  core supplies `~/.proxenos/<recipe>/harness` where the tier binds it
  (created on first launch, kept between launches; `~/.proxenos` is NOT the
  state dir, so N12 does not warn); the CLI's explicit mount path is the
  override; the dialog's (i) says where it lives, and on Firecracker/HCS
  that it stays inside the VM and is not kept. A reserved warn line names a
  running sandbox of the same recipe (the shared-home caveat). 0141: option
  A+ in T4; B's lock and the VM-tier bind stay B's open decisions.
- **D6, the egress list.** The wildcard badge is a bare warn triangle in
  its reserved slot whose hover and screen-reader text carry the core's
  full `wildcard_note` (one rule, one text, #596). The outside-any-group
  callout (`future/0236`) is **(c), both**: a per-row `not in any group`
  tag in the row's slot, and a summary line under the group bars ("N hosts
  below are in no provided group" + an (i)). The "where" note names the
  group a covered host belongs to. Host inputs are one width. The #596 hint
  paragraphs under "Host groups" and "Allowed hosts" become (i) glyphs on
  the headings.
- **D7, Fleet.** Members render by their **confirmation words** by default
  (`proxenos_mesh_cert::confirmation_words`, ADR 0030 d4 — the same words
  the phone shows for the same seat; no store, no sync), raw uuid on a
  toggle (an app-local preference); the optional operator label (0065)
  stays as a third layer in the Tauri app-data dir as JSON. "This seat"
  gains the key-binding words and a `rotation pending` badge (Q7). No
  "ask each seat its name" sync: a self-asserted name is unverified
  (display trust, ADR 0030 d4), a new wire surface, partial by nature, and
  a ZDR pass; the phone-signed name binding remains 0065's trigger. The
  ceremony compose preview is untouched.
- **D8.** A four-step rail (Connect the daemon · Register a local engine ·
  Add a hosted provider · You're ready); "How Proxenos works alongside your
  engine" moves into the About sheet; the builder posts screenshots of the
  rail's states in the PR.
- **D9.** Switches with the state word for Launch at login and the local
  endpoint; Auto-refresh stays a select; Software updates a version line +
  Check; About unchanged.
- **D10.** The dry-run explain becomes a three-stage funnel (pools serving
  the target → survived the hard filters, with the eliminated pools and
  their filter → ranked), always rendered; the factor bars stay under the
  ranked list. Builder fact to verify: whether the explain reply carries
  eliminations on a decided path.
- **D11.** The **Signing keys** table (0213's records half) sits at the top
  of the Grants pane: Key (name, fingerprint in chunks) · Records · Covers ·
  Would it ask here? (the matrix words); keys no record covers are not
  listed and the heading's (i) says so.
- **D12.** Nothing hidden on the desktop. **D13.** 0045 stays Open.
- **Resize.** Every restyled pane is checked at a narrow and a wide window:
  no horizontal overflow, headers reflow as designed (a build proof).

## Warrant

No permanent mechanism. Five candidates were put to the operator beside
their cheapest alternative BEFORE any field name (the board's W-A…W-E,
mockups `ux/warrant.html`); the cheapest won in every case (§Locked
decisions 1–5). What ships is copy, tokens, icons, a colour scheme, two
app-local stores (§Data inventory) and derivations of reads the app already
makes. The one wire-adjacent change is a DTO field (`MeshStatusView` gains
the local capability key the reply already carries): a generated binding,
not a protocol change.

## Data inventory

| Stream | Where it lives | Form | Retention |
|---|---|---|---|
| 0065 display names (`device_uuid → label`) | app-local (store TBD: the Tauri app-data dir as JSON, or `localStorage` beside the Setup flag — a builder choice flagged in the kickoff) | plaintext, this box only | until the operator clears it; never distributed, signed, or shown in the compose preview |
| 0141 A remembered folders (`recipe name → {workspace, harness}` host paths) | the same app-local store | plaintext host paths | until cleared or the recipe is removed in the app; never in a recipe row or `config.toml` |
| the mockups | this repo, `ux/` | HTML | with this PRD |

## Custody

None. No key material; the words and the rotation badge derive from public
keys on a read.

## Approval surface

No signed format changes and no change to what a human authorizes. The
phone remains the approval surface; the app's composer stays untrusted. The
Fleet restyle does NOT touch the ceremony compose preview
(`FleetPane.svelte` `composePreview`, uuid-only): 0065's labels render
beside a uuid in the peers table and never in the preview. 0213's "would it
ask" column is a read of posture and platform, never authority, and the
Grants pane's inert badge is re-worded to what the read supports (§Grants).

## Disclosure

This PRD: no user-visible change. The build sessions: one `changelog.d/`
fragment per user-visible change (the dark scheme, the vocabulary, the
remembered folders, the Grants matrix and badge, the relay workflow, the
Signing keys section, the outside-any-group callout); the tester notice
(`docs/beta/README.md`, created by the beta ring's onboarding session if it
does not exist by then) names the dark scheme and the vocabulary change.

## Evidence

None for this PRD. The builders: a splice per fix for the derivations
(`rotation_pending`, the remembered-folder store, the label store, the
Status column's diff), hand-run where the app has no JS unit tier (the F2
precedent: `node --test`), and clause-3 records for light + dark screenshots
of every ruled mockup, taken on a CI-green head. A measured correction of a
fact in this PRD classifies every `scripts/prose-grep.sh` hit.

## Session plan

This session (PRD + review + the two kickoffs) → the "system" builder → the
"panes" builder (takes main by merge after system lands) → T3 pass 2 (wave
4). The first push is this session's. Loops: the PR watcher (ends at the
verdict or on re-arm expiry) and the operator-status watch (ends when the
operator answers).

## Per-pane specs

Every item is ruled in §Locked decisions; the mockups are the spec:
- The system: `ux/system.html` (D1 ledes and the About sheet; D2 icons and
  the circle logo; D3 tokens, the literal → token map, the dark scheme; D4
  vocabulary), `ux/nav.html` (D2b, the N1 grouping and the Setup button).
- The panes: `ux/panes.html` (D5 the matrix, the badge, the Signing keys
  placement; D6 the launch dialog, the egress list, the callout; D7 Fleet;
  D8 the rail; D9 Settings; D10 the funnel), `ux/warrant.html` (W-A the
  editor's new fields and Save note, W-B the Signing keys table, W-C the
  words + rotation badge), `ux/relay-compare.html` and `ux/relay-task.html`
  (E, every scene).
The ruled ledes (claims fixed; the words are the operator's to re-voice at
build review): Setup "Connect the daemon, register an engine, and you're
ready." · Status "The daemon this app is connected to." · Sandboxes
"Everything a sandboxed agent gets: folders, hosts, inference, credentials."
· Pools "The model pools this seat can route to, and where they run." ·
Routing "Aliases map a requested model name to real pools." · Fleet "A
read-only view of this seat's mesh: members, peers, relays." · Grants
"Installed here, read back exactly as signed on your phone." · Credentials
"Secrets the broker holds; sandboxes get handles, never the bytes." ·
Terminal "Sessions inside sandboxes. Closing one hangs it up." · Settings
"How the app finds the daemon, and what runs at login."

## T3 pass 2 (outline; its own session after the beta)

Scope: 0062's built-in baseline safety copy (a provider decision), 0173's
dead-key recovery path, the subscription page's visibility for early
testers (Q2's phone half; R1's compile-time ring is the cheapest vehicle),
and the alert-body pass over the ~2,000 words of `LocalizedError` copy that
pass 1 left alone. 0068's ceremony half moves with the seat half to the
later branding pass. Rulings it needs: the baseline copy's claims, the
recovery path's wording, whether the subscription page is hidden at BETA.

## Alternatives considered

- **0142 options 1 and 4** (a preserving in-place update; stable ids): a
  new IPC body. Considered twice (2026-10-12; a 2026-10-13 relay for 1+4
  was withdrawn after a pros/cons pass); not a release gate. They stay in
  0142 as the remaining fix; option C (the version guard) covers released
  users meanwhile.
- **0213's keys-no-record-covers half**: a new read of the agent's keys.
  Rejected for T4; 0213 keeps it as its open half.
- **0068 in T4 or wave 4**: the label and vectors cut by a UX builder.
  Rejected: a later branding pass.
- **0141 B** (a proxd-managed harness home, persistent, per recipe), the
  operator's 2026-09-24 lean. Not built in T4; designed here for the pass
  that builds it, with its decisions open: placement per platform (not
  under the state or runtime dir, N12); `recipe delete` semantics;
  per-sandbox exclusivity (a lock at launch, or per-launch copies —
  the Hermes config race, 0141). **C** (omitted = scratch everywhere; an
  ADR 0026 d6 amendment) and **D** (derive from the workspace) recorded.
- **0045 A′**: an ADR, an RPC, a grant decision, an audit kind. Stays Open.
- **A Settings theme toggle** (Q9): rejected; OS-follow.
- **Red for pending removal** (E): rejected by all three viewpoints.
- **A "sync names" button** asking each seat its name (D7): rejected —
  display trust, a new wire surface, partial, a ZDR pass.
- **A harness-folder picker or Override in the dialog** (D6): rejected —
  the path is conventional and app-supplied; the CLI overrides.
- **"Host" / "Local host" as the Daemon group's name** (D2b): rejected for
  the egress-hosts collision.

## Open for the review

- The matrix's claims against `GrantsPane.svelte:427` cell by cell (a
  dropped claim is a ruling, not copy).
- The "panes" split: whether the relay workflow (E) is its own builder
  session (the draft state, the nav dot and the quit prompt lift state out
  of the pane).
- Whether `future/0237` (container opt-in on Linux) belongs to T7 or to an
  ADR session.

## Risks

- A lede that drops a claim is a ruling, not copy; the builders must not
  shorten past the ruled text.
- The "system" and "panes" builders both touch `RecipesPane.svelte` and
  `FleetPane.svelte` (tokens vs features): panes takes main by merge after
  system lands, and the kickoffs name the line ranges.
- The dark scheme's badge tints: fixed `rgba` of light colours go muddy on
  dark; `color-mix` per status is the fix, verified by screenshot.
- The no-CLS rule: every disclosure, badge and pending state keeps a
  reserved slot; the builders' screenshots show the before/after at the
  same scroll offset.
- E lifts state out of the Fleet pane (the draft survives navigation; the
  nav dot; a quit prompt needs a Tauri close hook): the largest single
  piece of the "panes" build; the kickoff sizes it and names the
  measurement that decides the live counts.

## Deferred (named)

- `future/0236` — the outside-any-group callout, filed Open, Blocking →
  this PRD (the operator's 2026-10-12 request); the build kickoff schedules
  it under D6.
- `future/0237` — whether the container tier becomes opt-in on Linux (the
  operator's 2026-10-13 question; design-input → T7 linux-parity or an ADR
  session; the seeded variants' pins and a CLAUDE.md line move with it).
- 0141 B's open decisions gain one: binding the harness role on the
  Firecracker/HCS tiers too, so the harness home (and a subscription
  login) can persist there.
- 0224 and 0225 (F2's follow-ups) stay Not blocking and are not T4's.

## Size and sessions

M × 2: the "system" builder (tokens, icons, dark, ledes, vocabulary,
Settings, Onboarding, Routing; est. one session) and the "panes" builder
(Grants, Recipes, Fleet, 0213; est. one to two sessions), Opus 5.5, from
the kickoffs this session drafts (`.claude/kickoff-rr-t4-system.md`,
`.claude/kickoff-rr-t4-panes.md`).

## References

- The design board (worktree-local): `.claude/design-rr-t4.md`; the
  mockups: `ux/warrant.html`, `ux/system.html`, `ux/panes.html`,
  `ux/relay-truth.html`, `ux/relay-task.html`, `ux/relay-reader.html`.
- `app/src/lib/ui.svelte.ts` (the pane list), `app/src/app.css` (the
  tokens), `app/src/lib/panes/*.svelte` (anchors in the board).
- ADR 0021 (the Fleet UI ↔ daemon contract), ADR 0034 (runtime human
  approval), ADR 0026 (writable host mounts).
