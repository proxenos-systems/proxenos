# PRD: gortyn/phase-5 — sandbox → mesh SSH

> **Status: CLOSED (2026-09-28 — gortyn/5.4, the real-fleet close; workspace
> `0.28.0`).** Decisions LOCKED 2026-09-26; 5.1 (the declaration, INERT) and 5.2 (pins) built 2026-09-28 on sub-PR #410, and 5.3 (the branch)
> the same day on sub-PR #411, into the integration branch `gortyn/phase-5`
> (#409), close texts below; 5.3's ship gate, the code-complete security
> review, ran 2026-09-28: no critical or major finding, every finding
> dispositioned ([`phase-5-code-security-review.md`](phase-5-code-security-review.md));
> a Codex round followed (four rounds to CLEAR; no code defect;
> documentation corrected). The fleet-ops window ran 2026-09-28 (epoch 27 /
> grant seq 9, [`results/M5-fleet-ops.md`](results/M5-fleet-ops.md)), and 5.4
> — both live legs, the live cap measurement and the normative text — the
> same day: verdict FINDINGS
> ([`results/M5.4-real-fleet.md`](results/M5.4-real-fleet.md)), close texts
> below; the phase closed at `0.28.0`.
> **How it got here:**
> - Drafted 2026-09-24 at the Hermes demo's close.
> - Fable design review the same day (§Review: 17 findings, two blockers, all
>   dispositioned).
> - A second Fable design review, of the locked text, on 2026-09-26/27: ten
>   findings, including four majors; the operator ruled on three of the majors
>   (§Review).
> - A Codex correctness review, also on 2026-09-27: seven corrections (Codex's
>   own commits, each verified against the tree) and six questions. The
>   operator ruled on four; the planning session answered the other two.
>   Read-only rounds 2 and 3 raised four more. Two were answered under those
>   rulings; for the other two the operator ruled on the known_hosts guard
>   and re-confirmed the canonical-only seat line on corrected facts.
>   Round 4 answered **CLEAR** (§Review).
> - Planning session 2026-09-26 locked every open call, **each discussed and
>   greenlit one at a time with the operator** (reasoning in §Locked
>   decisions). The same session re-verified the draft against `main` @
>   `eb3f8b42` (the corrections are in §Review) and probed the fleet read-only
>   for the facts §Evidence plan relies on.
>
> **What it builds and when:**
> - The feature branch `gortyn/phase-5` carries milestones 5.1–5.4
>   (§Milestones and gates).
> - One fleet-ops window sits between them: one ceremony, whichever comes
>   first (decision 8).
> - Closes at **`0.28.0`**.
>
> **Entry gate: MET.**
> - The operator chose this phase ahead of the live factor channel on
>   2026-09-24 (§Why this phase first).
> - `future/0148` (the brokered base's `*.github.com` admitting GitHub SSH on
>   443) was resolved at 0.27.1 before planning, as the draft asked.
>
> Owner: DD.
>
> **Related:**
> - [gortyn/phase-2](phase-2-ssh-stream-bridge.md): the dial door, the pin
>   store, admission-v1; decision 8 and §Forward alignment.
> - [gortyn/phase-3](phase-3-ssh-agent-brokering.md): the brokered agent, the
>   sandbox's ssh client plumbing.
> - [gortyn/phase-4](phase-4-mesh-agent-forwarding.md): P4-34, the pre-issue
>   and raw-create precedent; decision 4, "born gated".
> - [ADR 0037](../../decisions/0037-ssh-egress-rides-connect.md): SSH egress
>   rides CONNECT.
> - [ADR 0031](../../decisions/0031-agent-durable-principal.md) (Draft): the
>   agent principal this phase does NOT build.
> - [`results/hermes-demo.md`](results/hermes-demo.md): the demo that ran
>   against a Docker stand-in because this phase did not exist.
> - [`future/0073`](../../future/0073-session-bound-network-policy-outlives-nothing.md),
>   [`0122`](../../future/0122-agent-forwarding-stream-cap-is-per-door-not-per-seat.md),
>   [`0131`](../../future/0131-the-approval-surface-after-the-first-renewal-shaped-ceremony.md),
>   [`0147`](../../future/0147-a-harnesss-own-ssh-options-override-the-injected-client-config.md),
>   [`0150`](../../future/0150-grant-denied-rows-carry-no-actor-sandbox.md),
>   [`0151`](../../future/0151-the-avf-guest-has-no-writable-tmpfs-for-sockets.md),
>   [`0153`](../../future/0153-a-harness-spends-the-brokered-ssh-agent-unprompted.md),
>   [`0155`](../../future/0155-a-create-that-fails-after-registration-leaves-a-running-sandbox.md).
> - [`phase-5-code-security-review.md`](phase-5-code-security-review.md): 5.3's
>   ship gate, the code-complete security review.
> - `docs/architecture/invariants.md` §Sandboxing (egress) and §Mesh (the dial
>   ladder).

## Thesis

A sandbox cannot reach a fleet seat over SSH today.

- Every seat's sshd listens on loopback only; the Windows seats still answer
  on :22.
- The only way in is the `.mesh` dial door (IPC tag 102), and that door is
  host-only.
- The sandbox's one off-box byte path is the CONNECT egress proxy. It resolves
  names on the host and dials TCP, and gortyn/phase-2 recorded that the proxy
  "is not on this path and is never modified" (decision 8's note).

So an agent in a sandbox can SSH to a Docker sshd on the Mac's loopback (the
Hermes demo) and to GitHub, but not to `odin`, and the dev-sandbox runbook's
`remote-gate` cannot run from one.

The phase joins the two existing halves.
- **Declaration:** a recipe declares a seat as `<uuid>.mesh`.
- **Dial:** the egress proxy hands a CONNECT to that name to the same dialer
  the host door uses, never to the resolver.
- **Host-key trust:**
  - The branch verifies the seat's host key against the host's pin store and
    never creates a pin.
  - The sandbox's own ssh verifies against the same pins.
- **Admission** at the target is the dialing seat's `ssh-admission` grant.
- **The signature** is the brokered agent's, judged by a per-destination
  `ssh-signing` record.

**The path exists only where the dialing seat is armed `on`** (decision 2), so
that record is a control wherever the path exists.

## Why this phase first (decided 2026-09-24)

- **Demand exists.**
  - The dev-sandbox runbook (`harness-recipes.md` §`claude-code-subscription`)
    needs `remote-gate` from a sandbox.
  - The Hermes demo's SSH backend reached a stand-in, not a seat.
  - The live factor channel's entry gate has not fired: the standing-grant
    workflow demonstrably failing the operator. The demo's ceremony was ~6
    minutes, mostly approval.
- **No frozen wire surface changes.** No wire field, IPC tag, capability tag,
  audit kind or proto field.
  - The phase appends FOUR strings to the append-only
    `network.connection_denied` reason set: `mesh_stream_limit` (decision 5)
    and three local refusals in the branch, `mesh_unavailable`,
    `mesh_self_target` and `mesh_seat_unpinned` (P5-2c; from the 2026-09-27
    design review).
  - It extends the in-process `SandboxRegistry::create` signature (decision
    3).
  - The live channel, by contrast, revises Proxenos Root's bounded-egress
    invariant and carries its own ADR (0034).
- **The 2026-09-17 sequencing logic, again.**
  - gortyn/phase-4 ran before the live channel because forwarding defined what
    a prompt must render about the requester.
  - This phase adds a requester shape: a sandbox on the seat itself, signing
    for a fleet hop.
  - Its standing per-destination grants measure the ceremony toil the live
    channel's gate asks about.

## Locked decisions (LOCKED 2026-09-26)

Each was discussed with the operator before any choice was put, with pros and
cons, reversibility (is it a one-way door?), impacts and regret risk. The
draft's open-call number is in brackets.

1. **Seat-scoped admission is accepted for this phase [O1].**
   - **The fact.** The target's `ssh-admission` names the dialing SEAT
     (`dialer_device_uuids`), so the target cannot tell a sandbox from the
     operator's host shell. On the dialing seat every brokered signature is
     asked as `Requester::SelfSeat`: one requester for every sandbox and for
     the host door.
   - **The per-sandbox scope** is therefore the dialing seat's:
     - the recipe's declaration (a `NetworkPolicy` row and the pre-issued
       `SshDial`, both re-checked on every CONNECT);
     - the per-destination signing record (decision 2).
   - **Who can declare.** Any local session holding `RecipeManage` can
     declare. That is no new gap: `CapabilityIssue` is unbounded in v1 (ADR
     0007 D2), so the engine plane is not a boundary between local sessions
     anyway.
   - **Successor.** Per-agent scope is ADR 0031's, gated on its decision 2
     (`Requestor::Agent`). This matches the operator's 2026-09-24 ruling for
     the Hermes demo ("agent attribution is out of scope").
   - **Reversibility.** Two-way: the path is opt-in per recipe, and an agent
     binding dimension arrives later as a new per-class profile (ADR 0031
     decision 4). What cannot be undone is what already-approved records
     authorize; that is decision 7.
   - **Rejected:** building ADR 0031 decision 2 first. It is a larger,
     different phase (ceremony schema v6, admission-v2).

2. **Born gated: a `.mesh` declaration launches only on a seat armed `on`
   [O10].**
   - **The rule.** `recipe_launch` refuses a recipe with any `.mesh`
     destination on a seat whose grant posture is `off` or `audit`. The
     refusal is typed and names the posture and the arming runbook, and it
     comes before any capability is minted.
   - **Why.** At `off` the local agent door signs unevaluated, writes no
     `grant.*` row and lists every upstream key. At `audit` it signs through
     an advisory denial. So at either posture the per-destination record would
     bind nothing.
     - A harness can spend the brokered agent unprompted (`future/0153`).
     - odin-dev is `off` and is a named dialer in frigg's and fulla's
       admission records. Without this rule, an odin-dev sandbox declaring
       frigg would get any key in odin-dev's agent signed for any user on
       frigg, with no row written.
     - Admission at the target limits WHICH seats; the signature decides WHO
       you log in as.
   - **The precedent.** This mirrors gortyn/phase-4 decision 4, which made the
     served agent tenant enforce at every posture because a fail-open there is
     catastrophic.
   - **The read is stable.** Posture is startup-only
     (`daemon/src/ssh.rs:279-280`), so the launch-time read holds for the
     daemon's life. It applies whether or not the recipe sets
     `agent_brokering`: one simple rule. A restart cannot carry the path
     across a posture change either: the egress registry is volatile and
     filled only at create, and a daemon-restart survivor is orphaned, never
     re-registered.
   - **Reversibility.** Conservative and two-way. Relaxing to a warning later
     changes code and nothing persisted, while tightening a warning into a
     refusal later would break recipes that relied on it.
   - **Cost today:** none. mac-dev, the demand's seat, is `on`.
   - **Rejected:**
     - refuse only brokered recipes;
     - warn at launch, which lands only in proxd's log;
     - document only.

3. **Recipe-only, and the `SshDial` id travels in-process [O8].**
   - **Raw create.** A raw `SandboxCreateRequest` whose spec's policy carries
     a `.mesh` row is refused `bad_request`.
   - **The recipe path.** `recipe_launch` mints the `SshDial` and passes its
     id to the sandbox's registered egress entry in-process, by extending
     `SandboxRegistry::create`, the way it gained `network_policy_cap` at
     v1.0/3.7 (`37d60ea8`).
   - **The frozen text.** `37d60ea8` predates the "frozen `SandboxRegistry`"
     wording, which came with v1.0/phase-12's close. So it is a precedent for
     the mechanism, not for amending frozen text.
     - That text is normative: invariants §Windows HCS and §Firecracker, and
       `.claude/rules/vm-backends.md` twice.
     - The operator ruled on 2026-09-26, with the frozen wording on the table,
       to amend it.
     - Each site gets a dated note (P5-10).
   - **Audit.** `recipe.launched` is unchanged: `capability.issued` records
     the mint, as at gortyn/4.3, which did not name the forward capability
     either. Naming it would be `RecipeLaunchedPayload` field 9.
   - **Result:** no wire change.
   - **Reversibility.** Two-way. A raw caller who needs it later gets a
     request field and a value check against exactly the declared uuids (the
     P4-34b shape), which is additive. A field added now would be permanent,
     with zero consumers: the CLI's raw create sends only non-allow-list
     specs.

