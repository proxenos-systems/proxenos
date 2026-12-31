# PRD: release-readiness UX — the desktop app (T4) and Proxenos Root pass 2 (T3)

> **Status:** T4's builders merged (2026-10-14): this PRD #617, then the
> system builder #626, the panes builder #632, the relay workflow E #635, the
> 0141 harness folder #629 and the follow-up #642, all on `main`; 0141 is
> closed, and 0142 and 0213 keep their ruled-open halves (§Alternatives
> considered), after 1.0 since 2026-12-23; what is left of 0142 is its option 2
> on the command line. T3 pass 2 (§T3 pass 2) is still planned. The rest of
> this block is the design-time status, kept as written.
> **Design status:** PLANNED (written 2026-10-12/13 by the release-readiness T4
> session 1, Fable 5.1, in `release-readiness/t4-ux-desktop`; the operator
> ruled every item in the design window of 2026-10-12 19:30 – 2026-10-13
> 04:25 PDT, recorded verbatim in the session's board and summarized in
> §Locked decisions). Anchors at `main`
> `e0aaeea667f802a5b0e2e7b38c65c54aca93154e` (after #607; F3 #596 and T3
> pass 1 #594 included). Every mechanism is a HYPOTHESIS until a builder
> measures it. The Fable design review and the two PR review rounds are
> closed. The structural review's operator answers are recorded on
> 2026-10-13; their reconciliation is tracked in §Design-review status.
> Next: verify the design handoff, merge, then the builders (§Session plan).
>
> **Read with:** the release-readiness PRD
> ([README.md](README.md)) §T3, §T4, §Defaults, §Session plan;
> `future/0045`, `0065`, `0068`, `0141`, `0142`, `0213`, `0236`, `0237`;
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
dark scheme, and the pane fixes (D5–D11, E) — all of it restyling and
app-local state,
none of it new authority or new wire: every permanent candidate was put to
the operator beside its cheapest alternative and the cheapest won
(§Warrant).

## Why now

- The testers get desktop builds at BETA (README §Defaults) and the public
  gets them at RELEASE; the copy they read is the copy that ships.
- F2 (#593) and F3 (#596) finished the behaviour T4 restyles (the masthead
  dot, the wildcard badge); the Recipes and Fleet panes are now still.
- 0065, 0141, 0142, 0213, 0236 each block T4 by their headers; 0068 is
  re-pointed to a later branding pass (ruled 2026-10-12).

## Locked decisions (the operator's rulings, 2026-10-12)

### The Warrant set (mockups `ux/warrant.html`)

1. **0142 — the cheapest, plus a version guard (option C).** The app's
   editor gains the remaining CLI-only controls (SSH destinations,
   requested isolation and signing approval policy); model, credential,
   agent brokering and forward target already have controls at the anchor.
   `recipe get` prints the full descriptor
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
   app's own version; `daemon_version` None OR EMPTY means refuse
   (`PingResponse.daemon_version` is a proto3 string with no presence, and
   the app sets `Some(…)` once connected — `app/src-tauri/src/daemon.rs:148`
   — so an absent value arrives as `Some("")`; the guard's pinning test
   covers None, empty, older, newer and equal). No rule weaker
   than equality is citeable: nothing on the wire versions the recipe
   descriptor, and the app and daemon ship as one bundle, one version. No
   new IPC body. The core checks the current connected session before the
   first mutation on **every descriptor write**: new/edit Save and
   `recipe_set_enabled`, which also removes and re-registers the entire
   descriptor (`app/src-tauri/src/recipes.rs:493-508`). Disabling the
   frontend Save button alone leaves that destructive toggle unguarded.
   (As built since release-readiness T13 (0268), 2026-10-19: the toggle
   and Save are ONE in-place `UpdateRecipe`, a compare-and-swap on the
   loaded revision; nothing is removed or re-registered, so the toggle is
   no longer destructive and the remove-and-re-register code the cited
   lines held is gone. The session and version check on both writes
   stands.)
   Keep the check and writes on the same locked session. A reconnect or
   daemon switch invalidates an open editor snapshot: keep the draft
   visible, disable Save and offer Reload; do not bless it merely because
   the new connection now has equal versions. Pin the five version cases
   at the core guard and verify neither mutation door reaches remove or
   register on refusal. UI: show both versions; tell the operator to
   update the older side, or install a matching bundle if an unfamiliar
   version cannot be ordered. Unknown/empty version never enables writing.
   (In session, 2026-10-12: "A: Good with the default.")
   **Authoring contract:** preserve the existing fields; add separate SSH
   host/port rows without rewriting HTTPS rows. Expose requested isolation
   as **Require virtualized** (`native_vm` when on, `native` when off);
   the (i) explains that off uses the seat's default, which can also run
   virtualized. This is a request, not the removed Kind column. Signing
   approval is **Refuse** (`deny`, the existing default) or **Ask at this
   seat** (`prompt`); the latter requires local agent brokering and no
   forward target, as recipe validation already requires. Keep the control
   mounted and explain an unavailable combination in its (i); do not
   silently rewrite an existing recipe's policy or requested kind.
   **Stated limitation (2026-10-13):** C guards app writes only. A
   stored recipe that predates a daemon field is read with that field's
   default, as today (the seeded rows have their reseed rule; older
   operator rows the documented remove-and-register path); no migration of
   stored descriptors is built. Equal app/daemon versions cannot recover
   fields already dropped by an older reader/writer, protect newer stored
   rows after a daemon downgrade, or distinguish different source builds
   carrying the same version string. A CLI writer also lies outside this
   app guard. A schema-preserving update remains options 1 + 4, not a
   stronger promise made by option C (a repair path is permanent mechanism).
   **Recorded as an option, not built:** stamping the daemon version on the recipe row at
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
4. **0141 — option A+ in T4; B is a separate daemon build.** The Recipes
   pane remembers the last workspace folder per recipe (app-local; never in
   a recipe row, never in `config.toml`). As ruled on 2026-10-12 this was
   both folders; D6 (2026-10-13, "A+") took the harness folder out of the
   dialog, so only the workspace is remembered and the harness home is
   app-supplied (D6). B (a proxd-managed harness home) is designed in
  §Alternatives and `future/0141`, with placement, retained homes,
  ownership and adoption ruled on 2026-10-13 (CX-Q01–05). The Linux/Windows
  `native_vm` harness bind stays deferred to measurement. ("D: Good
   with the default for now as long as it's remembered.")
5. **0045 — stays Open.** The relay-selection UI is redesigned (§Fleet, E)
   in a way that does not depend on the mechanism: an A′ build later changes
   one button and one verb. ("E: …" — the workflow itself is pending, below.)

### The framing set (Q1–Q12, "Looks good.")

- Q1 this file, linked from README §Tracks (T3, T4) and `docs/prds/README.md`.
- Q2 nothing hidden on the desktop *(2026-12-27: except an offer that is not on
  sale; `owed/release-readiness/t14/06`.)* (its only subscription line is the
  Fleet relay label, `app/src-tauri/src/fleet.rs` `classify_gate`); the phone's
  subscription page is a T3/T8 question (§T3 pass 2), R1's compile-time
  ring named as the cheapest vehicle if hidden.
- Q7 `rotation_pending` is derived in the app core from the mesh status
  read. Compare the live **pair** `(endpoint_id, local_capability_pubkey)`
  with `(endpoint_id, capability_pubkey)` in this seat's own `members`
  entry. The endpoint is already in the DTO; the local capability key is
  already in the reply (`proto/ipc.proto`, status field 9) and needs an
  app projection. Comparing only capability keys misses an endpoint-only
  rotation while incorrectly showing a matching binding. Decode to raw
  bytes and compare BOTH components; never compare the presentation words.
  The daemon reports this seat's `device_uuid` only by the LIVE endpoint,
  so after an endpoint-only rotation it is empty: the own row is then the
  one carrying the live capability key (unique in a snapshot), and the
  state is `rotation pending`. A valid live pair that no installed member
  carries is `not in the installed set`, shown with its live words: tag 98
  cannot tell a seat not added yet from one whose both keys changed, and
  the words are what the phone compares before approving the ceremony
  (operator rulings 2026-10-14, "Yes, do that." and "That's a good catch.
  Do the proposed fix."). A missing key or invalid key material on either
  side yields unknown (`Key binding unavailable`), not false/matched, with
  no words; mesh disabled has no comparison. Capability keys are 32-byte Ed25519 points validated by
  `proxenos_mesh_cert::is_valid_capability_pubkey`; the SEC1 comments at
  `proto/ipc.proto:343` and `types.rs:942` are stale facts, not a new wire
  format. Pin equal pairs, endpoint-only change, capability-only change,
  endpoint-only rotation with no reported uuid (rotation pending), absent
  member and both-keys-changed (not in the installed set), absent key,
  malformed key and mesh-off cases.
- Q8 the wildcard warning ships in #596 from the app core's
  `wildcard_note`; T4 restyles the badge only (same slot, text, popover).
- Q9 the dark scheme follows the OS (`prefers-color-scheme`); no Settings
  toggle; the Terminal pane keeps its fixed dark host under both themes.
- Q10 three builders (two as framed; the third by arbiter ruling 6, an
  operator check): "system" (tokens, icons, dark, ledes, vocabulary,
  Settings, Onboarding, Routing) lands first; "panes" (Grants, Recipes,
  Fleet's words/labels/rotation badge, 0213) and "relay" (E) run in
  parallel after system (operator ruling, 2026-10-13 morning).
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
  column *(2026-12-27: except "not subscribed", which now reads "no access";
  `owed/release-readiness/t14/06`.)* Columns: Use · Relay · Status · Health.
- **Pending states render in the relay's own row**, as `Pending addition`
  and `Pending removal`; BOTH use the warn colour, never the error colour
  (red means a fault in `app.css`; a pending-removal row may carry a real
  red Health badge; the ceremony dialog's red marks a signed fleet-wide
  change). The edge cases from the truth-first pass are Status values too:
  `Not authorized` (a saved name outside the current fleet list; a
  restart does not authorize it), `Waiting for relay list` (the bootstrap window), `Pending
  restart` (a seat that started with no relays, the 0→n floor).
- **A later visit** shows `Relay changes pending` with "N saved changes
  take effect at the next restart", **Restart now** and **Undo saved
  changes** (a write of the running selection back, no restart); the Fleet
  nav item carries a dot meanwhile. The state is the file compared with
  the running daemon's echo, so it survives closing the app.
- The Restart button exists only for an app-managed daemon; otherwise the
  slot says the app cannot restart this daemon. Save remains available
  without a restart; explain that its owner must restart it. The "Named
  selection" radio goes: an explicit edit selecting every authorized box
  chooses the absent-key default. Never normalize a saved explicit list
  on read, or treat an empty/unknown authorized list as "all ticked".
  Show the policy change (future relays will join automatically) and any
  removed unknown names in the review before committing it.
- The no-relay consequence is **warn in the table** and **red in the
  Save-and-restart dialog** when the proposed saved set leaves no relay
  (operator ruling, 2026-10-13 morning). Pending row badges remain warn.
  Save, restart later retains the same consequence in the review; saving
  does not make the running daemon stop using relays immediately.
- A′ (0045) would change only the primary button's verb and drop the cost
  line, so this UI does not depend on the mechanism; 0045 stays Open.

#### E implementation contract (the ruled flow, including failure states)

`ux/relay-compare.html` is the authoritative scene set. The other three
relay pages retain the earlier viewpoints as design history, with a banner
pointing to the final scenes; their alternative columns/buttons do not ship.

- Keep three distinct values per connected config path: **draft D**, the
  last observed **saved selection S**, and the fresh daemon **echo R**
  (`MeshRelaysView.selection`). Compare canonical sets while preserving
  absent = all authorized versus explicit empty = none. Even an explicit
  list equal to today's authorized list differs in future-relay policy
  from absence. Authorization A, `bootstrap_active`, `effective` and
  `staged_rebind` are separate status facts, not aliases for R.
- D differs from S: show unsaved changes; per-change **Undo** restores S,
  **Discard changes** restores the whole current S. Removing an unknown
  name also stages a change; today's immediate `removeUnknown` write
  (`FleetPane.svelte:363-374`) must go. S differs from R: show saved
  pending changes, even when current authorized row membership is equal;
  name policy-only/unknown-name changes without inventing a row count.
  The nav dot is hollow for draft only, filled for saved pending; with
  both, filled plus accessible text naming both. Drafts survive pane
  navigation in RAM, scoped to the original config path/session.
- **One Status column:** a row with D/S difference shows `Pending addition`
  or `Pending removal` with (i) and accessible text saying **not saved**;
  otherwise an S/R difference uses the same badges with **saved, after
  restart**. The reserved summary shows both layers when both exist; a
  draft undoing a saved pending change must explain that fact. For rows
  with no selection difference, use `Not authorized` when outside A,
  `Waiting for relay list` in bootstrap, `Pending restart` when selected
  with `staged_rebind`, then `In use`/`Not in use` from the current echo's
  effective set. Keep authorization/bootstrap facts in the row's (i) even
  when a draft badge takes precedence. Health always comes from the
  daemon's existing classification, never from D or S. "No failure
  reported" is not proof of a subscription or successful connection.
- **Save** carries the draft's expected file revision and connected config
  identity to the app core. Under one cross-process coordination mechanism
  shared by ALL app config writers (relay selection and `http_listen`),
  re-read, compare, edit only the sanctioned key and atomically replace the
  file. The current `std::fs::write` doors in `mesh_config.rs:132-148` and
  `endpoint.rs:102-124` can truncate or lose another app's update. A changed
  file/path returns a conflict; keep D, show **File changed — review the
  current selection**, and require reload/review before retry. No silent
  last-writer-wins or blind overwrite. Coordination must survive competing
  app processes without locking a replaceable config inode. No persistent
  revision journal or new daemon config key is introduced. Manual editors
  and older, noncooperating writers are outside this serialization contract;
  re-read their changes and show the last observation honestly.
- A successful write commits D into S and clears only the unsaved layer.
  **Save and restart now** then attempts restart; failure keeps S pending,
  names the failure, and offers retry. A returned restart command is not
  proof of application: wait for a new connection and fresh R. If reconnect
  fails, say **Saved; running selection unavailable**. Never continue to
  label a last-good echo current after a failed refresh. File-read failures
  similarly mark S unavailable; disable writes/Undo that need a baseline,
  retain the draft and error in reserved slots, and offer Retry.
- **Undo saved changes** is a guarded write of fresh R back to S, without
  restart; require no unsaved draft (resolve D first), a readable file and
  fresh echo for the same config identity. It obeys the same conflict
  protocol. It is absent when only `staged_rebind` is true and S = R: that
  condition needs a restart, not a no-op file write. Do not equate a zero
  authorized-row diff with zero pending configuration changes.
- In bootstrap, config `relay_urls` supplies the running URL rows; named
  selections say `Waiting for relay list`. A saved selection takes effect
  on list arrival without restart only if it already equals R and the
  transport can apply it. S/R differences and `staged_rebind` still need
  the appropriate restart; never promise that list arrival reloads a file.
- The restart cost line is always present. Show the confirmation if a fresh
  sandbox observation reports active work, or if activity is unknown. Counts
  are optional: do not label app-owned terminal tabs as every terminal on
  the seat. If a fresh existing sandbox read is unavailable, use the generic
  cost confirmation; do not add a read solely to invent precision. An
  unmanaged daemon has **Save, restart later** and a manual instruction,
  with no restart button. Every restart path uses the same cost review.
- On a normal close that would discard D, offer **Save**, **Discard** and
  **Keep editing**. Save means save-only; a write conflict/failure keeps the
  app open. A crash loses D and never writes it. Reopening reconstructs saved
  pending state from S/R. Another window's draft stays private; its guarded
  save cannot overwrite a newer S unnoticed. Changing connections makes a
  draft stale and disables its writes until explicitly reloaded; it must
  never follow the new daemon's path. Revalidate a displayed review if the
  observed authorization/config/session changes before confirmation.

Pin the sequences above, including a saved pending removal plus a draft undo,
absent versus explicit-all, unknown-name-only differences, bootstrap with a
changed file, staged rebind with S = R, failed write/restart/reconnect, two
app processes, another config-key writer, and closing mid-draft. These are
app behavior checks; 0045's live reload remains deferred.

### The design rulings (2026-10-13; mockups `ux/system.html`, `ux/nav.html`, `ux/panes.html`)

- **D1.** Each pane opens with one ≤ 12-word lede and an **(i)** bubble
  that opens a right-hand **About** sheet carrying the pane's long text
  verbatim; no inline paragraph under the h1. CX-Q09 corrects the
  Credentials exception: retain its custody/use explanation but remove
  the absolute claim that a guest never receives bytes. Brokered use and
  deliberate environment injection have different custody; the latter
  exposes the selected value to guest processes. It crosses the existing
  post-handshake control channel, never OCI spec env or kernel cmdline.
- **The (i) rule (general).** Explanatory text beside a badge, cell,
  control or heading goes into an (i) glyph with hover and screen-reader
  text; a pane's long form lives in its About sheet; inline hint paragraphs
  go. Every mockup was re-cut to this rule.
- **D2.** Nav icons plus status glyphs, hand-authored SVGs under
  `app/src/lib/icons/`, each with an accessible name. The logo is a plain
  filled circle `#007BA7` (no split, no diamond) in `Symbolon.svelte`,
  `favicon.svg` and the Tauri icon; iOS the same circle; the symbolon
  artwork stays in `proxenos_branding/`.
  *Superseded 2026-11-04 by the operator: the logo is the static symbolon
  mark everywhere (`Symbolon.svelte`, `favicon.svg` and the Tauri icon here;
  the iOS app icons arrive with #813, blue for production and purple for
  the beta), its seam 10 units wide, as in the master artwork from this
  date (it was 6). The master artwork is now kept in the company records,
  not `proxenos_branding/`. future/0068's identity-derived seam stays
  deferred.*
- **D2b, the nav.** Grouped by what the operator does: **Run** (Sandboxes,
  Terminal) · **Models** (Pools, Routing) · **Fleet** (Fleet, Grants,
  Credentials) · **Daemon** (Status, Settings). "Sandbox Recipes" becomes
  "Sandboxes". ("Host" was rejected for the group name: it collides with
  egress hosts.) **Setup leaves the nav**: the rail's bottom slot shows a
  prominent **Setup** button while no daemon connection exists and the
  connection dot once one does; a fresh install still lands on Setup, and
  Status always offers a secondary **Run setup again** button in its
  connection card (morning ruling; arbiter ruling 5: the mockup's
  reading; "until onboarding is marked done" was the builder's addition
  and would leave a connected seat with no way to Setup). Removing its
  nav entry does not remove Setup from `PaneName` or the render targets.
  Keep the existing onboarding flag and first-install landing behavior;
  update all navigation targets when renaming Sandboxes. Check no
  connection, connected/incomplete, and connected/done; every pane remains
  reachable, with dev-only Critic retaining its existing gate.
- **D3.** OS-follow dark scheme; the draft tokens stand (the light
  ok/warn/brand text darkens to clear 4.5:1; the dark badge tints are
  `color-mix`, not fixed `rgba`); one `--changed` token for the ceremony
  diff.
- **D4.** "virtualized" / "container" / "seat". The **Kind column is
  removed everywhere**; on Linux a sandbox running in a container carries a
  warn glyph in a reserved slot with hover and screen-reader text ("Runs
  as a container on this seat: it shares the seat's kernel rather than
  running virtualized." — it states only what the row knows: a
  container-pinned recipe on a KVM host is a choice, not a missing
  /dev/kvm; wording confirmed 2026-10-13 morning); nothing on macOS or Windows.
  Whether the
  container tier becomes opt-in on Linux is `future/0237`'s question for T7
  or an ADR session, not T4's.
- **D5, the Grants matrix.** The 109-word enforcement string becomes a
  matrix read positively, "A covering grant is …": rows inference egress ·
  ssh admission (a serving seat) · ssh signing, this seat's key · ssh
  signing, forwarded from a peer seat · **Human in the loop** (an
  allowance); columns off · audit · on; cells `allowed` (grey: goes
  through, the grant plays no part) · `logged only` (blue) · `required`
  (green), coloured like the posture badges; the human-in-the-loop row
  reads `no ask` · `logged, no ask` · `ask`. The twelve cells, as mocked
  (off · audit · on): inference egress `allowed` · `logged only` ·
  `required`; ssh admission `required` · `logged only` · `required`
  (its (i): serving is the opt-in, the grant is the gate); ssh signing,
  this seat's key `allowed` · `logged only` · `required`; forwarded from a
  peer seat `required` × 3. In-cell asides are (i) glyphs, and two of
  the ruled string's claims live ONLY there, so they are not optional:
  CX-Q06 qualifies the `ask` cell's (i): when an eligible allowance alone
  covers the sign, the sandbox's approval axis is prompt, a factor is
  enrolled and the helper is available, `on` asks the person at this seat.
  A covering standing record needs no ask; absent prerequisites can refuse.
  The `logged, no ask` cell's (i) says audit spends a use only for an
  eligible would-be ask, with the axis prompt and a factor enrolled;
  no helper sheet is shown. These are posture-policy words, not a verdict
  on each installed record or a report of factor readiness. The `off` cell
  comes from the code (`approval.rs`: "posture off, signing is not
  evaluated and nothing asks"), not from the ruled string; the one line
  kept under the matrix is "The set read back here is what those seats
  enforce."
  **Amended 2026-12-27 (operator, rr-keryx-4), words and place only; the
  twelve cells say the same as before.** The matrix is a reference table,
  "What each setting does", below the live table "Other machines": plain
  words without colour, and nothing in it marks this seat's posture. It asks
  "Is a grant needed?". The rows: Use of hosted models · SSH logins from
  other machines · SSH signing for sandboxes on the machine · SSH signing
  for other machines · Asks you for approval. The words: `Not needed` (was
  `allowed`) · `Recorded only` (was `logged only`) · `Needed` (was
  `required`); `no ask` · `logged, no ask` · `ask` stay. The line under it:
  "Where a grant is needed, a machine checks the grant set that is installed
  on it." This seat's posture stands at the top of the pane, green at on and
  amber at audit and off, with one sentence or more on what is blocked; the
  old one said for audit that nothing is refused, which was untrue for
  signing for other machines.
- **D5, the inert badge.** The stale "approval unavailable — inert" text
  goes at all three sites (the table badge's hover, `GrantsPane.svelte:641`;
  the card badge "needs a person — inert", `:689`; the card's warn
  paragraph, `:698-703`), and the DTO doc on `human_in_loop`
  (`types.rs:1566-1570`, "there is no factor channel in this tree") is
  rewritten to ADR 0034's fact. A record with `human_in_loop` shows `human
  in the loop` plus the matrix word for this seat's posture (`ask` /
  `logged, no ask` / `no ask`) and the same conditional policy gloss as
  the corresponding matrix cell. The card also says in its (i): "This
  inventory does not report whether this seat can ask. The request still
  has to match the record's seat, subject, window and other constraints."
  Keep the three words unchanged (CX-Q06). **Factor-neutral copy everywhere:**
  no badge, gloss or cell names Touch ID, YubiKey, Windows Hello or a
  platform (gortyn/phase-7 and the phase-8 successor read the same). Cards
  show the full grant id; the card header is a wrapping row (one line when
  wide, badges reflow below when narrow, nothing overflows).
- **D6, the launch dialog.** One picker: the **workspace** (remembered per
  recipe, app-local; placeholder "no folder chosen"). It is required on
  binding paths; for a Linux or Windows `native_vm` recipe it is optional,
  and the (i) explains that omission gives a temporary empty workspace,
  whose files are lost when the sandbox ends. **The harness home is not a
  dialog field**: where the declared harness role binds, the app core
  supplies `<homes_dir>/<recipe>/harness` — `<recipe>` is the recipe NAME,
  since ids change on every save (0142). The collection is
  `~/.proxenos/recipes` on Linux/macOS and
  `%LOCALAPPDATA%\proxenos-recipes` on Windows (CX-Q01). Resolve the latter
  through the OS's local app-data location; if unavailable, refuse with a
  path error rather than fall back to a roaming profile. The `recipes/` level
  separates homes from selfhost's `~/.proxenos/selfhost/{bin,state}` and
  `~/.proxenos/updater.key`; the original direct child layout collided
  with that namespace. This is outside the DEFAULT state/runtime dirs;
  an operator's custom directories can still overlap and trigger N12.
  The CLI's explicit mount path remains the override.

  The app core's launch plan reads the ONE `launch_realization`
  (`crates/proxenos-recipes/src/launch.rs`, which the kernel's launch also
  calls; #642), using the
  **requested kind and host platform**, not the displayed backend name:
  only `native_vm` on Linux/Windows makes the harness guest tmpfs and the
  workspace optional. Every other combination takes the HostBind branch
  (subject to the backend accepting that request). In particular Windows
  `native` also runs virtualized on HCS but binds both roles; treating all
  HCS recipes as temporary would be wrong. Pin Linux `native`/`native_vm`,
  Windows `native`/`native_vm`, and macOS `native`/`native_vm`, both roles
  and workspace presence. A recipe without a harness role creates no home.
  The dialog's title (i) describes only that recipe's realized roles: the
  persistent path where bound; otherwise tools/logins are not kept. It
  must not say only the workspace is visible when the harness is bound too.
  *Superseded in part 2026-12-22 by owed t7/13: macOS and Windows refuse a
  `native` recipe at launch, so their `native` rows describe the plan alone.*

  A reserved warn line names an active sandbox of the same recipe NAME,
  correlated through the launch history and sandbox reads already loaded;
  a missing/stale observation is not a claim of exclusivity. T4 creates
  the payload on first launch and keeps it between launches. It never
  deletes, resets, renames or recursively changes an existing home, or
  writes control metadata for B to interpret. The delete confirmation says
  **The harness home is kept; a recipe with the same name reuses it.**
  No T4 delete-home checkbox or lifecycle command is added. B's management
  and the accepted concurrent-use race remain outside T4. B recognizes
  the conventional explicit path as managed, adopts payloads in place and
  tests both landing orders; no new T4 RPC (CX-Q05, `future/0141`).

  **The path segment is guarded** (arbiter ruling 2, 2026-10-13): recipe
  names are validated only non-empty (`proxenos-recipes/src/types.rs:249-251`)
  and the daemon checks a host path only for `is_absolute()`, so ONE rule
  in the app core both builds the path and refuses to launch a recipe
  whose name is not `[A-Za-z0-9._-]+` or is `.` / `..`, with a plain line
  naming why (reserved height). CX-Q02 adds a 255-byte limit, no trailing
  period and no Windows device basename, including one with an extension
  (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, case-insensitive).
  Check both registered names and retained home entries case-insensitively
  on every platform; a differently cased owner is refused, not warned.
  Exact-name reuse is intentional. Refusals create no home; the explicit
  CLI override remains available for names without a safe automatic path.
  Pin the trusted OS home/collection root, then create/open owned children
  without following symlinks or reparse points. Check directory type and
  ownership; refuse unsafe existing paths instead of repairing permissions
  recursively. New Unix payload directories are `0700`; Windows creation
  uses the account's private local-app-data permissions. Never follow an
  existing `harness` link. The frontend never constructs the path (the
  `wildcard_note` precedent). Pin lexical/device/length refusals, retained
  case collisions, exact-name reuse, symlink/reparse substitution and both
  platforms' exact paths. This does not promise cross-daemon exclusivity
  before B. Empty binding-tier picker: **Choose a workspace folder.**
  B adds an explicit **Use temporary workspace** choice with the ADR 0026
  amendment; omission alone is not consent to scratch (CX-Q04).
- **D6, the egress list.** The wildcard badge is a bare warn triangle in
  its reserved slot whose hover and screen-reader text carry the core's
  full `wildcard_note` (one rule, one text, #596). The outside-any-group
  callout (`future/0236`) is **(c), both**: a per-row `not in any group`
  tag in the row's slot, and a summary line under the group bars ("N hosts
  below are in no provided group" + an (i)). The "where" note names the
  group whose exact host list contains the row's host. Derive that lookup
  from the already-loaded `EgressGroupView.hosts` catalog, NOT
  `EgressGroupPresenceView`, which contains aggregate reachability counts
  only (`types.rs:425-435,466-482`). A wildcard can fill a bar without
  belonging to the catalog: `*.npmjs.org` plus the two Yarn hosts fills
  Node.js, but the wildcard remains `not in any group`. Use the core's
  host normalization; an invalid/in-progress row is `check host`, never
  "covered". Row tags and the summary use the SAME current draft and
  catalog generation; count the displayed outside rows, and name invalid
  rows separately. Do not combine fresh tags with a debounced old summary
  or an old wildcard note. Preserve #596's pending/error treatment until
  its response matches the current rows and `allow_http`.

  Host inputs are one width. Retain each row's actual protocols and ports,
  including SSH/non-443 rows; membership describes a catalog host, not
  approval of every port/protocol or a wildcard's broader reach. The #596
  hint paragraphs become (i) glyphs on the headings. The (i) distinguishes
  the group bars' reachability from exact host membership; it must not say
  every row is HTTPS or all destinations are vetted. Use the real catalog
  labels (Node.js, GitHub, etc.); there is no `anthropic` group at the
  anchor. With a missing/failed catalog, show membership unavailable, not
  zero outside hosts. Pin edits, removal, group toggles, invalid input,
  failed reads and an out-of-order presence response against these rules.
- **D7, Fleet.** Members render by their **confirmation words** by default
  (`proxenos_mesh_cert::confirmation_words`, ADR 0030 d4 — the same words
  the phone shows for the same seat; derive in Rust, no store or sync),
  raw uuid on a toggle (an app-local preference); the optional operator label (0065)
  stays as a third layer in the Tauri app-data dir as JSON. "This seat"
  gains **eight** key-binding words from the existing
  `key_binding_confirmation_words` over the live raw key pair, and a
  `rotation pending` badge (Q7). These are distinct from the **four** UUID
  words; neither string is carried by the daemon reply. Call the existing
  Rust functions in the app core and expose the derived display values in
  generated app DTOs; do not fork the hashes in TypeScript. No capability
  key means no key-binding words, never a half-identity rendering. An
  invalid UUID falls back to its raw value without invented words. The
  four-word rendering is not guaranteed unique. For duplicate words in
  the loaded member list, append a UUID prefix long enough to distinguish
  that group (CX-Q07); begin at eight hex digits and extend as needed.
  Recompute on membership refresh, keeping each row/action keyed by the
  full UUID. Expose/copy the full value in both modes. A label does not
  suppress a collision suffix; it remains display-only. Pin the real
  collision pair `cf3c6ad5-4198-4b1a-967f-3f3bec254773` and
  `635c1ff9-07fc-4e30-a735-3df223945e3b`, both
  `football-yankee-equal-leopard`, plus prefix extension and a group
  disappearing after refresh. No hash/ADR or compose-preview change.
  No "ask each seat its name" sync: a self-asserted name is unverified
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
- **D10.** The three-stage funnel stays, always rendered; the factor
  bars stay under the ranked list. The operator kept the **names-only**
  second stage on a decided run (2026-10-13 morning); no `near_misses`
  wire field is built. The reply carries eliminations ONLY on
  `no_eligible`: `engine.rs:118-165` computes them but returns them only
  in `NoEligiblePool`; the app's `DryRunOutcome::Decided`
  (`app/src-tauri/src/types.rs:306-327`) has resolution, preset and chain.
  `no_eligible` can show the returned names and reasons; a decided frame
  must not invent reasons. An unresolved target shows the returned
  unresolved explanation, with later stages unavailable, not zero pools.
  The original proposed subtraction (known matching pools minus ranked
  pools) is not an exact elimination set: the separate local catalog
  includes disabled pools, omits remote near misses and can be stale.
  CX-Q08 keeps the names-only stage as **Other known pools, not ranked**.
  Its (i): "A comparison with this app's last local catalog, not the run's
  elimination set. Disabled or stale entries can appear; remote pools can
  be absent." Compare pool identity, not display name, and scope the
  catalog and reply to the same connection and submitted target. Freeze
  the compared catalog with the result so a later poll does not rewrite
  the displayed run; mark unavailable rather than empty if no matching
  snapshot exists. Label stage 1 **Known local pools** (operator wording,
  2026-10-13 at PR #626 review: "the shorter option for the routing one";
  it was "Known local pools for this target", which overstated an alias
  run's whole-catalog count); neither stage claims exhaustive engine
  input or survivor counts. Stage 3 ranks the returned chain; its count
  belongs to that reply alone. On `no_eligible`, label stage 2 **Reported
  near misses** and show the actual returned reasons. Preserve all three
  stages and the factor bars.
- **D11.** The **Signing keys** table (0213's records half) sits at the top
  of the Grants pane: Key (fingerprint in chunks, copyable in full) ·
  Records · Covers · Would it ask here? (the matrix words). Pivot only
  decoded `BindingView::SshSigning.key_fingerprints` from the existing
  tag-99 read (`types.rs:1494-1509`). It has no agent filename/comment or
  hostname/port mapping: show signed destination host-key fingerprints,
  `any_destination`, `allow_unbound_destination`, users/requesters, signing
  kinds and SSHSIG namespaces as record facts, linked to the full record.
  Keep each record's constraints together; do not union different records
  into a broader apparent permission. The use budget is the signed
  `use_limit`, never "uses left" (`types.rs:1560-1564` has no spent read).
  Scheduled/expired bindings are withheld and cannot supply key rows;
  leave them in the installed-records inventory with their window state.
  Unknown/withheld bindings are not decoded independently in this pane.
  The heading's (i) says keys absent from decoded records are not listed;
  absence says nothing about authorization. In particular `off` can sign
  without a covering record. The last column describes posture policy,
  not this key's readiness or this seat's authorization; preserve the
  record's seat/subject match and window qualifications.
- **D12.** Nothing hidden on the desktop *(2026-12-27: except an offer that is
  not on sale; `owed/release-readiness/t14/06`.)* **D13.** 0045 stays Open.
- **Resize.** Every restyled pane is checked at a narrow and a wide window:
  no horizontal overflow, headers reflow as designed (a build proof).

## Warrant

T4 adds one retained operator-data promise: the harness payload at
`<homes_dir>/<recipe name>/harness` using D6's platform roots (as built since
release-readiness T13 (0268), 2026-10-19: `<collection>/<recipe id>/harness`,
owned by proxd). Installed
tools, caches and login state must survive the transition to B; the accepted
default is adoption in place (CX-Q01/05). App preferences are disposable
convenience state, not a second migration contract. Losing or clearing them
must never remove a payload home. B's durable lease, management metadata,
config default and lifecycle interface are separate future commitments,
documented in `future/0141`; none is created by the T4 stopgap.

The original five candidates were presented beside their cheapest alternatives
before field design (board W-A…W-E, `ux/warrant.html`). T4 still adds no
daemon wire field or signed format. It does add app DTO projections for the
already-returned capability key and the two derived word renderings, plus
E's expected-file revision/config identity arguments between frontend and
app core. Generated app bindings are not a new daemon protocol. E writes
only the already-sanctioned relay-selection key and coordinates with the
existing endpoint writer; atomic replacement and a stable lock artifact
are app implementation mechanisms, not a revision journal or daemon config
key. Keep the lock object stable while any writer may have it open.

## Data inventory

| Stream | Where it lives | Form | Retention |
|---|---|---|---|
| 0065 display names (`device_uuid → label`) | Tauri app-data JSON, per OS account (D7) | plaintext display text | until cleared or app data is removed; never distributed, signed, or used in the compose preview |
| D7 words/uuid toggle | the same app-local preferences | one boolean | until changed or app data is cleared |
| 0141 A remembered workspace (`recipe name → host path`; as built since release-readiness T13 (0268), 2026-10-19: `recipe id → host path`) | the same app-local preferences, shared by this app account's connections | plaintext host path | until cleared, recipe removal through the app, or app-data removal; invalid/missing paths require re-selection, not an automatic launch |
| existing onboarding flag | webview localStorage, `proxenos.onboarded` | one flag | until app data/reset clears it; Setup navigation does not delete it |
| existing state-dir override and refresh cadence | webview localStorage, `settings.svelte.ts` | path and interval | until changed/cleared; Settings restyle adds no store |
| launch-at-login setting | existing OS startup registration | platform configuration | until disabled/removed; T4 changes its control, not custody |
| E draft D, expected file revision and config/session identity | shared app RAM | selection, file comparison token, connection identity | survives pane navigation; normal close resolves it, crash loses it; connection change makes it stale |
| E saved S | connected daemon's existing `config.toml` | existing relay-selection key | until a subsequent guarded or external write; pending state is reconstructed, not persisted separately |
| E coordination and atomic-write artifacts | beside the app-managed config write surface | stable lock object and temporary replacement files, no authority/history data | lock shell may persist; never unlink it under contenders; remove completed/abandoned temporary files under coordination |
| status/echo R, authorization, health, public key pair, derived words/rotation and nav reminder | existing replies projected into app RAM | observations/display values | per connection and refresh; failed reads mark unavailable/stale, new connection invalidates; reminder is derived, not stored |
| editor descriptor and version snapshot; egress draft/catalog/presence; routing catalog snapshot and dry-run result; grant-record projections | pane/app RAM from existing reads | current drafts and scoped observations | editor reconnect invalidates Save; egress freshness follows D6; routing freezes a same-connection snapshot for that run; no persistent history added |
| harness payload (config, tools, caches, login state) | D6's platform collection; created by app core only for a declared HostBind role (as built since release-readiness T13 (0268), 2026-10-19: created and kept by proxd at `<collection>/<recipe id>/harness`; on the Linux and Windows VMs, since 2026-10-20, it is the recipe's harness image in the same folder `<collection>/<recipe id>`) | plaintext, as the harness writes it | survives launches and recipe deletion; T4 never deletes it; same-name reuse is explicit (as built since T13: another recipe of the same name gets a folder of its own) |
| guest-tmpfs workspace/home | sandbox memory/filesystem | guest data | lost when the sandbox ends; no retained host home created for those roles |
| the mockups | this repo, `ux/` | HTML | with this PRD |

As built (2026-10-13, operator ruling on #635 "Agreed on your
recommendation", relayed by the coordinator): the E lock object is
`<state_dir>/config.toml.lock`, an empty file the app's config writer
creates beside `config.toml` and never removes; it holds no data. When
`config.toml` is a link, the lock sits beside the file the link resolves
to, so writers through two links share one lock. It exists
because the write replaces `config.toml` by an atomic rename, which gives the
file a new inode, so a lock on `config.toml` itself would not hold across
writers. Nothing in the daemon, the selfhost tools or a doctor enumerates the
state dir's top level.

Preference parse/write failure is recoverable: surface the failure and keep
the current view usable; never reinterpret it as permission to delete homes
or save a daemon config. Labels and paths are local convenience data and may
be cleared together with app data. Exact JSON filenames are an app-core
implementation choice, not a compatibility promise. No new sync/telemetry
or background history store is introduced.

The new projections use existing data: group membership uses the loaded
`EgressGroupView.hosts`, not presence counts; Signing keys uses decoded
tag-99 bindings, not an agent-key or spent-use read; words and rotation use
the existing status UUID/key pair; the routing comparison uses its existing
local catalog and dry-run reply. E re-reads its existing file/status surfaces
for freshness. Optional restart counts use observations already available;
otherwise the confirmation uses generic cost copy, without a new activity
read. No factor-readiness read is implied by the matrix.

## Custody

No new private Proxenos key custody: the words and rotation badge derive
from UUIDs and public keys already read. One credential the change relocates: a
harness's own login state (the subscription mount pattern,
`harness-recipes.md` §`claude-code-subscription`) lives in its `HOME`,
which D6 places at its platform's `<homes_dir>/<recipe name>/harness`
instead of a folder the operator picks (as built since release-readiness T13
(0268), 2026-10-19: `<collection>/<recipe id>/harness`, owned by proxd). Treat everything in that payload as
untrusted, including symlinks; the app never parses its login/config files.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| the harness's login state | D6's platform home (HostBind cases; not Linux/Windows `native_vm`) | plaintext, as the harness writes it | OS account and bound sandboxes; concurrent sharing is the accepted T4 caveat; B's lock/lease follows later |
| temporary login state | guest tmpfs in the nonbinding cases | guest data | guest processes; ends with the sandbox |
| public identity/display preferences | existing status replies and app-local preferences | public keys/UUIDs, labels, local paths | app/OS account; never authority in a signed preview |

## Approval surface

No signed format changes and no change to what a human authorizes. The
phone remains the signed-artifact approval surface; runtime human approval
still asks the person at the seat under its existing policy. The app's
composer stays untrusted. The Fleet restyle does NOT touch the ceremony
compose preview
(`FleetPane.svelte` `composePreview`, uuid-only): 0065's labels render
in the member list beside the identity display and never in the preview.
0213's "would it ask" column is a read of posture (the matrix words; no
factor or platform),
never authority, and the Grants pane's inert badge is re-worded to what the
read supports (§Locked decisions, D5).

## Disclosure

This PRD: no user-visible change. The build sessions: one `changelog.d/`
fragment per user-visible change (the dark scheme, the vocabulary and the
Kind column's removal, the nav regrouping and Setup leaving the rail, the
remembered workspace and the app-supplied harness home, the editor's new
fields and the version guard on every descriptor write, the Grants matrix
and badge, the relay workflow, the Signing keys section, the
outside-any-group callout); the tester notice
(`docs/beta/README.md`, created by the beta ring's onboarding session if it
does not exist by then) names the dark scheme and the vocabulary change.

## Evidence

This design review verifies cited code and the HTML's light/dark and narrow/
wide renders, including About/UUID interactions; its worktree-local report
records commit proofs and tracker/prose checks. It is not an app acceptance
gate. The builders: a splice per fix for the derivations
(`rotation_pending`, the remembered-folder store, the label store, the
Status column's diff), hand-run where the app has no JS unit tier (the F2
precedent: `node --test`), and clause-3 records for light + dark screenshots
of every ruled mockup, taken on a CI-green head. A measured correction of a
fact in this PRD classifies every `scripts/prose-grep.sh` hit.

## Session plan

This design/review → **system → panes ∥ relay** → T3 pass 2 (wave 4).
Three builders, each in its own worktree and PR. Both parallel builders
start from the merged system result; neither waits for the other's feature
PR. Integration takes main by merge, never rebase. 0237's decision is due
before T7 batch (d) dispatch, not before T4. B is tentatively a parallel
wave-3 item with its interim race accepted; its final scope/schedule remains
an operator ruling.

| Builder | Owns | Handoff required before the parallel start |
|---|---|---|
| system | tokens/icons/dark; ledes/About; nav and all Sandboxes navigation targets; Status connection card; Settings; Onboarding; Routing | Restyle first; extract the existing relay section and its local controls into `FleetRelays.svelte`, leaving member/identity and ceremony UI in `FleetPane.svelte`. Record its typed status/connection/refresh interface and the nav reminder slot. No relay behavior change in this mechanical seam. |
| panes | Grants/0213; recipe editor/version guard/launch/egress; Fleet identity words, local labels and key-pair comparison | Use the shared tokens/controls and the committed relay boundary. Own the identity DTO projections and their generated bindings; do not edit the relay component or its state. |
| relay | E's component and shared runes state; nav reminder; close hook; app config-write coordination and expected-baseline Tauri arguments | Own the relay component, its IPC wrapper entries and the two cooperating config writers (`mesh_config` and `endpoint`). Read the parent's typed status seam, and lift the existing observations needed by the reminder so pane unmounting does not freeze it. Keep identity DTO changes separate and regenerate bindings after integration. |

Routine component names/props and merge conflicts are builder/coordinator
work, not new operator choices; preserve the behavior/ownership above. Each
handoff names the merged SHA, owned files, exported seam, checks and remaining
ruling blockers. The kickoffs must point at this revised PRD and final DRAFT
frames; their earlier serial order or unresolved option menus are obsolete.
No builder implements an unanswered ruling by treating a mockup placeholder
as approval. The driving coordinator owns PR watches; this design review
starts none.

## Per-pane specs

Every item is ruled in §Locked decisions; the mockups are the spec:
- The system: `ux/system.html` (D1 ledes and the About sheet; D2 icons and
  the circle logo; D3 tokens, the literal → token map, the dark scheme; D4
  vocabulary), `ux/nav.html` (D2b, the N1 grouping and the Setup button).
  *Superseded 2026-11-04 by the operator: the logo is the static symbolon
  mark, not the circle (D2's note above); D2's icons stand as ruled.*
- The panes: `ux/panes.html` (D5 the matrix, the badge, the Signing keys
  placement; D6 the launch dialog, the egress list, the callout; D7 Fleet;
  D8 the rail; D9 Settings; D10 the funnel), `ux/warrant.html` (W-A the
  editor's new fields and Save note, W-B the Signing keys table, W-C the
  words + rotation badge), `ux/relay-compare.html` (E's final four-column
  scenes and failure states). The task/truth/reader relay pages are earlier
  alternatives, retained as history, not additional builder instructions.
The ruled ledes (claims fixed; the words are the operator's to re-voice at
build review): Setup "Connect the daemon, register an engine, and you're
ready." · Status "The daemon this app is connected to." · Sandboxes
"Everything a sandboxed agent gets: folders, hosts, inference, credentials."
· Pools "The model pools this seat can route to, and where they run." ·
Routing "Aliases map a requested model name to real pools." · Fleet "This
seat's mesh: members, peers, and the relays it uses." (operator re-voice,
2026-10-13 at PR #626 review: "builder suggestion for the fleet lede"; the
first ruling said "A read-only view …", but the Relays section saves
`config.toml` and can restart the daemon) · Grants
"Installed here, read back exactly as signed on your phone." · Credentials
"Credentials the broker holds and how recipes use them." ·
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
*(2026-12-27: the beta app keeps it; a release without a sale hides it,
`owed/release-readiness/t14/06`.)*
*2026-12-23: 0062 and 0173 are after 1.0 (rr-recheck-gates-2).*

## Alternatives considered

- **0142 options 1 and 4** (a preserving in-place update; stable ids): a
  new IPC body. Considered twice (2026-10-12; a 2026-10-13 relay for 1+4
  was withdrawn after a pros/cons pass); not a release gate. They stay in
  0142 as the remaining fix; option C (the version guard) covers released
  users meanwhile.
  *Superseded 2026-10-19 by `future/0268`'s build: it shipped option 4, and
  option 1 is moot, since a stale save is refused.*
- **0213's keys-no-record-covers half**: a new read of the agent's keys.
  Rejected for T4; 0213 keeps it as its open half.
- **0068's symbolon seam, label and vectors**: chosen — a later branding
  pass after the release (W-C, 2026-10-12); rejected — cutting them in T4
  by a UX builder, or in wave 4 with T3 pass 2.
- **0141 B** (proxd-managed persistent homes), the operator's 2026-09-24
  lean, is the separate daemon follow-up, tentatively parallel in wave 3.
  CX-Q01–05 on 2026-10-13 keep name-keyed homes, choose machine-local
  placement and refusal on unsafe/colliding names, retain homes on recipe
  deletion, and require a stable platform lock plus durable lease. An
  orphaned row is not proof of death. N12 remains warn-only; B adds
  control-directory exposure to its warn set and limits its guarantee when
  the operator grants that exposure. `future/0141` carries recovery,
  lifecycle, no-follow and stopgap-adoption requirements. No lease or
  daemon change lands in T4. The Linux/Windows `native_vm` harness bind
  waits for a real HOME benchmark; other requests already bind. **C**
  (scratch everywhere) remains the alternative to retained homes; B's
  workspace scratch capability requires an explicit app choice and the
  ADR 0026 d6 amendment. **D** (derive from the workspace) stays rejected.
- **0045 A′**: an ADR, an RPC, a grant decision, an audit kind. Stays Open.
- **A Settings theme toggle** (Q9): rejected; OS-follow.
- **Red for pending removal** (E): rejected by all three viewpoints.
- **`near_misses` on `RouteDecisionProto`** (D10): an append-only wire
  field so a decided dry-run carries its eliminations with their filter.
  Warrant: not a fix; consumers = operators reading the funnel; commits us
  to a proto field forever; cheapest = the app-derived names-only stage.
  Recorded, not built.
- **A "sync names" button** asking each seat its name (D7): rejected —
  display trust, a new wire surface, partial, a ZDR pass.
- **A harness-folder picker or Override in the dialog** (D6): rejected —
  the path is conventional and app-supplied; the CLI overrides.
- **"Host" / "Local host" as the Daemon group's name** (D2b): rejected for
  the egress-hosts collision.

## Design-review status (2026-10-13)

The two prior PR review rounds are closed. The morning rulings are folded
in: names-only funnel; no-relay warn/table and red/Save dialog; secondary
Run setup again in Status's connection card; system → panes ∥ relay;
0237 before T7 (d); the container glyph's exact text.

The operator accepted CX-Q01–09 on 2026-10-13. The revisions keep the
persistent, name-keyed harness model, adding machine-local Windows placement,
portable/retained-name checks, conditional approval copy, word-collision
suffixes, an advisory routing stage and truthful credential custody. B owns
the durable lease, explicit temporary-workspace choice and ADR amendment;
N12 stays warn-only; its future control-exposure warning is tracked in
`future/0141`'s B contract, and B writes the invariant line when the hook
ships (the round's draft line in `invariants.md` was reverted: normative
text is the operator's). The stopgap race and wave-3 sequencing remain
accepted.
The worktree-local questions/report preserve every answer and the concrete
counterexamples. Board quotations remain unchanged; the final design is
reviewable independently of those local artifacts.

## Risks

- A lede that drops a claim is a ruling, not copy; the builders must not
  shorten past the ruled text.
- Both feature builders take the system result before starting. The relay
  component boundary and owned DTO/config sections in §Session plan keep
  parallel edits reviewable; the integrator checks behavior across that seam.
- The dark scheme's badge tints: fixed `rgba` of light colours go muddy on
  dark; `color-mix` per status is the fix, verified by screenshot.
- The no-CLS rule: every disclosure, badge and pending state keeps a
  reserved slot; the builders' screenshots show the before/after at the
  same scroll offset.
- E lifts state out of the Fleet pane (the draft survives navigation; the
  nav dot; a quit prompt needs a Tauri close hook): the largest single
  piece of the build, so it is its own "relay" session (arbiter ruling 6);
  its kickoff carries E's failure-state matrix. Counts are optional;
  unavailable observations use the generic restart-cost confirmation.

## Deferred (named)

- `future/0236` — the outside-any-group callout, filed Open, Blocking →
  this PRD (the operator's 2026-10-12 request); the build kickoff schedules
  it under D6.
- `future/0237` — whether the container tier becomes opt-in on Linux (the
  operator's 2026-10-13 question; design-input → T7 linux-parity batch
  (d): the decision is due BEFORE that batch dispatches, with the facts
  and options prepared by its planning/ADR session; the decision itself — a Linux default, a `config.toml` key, ADR
  0008, a CLAUDE.md checklist line — is normative and the operator's, so
  the Trigger keeps its "or the ADR session" clause; arbiter ruling 6).
- 0141 B's deferred bind decision concerns Linux/Windows `native_vm`, so
  the harness home (and a subscription login) can persist there. Windows
  `native` already binds its harness through HCS; backend names alone do
  not identify the realization.
  *Superseded in part 2026-12-22 by owed t7/13: Windows refuses `native`.*
- 0224 and 0225 (F2's follow-ups) stay Not blocking and are not T4's.

## Size and sessions

M × 3 (the umbrella's T4 row; M = one to three):
the "system" builder (tokens, icons, dark, ledes, vocabulary, Settings,
Onboarding, Routing; est. one session), the "panes" builder (Grants,
Recipes, Fleet's words/labels/rotation badge, 0213; est. one session) and
the "relay" builder (E; est. one session) — Opus 5.5, from the kickoffs
this session drafts (`.claude/kickoff-rr-t4-system.md`,
`.claude/kickoff-rr-t4-panes.md`, `.claude/kickoff-rr-t4-relay.md`).

## References

- The design board (worktree-local): `.claude/design-rr-t4.md`; the
  mockups: `ux/warrant.html`, `ux/system.html`, `ux/nav.html`,
  `ux/panes.html`, `ux/relay-compare.html`, `ux/relay-truth.html`,
  `ux/relay-task.html`, `ux/relay-reader.html`.
- `app/src/lib/ui.svelte.ts` (the pane list), `app/src/app.css` (the
  tokens), `app/src/lib/panes/*.svelte` (anchors in the board).
- ADR 0021 (the Fleet UI ↔ daemon contract), ADR 0034 (runtime human
  approval), ADR 0026 (writable host mounts).