4. **Pins are host-written; the branch only verifies [O2].**
   - **Who writes.** Trust in a seat's host key is created only by an operator
     action on the host (`ssh <uuid>.mesh`, the host door's first-contact
     pin). The invariants already forbid a sandbox-side TOFU.
   - **The branch** refuses a seat unpinned at its local pre-check **before
     step 7 and before any mesh contact**: a 403 with
     `denied{mesh_seat_unpinned}` (amended by the 2026-09-27 design review,
     F3). An unreadable or malformed store is a fault, never an absent pin:
     it answers 403 `denied{internal}` at the same local rung.
     - A refusal at this local pre-check never reaches the target, so it
       produces no target `grant.allowed` for that attempt.
     - The dialer's audit shows the positive local refusal.
     - A mismatch is refused after the dial, because the host keys arrive with
       admission, as at the door.
     - Verify re-reads the store. If the pin disappears or verification faults
       after the pre-check, step 8 refuses 502 and drops the stream; it never
       creates a replacement pin.
       Superseded in part by release-readiness refusal legibility
       (`future/0214`, #812), 2026-11-04: a pin that disappears is now a
       step-8 `403 … mesh_host_key_unverified`, and a verification fault a
       step-8 `502 … mesh_dial_failed` (the operator's Q3c ruling).
   - **The guest's ssh** verifies against the same pins. For a `.mesh`
     destination the pin file is the ONLY source of positive trust in the
     derived `known_hosts` (amended 2026-09-27, the Codex review's Q3; the
     operator's ruling).
     - The operator's own files contribute only `@revoked` lines to it.
     - No wildcard or `@cert-authority` line vouches for a seat.
     - The rule holds over the WHOLE emitted file. A line kept for an
       ordinary destination that would match a seat crosses with a guard,
       `!<uuid>.mesh,!<uuid>.mesh.` appended for every declared seat. It
       keeps its ordinary trust and blocking but never vouches for a seat
       (P5-3b; the review's round-2 Q7; the guard is the operator's ruling
       at round 3's Q10).
     - The file is read at create, so the remedy is "dial the seat once from
       the host, then relaunch".
   - **A side effect:** `future/0147`'s weak spot (a harness overriding
     `StrictHostKeyChecking` to `accept-new`, leaving the grant as the only
     backstop on first contact) cannot arise for a declared seat. The branch
     never admits a first contact.
   - **Reversibility.** Two-way; another host-side pinning path is additive.
   - **Rejected:** pinning at `recipe register`. It adds a mesh dependency to
     registration, and its trust-on-first-use is no stronger than the door's.

5. **A per-sandbox cap of 4 concurrent `.mesh` streams on the dialing side,
   refused with a legible reason [O9].**
   - **The inputs** (read at `eb3f8b42`):
     - **`remote-gate`** opens 4 connections per run, strictly one after
       another, so **peak concurrency is 1**. The gate's connection is held
       35–45 min plus up to an hour of lock wait.
     - **The target's sshd** runs the stock `MaxStartups 10:30:100` and drops
       pre-auth connections at random from 10. Every mesh peer arrives as
       `127.0.0.1`, so one noisy dialer degrades logins for everyone on that
       seat, and a pre-auth connection can sit for `LoginGraceTime` 120 s.
     - **The dialing seat** shares ONE QUIC connection per target among every
       local dialer (the host door and every sandbox). It carries about 100
       streams, and the 101st open waits with no timeout.
     - **Precedent.** The agent tenant's per-door `AGENT_DRIVEN_LIMIT = 32` is
       for short message streams. `future/0122` argues caps belong on the
       dialing side, which needs nothing from the wire.
   - **Why 4.**
     - It is 4× the measured peak: room for the gate, a shell, a git operation
       and one spare.
     - One hostile sandbox holds at most 40% of `MaxStartups`' threshold;
       three are needed to trip it.
     - **2** would refuse a git op beside a running gate and shell. **8**
       would let two sandboxes trip `MaxStartups`. **No cap** lets one sandbox
       trip it alone and, at 100 streams, wedge the seat's shared connection.
   - **The refusal:** a 403 with
     `network.connection_denied{mesh_stream_limit}` BEFORE step 7, so the
     audit never reads "allowed" for a refusal. Appending is permitted by the
     set's own rule.
   - *Amended 2026-09-27 (the design review's F3; the operator's ruling).* The
     same rationale moves the branch's three LOCAL refusals before step 7,
     each decidable from local state:
     - the seam unset, answered `mesh_unavailable`;
     - the local seat's own uuid, answered `mesh_self_target`;
     - an unpinned seat, answered `mesh_seat_unpinned`.

     The phase therefore appends four reasons, not one. A local pin-read fault
     uses the existing `internal` reason. The dial's errors and post-dial
     verification refusals stay at step 8, including a pin removed or a store
     fault arising after the pre-check.
   - *Amended 2026-09-27 (the Codex review's Q1; the operator's ruling).* The
     slot belongs to the dial's WORK, not to its caller.
     - A caller cancelled before the dial is enqueued frees it at once.
     - After enqueue, it frees only when the dial fails or the stream it
       produced drops, even a stream orphaned by a cancelled caller.
     - Otherwise a dial timeout or a teardown abort, both plausible later
       additions, would free slots while their dials still ran. The cap would
       then stop bounding the shared connection it exists for.
   - **Evidence.** The number is a hypothesis until 5.4 measures
     `remote-gate`'s peak live (clause 2).
   - **Rejected:** a 502 after the `allowed` row: no new string, but the audit
     would read allowed-then-unclean for a refusal.

6. **Lifetime: session-bound, and loud [O7].**
   - **The binding.** The pre-issued `SshDial` is session-bound like the
     `NetworkPolicy` beside it. A sandbox that outlives its launcher loses
     mesh SSH together with its egress: the same failure, not a new one
     (`future/0073`), and 0073's eventual fix repairs both.
   - **The folded-in fix.** From 0073, option 3 only: proxd WARNs **once per
     sandbox** when the proxy refuses it `capability_revoked`. The WARN names
     the capability and the remedy: relaunch from a session that stays open.
     - Cost ~30–50 lines; no wire or audit change, since the
       `denied{capability_revoked}` rows already exist.
     - It serves every sandbox's egress, not only `.mesh`.
   - *Amended 2026-09-28 (the 5.3 security review's U1; the operator's
     ruling).* The WARN is **once per capability**, not once per sandbox: the
     `NetworkPolicy` (row 6) and the `SshDial` (row 6a) each warn once, so a
     sandbox logs at most two.
     - **Why.** An owner's `RevokeCapability` of the `SshDial` alone (cutting
       a sandbox's fleet reach, its session still open) spent the sandbox's
       one WARN, so a later session close — every CONNECT refused, the case
       this fix exists for — logged nothing.
     - **The text states facts.** It names the grant, what its loss refuses,
       and the recorded revoke reason; the relaunch remedy is conditional ("if
       its launching session closed"). The refusal itself carries no cause,
       so the fixed "because its launching session closed" was an assumed
       one; the proxy does not infer the cause, it prints the reason the
       revocation recorded (a session close records its close reason, such
       as `client_disconnect`).
   - **Why not the whole fix.** 0073's real fork is ADR-level: does a
     sandbox's authority belong to its creator's session or to itself? ADR
     0031's durable principal is the other answer. Taking it inside this phase
     would add 50–80% scope, change behaviour for every recipe, and need its
     own evidence.
   - **Reversibility.** Two-way: a binding is chosen at issue, with no format
     change. Session close revokes the authority; it does not delete the
     capability or its audit history. Both remain durable.
   - **Rejected:**
     - fold 0073 fully;
     - wait for 0073;
     - a longer binding for `SshDial` alone: the `NetworkPolicy` check fails
       first anyway, and a user-bound dial grant would outlive the sandbox.

7. **Every standing `ssh-admission` record is re-approved once, at the phase
   that widens it [O11].**
   - **The widening.** From 0.28.0 on an `on` dialer, each installed admission
     record also admits every declaring sandbox on its dialing seat.
   - **The rendering problem.** The phone cannot show that:
     - a same-id carry renders only "N grants unchanged", with no card;
     - the admission card renders dialer and service only.
   - **The ruling.** All four standing records (`ssh-odin-dev-from-mac-dev-2`,
     `ssh-frigg-from-mac-dev-2`, `ssh-fulla-from-mac-dev-odin-dev-2`,
     `ssh-frigg-from-odin-dev-2`) are renewed as omit + new id with
     byte-identical bindings (8 cards). The ceremony hands the approver an
     old→new table stating each row's widened meaning and **when it takes
     effect**: rows naming odin-dev only while odin-dev is armed `on`.
   - *Amended 2026-09-27 (the design review's F5).* **The new ids name the
     widening**, e.g. `ssh-odin-dev-from-mac-dev-incl-sandboxes-3`; the exact
     ids are the ops window's.
     - The id is the one field that is both signed and rendered on every card,
       so the phone itself shows the change.
     - A field-by-field match of a renewal against its prior card cannot catch
       an omitted widening, because the bindings are byte-identical either
       way.
     - The table stays.
   - **Why all four, not the three naming mac-dev.** Three would leave an
     obligation to re-present the fourth when odin-dev is armed, which depends
     on someone remembering months later. One uniform rule settles it now; the
     conditional row is simply stated.
   - **Rejected:** recording the decision not to. The P5-6 signing records
     would carry the approval for the brokered path, but a guest-held key
     would still authenticate under the old approval.

8. **One ceremony, whichever comes first.**
   - **What it carries:**
     - the cert re-mint (every ceremony re-mints every member cert for another
       30 days);
     - the P5-6 signing records;
     - decision 7's renewals;
     - the omission of `ssh-signing-mac-dev-hermes-demo-1` (its demo sshd was
       deleted at the Hermes close).
   - **When:** at the first of two events: the build ready for evidence, or
     the certs-only refresh owed by **2026-10-17** (certs lapse 2026-10-24).
   - **Why early minting is safe.** Nothing can use the records before 5.3's
     branch runs on a seat.
   - **Rejected:** separate ceremonies, which is two phone sessions for no
     benefit.

9. **The signing records: odin-dev only for mac-dev, plus leg B's.**
   - **For mac-dev** (leg A and the runbook's demand), one `ssh-signing`
     userauth record:
     - `allow_self_requester: true` (the local door asks as `SelfSeat`; the
       github and hermes-demo records' shape);
     - users `[dustin]`;
     - `dest_hostkey_fingerprints` = odin-dev's three sshd host keys,
       cross-checked live at the ceremony against mac-dev's pin store;
     - `allow_unbound_destination: false`;
     - a window within the 90-day ceiling.
   - **The key is a DEDICATED one** (ruled 2026-09-26):
     `proxenos-sandbox-mac-dev-<YYYY-MM>` (the minting month, per the house
     key-suffix rule). It is generated in mac-dev's Bitwarden and authorized
     ONLY for `dustin@odin-dev`, by an operator-run write before the ceremony.
     - **Options:** `restrict,pty` is the hypothesis. `remote-gate`'s `ssh
       -tt` leg needs a pty, and rsync runs on a plain exec channel; verify
       both at 5.4.
     - **Why not the fleet key `SHA256:QemZmOvX…`,** which is already
       authorized: it opens every fleet box, fsn1's root included. Only the
       declarations and the record's destination and user binding would then
       confine a sandbox.
     - **What the dedicated key buys:**
       - defence in depth, since the key opens only `dustin@odin-dev`;
       - odin-dev's sshd log (`Accepted publickey … SHA256:<fp>`) tells
         sandbox logins from host logins, the target-side attribution decision
         1 otherwise lacks;
       - revoking sandbox access is one `authorized_keys` line.
     - **Cost:** one key in custody, plus a target-side write per future
       target. Two-way: a later ceremony can swap it.
   - **For leg B,** one record at odin-dev:
     - self-requester;
     - key `SHA256:0hhsMx64…` (odin-dev's own `~/.ssh/id_ed25519`, already
       authorized at frigg `core` and fulla `proxenos`);
     - the target's user and host keys; the target (frigg or fulla) is named
       at the ops window.
   - **Other targets** are added on demand; each record is standing authority
     for every declaring sandbox on its seat.
   - **Rejected:** records for all three mac-dev targets now, which is
     standing authority without demand.

10. **The live evidence has two legs: AVF on mac-dev, and an odin-dev leg.**
    - **Leg A:** an AVF sandbox on mac-dev (`on`) → odin-dev.
    - **Leg B:** a container-tier sandbox on odin-dev → frigg or fulla.
      odin-dev is armed `on` for a scheduled window, with records for any
      other brokered sign in that window, and disarmed after.
      - **Pre-arm step:** leg B first shows decision 2's refusal live at
        `off`.
      - **Firecracker:** included only if the selfhost gets `firecracker` on
        its PATH for the window. It is at `~/fc-spike/bin`, not on PATH, so
        the selfhost offers no Firecracker tier today.
    - **Whatever tier is not exercised** is named in the close (the
      gortyn/phase-4 decision-13 precedent).
    - **Rejected:** an AVF-only live leg.

11. **No `SandboxLifecycle` attenuation axis [O4].**
    - **Why not.** An axis would be proto field 3 on tag 26, AND inert on the
      recipe path: `recipe_launch` mints its own lifecycle grant from the
      recipe, the way `allow_writable_binds` is "single-seat inert".
      - With `CapabilityIssue` unbounded, a session could mint an `SshDial`
        itself and use the host door.
      - The control that would bite is an organization ceiling over tag 27
        (ADR 0035 decision 6), which forbids fleet SSH from both doors.
    - **Trigger to revisit:** a delegation bound on `CapabilityIssue`, or ADR
      0035's ceilings being built.
    - **Reversibility.** Adding the axis later is additive (absent ⇒ `true`,
      the `allow_writable_binds` precedent).

12. **Names are deferred [O3].**
    - **The typed form.** The operator or harness types `user@<uuid>.mesh`.
      Guest ssh runs as root and defaults the remote user to `root`.
    - **`remote-gate`** takes `FLEET_LINUX_HOST=dustin@<uuid>.mesh`;
      `fleet.env` is gitignored, so a sandbox clone has none.
    - **Why defer.** Generated `Host`/`User` stanzas need a name field on the
      recipe's Ssh row: a permanent `AllowedDestination` proto field, the one
      one-way door among these calls. It could conflict with the naming layer
      the roadmap points at (phone-held petnames, ADR 0031 decision 7;
      `future/0065`).
    - **A hypothesis to try at 5.4:** a guest-side `Host` alias in a writable
      home directory (`HostName <uuid>.mesh`). OpenSSH reads it before the
      system drop-in, and host-key lookup uses the `HostName`, so the pins
      still match.
    - **A coupling for later.** If names ever add a seat spelling that the
      PROXY admits, P5-3b's `known_hosts` guard must name it too. The guard
      is complete only because the admitted spellings are exactly
      `<uuid>.mesh` and `<uuid>.mesh.` (round 3's Q10).

13. **ADR 0037 gets a dated amendment [O5].**
    - The amendment lands at close, because ADRs describe what is built. ADR
      0037 decision 3's "no invariant clause is amended" is the sentence that
      changes.
    - gortyn/phase-2 decision 8's note is superseded by a pointer, not edited.
    - **Rejected:** a new ADR 0038. It would be more discoverable, but it
      splits the SSH-egress story. Both are two-way; this was taste.

(O6, guest scratch tmpfs, was cut at the 2026-09-24 review: it is a platform
limitation for every multiplexing harness, tracked as `future/0151`.)

## The normative surface

**Reused unchanged:**
- **The `proxenos/ssh/1` wire.** `SshOpenFrame` has only `target_service` (tag
  1), and its pump already propagates half-closes (P5-8).
- **Admission-v1.** The dialer is the SEAT: `dialer_device_uuids` +
  `target_services = ["ssh"]`. The seq-8 records are in
  `results/transcripts/hermes-demo-ceremony-grants-seq8.json`.
- **`SshDial` (tag 27) on the wire.** Its doc and proto comment, "minted per
  dial" and "pre-issued dial authority will be `AgentBound`", are updated for
  the recipe pre-issue.
- **The dialer.** `MeshSshDialer`'s behaviour is reused; its signature gains
  the sandbox (P5-4).
- **The egress bounds and checks.**
  - CONNECT passthrough.
  - `HEAD_READ_DEADLINE` (30 s).
  - `MAX_INFLIGHT_EGRESS` (256): the permit is held across the dial and the
    splice.
  - The per-CONNECT `NetworkPolicy` re-check.
- **The audit surface.**
  - The four `network.*` kinds. Their reason set grows by four:
    `mesh_stream_limit`, `mesh_unavailable`, `mesh_self_target`,
    `mesh_seat_unpinned`.
  - The audit envelope's `actor_sandbox` column.
- **The client plumbing.**
  - The `SshClientFiles` control frame (tag 17).
  - The pin file's format: `# pinned <uuid>.mesh <ts>` then `<uuid>.mesh
    <type> <base64>` lines.

**Changes, by crate.** The kernel, sandbox and daemon items below are
corrected in §Review, "Planning corrections".
- **`proxenos-capabilities`:**
  - a named `.mesh` shape check, called at the writer and use doors; decode is
    unchanged (P5-1a);
  - the `SshDial` doc text.
- **`proxenos-recipes`:** the store's insert/reseed and the launch resolver
  call the shape check; shared structural validation and decode stay
  unchanged.
- **The app (`app/src-tauri`):** the replace path checks the stored original
  and the replacement before any removal (P5-1a). It already depends on
  `proxenos-capabilities`, so no new dependency.
- **`proxenos-kernel`:**
  - `recipe_launch`'s conditional `SshDial` pre-issue and posture refusal
    (P5-1b, P5-13);
  - the create core's raw-create refusal and the in-process threading of the
    id (P5-12);
  - the `IssueCapability` and `AttenuateCapability` doors call the shape check
    on a new `NetworkPolicy` grant (P5-1a);
  - a verify-only `SshPinStore` method (P5-3a);
  - the host dial door (tag 102) refuses its own seat (P5-15);
  - `SshDialer::open_ssh` gains the requesting sandbox, and `FakeSshDialer`
    follows (P5-4).
- **`proxenos-sandbox`:**
  - `SandboxRegistry::create` gains the `SshDial` id, and `RegisteredPolicy`
    gains it and the owning user;
  - the proxy's `.mesh` claim, rungs, cap and WARN (P5-2a/b, P5-7, P5-14);
  - a one-implementer dial-seam trait with a late-bound slot (P5-2c). This is
    forced by the dependency direction: the kernel depends on the sandbox
    crate, never the reverse. The precedents are `AgentConnectionSink` +
    `ForwarderSlot`.
  - the HCS pre-gate (P5-9);
  - the `known_hosts` derivation's per-source provenance, with the pin file
    as the only positive source for `.mesh`, and the
    `Skipped::MeshSeatUnpinned` variant (P5-3b).
- **`proxenos-daemon`:**
  - the seam's adapter over `MeshSshDialer` + `SshPinStore` (P5-2c);
  - `FlowAuditRow`'s sandbox (P5-4);
  - the signing site's `actor_sandbox` (P5-4, 0150's signing half);
  - the pin file handed to the derivation as its own source, beside
    `operator_known_hosts_sources` (P5-3b).
- **`proxenos-audit` + `proto/audit_events.proto`'s reason comment:**
  `mesh_stream_limit`, `mesh_unavailable`, `mesh_self_target` and
  `mesh_seat_unpinned` appended.
- **Normative text:** P5-10, at close.

**The proxy's ladder with the `.mesh` branch.** Step numbers are
`egress/proxy.rs`'s own; rows 6a–6e and 8 are `.mesh`-only. Every `.mesh` rung
reads the host as `DnsHostPattern::matches` normalizes it: ASCII-lowercased,
one trailing dot stripped.

| Step | Rung | Refusal |
|---|---|---|
| 1–3 | attribution, registry lookup, the head read | unchanged |
| 4 | the policy read (`admitting_protocol`), `network.connection_attempted` | — |
| 5 | no admitting protocol (an undeclared seat); or, for a `.mesh` host, anything short of ALL of: a canonical `<uuid>.mesh`, port 22, `Ssh` admitting, and every `.mesh` row of the registered policy passing P5-1a's check (P5-2a) | 403 `denied{destination_not_in_policy}` |
| 6 | the `NetworkPolicy` re-check | 403 via `denial_reason()` (+ P5-14's WARN on `capability_revoked`) |
| 6a | the `SshDial` re-check: required value exactly `SshDial{[that uuid]}`, never empty (the empty set is the lattice bottom); `calling_sandbox` set; no ownership pre-check (the id comes from the registry, minted for this sandbox's owner). No id registered ⇒ `policy_disagrees_with_capability` | 403 via `denial_reason()` (+ P5-14's WARN) |
| 6b | the seam unset (mesh off) | 403 `denied{mesh_unavailable}` |
| 6c | the target is the local seat (a RAM read; an absent seat uuid skips the rung and subsequent rungs determine the outcome) | 403 `denied{mesh_self_target}` |
| 6d | local pin read: the store holds no key for the uuid, or cannot be read/parsed (a fault is never an absent pin; no mesh contact) | 403 `denied{mesh_seat_unpinned}` for no key; 403 `denied{internal}` for a fault |
| 6e | the per-sandbox cap (4), held by the dial's work and then the stream, never by the caller (decision 5) | 403 `denied{mesh_stream_limit}` |
| 7 | `network.connection_allowed` + the `network_connections` row | — |
| 8 | **never the resolver.** The dial and its error map, then verify-only served keys vs freshly read pins; a mismatch, now-absent pin or verification fault drops the stream pre-splice | 502 + `network.connection_closed{clean_close = false}`, zero bytes |
| 9 | the 200, `copy_bidirectional` | as TCP egress |

The mirror table has no clean-close column, so a step-8 refusal (a dial error
or verification refusal) reads `allowed`, 0 bytes, ended. Only the audit row
distinguishes it; recorded, not changed. Every refusal decidable from local
state at the pre-check comes before step 7 and writes `denied`. A pin removed
or a store fault arising later is a step-8 refusal, not a retroactive denial.

**Two doors, one dialer.** The branch reuses the host door's (tag 102) dialer,
capability class and pin store. Their trust policy differs in exactly **one
behaviour**: an unpinned seat is refused, before any mesh contact, instead of
being dialed and pinned. That holds because P5-15 gives the host door the
self-target rung it lacked (the 2026-09-27 design review's F4).

Two further differences are not trust policy, and are recorded as such (the
Codex review's Q2; the operator's ruling):
- **Rung order.** The host door checks the seam before the capability; the
  branch checks its capabilities first. This changes only which refusal wins,
  and only when two faults coincide. Neither ladder is reordered; each door's
  own precedence is pinned.
- **The cap** is the branch's alone (decision 5). Its untrusted caller is the
  sandbox, not the operator's own door.

The table below is pinned against both doors (P5-2c):

| Rung | Host door (tag 102) | Egress branch |
|---|---|---|
| rung order | uuid → service → self (P5-15) → seam → pin store → capability → dial → pin | policy → capabilities (6, 6a) → seam → self → pin read → cap → `allowed` → dial → verify |
| capability | client-supplied `SshDial`, ownership pre-check, `calling_sandbox: None` | registry-held pre-issued `SshDial`, `calling_sandbox` set |
| seam unset | `unavailable` | 403 `mesh_unavailable` |
| self target | `bad_request`, before the seam (P5-15) | 403 `mesh_self_target` |
| **unpinned** | **dial, then pin on first contact (host-side TOFU)** | **403 `mesh_seat_unpinned`, no mesh contact — the one trust-policy divergence** |
| dial errors | the documented map (`not_found` / `unavailable` / `permission_denied` / `internal`) | 502 |
| mismatch | `permission_denied` with the `ssh-keygen -R`-style remedy | 502 |
| pin-store fault | `internal` after the dial | 403 `internal` at the local read; 502 if verification faults after the dial |
| per-sandbox cap | none | 403 `mesh_stream_limit` (4; decision 5) |

**Audit.**
- **No new kind:** registered kinds stay **60**.
- **Four appended network reasons:** `mesh_stream_limit`, `mesh_unavailable`,
  `mesh_self_target`, `mesh_seat_unpinned`.
- **The dialer's `ssh.stream_closed` row** carries `actor_sandbox` for a
  branch stream, and NULL for the host door.
- **A sandbox's signing `grant.allowed` / `grant.denied`** carry
  `actor_sandbox` (0150's signing half).
- **Correlation.** The `network.*` row and the flow row correlate by sandbox
  and time, not by a shared id. On an errored close the proxy zeroes its byte
  counts while the flow row keeps real ones. Recorded, not fixed.

**Configuration:** none new. Posture is read, never written.

## Milestones and gates

**Branch model.**
- One code feature branch, **`gortyn/phase-5`**, cut from `main`. Its PR to
  `main` opens as a DRAFT at the first push, so every push runs every lane,
  Windows included; that run is the accepted-tree verdict and the only place
  evidence is collected.
- Milestone work arrives by sub-PRs into the feature branch. The bar there is
  `scripts/gate.sh fast`, plus `gate.sh win` when a shared file moves.
- `main` moves ONCE, at the close.
- Labels `gortyn/5.x`; evidence in `results/M5.x.jsonl`.

| Milestone | Scope | Gates |
|---|---|---|
| **5.1 the declaration, INERT** | The shape rule at its doors, the app's replace guard included; the conditional pre-issue with the id + owner threaded to the registered entry; the raw-create and posture refusals; the HCS pre-gate; the proxy claims the whole `.mesh` suffix (with no seam, every `.mesh` CONNECT reaching row 6b answers 403 `mesh_unavailable` before step 7 — never the resolver, which closes today's exposure); the `SshDial` doc text. No configuration can reach a seat | P5-1a, P5-1b, P5-2a, P5-9, P5-12, P5-13 |
| **5.2 pins** | The fallible verify-only method; the pin file as the guest's only positive `known_hosts` source for `.mesh`; the unpinned WARN from the store's state | P5-3a, P5-3b |
| **5.3 the branch** | The `SshDial` rung, the local pre-7 rungs, the cap, the seam + slot + daemon adapter, attribution (+ 0150's signing half), close semantics, the revoked-authority WARN, the host door's self rung. **Ship gate: a code-complete security review of the branch diff (Fable)**, findings dispositioned, before any fleet work | P5-2b, P5-2c, P5-4, P5-7, P5-8, P5-14, P5-15 |
| *fleet-ops window* (not a milestone) | The one ceremony (decision 8), whichever comes first | P5-6; clause-4 record `results/M5-fleet-ops.md` |
| **5.4 evaluate + close** | Legs A and B on a CI-green head; the live cap measurement; the normative text; close texts; `0.28.0`; `tools/release/verify-close.sh 0.28.0` exits 0 | P5-5, P5-10, P5-11 |

### Numbered normative items

**The close-text rule.**
- One obligation per number. Where a number bundles several, the close carries
  one line per sub-obligation.
- Each obligation is observable from a test.
- None closes without a per-item close-text line: what shipped, the deviation,
  and the pinning test *proved to discriminate* (a splice that turns it red,
  run id recorded).
- The draft's numbers P5-1…P5-11 are kept stable. Splits take letters (the
  P4-34a–d precedent), and new obligations are appended (P5-12…P5-15).

Every "Pin" below is an intent; its exact shape is the build session's.

**5.1 — the declaration, inert**

- **P5-1a — the `.mesh` shape rule** (proxenos-capabilities).
  - **Scope.** It applies to a destination whose host, after
    `DnsHostPattern::parse`'s normalization (lowercased, trailing dot
    stripped), is `mesh` or ends in `.mesh`.
  - **Valid iff:**
    - the host is exactly ONE label before `.mesh`, and that label is a
      canonical hyphenated uuid (8-4-4-4-12);
    - protocols are exactly `[Ssh]`;
    - ports are `[]` or `[22]`;
    - it is never a glob whose apex is `mesh` or ends in `.mesh`: `*.mesh`
      would reach every seat.
  - **Case.** Case is normalized before the rule sees the host, so an
    uppercase uuid passes and a non-canonical SPELLING is refused (the 32-hex
    form).
  - **Where it runs** (the 2026-09-27 design review's F1; the operator's
    ruling). ONE named check in `proxenos-capabilities`, called at every door
    that WRITES a row or USES one:
    - `RecipeStore::insert_recipe` and `reseed_if_unmodified`, before writing
      the new descriptor. These cover CLI and app registration, default
      seeding and the exact-GitHub reseed. `--base-url`-derived rows reach the
      same writer. `recipe register --ssh` exists since gortyn/3.4 and needs
      no flag change;
    - **the app's replace path** (the Codex review's Q5; the operator's
      ruling). The app has no update RPC. An edit or an enable toggle is
      remove → register, restoring the original if the register fails
      (`app/src-tauri/src/recipes.rs:353-381,444-459`). The writer would
      refuse that restore for a legacy row, so the recipe would be lost.
      Before removing anything, the app runs the same named check on BOTH
      the stored original and the replacement. If either fails, it refuses
      with a fix-it message and deletes nothing. A legacy row is then removed
      only by an explicit remove ("remove it and register a corrected one");
    - the `IssueCapability` door and the child grant at `AttenuateCapability`,
      which refuse a `NetworkPolicy` carrying a malformed `.mesh` row before
      persistence. Keep the existing caller/ownership gates and grant decode;
      attenuation's subset check does not establish the new shape rule;
    - `recipe_launch`, through `resolve_launch`, before any mint;
    - the proxy, at every `.mesh` CONNECT, over every `.mesh` row of the
      registered policy plus the request itself (P5-2a).

    Raw create cannot write or use a `.mesh` row: P5-12 refuses all of them.
  - **Decode is unchanged.**
    - Every stored row decodes through `AllowedDestination::new`.
    - Recipe decode also calls `HarnessRecipe::validate`
      (`recipes/src/codec.rs:44-48`). Keep that shared structural validation
      unchanged; the new writer/use check is separate from it.
    - The listings (`list_recipes`, `list_by_session`, `list_by_user`) fail
      whole on one undecodable row.
    - That includes `revoke_session_capabilities` at session close, which
      would then leave that session's capabilities unrevoked.
    - So the check is never put in `new` or in the shared recipe validation.
      A stored row that violates it (`recipe register --ssh` has accepted
      such rows since gortyn/3.4) still lists and still revokes. It is refused
      at launch and at CONNECT. Existing structural decode failures remain
      failures; no row-skipping listing or migration is introduced.
    - *Later (2026-12-21, PR #998, owed release-readiness/t13/15): two
      statements above no longer hold for the session close.
      `revoke_session_capabilities` no longer reads through
      `list_by_session`. Its own read takes only each live row's id, parent
      and owner, never a grant, and skips a row whose id or owner it cannot
      read, so one undecodable row no longer leaves the session's
      other capabilities unrevoked. That read is a row-skipping listing, for the
      close alone (rr-close-read-skips-rows-1). The three listings named above
      still fail whole, and that is still a reason to keep the check out of
      `new`. In the pin
      `a_pre_rule_mesh_policy_row_lists_and_its_session_close_revokes_everything`,
      the listing half still guards the decode; the close half no longer
      depends on it.*
  - **Not here:** the own-seat uuid. The capabilities crate has no notion of
    the local seat, so that refusal is P5-2c's runtime rung.
  - *Pin:* a table + proptest over the shape.
    - Refused: a non-uuid label, the 32-hex form, `a.<uuid>.mesh`, `*.mesh`,
      `*.<uuid>.mesh`, the bare `mesh`, port 2222, `[Https]`, `[Ssh, Https]`,
      `[Tcp]` on 22.
    - Admitted: `<uuid>.mesh` with `[]` and with `[22]`; an uppercase uuid
      normalizes and passes.
    - Plus the legacy-row tests:
      - a pre-rule `*.mesh` recipe blob, inserted without the new writer
        gate, still gets/lists and is refused at launch before any mint;
      - a pre-rule `*.mesh` `NetworkPolicy` capability row still lists, and
        its session's close revokes every capability.
    - Plus one test per writer/use door: each refuses a malformed row before
      writing or using it. Cover seed/reseed and app registration as well as
      the CLI. At attenuation, a legacy `*.mesh` parent cannot create a
      malformed child (for example `bad.mesh`); no child row is stored. A
      valid child still attenuates under the existing lattice.
    - Plus the app's replace path: a toggle and an edit of a legacy `*.mesh`
      recipe, and an edit to a malformed replacement, are each refused
      before any removal, and the stored row survives.
      - **Which test discriminates** (corrected 2026-09-27, the review's
        round-2 Q8). The toggle cannot prove the original-row check: its
        replacement carries the same malformed row, so a replacement-only
        check refuses it too. It stays as a regression test.
      - The discriminating fixture is an EDIT of a malformed stored original
        to a VALID replacement. Correct code refuses before any removal, and
        the stored row is unchanged.
      - Proved against a splice that checks only the replacement: that splice
        proceeds and removes the row. Forcing the replacement's registration
        to fail then shows the loss: the writer refuses to restore the
        malformed original.
      - The forced failure is a name collision. The valid replacement takes
        the name of another ENABLED recipe, which hits the partial unique
        index (`store/migrations/0005_harness_recipes.sql:36`). Assert that
        the original DESCRIPTOR is gone, not just its id, because a
        successful restore gets a new id.

- **P5-1b — `recipe_launch` pre-issues exactly `SshDial{declared uuids}`.**
  - **The mint.** A recipe with ≥ 1 `.mesh` row gets ONE `issue` of `SshDial {
    target_device_uuids }`:
    - the declared uuids, canonical and deduplicated (construction does not
      canonicalize, and nothing dedupes);
    - session-bound;
    - labelled `recipe_launch.<name>.ssh_dial`;
    - issued beside the `NetworkPolicy`.
  - **A recipe with no `.mesh` row** issues exactly what it did before.
  - **Threading.** The id and the owning user reach the sandbox's
    `RegisteredPolicy` in-process (decision 3).
  - **Audit.** `recipe.launched` is unchanged; `capability.issued` records the
    mint.
  - **Documentation.** Update `grant.rs`'s `SshDial` documentation and
    `proto/capabilities.proto`'s tag-27 comment for both the host's per-dial
    mint and this session-bound recipe pre-issue. `AgentBound` remains ADR
    0031's deferred successor; no wire field changes.
  - *Pin:* the P4-34a shape:
    - the issued count moves by exactly one over a measured non-`.mesh`
      baseline;
    - the grant's exact value, label and binding;
    - re-checks both ways: a declared uuid passes, an undeclared one fails
      `GrantExceeded`;
    - an extra, a missing and an empty declared set each fail;
    - the registered entry carries the id and the owner.
  - *Amended 2026-09-28 (the 5.3 security review's U2; the operator's
    ruling).* A failed create REVOKES every pre-issue before the error
    returns (`revoke_after_failed_create`). A backend can fail after
    registering the sandbox's egress entry and leave the sandbox running
    (`future/0155`, which records the backend half); revoked, its
    `NetworkPolicy` and `SshDial` refuse every later CONNECT. A failure
    before the create leaves the pre-issues to cascade at session close, as
    before: no sandbox exists to hold them. *Pin:*
    `a_failed_create_revokes_the_launchs_pre_issues`.
  - *Amended 2026-12-21 (`rr-core-plan-2`; the operator's ruling).* A failure
    before the create no longer leaves the pre-issues to cascade: a launch that
    returns an error there (a pre-issue that fails, or a caller gone) first
    REVOKES the ones it had made, best effort, as a failed create does. A
    launch dropped at daemon shutdown returns no error and is not covered.
    *Pins:* `a_refused_credential_handle_revokes_the_launchs_pre_issues` and
    `a_mint_that_fails_revokes_the_pre_issues_before_it`.

- **P5-2a — the proxy claims the `.mesh` suffix.**
  - A CONNECT whose host, normalized exactly as `DnsHostPattern::matches`
    normalizes it (ASCII-lowercased, ONE trailing dot stripped), is `mesh` or
    ends in `.mesh` NEVER reaches `TcpStream::connect`, whatever its port or
    admitting label:
    mesh or refuse (gortyn/phase-2 decision 8's "mesh or nothing"). This is
    defence in depth behind P5-1a.
  - **Row 5 for a `.mesh` host** (the Codex review's Q4). The check must
    judge the whole request, for two reasons:
    - `admitting_protocol` returns a protocol, not the row that admitted it;
    - the mesh dial carries no port, so `K.mesh:2222` would reach the same
      sshd as `:22`.

    A `.mesh` CONNECT passes row 5 only if ALL of these hold:
    - the normalized host is a canonical `<uuid>.mesh`;
    - the request's port is 22;
    - the admitting protocol is `Ssh`;
    - EVERY `.mesh` row in the registered policy passes P5-1a's named check.

    Otherwise it is refused 403 `destination_not_in_policy`.
  - **A policy holding any malformed `.mesh` row refuses every `.mesh`
    CONNECT.** Launch (P5-1a) and raw create (P5-12) cannot register such a
    policy, so meeting one means a bypass. The branch then fails closed rather
    than judging the well-formed rows alone.
  - The branch receives the normalized label.
  - At 5.1 the seam does not exist, so every `.mesh` CONNECT reaching row 6b
    answers 403 `denied{mesh_unavailable}` before step 7. Earlier policy and
    capability refusals keep their outcomes. The reason is appended in 5.1;
    the additional `SshDial` check at row 6a lands in 5.3.
  - *Pin:* a resolver-never test over a non-uuid `.mesh`, a `.mesh:2222`, an
    `Https`-labelled `.mesh` host, and `<uuid>.mesh.` and `<UUID>.MESH.` (the
    trailing-dot forms `matches` admits), each admitted by a policy built
    around P5-1a. It is proved against a splice that removes the claim: the
    resolver is reached.
  - *Pin (Q4):* the row-5 cases each assert the exact
    `destination_not_in_policy`. The cases: `[Https]` on 22, `[Ssh]` on 2222,
    a `*.mesh` glob admitting K, and a valid K row beside a malformed row.
    - At 5.1 a request that passed row 5 would answer `mesh_unavailable`, so
      the reason discriminates. A resolver-never assertion alone does not
      prove a refusal.
    - 5.3 re-runs the rows through the fake dialer and asserts zero opens.
    - Proved against a splice that checks the host alone.

- **P5-9 — HCS refuses a `.mesh` destination at create.**
  - **The gate.** A sibling of `agent_socket_refused_by_platform` inside
    `SandboxRegistryImpl::create`.
    - An HCS create whose policy carries a `.mesh` row →
      `SandboxError::FeatureUnsupported` → `bad_request "feature not
      supported: …"`, typed at create and never a runtime 502.
    - HCS registers the egress policy and its HvSocket loop calls the shared
      `serve`, so without the gate the branch would be reachable.
  - **Timing.** On the recipe path the `SshDial` is minted before the gate
    fires. That is harmless: it is session-bound, like the tag-28 precedent.
  - **Where the pin runs.** The gate is `cfg!(target_os = "windows")`, as the
    agent directive's is, so its pin runs on CI's Windows lane (and `gate.sh
    win` compiles it). The other lanes pin that non-HCS tiers admit `.mesh`.
  - **Parity.** The Windows fleet-SSH parity candidate gains this as its
    fourth gap.

- **P5-12 — raw create refuses a `.mesh` destination.**
  - A raw `SandboxCreateRequest` whose spec's policy carries any `.mesh` row →
    `bad_request` ("fleet-seat destinations are recipe-only"), in the create
    core's allow-list arm, before any backend work.
  - *Pin:* rows —
    - a raw create with a `.mesh` row is refused;
    - the same policy through `recipe_launch` is admitted (at `on`);
    - a raw create without `.mesh` is unchanged.

    Proved against a splice that deletes the refusal: the raw create succeeds.

- **P5-13 — posture: refused unless `on`, before any mint.**
  - `recipe_launch` of a recipe with ≥ 1 `.mesh` row, on a seat whose posture
    is `off` or `audit`, answers `bad_request`. The message names the posture
    and the arming runbook.
  - It comes before ANY capability is minted: the
    `missing_sandbox_backend_fails_fast_without_minting` precedent.
  - A recipe may still be REGISTERED at any posture; launch is the gate.
  - **No grant plane** (`Kernel.grants` is `None`, which happens in kernel
    tests only) counts as `off`: refused. The per-posture table needs a rig
    that builds a `GrantPlane` per posture. Only two kernel integration tests
    build one today (`handshake.rs:165`, `grant_ledger.rs:303`); that rig work
    is budgeted in 5.1.
  - *Pin:* a table over (off, audit, on) × (`.mesh`, none). Only (on, `.mesh`)
    and (any, none) launch, and a refused row leaves the capability count
    unchanged. Proved against a splice that moves the check after the mint (a
    count assertion reds it), and one that drops `audit` from the refused set.

*Close texts (2026-09-28, gortyn/5.1 — the declaration, INERT. Evidence
[`results/M5.1.jsonl`](results/M5.1.jsonl), collected on CI run 36363358622 at
`d3557861` — every lane green, Windows included; verdict MET. The record
REFERENCES the items below by pinned line; these close texts are the
authority. Built on sub-PR [#410](https://github.com/proxenos-systems/proxenos/pull/410)
into the integration branch (#409). Splice run ids are panoptest
`discriminate` / `discriminate-package` run ids (`.panoptest/runs/<id>/`),
each run on the code head `d3557861` with ONE hand edit applied and the file
restored from memory afterwards; every one is `kind: met` — under `expect =
"fail"`, met means the selected test FAILED under the splice.*

*The kickoff's open questions, answered by the build:*

1. **Q1 (decode-lenient)** — as ruled (F1): the rule is ONE named check,
   `NetworkPolicy::check_mesh_shape`, at the writer and use doors, never in
   `AllowedDestination::new` or `HarnessRecipe::validate`.
2. **Q2 (the registry signature)** — one small struct,
   `EgressCapabilities { network_policy, ssh_dial }`, replaces the positional
   `network_policy_cap`: a second positional parameter would cross clippy's
   argument ceiling on the trait and all four backends, and the named fields
   read better at the call sites.
3. **Q3 (raw vs recipe at the create core)** — an explicit
   `CreateOrigin::{Raw, Recipe { ssh_dial }}` argument to
   `create_sandbox_in_process`.
4. **Q4 (no grant plane)** — counts as `off` (F6); a row of the posture table.
5. **Q5 (P5-2a's construction)** — nothing special: the rule is not in the
   constructors, so the proxy tests register malformed `.mesh` rows directly.

- **P5-1a — the `.mesh` shape rule, at its writer and use doors.** Shipped
  (`4fb3c6cf`, `6035bcdb`): ONE named check in `proxenos-capabilities`,
  `NetworkPolicy::check_mesh_shape()` (over
  `AllowedDestination::check_mesh_shape`), returning the declared seats —
  canonical, deduplicated, sorted. A `.mesh` row is well-formed iff it is an
  EXACT host of one canonical hyphenated uuid label before `.mesh`
  (`Uuid::hyphenated()` round trip, so the 32-hex, braced and URN forms
  refuse), protocols exactly `[Ssh]`, ports `[]` or `[22]`; a glob in the
  suffix never is. Differs from the spec: nothing; the doors are the ruled
  list (F1, Codex F1/F2/Q5). One line per sub-obligation:
  - *The rule.* Pinned by `mesh_shape_table` (the PRD's refused and admitted
    rows, each refused row also beside a well-formed seat) and its twin
    `mesh_shape_proptest` (an admitted row admits ONLY its seat, on 22, over
    ssh, through `admits`; its generator is biased toward rows one clause
    from well-formed, because a uniform one admits ~1 case in 200).
    DISCRIMINATED: the protocols clause spliced out (run `20260928-010021Z-98458-000000`);
    the ports clause (run `20260928-010034Z-98818-000000`); the glob clause (run
    `20260928-010047Z-99084-000000`); the canonical-spelling round trip (run
    `20260928-010101Z-99350-000000`).
  - *Decode unchanged.* A pre-rule `*.mesh` `NetworkPolicy` row lists by
    session and by user and its session's close revokes every capability
    (`a_pre_rule_mesh_policy_row_lists_and_its_session_close_revokes_everything`);
    a pre-rule recipe blob gets and lists beside an ordinary recipe
    (`a_pre_rule_mesh_row_still_gets_and_lists`). DISCRIMINATED: the rule
    moved into `AllowedDestination::new` reds both (run `20260928-010115Z-99689-000000`) —
    the engine test at the session listing itself ("one pre-rule row never
    fails the session listing"), the recipe twin already at its fixture's
    construction, so the listing proof is the engine test's.
  - *The recipe writer doors.* `RecipeStore::insert_recipe` (CLI and app
    registration, default seeding) and `reseed_if_unmodified` refuse before
    writing (`registration_refuses_a_malformed_seat_before_writing`,
    `seeding_refuses_a_malformed_seat`,
    `register_refuses_a_malformed_seat_over_the_wire`,
    `reseed_refuses_a_malformed_new_shape_and_leaves_the_row`).
    DISCRIMINATED: the insert check removed (run `20260928-010130Z-180-000000`); the reseed
    check removed (run `20260928-010146Z-826-000000`).
  - *The launch use door.* `resolve_launch` refuses before `recipe_launch`
    mints anything (`a_malformed_seat_is_refused_at_resolution_and_a_well_formed_one_resolves`,
    `a_pre_rule_mesh_recipe_is_refused_at_launch_before_any_mint`: no
    `capability.issued`, no create). DISCRIMINATED: the check made lenient
    (run `20260928-010154Z-1122-000000`).
  - *The grant writer doors.* `IssueCapability` and `AttenuateCapability`'s
    child refuse before persistence; under a legacy `*.mesh` parent the
    lattice alone would admit `bad.mesh`
    (`issue_refuses_a_malformed_seat_policy_before_persisting`,
    `attenuate_under_a_legacy_parent_refuses_a_malformed_child`).
    DISCRIMINATED: the issue door's check removed (run `20260928-010201Z-1380-000000`); the
    attenuate door's (run `20260928-010210Z-1563-000000`).
  - *The app's replace path.* Both descriptors checked before any removal.
    The DISCRIMINATING fixture is the round-2 Q8 edit — a malformed original
    to a valid replacement renamed onto another ENABLED recipe — and it
    asserts the stored DESCRIPTOR survives
    (`an_edit_of_a_malformed_original_to_a_valid_one_deletes_nothing`).
    DISCRIMINATED: the original's check removed — the replacement-only
    splice — reds it (run `20260928-010216Z-1740-000000`), and the toggle test stays
    green under that splice, as the PRD predicted; the replacement's check
    removed reds `an_edit_to_a_malformed_replacement_deletes_nothing` (run
    `20260928-010221Z-1816-000000`). Deviation, recorded: the app test's daemon is
    an in-memory stub applying the writer's own named check and the
    enabled-name rule, because the real registry's audit log cannot be an app
    dev-dependency (the ts-rs lane builds tests without protoc); both refusals
    are pinned against the real store in `proxenos-recipes`.
    Superseded by release-readiness T13 (0268), 2026-10-19: an app save or
    toggle is now ONE in-place `UpdateRecipe`, so nothing is removed and there
    is no deletion to guard; the update is a writer door running the same
    named check (`RecipeStore::update_recipe`), pinned by
    `an_update_runs_the_writer_door_rules_and_the_name_index` and, app-side,
    `an_edit_to_a_malformed_seat_changes_nothing`.
- **P5-1b — `recipe_launch` pre-issues exactly `SshDial{declared uuids}`.**
  Shipped (`f0f0fdda`): a recipe with ≥ 1 seat gets ONE session-bound
  `SshDial` over `ResolvedLaunch::fleet_seats` (the shape rule's canonical,
  deduplicated set), labelled `recipe_launch.<name>.ssh_dial`, beside the
  `NetworkPolicy`; the create core value-checks it against exactly the
  declared seats, never the empty set; the id and the owner reach the
  sandbox's `RegisteredPolicy` in-process through
  `SandboxRegistry::create(…, EgressCapabilities)`. `recipe.launched` is
  unchanged. The `SshDial` doc (`grant.rs`) and tag 27's proto comment name
  the recipe pre-issue. Differs from the spec: the registry signature takes
  a struct, not a second positional id (Q2). Pinned by
  `a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats`
  (+1 `capability.issued` over a MEASURED non-seat baseline; the exact value,
  label, owner and binding; the id and owner at the registry; re-checks both
  ways, `GrantExceeded` for an undeclared seat) and
  `registration_carries_the_owner_and_the_ssh_dial_id`. DISCRIMINATED: an
  extra seat minted (run `20260928-010225Z-1891-000000`); a missing one (run
  `20260928-010232Z-2079-000000`); the empty set (run `20260928-010239Z-2251-000000`); the registration
  dropping the dial id (run `20260928-010245Z-2428-000000`). Not pinned per backend:
  the four backends' pass-through is one shared registration call now,
  compiled on every lane.
  *Re-closed 2026-09-28 (the 5.3 security review's U2; the operator's
  ruling):* a failed create revokes every pre-issue before the error
  returns. Pinned by `a_failed_create_revokes_the_launchs_pre_issues` (a
  backend failing after it saw the ids: the lifecycle, `NetworkPolicy` and
  `SshDial` each revoked with the reason, three `capability.revoked` rows, the
  dial's re-check `Revoked`) and
  `a_failed_create_revokes_every_kind_of_pre_issue` (all six kinds: every
  `recipe_launch.<name>.*` capability revoked, one row each). DISCRIMINATED:
  the revocation removed (run `20260928-092732Z-23851-000000`); the presence, forward and
  credential-use pre-issues each left out (runs `20260928-092739Z-24149-000000`, `20260928-092745Z-24378-000000`, `20260928-092751Z-24665-000000`). The
  backend half is `future/0155`.
- **P5-2a — the proxy claims the `.mesh` suffix.** Shipped (`23347f37`): a
  CONNECT whose host, normalized as `matches` normalizes it, is `mesh` or
  ends in `.mesh` never reaches `TcpStream::connect`. Row 5 judges the whole
  request and the whole policy (canonical `<uuid>.mesh`, port 22, `Ssh`
  admitting, every `.mesh` row well-formed) → else 403
  `destination_not_in_policy`; a request that passes answers 403
  `denied{mesh_unavailable}` before step 7 (row 6b; the reason appended to
  `NETWORK_DENIAL_REASONS` and the proto comment). Differs from the spec:
  nothing. Pinned by `a_mesh_connect_never_reaches_the_resolver` (a
  non-uuid label, `:2222`, an `Https` label, `<uuid>.mesh.`, `<UUID>.MESH.`
  and the canonical seat — each ADMITTED by its registered policy, each a
  403 with its exact reason and zero `allowed`/`closed` rows) and
  `row_five_refuses_a_mesh_request_short_of_the_whole_check` (`[Https]` on
  22, `[Ssh]` on 2222, a `*.mesh` glob, a valid seat beside a malformed row —
  each EXACTLY `destination_not_in_policy`). DISCRIMINATED: the claim removed
  — the resolver is reached, 502 (run `20260928-010336Z-3424-000000`); row 5 checking the
  host alone (run `20260928-010348Z-3637-000000`); row 5 without the whole-policy check
  (run `20260928-010401Z-3846-000000`); row 6b removed (run `20260928-010414Z-4058-000000`).
- **P5-9 — HCS refuses a `.mesh` destination at create.** Shipped
  (`a7bc30d7`): `mesh_destination_refused_by_platform`, the sibling of
  `agent_socket_refused_by_platform`, runs right after it in
  `SandboxRegistryImpl::create`; any `.mesh` row on Windows →
  `FeatureUnsupported` → `bad_request "feature not supported: fleet-seat
  (.mesh) destinations are not available on the Windows backend"`. Differs
  from the spec: nothing. Pinned by
  `mesh_destination_platform_door_refuses_on_windows_only` — its refusing
  arm ran on CI's Windows lane (CI run 36363358622), its admitting arm on every
  other lane. DISCRIMINATED on this host: the platform condition dropped
  reds the admitting arm (run `20260928-010324Z-3211-000000`); the refusing arm's
  discriminator is the Windows lane itself, where it is the arm under test.
  Not pinned: the call site inside `create` on Windows (no HCS rig runs
  there); it is one line beside the agent door's.
- **P5-12 — raw create refuses a `.mesh` destination.** Shipped
  (`f0f0fdda`): the create core's `DnsAllowList` arm refuses ANY `.mesh` row
  on `CreateOrigin::Raw` `bad_request` ("fleet-seat (.mesh) destinations are
  recipe-only: declare the seat in a recipe and launch it with
  recipe_launch") before any capability check or backend work. Differs from
  the spec: nothing (the distinction is the explicit `CreateOrigin`, Q3).
  Pinned by `raw_create_refuses_a_fleet_seat_destination` (a well-formed
  seat under an `IssueCapability`-minted policy refused, nothing created;
  the same policy without the seat creates; the recipe path at `on` is
  P5-1b's test). DISCRIMINATED: the refusal deleted — the raw create
  succeeds (run `20260928-010638Z-6197-000000`).
- **P5-13 — posture: refused unless `on`, before any mint.** Shipped
  (`f0f0fdda`): `recipe_launch` refuses a seat-declaring recipe unless
  `Kernel.grants`' posture is `on`, after resolution and before ANY mint;
  `audit` refuses too; no grant plane counts as `off` (F6);
  `RecipeLaunchError::FleetSeatNeedsArmedSeat` → `bad_request` naming the
  posture and `docs/prds/gortyn/phase-1-grant-arming-runbook.md`;
  registration stays allowed. Differs from the spec: nothing. Pinned by
  `a_seat_declaring_recipe_launches_only_at_posture_on` — the (no plane,
  off, audit, on) × (seat, none) table on a per-posture rig (`harness_at`);
  a refused row leaves `capability.issued` and the create count unchanged.
  DISCRIMINATED: `audit` dropped from the refused set (run `20260928-010302Z-2704-000000`);
  no plane read as `on` (run `20260928-010311Z-2871-000000`); a mint moved ahead of the
  check (run `20260928-010317Z-3046-000000`).

**5.2 — pins**

- **P5-3a — a verify-only pin method.**
  - `SshPinStore` gains a method returning a `Result`: successful verdicts
    are `Verified | Mismatch{pinned_at} | Unpinned`; failures retain
    `PinError`. It NEVER writes: no file is created when absent, and no line
    is appended. It lives in `kernel/src/ssh.rs`, sharing the private key-set
    canonicalizer and the served-key validation of `pin_or_verify`.
  - Verification reads the current store under its existing mutex. No entry
    or no file is `Unpinned`; an unreadable/malformed store is an error,
    never `Unpinned`. Empty or malformed served sets and the existing
    size-bound failures remain errors too.
  - *Pin:* verified, mismatch, unpinned, absent file, unreadable/malformed
    store and invalid served material; the store's bytes stay identical (or
    its absence is preserved) on every row. Proved against a splice that
    routes it through `pin_or_verify`: the file gains a pin.

- **P5-3b — the guest's ssh trusts exactly the pins** (decision 4's Q3
  amendment).
  - **Why provenance.** Plumbing concatenates the operator's files into one
    text today, losing each line's source (`ssh_plumbing.rs:173-190`).
    Appending the pin file would let a `K.mesh` line, a `*` wildcard or an
    `@cert-authority *` line in the operator's own files vouch for a seat
    the store has never pinned.
  - **The source.** `<state_dir>/ssh/host-pins` becomes a derivation source
    of its own beside `operator_known_hosts_sources`, and the derivation keeps
    each line's source:
    - for a `.mesh` destination, positive lines come from the pin file
      only;
    - the operator's files contribute only `@revoked` lines to it, copied as
      today, so a key revoked there stays refused in the guest (revocation
      only narrows);
    - no wildcard, glob or `@cert-authority` line from any source vouches
      for a `.mesh` host;
    - every other destination keeps its effective trust; see the composition
      rule next.
  - **The composition rule: pins only, over the WHOLE emitted file**
    (amended 2026-09-27, the Codex review's round-2 Q7; the mechanism ruled
    by the operator at round 3's Q10).
    - **The problem.** The guest reads ONE `known_hosts` file
      (`ssh_plumbing.rs:190-204`). Today an operator positive that an
      ORDINARY declaration matches crosses verbatim (`GlobPolicy::Verbatim`).
      A `* B` kept for `github.com`, or an `@cert-authority * CA` kept for a
      `*.corp.example` declaration, then also matches `K.mesh` in the guest.
      That restores exactly the operator trust decision 4 excludes.
    - **The rule.** In a policy that declares a `.mesh` destination, no
      operator POSITIVE line in the emitted file may match any accepted
      spelling of a declared seat: `<uuid>.mesh` or `<uuid>.mesh.`.
      OpenSSH keeps the terminal dot in its lookup token, and `*,!K.mesh`
      still matches `K.mesh.` (`ssh_plumbing.rs:1315-1328`).
    - **The mechanism: a guard, never a removal** (the operator's ruling,
      round 3's Q10).
      - **The guard.** The derivation decides what to keep exactly as today,
        on the operator's original lines. At emission, a kept operator
        POSITIVE line (`@cert-authority` included) that would match any
        declared seat's spelling crosses with `!<uuid>.mesh,!<uuid>.mesh.`
        appended for EVERY declared seat, in canonical lowercase.
      - **What that preserves.** The line's patterns, negatives, marker and
        key are otherwise unchanged. Its trust AND its blocking effect on
        every ordinary lookup are therefore exactly today's, and only seat
        lookups skip it.
      - **Why not a removal.** Removing a line is not fail-closed (Q10). A
        withheld `* A` can turn `HOST_CHANGED` for
        `[api.corp.example]:2222` into `HOST_NEW`. OpenSSH then falls back
        to the bare name and accepts a key the source store refused. That
        would break the plumbing contract, "a verdict the SOURCE store
        refuses, the derived store refuses too" (`ssh_plumbing.rs:17-33`).
      - **Why the guard is complete.** The spelling set is closed by the
        proxy's own normalization, not enumerated by hand. Row 5 admits
        exactly `<uuid>.mesh` and `<uuid>.mesh.` for a seat (case-folded; one
        terminal dot), and the guest lowercases both lookups. No other
        spelling reaches a seat, so trust for another spelling is moot.
        Decision 12's deferred names must extend this guard with any seat
        spelling they add at the proxy.
      - **A hashed positive** that matches a seat's spelling is WITHHELD: a
        hashed field names exactly one token, so withholding it changes no
        ordinary lookup.
      - Negated elements and `@revoked` lines cross as today, because they
        only narrow. A seat keeps operator revocations but never operator
        trust.
      - **The contract, restated.** For an ordinary destination, "a verdict
        the source refuses, the derived store refuses too" holds unchanged.
        For a seat, the pin store governs: an operator line can refuse
        (`@revoked`) but never vouch.
      - **Budget exhaustion** empties the WHOLE guest file, pins included
        (the existing clear-and-return). Pins appended after an exhausted
        pass could revive a key an unprocessed operator revocation refuses.
    - **Scope.** A policy with NO `.mesh` declaration derives byte for byte
      as today. In one that declares a seat, an ordinary plain positive
      changes only by the appended guard. Seat-matching hashed positives
      are withheld, and the pin source's own lines are added.
    - **Emission details** (the review's round-4 notes; no new design):
      - the negatives go into the emitted HOST field, never the key or
        comment, after today's matching, projection and suppression have
        finished. Nothing is re-matched on the guarded text;
      - today's projection modes stay: a seat is a declared exact
        destination, so a projected operator token can be `k.mesh`, and it
        is guarded like any other plain positive;
      - a hashed field never takes appended negatives, because it holds
        one salt/hash pair: it is withheld;
      - guarding may make two entries identical, and coalescing them changes
        no verdict.
    - **The dotted spelling fails closed** (the operator's ruling,
      re-confirmed on corrected facts at round 3's Q9).
      - The guest's line for a seat is the pin line as written,
        `<uuid>.mesh`. A guest lookup of `<uuid>.mesh.` therefore finds no
        key, and host-key verification fails.
      - An operator's LITERAL line behaves the same way today:
        `api.github.com` does not match `api.github.com.`. The derivation
        never invents a dotted alias for a literal source line. It emits
        dotted tokens only where a source pattern matches them, positive or
        revoked alike, e.g. a `*` or a projected exact token
        (`ssh_plumbing.rs:509-534`).
      - Ordinary dotted trust keeps working exactly as today.
      - The host-pins store's format is unchanged.
  - The existing declared-destination filter yields exactly the declared
    seats' lines; an undeclared pinned seat is absent.
  - **The warning** comes from the pin store's state, never from a missing
    line.
    - A declared seat the store holds no key for yields a
      `Skipped::MeshSeatUnpinned{uuid}` WARN naming the remedy: "dial it once
      from the host (`ssh <uuid>.mesh`), then relaunch".
    - A pin-store read fault is its own WARN, and never reads as unpinned.
    - The file is read once at create. The WARN reaches proxd's log only;
      the 403 `mesh_seat_unpinned` at CONNECT is what the sandbox sees.
  - *Pin:*
    - derivation rows: declared + pinned present; undeclared + pinned
      absent; declared + unpinned absent + the variant; and the WARN text;
    - mixed sources: a `K.mesh` line, a `*` line and an `@cert-authority *`
      line in the operator's files give no effective positive trust for an
      unpinned K, and add no key beside a pinned K's. A guarded operator
      line may still name the literal host;
    - an operator `@revoked` line for a pinned key reaches the guest file,
      and the composed file REFUSES that pinned key. Assert the refusal,
      not the text's presence;
    - **mixed destinations, judged over the whole file** (Q7, Q10). A
      policy declaring `K.mesh` and an ordinary SSH destination, as each of
      exact and glob, on 22 and on 2222, in both declaration orders. The
      operator lines are `* B`, `*,!K.mesh B`, `@cert-authority * CA`,
      hashed positives and `@revoked` lines for each seat spelling, and a
      multi-element line.
      - Under the derivation's own OpenSSH-equivalent matcher, the emitted
        file yields EXACTLY the pinned keys for `K.mesh` and NO key for
        `K.mesh.`. No operator positive vouches for either spelling, and an
        operator `@revoked` for either still reaches the file.
      - Every ordinary lookup token keeps today's key set. That covers the
        canonical and dotted spellings, the non-22 bracketed primary and
        its bare fallback. Compare lookups, not bytes.
      - **The verdict pin (Q10):** no hashes, a non-22 glob, and distinct
        same-type keys. With `* A` and `*.corp.example B`,
        `api.corp.example:2222` presenting B is refused by the source, and
        refused by the derived file too.
      - **Fixtures that catch cheaper wrong builds** (round 4):
        - TWO declared seats, in both orders, each spelling of each seat
          checked against the complete output;
        - a star-free `?` pattern, e.g. operator `<uuid>.mes? B` beside an
          ordinary exact `<uuid>.mesa`: B holds for the ordinary lookup and
          not for the seat;
        - separate exact-only and glob-only instantiations;
        - under `BracketAnchoredOnly` and `Suppressed`, today's ordinary
          output must not loosen;
        - for hashed lines, the seat's positive hashed entry is ABSENT and
          every emitted host field parses. A retained hashed revocation
          still refuses.
    - a policy with no `.mesh` declaration derives byte for byte unchanged;
    - pattern-budget exhaustion yields no host-key or CA entry at all (the
      header comment may remain), with no pin line. Test it with a pin
      already collected and with one still pending;
    - proved against four splices:
      - merging the pin file into the operator text;
      - no guard: `* B` then vouches for `K.mesh`;
      - withholding instead of guarding: the verdict pin then accepts B;
      - a guard naming only `<uuid>.mesh`: `K.mesh.` then matches.

*Close texts (2026-09-28, gortyn/5.2 — pins. Evidence
[`results/M5.2.jsonl`](results/M5.2.jsonl), collected on CI run 36363358622 at
`d3557861` with 5.1's, on the same sub-PR (#410); verdict MET. Splice run
ids as in 5.1's block: panoptest `discriminate` runs on the code head
`d3557861`, each `kind: met`.*

- **P5-3a — a verify-only pin method.** Shipped (`f9462e9c`):
  `SshPinStore::verify_only(device_uuid, served) -> Result<PinCheck,
  PinError>`, `PinCheck::{Verified, Mismatch { pinned_at }, Unpinned}` — a new
  enum rather than a `PinVerdict` arm the host door's exhaustive matches
  would have to grow. It shares `pin_or_verify`'s served-key validation and
  canonicalizer, reads under the store's mutex, and never writes. No entry or
  no file is `Unpinned`; an unreadable or malformed store stays an error
  (Codex F3). Differs from the spec: nothing. Pinned by
  `verify_only_answers_every_row_and_never_writes` (verified, mismatch,
  another seat pinned, absent file, malformed store, unreadable store, and
  four invalid served sets; the store's bytes, its existence and the `ssh/`
  directory's existence unchanged on EVERY row). DISCRIMINATED: routed
  through `pin_or_verify` — the file gains a pin (run `20260928-010427Z-4261-000000`);
  a read fault treated as an empty store (run `20260928-010440Z-4470-000000`).
- **P5-3b — the guest's ssh trusts exactly the pins.** Shipped (`d3557861`):
  the pin store is a derivation source of its OWN — `SeatPinLookup`, the
  daemon's closure over `SshPinStore::pinned_keys`, queried once per declared
  seat at create on the youki, AVF and Firecracker tiers — and the seat's
  guest line is the pin line as written (`<uuid>.mesh`, canonical only). In a
  seat-declaring policy a kept operator positive (`@cert-authority`
  included) that would match `<uuid>.mesh` or `<uuid>.mesh.` crosses with
  `!<uuid>.mesh,!<uuid>.mesh.` appended for EVERY declared seat — a guard,
  never a removal (the round-3 Q10 ruling); a seat-matching hashed positive
  is withheld; revocations cross; budget exhaustion empties the whole file,
  pins included. `Skipped::MeshSeatUnpinned { uuid }` comes from the store's
  STATE and WARNs "dial it once from the host (`ssh <uuid>.mesh`), then
  relaunch"; a store fault is its own `Skipped::MeshSeatPinsUnreadable`.
  Differs from the spec in one decided detail: the "own source" is the
  store's read, not the pin FILE's path beside
  `operator_known_hosts_sources`, so the lines and the WARN come from one
  answer — the one the 5.3 pin rung will use. Pinned under the derivation's
  own OpenSSH-equivalent matcher (per-token trust/revoked/CA sets; a verdict
  falling back to the bare name only on a non-22 NEW) by
  `a_declared_seat_is_trusted_by_its_pins_alone`,
  `an_operator_revocation_refuses_a_pinned_seat_key` (a verdict, not a text
  search), `mixed_destinations_keep_every_ordinary_lookup_and_trust_seats_only_by_pins`
  (exact and glob, 22 and 2222, both orders; every ordinary token equals the
  same policy's derivation without the seat),
  `a_guarded_line_keeps_blocking_the_bare_fallback` (the Q10 verdict pin),
  `two_seats_and_a_question_mark_pattern_stay_pins_only`,
  `hazard_modes_do_not_loosen_beside_a_seat`,
  `a_policy_without_a_seat_is_unchanged_and_never_reads_the_pins`,
  `budget_exhaustion_withholds_the_pins_too` and
  `the_seat_warnings_name_the_remedy`. DISCRIMINATED, the PRD's four: pins
  merged into the operator text (run `20260928-010527Z-5282-000000`); no guard — `* B`
  vouches for `K.mesh` (run `20260928-010447Z-4648-000000`); withholding instead of
  guarding — the verdict pin accepts B (run `20260928-010501Z-4861-000000`); a guard
  naming only `<uuid>.mesh` — `K.mesh.` matches (run
  `20260928-010513Z-5068-000000`). And three more: exhaustion keeping the pins
  (run `20260928-010541Z-5491-000000`); a store fault read as unpinned (run
  `20260928-010555Z-5704-000000`); a seat's hashed positive kept (run
  `20260928-010608Z-5916-000000`).

**5.3 — the branch**

- **P5-2b — the per-CONNECT `SshDial` rung** (row 6a).
  - Required value: exactly `SshDial{[that uuid]}`. `calling_session` is the
    registered session and `calling_sandbox` is set. The refusal maps through
    `denial_reason()`.
  - *Pin:*
    - a refused `SshDial` writes `denied`, never `allowed`;
    - the rung is proved against a splice that skips it;
    - an empty-set splice lets a capability for seat K1 pass a CONNECT to K2
      (the P4-34b red);
    - a revoked `SshDial` refuses the next CONNECT while the `NetworkPolicy`
      stays live.

- **P5-2c — the dial seam, the adapter, and the local rungs.**
  - **The seam.** A one-implementer trait in `proxenos-sandbox`, late-bound
    through a slot.
    - Late binding is needed because the proxies are built before the mesh
      dialer is installed. Only the dialer needs it; the pin store exists
      before the proxies.
    - It exposes a LOCAL pre-check (self target, unpinned, pin-read fault),
      which makes no mesh contact, and the dial, which takes the cap's owned
      permit (P5-7). The adapter maps kernel pin errors to the sandbox-facing
      local `internal` refusal; the sandbox crate does not import kernel
      types.
    - "Seam unset" is the slot being empty.
  - **The adapter.** The daemon's adapter wraps:
    - `MeshSshDialer`;
    - the pin store (`pinned_keys` is a synchronous local read);
    - the seat's uuid (`GrantPlane::seat_device_uuid`, a RAM read).
  - **Before step 7** (rows 6b–6d; the 2026-09-27 design review's F3). Each is
    a 403 + `denied{…}`, with no mesh contact:
    - the seam unset → `mesh_unavailable`;
    - the local seat's own uuid → `mesh_self_target` (an absent seat uuid
      skips the rung; later rungs determine the outcome). Own-identity
      resolution and the requested target's lookup are separate: missing
      the former does not imply that the dial cannot resolve the latter;
    - unpinned → `mesh_seat_unpinned`;
    - a pin-read I/O or parse fault at row 6d → the existing `internal`
      reason, never `mesh_seat_unpinned`.
  - **At step 8:** the dial's errors, then the served keys vs the pins
    (verify-only). A mismatch, `Unpinned` after the successful local read, or
    any verification error drops the stream before the 200/splice. Each
    failure answers 502 + `closed{clean_close = false}`, zero bytes, never a
    new pin or a retroactive `denied` row.
  - *Pin:*
    - one discriminating test per rung through the fake dialer, each proved
      against a splice that skips it;
    - a pre-7 refusal writes `denied`, never `allowed`;
    - an unpinned or self target never reaches the dialer: the fake counts
      zero opens, and on the fleet the dialer's `denied{mesh_seat_unpinned}`
      row is the positive proof (P5-11);
    - a local pin-read fault writes `denied{internal}` with zero dial opens;
      a splice treating the error as an absent pin reds the reason;
    - with no resolved own-seat uuid, an otherwise admitted, pinned target
      reaches the fake dialer; absence alone is not a self-target refusal;
    - removal or corruption of the pin file between pre-check and verify
      yields 502 plus an unclean zero-byte close, with no pin write; include
      invalid served material and assert the admitted stream is dropped;
    - a declared seat splices both ways;
    - **the two-door table above, run against both doors:** its one
      trust-policy divergence row, the branch-only cap, and each door's own
      precedence where two faults coincide.

- **P5-4 — attribution.**
  - **The dialer's row.** `SshDialer::open_ssh` gains `actor_sandbox`.
    `FlowAuditRow` carries it into `build_event`'s fifth argument, which
    `start_flow_audit` passes as `None` today.
    - The branch passes (owner, registered session, sandbox); the host door
      passes `None`.
    - `MeshSshDialer` and `FakeSshDialer` are updated, and the target still
      attributes the dialer by device uuid only.
  - **0150's signing half.** A sandbox's `grant.allowed` / `grant.denied` rows
    at `daemon/src/grants/signing.rs` carry `actor_sandbox`, threaded
    `SigningRequest` → `Attribution` → both `build_event` calls;
    `AgentScope.sandbox` is at the call site.
  - **0150's egress-grant half stays open.** `EgressOp` has no sandbox, and
    all-None is pinned there by a test. `future/0150` is amended accordingly.
    *(Dated note, 2026-10-30: release-readiness/T13h resolved the egress half and
    replaced that pin; see `future/0150`.)*
  - *Pin:*
    - the flow row's `actor_sandbox` equals the sandbox, proved against the
      `None` splice;
    - the host door's rows keep NULL;
    - a sandbox's refused and allowed signs carry `actor_sandbox`.

- **P5-7 — the per-sandbox `.mesh` stream cap** (row 6e; decision 5).
  - **The constant.** A per-sandbox count of concurrent `.mesh` streams,
    capped at **4**. It is acquired after the capability and local rungs, the
    last rung before step 7, and held for the dial's work and then the
    stream's whole life, tunnel included.
  - **Release** (decision 5's Q1 amendment). On close, on a step-8 refusal,
    and on a failed 200. A caller cancelled BEFORE the dial is enqueued
    releases at once. One cancelled AFTER enqueue releases only when the
    orphaned dial fails or its stream drops.
    - `MeshSshDialer` deliberately moves the post-enqueue reply and the
      stream guard into a detached task (`daemon/src/ssh.rs`:
      `enqueue_then_guard_dial` keeps the enqueue in the caller's future, and
      `guard_enqueued_dial_result`'s `tokio::spawn` takes the slot into
      `DialedStreamGuard._slot`), so the slot travels with that work instead
      of staying beside `serve`'s `_permit`.
    - Nothing cancels `serve` mid-dial today: each connection is a detached
      spawn, and the dial is not raced against the client. The rule keeps
      the bound true once a dial timeout or a teardown abort is added.
  - **The shape** (the design review's F8, amended by Q1; a hypothesis).
    - `PolicyRegistry::get` returns a CLONE of `RegisteredPolicy` per CONNECT,
      so a by-value counter would never enforce.
    - The slots are shared per sandbox: an `Arc`'d semaphore of 4, taken with
      an owned permit.
    - The permit moves into the seam call. The adapter carries it into the
      post-enqueue task and then into the returned stream's wrapper, so the
      dial's work and then the stream own it.
    - The build chooses the mechanism (kickoff 5.3, Q9). The permit can ride
      `open_ssh` as an opaque value the host door leaves empty, or the
      adapter can own the task that awaits the dial. Either way, the enqueue
      stays in the caller's cancellable future and only post-enqueue work
      moves to a task, as `enqueue_then_guard_dial` splits it today. A task
      that owned the whole open would keep dialing for a caller cancelled
      before enqueue (the review's round-2 note).
    - `unregister` at destroy leaves live permits harmless.
  - **Over the cap.** The 5th CONNECT gets a 403 +
    `denied{mesh_stream_limit}`, never queued. Non-`.mesh` egress is
    unaffected.
  - **The reason string** is appended to `NETWORK_DENIAL_REASONS` and to the
    proto comment block.
  - **Residuals, recorded:**
    - ≥ 25 declaring sandboxes on one seat could still exhaust the seat's
      shared connection to one target (~100 streams; the 101st open waits with
      no timeout);
    - a dial to a dead seat holds its egress permit for up to ~60 s (30 s per
      phase; `open_stream` and the loop enqueue have no timeout). This is not
      a regression: TCP egress's `connect` has no timeout either.
    - *Added 2026-09-28 (the 5.3 security review's U14):* the slot frees at
      the LOCAL stream drop, while the target returns the QUIC stream credit
      about one RTT later, so the ~25-sandbox figure is approximate under
      churn — a brief stall of a waiting open, never a new indefinite wait.
    - *Added 2026-09-28 (U4):* the branch's pin reads (`pinned_keys` at 6d,
      `verify_only` at step 8) take the pin store's one process-wide mutex
      on a runtime worker, as the host door's reads do, and that mutex is
      also held across the host door's first-contact pin write and its
      fsync. A branch read waiting on that write parks its worker for one
      fsync; the write happens once per seat, on an operator's first dial.
      Row 6e comes after 6d by design, so an over-cap CONNECT still reads
      the store.
  - *Pin:*
    - the 4th concurrent stream is served and the 5th refused with the reason;
    - a closed stream frees a slot;
    - a caller cancelled after enqueue, with the fake dial held open, keeps
      its slot: the 5th CONNECT is still refused until the fake resolves and
      its stream drops. One cancelled before enqueue frees its slot at once.
      Proved against a splice that drops the permit with the caller;
    - a second sandbox is unaffected;
    - a destroyed sandbox with a live stream leaks no slot and panics nothing;
    - proved against a splice that removes the cap.

- **P5-8 — close semantics.**
  - Half-closes propagate end to end with no wire change:
    - `copy_bidirectional` shuts each half on EOF;
    - the dialed stream's guard forwards the shutdown (a QUIC FIN);
    - the target's pump maps read-EOF to a loopback write shutdown.
  - ssh does not need them anyway. `future/0146` stays a limitation of the
    host-side `dial` for non-ssh drivers.
    *(2026-10-26, owed/gortyn/phase-8/04: the contract is now split by
    platform. On Windows `dial` ends at stdin EOF (or a stdin read error), so
    a piped driver there is truncated rather than hung; on Unix it is
    unchanged.)*
  - *Pin:* a remote close ends the guest tunnel and a guest close ends the
    mesh stream, each observed through the fake dialer, with P5-4's byte-count
    caveat asserted rather than hidden.

- **P5-14 — the revoked-authority WARN** (decision 6).
  - When the proxy refuses a sandbox `capability_revoked` (row 6 or 6a), proxd
    WARNs **once per sandbox**. The WARN names the sandbox, the capability,
    and the remedy ("its launching session closed; relaunch from a session
    that stays open — `future/0073`").
  - Any egress, not only `.mesh`. No audit or wire change.
  - The once-per-sandbox set is cleared at `unregister` (F8).
  - *Pin:*
    - two revoked CONNECTs produce one WARN;
    - a per-CONNECT splice reds the count;
    - a non-revoked refusal WARNs nothing.
  - *Amended 2026-09-28 (the 5.3 security review's U1; the operator's
    ruling; decision 6's amendment).* Once per CAPABILITY: two flags on
    `RegisteredPolicy`, one per grant. The text names the grant, the
    refusal's scope ("all of this sandbox's egress" at row 6; its `.mesh`
    dials at 6a, whose NetworkPolicy passed this CONNECT) and the stored
    `revoke_reason`, with the relaunch remedy conditional. *Pin:* one
    sandbox, the `SshDial` revoked alone and then its session closed, WARNs
    twice, each naming its grant and reason; a flag shared across the rungs
    reds the count, and the old fixed text reds the message.

- **P5-15 — the host door refuses its own seat** (the 2026-09-27 design
  review's F4; the operator's ruling).
  - **The rung.** The fleet-SSH dial door (tag 102) refuses a
    `target_device_uuid` equal to this seat's uuid with `bad_request`, after
    UUID and service validation and before the seam. An absent seat uuid
    skips the rung. Existing rungs keep their order, codes and messages.
    - The precedent is the agent door's `refuse_forward_seat_if_local`, and
      gortyn/phase-4's doctrine that a seat dialing itself is refused at both
      ends.
  - **Today** the door hands its own uuid to the dialer, which spawns the dial
    (`mesh/src/supervisor.rs:3137-3165`). What the mesh then does is
    unmeasured; 5.3 measures it before adding the rung (kickoff Q6).
  - **Normative position.** The ladder's ORDER is normative (invariants
    §Mesh), so the rung's position is part of P5-10's text.
  - *Pin:* `ssh_dial_refusals_come_before_any_mode_switch` gains the row (the
    code AND the message, then a `Ping` still answers). It is proved against a
    splice that removes the rung.

*Close texts (2026-09-28, gortyn/5.3 — the branch. Evidence
[`results/M5.3.jsonl`](results/M5.3.jsonl), collected on CI run 36379423790 at
`afbda3b7` — every lane green, Windows included; verdict MET. The record
REFERENCES the items below by pinned line; these close texts are the
authority. Built on sub-PR [#411](https://github.com/proxenos-systems/proxenos/pull/411)
into the integration branch (#409); `scripts/gate.sh fast` passed at each of
its 8 commits, the full gate and `gate.sh win` at the head. Splice run ids are
panoptest `discriminate` run ids (`.panoptest/runs/<id>/`), each run on tree
`0d04ef90` — byte-identical to the code head `afbda3b7`, whose commits differ
from the splices' only in their messages — with ONE hand edit applied and the
file restored with `git checkout` afterwards; every one is `kind: met`, and
each run failed exactly the tests it selected. The splices are scripted in
`.claude/gortyn-5.3-s2/splices.py` (gitignored), one exact-text edit each.*

*The kickoff's open questions, answered by the build:*

6. **Q6 (the self-dial, measured before either rung)** — the dial arm treats
   this seat's own uuid as a member: it resolves an audience (itself) and
   spawns the leg, and iroh refuses at once with `Unreachable("mesh dial:
   Connecting to ourself is not supported")`, which the daemon maps to
   `Unavailable` — the host door answered a misleading `unavailable`. Pinned
   as a measurement by
   `an_ssh_dial_for_this_seats_own_uuid_spawns_a_leg_the_transport_refuses`
   (`proxenos-mesh`, `--features mesh`). The two-door table's self row: host
   `bad_request` (P5-15), branch `mesh_self_target`; neither dials.
7. **Q7 (the served keys)** — `SshDialed.host_keys` carries them from the
   admission's `SshAccepted`; the adapter runs `verify_only` on them right
   after the dial, exactly where the host door runs `pin_or_verify`.
8. **Q8 (where the cap and the once-flag live)** — `RegisteredPolicy`, as
   `mesh_streams: Arc<Semaphore>` and `revoked_warned: Arc<AtomicBool>`,
   created at the ONE registration and shared by every clone `get` hands
   out. `unregister` drops the entry; a live or orphaned stream's slot is an
   OWNED permit holding its own `Arc`, so it returns to the dropped entry's
   semaphore harmlessly. *Amended 2026-09-28 (the gortyn/5.3 security
   review's U1):* the once-flag is now two, `policy_revoked_warned` and
   `ssh_dial_revoked_warned`, one per capability.
9. **Q9 (the seam's signature and the permit)** — the permit rides
   `SshDialer::open_ssh` as `slot: Option<OwnedSemaphorePermit>` (the host
   door passes `None`); `MeshSshDialer` keeps the enqueue in the caller's
   future and moves the slot into the detached post-enqueue task and then the
   stream guard. The ADAPTER owns the pin rungs: `MeshDialSeam::precheck`
   (self, `pinned_keys`) and `dial` (open, then `verify_only`), returning only
   a verified stream; the sandbox crate names no kernel type.
10. **Q10 (one fake, both doors)** — the adapter lives in `proxenos-kernel`
    (`ssh_egress::EgressMeshAdapter`), so the kernel's integration binary
    holds ONE rig: the IPC harness (the host door) and a real `EgressProxy`
    whose seam is the adapter over the SAME `FakeSshDialer`, `SshPinStore`
    and `GrantPlane` (`mesh_branch.rs`).

- **P5-2b — the per-CONNECT `SshDial` rung.** Shipped (`c7ef2325`): row 6a
  re-checks the registry-held `SshDial` on every `.mesh` CONNECT for EXACTLY
  `SshDial{[seat]}`, the canonical seat row 5 admitted; `calling_session` is
  the registered session and `calling_sandbox` is set; no ownership
  pre-check (the id is the registry's); no id registered answers
  `policy_disagrees_with_capability`; a refusal maps through `denial_reason()`
  to a 403 before step 7. Differs from the spec: nothing. Pinned by
  `row_6a_refuses_a_seat_with_no_registered_ssh_dial`,
  `row_6a_requires_exactly_the_requested_seat` (K and K2 declared, the
  authority for K only: K2 refused, K admitted) and
  `row_6a_refuses_the_next_connect_once_the_ssh_dial_is_revoked` (the NEXT
  CONNECT is `capability_revoked` while the `NetworkPolicy` stays live, and
  the rung's `capability.checked` row names the sandbox) — each refusal a
  `denied` row with zero `allowed`. DISCRIMINATED: the empty required set, the
  P4-34b red — K2 passes (run `20260928-024748Z-4973-000000`); the rung skipped
  (run `20260928-024757Z-5185-000000`).
- **P5-2c — the dial seam, the adapter, and the local rungs.** Shipped
  (`d83e1ac3`; the table in `afbda3b7`): the one-implementer
  `MeshDialSeam` (`precheck` + `dial`) in `proxenos-sandbox`, late-bound
  through `MeshDialSlot` and filled in `main` beside `kernel.ssh_dialer`; the
  adapter `EgressMeshAdapter` over the host door's dialer, pin store and
  grant plane; rows 6b–6d each a 403 before step 7 with no mesh contact;
  step 8 the dial, then `verify_only`. Differs from the spec in one decided
  detail: the adapter lives in `proxenos-kernel`, not `proxenos-daemon` —
  every input is a kernel type, and one rig drives both doors (Q10). One
  line per sub-obligation:
  - *Row 6b, the seam unset.* `mesh_unavailable`, pinned by
    `row_6b_refuses_with_no_seam_installed` and `two_door_seam_unset`.
    DISCRIMINATED: the rung's refusal mislabelled (run
    `20260928-024807Z-5389-000000`); that an unset seam never reaches the
    resolver was 5.1's splice (run `20260928-010414Z-4058-000000`).
  - *Rows 6c and 6d, before step 7 and before any dial.* The proxy's share:
    `the_local_rungs_refuse_before_allowed_and_never_dial` (each pre-check
    refusal its reason — `mesh_self_target`, `mesh_seat_unpinned`, a store
    fault `internal` — zero `allowed`, zero dials, no slot taken). The
    adapter's, over the fake and a real pin store:
    `an_unpinned_seat_is_refused_before_any_dial_and_never_pinned`,
    `a_pin_store_fault_is_internal_before_any_dial`,
    `the_seats_own_device_is_refused_before_any_dial`, and
    `no_own_seat_uuid_skips_the_self_rung` (Codex F6: no grant plane, and an
    unenrolled one, each reach the dialer). DISCRIMINATED: the pre-check
    skipped (run `20260928-024818Z-5602-000000`); `allowed` written before the
    local rungs (run `20260928-024832Z-5813-000000`); the self rung removed (run
    `20260928-024841Z-6026-000000`); an absent own uuid taken as self (run
    `20260928-024851Z-6230-000000`); the unpinned rung removed (run
    `20260928-024856Z-6406-000000`); a pin-read fault taken as an absent pin (run
    `20260928-024901Z-6574-000000`).
  - *Step 8.* `step_8_refuses_after_the_dial_and_never_writes_a_pin` (a
    mismatch, the pin removed and the store corrupted between pre-check and
    verify, invalid served material: each a 502 after `allowed` with an
    unclean zero-byte close, the admitted stream DROPPED — the fake's far end
    reads EOF — and the pin file unchanged), `a_dial_error_is_a_502_after_allowed`,
    `a_failed_mesh_dial_is_a_502_after_allowed_with_an_unclean_zero_byte_close`,
    and a declared seat splicing both ways
    (`a_declared_seat_splices_through_the_seam`,
    `a_pinned_seat_dials_with_the_sandboxs_principal_and_splices`).
    DISCRIMINATED: verification through `pin_or_verify` — the removed pin is
    re-pinned (run `20260928-024906Z-6746-000000`); verification skipped (run
    `20260928-024912Z-6923-000000`).
    Superseded in part by release-readiness refusal legibility (`future/0214`,
    #812), 2026-11-04: a mismatch and a pin removed after the pre-check are now
    `403 Forbidden (proxenos: mesh_host_key_unverified)`, and a verify that
    could not run (the corrupted store, invalid served material) `502 Bad
    Gateway (proxenos: mesh_dial_failed)` (the operator's Q3c ruling); each
    still answers after `allowed` with an unclean zero-byte close and writes no
    pin. The same test pins the split, re-verified by splice (run
    `20261104-231329Z-98503-000000`).
  - *Row 5 through the dialer (the Codex review's Q4).*
    `row_five_never_reaches_the_dialer`: 5.1's four cases, now with a pinned
    seat and a live seam, each EXACTLY `destination_not_in_policy` with zero
    opens. DISCRIMINATED: row 5 judging the host alone (run
    `20260928-024917Z-7091-000000`).
  - *The two-door table, against both doors.* Nine `two_door_*` tests, one
    rig, one fake, one pin store: the one trust-policy divergence (unpinned:
    the branch refuses and never pins, the host door dials and pins, after
    which the branch admits), self, seam unset, dial errors, mismatch,
    pin-store fault, the branch-only cap, the capability each door checks,
    and each door's precedence where two faults coincide (self or no seam
    plus a non-covering capability: host `bad_request` / `unavailable`,
    branch `policy_disagrees_with_capability` both times). DISCRIMINATED: the
    branch's ladder reordered, 6a after the local rungs (run
    `20260928-024928Z-7302-000000`); the rung splices above also red their
    rows (the cap, the seam, self, unpinned, the fault, the mismatch, and
    P5-15's).
  - *Shutdown — found in-build, beyond the spec.* The adapter holds the
    dialer WEAKLY (the kernel stays its one owner, so the flow-audit drain
    still ends) and a live `.mesh` tunnel ends at daemon shutdown (the
    proxy's `mesh_shutdown`, the mesh leg only). Pinned by
    `host_door_e2e::a_configured_host_door_binds_beside_the_ipc_socket_refuses_unarmed_and_unlinks`
    (proxd exits with mesh configured) and
    `a_live_mesh_tunnel_ends_at_daemon_shutdown`. DISCRIMINATED: a strong
    reference outliving the kernel — "proxd did not exit within 45s" (run
    `20260928-025104Z-8800-000000`); the tunnel not ended (run
    `20260928-025047Z-8583-000000`).
    *Later (2026-12-22, PR #1009): the field is now `shutdown`, and it is no
    longer the mesh leg's only. It ends every tunnel, plain or `.mesh`, and a
    connect, a dial or a status line still in progress. The test
    `a_live_mesh_tunnel_ends_at_daemon_shutdown` changed in its doc comment
    only. It needed no ruling: this part was found in-build, beyond the
    spec, and what it promises, that a live `.mesh` tunnel ends when proxd
    stops, still holds.*
- **P5-4 — attribution.** Shipped (`557d2704`): `SshDialer::open_ssh` takes
  one `SshDialActor { user, session, sandbox }`; the branch passes (owner,
  registered session, sandbox) and the host door no sandbox, so the dialer's
  `ssh.stream_closed` row carries `actor_sandbox` for a branch stream and
  NULL for the host door; the target still attributes by device uuid only.
  `future/0150`'s signing half: `SigningRequest.sandbox` → the verdict's
  attribution → both `grant.*` `build_event` calls, the local door passing
  its LISTENER's sandbox. Differs from the spec: a parameter struct rather
  than a third positional argument. The egress-grant half stays open;
  `future/0150` records the split. Pinned by
  `a_branch_dial_row_carries_its_sandbox` (through the production
  composition), every dialed-row test's host-door NULL (`sole_with_actors`
  checks the whole tuple), the fake's recorded actor on both doors, and
  `a_sandboxs_signing_verdict_rows_carry_its_sandbox` (a served sign's
  `grant.allowed` and a verdict-refused sign's `grant.denied`).
  DISCRIMINATED: the pump passing `None` for `actor_sandbox` (run
  `20260928-024706Z-3982-000000`); the local door sending no sandbox (run
  `20260928-024712Z-4253-000000`).
- **P5-7 — the per-sandbox `.mesh` stream cap.** Shipped (`184e43e2`,
  `d83e1ac3`): `MESH_STREAM_LIMIT = 4`, the last local rung (6e), a 403
  `mesh_stream_limit` before step 7, never queued; `RegisteredPolicy`'s
  shared `Arc<Semaphore>`; the owned permit rides `open_ssh` into
  `MeshSshDialer`'s detached post-enqueue task and then the stream guard
  (Q1). Released on close, on any step-8 refusal, and at once for a caller
  cancelled before the enqueue. Differs from the spec: nothing; 4 stays a
  hypothesis until 5.4 measures `remote-gate`'s peak live, and the PRD's
  residuals stand (≥ 25 declaring sandboxes can still exhaust one target's
  ~100 QUIC streams; a dead seat holds a slot up to ~60 s).
  *(Dated note, 2026-12-24: the first of these is closed: all sandboxes of a
  seat together now hold at most 16 streams to one target. The second had other
  times: a seat that does not answer holds a slot for up to about 40 s, one that
  stalls after its handshake usually for up to about 100 s. See `future/0165`.)*
  Pinned by
  `the_fifth_concurrent_mesh_stream_is_refused_and_a_close_frees_a_slot`
  (the 5th never dialed; ordinary egress unaffected; 6d wins where both
  refuse; a close frees a slot), `a_second_sandbox_is_unaffected_by_the_firsts_cap`,
  `a_destroyed_sandbox_with_a_live_stream_leaks_no_slot`,
  `two_door_the_cap_is_the_branchs_alone`, and the daemon's
  `a_slot_cancelled_after_enqueue_stays_held_until_the_orphaned_stream_drops`,
  `a_slot_cancelled_before_enqueue_frees_at_once` and
  `a_failed_dial_releases_its_slot_and_an_admitted_stream_holds_it`.
  DISCRIMINATED: the slot dropped with the caller (run
  `20260928-024718Z-4431-000000`); a pre-enqueue slot held by a detached owner
  of the whole open (run `20260928-024724Z-4599-000000`); the cap removed (run
  `20260928-024731Z-4756-000000`).
- **P5-8 — close semantics.** Shipped (`dbbe2418`; no code change — the
  wire already propagates half-closes): a remote close ends the guest tunnel
  after every byte; a guest half-close reaches the seat as EOF while the
  other direction still delivers; an errored splice reports 0/0 unclean in
  `network.connection_closed` although bytes crossed, while the dialer's own
  flow row keeps real counts — the caveat asserted, not hidden. Differs from
  the spec: nothing. Pinned by `a_remote_close_ends_the_guest_tunnel`,
  `a_guest_close_ends_the_mesh_stream_and_half_closes_cross` and
  `an_errored_splice_zeroes_the_proxys_counts`, each through the fake
  dialer. DISCRIMINATED: a first-EOF-wins splice (run
  `20260928-024939Z-7505-000000`); EOF never propagated (run
  `20260928-024953Z-7717-000000`).
  Correction, 2026-12-23 (#1054): until then a guest half-close did not reach
  the seat from a Firecracker sandbox, because Firecracker does not pass a
  one-sided vsock shutdown on. Since #1054 the guest's relay sends the end as
  data (`owed/release-readiness/t13/218`). The three tests above run without a
  VM and could not show it; a live test now does, against a plain TCP
  destination, not a seat. One limit stays there: a destination that ends first
  ends both directions, so what its client still sends is lost.
- **P5-14 — the revoked-authority WARN.** Shipped (`63843317`): at rows 6
  and 6a, a `capability_revoked` refusal WARNs once per sandbox — any
  egress, not only `.mesh` — naming the sandbox, the capability and the
  remedy (`future/0073`); the once-flag is `RegisteredPolicy`'s shared
  `revoked_warned`, dropped with the entry at `unregister`. No audit or wire
  change. Differs from the spec: nothing. Pinned by
  `a_revoked_sandbox_warns_once_and_other_refusals_never` (two row-6 and two
  row-6a revocations, one WARN each; a 6a `policy_disagrees_with_capability`
  and a row-5 refusal, none). DISCRIMINATED: a WARN per CONNECT (run
  `20260928-025011Z-7943-000000`); a WARN for any refusal at those rungs (run
  `20260928-025025Z-8153-000000`).
  *Re-closed 2026-09-28 (the security review's U1; the operator's ruling):*
  once per CAPABILITY (`RegisteredPolicy.policy_revoked_warned` and
  `ssh_dial_revoked_warned`), the text naming the grant, the refusal's scope
  and the stored `revoke_reason`, the remedy conditional. Pinned by
  `a_revoked_warn_is_once_per_capability_and_states_facts` (one sandbox: the
  `SshDial` revoked alone, then its session closed — two WARNs, each its
  grant and reason). DISCRIMINATED: one flag shared by the rungs (run
  `20260928-092613Z-21174-000000`); the assumed session-close cause (run
  `20260928-092625Z-21832-000000`).
- **P5-15 — the host door refuses its own seat.** Shipped (`3c365a50`):
  tag 102 refuses this seat's own device `bad_request` after the UUID and
  service rungs and before the seam; a seat that cannot name itself skips
  the rung; the same `is_own_seat` as the branch's row 6c. Measured first
  (Q6): the door answered `unavailable`. Differs from the spec: nothing; the
  normative ladder text is P5-10's. Pinned by
  `ssh_dial_refusals_come_before_any_mode_switch` (the code AND the message,
  with a non-covering capability, then a `Ping`) and `two_door_self_target`.
  DISCRIMINATED: the rung removed (run `20260928-025035Z-8370-000000`).

**Fleet-ops window**

- **P5-6 — the grants, at the one ceremony** (decisions 7–9).
  - **No new class and no format change.**
  - **What the ceremony carries:**
    - the mac-dev → odin-dev signing record;
    - the leg-B record at odin-dev;
    - the four admission renewals (omit + new id, byte-identical bindings)
      with the old→new table;
    - the omission of `ssh-signing-mac-dev-hermes-demo-1`;
    - the cert re-mint.
  - **Destination fingerprints** are read live from each target and
    cross-checked against the dialing seat's pin store, printed beside the
    diff: the phone renders them raw (§Approval surface).
  - **Admission** stays enforced at the target at `off` and `on` alike; only
    `audit` is advisory there.
  - **Record:** `results/M5-fleet-ops.md` + `transcripts/M5-ops-*` (clause 4).

**5.4 — evaluate + close**

- **P5-5 — names: the minimum** (decision 12), in documentation only:
  - the `user@<uuid>.mesh` form;
  - `FLEET_LINUX_HOST=dustin@<uuid>.mesh` for `remote-gate`;
  - the guest-side `Host` alias, if 5.4 shows it works.
- **P5-10 — normative text** (lands with the close; the drafted delta is
  below):
  - **invariants §Sandboxing:** the byte-stream bullet gains the `.mesh`
    branch's argument, each reason pinned, plus the cap in the bounds bullet;
  - the same section's "EVERY declared protocol" paragraph scopes its
    general protocol/port examples to non-`.mesh` destinations; `.mesh`
    declarations must satisfy P5-1a, including the `Ssh`/22 restriction;
  - the same paragraph's derived-`known_hosts` sentence gains the `.mesh`
    source rule (P5-3b). The pin file is the only positive source, and the
    operator's store contributes only `@revoked` lines. The rule holds over
    the whole emitted file: an ordinary destination's seat-matching
    positives cross with a guard naming every declared seat's two
    spellings;
  - `network-policy.md`'s account of `destination_not_in_policy` (today "no
    admitting protocol" only, with no right-host/wrong-protocol case, at
    :134-140 and :329-332) gains row 5's `.mesh` exception (the review's
    round-2 note);
  - **invariants §Mesh:** the two-door ladder and the pin-store paragraph's
    TOFU/re-pin wording, scoped to the host door; the branch never writes;
  - the "frozen `SandboxRegistry`" sentences' dated notes: invariants §Windows
    HCS and §Firecracker, and `.claude/rules/vm-backends.md` (twice);
  - invariants §Mesh's tag-102 ladder and its mirror in `proto/ipc.proto`
    gain P5-15's self rung after UUID/service validation and before the seam;
    the proto edit is a comment update, with no wire change;
  - **ADR 0037's dated amendment;**
  - **gortyn/phase-2 decision 8's pointer note;**
  - **invariants §Inference endpoint's "the egress proxy is not on the
    inference path and is not modified":** a dated scoping note. "Not
    modified" binds inference work, and the egress proxy's own features
    change it: gortyn/3.2's port-affine admission (`48004a35`) and this
    phase's `.mesh` branch. The mirrors are `endpoint.md`'s headline and
    CLAUDE.md §Routing's "is never modified", in the same commit;
  - **CLAUDE.md's egress headline,** in the same commit as the invariants (≤ 4
    lines);
  - `harness-recipes.md` §"Declaring a fleet seat";
  - the CHANGELOG, in the commits that make each change;
  - the notes in `future/0073` and `0150`, and `0147`'s trigger.
  - *Added 2026-09-28 by the gortyn/5.3 security review (U3, U6, U9;
    §Review):*
    - **invariants §Capabilities:** the tag-27 clause names both mint paths —
      the host door's per-dial single-target mint and `recipe_launch`'s one
      session-bound pre-issue over exactly the declared seats (P5-1b) — and
      pins the issuance by
      `a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats`;
    - **invariants §Sandboxing's `network.*` bullet** and
      **`network-policy.md` §Audit** each enumerate the canonical
      `NETWORK_DENIAL_REASONS` set; both append the four `mesh_*` reasons;
    - **`network-policy.md`'s connection flow** (the step list and the
      diagram) gains rows 6a–6e and scopes step 8's "daemon resolves DNS" to
      non-`.mesh` destinations: a `.mesh` target goes to the mesh dialer
      (membership, never DNS), with the step-8 502 (link the ladder table
      above rather than copy it);
    - **`sandboxing.md`'s derived-`known_hosts` account** gains the seat rule
      (the pin store the only positive source, operator lines `@revoked`
      only, the guard) and scopes its "connect once / `ssh-keyscan`" remedy
      to ordinary destinations: a seat's is `ssh <uuid>.mesh` on the host,
      then relaunch.
  - *Added 2026-09-28 by the gortyn/5.3 security review (U2, the operator's
    ruling):* **invariants' `recipe_launch` bullet and `harness-recipes.md`
    §Failure semantics**: a failed create revokes the pre-issues; the drafted
    text is in the invariants delta below.
- **P5-11 — the live evidence** (decision 10; clause 1, on a CI-green head).
  - **Leg A (AVF, mac-dev `on` → odin-dev):**
    - one allowed login as `dustin`;
    - refusals:
      - an undeclared seat (403, `destination_not_in_policy`);
      - a declared but unpinned seat (403, `mesh_seat_unpinned`, no target
        contact; the pin is moved aside for one launch);
      - an ungranted user (the sign refused, `no_matching_grant`);
      - the 5th concurrent stream (403, `mesh_stream_limit`);
    - **Rows by outcome**, correlated to the attempted connection:
      - the undeclared, unpinned and cap refusals have dialing-seat
        `network.connection_attempted` and `network.connection_denied`
        rows with their exact reasons. They create no mesh flow or target
        admission row. The positive denial plus the zero-open fake-dialer
        pins prove the local refusal; target-side silence alone does not;
      - the allowed login has dialing-seat `network.*` attempt/allow/close
        rows, `agent.*` rows and a signing `grant.allowed`, plus
        `ssh.stream_closed` on both seats and the target's admission
        `grant.allowed`. The dialer's flow row carries `actor_sandbox`;
      - the ungranted user reaches target admission before user-auth
        signing. It has the same transport rows on the dialing seat and
        flow rows on both seats, the target's admission `grant.allowed`,
        and dialing-seat `agent.*` refusal plus signing
        `grant.denied{no_matching_grant}`. Local CONNECT refusals do not
        require these downstream signing or flow rows;
    - and `remote-gate fast` from the sandbox, with its concurrent-stream peak
      measured live (clause 2 for P5-7's number).
    - *Added 2026-09-28 (the 5.3 security review's U5):* the allowed login
      is also the evidence for `main.rs`'s AVF `with_mesh_dial` wiring, and
      leg B's for the Linux arm. The late binding itself is pinned by
      `a_seam_filled_after_the_proxy_is_built_is_used`; no test reaches the
      daemon's call sites.
  - **Leg B (container tier on odin-dev → frigg or fulla):**
    - the posture refusal live at `off`;
    - arm `on`, then one allowed login and one refusal, with their rows;
    - disarm.
    - Firecracker only per decision 10.

*Close texts (2026-09-28, gortyn/5.4 — the real fleet and the close. Evidence
[`results/M5.4.jsonl`](results/M5.4.jsonl) and
[`results/M5.4-real-fleet.md`](results/M5.4-real-fleet.md), collected on the
fielded head `7d72e465` (#409's CI run 36476035076, every lane green) at the
gortyn/5 fleet-ops window's epoch 27 / grant seq 9, whose record is
[`results/M5-fleet-ops.md`](results/M5-fleet-ops.md). Verdict FINDINGS: every
hard case met on both legs and the live peak 1, but decision 12's `$HOME`
alias failed — a FINDING by the operator's R1 ruling. The record REFERENCES the
items below by pinned line; these close texts are the authority. Built on
sub-PR [#422](https://github.com/proxenos-systems/proxenos/pull/422) into the
integration branch (#409). The milestone items' splices are the M5.1–M5.3
records'; this block re-derives none of them.*

- **P5-6 — the grants, at the one ceremony.** Shipped at the gortyn/5
  fleet-ops window (2026-09-28; compose → mac-dev install, 21:21:31Z →
  21:33:04Z; the other seats installed seq 9 by 21:33:23Z). Epoch 26 → 27 and
  grant seq 8 → 9 installed on all four seats, the eight members carried
  identical, with exactly the decided set:
  - the mac-dev → odin-dev signing record `ssh-signing-mac-dev-odin-dev-1`
    (the dedicated key `17bkgg4G…`, user `dustin`);
  - leg B's `ssh-signing-odin-dev-frigg-1` (`0hhsMx64…`, user `core`);
  - the four admission renewals, omitted and re-added under
    `-incl-sandboxes-3` ids with bindings and windows byte-identical to
    seq 8 (the old → new table printed beside the diff);
  - `ssh-signing-mac-dev-hermes-demo-1` omitted;
  - the certs re-minted (they now lapse 2026-10-28T21:31:19Z).

  No new class and no format change. The destination fingerprints were read
  live from each target and cross-checked against mac-dev's pin store. The
  phone showed 6 added and 5 revoked, and the offline verify found 8/8
  records equal to the manifest. Admission stays enforced at the target at
  every posture. Differs from the spec: nothing (the approval screen's nits
  recur, `future/0131`). Clause 4: the record is `results/M5-fleet-ops.md`
  and `transcripts/M5-ops-*`; a ceremony leaves no code, so there is no
  splice.
- **P5-5 — names: the minimum.** Shipped in documentation only (`8d798c4d`),
  in `harness-recipes.md` §"Declaring a fleet seat":
  - the typed `user@<uuid>.mesh` form;
  - `FLEET_LINUX_HOST=dustin@<uuid>.mesh` for `remote-gate`;
  - since decision 12's `$HOME` alias failed live, the alias that works:
    `ssh -F <file>`, the file holding the `Host` alias FIRST and then
    `Include /etc/ssh/ssh_config`, which keeps the injected ProxyCommand,
    known_hosts and agent.

  Differs from the spec in two ways:
  - The alias is the `-F` form, not a config in a writable home. OpenSSH
    reads `~/.ssh/config` from the passwd home `/root`, which is read-only in
    the guest (`sandboxing.md` already said so for the container tier; leg A
    observed it on AVF).
  - `remote-gate` from a sandbox also needs a `fleet.env` and a staged rsync
    (`future/0163`).

  Evidence is M5.4 leg A. The `$HOME` form's `CONNECT odin-dev-alias` was
  refused `destination_not_in_policy` (390601; 390746 in a1b), and the `-F`
  form's login was served (390797, 390798). The a1g gate ran under
  `FLEET_LINUX_HOST`. Documentation, so there is no splice.
- **P5-10 — normative text.** Shipped (`8d798c4d`), at every site P5-10 and
  the 5.3 security review's additions list:
  - **invariants §Sandboxing:**
    - the byte-stream bullet's `.mesh` argument: the five reasons, the local
      rungs 6b–6e, and step 8's `verify_only`;
    - the bounds bullet's per-sandbox cap, with the measured peak;
    - "EVERY declared protocol" scoped to ordinary destinations, with the
      `.mesh` shape exception;
    - the derived-`known_hosts` seat rule: pins only, operator `@revoked`
      only, the guard over the whole file;
    - the `network.*` bullet's four appended reasons (U6);
    - the `recipe_launch` bullet's `SshDial` pre-issue, and U2's revocation
      of a failed create's pre-issues;
  - **§Capabilities:** tag 27's two mint paths and the issuance pin (U3);
  - **§Mesh:**
    - the tag-102 ladder's self rung (P5-15), mirrored in `proto/ipc.proto`
      as a comment only (no wire change; the descriptor sets are
      byte-identical);
    - the two-door paragraph: ONE trust-policy divergence, the branch-only
      cap, each door's precedence;
    - the pin store's TOFU and re-pin wording, scoped to the host door;
  - **§Inference endpoint:** the dated scoping note, with `endpoint.md`'s
    headline and CLAUDE.md §Routing ("never modified for inference") in the
    same commit;
  - **the frozen `SandboxRegistry` notes:** §Windows HCS, §Firecracker, and
    `.claude/rules/vm-backends.md` twice;
  - **CLAUDE.md:** the egress and bounds headlines, in the same commit as
    the invariants (four lines each); `.claude/rules/mesh.md`'s two-door
    headline;
  - **`network-policy.md`:** the diagram, row 5's `.mesh` rule, rows 6a–6e,
    step 8 scoped, the audit reasons, and `destination_not_in_policy`'s
    account (the Codex round-2 note);
  - **`sandboxing.md`:** the seat rule, the remedy scoped to ordinary
    destinations, and the AVF alias observation;
  - **`harness-recipes.md`:** §"Declaring a fleet seat", the `SshDial`
    pre-issue, and U2's failure semantics;
  - **ADR 0037's dated amendment**, and gortyn/phase-2 decision 8's pointer
    note;
  - **the CHANGELOG** (the admission-widening disclosure and the docs
    pointer), and notes in `future/0073` (option 3 shipped), `0150` (the
    signing half, seen live), `0147` (its mesh trigger fired) and `0131`.

  Differs from the drafted delta, adjusted to as-built:
  - the byte-stream paragraph names the rows and the P5 items rather than
    restating each proof;
  - the frozen-registry note records the `EgressCapabilities` struct;
  - `harness-recipes.md`'s stale "remote-gate cannot run from a sandbox" is
    replaced.

  `tracker.mjs lint` (its cite check resolves every named pin and
  `MESH_STREAM_LIMIT = 4`) and the full gate pass at the sub-PR's head.
  Documentation, so there is no splice. The Codex round on this block and
  the record is recorded below.
- **P5-11 — the live evidence.** Shipped as `results/M5.4.jsonl` and
  `results/M5.4-real-fleet.md` (clause 1; clause 2 for P5-7's number),
  re-derived from the committed transcripts by `tools/gortyn-m54`, whose
  self-test turns each of its ten escape-table rows red. One line per
  sub-obligation, the rows by outcome:
  - *Leg A, the allowed login* (AVF, a1 `18f01680`). Dialer attempt
    390470, allowed 390473, `grant.allowed{ssh-signing-mac-dev-odin-dev-1}`
    390479, sign served for `dustin` 390480, closed 390483, and flow row
    390486 carrying `actor_sandbox`. odin-dev's admission
    `grant.allowed{ssh-odin-dev-from-mac-dev-incl-sandboxes-3}` 31722 and
    served close 31723. It is also the evidence for `main.rs`'s AVF
    `with_mesh_dial` wiring (U5).
  - *An undeclared seat.* `core@frigg`: 390487 → 390488
    `destination_not_in_policy`, with no allowed row.
  - *A declared, unpinned seat* (a2 `77ce1388`, fulla's line set aside for
    one launch and restored byte-identical). 390846 → 390849
    `mesh_seat_unpinned`, and the create-time WARN names fulla.
  - *An ungranted user.* `p54probe@odin-dev`, a temporary nologin account
    (the operator's Q15). Admitted at the target (31726/31727), then
    `grant.denied{no_matching_grant}` 390515 and the sign refused 390516,
    where the host control shows sshd accepts the key. `root@`, the
    kickoff's first ungranted user, never reaches a sign: sshd refuses the
    publickey test, so its stream shows an admission and a close and no
    grant row (390492 → 390501).
  - *The fifth concurrent stream.* Four held (390526/538/550/562), the
    5th `mesh_stream_limit` 390574 with none of the four closed before it,
    and a login once they were released (390592). The target recorded
    exactly five admissions in that interval, consistent with the four
    holds and the after-release login. Admissions carry no stream id;
    this count is a cross-check, while the positive local denial and the
    zero-dial tests establish the fifth CONNECT's local refusal.
  - *`remote-gate fast` from the sandbox, and clause 2* (a1g `a52850d5`).
    `GATE: PASSED (fast)` on the fielded head, over four strictly
    sequential `.mesh` streams. The peak is **1**, swept from the audit's
    allowed → closed pairs, so `MESH_STREAM_LIMIT = 4` stands.
  - *Leg B* (the container tier, b1 `3bc3a63a`):
    - the pre-arm `bad_request` at `off`, before any mint (31538; every
      session in the window issued only the standing 7);
    - armed at 31878, then the key;
    - `core@frigg` served (31995/31996; frigg 4939/4940);
    - `proxenos@fulla` admitted at fulla (2318/2319) and refused on
      odin-dev, destination AND user (32012/32013);
    - disarmed, key first, at 32069, after an armed window of 30,450 ms;
    - it is also the Linux arm's `with_mesh_dial` evidence (U5).
  - *The tiers.* AVF and the Linux container tier live; Firecracker not
    exercised (decision 10); HCS by CI (P5-9).

  Differs from the spec in two ways:
  - Leg A launched by `recipe launch --exec`, not from the app. One IPC
    session was held across every step, which meets decision 6's
    constraint.
  - The ungranted-user sign refusal comes from the Q15 account, because
    `root@` stops at sshd.

  The S4a kickoff's leg-A table had crossed the `root@` and `p54probe`
  rows; the record carries the validator's.

*The honest-close list:*
- **Tiers:** AVF and the Linux container tier were exercised live;
  Firecracker was not; HCS is covered by its CI-pinned create refusal.
  *Note (2026-12-27, ADR 0039): the container tier is gone, so the Linux tier
  that is left has no live leg (`owed/release-readiness/t7/36`).*
- **Residuals:** 25 or more declaring sandboxes can exhaust a target's
  ~100 QUIC streams, a dead seat holds a slot ~60 s, and `open_stream` and
  the loop enqueue have no timeout (`future/0165`).
  *(Dated note, 2026-12-24: the first of these is closed: all sandboxes of a
  seat together now hold at most 16 streams to one target. The second had other
  times: a seat that does not answer holds a slot for up to about 40 s, one that
  stalls after its handshake usually for up to about 100 s. See `future/0165`.)*
- **Seat scope:**
  - a target admits a sandbox as its dialing seat and cannot tell the two
    apart (`future/0166`);
  - at `on`, every covered key is listed to every brokered sandbox; SSH
    can offer keys bound to other destinations before authenticating
    (`future/0162`).
- **The cap,** measured at peak 1: the number stands.
- **Operations:** `remote-gate` from a sandbox needs a `fleet.env` and a
  staged rsync (`future/0163`), and a proxd restart over the mesh drops
  the ssh that asked for it (`future/0164`).

*The Codex round on this block and the record (2026-09-28, GPT-6 Astra in
the Codex TUI; the brief, report and questions are the gitignored
`.claude/codex-{brief,report,questions}-422.md` in the close worktree):*
- **The first pass answered BLOCK, with 13 findings.** None was a code
  defect.
  - Three were validator escapes, each green while broken: the cap's
    ordering; a flow join that was unbounded, or borrowed from a later
    login; and equal-byte host-door traffic.
  - Ten were text overstatements: the target's admission count read as
    stream identity; the revocation trail's exact N; a key being listed
    versus being offered; the destination at identities time; the local
    unpinned refusal cited for a served-key mismatch; a systemd option;
    recipe cleanup the transcripts do not show; a headline's dropped
    qualifiers; the instrument's re-derivation claim; and the ceremony
    window's scope.
- **Every finding was fixed on the branch:** `4831a0cf`, the validator,
  with 13 new self-test mutations and the derivation unchanged; and
  `4bb0098f`, the text.
- **The round answered CLEAR at `4bb0098f`.** Its other checks held,
  including that posture `on` binds for a sandbox's whole life: a disarm is
  a restart, and no sandbox keeps a registered branch across one.
- **How the commits landed.** The Codex sandbox keeps `.git` read-only even
  as a writable root, so the operator authorized an escalation for
  `git add` and `git commit` only.

## Evidence plan

**The order.** Every record is collected on a tree the feature branch's draft
PR has already accepted: push → every lane green → collect → commit the record
→ push.

**The records:**

| Record | What | Clause |
|---|---|---|
| `results/M5.1.jsonl`, `M5.2.jsonl`, `M5.3.jsonl` | The per-item splices the close texts cite, pinned to the head they ran on | 3 |
| `results/M5-fleet-ops.md` + `transcripts/M5-ops-*` | The ceremony: the manifest, the old→new table, the phone's diff, install read-backs | 4 |
| `results/M5.4.jsonl` + `M5.4-real-fleet.md` + transcripts | Legs A and B | 1 |
| The same | The live `remote-gate` concurrency measurement P5-7's number is derived from | 2 |

**Fleet facts on record** (read-only probe, 2026-09-26;
`.claude/recon-gortyn-5.md`):
- **Targets.** odin-dev, frigg and fulla all carry `PerSourcePenaltyExemptList
  127.0.0.0/8,::1` and the stock `MaxStartups`.
- **Pins.** mac-dev has pinned all three.
- **odin-dev's posture.** odin-dev is `off`, and its stock agent is empty. Leg
  B loads `~/.ssh/id_ed25519` (`0hhsMx64…`, no passphrase) into it for the
  window, and that key is already authorized at frigg `core` and fulla
  `proxenos`, so there is no target-side write.
- **What authorizes `dustin@odin-dev`.** The fleet key `QemZmOvX…`, not the
  GitHub key `d0AFOT…`. Leg A adds a dedicated key there before the ceremony
  (decision 9).

**Tier statement.**
- **Live legs:** AVF (mac-dev) and the Linux container tier (odin-dev).
- **Firecracker:** only if the selfhost has it on PATH for the window.
- **Windows/HCS:** no tier. The typed refusal is pinned on CI's Windows lane,
  with no mjolnir leg: the gate is a create-time pre-gate that CI expresses.

**One narrow adversarial lens on each rig at its design time** (the gortyn/3.2
S8 precedent):
- an escape table: the ways the rig stays green with the mechanism broken, and
  the assertion that closes each;
- the smallest compiling splice, with its predicted red.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| SSH session bytes | Encrypted ssh transport; content invisible to Proxenos | guest ssh → in-guest relay → egress proxy → mesh stream → target proxd → loopback sshd | Not stored | None |
| Egress rows | Sandbox, `<uuid>.mesh`, port, protocol, decision, reason (now including the four `mesh_*` reasons) | Dialing daemon's audit | `audit_entries` + `network_connections` | Permanent (hash chain) |
| Capability rows | The `SshDial` id, grant, owner, label, binding and revocation state; `capability.issued` and `capability.revoked` history | Dialing daemon's capability store and audit | `capabilities` + `audit_entries` | Indefinite; session-close revocation retains the rows, audit history permanent |
| Flow rows | Stream open/close, bytes; `actor_sandbox` on the dialer's row (new) | Both seats' audit | `audit_entries` | Permanent |
| Sign rows | Key, user, destination fingerprint, verdict; `actor_sandbox` on the signing site's `grant.*` (new) | Dialing seat's broker | `agent.*`, `grant.*` rows | Permanent |
| Pins | Seat host-key lines | Pin store → per-sandbox `known_hosts` (tag 17 or the control dir) | `<state_dir>/ssh/host-pins`; guest tmpfs copy | Store: until removed; copy: sandbox life |
| WARN lines | Sandbox id, seat uuid, capability id (revoked authority, P5-14; unpinned seat, P5-3b) | proxd's tracing log | The daemon's log | Log rotation |
| Ceremony artifacts | Manifest JSON, grant-set bytes, the old→new table, read-backs | Operator's Mac → the repo's transcripts | `results/transcripts/M5-ops-*`; `~/m24-artifacts/` | Permanent in git; operator-managed off-repo |

## Custody table

One new key: leg A's dedicated signing key (decision 9). None in leg B.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Leg-A signing key (`proxenos-sandbox-mac-dev-<YYYY-MM>`, decision 9): generation and use | Generated in mac-dev's Bitwarden vault; the private half is never on disk | Held by the Bitwarden desktop agent | The operator; every brokered sandbox on mac-dev can ASK through the brokered socket (at `on` the identities answer lists every covered key, `future/0162`), but a signature is served only for a destination and user the per-destination record binds, only at `on` (decision 2) — corrected at the close from "declaring sandboxes … only" |
| Leg-A signing key: backup and recovery | The operator's existing Bitwarden vault backup | Encrypted vault | The operator |
| Leg-A key authorization at the target | One line in `dustin@odin-dev`'s `authorized_keys` (options `restrict,pty`, a hypothesis), written by the operator before the ceremony | Public key | odin-dev's sshd |
| Leg-A key revocation | Delete that one line (immediate), and omit the record at the next ceremony | — | The operator |
| Leg-B key | odin-dev `~/.ssh/id_ed25519`, 0600, loaded into odin-dev's stock agent for the window | Unpassphrased file + agent memory | `dustin` on odin; odin-dev's declaring sandboxes through the brokered socket, at `on`, per signature |
| Mesh identity | Each daemon's `<state_dir>/mesh/transport.key` | Unchanged | The daemon only |
| Seat host keys | Pin stores, per-sandbox `known_hosts` | Public | Anyone |

## Approval surface

The phase adds records, not formats, and it changes what EXISTING records
authorize.

| Question | Answer |
|---|---|
| What does the approver see? | The phone's existing cards. **ADDED** `ssh-signing` × 2: seat, "requester: the seat itself", the key fingerprint, `userauth`, the user, each destination host-key fingerprint RAW, bound destination. **REVOKED** × 4 + **ADDED** × 4 `ssh-admission` (the renewals: dialer rows + service `ssh`, byte-identical bindings under new ids that name the widening). **REVOKED** × 1 (`ssh-signing-mac-dev-hermes-demo-1`). No sandbox, recipe or agent identity appears on any card. |
| Can a compromised composer swap what is signed unseen? | No: the bindings' fields are the rendered fields (gortyn/1.1's fix). The old→new table is composer-side prose. It cannot change what is signed, only mislead about meaning, A field-by-field match of each renewal against its prior card cannot catch an omitted widening (the bindings are byte-identical either way), which is why the new ids name it (decision 7). |
| Diff or inventory? | A diff: 6 added, 5 revoked, the rest counted as unchanged. The renewal pairs are unpaired on the phone (`future/0131`); the printed table pairs them. |
| Where does naming come from? | The weak point, unchanged. Destination fingerprints are raw on the phone, so the operator prints each target's live host-key fingerprints (read from the seat, cross-checked with the pin store) beside the diff. A phone-held map from seat keys remains `future/0131`'s. |
| Does an approved record change meaning at upgrade? | **Yes, every installed `ssh-admission` record:** from 0.28.0 on an `on` dialer it also admits that seat's declaring sandboxes. Re-presented at the one ceremony (decision 7), with the table stating when each row's widening takes effect. |
| Is the card a control everywhere? | **Yes, now.** The path exists only at `on` (decision 2), where the signing record binds. |

**Disclosure.** The CHANGELOG, under Unreleased in the commits that make each
change:
- a recipe can declare a fleet seat (`--ssh <uuid>.mesh`);
- `.mesh` destinations are recipe-only;
- launch refuses them at a seat not armed `on`;
- a recipe with a pre-rule malformed `.mesh` row lists but cannot launch, and
  the app refuses to toggle or edit it in place (remove it and register a
  corrected one);
- the per-sandbox cap and its reason;
- the revoked-authority WARN;
- existing `ssh-admission` records now also admit declaring sandboxes on an
  `on` dialer.

Also: the ADR 0037 amendment, the invariants deltas, and the
`harness-recipes.md` section.

**Evidence.**
- P5-11 → clause 1 (the live fleet, both legs).
- P5-7's number → clause 2.
- The 5.1–5.3 splices → clause 3.
- The ceremony → clause 4.

## The invariants delta (drafted 2026-09-26; lands at 5.4, final at close)

- **§Sandboxing, "Network egress is the sole BYTE-STREAM off-box path",**
  gains a paragraph after the gortyn/4.3 exception:

  > **Fleet seats ride the one path (gortyn/phase-5).** A CONNECT to
  > `<uuid>.mesh` is egress, not a second path: the guest's door is unchanged
  > (in-guest relay → its per-sandbox egress listener), it asserts nothing,
  > the proxy terminates nothing, and the daemon holds the mesh identity. What
  > differs is resolution — a `.mesh` name resolves by MEMBERSHIP through the
  > dialer the host door uses, NEVER by DNS (the whole suffix is claimed,
  > normalized as the policy matcher normalizes it; no fallback). It does not
  > widen the rule, for five reasons, each pinned:
  >
  > - it is SPEC-DECLARED and gated twice per CONNECT, by `NetworkPolicy` and
  >   by the pre-issued `SshDial` with the exact one-element set;
  > - the destination is one exact uuid checked as an identity, never a glob
  >   (the shape rule);
  > - it is passthrough;
  > - it exists only at posture `on`, where the per-destination signing record
  >   binds;
  > - it confers no authority beyond the launcher's session-bound pre-issue.
  >
  > Pins are verified, never written, by the branch. A pin-read fault is a
  > local `denied{internal}`, never an absent pin. Removal or a fault after
  > the local pre-check refuses at verify, pre-splice, with the step-8 502.

  The bounds bullet gains the per-sandbox `.mesh` cap.
- **§Sandboxing, "The one path carries EVERY declared protocol":** scope
  the general admission paragraph and its `Https` on explicit port 22 and
  nonstandard SSH-port examples to non-`.mesh` destinations. Add the
  `.mesh` exception: declarations satisfy P5-1a's exact UUID, protocol,
  port and no-glob shape. Legacy invalid declarations remain readable but
  are refused at use; the general protocol examples do not admit them. The
  derived-`known_hosts` sentence gains: "for a `<uuid>.mesh` destination the
  daemon's pin store is the only positive source; the operator's trust store
  contributes only its `@revoked` lines, and no wildcard or
  `@cert-authority` line vouches for a seat. The rule holds over the whole
  emitted file. In a policy declaring a seat, an operator positive kept for
  another destination that would match `<uuid>.mesh` or `<uuid>.mesh.`
  crosses with `!<uuid>.mesh,!<uuid>.mesh.` appended for every declared
  seat, so its ordinary trust and blocking are unchanged; a hashed
  positive matching a seat is withheld. For an ordinary destination, a
  verdict the source refuses stays refused. For a seat, the pin store
  governs: an operator line can refuse but never vouch."
- **§Mesh, "The fleet-SSH dial door":** "The dial ladder runs from two doors —
  tag 102 and the egress branch — with one dialer, one capability class and
  one pin store, and ONE trust-policy divergence: the branch refuses an
  unpinned seat before any mesh contact, where the door dials and pins. The
  branch alone carries the per-sandbox cap, and it checks its capabilities
  before the seam, where the door checks the seam first; each door's
  precedence is its own, and pinned." The tag-102 ladder gains a self-target
  rung after UUID and service validation and before the seam
  (`bad_request`), preserving the other rungs' order, codes and messages.
  Update the mirrored refusal ladder in `proto/ipc.proto` in the same
  close-text change; no wire field changes.
- **§Mesh, "The ssh host-key pin store":** scope "no entry → pinned" and
  "entry removed → the next dial re-pins" to the host dial door. The branch
  refuses an absent pin at its local pre-check and never writes. A pin
  removed after that check, a mismatch or a verification fault is a step-8
  refusal; a local read fault uses the existing `internal` reason. Retain
  the shared format, canonical key-set comparison and served-key bounds.
- **§Inference endpoint, "The egress proxy is not on the inference path and
  is not modified":** a dated note after the bullet's first sentence:

  > *Scoped (gortyn/phase-5).* "Not modified" binds INFERENCE work: no
  > inference feature or fix reaches into `egress/`, and the inference path
  > never crosses the proxy. The proxy's own egress features do change it:
  > gortyn/3.2's port-affine admission (ADR 0037) and gortyn/phase-5's `.mesh`
  > branch.

  `endpoint.md`'s headline and CLAUDE.md §Routing's "is never modified"
  become "is never modified for inference", in the same commit.
- **The HCS and Firecracker "frozen `SandboxRegistry`" sentences, and
  `.claude/rules/vm-backends.md`'s two:** a dated note that `create` gained
  the `SshDial` id at gortyn/phase-5, by the operator's ruling of 2026-09-26.
- **§Capabilities, the tag-27 clause** (added 2026-09-28 by the 5.3
  security review's U3): "minted two ways, each leaving a `capability.issued`
  row (its label names the door; the target set is the grant's): the host
  door (`proxenos-ssh` mints a single-target
  instance per dial through the session's `CapabilityIssue`, the app-attach
  pattern), or `recipe_launch` pre-issues ONE session-bound instance over
  exactly the recipe's declared `<uuid>.mesh` seats (gortyn/5.1 P5-1b),
  re-checked per CONNECT by the egress `.mesh` branch with `calling_sandbox`
  set"; its issuance pins gain
  `a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats`.
- **The `recipe_launch` bullet** (the §Sandboxing recipe bullets; added
  2026-09-28, the review's U2 and its light pass): replace "a failed create
  leaves the (harmless, session-bound) pre-issues uncompensated" with "a
  failed create REVOKES every pre-issue before the error returns (best
  effort; session close the backstop); a failure before the create leaves
  them to cascade at session close"; `harness-recipes.md` §Failure semantics
  the same, its partial-trail line gaining `capability.revoked` × N.
  *Note (2026-12-21): the part on a failure before the create is superseded by
  `rr-core-plan-2`; see P5-1b's amendment of that date.*
- **§Sandboxing, the `network.*` bullet's canonical `NETWORK_DENIAL_REASONS`
  enumeration** (U6): append `mesh_unavailable`, `mesh_self_target`,
  `mesh_seat_unpinned`, `mesh_stream_limit` (gortyn/5.1 and 5.3), matching the
  code set and the proto comment.

## Considered alternatives (recorded to avoid re-litigation)

Each is stated under its decision. In summary:
- **Scope and gating:** ADR 0031 first (1). Warn, refuse-brokered-only, or
  document at a non-`on` seat (2).
- **Wire:** a raw-create proto field; `recipe.launched` field 9 (3).
- **Pins:** pinning at register (4).
- **The cap:** a cap of 2, 8 or none; a step-8 502 for the cap (5).
- **Lifetime:** folding 0073 fully, waiting for it, or a longer binding for
  `SshDial` (6).
- **Re-approval:** three records instead of four, or not re-presenting (7).
- **Ceremonies:** separate ceremonies (8).
- **Records:** records for all three mac-dev targets; the fleet key for leg
  A (9).
- **Evidence:** an AVF-only live leg (10).
- **Surface additions:** a lifecycle axis (11); names now (12); a new ADR
  (13).
- **Review rulings (2026-09-27):**
  - F1: a strict decode with row-tolerant listings;
  - F3: 502s at step 8 plus a `rung=` WARN, or reusing
    `destination_unreachable`;
  - F4: documenting two divergences instead of P5-15.
- **Codex review rulings (2026-09-27):**
  - Q1: a slot that follows the caller, bounding only the CONNECTs being
    served;
  - Q2: reordering one door's ladder, or giving the host door a cap, to make
    "one divergence" literally true;
  - Q3: the pin file joined to the merged operator text (a union), which
    lets the guest trust keys the proxy never verified;
  - Q4: judging a `.mesh` CONNECT by the well-formed rows alone, which needs
    a new matcher and silently tolerates a bypass;
  - Q5: relying on the ops-window probe alone, which leaves the app's toggle
    destructive; or an atomic replace RPC, a wire addition in a phase that
    ships none;
  - round-2 Q7 and round-3 Q10, four alternatives to the guard:
    - projecting seat-matching positives onto exact destinations and
      withholding them for globs (the round-2 text). Withholding a broad
      line can turn a refused ordinary verification into an accepted one
      through OpenSSH's non-22 bare-name fallback (Q10);
    - extending `BracketAnchoredOnly` to seat policies with a non-22
      wildcard, which withholds even more ordinary trust;
    - projection onto a declared glob, which can widen an operator pattern
      that only intersects it;
    - a separate seat file behind a `Host *.mesh` block, which needs a
      third `SshClientFiles` field, a wire addition.

    A guard over `*.mesh` rather than the declared seats was also rejected:
    the guard names exactly the proxy's admitted spellings of each declared
    seat, a closed set.

## Risks

- **Seat-scoped grants ride every declaring sandbox** (decision 1). The target
  cannot tell a sandbox from the operator; any local `RecipeManage` holder can
  declare.
- **Standing admission records widen at upgrade** (decision 7). The
  re-approval precedes any use, because the path needs 0.28.0 on the dialer.
- **Revocation does not cut a live tunnel.**
  - The per-CONNECT checks do not interrupt an established splice. A revoked
    `SshDial` or `NetworkPolicy` (session close, `future/0073`) leaves a
    running ssh session alive until it ends, as TCP egress today.
  - The target's sweep reacts only to admission revocation.
- **A resolver fallback would make `.mesh` a DNS name.** P5-1a and P5-2a are
  the guards, and 5.1 closes today's exposure.
- **The ladder forks.** Two doors, one table, one trust-policy divergence
  (P5-2c), kept true by P5-15. The rung order and the cap differ by design
  (the Codex review's Q2), and each is pinned.
- **A sandbox can crowd a seat:** the cap and its residuals (P5-7).
- **The leg-B arming window.** At `on`, odin-dev refuses every brokered sign
  without a record. The window is scheduled, carries records for anything that
  must sign in it, and is disarmed after.
- **Evidence is calendar-bound.** It needs the one ceremony to have run.
  mac-dev's Bitwarden re-prompts after a vault switch.
- **The registry change is wide but mechanical:** four backends, the kernel
  fake, and dozens of integration call sites (the recon counted ~49 lines; the
  review ~29 multi-line calls).

## Deferred (named)

- ADR 0031's admission-v2 and `Requestor::Agent` (per-agent scope).
- Target-side sandbox attribution: an attestation field on `SshOpenFrame`, tag
  2 later.
- Counted ssh budgets.
- Generated ssh_config names (decision 12).
- Raw-create support: a proto field, when a raw caller needs it (decision 3).
- A `SandboxLifecycle` axis (decision 11's trigger).
- 0073's lifetime fork and an owner-scoped destroy for orphans: ADR-level, an
  ADR 0031 input.
- 0150's egress-grant half.
- The Windows guest (the parity candidate's fourth gap).
- A devcontainer target: a new `target_service` (`future/0103`).
- Guest scratch tmpfs (`future/0151`), a dependency for multiplexing
  harnesses, not an item.
- A per-target cap below the QUIC stream limit, and timeouts on `open_stream`
  and the loop enqueue.

## Size and sessions

**Size,** re-derived at planning from the locked items.
- Calibrated on P4-34 (the forward pre-issue + create gate: +72 production /
  +256 test) and `f864cf8e` (the writable-binds axis: +326/−58). A hypothesis.
- The draft's 800–1,400 production lines overstated the production share.

| Milestone | Production | Test |
|---|---|---|
| 5.1 | ~210–350 | ~530–870 |
| 5.2 | ~65–110 | ~140–240 |
| 5.3 | ~265–475 | ~500–800 |
| **Total** | **~550–950** | **~1,200–1,900** |

Plus ~250–450 lines of docs and ~150–300 of evidence tooling.

The 2026-09-27 Codex round adds obligations: ~+70–130 production and
~+200–340 test lines, a hypothesis like the rest. F2, Q4 and Q5 land in 5.1,
Q3 in 5.2, and F3 and Q1 in 5.3. The totals become ~620–1,080 production and
~1,400–2,240 test.

**Sessions.** Every kickoff is drafted at planning, with HANDOFF SLOTS the
previous session fills; the models are suggestions.

| Session | Scope | Model | Why the cut |
|---|---|---|---|
| S1 `.claude/kickoff-gortyn-5.1.md` | 5.1 + 5.2. Cuts `gortyn/phase-5`; **opens the integration PR as a DRAFT at first push** | Opus | Inert and self-contained; ~5–7 commits |
| S2 `.claude/kickoff-gortyn-5.3.md` | 5.3 (budget S2b if it splits: seam + adapter / attribution + cap + WARN) | Opus | The only session that makes the path live |
| S3 `.claude/kickoff-gortyn-5-review.md` | The code-complete security review, then fix commits | Fable (review), Opus (fixes) | The egress proxy is the sole off-box path |
| Ops `.claude/kickoff-gortyn-5-ops.md` | The one ceremony (decision 8) | Opus, operator + phone | Bound to the calendar, not the build |
| S4 `.claude/kickoff-gortyn-5.4.md` | Legs A + B, P5-10, close texts, `0.28.0`, merge | Opus, operator present | Push → green → collect → record |

## Terminal artifacts

- **5.1:** the shape rule and the app's replace guard, the pre-issue, the
  three refusals, the suffix claim, `M5.1.jsonl`.
- **5.2:** the verify-only method, the derivation source and its WARN,
  `M5.2.jsonl`.
- **5.3:**
  - the seam, the adapter, the rungs;
  - attribution;
  - the cap and its reason;
  - the WARN;
  - the security review record;
  - `M5.3.jsonl`.
- **Fleet-ops:** `M5-fleet-ops.md` + `transcripts/M5-ops-*`.
- **5.4:**
  - `M5.4.jsonl` + `M5.4-real-fleet.md`;
  - the invariants delta, the ADR 0037 amendment, the CLAUDE.md headline;
  - the `harness-recipes.md` section;
  - the close text;
  - `0.28.0`.

## Review

### Fable design review, 2026-09-24 (read-only, against `808baf53`)

**Verdict:** the core bet is sound. `<uuid>.mesh` parses today, the seams are
where the draft said, the bounds and the one-byte-path invariant survive, and
half-close comes free. But the first draft could not be built literally.
Findings and dispositions, all taken into the draft:

1. **Blocker** — refusals at step 8 would answer 403 after step 7 had written
   `allowed`. → P5-2 splits the ladder: pre-dial 403 + `denied`; step-8 502 +
   `closed{clean_close = false}`; no new reason string.
   Superseded in part by release-readiness refusal legibility (`future/0214`,
   #812), 2026-11-04: step 8 now answers by failure class, `403` for the
   target's refusal, a mismatch or a removed pin and `502` for a dial or
   verify fault, each with a closed token in its reason phrase and still
   `closed{clean_close = false}`, with no new reason string.
2. **Blocker** — the door's pin rung pins on first contact; run verbatim, the
   sandbox would author pins. → P5-3's verify-only method; the ladder's one
   declared divergence.
3. **Major** — `.mesh` not reserved: `*.mesh`, non-uuid labels, other ports
   and `Https` labels parse, and the shape rule was recipe-only. → P5-1's rule
   in `proxenos-capabilities`; P5-2's proxy claims the suffix.
4. **Major** — raw create unaddressed; "no proto change" depended on it. → O8
   (now decision 3).
5. **Major** — the signing record binds only at `on`. → The Thesis was
   qualified; O10 (now decision 2: born gated).
6. **Major** — every approved `ssh-admission` record changes meaning. → The
   approval-surface row; Disclosure; O11 (now decision 7).
7. **Major** — no per-sandbox stream bound. → P5-7, O9 (now decision 5).
8. **Minor** — the pre-issued `SshDial` at the door's rung: verified, with two
   differences (calling sandbox; no ownership pre-check). → Written into P5-2
   (now row 6a).
9. **Minor** — half-close: verified, stronger than drafted; a byte-count
   disagreement between rows. → P5-8, P5-4.
10. **Minor** — the pin file joins derivation cheaply; the warn must name the
    remedy. → P5-3.
11. **Minor** — attribution feasible; `actor_user` asymmetry. → P5-4.
12. **Minor** — HCS needed a stated behaviour. → P5-9 (a typed refusal at
    create).
13. **Minor** — guest scratch and names mis-scoped. → Guest scratch cut to a
    dependency (`future/0151`); P5-5 minimum only.
14. **Minor** — one path stays one, but the invariant needs the
    gortyn/4.3-style argument. → P5-10.
15. **Nit** — bounds and construction order verified; name the trait
    precedent. → §The normative surface.
16. **Nit** — the seq 7/8 admission claim is not derivable from code. → Cited
    to the seq-7 manifest transcript; the size estimate doubled.
17. **Nit** — revocation does not cut a live tunnel. → Risks.

### Planning corrections, 2026-09-26 (re-verification at `eb3f8b42`)

The draft's design survived. These statements changed; anchors are in
`.claude/recon-gortyn-5.md`.

- **The registered egress entry lives in `proxenos-sandbox`, not the kernel.**
  `RegisteredPolicy` is filled by each backend's `register_sandbox_policy`.
  Carrying the `SshDial` id needs `SandboxRegistry::create` or a spec field;
  decision 3 chose the former.
  - The owner already reaches every backend; only registration drops it.
- **The shape rule's home was placed at `AllowedDestination::new`.** The
  design review showed that defeats P5-1a's own requirement (F1), so the rule
  moved to the writer and use doors.
  - Decode fails whole listings on one bad row, including session-close
    revocation.
  - `DnsHostPattern::parse` lowercases first, so the rule refuses
    non-canonical spellings, not case.
  - `parse_mesh_host` is kernel-private and lenient: a canonicalizer, not the
    rule.
- **The own-seat refusal cannot live in the capabilities crate.** It is a
  runtime rung (P5-2c).
- **`.mesh` had no guard at all.** A `.mesh` row reached `TcpStream::connect`,
  the system resolver; 5.1 closes it.
- **The field is `clean_close`.** The mirror table records a step-8 refusal as
  `allowed`, 0 bytes.
- **A dead seat holds an egress permit ~60 s, not 30 s.** Two awaits have no
  timeout.
- **The per-seat shared QUIC connection is capped at ~100 streams, and the
  101st open waits forever.** This is a stronger reason for P5-7 than
  `MaxStartups` alone.
- **`remote-gate` peaks at one concurrent connection, not "≥ 4".**
- **The P5-6 records use `allow_self_requester: true`.**
- **0150's egress-grant half is not threadable.** Only its signing half folds
  in.
- **`SshDial`'s doc and proto comments describe a per-dial mint** and need the
  pre-issue added.
- **A same-id grant carry renders only as a count on the phone,** so "a no-op
  diff is a conscious re-approval" was false. Decision 7 renews under new ids.
- **The better seam precedents are `AgentConnectionSink` + `ForwarderSlot`,**
  and only the dialer needs late binding.

### Fable design review of the locked PRD, 2026-09-26/27 (read-only, against `1d16806c`)

**Verdict:** the design survives.
- The draft's two blockers are closed.
- The trust model holds against every probe in the brief: no undeclared seat,
  no sandbox-written pin, and no posture bypass via raw create, the app,
  register-then-restart or `IssueCapability`.
- Every item is buildable, but four were not buildable as written.

The findings, each verified against the tree, and their dispositions:

1. **Major** — P5-1a's listing requirement could not hold with the rule in
   `AllowedDestination::new`.
   - Every stored-row decode goes through `new`.
   - `revoke_session_capabilities` → `list_by_session` would fail whole on one
     legacy `*.mesh` row, leaving that session's capabilities unrevoked at
     close: fail-open.

   → **Ruled (the operator, 2026-09-27):** the check runs at the writer and
   use doors; decode is unchanged (P5-1a). The ops window probes the seats for
   existing `.mesh` rows.
2. **Major** — P5-2a missed the trailing dot. `matches` strips one and the
   CONNECT parser does not, so `<uuid>.mesh.` was admitted at step 5 and
   reached the resolver.

   → P5-2a normalizes exactly as `matches` does, and its pin adds the dotted
   forms.
3. **Major** — the three locally decidable refusals sat at step 8 and wrote
   `allowed` first.
   - That contradicted decision 5's own rationale.
   - It left leg A's unpinned proof resting on an absence, which a mesh outage
     also produces.

   → **Ruled:** all three moved before step 7, with three appended reasons
   (decision 5's amendment; rows 6b–6d; P5-2c; P5-11).
4. **Major** — "exactly one divergence" was false: the host door had no
   self-target rung.

   → **Ruled:** P5-15 adds it, so the one divergence stays true.
5. **Minor** — the renewals' widened meaning is not visible on the phone, and
   a field-by-field check cannot catch an omitted widening.

   → Decision 7: the new ids name the widening; the table stays.
6. **Minor** — P5-13 left `Kernel.grants == None` unspecified and needs
   per-posture rig work.

   → P5-13: absent counts as `off` and is refused; the rig is budgeted.
7. **Minor** — decision 3 amends normative text.
   - The cited precedent predates the "frozen" wording.
   - `.claude/rules/vm-backends.md` carries that wording twice.

   → Decision 3 restated; P5-10 notes every site.
8. **Minor** — `PolicyRegistry::get` returns a clone, so a by-value counter
   would never enforce, and the WARN's once-set must clear at unregister.

   → P5-7 names the shared, RAII-guarded shape; P5-14 clears the set at
   unregister.
9. **Nit** — decision 2's stability argument should name the restart case.

   → One sentence added.
10. **Nit** — "~49 integration call sites" could not be confirmed (~29
    multi-line calls).

    → Softened to "dozens".

### Codex correctness review, 2026-09-27 (against `2c1a1ea2`)

The code was read at `1d16806c`.

**Verdict:** BLOCK at round 1, on seven corrections and six questions. Codex
made the corrections itself, as six docs-only commits. Each was verified
against the tree before it was accepted.

The corrections (Codex's commits, accepted):
- **F1** — recipe decode calls `HarnessRecipe::validate`
  (`recipes/src/codec.rs:44-48`), so a check placed there would still break
  listings. → The check moved to the store's insert/reseed and to
  `resolve_launch` (`cdab17e6`).
- **F2** — `AttenuateCapability` is a writer the door list missed: a legacy
  `*.mesh` parent could persist a malformed child. → Added to P5-1a
  (`cdab17e6`).
- **F3** — a pin-store fault, and a pin removed after the pre-check, had no
  outcome. → A local fault is 403 `denied{internal}`; one after the dial is
  the step-8 502; neither writes a pin (`5f3f0a2d`).
  Superseded in part by release-readiness refusal legibility (`future/0214`,
  #812), 2026-11-04: a pin removed after the pre-check is now the step-8
  `403 … mesh_host_key_unverified`, and a fault after the dial the step-8
  `502 … mesh_dial_failed`.
- **F4** — "every `.mesh` CONNECT answers `mesh_unavailable`" and "rows on
  both seats for every refusal" contradicted the ladder. → Qualified to row
  6b; P5-11's evidence is stated by outcome and seat (`0bb9d810`).
- **F5** — a session-bound grant persists: the capability row survives its
  revocation. → Decision 6's reversibility and the data inventory corrected
  (`402ccd24`).
- **F6** — a missing own-seat uuid does not imply a failed target lookup. →
  The self rung is skipped and later rungs decide (`240ed41b`).
- **F7** — P5-10 missed existing normative wording: the every-protocol
  examples, the pin store's TOFU sentences, and `proto/ipc.proto`'s mirror of
  the tag-102 ladder. → Added; P5-1b owns the `SshDial` doc update
  (`118ecf92`).
- **Outside the PRD:** the proxy is not the only production check that sets
  `calling_sandbox`; the agent door's `AgentBrokering` check does too
  (`daemon/src/agent.rs:556-571`). The recon and the 5.3 kickoff are
  corrected.

The questions and their dispositions:
1. **Q1 (blocking)** — the cap's permit would free when a cancelled caller
   dropped, while `MeshSshDialer`'s detached post-enqueue task kept dialing.

   → **Ruled (the operator):** the slot follows the dial's work (decision 5's
   amendment; P5-7).
2. **Q2 (blocking)** — "exactly one divergence" also missed the rung order
   and the branch-only cap.

   → **Ruled:** the claim is scoped to trust policy; the order and the cap
   are recorded and pinned per door.
3. **Q3 (blocking)** — the merged `known_hosts` sources lose provenance. The
   operator's own lines could vouch for an unpinned seat, and the WARN could
   not be derived.

   → **Ruled:** the pins are the only positive source for `.mesh` (decision
   4's amendment; P5-3b).
4. **Q4 (blocking)** — row 5 did not say which declaration it checks.

   → Answered by the planning session, without operator objection: the
   whole request plus every `.mesh` row of the policy, failing closed
   (P5-2a).
5. **Q5 (compatibility)** — the app's remove → register replace could lose a
   legacy recipe.

   → **Ruled:** the app checks the original and the replacement before any
   removal (P5-1a).
6. **Q6 (handoff)** — the kickoffs kept superseded text.

   → Reconciled in the gitignored kickoffs, with these rulings folded in.

**Round 2** (read-only, at `09965e7f`): BLOCK, on two new questions.
- Q1, Q2, Q4 and the inference scoping note held.
- Codex's OpenSSH lookup probes confirmed that the injected stanza reads
  only the derived file (`GlobalKnownHostsFile`, `UserKnownHostsFile
  /dev/null`).

7. **Q7 (blocking)** — the pins-only rule held for each candidate line, but
   not over the whole file. An ordinary destination's verbatim `*` or
   `@cert-authority *` line also matches `K.mesh` in the one shared guest
   file.

   → Answered by the planning session under the operator's Q3 ruling (pins
   only takes precedence). In a `.mesh`-declaring policy, an operator
   positive that would match a seat's spelling is projected to an exact
   destination's token, or withheld for a glob destination (projecting onto
   a declared glob could widen trust). A policy with no `.mesh` declaration
   derives byte for byte as today (P5-3b).
8. **Q8 (blocking)** — the toggle test cannot discriminate the original-row
   check, because the toggled replacement is equally malformed.

   → The discriminating fixture is an edit of a malformed original to a
   valid replacement (P5-1a's pin).

**Notes, folded:**
- an adapter-owned dial task must keep the enqueue in the caller's
  cancellable future (P5-7);
- `network-policy.md`'s account of `destination_not_in_policy` gains row 5's
  `.mesh` exception (P5-10).

**Round 3** (read-only, at `ea8b87f2`): BLOCK, on two new questions. The
settled rulings needed no reversal.

9. **Q9 (a false statement)** — P5-3b claimed the derivation carries dotted
   aliases only for `@revoked` lines. Positive lines get them too: tokens
   are built for both spellings (`ssh_plumbing.rs:509-534`), and tests
   expect positive dotted tokens.

   → Corrected. The operator's canonical-only seat line stands, on the
   corrected rationale: the derivation never invents a dotted alias for a
   LITERAL source line.
10. **Q10 (blocking)** — withholding a broad line for a glob destination is
    not fail-closed. Dropping `* A` can turn `HOST_CHANGED` into `HOST_NEW`
    on a non-22 port. OpenSSH then falls back to the bare name and accepts a
    key the source refused.

    → **Ruled (the operator):** a guard, never a removal. A seat-matching
    kept positive crosses with `!<uuid>.mesh,!<uuid>.mesh.` appended for
    every declared seat. That supersedes round 2's projection and
    withholding, and the stated glob-loss cost is gone.

**Notes, folded:**
- budget exhaustion empties the whole file, pins included;
- the pins gain the no-hash, non-22 verdict case, ordinary dotted and
  fallback tokens, declaration order, multi-element and hashed lines;
- Q8's forced failure is a name collision.

**Round 4** (read-only, at `b1bfb0c8`): **CLEAR**, with no new questions.
Codex checked four things:
- the guard leaves every ordinary verdict unchanged, with 120 local
  matcher assertions;
- no default seat lookup escapes the two spellings;
- revocations and CAs compose;
- the budget and mode interactions are sound.

Its non-blocking notes are folded into P5-3b:
- emission details: negatives go in the host field after today's matching,
  a projected seat token is guarded, and a hashed field is withheld, never
  guarded;
- the mixed-source pin's wording;
- a revocation must be asserted as a refusal;
- fixtures that catch cheaper wrong builds: two seats, a `?` pattern,
  separate exact-only and glob-only cases, the hazard modes, hashed-field
  structure, and exhaustion with a collected and a pending pin.

### Code-complete security review (5.3's ship gate), 2026-09-28 (against `2d00455a`)

The heavy, once-per-phase review, recorded in full in
[`phase-5-code-security-review.md`](phase-5-code-security-review.md): 28 read-only
agents (12 lens finders, three of them Fable 5.1; one triage; 15 adversarial
verifiers). **15 unique findings: no critical, no major; 4 minor, 11 nit.**
The three boundary lenses (the off-box path, pin writes, an early slot free)
came back clean. The fixes are on `gortyn/5.3-review-fixes`, each pin proved
red under a splice of its fix. Two operator rulings, recorded above as dated
amendments:
- **U1:** the revoked-authority WARN is once per CAPABILITY and states facts
  (decision 6, P5-14);
- **U2:** a failed create revokes `recipe_launch`'s pre-issues (P5-1b); the
  backend teardown is `future/0155`.

P5-10's list, the invariants delta and P5-11 each gained lines (U2, U3, U5,
U6, U9); P5-7 gained two residual clauses (U4, U14). The fix diff's own light
pass (five lenses and a skeptic) upheld 23 findings, all fixed in the same
commits but one: U1's correction missed P5-14's amendment, which the Codex
round that followed caught (its Q1; corrected). That round, four rounds to
CLEAR, found no code defect. It also recorded U8's WARN as an aggregate check (Q2; documented by
the operator's ruling, no behaviour change) and qualified the guard wording
to positive lines. The one engine-level shape the light pass surfaced, an
unattributed revoke that can land without its row, is `future/0156`.

## References

- The track's phases: [gortyn/phase-1](phase-1-capability-grant-model.md),
  [gortyn/phase-2](phase-2-ssh-stream-bridge.md) (with its [loopback sshd
  runbook](phase-2-loopback-sshd-runbook.md)),
  [gortyn/phase-3](phase-3-ssh-agent-brokering.md),
  [gortyn/phase-4](phase-4-mesh-agent-forwarding.md).
- ADRs 0007, 0031, 0034, 0035, 0037.
- [`results/hermes-demo.md`](results/hermes-demo.md) and the seq-8
  transcripts.
- `future/0065`, `0073`, `0103`, `0122`, `0131`, `0146`, `0147`, `0150`,
  `0151`, `0153`.
- The planning session of 2026-09-26: `.claude/recon-gortyn-5.md`; the
  kickoffs above.
