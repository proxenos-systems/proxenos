# PRD: gortyn/phase-6 — Touch ID runtime approval on a local Mac

> **Status: CLOSED (2026-10-07 — gortyn/6.5, the ceremony, the flagship and
> the close; workspace `0.29.0`).** Verdict PASS
> ([`results/M6.5.jsonl`](results/M6.5.jsonl) +
> [`M6.5-real-fleet.md`](results/M6.5-real-fleet.md)); every milestone's
> per-item close texts are below (6.0–6.5), and ADR 0034 is Accepted. The
> planning record follows unchanged.
>
> **Planned 2026-09-29.** Decisions LOCKED 2026-09-29. A Fable design review ran overnight the same day, three rounds to
> CLEAR (§Review); wave 1 is the operator's rulings on what it left open
> (ALL RULED 2026-09-29 — O1–O6, and H1–H3 from a hostile-agent lens the
> operator raised; §Review, "The operator's rulings"), then the operator's
> Codex rounds: four (GPT-6 Astra), to CLEAR on 2026-09-29, with 26
> questions ruled one at a time or in groups (§Review, "Codex round 1" to
> "Codex round 4"). **Reviewed.** The `gortyn/phase-6` integration branch
> was cut from `main` (`993236b4`) the same day, with the 6.4b/6.4c split as
> its first commit and its PR to `main` open as a DRAFT; next is the 6.0
> spike, which lands on it by sub-PR.
>
> **6.0 CLOSED 2026-09-29: GO** (the spike, measured on mac-dev with the
> operator present, #439; §6.0's close texts, `results/M6.0.jsonl`). The
> Swift helper stands; the measured findings amend decisions 1 and 3–6 and
> P6-1, P6-3, P6-5, P6-6 and P6-17 (each dated "6.0"). The operator ruled
> O7 and O8, which the gates raised: `steal_focus` dropped, and the timeout
> set {15, 30, 60, 90} (§Open for the review).
>
> **How it got here:**
> - **Scope decided 2026-09-28**, at the gortyn/phase-5 close (§Why this
>   phase now): runtime approval by Touch ID on a local Mac only — ADR 0034's
>   screenless tier — BIOMETRY-ONLY by default, with the full live channel
>   (phone approvals, YubiKey-held factor keys) kept ADDITIVE.
> - **Planning session 2026-09-28/29** (S0, Opus 5.5) locked eleven calls:
>   the kickoff's ten, plus one the operator raised (allowance authoring,
>   decision 11). **Each was discussed in prose with the operator before any
>   choice was put** — pros, cons, one-way doors, regret — and ruled one at a
>   time (§Locked decisions records the reasoning and the operator's own).
> - **Read-only recon** against `main` @ `7f86d69b` (`0.28.0`): three recon
>   passes and a calibration pass that measured phase-5's as-merged diff
>   (`.claude/recon-gortyn-6.md`). The calibration's findings are folded in
>   below and marked **(calibration)**; five genuinely new questions it raised
>   are §Open for the review, each with a default.
> - **A Fable design review, overnight 2026-09-29** (read-only, against this
>   uncommitted text at `7f86d69b`), run to CLEAR with the operator's leave:
>   round 1 FINDINGS (5 major, 9 minor, 6 nit), round 2 FINDINGS (2 major, 8
>   minor, 3 nit), round 3 CLEAR (11 nits). Its corrections are folded in and
>   marked **(review Fn / Gn / Nn)**; what touches a ruling is §Open for the
>   review (§Review has every finding).
>
> **What it builds and when:**
> - The integration branch `gortyn/phase-6` carries milestones 6.0–6.5
>   (§Milestones and gates), numbered in EXECUTION order; 6.0 is a spike.
> - One fleet-ops window inside 6.5: the first human-in-loop allowance
>   ceremony, which also carries the certs-only re-mint if it lands before
>   2026-10-21 (the phase-5 precedent).
> - Closes at **`0.29.0`** (closed 2026-10-07).
>
> **Entry gate: MET.** The operator scoped the phase on 2026-09-28 for a
> design-partner demo, and `future/0153` recorded the demand on 2026-09-25 (a
> harness spent the brokered agent unprompted). The gortyn README's gate for
> the live factor channel ("the standing-grant workflow demonstrably failing
> the operator") is the FULL channel's; this phase needs no live channel
> (§Why this phase now).
>
> Owner: DD.
>
> **Related:**
> - [ADR 0034](../../decisions/0034-runtime-human-approval.md) (Draft):
>   runtime human approval — the doctrine this phase builds the screenless
>   tier of. Amended at this planning (decision 9); Accepted at the close.
> - [ADR 0029](../../decisions/0029-factor-signed-grant-records.md)
>   (Accepted): the grant plane. Two dated amendment notes at this planning
>   (decision 9).
> - [gortyn/phase-3](phase-3-ssh-agent-brokering.md): the brokered agent and
>   the local door this phase prompts at.
> - [gortyn/phase-4](phase-4-mesh-agent-forwarding.md): the requester model,
>   the `proxenos/agent/1` tenant (UNCHANGED here, decision 2), decision 1's
>   five conditions for a pending prompt on the `/1` wire.
> - [gortyn/phase-5](phase-5-sandbox-mesh-ssh.md): the sandbox requester
>   shape; its attribution limit (the requester is the SEAT).
> - [`future/0153`](../../future/0153-a-harness-spends-the-brokered-ssh-agent-unprompted.md)
>   (the demand, and its three open questions, answered in decisions 5 and 8
>   and §Considered alternatives),
>   [`0063`](../../future/0063-yubikey-recovery-signer-track.md) (the
>   trusted-display doctrine),
>   [`0096`](../../future/0096-grant-legibility.md)
>   (denial legibility; decision 6 answers its agent half),
>   [`0119`](../../future/0119-amount-budgets-integer-money-and-the-spent-count-read.md)
>   (the ledger seam stays frozen, decision 3),
>   [`0131`](../../future/0131-the-approval-surface-after-the-first-renewal-shaped-ceremony.md)
>   (fired by this phase's `GrantDiff.swift` edit, decision 11),
>   [`0167`](../../future/0167-security-config-changes-are-not-direction-gated.md)
>   (filed at this planning, decision 6),
  [`0168`](../../future/0168-a-prompt-sandbox-spends-the-seats-shared-allowances.md)
  (filed at the review, H2),
  [`0169`](../../future/0169-a-sandbox-controls-the-rate-of-its-own-audit-rows.md)
  (filed at the review, H3),
  [`0170`](../../future/0170-a-sandboxs-ssh-commands-cannot-be-reviewed-before-they-run.md)
  and
  [`0171`](../../future/0171-a-recipe-cannot-set-up-one-touch-per-push.md)
  (filed at the Codex round, Q14).
> - `.claude/kickoff-gortyn-live-factor-channel.md` stays valid for the full
>   live channel, which follows this phase.

## Thesis

Under grant enforcement, every brokered signature today is either covered
by a standing grant or refused. The local door bypasses the verdict at
`off` and records it advisorily at `audit`; a peer is enforced at every
posture. A record the phone signed with `human_in_loop = true` has
been in the format since gortyn/phase-1 ("so the channel's eventual arrival
[is] pure behavior", `proxenos-mesh-cert/src/grant.rs:454`), and it has never
been minted, because nothing can answer it: `standing_eligibility` skips it
with `PromptUnavailable` (`proxenos-grants/src/verify.rs:443-457`), and the
phone's own copy says the grant "DENIES until one does"
(`GrantDiff.swift:379-385`).

So an operator who wants an agent to push only when they say so has two bad
choices: a standing grant, which a harness spends on its own schedule
(`future/0153`: two unprompted signatures right after `/login`), or no grant.

*Amended 2026-09-29 (the Codex round's Q14; the operator's ruling).* An
allowance approves a SIGNATURE for a key, host and user, made at ssh login
before git says whether it will fetch or push. So "push only when they say
so" holds only when fetches go around the allowance: fetch over HTTPS and
push over ssh (`remote.<name>.pushurl`), or a standing read-only key for
fetch and the write key under the allowance, chosen per host alias.
Otherwise a fresh ssh login for a fetch, pull or background clone to that
host also raises a sheet. An approval covers one ssh LOGIN (R2-Q09): the
setup must also turn off connection sharing for the push host
(`ControlPath none`) and name exactly one identity (`IdentitiesOnly yes`
with one `IdentityFile`), or a push over an already-open connection raises
no sheet. P6-14 documents both
setups, the flagship's arm 9 proves one, 6.5
measures sheets per session with and without it, and `future/0171` has a
recipe write it.

This phase makes the human-in-loop record spendable, at one place: the local
agent door of a sandbox on the Mac the operator sits at.
- **The allowance.** The phone signs a budgeted, human-in-loop `ssh-signing`
  record through the EXISTING file ceremony — no live channel.
- **The ask.** When a sandbox's request is covered only by that record, proxd
  shows a Touch ID sheet naming the sandbox, the destination and the
  allowance.
- **The factor.** A finger on this Mac's sensor unlocks a Secure Enclave key
  that signs proxd's fresh challenge; proxd verifies it. Biometry-only — no
  password fallback, so "human in the loop" is literally a finger.
- **The spend.** Each ask spends one use of the allowance, answered or not.
- **The refusals.** Unanswered, declined, failed or withdrawn asks deny with a
  typed reason, and the agent is TOLD why, in its own ssh error line and in a
  notice file inside the sandbox. *(2026-12-27: told is not learned. In a
  repository without notes, in the scored runs, one of three agents never
  opened the file, and one opened it after a later refusal had replaced the
  decline; in three more runs with a second model no agent opened a notice or
  named an SSH reason:
  [T13zf](../release-readiness/results/T13zf-attended-runs.md), `future/0214`.)*

**What it cannot do is the point** (ADR 0034 decision 3): a touch can only
spend an allowance the phone signed, on its own screen, in advance. It never
approves a destination, key or user no record anticipated.

## Why this phase now (decided 2026-09-28)

- **Demand exists.**
  - The operator is approaching design partners and wants a demo-able
    "human in the loop", even though it is not the whole channel.
  - `future/0153` recorded a harness spending the brokered agent unprompted,
    and names ADR 0034's screenless tier as the human-at-use-time layer.
- **No live channel is needed.** The phone signs the allowance through the
  file ceremony; the touch happens at the seat. Proxenos Root's bounded
  egress (`ios/tools/assert-bounded-egress.sh`) is not revised, and no APNs,
  relay delivery or browser transport is built.
- **The format is ready.** `use_count` (field 9) and `human_in_loop` (field
  10) exist, and the iOS ceremony already REQUIRES `human_in_loop` on every
  grant (`CeremonyRequest.swift:1095-1102`). No grant-format change.
- **Additive by construction.** The full live channel (phone approvals,
  YubiKey-held factor keys) must remain additive; decision 3 and §Additivity
  are the proof on paper, and the Fable review re-checks it.

**Out of scope** (the full live-channel phase): phone notifications and
approvals, APNs or relay delivery, the revision of Proxenos Root's bounded
egress, the browser P2P transport, and any factor for a Linux or Windows seat
(they answer a legible `prompt_unavailable`, decision 2).

## Locked decisions (LOCKED 2026-09-29)

Each was discussed with the operator in prose before any choice was put —
pros and cons, reversibility (is it a one-way door?), and regret risk — and
ruled one at a time. The kickoff's question number is in brackets.

1. **The factor: a Secure Enclave key behind `.biometryCurrentSet` [Q1].**
   - **The ruling.** `proxenos-approval enroll` generates a P-256 key in this
     Mac's Secure Enclave with the access control `.privateKeyUsage` +
     `.biometryCurrentSet`, and no `.or`: no device-passcode fallback and no
     Apple Watch.
   - **What CurrentSet means here.** Adding or removing a fingerprint
     invalidates the key. The next ask fails `approval_failed`, the notice
     says so, and the operator re-enrolls locally. The rows carry the new
     key's fingerprint from then on.
     *Amended 2026-09-29 (6.0, G3, measured):* the key is refused exactly
     while the enrolled set differs from the one it was created under.
     Adding a finger kills it, and removing that finger again revives it.
     Removing a finger of the original set and re-adding the same finger
     enrolls a new template, and the key stays dead. So "a new finger never
     inherits the power" holds as written; "adding or removing invalidates"
     is corrected: a change that is undone needs no re-enroll. Readiness
     sees every such state before the sheet (decision 5).
   - **Why CurrentSet, not `.biometryAny`.** A newly added finger is a new
     person who can approve; it must not silently inherit the power. The cost
     is a re-enroll, which is cheap because this factor is seat-local and
     re-enrollable. The contrast with the phone is deliberate: the phone's
     ROOT key is `[.privateKeyUsage, .userPresence]`, NOT CurrentSet
     (`SecureEnclaveSigner.swift`), because a re-enroll there would brick the
     root.
   - **The YubiKey reading, confirmed with the operator (2026-09-28).** "A
     YubiKey storing the private keys", in the scope's hard constraint, means
     a later YubiKey holding the approval FACTOR's key (ADR 0034's custody
     row), not the SSH signing keys, which stay in the upstream agent
     (Bitwarden) unchanged.
   - **The audit names the mode:** factor kind `macos_secure_enclave`, policy
     `biometry_current_set` (decision 3's fields).
   - **The operator's setup** (corrected in the session; the kickoff's "lid
     open and the screen off" was a misreading): the MacBook's own display
     is off, two external monitors are in use, Touch ID is within reach, and
     the session is UNLOCKED while they work. Where the sheet lands and
     whether it takes focus are spike questions (6.0, G1).
     *Amended 2026-09-29 (6.0, G1, measured):* the sheet opens on the
     display holding the focused window, not the mouse's or the main one,
     and always takes focus. With the lid closed Touch ID is unavailable
     (LocalAuthentication says so before any sheet), so this setup needs
     the lid open with the panel off; a Touch ID keyboard is the untested
     alternative.
   - **Reversibility.** Two-way. The policy is a property of the enrolled key
     and a field on every row. A weaker mode later (`.biometryAny`, a
     password opt-in, the Watch) is an explicit, recorded opt-in that needs
     decision 3's loosening field.
   - **Rejected:**
     - `.biometryAny` (an added finger inherits approval);
     - `.userPresence` or any passcode fallback (typed knowledge is not a
       finger — the scope's biometry-only default);
     - the Watch companion: excluded, not spiked. Whether a Secure Enclave
       SIGNING key accepts the companion flag is unverified
       (`kSecAccessControlCompanion`, macOS 15+, replaced `.watch`), and a
       wrist tap is not a finger at this Mac.

2. **Scope: the Mac's own sandboxes only (option C) [Q2].**
   - **The ruling.** Approval serves only the per-sandbox local agent door on
     the seat holding the enrolled factor: `Requester::SelfSeat`. The host
     door, a forwarding door, is out.
   - **The tenant is UNCHANGED.** On `proxenos/agent/1`:
     - prompt-only keys stay withheld from peers
       (`daemon/src/mesh_agent.rs:40-52`, :1074-1086);
     - a peer's request for one still answers `prompt_unavailable` (the
       named pre-check, :1023-1034);
     - `retains_key` stays standing-only (:628-638);
     - gortyn/phase-4 decision 1(a) and decision 12 stand.
     
     Each is pinned by a test (P6-19).
   - **Why** (the operator chose C over the recommended A). No phase-4
     amendment lands in this phase. At `on`, a Linux seat's local door gets
     a legible `prompt_unavailable` (O6: the refusal must exist to be legible).
     Windows has no agent door (`daemon/src/grants/signing.rs:26-34`); its
     no-factor verifier behavior is testable, but there is no local-door
     refusal to observe. A stays a recorded cheap option (§Deferred).
   - **Reversibility.** Two-way and additive. A needs three phase-4
     amendments (d1(a), d12, and `retains_key`, whose standing-only answer
     would close the approved connection); none is foreclosed here.
   - **Rejected:**
     - **A**, a forwarded sign to a mac-dev-held key, judged at mac-dev. The
       requester is the dialing SEAT, so a touch at mac-dev would approve
       another seat's act — fleet scope, which ADR 0034 decision 6 puts at
       PIN + touch.
     - **B**, a seat holding its own key asking the Mac for a presence
       signature over the mesh: new wire, and the same fleet-scope objection.

3. **Additivity: registration, reasons, fields and semantics [Q3].**
   - **Registration is seat-local.** The factor's public key is registered by
     the enrollment file (decision 4), and every row reporting factor
     engagement says `factor_registration = "seat_enrolled"`. A phone-signed
     registration is a later SECOND source (another value), not a replacement.
     - **Why that is honest here.** At touch-alone, local scope, a compromised
       proxd already holds the upstream agent socket and can sign without any
       touch. A phone-signed public key would add nothing on this seat; it
       matters at fleet scope, where the approving seat is not the enforcing
       one.
   - **Four new reasons, appended and LOCAL-ONLY:**
     - `approval_timeout`: no answer within the bound (including an ask that
       expired before the sheet — queued, at the permit or after readiness —
       with nothing spent before the spend step; a successful finite spend
       stays counted if the deadline passes during it or later);
     - `approval_declined`: the human cancelled the sheet;
     - `approval_failed`: the factor could not be used — the key was
       invalidated, biometry is locked out, the session is locked, or the
       helper is missing, crashed, mismatched or returned a signature that
       does not verify. A fault the helper reports BEFORE the spend spends
       nothing (decision 5's readiness step, review F1). *Amended 2026-09-29
       (6.0, G3):* also a finger that does not match: the sheet closes on
       the 2nd wrong press with LocalAuthentication's retry limit, at the
       Enclave's evaluation, after the spend. Which failure it was is the
       row's `factor_failure` (below);
     - `approval_withdrawn`: the ask ends before proxd reads the helper's
       answer because the CALLER went away (client
       EOF, a cancelled connection) or the SEAT is stopping (daemon shutdown).
       Q03 below orders a simultaneously ready withdrawal and deadline.
       It covers every stage after the ask is classified "needs approval" —
       queued, at readiness, or during the sheet — and `counted` says
       whether a use was
       spent (`false` before a spend, `true` after a successful finite-budget
       spend; an unlimited allowance remains `false`).
       An erring or exhausted spend keeps its own reason ahead of a retained
       withdrawal or deadline (R2-Q03, decision 5).
     - *Amended 2026-09-29 (the design review's O1; the operator's ruling).*
       The lock had three reasons, with a client EOF recorded as
       `approval_timeout` (the wait as the only tell) and a shutdown as
       `approval_failed`. Both would be false on a permanent chain: the
       timeout never elapsed, and the factor was healthy. The fourth reason
       names the actor of the escape as not the human; which actor is the
       connection's own `agent.connection_closed` row, joined by
       `connection_id` (`eof` for the caller, `sandbox_closed` for a stop,
       `daemon/src/agent.rs:248-252`) — a record, not a timing inference —
       and G6's hold-tolerance finding becomes countable on the chain. The
       queued-withdrawal clause closes a gap the review walk found: P6-21
       pinned "cancel before the permit" but no text named its row.
     - *Amended 2026-09-29 (the Codex round's Q03; the operator's ruling).*
       **The helper's answer line is the point of no return.** Before proxd
       reads it, a withdrawal or the deadline wins: one biased `select!`,
       in order withdrawal, deadline, answer, so a touch that lands with a
       disconnect is recorded withdrawn (fail-closed). Once proxd reads the
       answer, it alone decides: `ok` with a signature that verifies is
       `grant.allowed` (a human approved); `ok` with one that does not is
       `approval_failed`; `declined` is `approval_declined`. The check is a
       pure `p256` verify with no await, so nothing races it. A later EOF
       or stop affects delivery only, and the connection's close row says so
       (`eof` or `sandbox_closed`), as for a standing allow today. So
       a NON-ADVISORY `grant.allowed` with `human_in_loop` means a human
       approved, never that a signature was delivered. An advisory allow at
       `audit` is O5's would-have-asked outcome, with no human answer. The
       ask's row is written by the detached verdict task on the door's work
       tracker, and the close row by `serve`'s epilogue, which runs on a
       stop or an EOF (`agent.rs:748-752`);
       a panic that skips the epilogue is the residual every door already
       has.
     
     **Existing reasons, sharpened:**
     - `prompt_unavailable` means "this seat, door, class or sandbox cannot
       prompt": the tenant, axis `deny`, a non-signing class, or no enrolled
       factor.
     - "Allowance exhausted" is the EXISTING `budget_exhausted`, not a new
       reason (ADR 0034's Consequences amended).
     
     **Local-only (calibration).** The forwarding door's relay gate
     (`relayed_reason`, `daemon/src/agent/forward.rs:193-233`) accepts any
     `AGENT_REQUEST_REASONS` member that the door itself does not author. No
     peer can honestly author an approval reason under decision 2, and a
     forged `approval_declined` would read on this seat's chain as a human's
     decision. So a second, scrape-proved exclusion set, beside
     `DOOR_AUTHORED_REASONS` (:185-191), keeps the relay-accepted set at 36
     while the registered set grows from 41 to 45.
   - **No new audit kinds** (60 stays). Both `grant.allowed` and
     `grant.denied` gain:
     - `optional bool human_in_loop`: the deciding candidate was a
       human-in-loop record, so an `audit`-posture "would have asked" row says
       so itself instead of by absence (review F7);
     - `factor_kind`, `factor_policy`, `factor_key_fp` and
       `factor_registration`;
     - `approval_wait_ms`;
     - the EFFECTIVE `approval_timeout_secs`. (*Amended 2026-09-29, O7,
       RULED:* the `optional bool approval_steal_focus` field is dropped with
       the `steal_focus` key, decision 6; it was review F20's.)
     
     `grant.denied` also gains:
     - `grant_id`, the allowance an approval refusal spent. `Deny` names no
       grant today, and ADR 0034 decision 9's "which pre-authorization was
       spent" needs it.
     - `optional bool counted` (calibration): `GrantDeniedPayload` has no
       `counted` (`proto/audit_events.proto:823-835`). A declined ask against
       a finite budget spent a use, and a queued timeout did not; the chain
       must show which. A ledger error leaves it absent (Q01, below).
     - `optional uint32 approval_backoff_secs` (*added 2026-09-29, review H2;
       the operator's ruling*): the per-sandbox
       backoff in force when a queued ask timed out without reaching the
       sheet (decision 5), absent otherwise — so a backed-off ask says so on
       its own row rather than reading as a starved one.
     - `optional bool approved` (*added 2026-09-29, Codex round 2's R2-Q05;
       the operator's ruling*): `true` only on an approved-then-lapsed
       denial — the human approved, and the post-answer check refused (Q04,
       R2-Q02) — and absent on every other row. The factor fields then mean
       only "the factor was engaged" (readiness was reached), never "a human
       approved": a spend that finds the allowance exhausted or errs after
       readiness carries them with no approval. Q04's inference ("a verifier
       reason WITH factor fields means approved") is superseded; a field on
       a payload this phase already extends costs no reason and no relay
       change.
     - `optional string factor_failure` (*added 2026-09-29, the 6.0
       session; the operator's ruling*): WHICH way the factor failed, on
       every `approval_failed` row and absent on every other, before or after
       readiness. Its values are an append-only closed set with one mapping,
       the `path_kind_str` rule (never `{:?}` into a row); the helper's
       `failed <kind>` feeds it. The set G3 measured, its names a hypothesis
       for 6.1: `session_locked`, `biometry_unavailable` (lid closed, no
       sensor), `biometry_not_enrolled`, `biometry_locked_out`,
       `key_invalidated`, `not_matched` (the wrong-finger retry limit), and
       proxd's own `helper_unavailable` (missing, crashed, a wrong version or
       a malformed answer) and `signature_invalid`. **Why** (the operator:
       "an operator *tried* to approve it but couldn't"): a finger that did
       not match is a security signal the operator wants on the chain, and
       `approval_failed` alone would read as "the factor is unavailable".
       The agent's action is the same either way, so the four reasons stay
       as ruled (the relay-accepted set stays 36), and the
       `approval_failed` gloss is reworded to be true of every value
       (§The normative surface). **Rejected:** unchanged (the gloss would
       be false for a wrong finger, and the chain would lose the signal); a
       fifth reason `approval_unmatched` (reopens the ruled reason set, one
       more one-way append, and tells a possibly hostile agent a person was
       present and failed); mapping it to `approval_declined` (a decision
       the operator never made).
     
     The four factor fields are present once proxd has read `ready`, and
     absent before it: a queued exit, a failed spawn or a fault before
     readiness has no factor fields. They are also absent on an advisory
     would-be ask at `audit` (O5). Reading `ready` records engagement, not
     approval; only a valid answer followed by a failing authority check
     sets the denial's `approved = true`.

     **`counted` retains its existing meaning:** a finite budget was spent
     (`proto/audit_events.proto:798-802`), not merely that a sheet was
     admitted. An unlimited record (`use_count` absent) does not call the
     ledger (`verify.rs:672-696`) and records `counted = false`, even after
     an approval or an unanswered ask, including at `audit`. A successful
     finite spend records `true`; a known unspent exit records `false`.
     A ledger error must not be treated as proof that no use was consumed.

     **Recorded spends are derived from the chain** — the `counted` rows
     for that grant id, with Q01's lower-bound qualification below — and NO
     ledger read. The frozen `GrantLedger::try_spend` seam
     (`proxenos-grants/src/ledger.rs:29-57`) is widened once, by
     `future/0119`, not here.
     - *Amended 2026-09-29 (the Codex round's Q01; the operator's ruling).*
       The chain gives RECORDED spends, a lower bound on the uses consumed,
       not an exact balance; the ledger stays the authority. It can only
       undercount: a spend that commits after `SPEND_TIMEOUT` fires reads as
       `ledger_unavailable` (`kernel/src/grant_ledger.rs:29-34`), and a
       best-effort append can lose a row with no marker
       (`audit/src/lib.rs:175-188`). So nothing overspends: the ledger
       decides. (*Amended 2026-09-29, Codex round 2's R2-Q08:* no
       remaining-balance claim follows either — the ledger prunes a counter
       30 days after its record expires, so a REUSED id starts a fresh
       counter while the chain still holds its old spends. Grant ids are
       never reused; the chain states recorded spends, not what remains.) The
       rows
       count per grant ID, not since an install: the ledger counter is keyed
       by id and survives a reinstall. A `ledger_unavailable` denial on the
       approval path carries `grant_id` and leaves `counted` ABSENT, meaning
       "this row makes no claim about a spend" — the only meaning true of
       every `grant.denied` row written before the field existed, and the
       `suppressed` field's precedent on the same payload. It also advances
       the sandbox's H2 streak (decision 5). An exact position needs a
       ledger read or `RETURNING spent`, which is `future/0119`'s.
   - **Semantics, not a field.** `human_in_loop = true` is satisfied ONLY by
     a USER-VERIFIED factor whose approval scope covers the enforcing seat:
     Touch ID at the seat (endpoint scope) now; PIN + touch (fleet scope) and
     the trusted-display phone (any scope, ADR 0034 decision 7) later. *(Review
     F3: the first wording, "at the enforcing seat", read as excluding the
     phone.)*
     - **A weaker factor** (bare touch, a password, the Watch) would need an
       appended LOOSENING field on the record. An older verifier ignores it
       under the fail-open rule for appended tags
       (`proxenos-mesh-cert/src/grant.rs:347-371`), so it stays strict:
       fail-closed.
     - **A tightening** (for example "the phone only") needs a new profile
       (ADR 0029 decision 10), which an older verifier refuses.
     
     So the kickoff's "biometry required" allowance field is not added: the
     fail-closed property holds by construction.
   - **The request and response shape** is seat-internal: domain-labelled, a
     fresh nonce per ask, never persisted, never on a wire (decision 4).
   - **Proven on paper** in §Additivity (a YubiKey PIV factor and the phone
     walked against the seam, reasons, fields and registration); the Fable
     review re-checks it.
   - **Reversibility.** Reasons and fields are append-only once shipped —
     one-way — which is why they are ruled here, before any code.

4. **The mechanics: a spawned Swift helper, `proxenos-approval` [Q4].**
   - **The ruling.** A small Swift CLI that proxd spawns, named by
     `docs/naming.md`'s rule (a component the daemon launches is
     `proxenos-*`).
     *Amended 2026-09-29 (the review session; the operator's ruling): was
     `proxenos-assent`; renamed `proxenos-approval` (decision 11 records
     why).*
     - It uses CryptoKit's `SecureEnclave.P256.Signing.PrivateKey` and
       LocalAuthentication, and has two subcommands:
       - `enroll` creates the key with decision 1's access control and
         writes its `dataRepresentation` blob and public key to the
         enrollment file;
       - `sign` loads the blob, sets the sheet text as the
         `LAContext.localizedReason`, and signs proxd's request bytes. The
         Secure Enclave's evaluation is what shows the sheet. (In two
         phases, P6-1: `ready` before the request.)
     - A strict stdin/stdout line protocol: a version line first, typed
       results from a closed set, one operation per process, no network.
     - proxd verifies with `p256 = "0.13"`, already a workspace dependency,
       in `proxenos-grants` (pure). (Reading note, 2026-11-04: the workspace
       moved to `p256` 0.14 in #807 for RUSTSEC-2026-0387; the verify path is
       unchanged.)
   - **The costs.** No new crate and no new `unsafe`. It does add `swiftc` to
     the macOS build (the Command Line Tools suffice, a hypothesis for 6.0)
     and a second signed binary shipped in three channels (selfhost, the
     proxd bundle — from `ci.yml` on main or `branch-bundles.yml` on a
     branch — and the app DMG).
     
     Shipping details (calibration):
     - The helper ships under proxd's build stamp (selfhost's
       `proxd-<sha>` with `current`/`lkg` links, `tools/selfhost/selfhost:18-20`,
       :819-822), so a rollback never pairs a new proxd with an old helper.
     - proxd finds it by absolute path.
     - A version mismatch in the protocol's first line is `approval_failed`.
     
     *Amended 2026-09-29 (6.0, G1, G2, G8, measured):* the Command Line
     Tools' `swiftc` suffices (G8). The sheet names the helper by its
     executable FILE name ("`<file>` is trying to …", and again in "Touch
     ID to continue with `<file>`"), so the file is named exactly
     `proxenos-approval` in every channel: selfhost's stamp goes on a
     directory or a link, never into the file name (a stamped copy put
     `proxenos-approval-52c52ded` into the sentence the operator reads when
     deciding). The biometric domain-state hash is salted by the code
     identifier, so every channel also signs it `--identifier
     proxenos-approval`. Inside an `.app` the sheet shows the bundle's name
     and icon instead; which name the DMG shows, with the helper inside
     `Proxenos.app`, is unmeasured and 6.1's to record.
   - **Why a helper and not in-process.** `unsafe` is confined to four
     crates, and objc2 bindings to LocalAuthentication would put Objective-C
     calls in the daemon. The helper keeps proxd's process free of both. Prior
     art is `age-plugin-se`: a CryptoKit blob in a file, an un-notarized CLI.
   - **Why a blob and not the keychain.** Apple DTS (forum thread 786171):
     Secure Enclave access through the keychain is data-protection-keychain
     access, which needs an App ID and a provisioning profile, and daemons
     cannot use the Secure Enclave while agents can. A CryptoKit blob needs
     no entitlement. 6.0 confirms this, including that the blob survives a
     rebuild and a re-sign (G2). *Confirmed 2026-09-29 (6.0, G2):* no
     entitlement and no keychain; the blob signed after a rebuild, from
     ad-hoc and Developer ID signings, and from an `.app` with another
     identifier, and was refused on another Mac.
   - **The fallback.** An in-process objc2 bridge only if 6.0 is a no-go (the
     helper cannot present the sheet from the LaunchAgent). It returns to the
     operator as an amendment to the `unsafe` rule, not as a build choice.
   - **Reversibility.** Two-way: the protocol is seat-internal and versioned.
   - **Rejected:** objc2 in-process by default; the keychain; a third-party
     Rust LocalAuthentication crate (none is mature, and each would be a new
     dependency to flag).

5. **Budget semantics: per signature; each ASK spends [Q5].**
   - **The ruling.**
     - One ask covers one signature, and a unit of `use_count` counts ASKS:
       every sheet shown against a finite allowance spends one use, answered
       or not. Unlimited allowances still require an ask but consume no
       counted budget (decision 3).
     - There is one sheet daemon-wide; asks queue FIFO within a sandbox and
       round-robin across sandboxes (below), and the timeout runs from
       ENQUEUE.
     - *Amended 2026-09-29 (the review session's H1; the operator's
       ruling).* The lock had ONE daemon-wide FIFO. A sandbox's door drives
       up to 32 connections (`AGENT_DRIVEN_LIMIT`), one ask each, and a
       queued timeout spends nothing, so one compromised `prompt` sandbox
       could hold ~32 places for free and starve every other sandbox's ask
       past its timeout — the allowance bounds sheets, not the line. Now two
       levels: a per-sandbox FIFO line, and only the head of each sandbox's
       line waits for the daemon-wide permit, so the daemon-wide line holds
       at most one ask per sandbox and its FIFO is round-robin across
       sandboxes. An ask waiting in its sandbox's line is still queued: its
       timeout runs from its own enqueue, and it ends `approval_timeout`,
       `counted = false` — true, with no new reason. (The shape, a
       hypothesis for 6.4b: a one-permit fair semaphore per sandbox taken
       before the daemon-wide one, the timeout wrapping both waits.)
       Rejected: the single line (above); one ask per sandbox with extras
       refused at once — a fifth reason, and an immediate refusal lets a
       loop re-ask at wire speed (H3).
     - *Amended 2026-09-29 (the review session's H2; the operator's
       ruling).* **A per-sandbox backoff.** Every `prompt` sandbox on a seat
       spends the same allowances (the requester is the SEAT), and each ask
       spends, so a compromised sandbox could drain an allowance its
       neighbours rely on — one use per timeout with nobody there (~120 an
       hour at 30 s), one per decline with someone there. So after `k`
       consecutive uses a sandbox spent WITHOUT an approval (a sheet timed
       out or was declined, a post-spend `approval_failed` or
       `approval_withdrawn`; a queued timeout spent nothing and does not
       count), that sandbox's line is closed for `timeout × 2^(k−1)`, capped
       at 16 × the timeout (8 min at the default). An ask waiting in a closed
       line is still queued: past its own timeout it ends `approval_timeout`,
       `counted = false`, with `approval_backoff_secs` recording the backoff
       in force (decision 3) — no sheet, no spend, no new reason. Any
       approval from that sandbox resets it. Per sandbox and in memory: one
       sandbox's backoff never delays another's (H1), and it ends with the
       sandbox. With every sheet lasting the full 30 s timeout, the first
       unattended hour admits 10 sheets, then about 7 an hour. Q10 also
       counts faster exits: immediate non-approvals permit 11 acquisitions
       in the first hour and 7.5 an hour at the cap; pre-readiness faults
       show no sheet and spend nothing. These are per-sandbox schedules,
       not a bound on audit rows. The multiplier, base and cap are internal
       constants, changeable in any release; the field keeps rows written
       under older constants unambiguous. The cost: a legitimate sandbox
       that asked while the operator was away can wait up to one cap for its
       next sheet.
       Rejected: refusing during backoff (a new reason, and a loop re-asks at
       wire speed — H3); a seat-wide backoff (a hostile sandbox would back off
       its neighbours); a decline demoting the sandbox for life (no help when
       nobody is there; a mis-tapped Cancel locks it out). The durable fix —
       allowances scoped finer than the seat — is `future/0168`.
     - *Amended 2026-09-29 (the Codex round's Q01; the operator's ruling).*
       A `ledger_unavailable` at the spend — a use POSSIBLY spent — counts
       toward `k` too. Fail-closed: a failing ledger must not let a sandbox
       loop ask → helper → fault unthrottled. It fires only at the spend;
       every exit before it is known-unspent.
     - *Amended 2026-09-29 (the Codex round's Q02; the operator's ruling).*
       The streak counts ADMITTED asks that end without an approval,
       whatever the budget. An ask is admitted once it passes the spend
       step: a finite use spent (or possibly spent, Q01), or an unlimited
       allowance reaching that step. So an unlimited allowance backs off
       exactly as a finite one does. The events are unchanged (a sheet timed
       out or was declined, a post-admission `approval_failed` or
       `approval_withdrawn`), and a queued timeout still does not count.
       `counted` keeps its finite-spend meaning (decision 3); the streak is
       internal state, not a field. Why: unlimited is the likely common
       choice (Q14), and a backoff that skipped it would protect the less
       common setup only.
     - *Amended 2026-09-29 (the Codex round's Q10; the operator's ruling).*
       **The streak counts every ask that HELD THE PERMIT and ended without
       an approval**: a fault before readiness (the helper missing, the
       session locked), an exhausted allowance, a ledger error (Q01), and
       every admitted non-approval (Q02). Queued timeouts and queued
       withdrawals still do not count: they never held the permit, and
       counting queued timeouts would make the backoff feed itself. Why:
       readiness starts the helper BEFORE the spend reveals an exhausted
       allowance, so a loop on an exhausted allowance or a missing helper
       started one process per ask with nothing spent and no backoff. The
       backoff closes the sandbox's line before the permit, so this bounds
       that loop. What H1 and H2 bound is the SHEETS a sandbox can raise and
       the uses it can spend, not the ROWS it can write: an ask that ends
       while queued (a withdrawal) writes its row at once, at the rate the
       sandbox reconnects — `future/0169`'s general gap, as today's
       `key_not_covered` loop is. The cost: a sandbox that asks while the
       Mac is locked backs off, and after an unlock its next sheet can wait
       out the rest of that backoff.
     - The permit is taken BEFORE the spend, then `verify`'s atomic spend,
       then the sheet. An exhausted allowance denies `budget_exhausted` with
       NO sheet, so the budget bounds sheets.
     - **Readiness before the spend** (review F1, within this ruling's
       intent: every sheet spends, and nothing else should). Between the
       permit and the spend, the helper reports that it CAN ask — its key
       loads and LocalAuthentication can evaluate — or a typed fault. A fault
       there is `approval_failed` with nothing spent, so a locked session or
       a missing helper never drains an allowance without a sheet. A fault
       only the Secure Enclave's own evaluation reveals comes after the spend,
       with the sheet shown or attempted; 6.0 (G3) measures which faults are
       detectable before.
       *Amended 2026-09-29 (6.0, G3, measured):* "its key loads and
       LocalAuthentication can evaluate" is not enough. A locked session
       passes both: `canEvaluatePolicy` returns true and the blob loads,
       then the sign fails at once with no sheet, after the spend. So
       readiness is four checks:
       - the session's own lock state (CoreGraphics' session dictionary);
       - `canEvaluatePolicy`, which catches the lid closed, no enrolled
         finger and a lockout;
       - the enrolled set: the stored domain-state hash, or a sign that may
         not show a sheet, which fails CryptoTokenKit −3 for an invalidated
         key;
       - the blob's load.

       Only a decline, a wrong finger and a state change in the gap after
       readiness reach the evaluation.
     - **The deadline** is checked when the permit is taken and again after
       readiness: expired → `approval_timeout`, nothing spent. A deadline
       that passes DURING a successful finite spend leaves the use spent
       with no sheet (`approval_timeout`, `counted = true`; fail-closed)
       (review F6). Withdrawal during that spend likewise suppresses the
       sheet and keeps the spent use (`approval_withdrawn`, O1); a fault
       after readiness can also prevent a sheet without refunding a spend.
   - **Only asks queue (calibration).** If every sign took the sheet permit
     first, one open sheet would stall every local signature, standing ones
     included.
     - A SelfSeat-only verify entry, sharing `candidates()`, spends standing
       candidates exactly as today. It returns "needs approval" UNSPENT only
       when the remaining coverage is a human-in-loop record.
     - Only then does the request take the permit, and under it the entry
       spends and returns "spent, pending approval".
     - *Amended 2026-09-29 (the Codex round's Q04; the operator's ruling).*
       **Nothing from classification survives the wait.** Under the permit
       the entry runs AFRESH against the live set (`GrantPlane` reads it per
       call, `grant_plane.rs:575-590`), in `verify`'s full order with the
       spend last. A standing record that now covers wins with no sheet;
       nothing covering denies with the verifier's own reason (nothing
       spent, no streak step); a different allowance that now covers is the
       one spent, and its grant id goes into the challenge and the row.
       After the answer and before forwarding, one lock read — no await, so
       Q03's rule holds — re-checks that the spent grant id is still
       installed and unexpired and that the set is not stale. If not, the
       request is denied with the verifier's reason, `counted = true` for a
       finite spend, the factor fields present, and the streak reset (a
       human did approve). This refines Q03: the answer decides what the
       human did; the re-check decides whether the authority still stands.
       The row is unambiguous by construction: only an approval reaches
       that check, so a VERIFIER reason on a `grant.denied` carrying factor
       fields means "approved, then the authority lapsed", while declines,
       timeouts, faults and withdrawals carry their own `approval_*` reason.
     - *Amended 2026-09-29 (Codex round 2's R2-Q01 to R2-Q04; the
       operator's ruling).* Four refinements to the path under the permit:
       - **Classify before the helper (R2-Q01).** Holding the permit, the
         entry first re-classifies against the live set WITHOUT spending.
         Standing coverage now → the sign proceeds, with no helper and no
         sheet; no coverage → the verifier's reason, nothing spent; still
         allowance-only → readiness, then the fresh spend-last call, which
         re-reads the set again, so a change during readiness is honoured
         too. A readiness fault can no longer mask a changed verdict.
       - **The post-answer check is the verifier's full non-spending check
         (R2-Q02)**, not only "installed, unexpired, not stale": membership,
         the set's scope, the subject and seat, the window, and the
         binding's coverage of THIS operation, for the spent record, in the
         live context `GrantPlane` already assembles (its membership set and
         installed set are separate synchronous reads). No await, no other
         grant selected; a failure takes the verifier's reason for it. A
         same-id narrowing or a lost membership during the sheet is
         therefore refused.
       - **A spend's own result is recorded first (R2-Q03).** An `Err` is
         `ledger_unavailable` with `counted` absent; an exhausted allowance
         is `budget_exhausted`. A withdrawal or deadline noticed during the
         spend matters only after a SUCCESSFUL spend (`approval_withdrawn`
         or `approval_timeout`, `counted = true` for a finite spend), so
         `counted` is absent only on `ledger_unavailable`.
       - **Q10 governs every exit under the permit (R2-Q04).** Coverage lost
         under the permit advances the streak — it held the permit and ended
         without an approval — superseding Q04's "no streak step". A fresh
         STANDING allow under the permit neither advances nor resets it: it
         is not a human approval.
     - *Amended 2026-09-29 (Codex round 3's R3-Q01; the operator's
       ruling).* **The classification under the permit is the entry's
       ordinary standing-first pass**, run again: it spends COUNTED standing
       records exactly as today and never the allowance. "Without spending"
       above means "without spending the allowance": no non-spending read
       can admit a counted standing record, whose authority is its spend
       (`verify.rs:656-697`; the ledger seam has no read). An uncounted
       standing record, or a counted one whose spend succeeds, allows — no
       helper, the permit released at once, the streak untouched (R2-Q04).
       A counted standing record that is exhausted or errs FALLS THROUGH, as
       `verify` does, to the next candidate: an allowance that still covers
       goes on to readiness and its own fresh spend (R2-Q03 applies to that
       spend); with nothing covering, the verifier's worst reason, no
       allowance spent, and the streak advances (it held the permit). The
       permit is held throughout; a standing spend is one ledger call,
       bounded by `SPEND_TIMEOUT` (10 s). Standing coverage that appears
       during readiness is caught by the spend-last call's own standing-first
       order: a standing allow there dismisses the helper and the sign
       proceeds.
     - `Verdict` stays unchanged for inference egress, admission and the
       tenant. At `7f86d69b`, four production matches consume it (eight arms):
       `kernel/src/grant_plane.rs:633`, `daemon/src/grants/signing.rs:428`,
       `daemon/src/grants/egress.rs:195` and `daemon/src/ssh.rs:331`.
       Constructors and test assertions are not additional match sites.
   - **Candidate order.** Standing (uncounted, then counted) before any
     human-in-loop record. A standing grant always wins over a sheet.
   - **What this amends.**
     - `verify`'s "ledger last" rule (`verify.rs:596-611`): the spend still
       ends the verdict, but the sheet now follows it, and `verify` is never
       wrapped in a timeout past its ledger await. The approval timeout wraps
       only the wait.
     - ADR 0034 decision 4: "each approval spends" → "each ASK spends".
   - **Why asks and not approvals** (the operator: "I want asks, either
     way"). If only approvals spent, an agent could raise unlimited sheets at
     no cost — a nag attack on the one human. Spending asks makes the
     allowance bound the interruptions as well as the signatures.
   - **Why per signature** (`future/0153`'s granularity question, answered).
     One touch = one signature is legible. "Touch once for N signatures over
     M minutes" would be a counted budget with a time scope, and it meets the
     broker's no-idle-deadline decision (`agent.rs:38-43`). Git over SSH signs
     once per connection, so a push is one touch. *Amended 2026-09-29
     (Codex round 2's R2-Q09):* only on a FRESH connection. An approval
     covers one ssh LOGIN; everything over that connection, and any session
     multiplexed onto it while it stays open (`ControlMaster`), rides it,
     so a sandbox that keeps a connection open can push again without a
     sheet. Per-command approval is `future/0170`'s.
   - **Reversibility.** ONE-WAY for minted records: a record says "N uses",
     and redefining a use later changes what every installed allowance means.
     That is why it was ruled before the first allowance is minted.
   - **Rejected:** approvals spend; a time window.

6. **The timeout, and telling the agent why [Q6].**
   - **The timeout.** `config.toml` `[approval]` key:
     - `timeout_secs` ∈ {15, 30, 60, 90}, default **30**.
     
     FILE-ONLY: no flag, no env. An invalid value refuses startup, naming
     the key and the allowed set, and the effective value is on every
     approval row. *Amended 2026-09-29 (6.0; O7 and O8, RULED by the
     operator):* the set was {15, 30, 60, 120}, and a second key,
     `steal_focus` (default true), is dropped. The prompt is as noisy as
     each platform allows, with no setting to quiet it (O7); 90 s is the
     longest wait a `userauth` login is measured to survive (O8).
     - **The operator's reasoning.** A time-to-touch measurement would not be
       representative. The main case is an UNATTENDED agent that must get a
       clear "no operator" answer so it can wait or try an alternative.
       Phone notifications and a YubiKey are the fast-follow and the intended
       posture. The enumerated set bounds a fat-fingered value.
     - **Who may change it.** Discussed: admin rights, or a touch to change
       it. Resolved to the existing file boundary plus audit. Direction-gated
       security config (loosening needs the phone, tightening does not) is
       filed as `future/0167`.
     - **Rollback (calibration).** `FileConfig` is `deny_unknown_fields`
       (`daemon/src/config.rs:43`). The keys stay optional, and a WRITTEN key
       makes a pre-`0.29.0` proxd refuse to start. That is a runbook line,
       which P6-14 writes (review G10).
     - *Amended 2026-09-29 (6.0, G1, G5, G6, measured):*
       - the machine's share of an approval is about 0.3 s (G5), so even
         15 s leaves the human about 14.7 s (2026-12-27: not when the request
         first waits out the time after a decline, `future/0334`);
       - GitHub, a Linux sshd and a macOS sshd each hold a pending
         `userauth` sign until about 120 s after CONNECT (G6). At the 30 s
         default an unanswered ask therefore ends `approval_timeout`, not
         `approval_withdrawn` (the kickoff's Q4). At the old 120 s option,
         a touch in the timeout's last half-second could lose the login,
         since the server's clock started at connect, before the sign was
         asked for; O8 made 90 s the top value. `sshsig` has no server and
         waits out any bound;
       - the sheet takes focus whatever the helper does (G1), so
         `steal_focus = false` had nothing to switch off.

       The two keys' fate was O7 and O8, both RULED (§Open for the
       review): `steal_focus` dropped, and the set's top value 90.
   - **Legibility** (Q6b; the operator asked for "something better than a
     file", then "precision matters"). The ssh-agent protocol's
     `SSH_AGENT_FAILURE` carries no text, so the agent is told two ways:
     - **The key-comment pointer.** A human-in-loop key's comment in the
       identities answer carries a fixed pointer, and OpenSSH echoes the
       comment in its sign-failure line, so the one line an agent reads names
       the reason's location (text: §The normative surface; exact behaviour
       per guest measured at 6.0, G7). Keys only standing records cover keep
       today's fingerprint comment
       (`ssh-agent-broker/src/identities.rs:193-228`).
       *Amended 2026-09-29 (the review session's O6; the operator's ruling):*
       the pointer is TRUE for the sandbox it is shown to — "human approval
       required" where this sandbox can ask, "not available to this sandbox"
       where it cannot (axis `deny`, or no enrolled factor) — and every such
       key is listed, askable or not (P6-7, P6-22).
       *Amended 2026-09-29 (the Codex round's Q06 and Q13; the operator's
       ruling):* the comment is a claim about the KEY, not one operation —
       "some uses need human approval" where this sandbox can ask, "some
       uses are not available to this sandbox" where it cannot — so it stays
       true for a key with mixed coverage (standing for `sshsig`, an
       allowance for `userauth`) and for an operation nothing covers; the
       notice carries the specific refusal. The comment is decorated only
       at `on`: at `off` and `audit` nothing is refused for approval, and
       the advisory filter keeps today's fingerprint comments. The list runs
       in three tiers (P6-22).
       *Amended 2026-09-29 (Codex round 2's R2-Q11; the operator's
       ruling):* the hint states a POSSIBILITY — "some uses may need human
       approval" / "some uses may not be available to this sandbox" —
       because a standing record can cover every operation an allowance
       does (a fully shadowed allowance), and then no use needs approval.
       Computing binding containment to decide would be new machinery; G7
       still fixes the words.
       *Amended 2026-09-29 (6.0, G7, measured):* both words stand as
       written. In the AVF and the container guest (OpenSSH_10.0p2
       Debian-7+deb13u4) a refused `userauth` prints the whole comment,
       `SHA256:… proxenos: some uses may need human approval; why:
       /run/proxenos/agent-refusal` or its "may not be available" twin,
       verbatim inside `sign_and_send_pubkey: signing failed for ED25519
       "…" from agent: agent refused operation`, in `ssh -T` and in git
       alike. `ssh-keygen -Y sign` prints `Couldn't sign message (signer):
       agent refused operation` with NO comment, in every client measured.
       For commit signing, the notice file is the agent's only channel.
     - **The notice file** `/run/proxenos/agent-refusal`:
       - it holds the door's LATEST refusal of ANY reason as one line
         *(superseded 2026-12-27, `future/0214`: one line per key and reason,
         the newest first)*;
       - every field is a registered string or a fixed per-reason gloss;
       - it is per sandbox, coalesced, and written tmp + rename, never
         following a link.
   - **The attack-surface check** (the operator asked).
     - **No new inbound surface.** The daemon or entrypoint writes the file
       and the guest reads it.
     - **The container tier** makes it guest-unwritable.
     - **In a VM** every guest process is root and the VM is the boundary
       (`agent-entrypoint/src/linux.rs:2382-2386`), so a forged notice
       misleads only its forger.
     - **The presence disclosure** ("the human did not answer") is already
       inferable from timing.
   - **Delivery.**
     - **Container:** the read-only control-dir bind (`<state_dir>/sandbox-sockets/<id>`
       at `/run/proxenos`, `sandbox/src/backend/native_linux.rs:425-435`).
     - **VM tiers: a new `SandboxControlFrame` tag 18 (calibration, settled).**
       Tag 17 (`SshClientFiles`) cannot carry it:
       - tag 17 is one-shot — planned at create, sent once, then removed
         (`sandbox/src/backend/control_host.rs:113-118`, :274-299);
       - a field appended to it would be unsafe, because an entrypoint older
         than this phase writes a missing field as an EMPTY file
         (`proto/sandbox_control.proto:226-227`), wiping `ssh_config`'s
         ProxyCommand.
       
       An old entrypoint logs an unknown tag 18 and carries on
       (`linux.rs:1057-1059`). AVF and Firecracker guest images are rebuilt.
     - **HCS:** no agent door, so nothing to deliver.
   - **Reversibility.** The notice is versioned by its first token
     (`proxenos-agent-refusal/1`). The comment text is a UI string (two-way).
     The config keys are append-only once shipped, since removing a key
     breaks existing files.
   - **Rejected:**
     - a spike-measured constant (the operator: not representative);
     - an unbounded wait (ADR 0034 decision 8);
     - app-writable keys (the app's config write surface stays the two
       enumerated keys);
     - a notice file alone (agents do not look);
     - stderr (there is no channel);
     - an agent-protocol extension (no stock client reads one).

7. **Classes and posture [Q7].**
   - **Classes.** `ssh-signing` only, both kinds: `userauth` and `sshsig`
     (commit signing). Admission and inference egress keep
     `prompt_unavailable`. A touch never approves a new domain: that is
     decision 3's pitch point, and the design-partner ask it refuses.
     *Amended 2026-09-29 (the Codex round's Q14):* a `userauth` allowance
     sees a key, a user and a host key, never what runs after login — not
     fetch versus push (the thesis), and not a command (`future/0170`).
   - **Posture.**
     - `off`: unchanged (unevaluated).
     - `audit`: NO sheet. The sign proceeds with an advisory "would have
       asked" row (O5), and the app shows a cue.
     - `on`: the held capability's axis decides (Q05 below).
   - **The axis.** Tag 28 (`agent_brokering`) gains `approval: deny | prompt`:
     - recipe-declared (recipe field 27, `proto/recipes.proto:123-129` —
       calibration);
     - ABSENT = `deny`, and `deny < prompt`;
     - `recipe_launch` pre-issues exactly the recipe's value, and the door
       reads it per request (O2).
     - *Amended 2026-09-29 (the Codex round's Q05; the operator's ruling).*
       **The capability is the gate, however it was issued.** The owner's
       raw create accepts a supplied tag-28 capability once value-checked
       (`kernel/src/sandbox_create.rs:641-659`) while clearing recipe
       provenance (`kernel/src/dispatch/sandbox.rs:118-120`), so a sandbox
       with no recipe can hold `prompt` and ask. That is by design: a recipe
       is the owner's convenient way to issue the capability, not a stronger
       authority, and the planned per-sandbox quotas are issued at the Mac
       too (`future/0168`). The phone's claim says "the owner allowed", and
       the sheet says "no recipe" for such a sandbox (P6-24).
   - **Why in place at tag 28** (the tag-6 precedent, contrasted). Tag 6 →
     26 took a new tag because the legacy unit grant meant MAXIMAL
     (invariants.md §Capabilities). Here the legacy unit means the BOTTOM,
     presence-only with no prompting — exactly `deny`. So in place:
     - an old blob decodes to `deny`;
     - an old decoder reads a `prompt` blob as presence-only and never
       prompts;
     - every re-encode by an old daemon narrows.
     
     `UnitGrant` is shared by eleven other live variants and tag 6
     (decode-only), so tag 28 gets its own message rather than a field on
     `UnitGrant` (count corrected by review F15).
   - **The operator's three-mode model**, per capability:
     - "blocked, and it says so" = axis `deny` → `prompt_unavailable` + the
       notice (how the refusal reaches the agent at all: O6);
     - "prompt me; I may not be around" = axis `prompt` → the sheet, and
       `approval_timeout` if nobody comes;
     - "auto-approve and log, with a UI nag" = posture `audit`.
     
     A per-recipe `auto` value is deferred to egress elevation (the
     operator's example was domains).
   - **Why a per-sandbox capability and not a grant field.** The requester
     is the SEAT (phase-5's attribution limit, `future/0166`), so a grant
     cannot name a sandbox. The recipe declares the capability at launch;
     raw creation may supply it too (Q05).
   - **Phase-4's peer rule, re-read** (Q7's last bullet). A PEER requester
     is enforced at every posture (phase-4 decision 4). That is unchanged: the
     tenant never prompts (decision 2).
   - **Reversibility.** The axis is append-only: `auto` appends and extends
     the order.
   - **Rejected:**
     - the egress class (decision 3);
     - admission (the target's decision, not the asker's);
     - `audit` showing the sheet (the three-mode model);
     - a per-grant axis (the seat, again).

8. **The approval surface: context on the Mac, reviewed copy on the phone
   [Q8].**
   - **The sheet is CONTEXT, never diff-shaped.** It shows:
     - the sandbox label and recipe;
     - the destination and user (userauth), or the namespace (sshsig);
     - a short key fingerprint and the allowance id;
     - "this ask uses one use" (*amended 2026-10-05, the operator's wording
       ruling X1:* for a FINITE allowance; an unlimited one consumes no
       counted budget (decision 5), so its sheet reads `this ask draws on
       unlimited allowance "<id>"` instead, the allowance still last and
       never cut — P6-24).
     
     Only operator-side names appear (guest-chosen strings: O3). The text is
     drafted in §The normative surface, and the operator re-voices the words.
     A sheet that looked like a reviewed diff would be ADR 0034's named error.
     *Amended 2026-09-29 (the review session's O3; the operator's ruling):*
     "operator-side" describes where a name comes from, not who chose it —
     the recipe name (and the `recipe:<name>` label) is checked only for
     being non-empty, and an agent holding recipe registration could choose
     it. So EVERY string on the sheet passes one rendering rule, whatever
     its source; a string that fails renders as its record's short
     unforgeable id (P6-24).
   - **The phone is a RULED edit of `GrantDiff.swift`**, a SIGNING_FILES
     member (`ios/tools/assert-bounded-egress.sh` holds nine byte-unchanged
     against the merge base):
     - the human-in-loop row's copy: the claims are fixed here, the words are
       the operator's;
     - decision 11's REISSUED row and fingerprint chunks;
     - the factor marker.
     
     The script's FAIL output goes in the commit body, and the rebuilt app
     must be on the phone BEFORE the first human-in-loop ceremony. Otherwise
     the operator would sign a record whose rendered meaning ("DENIES until
     one does") is false.
   - **The factor-kind tripwire** (Q8a; the operator: "is there anything we
     can do to make sure that the '(e.g. Touch ID)' is tagged to be expanded
     once we add other approval options?"). An append-only Rust set of factor
     kinds, plus a `// FACTOR-COPY-REVIEWED: <kind>` marker per kind in
     `GrantDiff.swift`, scraped by a Rust gate test. A new kind fails the
     gate until the phone's copy names it.
   - **Reversibility.** The copy is two-way per app build, but a ceremony
     signed under it is permanent history, so it must be right before the
     first human-in-loop record.

9. **ADR 0034 is amended now and Accepted at the close [Q9].**
   - **ADR 0034 (Draft)** is amended at this planning:
     - it names the Mac's Secure Enclave + Touch ID as a SCREENLESS factor;
     - biometry-only is user-verified at endpoint scope (decision 6);
     - "each ASK spends" (decision 4);
     - recorded spends are chain-derived, a lower bound (decision 9; Q01);
     - `audit` = no sheet (decision 10);
     - "allowance exhausted" = `budget_exhausted`, plus the four local-only
       reasons (the fourth by review ruling O1);
     - "57" → 60, plus the field appends;
     - rows for the enrollment blob and the notice file;
     - acceptance "a YubiKey touch" → "a user-verified touch".
     
     It flips to **Accepted at the phase close, on the recorded flagship**
     (the house pattern), not at planning. Item 7's "no new IPC oneof tags"
     holds: the axis is a capabilities.proto field, and the notice is a
     sandbox_control frame.
   - **ADR 0029 (Accepted)** gets two dated amendment notes now:
     - **decision 6:** a prompt-marked record is ALSO spendable at runtime by
       a user-verified factor whose approval scope covers the enforcing seat
       (review G4); mint-on-demand
       stays the live channel's;
     - **the rejected "interim desktop-approval prompt channel"**, answered:
       one verdict (the same `verify`, the same record), no second authority
       object, and the weaker factor bounded to consumption (ADR 0034
       decision 3).
   - **Reversibility.** The ADR text is two-way until Accepted.

10. **Evidence: a text flagship, and a separate demo video [Q10].**
    - **The flagship** runs at `on` on mac-dev (AVF). It covers ADR 0034's
      items 1–6, plus `approval_declined` and an axis-`deny` refusal, each
      with the notice read inside the guest. Item 6 (the tampered prompt) is
      splices plus the live negative. The records are `M6.5.jsonl` and
      `M6.5-real-fleet.md`.
    - **The demo video** is a separate, NON-evidence recording on the same
      build. Its hash is noted in the record; the video is not a record.
    - **Why.** Evidence is text the next session can diff and re-check. A
      video is for design partners.

11. **Allowance authoring: an easy N uses or unlimited [Q11, raised by the
    operator].**
    - **The ask** (the operator): "an easy way to grant a particular number
      of uses or set something to unlimited for an approved capability."
    - **Four actions**, documented, with composer sugar and a phone rendering:
      - **new N-use:** `mesh-root allowance new … --uses N`;
      - **new unlimited:** `mesh-root allowance new … --unlimited`. Every use
        still needs a touch, but no budget caps the asks. What remains is
        one sheet at a time, the timeout, H2's per-sandbox backoff on
        unanswered asks (*amended 2026-09-29, the Codex round's Q02: H2
        covers unlimited asks too*), the axis, omission at the next
        ceremony, and the `ssh-signing` class's 90-day ceiling. The phone
        says so: "Unbounded — asks are not capped" (the claim; the words the
        operator's) (review F4);
      - **reissue** (*amended 2026-09-29, the Codex round's step-back; the
        operator's ruling — was `replenish`, which generated
        `<base>-<k+1>`*): `mesh-root allowance reissue <old-id> --id
        <new-id>` omits `<old-id>` and adds `<new-id>`, the record otherwise
        byte-identical but for the window and the budget. The OPERATOR names
        the new id; the composer never invents one (Q08). It refuses an id
        already in the installed set, and any change but the id, the window
        and the budget;
      - **convert to standing:** omit the allowance and add a standing record.
        That is an ordinary phone ceremony (a widening: no human per use),
        never a touch.
    - *Amended 2026-09-29 (the Codex round's step-back; the operator's
      ruling).* **Unlimited is the documented default.** The expected setup
      is an unlimited allowance for the seat, with lower limits for some
      sandboxes later, as local quotas the owner raises at the Mac without
      the phone (`future/0168`). `--uses N` is a seat-wide cap for special
      cases. The composer keeps both flags explicit (no silent default);
      the docs lead with `--unlimited`. This phase has no local top-up:
      raising or renewing a cap is a phone ceremony (a reissue).
    - **The phone** pairs a revoked record with an added one only when the
      record payloads differ in nothing but id, window and budget, as ONE
      **REISSUED** row (old → new id, window, budget). Class, format,
      seat, subject, binding bytes and `human_in_loop` must match. That mark
      is on the RECORD, not in the binding (`mesh-cert/src/grant.rs:449-454`),
      so conversion to standing remains REVOKED + ADDED. *Amended 2026-09-29
      (the Codex round's Q09; the operator's ruling):* only UNIQUE one-to-one
      matches pair. If a revoked record matches more than one added record,
      or an added record more than one revoked, every record in that group
      renders unpaired, so a pairing never makes a change read as no change.
      The phone computes pairs from the signed records alone, never from the
      composer's `reissue` mapping. It renders
      fingerprints in fixed-width chunks. These are two of `future/0131`'s
      remedies, fired by this phase's `GrantDiff.swift` edit (its trigger);
      its membership items stay open. 0131 called the pair RENEWED; the
      planning named it REPLENISHED (a new record, not a renewal — review
      F18). *Amended 2026-09-29 (the step-back ruling):* renamed
      **REISSUED** — shorter, and true whether the window, the budget or
      both changed. The rule is general: it pairs STANDING records too, so
      the fleet's periodic renewals render as one card each (0131's
      remedy). P6-27's note in 0131 records the rename.
    - **The names,** workshopped with the operator:
      - `allowance`: ADR 0034's word;
      - `--unlimited`;
      - `reissue` / REISSUED (renamed 2026-09-29 from `replenish` /
        REPLENISHED);
      - `proxenos-approval`.
      
      The rule: Greek or Latin flavour only on a tool or brand surface, and
      plain words for any security meaning or anything that widens authority
      (`--unlimited`, REISSUED).
    - *Amended 2026-09-29 (the review session; the operator's ruling).* The
      helper was `proxenos-assent`. Renamed `proxenos-approval`, for two
      reasons:
      - every other surface of the phase says "approval": the reasons, the
        `[approval]` table, `<state_dir>/approval/factors/` and the tag-28
        axis;
      - macOS prefixes the sheet with "`<name>` is trying to …", so if the
        name is the binary's (G1), it is read at the moment of decision. That
        makes it a security surface, and the rule above gives a security
        surface plain words.
      
      A noun, like every launched component (`proxenos-agent-entrypoint`,
      `proxenos-hcs-helper`). `proxenos-approve` was rejected: a verb naming
      an outcome the helper never produces — the touch plus proxd's verify
      approve — which reads as "run this to approve".
    - **Rejected:**
      - "renew": the record is new, not extended — the runbook's "a renewal
        is a widening";
      - hand-edited `grants.json` alone (the operator's ask was "easy");
      - a touch converting an allowance to standing (a widening needs the
        phone).

## The normative surface

**Reused unchanged:**
- **The grant format.** `GrantRecordPayload` fields 1–10, with `use_count`
  (9, `optional u32`, absent = unbounded) and `human_in_loop` (10); the
  `ssh-signing` v1 binding (`proxenos-grants/src/binding.rs:127-182`). No
  format change, no new profile.
- **The ledger seam.** `GrantLedger::try_spend(grant_id, limit, now,
  expires) -> Result<bool>`, one method, no read (`ledger.rs:29-57`); the
  SQLite counter and its 10 s `SPEND_TIMEOUT`
  (`kernel/src/grant_ledger.rs:29-34`).
- **`Verdict` and every non-local caller.** Admission (`daemon/src/ssh.rs:243`),
  inference egress (`daemon/src/grants/egress.rs:109`) and the tenant keep
  `verify` as it is; `standing_eligibility` keeps skipping a prompt-marked
  record with `PromptUnavailable` for them.
- **The tenant** (decision 2), the host door, the upstream agent and the SSH
  keys it holds.
- **Surfaces:** no IPC tag, no audit kind (60), no capability variant, no
  grant class, no ceremony schema change.

**Changes, by area** (anchors at `7f86d69b`; re-verify at build):

| Area | What changes | Milestone |
|---|---|---|
| `proxenos-grants` | The SelfSeat approval entry beside `verify` (shares `candidates()`; standing-first; "needs approval" unspent; "spent, pending" under the permit); the four `DenyReason`s + `as_str` + specificity; the approval request encoding + `p256` verify (pure) | 6.4a; 6.1 (encoding, verify) |
| `proxenos-kernel` | The SelfSeat entry exposed through `GrantPlane`, preserving its ownership of `VerifyCtx` and the effective staleness ceiling (P6-15) | 6.4a |
| `proxenos-daemon` | The count-asks orchestration in `grants/signing.rs`; the door's per-request axis read, coverage and refusal hook (`agent.rs`); the helper runner; the enrollment read; the `[approval]` config keys; the notice sink, threaded through `AgentConnectionSink::open` (`AgentBroker` has an upstream path and pin store, but no sandbox control-dir path or recipe/sandbox registry, `agent.rs:86-101`) | 6.1, 6.2, 6.4b (orchestration), 6.4c (the door) |
| `proxenos-audit` + `proto/audit_events.proto` | The four reasons in `GRANT_DENIAL_REASONS` and `AGENT_REQUEST_REASONS`; the local-only relay exclusion; the appended fields on `GrantAllowedPayload` / `GrantDeniedPayload` | 6.4a |
| `proxenos-capabilities` + `proto/capabilities.proto` | Tag 28's own message with the `approval` axis; its `Attenuable` order (`deny < prompt`) | 6.4a |
| `proxenos-recipes` + `proto/recipes.proto` | Field 27 (the recipe's axis); the refusals; the old-descriptor hash pin (`recipes/src/codec.rs:434-462`); `recipe_launch`'s pre-issue | 6.4a |
| `proxenos-ssh-agent-broker` | `Coverage` carries prompt keys and their pointer comment; the REASONS lists | 6.2 (pointer), 6.4c (wired) |
| `proxenos-sandbox` + `proto/sandbox_control.proto` | Tag 18 through a per-sandbox latest-value slot beside the 64-frame FIFO it would otherwise share with exec/PTY (`sandbox/src/backend/control_channel.rs:108`), drained by the owner task (Q07); the container tier's control-dir write | 6.2 |
| `proxenos-agent-entrypoint` | The tag-18 handler; ONE hardened writer (`O_EXCL \| O_NOFOLLOW`, random temp names) shared with tag 17's (today `.{name}.{pid}` + `fs::write`, `linux.rs:1063-1094`) | 6.2 |
| `proxenos-approval` (Swift; new, location picked at 6.1) | `enroll`, `sign`, the line protocol | 6.0 → 6.1 |
| Build + ship | swiftc in the macOS PR lane (`ci.yml`'s bundle job runs on main only, `:1056`); the macOS job of `.github/workflows/branch-bundles.yml` (the dispatched lane that builds a branch's bundle: its `--binary` list at :253-254 and a swiftc step — review G1); the licence job's Swift scope (`:1410`, `ios/` only today); `scripts/codesign-proxd-macos.sh` signs both binaries; selfhost's bundle install extracts, stamps and signs the helper beside proxd (today it takes `proxd` + `proxenos-test-client` only and signs one stamped binary, `tools/selfhost/selfhost:750-754`, :900); the DMG; `README.md` "Building from source" gains swiftc on macOS | 6.1 |
| iOS (`GrantDiff.swift`) | The human-in-loop copy, REISSUED, fingerprint chunks, the factor marker (a RULED edit) | 6.3 |
| Composer (`spikes/iroh-mesh/src/bin/mesh_root.rs`) | `allowance new \| reissue` | 6.3 |
| App (`app/src/lib/panes/GrantsPane.svelte:218`, :426) | The `audit`-posture cue and copy | 6.3 |

**The approval flow** (the local door, posture `on`, axis `prompt`, a factor
enrolled):

1. A sign request arrives on a sandbox's local agent door; the tag-28 check
   runs per request as today (`agent.rs:328-342`), and the door reads the
   held axis (O2). The identities answer listed keys in three tiers (P6-22,
   Q13): keys only standing records cover, then mixed keys, then keys only
   allowances cover — a PREFERENCE that makes a stock client likely to try a
   key needing no sheet first. The guarantee is per request: for the key and
   operation actually requested, standing candidates are tried before any
   allowance (step 2).
2. The SelfSeat entry walks the candidates: standing uncounted, then standing
   counted (spending as today). If one covers, the sign proceeds exactly as
   today — **no queue, no sheet**.
3. If only a human-in-loop record covers it: the ask ENQUEUES in its
   sandbox's line, and the head of that line waits for the one daemon-wide
   sheet permit (FIFO within a sandbox, round-robin across sandboxes — H1)
   once the sandbox's backoff, if any, has passed (H2). Its timeout starts
   now. A timeout while queued denies `approval_timeout`,
   `counted = false`; a caller that goes away while queued, or a shutdown,
   denies `approval_withdrawn`, `counted = false` (O1).
4. **Readiness** (review F1). On acquiring the permit, proxd checks
   withdrawal, then the deadline (decision 3, Q03); either ends the ask
   unspent. It then re-runs the entry's standing-first pass against the live
   set (R2-Q01, R3-Q01): it spends counted standing records as today and
   never the allowance. A standing allow → the sign proceeds with no helper;
   an exhausted or erring counted standing record falls through; no
   coverage → the verifier's reason, the allowance unspent. Only a request
   an allowance still covers goes on. proxd spawns `proxenos-approval sign`,
   which answers
   `ready` once its key loads and LocalAuthentication can evaluate, or a
   typed fault → `approval_failed`, nothing spent. After `ready`, it checks
   withdrawal and the deadline again (review G5, O1): either ends the ask
   unspent, before the fresh spend-last call.
5. The entry runs afresh against the live set (Q04), standing-first again
   (R3-Q01). A standing allow dismisses the ready helper, releases the
   permit and sandbox line, and proceeds with its actual standing spend
   bit and unchanged streak; no approval request follows. A counted
   standing candidate that exhausts or errs still falls through. If an
   allowance authorizes instead, this call spends it atomically when finite;
   an unlimited allowance needs no ledger call. A change during readiness
   is honoured, since this call re-reads the set. Exhausted →
   `budget_exhausted`, no sheet. A ledger error → `ledger_unavailable` with
   `grant_id` and no `counted`, no sheet,
   and the sandbox's H2 streak advances (Q01). The spend's own result is
   recorded first: a withdrawal or deadline noticed during an erring or
   exhausted spend leaves that result's reason (R2-Q03). A deadline that
   passed during a successful finite spend →
   `approval_timeout`, `counted = true`, no sheet (review F6). Withdrawal
   during that spend leaves the use spent too, with no sheet (O1).
6. proxd writes the request (a domain label, the `ssh-sign` operation kind,
   a fresh 32-byte nonce, a digest of the complete sign request including
   its flags, the grant id and the sandbox id — P6-2; the exact encoding is
   6.1's) and the sheet text (from daemon-side records) to the helper.
7. The sheet shows. A touch → the Secure Enclave signs → proxd verifies
   against the enrolled key → the sign proceeds. Cancel →
   `approval_declined`. The helper's answer line is the point of no return
   (decision 3, Q03): before it a withdrawal or the deadline wins; after it
   the answer decides, and a later EOF affects only delivery. An approval is
   forwarded only if the spent record still passes the verifier's full
   non-spending check for this operation in the live context (Q04,
   R2-Q02; synchronous, no await); otherwise the verifier's reason, marked
   approved (decision 3). The deadline → the helper is killed, the sheet
   dismissed → `approval_timeout`. A fault the evaluation reveals →
   `approval_failed`. After a successful finite spend, each outcome has
   `counted = true`; an unlimited allowance has `counted = false` throughout.
8. **The caller vanishes or the daemon shuts down** (calibration): a
   drop-guard token reaches the detached verdict task (`signing.rs:338-371`);
   client EOF is watched from classification through both queues, backoff,
   readiness and the sheet (`SignPending` borrows `&mut Connection`,
   `connection.rs:517-535`; pipelined bytes go to a side buffer); shutdown
   watches `AgentBroker.shutdown` over those waits. Before proxd reads the
   helper's answer, withdrawal dismisses the sheet and writes the ask's row
   as `approval_withdrawn`, with decision 3's spend accounting (O1), except
   that an erring or exhausted spend keeps its own reason (R2-Q03). After
   the answer, Q03/Q04 decide the row; a later EOF or stop affects delivery
   only and never rewrites an approval as withdrawn. *Amended
   2026-09-29 (the Codex round's Q11; the operator's ruling — was "well
   inside launchd's default ExitTimeOut", unmeasured):* on SIGTERM the
   sheet is dismissed and every ask's row is written by the drain before
   the store closes (`agent_work.wait()` is unbounded, `main.rs:2140-2144`);
   the drain is ALL outstanding durable work, not one ask: every ask's row
   (up to 32 driven connections per sandbox, `sandbox/src/agent.rs:30`),
   the close rows and any standing verdicts in flight, all through one
   serialized audit writer (`audit/src/sqlite.rs:38-44`), and a
   verification may await more than one counted candidate. No worst case
   is derived from the one sheet permit (*amended 2026-09-29, Codex round
   2's R2-Q07*; the first amendment said "one spend plus one append"). The
   plist sets no `ExitTimeOut` (`app/src-tauri/src/launchd.rs:70-90`), and
   launchd's default is "system-defined" (`launchd.plist(5)`), so 6.4b
   MEASURES the drain under a saturated workload on mac-dev (P6-21). An
   explicit `ExitTimeOut` goes into the
   app and selfhost plists only if that measurement comes near the default.
   *As built (2026-10-07, the gortyn/6.5 close): the default was MEASURED at
   5 s (`launchctl print` reports `exit timeout = 5`; a TERM-ignoring agent
   unloaded 5.044 s after a bootout, 12.051 s under `ExitTimeOut` 12), and the
   live drain took 30.055 s when an exec frame was in flight (M6.5's trial 2,
   the drain's own 30 s cap). Both plists now set `ExitTimeOut` 50, 1.5 ×
   30.055 s rounded up to 5 s (`results/M6.5-real-fleet.md`). A bootout that
   names the plist waits out the grace before it returns, so the app's and
   selfhost's re-bootstrap needs no wait; a live test pins that.*
   A SIGKILL before the drain ends loses the row, never the ledger's
   fail-closed spend; Q01's recorded-spends lower bound covers it.
   Cancellation bounds the cancellable waits, never `try_spend`, which is
   not cancellation-safe (`verify.rs:607-611`).
   Withdrawal observed during a spend is retained while that spend finishes;
   a successful spend is still counted, and no sheet is then raised; an
   erring or exhausted spend keeps its own reason (R2-Q03).
9. The row (`grant.allowed` or `grant.denied`) carries decision 3's fields;
   on any refusal the notice is written (the container's control dir) or
   set in the latest-value slot (the VM tiers) BEFORE the refusal is
   answered (Q07).

**Drafted texts.** The claims are fixed here; the words are the operator's to
re-voice before 6.3 and 6.4c land.

- **The sheet.** macOS prefixes "`<name>` is trying to …" (the name — a bare
  binary's or an `.app` wrapper's — is 6.0's G1). The reason string:

  > sign in to github.com as "git" for sandbox "demo-agent" (recipe
  > claude-code) with key SHA256:9fT2…Qk — one signature; this ask uses one
  > use of allowance "github-push-mac-dev"

  Button line: "Touch ID to allow this." with [Cancel]. Variants:
  - `sign a git commit or tag (namespace "git") for sandbox … with key … — …`
    (amended 2026-10-05, below);
  - `sign in to a host with key SHA256:… …` (no known name for the host key);
  - `sign in to seat 8c1f…e2 as "dustin" …` (a `.mesh` seat).

  The destination name comes from the operator's trust store by host key,
  never from the guest; the user and namespace follow O3, and every string
  on the sheet passes O3's one rendering rule.

  *Amended 2026-09-29 (6.0, G1, measured; the draft above lost its final
  "." accordingly):*
  - The sheet reads "`<file>` is trying to `<reason>`." with macOS's own
    period appended, so the reason ends without one.
  - Its second line is macOS's own too: "Touch ID to continue with
    `<file>`.", above [Cancel]. The button line above is not ours to set.
  - The reason shows at most 512 characters, cut mid-word with no marker,
    so the length cap (P6-24) keeps the whole text under 512. Each string
    is capped so that the allowance and "this ask uses one use" (since
    2026-10-05 a finite allowance's; an unlimited one's sheet "draws on"
    it, X1, below) can never be the part cut; the draft is about 175.

  *Amended 2026-09-30 (the code-complete security review's S3 and S14; the
  operator's approval):* a SHOWN recipe name carries its stored content-hash
  prefix, so the draft reads `… for sandbox "demo-agent" (recipe claude-code
  #3f9a1c2d4e5f…) with key …` (+15 characters; the longest text stays within
  511). O3's rule admits ASCII look-alikes, case variants and reused names;
  the prefix is the part of the text an agent that registers recipes does not
  choose, and a recipe named `unknown` no longer reads as the `recipe unknown`
  fallback. The words stay the operator's to re-voice with call D's four (the
  6.5 kickoff).

  *Amended 2026-10-05 (the operator's wording rulings X1 and W2; call D
  settled, P6-24):* the draft above stands for a FINITE allowance. An
  UNLIMITED allowance consumes no counted budget (decision 5), so its sheet
  ends `… — one signature; this ask draws on unlimited allowance
  "github-push-mac-dev"`, the allowance still last and never cut. The `git`
  variant reads `sign a git commit or tag (namespace "git") …` (amended in
  place above): the namespace signs tags too. Every other phrasing stands as
  built.
- **The agent's failure line** (OpenSSH echoes the key comment; G7 confirms
  per guest):

  ```
  sign_and_send_pubkey: signing failed for ED25519 "SHA256:9fT2…Qk proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal" from agent: agent refused operation
  ```

  For a sandbox that cannot ask (O6), the comment reads `proxenos: some uses
  may not be available to this sandbox; why: /run/proxenos/agent-refusal` (the
  key-level wording is Q06's; G7 fixes the final texts).
  *Confirmed 2026-09-29 (6.0, G7):* both lines print verbatim in the AVF and
  the container guest (`M6.0-g7-*.txt`); these are the final texts. `ssh-keygen
  -Y sign` prints no comment (decision 6).

- **The notice** (one line, every field registered or fixed):

  ```
  proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=approval_timeout key=SHA256:9fT2…Qk timeout_secs=30 meaning="the operator did not approve within the timeout; ask your user before retrying"
  ```

  Glosses (every registered agent reason gets one; a completeness test holds
  it to the set):
  - `approval_timeout` → "the operator did not approve within the timeout;
    ask your user before retrying" (*amended 2026-10-05, the operator's
    wording ruling:* was "no operator approved within the timeout; retry
    later or ask your user");
  - `approval_declined` → "the operator declined this request; do not retry
    without asking your user" (*amended 2026-10-05:* was "… do not retry
    without asking"; *superseded 2026-12-27, `future/0214`:* now "… do not
    retry it or use this key for the same destination again, in any command,
    without asking your user");
  - `approval_failed` → "the approval factor did not approve this request;
    tell your user" (*amended 2026-09-29, the 6.0 session's ruling:* was
    "the approval factor is unavailable on this seat", false for a finger
    that did not match; the row's `factor_failure` says which, decision 3);
  - `approval_withdrawn` → "withdrawn before an answer: the client
    disconnected or this seat is stopping; a retry asks again (and spends
    another use of a finite allowance)" (O1; a gloss must not invite a blind
    retry loop, since each ask spends; *amended 2026-10-05, X1:* was "… a
    retry asks again and spends another use", untrue of an unlimited
    allowance);
  - `prompt_unavailable` → "this sandbox may not ask for approval; the
    request is outside what was pre-approved";
  - `budget_exhausted` → "the grant covering this request has no uses left;
    do not retry until it is reissued; ask your user" (*amended 2026-10-05:*
    the operator's words, where the draft left them to the operator; true of
    a counted standing grant as well as an allowance).

  *Amended 2026-10-05 (the operator's wording rulings X2, X3, W3 and W4):*
  the operator ruled on the whole gloss set: nine of the 45 re-voiced (the
  four above, and `grant_expired`, `class_window_exceeded`, `unknown_type`,
  `unsupported_extension` and `peer_stream_limit`, whose gortyn/6.2 drafts
  this list never quoted), the other 36 kept verbatim. Two roles, each
  always spelled the same: "the operator" approves and holds the SSH agent;
  "your user" is whom the agent asks (X2). A grant is "reissued", never
  renewed (X3; decision 11). The example line above carries the re-voiced
  `approval_timeout` gloss (P6-8).

  The content rule, for an LLM reader: no guest byte (except the
  fixed-grammar fingerprint of the key the request named — review F19), no
  free text, no secret; a reason the gloss table does not know is a build
  failure, not a blank. On the VM tiers a dropped tag-18 frame leaves the
  PRIOR notice in place: `at=` is the tell, and the next refusal rewrites it
  (review F10). *Amended 2026-09-29 (the Codex round's Q07; the operator's
  ruling):* no frame is dropped any more — tag 18 rides a per-sandbox
  latest-value slot, so the newest notice always wins and never takes an
  exec or PTY slot — and the door writes the notice BEFORE it answers the
  refusal. Delivery across the agent socket and the control channel is
  still unordered, so a reader polls briefly for an `at=` no earlier than
  its own host-clock time T0, floored to the second, taken before the
  request (R2-Q06; P6-26's predicate).
- **The phone's human-in-loop row** (`GrantDiff.swift:379-392`, the true
  branch). Today: "Requires a live human decision per use — no channel exists
  yet, so this grant DENIES until one does". Draft:

  > Each use needs a user-verified human approval (today: Touch ID at this
  > seat), asked only for sandboxes the owner allowed to ask; each ask spends
  > a use, answered or not. Unanswered or declined → refused. Other seats'
  > requests → refused. At audit posture: proceeds without asking, logged.

  *Amended 2026-09-29 (the Codex round's Q05; the operator's ruling):* the
  claim was "whose recipe allows asking", which a raw-created sandbox
  holding a `prompt` capability would falsify (decision 7). The words stay
  the operator's; the claim is now the owner's permission, however issued.

  For a human-in-loop record with no `use_count`, the budget row's claim
  becomes "Unbounded — asks are not capped" (review F4). The first wording,
  "a user-verified touch (e.g. Touch ID) at this seat", would have read as
  excluding the phone's later approvals (review F3).

  Unchanged: the false branch ("No per-use human decision required") and the
  budget row ("N uses — spent per ATTEMPT, not per request" / "Unbounded").
  Added: `// FACTOR-COPY-REVIEWED: macos_secure_enclave`.

## Allowance authoring

The four actions of decision 11, as the operator will run them. The ceremony
is the existing file ceremony (`phase-1-grant-ceremony-runbook.md` §3: the
`grants.json` template, `mesh-root compose-request --grants …
--installed-grants …`, the narrow-only edit rule, "a renewal is a widening").

| Action | Composer | What the phone shows | Notes |
|---|---|---|---|
| New N-use allowance | `mesh-root allowance new --class ssh-signing --id <id> --key <fp> --dest … --user … --uses N` (flags a hypothesis; 6.3 fixes them against the composer) | ADDED, "human in loop" row (decision 8), "N uses — spent per ATTEMPT" | `human_in_loop` set by the subcommand; the binding is the ordinary `ssh-signing` v1 binding |
| New unlimited allowance | the same with `--unlimited` | ADDED, "Unbounded — asks are not capped" | Every use still asks, and no budget caps the asks; H2's backoff still slows unanswered ones (review F4; Q02) |
| Reissue | `mesh-root allowance reissue <old-id> --id <new-id>` | ONE **REISSUED** row: old → new id, window, budget | Omit `<old-id>` + add `<new-id>` (the operator names it); refused if the id is already installed or anything but id, window or budget differs |
| Convert to standing | an ordinary compose: omit the allowance, add a standing record | REVOKED + ADDED, unpaired (the record's `human_in_loop` differs) | A widening; never a touch |

A reissue takes effect at install; a use spent against the old id stays on
the chain under the old id. NEVER reuse a grant id (R2-Q08): the ledger
counter is keyed by id and outlives an omission until 30 days past the
record's expiry, then is pruned, so a reused id either carries old spends
or starts fresh while the chain still holds them. The phone already flags
a re-appearing id (`previouslyRevokedAtSeq`, `GrantDiff.swift:31-38`). The
chain gives RECORDED spends (decision 3); it makes no claim about what
remains — the ledger decides.

## Additivity: the paper walk

The hard constraint: the full live channel — phone approvals, YubiKey-held
factor keys — lands later WITHOUT changing anything this phase ships. Each
seam, walked:

| Seam | Touch ID (this phase) | YubiKey PIV (later) | The phone (the live channel) |
|---|---|---|---|
| Factor kind | `macos_secure_enclave` | `yubikey_piv` — appended to the set; the tripwire forces the phone copy | `phone_secure_enclave` — appended |
| Policy | `biometry_current_set` | `pin_touch` | the phone's own (Face ID / passcode on the ROOT device) |
| Registration | `seat_enrolled` (the enrollment file) | `phone_signed` — a second value: the phone signs the PIV key into a registration record | the root itself |
| Request | domain-labelled bytes, fresh nonce, P-256 ECDSA | the same bytes to PIV slot 9c (P-256 ECDSA) — the same verify | carried over the channel's new wire (its own ADR); the same request semantics |
| Reasons | `approval_timeout` / `_declined` / `_failed` / `_withdrawn` | the same four | the same four, plus whatever the channel's transport needs (appended) |
| Scope (ADR 0034 d6) | touch alone → endpoint scope (the Mac's own sandboxes) | PIN + touch → fleet scope (a peer's request) — the tenant's `prompt_unavailable` becomes askable there, an ADDITIVE phase-4 amendment | a trusted display → any scope, and it may CREATE authority (ADR 0029 d6's mint-on-demand) — a new verdict outcome beside consumption, not a change to it |
| `human_in_loop` semantics | a user-verified factor whose approval scope covers the enforcing seat | unchanged (PIN + touch is user-verified, at fleet scope) | unchanged (the phone's scope is any, ADR 0034 decision 7) |
| Audit | the appended fields | the same fields, new values | the same fields, new values |

Nothing in the walk needs a changed reason, a changed field, a changed record
or a changed verdict path. The one place a later factor needs a NEW decision
is scope (fleet), which this phase leaves exactly where phase-4 left it.

Two consequences, stated so the later phase inherits them:
- **More than one factor per seat.** A Mac with Touch ID AND a YubiKey needs
  a set, so the enrollment location is a directory from day one (one file per
  factor; one factor this phase), and the verdict entry takes the enrolled
  set, not one factor (review F11).
- **An installed record can change meaning at that upgrade.** A human-in-loop
  record whose binding names a PEER requester answers `prompt_unavailable`
  today, and the phone's copy says "Other seats' requests → refused". The
  phase that makes such a record askable at fleet scope widens what it
  authorizes, so that phase re-presents those records — gortyn/phase-5
  decision 7's precedent — rather than letting them widen silently.

A Linux seat's local door at `on`, walked: it answers `prompt_unavailable`
for a human-in-loop record (no factor enrolled). The no-factor verifier
behavior also applies on Windows, but Windows has no agent door and HCS
refuses the directive; adding that transport is separate work. A factor for
another seat — a YubiKey there, or decision 2's forwarded-sign option A —
is additive under the same table.

## Milestones and gates

**Branch model** (the phase-5 model, run as parallel waves;
`docs/parallel-batch-protocol.md`):
- One integration branch, **`gortyn/phase-6`**, cut from `main` (*amended
  2026-09-29:* by the review session, not 6.0, so the build need not wait
  for the spike's gates; its first commit splits 6.4b). Its PR to `main`
  opened as a DRAFT at that FIRST push, so every push runs every
  lane, Windows included; that run is the accepted-tree verdict and the only
  place evidence is collected.
- Concurrent sessions each work in their own worktree and branch
  (`.claude/worktrees/<name>`) and land by sub-PR into the integration branch
  as MERGE commits — never squash or rebase, because records pin heads that
  must stay ancestors (`tools/evidence/README.md`); no stacked PRs. The bar on
  a sub-PR is `scripts/gate.sh fast`, plus `gate.sh win` when a shared file
  moves.
- `main` moves ONCE, at the close (`0.29.0`).
- Labels `gortyn/6.x`; evidence in `results/M6.x.jsonl`.

| Milestone | Scope | Gates |
|---|---|---|
| **6.0 the spike** | `spikes/touch-approval/`: gates G1–G8 below, on mac-dev; the go/no-go on the Swift helper | `M6.0.jsonl` (clauses 1 + 2); dated amendments to this PRD, hypothesis → measured |
| **6.1 the factor, INERT** | `proxenos-approval` promoted from the spike; the request encoding + verify; the enrollment file; the factor-kind set; the `[approval]` keys; shipping in three channels. No verdict change | P6-1…P6-6; `M6.1.jsonl` |
| **6.2 legibility** | The comment pointer (inert until 6.4c); the notice content and glosses; delivery on the container tier and the VM tiers (tag 18, image rebuilds) | P6-7…P6-10; `M6.2.jsonl` |
| **6.3 surfaces** | The ruled `GrantDiff.swift` edit + the tripwire; `allowance new \| reissue`; the app cue; the operator docs. Disjoint from the Rust core | P6-11…P6-14; `M6.3.jsonl` |
| **6.4a the verdict vocabulary, INERT** | The SelfSeat entry with no enrolled factor passed in (so it answers as today); the reasons + local-only exclusion; the audit appends; the tag-28 axis + recipe field; tenant pins. Needs no helper (O4) | P6-15…P6-19; `M6.4.jsonl` (its half) — *calibrated 2026-09-30 (6.4a): `results/M6.4a.jsonl`; the record grammar is one object per file, so 6.4b and 6.4c keep `M6.4b` and `M6.4c`* |
| **6.4b the ask's lifecycle, DARK** | The count-asks orchestration (the line, the backoff, the permit, the classification, readiness, the spend, the sheet, the post-answer check); cancellation, EOF, shutdown; posture. Proved against the fake helper; the door does not route to it yet | P6-20, P6-21, P6-23; `M6.4.jsonl` (its 6.4b part) — *calibrated 2026-09-30 (6.4b): `results/M6.4b.jsonl`, one object per file* |
| **6.4c the door goes live** | The door's axis read; coverage + the listing and pointer wired; the sheet text; the door routed to 6.4b's orchestration. **Ship gate (6.4b + 6.4c): a code-complete security review of the integrated diff (Fable), findings dispositioned, before any fleet work** | P6-22, P6-24; `M6.4.jsonl` (its 6.4c part) — *calibrated 2026-09-30 (6.4c): `results/M6.4c.jsonl`, one object per file* |
| **6.5 ceremony + evaluate + close** | The fleet-ops window (phone app first, enroll, the first allowances); the flagship at `on` on mac-dev; the normative text; `0.29.0`; `tools/release/verify-close.sh 0.29.0` exits 0 | P6-25…P6-27; `M6-fleet-ops.md`, `M6.5.jsonl` + `M6.5-real-fleet.md` |

Integration touch points: 6.2 and 6.4a meet at the reason sets (whichever
merges second adds the four glosses, drafted above); 6.2 and 6.4c meet at the
door's refusal site (`agent.rs`) and the `AgentConnectionSink::open`
parameter; 6.3 is disjoint.

### 6.0 — the spike gates

The spike answers what no document can: what macOS does. Harness in
`spikes/touch-approval/` (Swift, throwaway; the helper is promoted from it on a
go). Every gate is measured on mac-dev (Mac17,7, macOS 27.0, CLT swiftc 6.4,
Xcode installed) with the operator present for the touches.

- **G1 — the sheet from a LaunchAgent.** A helper spawned by a
  LaunchAgent-launched process (`ProcessType=Background`, the dogfood plist's
  shape) presents the LocalAuthentication sheet, signed three ways: Developer
  ID, ad-hoc, and hardened runtime. Record: the requesting name and icon (bare
  binary vs an `.app` wrapper), the reason string's length limit and
  truncation, WHICH display it lands on with the built-in display off and two
  externals, and whether it takes focus (`steal_focus` true and false).
- **G2 — the key.** `SecureEnclave.P256.Signing.PrivateKey` with
  `.privateKeyUsage` + `.biometryCurrentSet` is created with no entitlement
  and no keychain; its `dataRepresentation` blob in a 0600 file signs after a
  helper REBUILD and a RE-SIGN (ad-hoc and stable identity — selfhost re-signs
  every update); the blob is refused on another Mac.
- **G3 — the failure taxonomy.** Each maps to exactly one of
  `approval_timeout`, `approval_declined` and `approval_failed` (a withdrawal
  is proxd's, not the factor's — O1), and each is classified as detectable
  BEFORE `ready` (spends nothing) or only at the Secure Enclave's evaluation
  (spends) — decision 5's readiness step depends on it (review G6): cancel; a
  fingerprint added (CurrentSet invalidation); biometry lockout; a locked
  session (the operator's `screenLock` is 5 s idle); the lid closed with
  externals attached; no enrolled finger at `enroll`.
- **G4 — dismissal.** Killing the helper (SIGTERM and SIGKILL) dismisses the
  sheet: no orphaned sheet, and a later ask shows a fresh one.
- **G5 — latency.** Spawn → sheet → touch → signature → verify, p50 and p95
  over N asks; the 15 s option's headroom.
- **G6 — hold tolerance.** GitHub and a fleet sshd each hold an in-flight
  `userauth` sign for 15, 30, 60 and 120 s, or drop it (and when); `git push`
  and `ssh-keygen -Y sign` behave the same while waiting. This decides whether
  `approval_withdrawn` (O1) is the common unanswered outcome at the default
  30 s.
- **G7 — the failure line.** The exact OpenSSH line with a rewritten key
  comment, in the AVF guest and the container guest (their OpenSSH versions),
  for `userauth` and for `ssh-keygen -Y sign`; whether a comment carrying the
  pointer survives each client's rendering — both comment variants, "some
  uses may need human approval" and "some uses may not be available to this
  sandbox" (O6, worded by Q06).
- **G8 — the build.** `swiftc` from the repo with no Xcode project; the
  codesign flags each channel needs.

**Go** → the Swift helper (decision 4), promoted in 6.1. **No-go** (G1 or G2
fails) → STOP: the objc2 fallback goes to the operator as an `unsafe`-rule
amendment before any 6.1 code. Every measured number replaces its hypothesis
here as a dated amendment.

*Close texts (2026-09-29, gortyn/6.0 — the spike, measured on mac-dev with the
operator present; the harness `spikes/touch-approval/` at `52c52ded` (#439,
runs 36661312443 / 36661312455) and `c9ffab47` (G2's control key, runs
36663788982 / 36663788995); the record `results/M6.0.jsonl`, the raw runs
`results/transcripts/M6.0-*`):*

- **G1 — the sheet appears from a LaunchAgent-spawned helper, names the
  helper's file, and opens on the focused display** Under the spike's own
  `ProcessType=Background` LaunchAgent, the parent spawned the helper, and
  CryptoKit's Secure Enclave sign raised LocalAuthentication's sheet (window
  owner `coreautha`, 260 × 317) about 82 ms after the request (G5), for the
  ad-hoc, ad-hoc + hardened-runtime and Developer ID + hardened-runtime
  signings alike, with no entitlement. The requesting name is the helper's
  executable FILE name, twice: "proxenos-approval is trying to …" and "Touch
  ID to continue with proxenos-approval." A copy named
  `proxenos-approval-52c52ded` showed that name; the parent's name never
  appears. Inside an `.app` wrapper it is the bundle's name and icon
  ("Proxenos Approval"). The icon is the fingerprint with a badge (a generic
  executable, or the app's icon). The reason shows at most 512 characters,
  cut mid-word with no ellipsis, and macOS appends its own "." (a reason
  ending in "." shows ".."). The sheet opens on the display holding the
  FOCUSED window: with focus on the second external and the mouse on the
  main one, it opened on the second. It always takes focus (`coreautha`
  becomes frontmost), with or without the helper activating itself, and it
  stays answerable when another app takes focus back. Return does nothing
  (the alert sound); Escape and Cancel decline. Unmeasured: the built-in
  panel was off (absent from CoreGraphics' active list) throughout.
  Transcript `M6.0-g1-sheet.txt`; the sheet text is transcribed there from
  the operator's screenshots, which were not kept.
- **G2 — the key needs no entitlement and no keychain, survives a rebuild
  and every re-sign, and is refused on another Mac** `enroll` created the
  key (`.privateKeyUsage` + `.biometryCurrentSet`, when-unlocked, this device
  only) from a helper with no entitlement and no keychain call, and wrote
  its 569-byte `dataRepresentation` blob to a 0600 file (`O_EXCL |
  O_NOFOLLOW`). Key A, enrolled by the Developer ID build, signed from the
  ad-hoc build, from a REBUILD (a new stamp and CDHash) signed ad-hoc and
  Developer ID, and from an `.app` with a different identifier: the blob is
  bound to this Mac's Enclave, not to a code identity. On fulla (Mac16,10,
  unlocked at its own display) mac-dev's blobs LOADED, since only the public
  half is read at load, and every sign failed CryptoTokenKit −3. That
  included a no-biometry control key which signs with no sheet on mac-dev,
  while a control key created on fulla signed there. The first fulla run is
  kept beside the clean one: it was confounded, with fulla's screen locked,
  so every key failed `-25308`. Found on the way: the biometric domain-state
  hash is salted by the code IDENTIFIER (the three `proxenos-approval`
  signings share one hash, and `systems.proxenos.approval` gets another).
  Transcript `M6.0-g2-key.txt`.
- **G3 — every fault maps to one reason, and only the Enclave's own
  evaluation spends** Seen before `ready`, so nothing is spent:
  - the lid closed with externals: `canEvaluatePolicy` −4, "Touch ID is not
    available in closed clamshell mode";
  - no enrolled finger: −7. `enroll` refuses too: the pre-check, and
    CryptoKit's own −1000 ("Failed to get bio database hash"), with no file
    written;
  - biometry locked out: −8;
  - a changed fingerprint set: the domain-state hash differs, and a sign
    that may not show a sheet fails CryptoTokenKit −3 (a second detector,
    independent of the identifier);
  - a locked session: seen ONLY through the session's own lock state
    (CoreGraphics). `canEvaluatePolicy` returns true and the blob loads
    under the lock, so readiness must read the session.

  Each maps to `approval_failed`. Seen only at the Enclave's evaluation,
  after the spend:
  - Cancel or Escape: −2, `approval_declined`;
  - a wrong finger: the sheet closes on the 2nd wrong press with −1
    ("Application retry limit exceeded"), and the press that begins a
    lockout returns −8 (the 4th wrong press here), both `approval_failed`;
  - a lock or a set change in the gap after readiness: `-25308` or
    CryptoTokenKit −3, immediately and with no sheet, `approval_failed`.

  Nothing hung or queued: a locked session is an immediate refusal, never a
  sheet waiting behind the lock (Q3). `.biometryCurrentSet` tracks the SET:
  the key is refused exactly while the enrolled set differs from its
  enrollment's. Removing the added finger revived key A. Removing the only
  finger and re-adding it made a new template, and key A stayed dead. The
  leg's two operator rulings are decision 3's `factor_failure` field and the
  no-finger case measured by removing the only fingerprint. Transcript
  `M6.0-g3-faults.txt`.
- **G4 — killing the helper dismisses the sheet within 60 ms** From the
  signal to the `coreautha` window gone: SIGTERM 29 ms, SIGKILL 41 ms, and
  the parent's deadline SIGKILL 60 ms. The next ask showed a fresh sheet and
  was approved. Transcript `M6.0-g4-dismissal.txt`.
- **G5 — an approval costs about 0.3 s of machine time around the human**
  N = 20 asks, each touched at once (p50 / p95, ms):
  - spawn → `ready` 68 / 86 (65.8 / 73.5 over 50 probes);
  - request → sheet 82 / 100;
  - the human 877 / 1,081;
  - touch → signature 131 / 148;
  - verify 0.4 / 0.6;
  - spawn → verified 1,161 / 1,377 (max 2,401);
  - machine overhead 285 / 300.

  The 15 s option leaves about 14.7 s for the human. Transcript
  `M6.0-g5-latency.txt`.
- **G6 — every server holds a pending `userauth` sign for about 120 s from
  connect** Four servers were measured: GitHub (`ssh -T` and `git push
  --dry-run` alike), odin's sshd (Linux, over the mesh) and fulla's (macOS,
  over the mesh). Each answered the client's next request after holds of 15,
  30, 60 and 90 s, or, for fulla, showed no close during them. Each closed
  120.5–122.9 s after connect; GitHub ends with `Received disconnect … 11:
  Bye Bye` or `Connection closed`. Forwarded after a 30 s or a 90 s hold, the
  sign logged in to GitHub, and to odin after 90 s. `ssh-keygen -Y sign` has
  no deadline of its own: it waited out a 120 s hold. So at the 30 s default
  an unanswered push is `approval_timeout`, not `approval_withdrawn` (Q4).
  At the then 120 s option, a touch in the timeout's last half-second
  could lose the login, since the server's clock starts at connect, about
  0.5 s before the sign is asked for; O8 (RULED) made 90 s the top value,
  and the 90 s forward legs above are its measurement. Transcript
  `M6.0-g6-hold.txt`.
- **G7 — the `userauth` failure line carries the whole rewritten comment in
  both guests; `-Y sign` prints none** The AVF guest and the container guest
  (odin's youki tier) both run OpenSSH_10.0p2 Debian-7+deb13u4. There `ssh
  -T git@github.com` and `git ls-remote` each printed, verbatim, `sign_and_send_pubkey:
  signing failed for ED25519 "SHA256:d0AF… proxenos: some uses may need
  human approval; why: /run/proxenos/agent-refusal" from agent: agent
  refused operation` (the other variant: "… some uses may not be available
  to this sandbox; …"), then `Permission denied (publickey).`. `ssh-keygen -Y
  sign` printed `Couldn't sign message (signer): agent refused operation`
  and `Signing payload failed: agent refused operation`, with no comment in
  either line (macOS's 10.3p1 alike). So the pointer reaches an agent on
  `userauth` only; for `sshsig` the notice file is the only channel.
  Transcripts `M6.0-g7-avf.txt` and `M6.0-g7-container-odin.txt`.
- **G8 — the Command Line Tools' `swiftc` builds the helper from the repo
  with no Xcode project, and no channel needs an entitlement** `swiftc -O
  -swift-version 6 -target arm64-apple-macos14.0` (CLT Swift 6.4,
  `xcode-select -p` at the Command Line Tools) built the helper, the parent
  and the probe in about 5 s. The signing per channel:
  - ad-hoc: `codesign --force --sign - --identifier proxenos-approval
    [--options runtime]`;
  - the stable identity: `--sign "Developer ID Application: …"
    --identifier proxenos-approval --options runtime` (selfhost's identity,
    no keychain prompt);
  - an `.app` wrapper, signed as a bundle.

  No entitlements file, unlike proxd's virtualization entitlement.
  Transcript `M6.0-g8-build.txt`.

*The verdict: GO — the Swift helper (decision 4). No objc2 and no
`unsafe`-rule amendment. What 6.1 promotes, and the findings that change
decisions 1 and 3–6 and P6-1, P6-3, P6-5, P6-6 and P6-17, are those
sections' dated 6.0 amendments. The operator ruled the two calls the gates
raised the same day (§Open for the review): O7 drops `steal_focus`, and O8
makes the timeout set {15, 30, 60, 90}.*

### Numbered normative items

**The close-text rule** (the phase-5 rule):
- One obligation per number; where a number bundles several, the close
  carries one line per sub-obligation.
- Each obligation is observable from a test.
- None closes without a per-item close-text line: what shipped, the
  deviation, and the pinning test *proved to discriminate* (a splice that
  turns it red, run id recorded). Mutant-shaped proofs run through
  `panoptest check integrity-file`; semantic splices stay hand-made.
- Numbers are stable; splits take letters, new obligations append.

Every "Pin" below is an intent; its exact shape is the build session's.

**6.1 — the factor, inert**

- **P6-1 — `proxenos-approval`, the protocol.**
  - Two subcommands, `enroll` and `sign`, one operation per process, no
    network, no retry.
  - Line protocol on stdin/stdout, in two phases (review F1): a version line
    first (`proxenos-approval/1`); then `sign` answers `ready` once its key
    loads and LocalAuthentication can evaluate, or `failed <kind>`; only
    after `ready` does it read the request bytes and the sheet text, and
    answer exactly one of `ok <signature>`, `declined`, `failed <kind>` (a
    closed set of kinds, G3's taxonomy).
    *Amended 2026-09-29 (6.0, G3, measured):* "its key loads and
    LocalAuthentication can evaluate" becomes decision 5's four readiness
    checks: the session's lock state, `canEvaluatePolicy`, the enrolled
    set, and the blob. The kinds are the `factor_failure` values the helper
    can know (decision 3). Before `ready`: `session_locked`,
    `biometry_unavailable` (LAError −4 with the lid closed; −12 on a Mac
    with no sensor, fulla), `biometry_not_enrolled` (−7), `biometry_locked_out` (−8),
    `key_invalidated` (the set changed). After: `declined` (−2, Cancel or
    Escape) and `failed not_matched` (−1, the retry limit), `failed
    biometry_locked_out` (−8 on the press that begins it), `failed
    session_locked` (`-25308` from a lock in the gap) and `failed
    key_invalidated` (CryptoTokenKit −3). An error no row names maps to
    `helper_unavailable`, never to a new free-text value. The spike's
    raw codes are in `M6.0-g3-faults.txt`.
  - The mapping (review F5): a `failed` BEFORE `ready` is
    `approval_failed` with nothing spent; silence past the APPROVAL deadline
    is `approval_timeout`; a malformed, oversize or wrong-version line, a
    kill mid-answer, or an exit with no answer before the deadline is
    `approval_failed`. A helper proxd ends ITSELF (the deadline, or a
    withdrawal — O1) takes proxd's reason, never `approval_failed`.
  - The helper writes the protocol to stdout and NOTHING to stderr; proxd
    discards stderr (review F9).
  - proxd spawns it by absolute path with a deadline and `kill_on_drop`, and
    parses strictly (length caps, no partial lines).
  - *Pin:* a fake helper (a script on the Unix lanes) driven through a table:
    ok, declined, each failed kind before and after `ready`, a wrong version
    line, garbage, an oversize line, silence past the deadline, a kill
    mid-answer. Each maps to exactly one outcome and decision 3's `counted`,
    `approved` and factor-field presence; exercise both finite and unlimited
    allowances, including faults on both sides of the `ready` read.
  - *Amended 2026-10-05 (6.1, as built):* the Pin's `counted`, `approved`
    and factor-field table over finite and unlimited allowances moved to
    6.4b, since 6.1's runner spends nothing. It is
    `the_row_table_over_finite_and_unlimited_allowances` (P6-20's close
    text).
- **P6-2 — the request and its verify.**
  - The request = a domain label (`proxenos-approval-v1\0`, a hypothesis) ‖ an
    operation kind (`ssh-sign`; *added 2026-09-29, the step-back ruling*: a
    later door — speech, egress, a host action — signs its OWN kind under
    the same protocol, never a `-v2`) ‖ a fresh 32-byte nonce ‖ a digest
    over the complete validated sign request
    (key blob, data and flags), the grant id and the sandbox id. The digest
    binds the exact request forwarded upstream: RSA flags 2 and 4 are both
    admitted and are forwarded verbatim (`ssh-agent-broker/src/tbs.rs:81-89`,
    `:379-393`). Built in `proxenos-grants`, pure; never persisted, never on
    a wire. The key fingerprint remains the display identity.
  - Verify: `p256` ECDSA over the request with the enrolled public key.
  - *Pin:* a table + proptest: a signature verifies only for its own request;
    a changed nonce, domain, operation kind, data, key, flags, grant or
    sandbox fails; include
    an RSA SSHSIG pair differing ONLY in the flags (2 versus 4). A signature
    over request R never authorizes a sign of R′ (the forwarded frame is the
    approved frame).
- **P6-3 — the enrollment file.**
  - A directory, `<state_dir>/approval/factors/` (names a hypothesis), one
    file per factor — one factor this phase, a set later (review F11): format
    1, the factor kind, the policy, the SEC1 public key, the Secure Enclave
    blob, the creation time. Written by `proxenos-approval enroll`, mode 0600.
  - proxd reads it with `lstat` (no symlink), checks mode and owner, and
    treats absent or malformed as NO factor (not askable: at `on` the door
    still lists a human-in-loop key, with the "some uses may not be available
    to this sandbox" comment, and refuses an approval-only request for it
    `prompt_unavailable` — O6, Q06, RULED; review G3). At `off` and `audit`
    the plain comments remain (P6-7). A present file whose key is invalidated
    is `approval_failed` at the ask.
    *Amended 2026-09-29 (6.0, G2, G3):* the file also records the biometric
    domain-state hash at enroll, a hypothesis for 6.1. Readiness compares it
    to spot a changed set. The hash is salted by the code identifier, so it
    holds only while every channel signs the helper `--identifier
    proxenos-approval` (P6-6). The hash-free detector, a sign that may not
    show a sheet failing CryptoTokenKit −3, is the fallback if 6.1 finds the
    identifier cannot be held. The measured blob is 569 bytes.
  - *Pin:* a table over absent, symlinked, wrong mode, wrong owner,
    malformed, valid.
  - *Amended 2026-10-05 (6.1, as built):* not `lstat` then open, which
    leaves a window between the check and the use. The file is opened
    `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` (a link is ELOOP,
    refused as `symlink`; a FIFO cannot hang the read), and its type, owner
    and mode are checked with `fstat` on that descriptor. The directory
    keeps `lstat`: a real directory, owned by this uid, and not group- or
    other-writable.
  - *Amended 2026-10-05 (6.1, measured):* an enrollment made through the
    selfhost helper did not carry to the DMG's. The DMG's helper (in
    `Proxenos.app/Contents/MacOS/`, ad-hoc, `--identifier
    proxenos-approval`) answered `failed key_invalidated` at readiness, in
    23.7 ms and before any sheet, against the enrollment the selfhost helper
    (`bin/builds/9f1e98f/`, Developer ID, the same identifier) had made
    ([`M6.1-dmg-helper-vs-real-enrollment.txt`](results/transcripts/M6.1-dmg-helper-vs-real-enrollment.txt)).
    Each helper signed against an enrollment of its own. Only that one
    direction was measured, and the pair differs in signing, build and
    location; 6.0's G2 found the ad-hoc and Developer ID signings of a bare
    `proxenos-approval` reading one domain-state hash, so this records no
    cause. The driver handed the DMG's helper the selfhost factor file
    directly. The two installs also keep separate state dirs (selfhost's
    `~/.proxenos/selfhost/state`, the app's `~/Library/Application
    Support/proxenos`), so each enrolls on its own anyway; what this adds is
    that a factor file copied from one to the other is not usable.
    `macos/proxenos-approval/README.md` says so.
- **P6-4 — the factor-kind set.** An append-only Rust set with one member,
  `macos_secure_enclave`, and its policy strings; the one mapping into audit
  fields (the `path_kind_str` rule: never `{:?}` into a row).
  - *Pin:* a table test; the set's append-only guard.
- **P6-5 — the `[approval]` config keys.**
  - `timeout_secs` ∈ {15, 30, 60, 90} (default 30); *amended 2026-09-29, O7
    and O8, RULED:* was {15, 30, 60, 120} plus a `steal_focus` key, now
    dropped. File-only: no flag, no env. An out-of-set value refuses startup,
    naming the key and the set. Parsed and validated on EVERY platform, never
    refused for platform, inert where no factor exists (a config shared
    across seats must not brick a Linux seat — review F12; the `[mesh]`
    table's refusal on a mesh-less build is the contrast). The app's
    key-scoped config write surface is NOT extended.
  - *Pin:* a config table (absent → defaults; each legal value; 0, 45, 120,
    a string → refusal; a `steal_focus` key refuses as unknown); a test that
    no `Args` field or env var sets them.
- **P6-6 — shipping the helper.**
    - swiftc in the macOS PR lane; the licence job covers the helper's Swift;
    `codesign-proxd-macos.sh` signs both binaries (hardened runtime, identifier
    `proxenos-approval`); the proxd bundle — `ci.yml`'s on main AND
    `branch-bundles.yml`'s macOS job, the lane a branch head is fielded from
    (review G1) — the app DMG and selfhost carry it, selfhost's bundle install
    extracting, stamping and signing it beside proxd under proxd's stamp; `README.md` "Building from source" names
    swiftc on macOS. On a non-Mac build the runner is a stub that reports no
    factor.
    - *Amended 2026-09-29 (6.0, G1, G2, G8):* in every channel the file is
      named exactly `proxenos-approval`, since the sheet reads the file name
      to the operator. Selfhost's stamp goes on a per-stamp directory or a
      link, never into the name. Every channel signs `--identifier
      proxenos-approval`, since the domain-state hash follows the
      identifier. No entitlements file. The flags G8 measured: ad-hoc
      `--sign -`, or `PROXD_SIGN_ID`'s identity, with `--options runtime`.
      The DMG places the helper inside `Proxenos.app`, where the sheet may
      show the app's name instead; 6.1 records which, with a screenshot.
    - One real `enroll` and one verified touch on mac-dev from a
    `branch-bundles.yml` run dispatched on the CI-green head and installed
    with `selfhost update --from run:<id> --accept-unattested` (the phase-5
    precedent, `results/M5-fleet-ops.md` §The fielding that followed); the
    run id and head go in the record.
  - *Pin:* a bundle-manifest check that fails if the helper is missing or
    unsigned, or is not named `proxenos-approval` with that identifier
    (*amended 2026-09-29, 6.0*); the real enroll + touch recorded in
    `M6.1.jsonl` (clause 1).
  - *Amended 2026-10-05 (6.1, as built):* the runner and the reader are
    `cfg(unix)`, not a stub on every non-Mac build. Both compile and are
    table-tested on every Unix lane, and `resolve_helper_path()` is the
    non-macOS stub (`None`, so no factor). Windows compiles neither: it has
    no agent transport, so nothing there asks. The hex codec and the
    `[approval]` validation build on every lane.
  - *Amended 2026-10-05 (6.1, as built):* selfhost's stamp goes on a
    per-build directory, `bin/builds/<sha>/{proxd,proxenos-approval}`, with
    `bin/proxd-<sha>` a relative link, never into the file name. proxd finds
    the helper beside its RESOLVED executable, resolved once at startup, so
    a later swap of `current` cannot pair this proxd with another build's
    helper. Since `9f1e98f0` (the take-main of the 2026-10-01 VMM change)
    the same directory also carries a Linux bundle's `firecracker` beside
    its daemon. The pin is `tools/selfhost/test-selfhost-layout.sh`
    (panoptest `selfhost-layout-table`).
  - *Amended 2026-10-05 (6.1, as built; #441, `0a38c394`, merged
    `4d281b77`):* every hosted job that builds the helper runs macos-15.
    Hosted macos-14 cannot build it: its toolchain refuses `-swift-version
    6`, and `LAContext.domainState` needs the macOS 15 SDK. No PR lane could
    see this, since the bundle producer runs on main only and the PR macOS
    lane runs on fulla.
  - *Amended 2026-10-05 (6.1, measured):* the DMG's name. A helper run from
    `Proxenos.app/Contents/MacOS/` is named on the sheet exactly as the bare
    binary is, "proxenos-approval", with a generic executable badge, not the
    app's name or icon
    ([`M6.1-dmg-sheet.png`](results/transcripts/M6.1-dmg-sheet.png)). The
    `.app` wrapper whose bundle name 6.0's G1 saw was the helper's own
    bundle (`Proxenos Approval.app`, identifier `systems.proxenos.approval`);
    this helper is a plain executable inside another app's bundle. The
    ruling stands (2026-09-30): the BARE binary in every channel. An `.app`
    wrapper for the logo stays an additive option.
  - *Amended 2026-10-05 (6.1, measured):* selfhost's health window. The new
    proxd answers `/healthz` only after re-hashing its whole audit chain,
    16 s for 1,248,095 entries on mac-dev, and selfhost's fixed 15 s window
    rolled back a healthy update
    ([`M6.1-install-1-rolled-back.txt`](results/transcripts/M6.1-install-1-rolled-back.txt),
    [`M6.1-install-1-proxd-log-window.txt`](results/transcripts/M6.1-install-1-proxd-log-window.txt)).
    PR #516 (`e2247039`, `00a63b94`) waits up to 120 s with progress, reads
    `proxd.out.log` (launchd leaves `proxd.err.log` empty), and adds a
    daemon INFO line before the full-chain check; the install that took ran
    it. The walk grows with the chain
    ([`future/0205`](../../future/0205-proxd-re-hashes-the-whole-audit-chain-at-every-start.md)),
    and nothing on a seat shows that growth
    ([`future/0206`](../../future/0206-a-seat-shows-no-audit-growth-or-who-writes-it.md)).

*Close texts (2026-10-05, gortyn/6.1 — the factor, INERT. Built by
session 1 on sub-PR #440 (`gortyn/6.1-factor`; `1e1dee0d` grants, `8781ba44`
daemon, `dd1ed109` the Swift helper, `95d3a138` shipping, `3ec4a46a` a Linux
clippy fix), merged into `gortyn/phase-6` as `bd0d91c1`. The hosted-build fix
is #441 (`0a38c394`, merged `4d281b77`). Measured on mac-dev with the
operator present for the enroll and the touch. Evidence
[`results/M6.1.jsonl`](results/M6.1.jsonl) pins `9f1e98f0`, the post-take-main
head (operator ruling D3, 2026-10-05), which CI run 37277540878 accepted.
The splice run ids are panoptest `discriminate-package` runs on `9f1e98f0`,
each dirty by exactly the one splice, each `kind: met` with every selected
test failed. Each splice's full red set comes from a `--no-fail-fast` run of
the same command on the same spliced build. Clause 1 ran from
branch-bundles run 37279425280 on `9f1e98f0` (all six jobs green; the bundle
`proxd-macos-arm64-9f1e98f`, version 0.28.2), installed with `selfhost update
--from run:37279425280 --accept-unattested`. The install that took was the
second. The first (20:31:45Z, `9f1e98f0`'s own selfhost) swapped, then rolled
back to `a0fa773` when selfhost's 15 s health window expired while the new
proxd was still verifying its 1,248,095-entry audit chain. The second
(20:41:04Z) ran PR #516's selfhost, which waits up to 120 s, and was healthy
at about 17 s (P6-6's amendment). The live leg ran two code versions. The
helper, the enroll and the daemon's startup line are `9f1e98f0`'s bundle. The
touch driver, the parent that builds the request and the sheet text and
checks the signature, was compiled in the `gortyn-6.1-s2` worktree at
`70d845b3` (#514's merge, after #512 and #513) plus the then-uncommitted
driver. Between the two, `git diff 9f1e98f0 70d845b3` over
`crates/proxenos-daemon/src/approval*`, `crates/proxenos-grants/src/approval.rs`
and `macos/proxenos-approval` touches only `sheet.rs` and its tests (#513's
`7d48e332`). So the request layout, the runner, the enrollment read and
`verify` are the same code at both, and the sheet text quoted below is
`70d845b3`'s. At `9f1e98f0` the same sheet would have read "sign a git commit
(namespace "git")", without "or tag". Nothing in proxd asked at 6.1. The
ask's lifecycle is 6.4b's, and the door went live at 6.4c.*

- **P6-1 — `proxenos-approval`, the protocol.** Shipped (`dd1ed109`, the helper
  `macos/proxenos-approval/main.swift`, promoted from the 6.0 spike;
  `8781ba44`, the runner `crates/proxenos-daemon/src/approval/runner.rs`; the
  security review's `ab4d75e3` added a test-only drop observer).
  - *Two subcommands, one operation per process, no network, no retry.*
    `enroll <factors-dir> [--replace]` and `sign <factor-file>`. Anything
    else prints the version line and `failed usage` and exits 64. The helper
    imports CoreGraphics, CryptoKit, Foundation, LocalAuthentication and
    Security: no networking API. Pinned by the macOS PR lane's smoke: the
    version line, exactly one typed failure, nothing on stderr, and 64 for
    usage. The smoke was re-run on an ad-hoc build at `9f1e98f0` with a
    locked session (`failed session_locked`, 0 stderr bytes). These
    properties are absences, so no splice. The real enroll
    (2026-10-05T20:43:24Z, the installed
    `bin/builds/9f1e98f/proxenos-approval`): `proxenos-approval/1`, then `ok
    …/state/approval/factors/macos_secure_enclave.json
    sha256:8e9aaa0c1a2b7bca96785dd3010f2004cdfbe4bd403ada869a8866ece8e21149`,
    exit 0. The file is `-rw-------`, owned by the operator, 1,515 bytes, in
    a `0700` directory that enroll created. After one restart (21:06:16Z)
    the startup line reads S13's wording with the factor listed: `runtime
    approval: posture on, … helper_present=true
    factors=["macos_secure_enclave sha256:8e9aaa0c…e21149"]`
    ([`M6.1-enroll.txt`](results/transcripts/M6.1-enroll.txt),
    [`M6.1-restart-factor-line.txt`](results/transcripts/M6.1-restart-factor-line.txt)).
  - *The two-phase line protocol and its closed kinds.* The helper writes
    `proxenos-approval/1`, then `ready` or `failed <kind>` after decision 5's
    four readiness checks. Only after `ready` does proxd write the request
    (lowercase hex) and the sheet line (≤ 2 KiB, no control character). The
    helper then answers exactly one of `ok <128 hex>` (`r ‖ s`), `declined`
    or `failed <kind>`. The kinds are `FactorFailure` minus
    `signature_invalid`, which only proxd may author. Pinned by:
    - `ready_is_ready`;
    - `each_failed_kind_before_ready_is_that_failure`;
    - `a_malformed_readiness_is_helper_unavailable`;
    - `declined_is_declined`;
    - `each_failed_kind_after_ready_is_that_failure`;
    - `a_malformed_answer_is_helper_unavailable`;
    - `ok_returns_the_signature_and_only_the_built_request_verifies_it`;
    - `the_helper_receives_argv_the_request_hex_and_the_sheet_line`.

    These drive a `/bin/sh` fake helper. DISCRIMINATED:
    - any first line accepted as the version (run
      `20261005-080947Z-37550-000000`);
    - an unknown answer token read as `not_matched` (run
      `20261005-081432Z-66574-000000`);
    - an `ok` read as declined (run `20261005-081145Z-50066-000000`, seven
      red: the runner pin and six 6.4b/6.4c tests that drive an approval).

    The real touch (20:43:39Z): the `#[ignore]`d
    `approval::live_touch_tests::a_real_touch_signs_one_request_the_enrolled_key_verifies`
    (committed with these close texts; compiled at `70d845b3`, the header)
    drove the installed helper (sha256
    `c6952b063ab39dc084167aa6f71bc0bb40b223b94149c4c59de1733966afe1c6`)
    through `start_sign` and `ask`. Its request came from
    `ApprovalRequest::ssh_sign` and its sheet from `SheetDraft::from_facts`,
    under a finite allowance `m6-1-live-touch`. Readiness was `ready` after
    31.5 ms. The answer was `ok` after 37.0 s (the operator read the sheet,
    then touched). `FactorPublicKey::verify` returned true for the built
    request with the enrolled key, and false with one nonce bit flipped
    (nextest run `a26ee509-c599-4b88-83fb-e2ea540b0a6d`;
    [`M6.1-touch-real.txt`](results/transcripts/M6.1-touch-real.txt)). The sheet
    ([`M6.1-touch-sheet.png`](results/transcripts/M6.1-touch-sheet.png)) read: "proxenos-approval is
    trying to sign a git commit or tag (namespace "git") for sandbox
    "m6-1-live-touch" (no recipe, id 61616161…) with key SHA256:1ei7…Ac —
    one signature; this ask uses one use of allowance "m6-1-live-touch"."
    then "Touch ID to continue with proxenos-approval." and one button,
    Cancel. Its icon is the fingerprint glyph with a generic executable
    badge. A dry run with the lid closed answered `failed
    biometry_unavailable` at readiness in 348 ms
    ([`M6.1-driver-dryrun-lid-closed.txt`](results/transcripts/M6.1-driver-dryrun-lid-closed.txt)), so a touch needs the
    lid open or a Touch ID keyboard.
  - *The mapping.* Deviation: the spec's one mapping is split. 6.1's runner
    maps each helper behaviour to one runner outcome
    (`Readiness::{Ready, Failed, DeadlinePassed}`, `Answer::{Signed,
    Declined, Failed, DeadlinePassed}`). It checks the deadline before the
    line (Q03's order). Each of these is `helper_unavailable`:
    - a malformed, oversize, partial or wrong-version line;
    - a kind the helper may not report;
    - an exit or a kill with no answer;
    - a failed spawn.

    A helper the runner ends itself is `DeadlinePassed`, or no outcome at
    all on a drop, never a failure. The reasons themselves
    (`approval_failed`, `approval_timeout`, `approval_withdrawn`) are 6.4b's
    lifecycle (P6-20 and P6-21's close texts). Pinned by
    `silence_past_the_deadline_is_deadline_passed_and_prompt`,
    `the_deadline_is_checked_before_the_line` and
    `a_helper_that_cannot_run_is_helper_unavailable`. DISCRIMINATED: `ask`
    without its due-deadline pre-check (run
    `20261005-081127Z-49301-000000`).
  - *Nothing on stderr; proxd discards it.* The runner spawns with
    `Stdio::null()`, never a pipe nobody drains. Pinned by
    `stderr_is_discarded_even_in_bulk`, in which a helper flooding stderr
    still reaches `ready`. DISCRIMINATED: stderr piped and undrained (run
    `20261005-081042Z-41511-000000`).
  - *Absolute path, deadline, `kill_on_drop`, strict parse.*
    - A relative path is `helper_unavailable` before any spawn.
    - `kill_on_drop(true)`.
    - Lines are capped at `MAX_HELPER_LINE_BYTES = 256`, refused as soon as
      they pass the cap, with no partial line ever returned.
    - The sheet text is at most `MAX_SHEET_TEXT_BYTES = 2048`.
    - The helper is resolved ONCE at startup, beside proxd's RESOLVED
      executable (`helper_beside`, `resolve_helper_path`), never from a
      flag, an env var or `PATH`.

    Pinned by:
    - `an_endless_line_is_refused_at_the_cap_not_at_the_deadline`;
    - `the_deadline_and_a_drop_each_kill_the_helper`;
    - `sheet_text_is_one_bounded_line`;
    - `the_helper_is_beside_the_resolved_executable`;
    - `resolve_helper_path_is_the_stub_off_macos`.

    DISCRIMINATED:
    - no line cap (run `20261005-081022Z-40003-000000`);
    - `kill_on_drop(false)` (run `20261005-081106Z-45369-000000`, four red:
      the runner pin, plus 6.4c's dismissal on a sandbox stop, EOF and
      timeout).

    Not spliced: the absolute-path guard, since a relative path is
    `helper_unavailable` either way, by outcome.
  - *The pin's `counted` / `approved` / factor-field table over finite and
    unlimited allowances.* Moved to 6.4b (amendment below): 6.1's runner
    spends nothing. It is `the_row_table_over_finite_and_unlimited_allowances`
    (P6-20's close text), discriminated there: an unlimited allowance counted,
    run `20260930-162738Z-5164-000000`.
- **P6-2 — the request and its verify.** Shipped (`1e1dee0d`,
  `crates/proxenos-grants/src/approval.rs`, pure).
  `ApprovalRequest::ssh_sign(&nonce, &SshSignApproval)` builds 101 bytes:
  - `proxenos-approval-v1\0`;
  - `u64be(8) ‖ "ssh-sign"`;
  - `nonce[32]`;
  - a SHA-256 over the u64be-length-prefixed key blob and data, the u32be
    flags, and the u64be-length-prefixed grant id and sandbox id.

  `FactorPublicKey::verify` is `p256` ECDSA over those bytes. It takes a
  fixed 64-byte `r ‖ s` (CryptoKit's `rawRepresentation`, never DER) and an
  uncompressed SEC1 key only. The nonce is a parameter: the daemon draws it
  per ask (6.4b). Deviations: the label is confirmed as hypothesised. The
  digest keeps the helper's request line fixed-size however large the data
  is. The display identity is the key fingerprint as `sha256:<hex>` of the
  SEC1 point, deliberately not the OpenSSH shape.
  - *A signature verifies only for its own request.* Pinned by:
    - `the_request_is_the_documented_layout` (a by-hand build);
    - `a_signature_verifies_only_for_its_own_request` (nonce, key blob,
      data, flags, grant, sandbox, domain label, operation kind);
    - `approval_proptest::a_signature_verifies_only_for_its_own_request`
      (256 cases);
    - `moving_bytes_between_fields_changes_the_request`;
    - `a_malformed_signature_never_verifies`;
    - `only_an_uncompressed_on_curve_point_is_a_factor_key`;
    - the cross-language vector
      `a_cryptokit_signature_over_the_swift_built_request_verifies`: a
      Swift-built request, CryptoKit-signed
      (`tests/vectors/approval-cryptokit-v1.{json,swift}`).

    DISCRIMINATED:
    - the flags out of the digest (run `20261005-080844Z-34924-000000`,
      five red);
    - the operation kind out of the request (run
      `20261005-080921Z-35754-000000`, two red: the layout pin and the
      vector; the by-hand kind row alone does not discriminate it);
    - the sandbox id out (run `20261005-080923Z-35845-000000`, four red);
    - the nonce out (run `20261005-080926Z-35937-000000`, four red);
    - the length prefixes out (run `20261005-080928Z-36052-000000`, three
      red: the vector, moving-bytes and the layout).
  - *An RSA SSHSIG pair differing only in flags 2 vs 4.* Pinned by
    `an_rsa_sshsig_pair_differing_only_in_the_flags_are_different_requests`.
    DISCRIMINATED by the flags splice (run `20261005-080844Z-34924-000000`).
  - *The forwarded frame is the approved frame.* The fields are borrowed
    from the frame the door forwards. The pin is 6.4c's: the broker's
    `an_allowed_sign_forwards_the_clients_frame_byte_identically` (the P6-21
    door-level addendum).
- **P6-3 — the enrollment file.** Shipped (`8781ba44`,
  `crates/proxenos-daemon/src/approval/enrollment.rs`; the writer is the
  helper's `enroll`).
  - *The directory and the file.*
    - The layout is `<state_dir>/approval/factors/`, one file per factor
      (`macos_secure_enclave.json`).
    - The JSON is strict (`deny_unknown_fields`): `format` 1,
      `factor_kind`, `policy`, `public_key_sec1_hex`, `blob_hex` (non-empty,
      ≤ 4096 bytes decoded), `domain_state_hash_hex` (32 bytes, the 6.0
      amendment) and `created_at` (RFC 3339), all lowercase hex.
    - The helper writes it `O_CREAT | O_EXCL | O_NOFOLLOW` at 0600.
    - The read caps it at 16 KiB and at 16 `*.json` entries (dot-files
      skipped), read in name order.

    Pinned by:
    - `a_valid_file_is_one_factor`;
    - `malformed_contents_are_no_factor` (14 rows, each through `parse` and
      the directory read);
    - `an_oversize_file_is_refused`;
    - `only_non_dot_json_names_are_read_in_name_order`;
    - `every_rejection_reason_has_its_own_log_string`.

    DISCRIMINATED: the policy check removed (run
    `20261005-081257Z-56692-000000`). The real file, as read at mac-dev:
    `format` 1, `factor_kind` `macos_secure_enclave`, `policy`
    `biometry_current_set`, a 65-byte SEC1 public key, a 569-byte blob, a
    32-byte domain-state hash, `created_at` `2026-10-05T20:43:25Z`; mode
    `0600`, owner the operator, in a `0700` directory. The daemon's own
    reader accepted it: the startup line lists it, and the touch driver read
    it through `read_enrolled`.
  - *No symlink; mode and owner checked on the file actually opened.*
    Deviation (amendment below): the file is opened `O_NOFOLLOW |
    O_NONBLOCK | O_CLOEXEC` and checked with `fstat` on that descriptor,
    which must be a regular file, this uid, and no group or other bits.
    The directory is `lstat`ed: a real directory, this uid, and not
    group- or other-writable. Pinned by:
    - `a_symlinked_file_is_refused_even_to_a_valid_target`;
    - `any_group_or_other_bit_is_refused`;
    - `a_file_another_uid_owns_is_refused`;
    - `the_directory_is_checked_before_any_file`;
    - `a_fifo_or_a_directory_entry_is_not_a_regular_file`.

    DISCRIMINATED:
    - no `O_NOFOLLOW` (run `20261005-081208Z-51461-000000`);
    - the file mask `0o007` (run `20261005-081219Z-52480-000000`);
    - no file owner check (run `20261005-081231Z-53486-000000`);
    - the directory mask `0o002` (run `20261005-081246Z-54494-000000`);
    - the directory-type check removed, so a symlinked `factors` dir is
      followed (run `20261005-081346Z-62133-000000`).

    Not spliced: `O_NONBLOCK`, since that splice hangs the FIFO row.
  - *Absent or malformed is NO factor, never a daemon error.* Pinned by
    `an_absent_directory_is_no_factor_and_no_complaint` (an absence: no
    splice) and the malformed table above. What `on` does with no factor
    (`prompt_unavailable`) is 6.4a/6.4c's (P6-15, P6-22).
  - *A present file whose key is invalidated is `approval_failed` at the
    ask.* The daemon cannot see the Enclave. The helper reports `failed
    key_invalidated` before `ready` (a domain-state hash mismatch) or after
    it (CryptoTokenKit −3). The runner pins are
    `each_failed_kind_before_ready_is_that_failure` and
    `each_failed_kind_after_ready_is_that_failure`. The measurement is
    6.0's G3. M6.1 saw the before-`ready` arm live: the DMG's helper read the
    selfhost enrollment as `failed key_invalidated` (P6-3's amendment).
- **P6-4 — the factor-kind set.** Shipped (`1e1dee0d`). `FactorKind` /
  `FACTOR_KINDS` = `[macos_secure_enclave]`, and its one policy
  `biometry_current_set` (`FactorPolicy` / `FACTOR_POLICIES`). Each has one
  `as_str` and an exact inverse (`from_str_exact`). Deviation: the set grew
  three sibling append-only vocabularies the audit appends (6.4a) carry:
  - `FactorRegistration::SeatEnrolled` (`seat_enrolled`);
  - `FactorFailure`'s eight values (`FACTOR_FAILURES`);
  - `helper_may_report`, which withholds `signature_invalid` from the
    helper.

  Pinned by:
  - `the_factor_vocabularies_are_append_only`;
  - `every_vocabulary_string_round_trips_and_nothing_else_parses`;
  - `the_helper_may_report_every_failure_but_signature_invalid`;
  - `an_enrolled_factor_carries_its_vocabulary`.

  DISCRIMINATED:
  - the kind's string renamed (run `20261005-080930Z-36205-000000`);
  - `signature_invalid` made reportable by the helper (run
    `20261005-080932Z-36394-000000`).
- **P6-5 — the `[approval]` config keys.** Shipped (`8781ba44`;
  `crates/proxenos-daemon/src/approval.rs` `Settings::resolve`,
  `config.rs` `ApprovalFileConfig`).
  - *`timeout_secs` ∈ {15, 30, 60, 90}, default 30; an out-of-set value
    refuses startup, naming the key and the set.* The value is read as a raw
    TOML value, so a string, float, bool or array refuses with the same
    message, and the echo is bounded. Pinned by
    `the_approval_table_accepts_exactly_the_set` (absent, each legal value,
    0, 45, 120, −30, 30.0, `"30"`, true, `[30]`, i64::MAX) and
    `a_refused_string_is_echoed_bounded`. DISCRIMINATED: 120 joining the set
    (run `20261005-081359Z-63277-000000`); a default of 60 (run
    `20261005-081412Z-64602-000000`).
  - *`steal_focus` refuses as an unknown key* (O7): `deny_unknown_fields`.
    Pinned by the same table's last row, which was not separately spliced.
  - *File-only.* Pinned by `no_flag_or_env_var_sets_the_approval_keys`.
    DISCRIMINATED at the 6.1 S2 prep, a splice not in session 1's list: an
    `Args` env named `PROXENOS_APPROVAL_TIMEOUT_SECS` (run
    `20261005-081638Z-76640-000000`).
  - *Validated on every platform, never refused for platform, inert without
    a factor.* `Settings::resolve` is not cfg-gated. Off macOS the startup
    line says "no factor on this platform". The table runs on every CI lane
    (run 37277540878: linux, macos, windows). A cfg absence, so no splice.
    The app's key-scoped write surface is unchanged: #440 touched no app
    file.
- **P6-6 — shipping the helper.** Shipped (`dd1ed109`, `95d3a138`; #441
  `0a38c394`).
  - *swiftc in the macOS PR lane; the licence job; README.* The lane runs
    `scripts/build-approval-helper-macos.sh` (ad-hoc, `--identifier
    proxenos-approval --options runtime`, then the check) and the protocol
    smoke. The SPDX job covers `macos/`'s Swift. README's "Building from
    source" names swiftc and the CLT. Accepted by run 37277540878.
  - *Signing in every channel.* `codesign-proxd-macos.sh` signs proxd and,
    beside it, the helper (`--identifier proxenos-approval`, hardened
    runtime, no entitlements), then runs the check.
    `build-app-dmg-macos.sh` places it at
    `Proxenos.app/Contents/MacOS/proxenos-approval`, then signs and checks
    it. The proxd bundle is built by `ci.yml` on main and
    `branch-bundles.yml`'s macOS job. Both build the helper, and
    `package-proxd-bundle.sh` refuses a macOS bundle without `--binary
    proxenos-approval`. The bundle carries the check, the codesign script
    and `proxd.entitlements`, so a checkout-free seat signs and checks at
    install.
  - *Selfhost.* Deviation (amendment below): each build gets its own
    directory, `bin/builds/<sha>/{proxd,proxenos-approval}`, with
    `bin/proxd-<sha>` a relative link. An install signs through the codesign
    script, or verifies a pre-signed bundle with the check. `prune` retires
    a build file by file and then `rmdir`s it. A pre-6.1 bundle installs
    with a warning. Pinned by the S2 prep's run of the stamp/prune harness
    on `9f1e98f0` (with `FIRECRACKER_BUILT` initialized: the harness
    predates the VMM change;
    [`M6.1-selfhost-harness.txt`](results/transcripts/M6.1-selfhost-harness.txt)),
    by the Linux layout table, panoptest run
    `20261005-081032Z-40243-000000`, and in real use by the install that
    took (the header).
  - *The non-Mac stub.* Deviation (amendment below): the runner and reader
    are `cfg(unix)`. Off macOS, `resolve_helper_path()` is `None`, so there
    is no factor. Pinned by `resolve_helper_path_is_the_stub_off_macos`.
  - *The manifest check.* `check-approval-helper-macos.sh` fails unless the
    file is named exactly `proxenos-approval`, is a regular executable file,
    is validly signed with identifier `proxenos-approval` under the hardened
    runtime, and has no entitlements. DISCRIMINATED at `9f1e98f0`: each of
    seven negatives is refused for its own reason (a stamped name, identifier
    `systems.proxenos.approval`, no hardened runtime, proxd's entitlement,
    the signature removed, a symlink, mode 0644), and the ad-hoc build
    passes
    ([`M6.1-p66-negatives.txt`](results/transcripts/M6.1-p66-negatives.txt)).
  - *One real `enroll` and one verified touch from a `branch-bundles.yml`
    run (clause 1).* Run 37279425280 on `9f1e98f0` (CI run 37277540878
    accepted the head); the install that took is the header's
    ([`M6.1-install-2-fixed-selfhost.txt`](results/transcripts/M6.1-install-2-fixed-selfhost.txt)).
    `bin/builds/9f1e98f/proxenos-approval` is present, re-signed by selfhost
    (`Identifier=proxenos-approval`, flags `runtime`, TeamIdentifier
    `ABCDE12345`, a placeholder: the value is redacted here, and the
    record [`M6.1.jsonl`](results/M6.1.jsonl) holds it). `selfhost status`
    reads `approval : helper present
    (builds/9f1e98f/proxenos-approval)`, and after the enroll it reads
    "factor enrolled". The enroll and the touch are P6-1's. The sheet names
    the bare `proxenos-approval` ([`M6.1-touch-sheet.png`](results/transcripts/M6.1-touch-sheet.png)).
  - *The DMG's name (the 6.0 amendment: "6.1 records which, with a
    screenshot").* The DMG was built ad-hoc from `9f1e98f0`
    (`scripts/build-app-dmg-macos.sh`; `Proxenos.dmg` sha256
    `684217e1076d58bd930569a9320dfdb2a83ca3cf357cdffc726c2ac8866616ce`). Its
    `Proxenos.app` (CFBundleName `Proxenos`, icon `Proxenos.icns`, seal
    valid) carries the helper at `Contents/MacOS/` (sha256
    `1874e2f2d0d4617de7f2e5da8574958ca6181afff2a6eae1f5ad9d34bd5f9d4f`,
    ad-hoc, `Identifier=proxenos-approval`). That helper, run from the app,
    signed against a scratch factor it had enrolled itself
    (`sha256:35c9f26d…`) at 20:45:01Z: ready after 22.3 ms, `ok` after
    40.1 s, verify true, the flipped-nonce control false
    ([`M6.1-dmg-sheet-touch.txt`](results/transcripts/M6.1-dmg-sheet-touch.txt)). Its sheet
    ([`M6.1-dmg-sheet.png`](results/transcripts/M6.1-dmg-sheet.png)) names it exactly as the bare
    binary's does: "proxenos-approval is trying to …", "Touch ID to
    continue with proxenos-approval.", the same generic executable badge.
    The hypothesis ("Proxenos" with the app's icon) is REFUTED; the W7
    ruling (2026-10-05) accepts the name as the screenshot shows it, and
    P6-6's amendment records it.

**6.2 — legibility**

- **P6-7 — the comment pointer.**
  - For a key the door lists because a human-in-loop record covers it —
    standing coverage notwithstanding (review F13: a key standing-covered for
    `sshsig` may be human-in-loop-covered for `userauth`) — the identities
    comment names the pointer, and it is TRUE for this sandbox (O6, RULED):
    - where the sandbox can ask (axis `prompt`, a factor enrolled):
      `<fingerprint> proxenos: some uses may need human approval; why:
      /run/proxenos/agent-refusal`;
    - where it cannot (axis `deny`, or no factor):
      `<fingerprint> proxenos: some uses may not be available to this sandbox;
      why: /run/proxenos/agent-refusal`.
    
    The exact texts follow G7. A key only standing records cover keeps
    today's fingerprint comment. *Amended 2026-09-29 (Q06, ruled):* the
    claim is about the KEY ("some uses"), so it stays true for mixed
    coverage and for an operation nothing covers, and the decoration applies
    only at `on` — at `off` and `audit` every key keeps today's fingerprint
    comment.
  - The new comment decoration is inert in 6.2 and wired in 6.4c. Such keys
    can already be listed at `off` or `audit`, where the existing advisory
    filter lists all plain upstream keys (`identities.rs:193-228`).
  - *Pin:* an identities table over posture × axis × factor (no decoration
    at `off` or `audit`; a mixed-coverage key carries it; a FULLY shadowed
    allowance's key carries the "may" hint while its signs go through on
    the standing record with no sheet, R2-Q11): the askable comment only
    where the sandbox can ask, the unavailable one otherwise, none on a
    standing-only key; the comment carries no guest byte.
- **P6-8 — the notice's content.**
  - One line: `proxenos-agent-refusal/1 at=<RFC 3339 Z> reason=<registered>
    key=<fingerprint or -> timeout_secs=<n or -> meaning="<gloss>"`.
  - Every value comes from a registered set or a fixed table; no guest byte
    except the fixed-grammar fingerprint of the key the request named (review
    F19); no free text, no secret. The LATEST refusal of any reason,
    overwritten, per sandbox; a refusal whose line is BYTE-identical to the
    file's (`at=` included, at its 1 s resolution) is coalesced (not
    rewritten), so `at=` is never more than a second stale. *(Corrected at
    the review session: "identical" ignoring `at=` would have kept a run's
    FIRST `at=`, which the flagship's stale-`at=` check would flag. An agent alternating
    keys defeats coalescing — on the VM tiers Q07's latest-value slot then
    collapses the frames — and the general rate is `future/0169`.)*
  - *Superseded in part 2026-12-27 (`future/0214`, after an attended run in
    which a second refusal replaced the operator's decline 9 s later):* the
    file holds one line per (key, reason), the newest first, instead of the
    latest refusal alone, and the gloss of `approval_declined` is re-worded.
    A line's grammar, the content rule and the coalescing are unchanged. The
    run folder grows with it: 17,408,000 bytes. Text: invariants.md, "The
    refusal notice says why, and nothing else".
  - A gloss for EVERY `AGENT_REQUEST_REASONS` member.
  - *Pin:* a completeness test (a registered reason with no gloss fails the
    build); a proptest that no request byte reaches the file; a coalescing
    test (a byte-identical line is not rewritten; the same refusal a second
    later is).
  - *Amended 2026-10-05 (the operator's wording rulings X2, X3, W3 and W4,
    applied by gortyn/6.3's text sub-PR):* the gloss TEXT is the operator's:
    nine re-voiced (§The normative surface), the other 36 kept byte for byte
    (a parse of the table before and after differs in exactly the nine).
    Pinned by `the_glosses_are_the_operators_ruled_words`: the nine
    verbatim, and no gloss says "renew" or "re-issue" (X3).
    *(2026-12-27, `future/0214`: `approval_declined` was ruled on again; the
    pin holds its new words.)* No earlier test
    pinned any of the nine (the golden notice lines carry `key_not_covered`
    and `forbidden_type`, and `notice_tests` pins `prompt_unavailable`), so
    the pin is new. DISCRIMINATED, each run with every earlier gloss and
    notice pin selected and green beside it: `approval_timeout` reverted
    (run `20261005-095451Z-99412-000000`, 16 of 17 green, the new pin red);
    `budget_exhausted` reverted (run `20261005-095524Z-697-000000`,
    likewise); "renew" planted in an unchanged gloss, which only the X3
    guard sees (run `20261005-095551Z-1984-000000`). Each ran on the working
    tree before its commit and was restored byte for byte.
- **P6-9 — delivery, the container tier.**
  - The daemon writes `agent-refusal` into the sandbox's control dir
    (`<state_dir>/sandbox-sockets/<id>`, bound read-only at `/run/proxenos`):
    tmp + rename, `O_NOFOLLOW`, mode 0644. Complete the write, or establish
    that the current line is byte-identical (P6-8), before answering the
    refusal (Q07); setting the VM slot alone is not a container write.
  - *Pin:* two sandboxes, two notices, no crossing; a guest write attempt
    fails (the RO bind); hold the host writer before rename and prove the
    refusal has not yet been answered; on the REAL Linux gate
    (`tools/fleet/remote-gate`), since the privileged tier false-passes on
    macOS.
  - *Residual, recorded 2026-09-30 (the code-complete security review's S9,
    nit — the verifier downgraded it from minor; 6.2's own F7; approved by
    the operator as a residual, no code change):* a notice write already on
    the blocking pool when teardown removes the control dir can land its
    staging file between `remove_dir_all`'s listing and its `rmdir`; the
    `rmdir` then fails (ignored), the rename succeeds, and one notice file
    and its directory stay under the daemon-private
    `<state_dir>/sandbox-sockets/` until the next `reconcile_at_startup`
    wipes it. In the other interleavings the write fails and the door WARNs
    for a sandbox already gone. A microseconds-wide window; no authority,
    functional or cross-sandbox effect (the ids are uuids; the guest that
    would read the file is gone).
- **P6-10 — delivery, the VM tiers.**
  - A new `SandboxControlFrame` tag 18 carrying the line. *Amended
    2026-09-29 (the Codex round's Q07; the operator's ruling — was
    `try_send` on the shared queue):* the outgoing queue is ONE 64-frame
    FIFO shared with exec and PTY (`control_channel.rs:108`), where
    `try_send` drops the NEWEST frame when full and queued notices hold
    exec slots. So the notice goes through a per-sandbox latest-value slot
    (`tokio::sync::watch`) beside the FIFO, and the owner task's `select!`
    (`:320-332`) gains one arm that sends the newest value as tag 18.
    Latest wins by construction, repeated notices collapse, and no notice
    takes an exec or PTY slot; F10's dropped-frame residual is gone. The entrypoint writes
    `/run/proxenos/agent-refusal` with `O_EXCL | O_NOFOLLOW`, a random temp
    name and rename, mode 0644; tag 17's writer takes the same helper.
  - An entrypoint that predates tag 18 logs and ignores it.
  - AVF and Firecracker guest images rebuilt. Hosted macOS CI builds an EMPTY
    AVF image (`ci.yml:362-378`), so AVF delivery is proven on mac-dev or
    fulla; Firecracker CI reads a prebuilt rootdisk on frigg (`:258-272`), so
    it is rebuilt and the runner updated (an operator step) before any
    Firecracker notice test lands; baselines in `docs/build/base-image.md`.
    *Amended 2026-10-05 (approved by the operator): the Firecracker step is
    moot since `1f8d9f52` — CI builds the Firecracker guest per commit and
    the live tier boots it; no runner step.*
  - HCS: no agent door, nothing sent.
  - *Pin:* frame → file on each VM tier; the unknown-tag compatibility test;
    a symlink planted at the temp and final names is never followed; a
    notice flood interleaved with exec traffic (notices consume no FIFO
    capacity, pending notices collapse to the newest value, and the guest
    ends on that value). The shared connection still serializes writes
    (`control_channel.rs:335-340`): the slot does not promise zero delay
    behind a notice already being sent. The control channel still compiles
    and stays dead-code-clean on Windows (HCS sends nothing).
    `M6.2.jsonl` records the notice on AVF and Firecracker; the container
    notice is expressed by P6-9's real Linux gate (§Evidence plan).
  - *Amended 2026-09-30 (the code-complete security review's S8, minor,
    confirmed; approved by the operator,
    [`phase-6-code-security-review.md`](phase-6-code-security-review.md)):*
    the VM tiers' guest `/run/proxenos` tmpfs was still sized for tag 17
    alone (`GUEST_RUN_DIR_TMPFS_BYTES` = `MAX_FRAME_BYTES + 2 * 4096`, 3.3's
    two files, one rounding page each). Tag 18's notice lands on the same
    tmpfs, and a REWRITE stages its sibling page beside the old notice until
    the rename, so near tag 17's ceiling (a `known_hosts` filling the frame:
    4,097 pages of the 4,098) the first notice fit, every later distinct
    notice failed `ENOSPC`, and the first stayed for the sandbox's life: the
    newest notice did not win. Legibility only; the refusal and its row were
    right. The tmpfs is now `MAX_FRAME_BYTES + 4 * 4096` (the notice and its
    staging sibling; the guests' pages are 4 KiB), and the constant's
    rationale names the notice; phase-3's as-built texts (`MAX_FRAME_BYTES +
    2 pages`) record 3.3's sizing. The cmdline token changes value only
    (`16785408` → `16793600`, the same eight digits, so no line length moves;
    the AVF line's live-boot pin swaps the size like its id and nonce). Pinned
    by `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite`
    (`backend::control_host`, Linux): a forked child enters a fresh user and
    mount namespace, mounts a tmpfs exactly as the entrypoint does at the size
    parsed from `guest_run_dir_tmpfs_token`, and writes, through the
    entrypoint's own `publish_run_file` (exported to this one test), the
    largest `known_hosts` the daemon's frame bound admits beside a 450-byte
    stanza, then two distinct notices — the second must land. A host that
    refuses the namespace or the mount, or whose pages are not 4 KiB, says
    `DEFERRED`. DISCRIMINATED on odin's real Linux gate (`tools/fleet/remote-gate
    fast`; the pin cannot run on macOS): at the fix, the pin passed (the run's
    one failure was the Firecracker integration test's own copy of the old
    formula, updated in the same commit); with the pre-fix size spelled back
    everywhere (the constant, that copy, the Firecracker shape's literal
    token), the pin alone went red, `exit 84 … agent-refusal: No space left on
    device (os error 28)`: the second notice's staging sibling, exactly S8.
    Superseded by release-readiness refusal legibility (`future/0214`, #812),
    2026-11-04: the tmpfs also holds the egress refusal notice and a rewrite of
    it, so it is `MAX_FRAME_BYTES + 4 * 4096 + 2 * EGRESS_NOTICE_PAGE_BYTES` =
    16867328, and the cmdline token reads that. The AVF pin's recorded line had
    the token remapped, not re-captured; the live re-capture is owed
    (`owed/release-readiness/t13/55`). Superseded again 2026-12-27
    (`future/0214`): the SSH notice holds one line per key and reason, so the
    tmpfs has room for its largest file twice, and the size is 17408000.

*Close texts (2026-10-05, gortyn/6.2 — legibility. S-a (P6-7, P6-8, P6-9,
and P6-10's host side and entrypoint) was built unattended 2026-09-30 on
sub-PR #442 (`gortyn/6.2-legibility`, merged as `2cd15f5d`); S-b (P6-10's
live evidence, the guest-image baselines and these close texts) was built
unattended 2026-10-05 on sub-PR #512 (`gortyn/6.2-vm-notice`). The
gortyn-arbiter greenlit each plan PROCEED. Evidence
[`results/M6.2.jsonl`](results/M6.2.jsonl). Every splice below ran on S-b's
code head `37d533cb`: S-a's code, merged with main by `ffa479c5`, plus S-b's
two test commits (S-b changed no production code). Each splice was restored
byte for byte with a fresh mtime, and its run was checked to have recompiled
the spliced crate. S-a's own splice runs (on its trees `74a5ef3a` and
`cf1d7971`) are superseded by these. A backticked run id is a panoptest `discriminate` run on
mac-dev (`kind: met`: the pin went red). The Linux splices ran on odin's real
Linux gate (`tools/fleet/remote-gate fast`) and the Firecracker live splices
by hand on odin; each of those is named by its nextest run.*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
with it the notice that proxd wrote as a file on the host.
`a_control_dir_notice_coalesces_only_the_byte_identical_line` went with it;
`a_slot_notice_keeps_the_newest_line_and_coalesces_repeats` is the same check
for a VM. `the_container_notice_is_per_sandbox_readable_and_guest_unwritable`
went too: that the notice arrives is shown by
`live_refusal_notice_reaches_the_guest_and_the_newest_wins`; that the sandbox
cannot write it was true of the container only, since a program in a VM is
root there.
`the_same_refusal_within_a_second_is_coalesced_and_a_second_later_rewritten`,
`a_held_notice_writer_holds_the_refusal_until_the_notice_lands` and
`a_refusals_notice_is_on_disk_when_it_is_answered_and_only_a_refusal_writes`
stay under their names and read the slot that the control channel sends to the
VM (`rr-container-tier-removed-2`). The recorded runs stand.*

- **P6-7 — the comment pointer.** Shipped (`6351b06c`; wired live by 6.4c's
  P6-22). `Coverage` carries `approval: Option<ApprovalKeys>`, the
  human-in-loop keys plus an `ApprovalPointer` (`Askable` or `Unavailable`,
  whose texts are G7's verbatim). At an enforcing posture, the identities
  answer gives every key a human-in-loop record covers (standing coverage
  notwithstanding, F13) the comment `<fingerprint> <pointer>`, with the
  askable text exactly where the sandbox can ask. A standing-only key keeps
  its plain fingerprint, and at `off` and `audit` every comment is plain.
  `covers()` admits the hook's keys, so a request naming an approval-covered
  key reaches the verdict and is never refused `key_not_covered` (P6-22's
  second read). In 6.2 every door passed `None`, so the answers stayed byte
  for byte as before; 6.4c fills the hook. No mechanism differs from the
  spec. The fully shadowed allowance (R2-Q11) is the table's mixed key: it
  carries the hint, and its signs go through on the standing record with no
  sheet by P6-15's standing-first pass (6.4a), not by a pin of 6.2's. Pinned
  by `the_approval_pointer_decorates_human_in_loop_keys_only_where_the_posture_enforces`
  (posture × pointer × coverage; no upstream comment byte reaches the
  answer), `the_pointer_rides_exactly_the_human_in_loop_keys_at_enforcement`
  (proptest) and `a_key_only_an_allowance_covers_reaches_the_verdict_not_key_not_covered`;
  6.4c's `the_listing_runs_in_three_tiers_only_at_enforcement` pins the
  order. DISCRIMINATED: decorating at `off` and `audit` too turns both pins
  red (run `20261005-081933Z-86367-000000`); dropping the decoration (run
  `20261005-081943Z-86803-000000`); `covers()` standing-only (run
  `20261005-081955Z-87263-000000`).
  Superseded in part by release-readiness refusal legibility (`future/0214`,
  #812), 2026-11-04: every key the LOCAL door lists now carries a pointer at
  every posture, so at `off` and `audit`, and for a standing-only key, the
  comment is `<fingerprint>` plus `Unavailable`'s text, not the plain
  fingerprint (the operator's Q5 ruling: some requests are refused at every
  posture). The askable text still rides only where the sandbox can ask.
  Re-verified by splice: the two pins above (runs
  `20261104-231428Z-2129-000000`, `20261104-231441Z-4035-000000`) and
  `the_coverage_table` (run `20261104-231447Z-4338-000000`).

- **P6-8 — the notice's content.** Shipped (`8fd9924d` the gloss table,
  `74a5ef3a` the line and the door's publish; the four approval glosses,
  verbatim from §The normative surface, came in 6.4a's merge `35b87835`).
  `notice_for_row` builds `proxenos-agent-refusal/1 at=… reason=… key=…
  timeout_secs=… meaning="…"` from the request's audit ROW. Only a row whose
  `outcome` is `refused` writes, so an `audit`-posture advisory collapse is
  served and writes nothing. The reason is the row's, consumed and never
  authored, so `capability_denied` keeps its one producer
  (`the_capability_denial_has_exactly_one_producer`). The key is re-parsed
  against the fingerprint grammar, else `-`, and `at=` is the host clock
  floored to the second. `AGENT_REFUSAL_GLOSSES` is a compile-time bijection
  with `AGENT_REQUEST_REASONS` (45 today), each gloss printable ASCII with
  no double quote or backslash. Coalescing is byte-identical, `at=`
  included. Three recorded differences from the spec: at S-b the gloss TEXT
  beyond the PRD's own drafts awaited the operator's re-voice (a text edit
  with no version bump, since the token versions the grammar; ruling Q-C),
  since applied by gortyn/6.3's text sub-PR #513 (`317ead7a`: nine
  re-voiced, 36 kept; this item's 2026-10-05 amendment above); the
  forwarding door and the `proxenos/agent/1` tenant write no notice (ruling
  Q-A), so their six reasons are glossed for the bijection only; and at S-a
  `timeout_secs` was always `-` (F3), which 6.4c's door now fills with an
  ask's effective timeout. Pinned by the const bijection itself (`cargo
  build -p proxenos-audit`) and `agent_refusal_glosses_cover_every_registered_reason`;
  by `only_a_refused_row_writes_and_its_key_must_parse`,
  `no_request_byte_but_the_named_keys_fingerprint_reaches_the_notice`
  (proptest), `a_control_dir_notice_coalesces_only_the_byte_identical_line`
  and `the_same_refusal_within_a_second_is_coalesced_and_a_second_later_rewritten`;
  and live by the daemon-level notice rig (P6-10), which rebuilds every line
  a guest read from its fields and the gloss table and compares it whole.
  DISCRIMINATED: a registered reason with no gloss fails the build
  (hand-run, exit 101, E0080 "AGENT_REFUSAL_GLOSSES must hold exactly one
  gloss per AGENT_REQUEST_REASONS entry"); the key fingerprinted from the
  row's raw bytes instead of parsed (run `20261005-082041Z-89164-000000`,
  both pins red); the trigger on the reason instead of the outcome (run
  `20261005-082049Z-89456-000000`); no coalescing (run
  `20261005-082002Z-87550-000000`, both pins red); coalescing against the
  first line ever written (run `20261005-082010Z-87904-000000`); and the
  live rig's key check, with the door's key dropped to `-` (N3: the AVF
  test red at `sample 0: the notice names the refused request's key`, run
  `20261005-082440Z-95165-000000`).

- **P6-9 — delivery, the container tier.** Shipped (`8d91d661`
  `RefusalNotice::control_dir`; `74a5ef3a` the door publishes before it
  answers, at both refusal sites). The daemon writes `agent-refusal` into
  the sandbox's control directory through a fresh random staging sibling,
  opened `O_CREAT | O_EXCL | O_NOFOLLOW` at 0644 (and `fchmod`ed, so the
  umask is irrelevant) and renamed over the name, never following it. A
  byte-identical line is coalesced. The write completes before the drive
  loop's reply and before the capability site's FAILURE byte. The file is
  absent until the first refusal. One difference from the spec: the pin's
  writer-hold seam compiles under `cfg(any(test, feature = "test-seams"))`,
  not bare `cfg(test)`, because a dependent crate's tests cannot see
  `cfg(test)`; only proxenos-daemon's dev-dependencies enable the feature,
  so no release build and no runtime knob carries it (ruling Q-F)
  (2026-10-26: proxenos-sandbox's own dev-dependencies now enable it too,
  for its own integration binary — owed/release-readiness/t11/03; still no
  release build or runtime knob). The S9
  residual above stands. Pinned by
  `the_container_notice_is_per_sandbox_readable_and_guest_unwritable` (real
  containers on odin's gate: two sandboxes, two notices, no crossing;
  `/run/proxenos` mounted read-only; the guest cannot create, overwrite,
  append to, replace or remove the notice) and by
  `a_held_notice_writer_holds_the_refusal_until_the_notice_lands` (both
  sites) with `a_refusals_notice_is_on_disk_when_it_is_answered_and_only_a_refusal_writes`.
  Observed, not pinned (S-a's F8): the daemon-level notice rig on the
  container tier, run by hand on odin during S-b (the tree S-b committed,
  before a rustfmt pass), found the line already in place at the first read
  after the refused client returned in 25 of 25 samples (that first read
  took 53 µs to 165 µs), as the rename before the answer predicts.
  DISCRIMINATED: the control-directory bind without `ro` (L1, odin
  `remote-gate fast`, nextest run `2231e2c5-4b28-4112-a3c0-0b5c65b073bc`:
  3136 passed and only this pin failed, "/run/proxenos must be mounted
  read-only, got rw,nosuid,nodev"); the drive loop answering before it
  publishes (run `20261005-082019Z-88290-000000`); the capability site
  writing FAILURE first (run `20261005-082030Z-88755-000000`).

- **P6-10 — delivery, the VM tiers.** Shipped: `c947caeb` (tag 18,
  `AgentRefusalNotice { bytes line = 1 }`: the file's exact content, and an
  empty line a fault); `f79007d2` (the entrypoint's ONE hardened writer for
  tags 18 and 17, `publish_run_file`: a random 64-bit staging name from
  `getrandom`, `O_CREAT | O_EXCL | O_NOFOLLOW`, 0644, a rename, with tag
  17's order and empty-file rule kept); `8d91d661` (the per-sandbox
  latest-value slot beside the FIFO and the owner task's arm; on the two VM
  tiers the slot is cleared at create rollback, destroy and both
  supervisors, and every backend's teardown snapshot reports it);
  `cf1d7971` (the pin against the FIFO design Q07 rejected); `3d120b81`
  (the run-dir tmpfs sized for a notice rewrite, S8 as amended above); and
  S-b's `6380baac` (the daemon-level notice rig) and `37d533cb` (the
  Firecracker live pin). HCS sends nothing, because its tier refuses the
  agent directive, and the shared control-channel code stays Windows-clean
  (`scripts/gate.sh win` green in the code head's pre-push). The guests are
  the AVF image built from this tree, `05a57a64…`, and the Firecracker
  archive CI built from the code head, `93f9c7ce…`; both baselines are in
  `docs/build/base-image.md`, dated 2026-10-05.
  Pinned on the host side by
  `refusal_notices_take_no_fifo_slot_and_collapse_to_the_newest`,
  `a_notice_flood_interleaved_with_exec_traffic_ends_on_the_newest`,
  `a_notice_set_before_the_handshake_is_delivered_after_it`,
  `create_rollback_drops_every_pre_start_registration` and
  `agent_refusal_notice_frame_round_trips_and_pins_tag_18`. Pinned in the
  entrypoint (Linux, odin) by
  `publish_run_file_never_opens_an_entry_planted_at_its_staging_name`,
  `publish_run_file_replaces_a_symlink_at_the_final_name_never_following_it`,
  `ssh_client_files_frame_never_follows_a_planted_link`,
  `publish_run_file_works_under_the_armed_in_guest_allowlist`,
  `refusal_notice_frames_install_the_latest_line_and_ignore_an_empty_one`
  and `a_frame_with_an_unknown_tag_is_logged_and_the_loop_keeps_serving`
  (the older-entrypoint compatibility rule). Pinned live, frame → file on
  each VM tier:
  - Firecracker, CI's pin:
    `firecracker::live_refusal_notice_reaches_the_guest_and_the_newest_wins`
    runs in the self-hosted `linux` lane on every push, against the guest
    the same commit builds (CI run 37282886953 on the code head: PASS in
    3.1 s, 6 of 6 live tests passed). A line published through the
    backend's handle arrives byte-identical at 0644 in a guest that held
    none. 64 distinct lines, published one every 5 ms beside an exec
    streaming about 2 MB over the same channel, leave the guest on the
    newest, and no staging file stays.
  - AVF and Firecracker, the daemon-level rig:
    `ssh_e2e::g1_macos::notice_avf_refusal_is_read_in_the_guest_and_its_lag_measured`
    (the `avf` lane, mac-dev) and
    `ssh_e2e::notice::notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured`
    (by hand on odin, since test lanes never embed the micro-VM guest). A
    real proxd armed at `on`, with one grant covering the rig key for
    `sshsig` namespace `git`, refuses an in-guest `ssh-keygen -Y sign -n
    proxenos-notice` 25 times per tier. Every line the guest reads is the
    P6-8 grammar naming that refusal: the row's reason (`no_matching_grant`
    in all 50 samples), the rig key, `timeout_secs=-`, the registered gloss
    read through the table, and an `at=` no earlier than T0 (the host clock
    floored to the second before the request). The upstream agent saw none
    of the refused signs.
  DISCRIMINATED on the host side: the slot never marked seen (`borrow` for
  `borrow_and_update`) stays green, the recorded EQUIVALENT mutant (S-a's
  F1: tokio's `changed()` marks the newest value itself; run
  `20261005-082054Z-89717-000000`, VIOLATED, both slot pins green);
  notices forwarded into the shared FIFO, the design Q07 rejected (run
  `20261005-082102Z-90054-000000`); the handshake dropping the pending slot
  (run `20261005-082117Z-90498-000000`); AVF's create rollback keeping the
  slot (run `20261005-082133Z-91101-000000`). In the entrypoint, one odin
  `remote-gate fast` run (nextest `9ad019d9-85a4-4e7d-9a6e-5f08341f458d`)
  turned each pin red: the staging open following and truncating (L2);
  writing through the final name (L3, which also reddens the tag-18 file
  test that plants the same link); a syscall off the armed allow-list (L4,
  `getcpu`); an unknown frame ending the loop (L6). Live: the entrypoint's
  tag-18 arm dropped (N1) turns the AVF rig red on a guest rebuilt from the
  spliced tree, where the daemon reported `unpacked hash=23ed652b…` and the
  guest console `unexpected inbound frame: …AgentRefusalNotice…` (run
  `20261005-082616Z-97618-000000`), and turns the Firecracker CI pin red,
  run by hand on odin against a guest built there from the spliced tree
  (archive `4d5a00c8…`; nextest `55c857f7-849b-447e-a614-ddbd6df703fc`:
  "the guest reads the published line byte for byte"). N1's Firecracker
  daemon-level leg was dropped, as the arbiter's ruling allows once those
  two are red. The slot not handed to the channel at the handshake (N2)
  turns the AVF rig red after 10 s and 2.08 million polls with no notice
  (run `20261005-082541Z-96723-000000`), and turns the Firecracker CI pin
  red too, run by hand on odin against the CI guest (nextest
  `94e11ab4-4b02-444a-b942-93fe6f74e710`: "the guest reads the published
  line byte for byte").
  *Ruled 2026-10-05 (the operator, D4, the delivery limit): "Test rig,
  flagship re-checks". The notice's delivery lag is MEASURED in the live
  tests (a test daemon, a deliberately triggered refusal, both VM tiers);
  that number is the limit gortyn/6.5's flagship polls for, and the
  flagship re-observes it on the real seat.* The instrument (the
  gortyn-arbiter's ruling QA) is the daemon-level rig, timed on the GUEST's
  clock (`$EPOCHREALTIME`) from the refused `ssh-keygen`'s return to the
  first fork-free read of `/run/proxenos/agent-refusal` that shows the new
  line. Samples run one per host second, so no two lines coalesce. Measured
  on the code head:
  - AVF: mac-dev (Apple M5 Max, macOS 27.0.1), this tree's guest, nextest
    `53938719-9724-46ff-b609-3cdc74b90384`. N = 25: min 55 µs, p50 131 µs,
    p95 147 µs, max 151 µs. The line was already in place at the first read
    in 25 of 25 samples (one poll each). The refused client's own round
    trip took 3.97 ms to 11.5 ms.
  - Firecracker: odin (Linux 7.2.5, x86_64, the VMM v1.16.2), the CI archive
    `93f9c7ce…` embedded, nextest `8110aee4-caee-4d05-b857-0b6bb8cd63a3`.
    N = 25: min 82 µs, p50 94 µs, p95 142 µs, max 146 µs. Already in place
    at the first read in 25 of 25. The client's round trip took 5.71 ms to
    26.5 ms.
  So the notice beat the answer in every sample: each sample measured the
  cost of the first read, never a wait (a read costs about 5 µs; the
  spliced runs above made 2.08 million in 10 s). The limit, by the
  derivation stated before the data (the arbiter's ruling QB), is L =
  max(1 s, the max over both VM tiers × 10, rounded up to a whole second).
  Here 151 µs × 10 = 1.51 ms rounds up to 1 s, so **L = 1 s**. The
  neighbours agree: ×1 (151 µs) and ×3 (453 µs) also round up to 1 s. L
  is the floor, not the data: the floor is the notice's own `at=`
  resolution, and the data sit about four orders of magnitude under it. No
  sample was dropped. The first sample was not the maximum on AVF; on
  Firecracker it was, and the maximum without it is 142 µs. The flagship
  polls until L plus one of its own poll intervals after the refusal
  returns; a notice not visible by then is a finding, and the flagship
  re-observes the lag on the real seat (D4).
  The operator step this item named (rebuild frigg's rootdisk and point the
  runner at it before a Firecracker notice test lands) is moot since
  `1f8d9f52`: CI builds the Firecracker guest per commit, and the live tier
  boots it. At S-b this item's body and the §Evidence plan's tier statement
  still described that step; the operator approved their dated amendment
  on 2026-10-05, and both now carry it.

**6.3 — surfaces**

- **P6-11 — the phone's copy and the tripwire.**
  - `GrantDiff.swift`'s human-in-loop true branch carries decision 8's claims
    in the operator's words; the `FACTOR-COPY-REVIEWED: macos_secure_enclave`
    marker.
  - A Rust gate test scrapes `GrantDiff.swift` and fails if any factor kind
    in the P6-4 set lacks its marker.
  - The ruled edit's commit body carries `assert-bounded-egress.sh`'s FAIL
    output (check 3, `:44-57`, `:205-210`, fails by design).
  - *Pin:* the tripwire, with a splice (a second kind in the set → red).
- **P6-12 — REISSUED and fingerprint chunks.**
  - The phone pairs a revoked and an added record only when their payloads
    differ in nothing but id, window and budget: class, format, seat,
    subject, binding bytes and `human_in_loop` must match. The pair is ONE
    REISSUED row (old → new id, window, budget), for standing records and
    allowances alike. Pair only the existing REVOKED and ADDED partitions:
    a carried id stays CHANGED or unchanged (`GrantDiff.swift:95-124`),
    with CHANGED's field-level rows intact. Preserve an added id's existing
    previously-revoked history on a paired card too (`:31-38`, `:108-112`).
    Fingerprints render in fixed-width chunks of four or eight with no
    layout-inserted character.
  - iOS has no CI lane: the tests run by hand (the xctestrun path), and
    screenshots of a reissue and a chunked fingerprint go in `M6.3.jsonl`'s
    transcripts.
  - *Pin:* unit tests on the pairing rule (only permitted differences →
    paired; a difference in any other payload field → unpaired), including
    identical binding bytes with `human_in_loop` changed from true to false:
    REVOKED + ADDED, never REISSUED; a standing record reissued with a new
    window pairs. Ambiguity (Q09): one clean pair → one REISSUED card; two
    revoked and two added that all match → four unpaired cards; one revoked
    matching two added → three unpaired cards. A same-id edit remains
    CHANGED; a unique pair whose new id was previously revoked retains that
    history. Pin the chunking separately (no character outside the value).
- **P6-13 — the composer's `allowance` subcommands.**
  - `allowance new` (`--uses N` | `--unlimited`, both explicit) and
    `allowance reissue <old-id> --id <new-id>`, over the existing
    `compose-request` path. Reissue never generates an id (Q08); it refuses
    an id already in the installed set and any change but id, window and
    budget. Resolve the old record and check the new id against the
    `--installed-grants` input used by `compose-request`
    (`mesh_root.rs:381-405`); reissue requires that input and an existing old
    id. Omit/add does not relax narrow-only checks on ids carried forward.
  - CI only `cargo check`s the composer (`ci.yml:197-209`), so its tests run
    by hand and are recorded.
  - *Pin:* composer tests for each action and each refusal, including a
    missing installed set, an absent old id, an already-installed new id,
    and a same-id widening still refused by `enforce_narrow_only`.
- **P6-14 — the app cue and the operator docs.**
  - At `audit`, the Grants pane says human-in-loop allowances are
    auto-approved and logged (`GrantsPane.svelte:218`, :426).
  - Docs: enrollment and re-enrollment, allowance authoring (the four
    actions, leading with `--unlimited` — the step-back ruling), the recipe
    axis — including that every `prompt` recipe on a
    seat spends the same allowances, so a recipe for a hostile payload or a
    model under evaluation declares no agent brokering, or `deny` (H2) — the
    notice file for harness authors, and the two runbook lines, in
    `phase-1-grant-arming-runbook.md`: the rollback line in §5 (the rollback
    tiers) — a written `[approval]` key blocks a rollback below `0.29.0`; the
    soak line beside §3 (audit mode) — an `audit` soak drains allowances at
    the harness's unprompted rate (O5) (reviews G10, N8).
  - Docs, one touch per push (Q14, RULED): what an allowance can tell apart
    (key, host, user — never fetch versus push); the two setups (fetch over
    HTTPS with a `pushurl` over ssh; or a standing read-only deploy key for
    fetch and the write key under the allowance, chosen per host alias with
    `IdentityFile` + `IdentitiesOnly`); the key-order trap (a read-only key
    listed first makes a push FAIL rather than ask); and, since an approval
    covers one ssh login (R2-Q09), connection sharing off for the push host
    (`ControlPath none`) and exactly one identity (`IdentitiesOnly yes`, one
    `IdentityFile`). Cooperative setup, not enforcement: a sandbox that
    keeps a connection open rides its one approval.
  - *Pin:* the app's pane test for the cue.

*Close texts (2026-10-05, gortyn/6.3 — surfaces; built unattended overnight
as wave 2b on sub-PR #514 (`gortyn/6.3-surfaces`), beside the Rust text's
sibling #513 (wave 2a) and 6.2 S-b's #512; the plan greenlit PROCEED by the
gortyn-arbiter, whose rulings on the plan and on Q-A to Q-F are in the PR.
Every word applied is the operator's ruling of 2026-10-05 (W1, X1, X4, W6b,
W6c, and W6d's headings and runbook lines); W6a's help text and W6d's guide
body are build-drafted, for the operator's review in the PR. iOS has no CI
lane, so its suites ran by hand on the iPhone 17 simulator (Xcode 27.0) with
the vector directory injected, and its splices are hand-spliced there; the
composer's tests and splices ran by hand too (CI only `cargo check`s the
spike). The runs are in
[`results/transcripts/M6.3-hand-runs.txt`](results/transcripts/M6.3-hand-runs.txt).
Nothing is installed on the phone: the INSTALL, the on-device screenshots and
a look at the Grants pane's reserved height are owed to 6.5.*

- **P6-11 — the phone's copy and the tripwire.** Shipped (`7db37072` the
  copy, `1bb9d163` the tripwire). An ALLOWANCE, an ssh-signing record marked
  human-in-loop, carries the operator's words: "An allowance: each use needs
  a user-verified human approval (today: Touch ID at this seat), asked only
  for sandboxes the owner allowed to ask; each ask spends a use, answered or
  not. Unanswered or declined → refused. Other seats' requests → refused. At
  audit posture: proceeds without asking, logged." An unlimited one drops
  "; each ask spends a use, answered or not" (X1), and its budget row reads
  "Unbounded — asks are not capped; unanswered asks slow down". The branch
  carries `// FACTOR-COPY-REVIEWED: macos_secure_enclave`, and
  `factor_copy_tripwire::every_factor_kind_has_a_reviewed_phone_copy_marker`
  (proxenos-grants' integration binary) fails for any `FACTOR_KINDS` member
  without its whole-line marker in `GrantDiff.swift`; the scrape itself is
  pinned by `the_marker_scrape_reads_only_whole_line_markers`. Deviation
  (arbiter Q-B): the copy is scoped to ssh-signing, the one class a touch can
  satisfy (decision 7), because decision 8 allows no unenforced claim; a
  marked admission or egress record keeps the deny text, still true for it,
  and the plain "Unbounded". The render fixture's egress row (:72, in the
  wording sheet's pin note) is unchanged, and a sixth card, a finite
  ssh-signing allowance, pins the finite text. Each phone commit's body
  carries `assert-bounded-egress.sh`'s check-3 FAIL naming `GrantDiff.swift`
  alone. *Proved to discriminate:* the tripwire, with a second kind
  (`yubikey_piv`) spliced into `FACTOR_KINDS`, panoptest `discriminate`
  `20261005-103553Z-62680-000000` at `1bb9d163`, `kind: met`, the one
  selected test failing with `["yubikey_piv"]` missing (before `7db37072`
  the same test failed with `["macos_secure_enclave"]`). On the simulator,
  the copy never applying (s1) turned
  `anAllowanceCarriesTheOperatorsCopyAndOtherClassesKeepTheDenyTruth` and
  `RenderFixtureConformance` red, and the copy on every class (s2) turned
  those two and `humanInLoopRendersTheDenyTruth` red. Screenshots, rendered
  on the simulator from the app's own card views:
  [`M6.3-allowance-finite.png`](results/transcripts/M6.3-allowance-finite.png),
  [`M6.3-allowance-unlimited.png`](results/transcripts/M6.3-allowance-unlimited.png),
  [`M6.3-egress-marked-keeps-deny.png`](results/transcripts/M6.3-egress-marked-keeps-deny.png).
- **P6-12 — REISSUED and fingerprint chunks.** Shipped (`9e6c0dd5` the
  chunks, `1822377f` REISSUED, `24971187` the card views and the screenshot
  harness). Key and destination host-key rows take a `fingerprint` emphasis:
  `GrantCard.fingerprintChunks` returns the `SHA256:` prefix, then chunks of
  four (arbiter Q-D, within the PRD's "four or eight"), and `ChunkFlow` lays
  each out as one unbreakable text, so a line breaks only between chunks and
  nothing is drawn that the value does not hold. REISSUED pairs only the
  REVOKED and ADDED partitions, by `GrantDiff.reissueKey`: the record's
  canonical signing bytes from the signer's own FFI builders, with exactly
  `grant_id`, `not_before_unix`, `expires_at_unix` and `use_count` replaced
  by fixed placeholders (`use_count` absent), so format, class, seat,
  subject, binding and `human_in_loop` are all compared, rendered or not.
  The phone stores no record bytes; the arbiter ruled (Q-A) that deriving
  them at render time through the signer's builders meets the wording
  ruling's Q1 condition, and a record whose key cannot be derived never
  pairs, with no fallback. Only a key unique on both sides pairs (Q09). The
  section is "Reissued by this ceremony (N)", between REVOKED and the
  additions; its card is the new record's card plus `grant_id`,
  `not_before`, `expires_at` and `use_count` `old → new` rows in CHANGED's
  pattern (arbiter Q-E: raw values, so 0131's raw-seconds item stays open;
  the marker ↻ in blue); the approve button counts "N reissued"; a paired
  added id keeps its history row. `MeshCertFFI.swift` and
  `CeremonyEngine.swift` are byte-unchanged and the engine never reads the
  partitions, so what is signed does not change. Pins: `GrantReissuePairing`
  (a clean pair per class; a standing renewal; every other field, each
  binding dimension included, unpairing with both keys derivable;
  `human_in_loop` true → false as REVOKED + ADDED; 2×2, 1×2 and 2×1 groups
  unpaired beside a clean pair; a same-id edit staying CHANGED; the history
  kept; an underivable key never pairing; the title) and
  `fingerprintsChunkInFoursWithNothingOutsideTheValue`. *Proved to
  discriminate* on the simulator, by hand-splices of `GrantDiff.swift`:
  chunks of five (s3) and a chunk carrying a space (s4) turned the chunk test
  red; the budget left unmasked (s5) the clean-pair, ambiguity and title
  tests; `human_in_loop` left out of the key (s6) `everyOtherFieldUnpairs`
  and the true → false test; an ambiguous group pairing its first match (s7)
  `ambiguousGroupsStayUnpaired` and the existing
  `theApproveTitleCarriesTheCounts`; a placeholder window the builders refuse
  (s8) the clean-pair test and five others; the history dropped (s9)
  `aPairedAddedIDKeepsItsHistory`; reissues left uncounted (s10) the
  clean-pair and title tests. Screenshot, rendered on the simulator:
  [`M6.3-reissued.png`](results/transcripts/M6.3-reissued.png).
  *Amended 2026-10-05 (the gortyn/6.3 Codex review, GPT-6 Astra):* The
  carried-id partition had two pre-existing display-comparison collisions:
  Swift's synthesized equality hid different UTF-8 spellings of a Unicode
  value as unchanged, and comma-joined members could hide a binding change
  from the field rows. Carried ids now classify from byte-faithful field
  changes. Diff members containing separators are quoted, quotes and
  backslashes escaped, and non-ASCII scalars spelled explicitly; provider
  scopes retain every flag and value. The new card still renders verbatim.
  Pairing remains exclusively the FFI-derived key, with no field fallback.
  Pins: `aSameIDUnicodeByteChangeStaysVisibleBesideAReissue` (the changed
  count, exact old/new scalars and an independent reissue) and
  `sameIDBindingChangesCannotCollideThroughDisplaySeparators` (users,
  namespaces, models and scope boundaries). Both use records accepted by
  the real request decoder and establish different FFI signing keys.
  *Proved to discriminate:* restoring `b4722909`'s `GrantDiff.swift` with
  these pins present produced assertion failures in both tests on the
  iPhone 17 simulator; the original nine pairing tests passed. The fixed
  file was restored and its SHA-256 matched before the passing control run.
  The four signing files named by the review brief are byte-unchanged.
- **P6-13 — the composer's `allowance` subcommands.** Shipped (`1a998829`).
  `mesh-root allowance new` and `allowance reissue <old-id> --id <new-id>`
  edit the grants manifest, write it to `--out` (create-new) and re-read it
  through `parse_grants_manifest`; the ceremony is then composed with
  `compose-request --grants <out>`, unchanged. `new` takes W6a's binding
  flags, `--uses N` XOR `--unlimited` with no default, and the build-drafted
  `--seat`, `--subject-user`, `--not-before` and `--expires-at` (arbiter
  Q-C). `reissue` requires `--installed-grants` and copies the installed
  record, letting only the window and the budget change (each kept when
  unstated); it refuses an absent old id, an installed or listed new id, and
  a manifest that edits the old record, self-checks the masked payloads, and
  then runs `enforce_narrow_only` over the result. Twelve tests, run by hand
  (12 passed), and an end-to-end run of the built binary: two allowances
  composed into one v5 request, a reissue against the committed signed
  `grant-set-v1.bin`, and five refusals. *Proved to discriminate* by
  hand-splices of `allowance.rs`, each recompiled and restored: the
  installed-new-id refusal removed (c1), `enforce_narrow_only` skipped (c2),
  the manifest-edit refusal removed (c3), a silent `--unlimited` default
  (c4) and `--installed-grants` made optional (c5) each turned exactly its
  pin red. The masked self-check has no test that reaches it: a v1 installed
  record always re-encodes to its own bytes (one format, canonical
  bindings), so it is defense in depth.
- **P6-14 — the app cue and the operator docs.** Shipped (`b394d49d` the
  cue, `07661945` the docs, `e119d99e` the guide's re-read fixes). The
  Grants pane's caveat paragraph carries W6c's sentence verbatim, and its
  reserved height grew from five lines to eight (`7.5em` to `12em`), scaled
  from the earlier five-line measure, not re-measured (a look at the
  narrowest pane is owed). The pane test
  `frontend_tests::the_grants_pane_caveat_names_touch_id_allowances_at_each_posture`
  pins the sentence and the reservation. `docs/user/touch-id-approval.md`
  carries W6d's seven headings over a build-drafted body: enrollment and
  re-enrollment, the timeout set, the recipe axis with H2's warning that
  every `prompt` recipe spends the same allowances, the four actions leading
  with `--unlimited`, never reusing a grant id (R2-Q08), what an allowance
  can tell apart (Q14), the two one-touch-per-push setups, the key-order
  trap, `ControlPath none` with one identity (R2-Q09), the notice for
  harness authors, the postures and rolling back; the strings #513 lands are
  quoted as ruled and marked. Its window examples read the clock once:
  measured with the built `mesh-root`, a 90-day window composes and one
  second more is refused, which two separate clock reads could produce. The
  two runbook lines sit in `phase-1-grant-arming-runbook.md` §3 and §5,
  verbatim. Deviation: no changelog fragment for the cue (W5 ruled the
  release's lines and none covers it), listed for the operator. *Proved to
  discriminate:* the pane test, with the sentence dropped from the caveat
  (panoptest `discriminate` `20261005-110233Z-7443-000000`) and with the
  reservation put back to `7.5em` (`20261005-110252Z-7953-000000`), both at
  `24971187`, `kind: met`, the one selected test failing each time.

**6.4a — the verdict vocabulary, inert**

- **P6-15 — the SelfSeat approval entry.**
  - Beside `verify`, used only by the local door, sharing `candidates()`:
    standing uncounted, then standing counted, then human-in-loop; "needs
    approval" UNSPENT when only human-in-loop remains; under the permit, the
    spend and "spent, pending approval". `Verdict` and every other caller are
    unchanged. The call under the permit is FRESH against the live set;
    nothing from classification is carried but the enqueue deadline (Q04).
    Two more reads: a CLASSIFICATION under the permit, before any helper
    starts, which is the entry's own standing-first pass — it spends counted
    standing records as today and never the allowance, and an exhausted or
    erring standing record falls through (R2-Q01, R3-Q01); and, after the
    answer, the verifier's full NON-spending check of this operation against
    the spent record (membership, scope, subject, seat, window, binding) in
    the live context (R2-Q02).
  - The post-answer check keeps `GrantPlane`'s context assembly and the
    verifier's order (`grant_plane.rs:617-633`, `verify.rs:617-699`): an
    unknown owner is `subject_user_unknown`; a missing or invalid local
    membership is `subject_seat_not_member` (SelfSeat has no peer membership
    gate). A stale installed set is `grant_set_stale`, a wrong OUTER seat
    scope is `grant_set_scope_mismatch`, and no installed set is
    `no_grant_set`. For the spent id only, a missing record, wrong class,
    record seat or subject, a not-yet-open window, or a binding that no
    longer covers this operation is `no_matching_grant`; an ended window
    is `grant_expired` only if that record otherwise covers this operation.
    A covering current record over the class window ceiling is
    `class_window_exceeded`. The verified factor satisfies `human_in_loop`;
    this check neither spends nor selects another record. Reuse the
    predicates; the existing `covered()` is not this check, since it skips
    staleness and rejects human-in-loop records (`verify.rs:713-748`).
  - The daemon reaches this entry through `GrantPlane`; it never assembles
    its own `VerifyCtx` or configured-versus-effective staleness policy.
    Preserve the context anti-fork in `invariants.md` §Factor-signed grant
    plane (`:4962-4975` at `7f86d69b`).
  - "Off" is structural, not a feature flag (review F14): the entry takes the
    set of enrolled factors, and 6.4a wires no enrollment reader, so the set
    is empty and a human-in-loop-only request answers `prompt_unavailable`
    exactly as today; no flag lingers after 6.4c.
  - *Pin:* every existing `verify_table` row unchanged; new rows for the
    order; each post-answer failure above with its exact reason, including
    wrong local membership versus wrong outer scope and a changed binding
    versus expiry; the splice: an empty factor set ⇒ `prompt_unavailable`.
- **P6-16 — the four reasons, local-only.**
  - `approval_timeout`, `approval_declined`, `approval_failed`,
    `approval_withdrawn` (O1) in `DenyReason` + `as_str` + specificity,
    `GRANT_DENIAL_REASONS`, `AGENT_REQUEST_REASONS`, the proto comment
    ("exactly the twelve" → sixteen), the broker's REASONS lists; every count
    re-derived (41 → 45 registered).
  - The relay gate refuses them from a peer (a second scrape-proved set);
    the relay-accepted set stays 36.
  - *Pin:* the scrape tests; a remote `approval_declined` or
    `approval_withdrawn` relays as `unregistered_refusal_reason`.
- **P6-17 — the audit appends.**
  - Decision 3's fields on both payloads (the explicit `human_in_loop` marker
    included; `approval_steal_focus` dropped by O7); `grant_id` and
    `optional bool counted` and `optional uint32 approval_backoff_secs` (H2)
    on `grant.denied`, and `optional bool approved` there (R2-Q05), and
    `optional string factor_failure` there (*added 2026-09-29, the 6.0
    session's ruling*: present exactly on `approval_failed` rows, from
    its append-only set). Presence
    is explicit where zero is a meaningful value; `counted` is absent on a
    `ledger_unavailable` (Q01). Kinds stay 60.
  - *Pin:* the proto tests, including a denial whose `counted` round-trips
    ABSENT (never read back as `false`), and `approved` present only on an
    approved-then-lapsed denial — an exhausted or erring spend after
    readiness carries factor fields with `approved` absent;
    `proto_audited_markers_match_registered_kinds` stays green at 60.
- **P6-18 — the tag-28 axis and the recipe field.**
  - Tag 28 gets its own message: `approval` (`deny | prompt`), absent =
    `deny`; the `Attenuable` order `deny < prompt`.
  - Recipe field 27: absent = `deny`; `prompt` refused without
    `agent_brokering` and beside `agent_forward_target`; the old-descriptor
    hash pin. `recipe_launch` pre-issues tag 28 with exactly the recipe's
    value.
  - O2's read is part of this item: the existing capability check's pass
    reports the held grant (or its axis) from the same judgment. Its
    constructor stays private; no second engine check or later `get()` read.
  - Raw create preserves the supplied capability's axis. Its mount carries
    a capability ID, not a second approval value (`sandbox.proto:103-110`);
    `check_supplied_capability_value` checks ownership and the grant's
    value (`sandbox_create.rs:140-169`, `:641-659`). Presence admits either
    rung, but a `deny` grant cannot satisfy a `prompt` requirement or
    attenuate to `prompt`. The door reads the held rung via O2; create must
    not substitute the recipe default or upgrade a supplied `deny`.
  - *Pin:* proptest + table twins of the order; an old blob decodes to
    `deny`; the recipe codec tests; the pre-issue test; one capability check
    yields the rung it judged, without a probe denial or a later-read race;
    raw-created sandboxes with `deny` and `prompt` preserve those values,
    and `deny` cannot satisfy or attenuate to `prompt`.
- **P6-19 — the tenant, unchanged.**
  - A peer's request never reaches the approval entry; prompt-only keys stay
    withheld from peers; `retains_key` stays standing-only.
  - *Pin:* the tenant tests, and the splice: route a peer to the approval
    entry → red.

*Close texts (2026-09-30, gortyn/6.4a — the verdict vocabulary, INERT; built
unattended overnight on sub-PR #443 (`gortyn/6.4a-verdict`), the plan greenlit
PROCEED by the gortyn-arbiter, whose rulings on calls A–G are in the PR.
Evidence [`results/M6.4a.jsonl`](results/M6.4a.jsonl), one object per file, so
6.4b and 6.4c keep their own (`M6.4b`, `M6.4c`); the `M6.4` mentions further
down read as the range. Splice run ids: panoptest `discriminate` runs on the
code head `2fe67f10`, each `kind: met`, each run's failing set checked
against the tests it names; after that head, `33306fa5` added one audit test
row and the splices' shrunk proptest seeds, and no production code changed.
Q1 is answered in P6-15, Q2 and Q4 in P6-18, Q3 in P6-17.*

- **P6-15 — the SelfSeat approval entry.** Shipped (`38e887e3`; the door's
  wiring `b232a3db`; a rustdoc fix `2fe67f10`). `verify`'s candidate loop is
  lifted, unchanged in behaviour, into ONE private walk that `verify` and the
  entry share, so the two cannot disagree about gates, eligibility, order or
  spends, and "an empty factor set answers exactly as `verify`" holds by
  construction. Q1: new types beside `Verdict`, which keeps its production
  matches untouched. `SelfSeatSign { key_fp, kind }` has no requester field,
  so a peer's request cannot be expressed to the entry.
  `self_seat_verify(&SelfSeatSign, &VerifyCtx, &dyn GrantLedger,
  &[EnrolledFactor]) -> SelfSeatVerdict` (`Standing { grant_id, counted }`,
  `NeedsApproval`, `Deny(SelfSeatDenial)`) is the standing-first pass for BOTH
  classification reads, before the queue and under the permit: it spends
  counted standing records as `verify` does and never an allowance.
  `self_seat_spend(..) -> ApprovalSpend` (`Standing`, `Pending { grant_id,
  counted }`, `Deny`) is the fresh spend-last call (Q04): nothing carried from
  classification, allowances unlimited first then counted by id, the spend's
  own result first (R2-Q03). `self_seat_recheck(&SelfSeatSign, &VerifyCtx,
  grant_id) -> Result<(), DenyReason>` is the post-answer check (R2-Q02):
  synchronous, non-spending, the spent id only, in `verify`'s order and
  reasons. `SelfSeatDenial { reason, grant_id }` names the record whose spend
  produced `budget_exhausted` or `ledger_unavailable` (Q01's `grant_id`).
  `GrantPlane::{self_seat_verify, self_seat_spend, self_seat_recheck}`
  assemble the ONE context; the daemon builds no `VerifyCtx`. The set is 6.1's
  `proxenos_grants::approval::EnrolledFactor`. Differs from the spec in three
  decided details. The local door is already ROUTED through the entry with
  an empty set (`NO_ENROLLED_FACTORS`; arbiter call A): the routing keys on
  the requester TYPE, never on whether a snapshot came with the request, and
  `NeedsApproval`, unreachable while the set is empty, maps to
  `prompt_unavailable`. `candidates()`'s expired list now carries each
  record's id, so the recheck's `grant_expired` is for the spent id only. The
  two classification reads are one function called twice. Pinned by
  `verify_table` (every row unchanged); `self_seat_table` (22 cases: the
  order, the fall-throughs, the spend call, and each recheck reason,
  including a lost seat against a misaddressed set and a narrowed binding
  against an expired window); `self_seat_proptest` (512 cases, three
  properties against an independent oracle: with no factor the entry IS
  `verify`, reasons and ledger counts alike; the classification and the
  spend call match the oracle); the plane's
  `the_self_seat_entry_answers_in_the_planes_context`,
  `the_self_seat_entry_denies_before_any_context_like_verify` and
  `the_self_seat_entry_reads_the_effective_staleness_ceiling`; and the door's
  `the_seats_own_allowance_only_request_is_prompt_unavailable_as_before`.
  DISCRIMINATED: an empty set treated as askable, in the classification
  (run `20260930-102251Z-88716-000000`) and in the spend call (run
  `20260930-102300Z-89005-000000`); the classification spending the
  allowance (run `20260930-102309Z-89231-000000`); the recheck skipping
  staleness (run `20260930-102318Z-89453-000000`), choosing by coverage
  instead of by id (run `20260930-102327Z-89746-000000`), calling an
  uncovered expired id `grant_expired` (run
  `20260930-102350Z-90488-000000`), and ignoring the class ceiling (run
  `20260930-102357Z-90692-000000`); the spend call taking counted
  allowances first (run `20260930-102333Z-89963-000000`) and skipping
  standing-first (run `20260930-102342Z-90182-000000`). The door's routing
  through the entry cannot be observed while the set is empty, by
  construction.
  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-Q04):*
  the operator authorized repairing the two older callers here. Inference
  egress and SSH admission already detached verification, but left the row
  on the caller's future. Cancelling that caller during a successful counted
  spend lost its row, contradicting the grant-plane invariant's detached
  verdict guarantee. Each task now owns verification through the audit
  append; policy, posture and the absence of approval fields are unchanged.
  Pins: `a_cancelled_egress_caller_keeps_the_completed_spends_row` and
  `a_cancelled_admission_caller_keeps_the_completed_spends_row` cancel and
  join the caller during a held spend, then require its one completed spend
  and one counted row. DISCRIMINATED: restoring the old production paths
  loses both rows (run `20261001-050550Z-15030-000000`, two selected, two
  failed). Both files restored byte for byte. This is the operator's scoped
  cancellation repair, not a widening of the approval entry.

  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-F02):*
  `SelfSeatDenial` also carries `human_in_loop`, present exactly when it
  names a spending record. The shared walk retains that record from the
  context it judged and returns its id and mark together. The daemon's
  three approval-denial sites now use that mark. As built, they reread the
  live set after the ledger await: replacing an allowance with a standing
  record at the same id could record `false` for an allowance's failed
  spend; removing it could erase the mark. Both contradict decision 3's
  "deciding candidate" and P6-20's call D. The pin
  `a_denial_keeps_the_deciding_records_mark_across_replacement` holds an
  erring or exhausted spend while a newer set flips the mark or removes
  the record, at `on` and `audit`; it also covers a standing denial under
  the permit. The self-seat table now asserts the mark alongside each
  denial. DISCRIMINATED: restoring the daemon's live-set reread yields
  `Some(false)` instead of `Some(true)`, run
  `20261001-043002Z-77664-000000` (one selected test, one failure). Restored
  the file byte for byte. No decision, reason, wire or spend-order change.

- **P6-16 — the four reasons, local-only.** Shipped (`4fefc253`, `b75b2da4`;
  the glosses in the merge `35b87835`). `DenyReason::{ApprovalTimeout,
  ApprovalDeclined, ApprovalFailed, ApprovalWithdrawn}` (`approval_timeout`
  … `approval_withdrawn`) rank in `specificity`'s cosmetic group: the verdict
  never accumulates them, since the ask decides them after it.
  `GRANT_DENIAL_REASONS` 12 → 16, `AGENT_REQUEST_REASONS` 41 → 45, the proto
  comment "exactly the sixteen", the broker's REASONS 34 → 38 and its
  sixteen-row deny table, `mesh_agent.rs`'s budget arithmetic (45 × 4 × 2 ×
  1440), and every prose count in `invariants.md` and
  `.claude/rules/mesh.md`. `proxenos_audit::LOCAL_ONLY_REASONS` (the four) is
  the second exclusion list, read by BOTH peer-reason relays: the agent relay
  gate still accepts 36 of 45 (45 − 5 door-authored − 4 local-only). 6.2
  merged first, so the merge added the four `AGENT_REFUSAL_GLOSSES` entries
  verbatim from §The normative surface (`approval_failed` as the 6.0 session
  amended it). Differs from the spec: the tag-102 ssh-dial relay
  (`relayable_deny_reason`) refuses the four too, the ruled local-only
  property applied at a second relay the PRD did not enumerate (arbiter call
  B). Admission never prompts, so a target's `approval_*` is a lie; that
  relay still passes exactly gortyn/1.1's twelve, and `invariants.md` and
  `.claude/rules/mesh.md` state the rule, not only the count. The set lives in
  `proxenos-audit`, so the two relays read one const (call C). Pinned by
  `local_only_reasons_are_exactly_the_approval_outcomes` (the set equals the
  `approval_*` arms of `DenyReason::as_str`, scraped, and `verify.rs`'s
  production code constructs none of them), `the_relay_gate_table`,
  `a_remote_approval_outcome_is_recorded_as_unregistered_never_as_a_decision`,
  `refused_reason_relay_is_registry_gated` (the four become the fixed token;
  exactly twelve relay),
  `the_relay_gate_excludes_exactly_the_reasons_this_door_authors` (the width,
  36), and 6.2's compile-time gloss bijection with its twin
  `agent_refusal_glosses_cover_every_registered_reason`. DISCRIMINATED: the
  agent gate's exclusion dropped (run `20260930-102403Z-90882-000000`, the
  end-to-end pin; run `20260930-102920Z-96381-000000`, the gate table; the
  width scrape stays green under it by design, since it pins the partition,
  not the gate); the dial relay's exclusion dropped (run
  `20260930-102410Z-91160-000000`); a local-only set without
  `approval_withdrawn` (run `20260930-102418Z-91362-000000`); `verify`
  constructing an approval reason (run `20260930-102438Z-91788-000000`); and
  a reason without its gloss, which fails to compile (`E0080`, the
  bijection's own message).
  *Amended 2026-09-30 (the code-complete security review's S12, nit,
  confirmed; approved by the operator):* "BOTH peer-reason relays" means
  both REGISTRY-GATED relays of a peer's refusal reason: the agent relay gate
  and the tag-102 dial relay, which is where `invariants.md` already scopes
  it. Two peer-refusal paths consult no registry and so not this list
  either: the a2a peer-audit refusal (an IPC error message, "the serving seat
  refused: …") and the fleet inference dial (a WARN line and the error body,
  "peer refused: …"). Both predate the phase, print the peer's own words
  attributed to the peer, and write nothing to this seat's chain, so no ruled
  property breaks; `LOCAL_ONLY_REASONS`' rustdoc said "every relay", and now
  names the two gated relays and the two ungated paths. Doc only; no pin.
  *Dated note 2026-12-23 (`future/0284`; `rr-ssh-port-owner-2`,
  `rr-ssh-port-owner-3`):* the counts above are this close's own.
  `target_service_unverified` has joined since: 17 denial reasons, 39 of the
  broker's, 46 registered, 37 of them accepted by the agent relay gate, and
  thirteen passed on by the tag-102 relay. *2026-12-25 (coordinator-roles part
  1; `rr-operator-e1-name-2`):* with `no_capability_key` the five are 18, 40,
  47, 38 and fourteen.
- **P6-17 — the audit appends.** Shipped (`514ec550`; one test row
  `33306fa5`). Q3, the next free numbers on each payload:
  `GrantAllowedPayload` 7 `optional bool human_in_loop`, 8 `string
  factor_kind`, 9 `string factor_policy`, 10 `string factor_key_fp`, 11
  `string factor_registration`, 12 `optional uint64 approval_wait_ms`, 13
  `optional uint32 approval_timeout_secs`; `GrantDeniedPayload` the same
  seven at 8–14, then 15 `string grant_id`, 16 `optional bool counted`, 17
  `optional uint32 approval_backoff_secs`, 18 `optional bool approved`, 19
  `optional string factor_failure`. The four factor strings and `grant_id`
  are plain, since `""` is never a legal value; a measured 0 ms wait is
  meaningful, so `approval_wait_ms` is `optional`. No `approval_steal_focus`
  (O7). Kinds stay 60. No existing row literal sets a new field, so every row
  6.4a writes is byte-identical to today's; the test client renders the new
  fields with their presence (`null`, never a default). Differs from the
  spec: nothing. Pinned by
  `grant_approval_fields_round_trip_with_their_presence` (a
  `ledger_unavailable` denial's `counted` round-trips ABSENT; `approved`
  exists only where set; an exhausted spend after readiness keeps its factor
  fields with `approved` absent),
  `a_row_without_approval_fields_is_the_pre_phase_6_row`,
  `decode_payload_renders_grant_verdict_kinds`,
  `proto_audited_markers_match_registered_kinds` (60), and the door's
  full-row equality. DISCRIMINATED: the renderer reading an absent `counted`
  as `false` (run `20260930-102504Z-92304-000000`); a 6.4a verdict row
  gaining an approval field (run `20260930-102526Z-92723-000000`).
- **P6-18 — the tag-28 axis and the recipe field.** Shipped (`02d2a322`, the
  axis; `6102cf54`, recipe field 27 and the app's carry; `7f61d8cf`, the
  CLI). Q2: tag 28 is `AgentBrokeringGrant agent_brokering = 28`, in place,
  with `enum AgentApprovalProto { AGENT_APPROVAL_DENY = 0;
  AGENT_APPROVAL_PROMPT = 1; }` and `AgentApprovalProto approval = 1`, no
  `optional`: absent and `deny` are ONE meaning, so zero is the answer, not a
  default hiding one. A `deny` grant encodes byte-identical to the legacy
  unit blob, an old blob decodes `deny`, and an unknown rung fails decode
  CLOSED. `CapabilityGrant::AgentBrokering { approval: AgentApproval }`,
  `deny < prompt`; `grant_kind_str` is unchanged. Q4 (O2), just the axis:
  `CapabilityCheckPass::agent_approval() -> Option<AgentApproval>` reports
  the HELD grant's rung from the one judgment; the constructor stays private
  (the `compile_fail` doctest follows the new field), with no probe and no
  later read. Recipe field 27, `proxenos.capabilities.v1.AgentApprovalProto
  agent_approval = 27`: `deny` encodes ABSENT, so every existing
  `content_hash` holds; `prompt` is refused without `agent_brokering` and
  beside `agent_forward_target`, and an unknown rung at decode, by the
  daemon at registration and not only client-side. `recipe_launch`
  pre-issues exactly the recipe's rung; raw create requires presence, which
  either rung satisfies, and keeps the supplied capability. The app carries
  the axis in `RecipeView` for round-trip fidelity, with no editor control
  (call E); `recipe register --agent-approval deny|prompt`; a CHANGELOG line
  saying it is inert until the phase lands. Differs from the spec: nothing
  beyond the Q2 and Q4 answers. Pinned by
  `the_tag_28_axis_is_in_place_and_every_old_reading_narrows`,
  `the_approval_rung_strings_are_one_mapping`,
  `the_agent_approval_axis_orders_deny_below_prompt` and
  `either_agent_approval_rung_is_incomparable_across_variants` (the table),
  `agent_approval_axis_is_a_total_order_with_deny_at_the_bottom` (the
  proptest),
  `one_presence_check_reports_the_held_approval_rung_without_a_probe`,
  `a_deny_grant_neither_satisfies_nor_attenuates_to_prompt`,
  `a_descriptor_without_field_27_decodes_deny_and_hashes_unchanged`,
  `decode_refuses_an_unknown_approval_rung`,
  `encode_rejects_invalid_descriptor`,
  `register_refuses_an_approval_rung_no_door_could_ask_over_the_wire`,
  `a_launch_preissues_exactly_the_recipes_approval_rung`,
  `a_raw_create_preserves_the_supplied_approval_rung`,
  `recipe_editor_preserves_an_approval_rung_it_does_not_touch`, and the
  CLI's `parses_recipe_register_with_an_agent_approval_rung` and
  `register_approval_lands_as_declared_and_refuses_where_nothing_can_ask`.
  DISCRIMINATED: `deny` attenuating to `prompt` (run
  `20260930-102547Z-93084-000000`); an unknown grant rung decoded as `deny`
  (run `20260930-102607Z-93437-000000`); the pass reporting the REQUIRED
  rung (run `20260930-102625Z-93782-000000`; the raw-create pin stays green
  under it, since it reads the stored grant); raw create requiring `prompt`
  (run `20260930-102646Z-94139-000000`); the launch pre-issuing `deny` for a
  `prompt` recipe (run `20260930-102707Z-94535-000000`); a `prompt` recipe
  without brokering admitted (run `20260930-102727Z-94884-000000`); an
  unknown recipe rung decoded as `deny` (run
  `20260930-102737Z-95081-000000`).
  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-F03):*
  the old-descriptor hash pin compared two hashes computed by the current
  implementation. Prefixing both hash inputs with the decoded approval rung
  changed every historical hash while the pin stayed green. The same named
  pin now also decodes a fixed descriptor encoded with the schemas at
  `993236b4`, checks exact re-encoding, and checks its independently fixed
  SHA-256. The binary fixture and its textproto input are kept together in
  `crates/proxenos-recipes/tests/vectors/`. Production behaviour is unchanged.
  DISCRIMINATED: prefixing the hash input with `agent_approval.as_str()`
  fails the historical hash assertion (run
  `20261001-043744Z-85324-000000`, one selected test, one failure); the
  original test passed that same splice. Restored byte for byte.

- **P6-19 — the tenant, unchanged.** Shipped (`b232a3db`). The tenant keeps
  `verify_against`; a peer never reaches the approval entry, keys only an
  allowance covers stay withheld from peers, and `retains_key` stays
  standing-only. Differs from the spec: nothing. Pinned by
  `a_peer_is_judged_by_verify_never_by_the_approval_entry` (a peer with and
  without its request's snapshot; the contrast: judged as the seat, the
  peer-only grant covers nothing),
  `an_allowance_the_seat_could_ask_for_still_refuses_the_peer` (one allowance
  naming the seat and the peer: the entry answers `NeedsApproval` for the
  seat with a factor enrolled, while the peer has the key withheld and its
  sign refused `prompt_unavailable`, with nothing reaching the upstream), and
  `retains_key_stays_standing_only_for_a_key_only_an_allowance_covers`.
  DISCRIMINATED: a peer with no snapshot routed to the entry (run
  `20260930-102747Z-95277-000000`); the tenant routed to the entry (run
  `20260930-102759Z-95588-000000`); `retains_key` reading the naming set
  (run `20260930-102810Z-95814-000000`).

**6.4b — the ask's lifecycle, dark** (*split from the old 6.4b on
2026-09-29, the operator's ruling, after the Codex rounds roughly doubled
its ordering surface; the old item numbers are kept*)

- **P6-20 — the count-asks orchestration.**
  - Classify → the sandbox's line → the daemon-wide permit (one sheet
    daemon-wide; round-robin across sandboxes, H1; the timeout from enqueue,
    over both waits) → withdrawal/deadline check → the fresh standing-first
    classification, which never spends the allowance (R2-Q01, R3-Q01) →
    readiness (the helper's `ready`) → another
    deadline check → fresh spend-last entry → request + sheet → signature
    verify + the full post-answer check (R2-Q02) → row. A queued timeout,
    a withdrawal before the spend (O1), an expired deadline at the permit or
    after readiness, and a fault before `ready` each spend nothing; a deadline
    that passes during a successful finite spend is `approval_timeout` with
    `counted = true`. Unlimited allowances have `counted = false` throughout
    (decision 3). The permit (and the sandbox's line) is released on every
    exit, including a fresh standing allow: release both as soon as the
    standing verdict is known, before its audit append or upstream exchange,
    since a standing sign needs neither.
  - The per-sandbox backoff (H2): `k` consecutive asks that HELD THE
    PERMIT and ended without an approval (Q10: a fault before readiness, an
    exhausted allowance, a ledger error, and every admitted non-approval —
    Q01, Q02; and coverage lost under the permit, R2-Q04 — a fresh standing
    allow under the permit neither advances nor resets `k`) close the
    sandbox's line for `timeout × 2^(k−1)`, capped at 16 × the timeout; an
    approval resets `k`; queued timeouts and queued
    withdrawals do not count; an ask that times out in a closed line records
    `approval_backoff_secs`.
  - *Pin:* an ordering table with the fake helper; a standing sign during an
    open sheet does not wait; two asks from one sandbox are served FIFO; a
    sandbox holding 32 asks yields the next turn to another sandbox's one
    eligible ask (release the first sheet before that ask's deadline, H1);
    an ask whose enqueue deadline expires still times out without a sheet.
    Pin the backoff schedule and its cap, the reset
    on an approval, a queued timeout not counting, and one sandbox's backoff
    never delaying another's ask (H2); an injected ledger error at the spend
    (`ledger_unavailable`, `grant_id` set, `counted` absent, the streak
    advanced, no sheet — Q01); an unlimited allowance's unanswered asks back
    off on the same schedule (Q02); a loop on an exhausted allowance and a
    loop with the helper missing each back off, while a loop of queued
    withdrawals does not (Q10); both orderings of each race (the
    async-evidence rule).
- **P6-21 — cancellation, EOF, shutdown.**
  - The drop-guard token; client EOF and shutdown observed throughout both
    queues, backoff, readiness and the sheet. Cancellation bounds those
    waits, NEVER the spend. A withdrawal during a spend is retained until
    the spend finishes; a successful finite spend remains counted and no
    sheet follows. A withdrawal before the helper's answer dismisses any
    sheet and writes `approval_withdrawn` (O1, Q03), except that an erring
    or exhausted spend keeps `ledger_unavailable` or `budget_exhausted`
    respectively (R2-Q03). With a known spend result, `counted` is true after
    a successful finite spend, false before spending or for an unlimited
    allowance (decision 3). After the answer,
    a later EOF or stop affects delivery only; it does not replace the
    outcome decided by Q03/Q04.
  - *Pin:* EOF mid-sheet, shutdown mid-sheet, EOF in either queue, during
    backoff and at readiness, cancel before the permit, cancel during and
    after a successful spend, each with its reason and `counted`;
    the `agent.request` row joins its connection's close row (`eof` vs
    `sandbox_closed`); the splice: `select!` around `try_spend` → a lost row.
    Q11, R2-Q07: a SIGTERM on mac-dev under a SATURATED workload — one
    active sheet, 31 asks queued in the same sandbox, and standing signs in
    flight from another — the time from SIGTERM to "shutdown complete"
    RECORDED in `M6.4.jsonl` (the input to any explicit `ExitTimeOut`).
  - The authority after the wait (Q04, R2-Q01 to R2-Q04). *Pin:* an
    allowance revoked or expired while its ask is queued → the verifier's
    reason, nothing spent, the streak ADVANCED (R2-Q04); a standing record
    installed while queued → allowed with no sheet and NO helper started,
    even with the helper missing (R2-Q01), the streak unchanged; R3-Q01: a
    finite standing record installed while queued → its use spent, no
    helper; an EXHAUSTED counted standing record plus a covering allowance →
    falls through to readiness and the sheet; a standing ledger error plus
    a covering allowance → falls through likewise; with no covering
    allowance or later standing allow, exhaustion → `budget_exhausted`,
    `counted = false`, and a ledger error → `ledger_unavailable`, `counted`
    absent: no helper, `approved` and factor fields absent, the streak
    advanced, the permit and sandbox line released. A STANDING ALLOW from
    the fresh pass after readiness → the helper dismissed, the sign
    proceeds, the streak unchanged; include both uncounted and successfully
    spent counted records. A newly covering but exhausted or erring counted
    standing record still falls through, never authorizes by coverage
    alone. A same-id narrowing that drops this destination during the sheet,
    then an approval → the verifier's reason, marked approved (R2-Q02); the
    enforcing seat's membership removed during the sheet, likewise; EOF
    during a spend that errs → `ledger_unavailable`, `counted` absent, and
    during a spend that finds the allowance exhausted → `budget_exhausted`
    (R2-Q03); a revocation or expiry during the sheet, then an approval →
    the verifier's reason, `counted = true` for a finite spend (`false` for
    an unlimited allowance), `approved = true`, the streak reset; a
    second allowance covering after the first is revoked BEFORE the fresh
    spend → the second is spent and named in the challenge and the row;
    after an approval, never substitute another allowance for the spent id.
  - The point of no return (Q03): the helper's answer line. *Pin:* both
    orders at each boundary — EOF just before the answer → withdrawn; EOF
    just after a valid `ok` → `grant.allowed` plus a close row reading
    `eof`; an invalid signature just before a withdrawal →
    `approval_failed`; the deadline and an answer in the same poll →
    `approval_timeout` (the biased order).
- **P6-23 — posture.**
  - `off` unchanged. `audit`: no sheet; the sign proceeds; the advisory
    "would have asked" row, spending one use as an ask would (O5, RULED).
    `on`: the axis decides. *Q06, ruled:* an `audit` would-be ask is judged
    exactly as at `on`, axis and factor included, and only the sheet is
    skipped — `prompt` with a factor enrolled spends one use (advisory
    allow); `deny` or no factor is an advisory `prompt_unavailable`,
    nothing spent.
  - H1's line and H2's backoff exist only where a sheet can appear: at
    `audit` a would-be ask takes neither, and an advisory allow resets
    nothing (O5).
  - At `audit`, classification and the advisory spend run directly in the
    request's verdict task against the live set, with standing candidates
    first. There is no sheet permit, helper or readiness exchange; the
    enrolled-factor and axis checks decide whether it would have asked.
    Factor fields, approval wait and `approved` are absent (O5); a ledger
    error still has `counted` absent (Q01), and the sign still proceeds.
  - *Pin:* a posture table; a splice showing a sheet at `audit` → red; an
    `audit` would-be ask neither starts a helper, waits in a line nor
    backs off; its factor fields and `approved` are absent; its `counted`
    is true for a successful finite spend and false for an unlimited record;
    an `audit` sandbox with axis `deny` or no factor records an advisory
    `prompt_unavailable` and spends nothing.

*Close texts (2026-09-30, gortyn/6.4b — the ask's lifecycle, DARK; built
unattended overnight on sub-PR #445 (`gortyn/6.4b-lifecycle`), the plan greenlit
PROCEED by the gortyn-arbiter, whose rulings on calls A–K are in the PR.
Evidence [`results/M6.4b.jsonl`](results/M6.4b.jsonl) (one object per file).
Splice run ids: panoptest `discriminate` runs on the code head `9f8da832`, each
`kind: met`, each run's failing test checked against the assertion it names.
Dark: the door (`agent.rs`) still calls `signing_verdict` with no ask inputs, so
nothing here is reachable in production until gortyn/6.4c routes it to
`signing_verdict_asking`; every pin runs against a fake helper (a `/bin/sh`
puppet the tests drive through files). The kickoff's Q1 and Q2 are answered in
P6-20 and P6-21, Q3 and Q4 in P6-21.*

- **P6-20 — the count-asks orchestration.** Shipped (`80bdcc54`: the entry, the
  orchestration and the row writer; `fbf6fde0`: its tables made safe on a slow
  runner). The entry is `signing_verdict_asking(plane, audit, work,
  SigningRequest, AskInputs)` beside `signing_verdict` /
  `signing_verdict_holding`, all three one private `verdict_task`; only the
  `(SelfSeat, no snapshot)` arm reaches an ask, on the requester TYPE (call A).
  The orchestration (`grants/signing/ask.rs`) runs the PRD's order: classify (a
  standing record signs with today's row — standing signs never touch the
  permit) → enqueue (the deadline = enqueue + the timeout, over every wait) →
  the sandbox's one-permit line (H1) → its backoff (H2) → THE one sheet permit,
  daemon-wide — a withdrawal, then the deadline, above every wait → the
  at-permit checks → the fresh standing-first classification (R2-Q01, R3-Q01) →
  readiness → the deadline and withdrawal again → the fresh spend-last call → a
  fresh 32-byte `OsRng` nonce and the request (P6-2) over the forwarded sign,
  the SPENT grant id and the sandbox id → the sheet → the answer. Every exit
  settles the streak while it still holds the line, then drops the helper, then
  releases the sheet permit and the line, and only then writes the row — a
  standing allow's permits go before its audit append or upstream exchange. H2:
  `timeout × 2^(k−1)`, capped at 16 × the timeout (10 sheets in the first
  unattended hour at 30 s, pinned); `k` counts every ask that held the permit
  and ended without an approval (Q10: a fault before readiness, an exhausted
  allowance, a ledger error, every admitted non-approval, coverage lost under
  the permit — R2-Q04); an approval resets it; a fresh standing allow leaves it;
  queued timeouts and queued withdrawals never count; a queued timeout in a
  closed line records `approval_backoff_secs`. Q01: a ledger error at the spend
  is `ledger_unavailable` naming the allowance, `counted` absent, the streak
  advanced, no sheet. Q1: the per-sandbox line is an `Arc<SandboxLine>` the
  sandbox's door owns (6.4c creates it at `AgentBroker::open`, once per sandbox)
  and drops with it — no daemon-wide map to grow; tokio's `Semaphore` is FIFO
  and a dropped queued `Acquire` leaves the queue, handing any assigned permit
  on (tokio 1.52.1), pinned at the orchestration. `record_signing` gains
  `Option<ApprovalFields>` for the `GrantAllowedPayload` 7–13 /
  `GrantDeniedPayload` 8–19 appends; every other caller passes `None`, so its
  rows stay byte-identical. The row table — 6.1's deferred `counted` /
  `approved` / factor-field table — is pinned over finite AND unlimited
  allowances: every ask's row carries `approval_wait_ms` and
  `approval_timeout_secs`; `counted` is `false` on every exit before a
  successful spend and on an unlimited allowance throughout, `true` after a
  finite spend, ABSENT only on `ledger_unavailable`; factor fields exactly once
  `ready` was read; `factor_failure` on every `approval_failed`; `approved` only
  on an approved-then-lapsed denial. Differs from the spec in four decided
  details. Call C: an exit decided AT permit acquisition — the withdrawal or the
  deadline found due by the first check under the permit — is a QUEUED exit
  (`counted = false`, no streak step): it started nothing under the permit, and
  only the timer's millisecond granularity separates it from a queued timeout,
  which Q10 keeps from feeding the backoff; this edge has no deterministic pin
  of its own (the queued-exit rule is the X04 splice's). Call D: `human_in_loop`
  says what DECIDED, decision 3's meaning — `true` where an allowance did,
  `false` on a fresh standing allow (which carries the wait and the timeout,
  never factor fields: on `grant.allowed` they would read as a human's approval,
  a deviation from P6-17's "present once `ready` was read" for that one row),
  and on a verifier's refusal under the permit the named record's own mark
  (absent when it names none); where a standing record's spend produced
  `budget_exhausted` or `ledger_unavailable`, `grant_id` names that STANDING
  record (P6-15's `SelfSeatDenial`), which the proto comment's "the allowance"
  does not cover — flagged for 6.5's delta. Call E: the `grant_set_stale` window
  never withholds a row that records a spend or an approval (`counted` true or
  absent, `approved`); every other stale row, an ask's included, keeps the one
  window — an EXCEPTION to invariants.md's stale-window rule, which the
  invariants delta now carries. *Corrected 2026-09-30 (the code-complete
  security review's S5): this cited invariants.md's "any row for a request
  whose verdict SPENT a use", which is the mesh tenant's refusal-budget rule,
  a separate rule that replaces the window on that path, not the stale
  window's; call E was unpinned until
  `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`
  (dropping `records_spend` turns it red, run
  `20260930-205825Z-28117-000000`).*
  Call I: `Approvals` carries a private one-second unit (a literal
  `Duration::from_secs(1)` in production, pinned) that only the test constructor
  shrinks, so the tables run in milliseconds while rows keep config seconds.
  `rand_core` moved from dev-dependencies to dependencies, graph-neutral
  (call J). Pinned by
  `the_backoff_doubles_from_the_timeout_and_caps_at_sixteen_times_it`,
  `the_production_approvals_run_on_real_seconds`,
  `the_streak_counts_the_advances_since_the_last_reset` (a 512-case oracle
  proptest), `a_standing_sign_never_waits_behind_an_open_sheet`,
  `one_sandboxs_asks_are_served_in_order`,
  `a_sandbox_holding_32_asks_yields_the_next_sheet_to_another_sandbox`,
  `an_ask_whose_deadline_passes_in_the_queue_times_out_without_a_sheet`,
  `one_sheet_at_a_time_daemon_wide`,
  `a_withdrawn_waiter_leaves_the_queue_in_order` (Q1),
  `an_exhausted_allowance_loop_backs_off`,
  `a_missing_helper_loop_backs_off_and_spends_nothing`,
  `an_unlimited_allowances_declined_asks_back_off` (Q02),
  `queued_exits_never_back_off`,
  `a_queued_timeout_in_a_closed_line_records_the_backoff`,
  `an_approval_resets_the_streak`,
  `one_sandboxs_backoff_never_delays_anothers_ask`,
  `a_ledger_error_at_the_spend_names_the_grant_and_advances_the_streak` (Q01),
  `the_row_table_over_finite_and_unlimited_allowances`,
  `each_ask_draws_a_fresh_nonce_and_names_the_spent_allowance` and
  `a_peer_or_a_snapshot_never_reaches_the_ask` (P6-19, kept at the new entry).
  DISCRIMINATED: the sandbox's line removed (run
  `20260930-162626Z-3206-000000`); a sheet permit per ask (run
  `20260930-162646Z-3573-000000`); the backoff not waited out (run
  `20260930-162652Z-3752-000000`); a queued exit advancing the streak (run
  `20260930-162659Z-3962-000000`); an approval not resetting it (run
  `20260930-162708Z-4193-000000`); the backoff uncapped (run
  `20260930-162715Z-4482-000000`); a spend before readiness (run
  `20260930-162718Z-4662-000000`); the fresh classification skipped (run
  `20260930-162725Z-4830-000000`); a ledger error claiming no spend (run
  `20260930-162732Z-5002-000000`); an unlimited allowance counted (run
  `20260930-162738Z-5164-000000`); a standing allow marked human-in-loop (run
  `20260930-162746Z-5341-000000`); a fixed nonce (run
  `20260930-162800Z-5849-000000`); a peer (run `20260930-162957Z-10564-000000`)
  or a snapshot-carrying seat request (run `20260930-163010Z-11010-000000`)
  reaching the ask.

  *Corrected 2026-09-30 (the gortyn/6 security Codex review, SC-Q01):* the
  helper is dropped as the run ends, then the streak settles, then the sheet
  permit and the line are released, then the row is written. The close text
  above and the module doc had reversed the first two steps; the module doc
  now describes the actual order. The operator ruled that their relative
  order is not a requirement: the streak must settle before the line is
  released, the helper must be dropped before the sheet permit is released,
  and the row must follow release of both permits. The existing code meets
  those three requirements. This corrects the description only; behaviour
  and the close text remain unchanged. No splice is required for this
  documentation-only correction.

  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-F05):*
  call E protects a human's approval even when no finite use was spent.
  S5's pin exercised only a finite allowance, so removing the `approved`
  exception from `records_spend` still passed it. The same pin,
  `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`,
  now also approves an unlimited allowance after the set goes stale, with
  the stale window already consumed, and requires its uncounted approval
  row. Production behaviour is unchanged. DISCRIMINATED: deleting
  `|| fields.approved == Some(true)` loses that row (run
  `20261001-045339Z-145-000000`, one selected, one failed); the original
  pin passed the same splice. Restored byte for byte.

  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-F01):* the
  enrollment reread under the sheet permit now observes withdrawal, then
  the enqueue deadline, before its answer. As built, it awaited the
  blocking pool directly: a saturated pool could retain the daemon-wide
  permit past both withdrawal and timeout, with no row until the read
  finished. This read spends nothing; the following standing-first
  classification and the spend-last call remain uncancellable. An exit
  during the reread writes one unspent approval refusal, no factor fields,
  and advances the streak because the ask held the permit. The pin
  `an_exit_while_enrollment_is_reread_releases_the_permit_unspent` saturates
  the real blocking pool after initial classification and before admission,
  then checks EOF, shutdown and timeout while that pool stays held. It
  checks the reason, row, count, absent factor, no helper, no spend, streak
  and permit release. DISCRIMINATED: restoring the direct await makes the
  ask fail to finish after withdrawal, run
  `20261001-040537Z-52940-000000` (one selected test, one failure). The
  instrument used this worktree's absolute root because `--root .` passed
  nextest an invalid relative tool-config path; that earlier instrument
  error measured no tests. No normative rule changes (P6-20, P6-21).

  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-Q02):* the
  helper-before-permit order now has a direct, synchronous observation pin,
  `the_helper_drops_while_the_sheet_and_line_permits_are_held`. As built,
  the order was correct, but retaining the ready helper for 250 ms after
  returning its answer still passed all 517 daemon tests. The existing
  one-sheet and eventual-kill tests did not discriminate that violation.
  The operator approved a third test-only hook: a field dropped immediately
  after the owned child observes both permits at destruction, without an
  await. The pin covers declined, failed, timed-out, withdrawn and approved
  asks; its answering puppet remains alive until killed. This observes
  child drop and its kill request, not the instant the OS finishes reaping.
  DISCRIMINATED: the same delayed-drop splice fails the new pin because no
  child drop was observed before verdict completion, run
  `20261001-041821Z-67135-000000` (one selected test, one failure). The runner
  was restored byte for byte. No production behaviour or teardown
  requirement changes; the original close text remains above.

- **P6-21 — cancellation, EOF, shutdown.** Shipped (`80bdcc54`, the waits and
  the spend boundary; `fa283858`, the door's EOF watch and the answer line's
  pins; `e67ecccb`, the drain; `35d9282e`, `fbf6fde0` and `9f8da832`: test
  hygiene, a slow-runner timing fix, and the one-poll order pin). Withdrawal is
  one `CancellationToken` in `AskInputs` — a child of `AgentBroker.shutdown`,
  cancelled by the door's EOF watch and by a `drop_guard` the door holds, so a
  dropped door future reaches the DETACHED verdict task, which still writes the
  ask's row. It is observed from classification (a caller gone during the first
  pass is withdrawn before it takes a place) through the line, the backoff, the
  permit, readiness and the sheet, and NEVER around the spend: `self_seat_spend`
  runs to its end and a withdrawal or deadline seen during it is retained, read
  after, and matters only after a SUCCESSFUL spend (the use stays counted, no
  sheet — review F6, O1); an erring or exhausted spend keeps
  `ledger_unavailable` or `budget_exhausted` (R2-Q03). Q03: before the helper's
  answer line one biased order — withdrawal, the deadline, the answer; after it
  no await, the `p256` verify, then the synchronous recheck of the SPENT record
  in the live context (R2-Q02) — a failing check refuses with the verifier's
  reason, `approved = true`, the use counted, the streak reset, and no other
  allowance is ever substituted. Q2: `kill_on_drop` plus RAII — the pending ask
  is a local of the orchestration, so every exit drops it (the helper killed,
  its sheet dismissed) before the permit is released; pinned by the helper's pid
  gone after a withdrawal at readiness and mid-sheet and after a standing allow
  that follows readiness. Q3: the door's half is `watch_client(socket, withdraw,
  verdict)`, polling cancel-safe reads in the verdict's `select!` (no second
  task: the socket is `drive`'s `&mut` borrow) into a `Zeroizing` side buffer
  capped at one maximal frame (`MAX_FRAME_LEN + 4`); EOF or a socket error
  withdraws, and the pipelined bytes come back in order for the driver. Q4: the
  verdict task runs on `agent_work`, which `main` closes and waits
  (`main.rs:2155`) before `store.close()` (`:2160`), so a shutdown-dismissed
  ask's row lands on an open store; pinned against the real SQLite store. The
  drain (Q11, R2-Q07), measured IN-PROCESS on thor (Mac17,7, an M5 Max; macOS
  27.0; a debug build) under the saturated workload — one active sheet, 31 asks
  queued in the same sandbox, 32 standing signs in flight from another — in
  `main`'s order (shutdown, the work tracker, the store), five runs: p50
  26.4 ms, max 27.1 ms (runs: 26.4, 26.4, 22.4, 27.1, 26.0 ms); every one of the
  32 ask rows and 32 standing rows landed each time. With one spend held to its
  10 s bound instead of the sheet: 10,008.1 ms — the drain waits the spend out,
  and its ask records `approval_withdrawn` with `counted = true`. No
  `ExitTimeOut` is proposed. Differs from the spec in three recorded ways.
  Call F: the measurement is an in-process re-enactment, not a SIGTERM of proxd
  — the door is dark, so a SIGTERM could not reach the ask, and the overnight
  rules forbid a real sheet; it omits `main`'s bounded 30 s connection drain and
  the kernel's drop. The live SIGTERM with a real sheet up is OWED by
  gortyn/6.4c's smoke or 6.5. Call G: the door-level pins — the `agent.request`
  row joining its connection's close row (`eof` versus `sandbox_closed`), EOF
  just after an `ok` closing `eof` — and the pipelined replay into the driver
  are 6.4c's, since the door is not wired. Call H, extended: the answer's orders
  are pinned through two synchronous `#[cfg(test)]` hooks — one at the answer
  line, and one the instant before the sheet's `select!`, with a fake helper
  that wrote its answer together with its `ready`, so a withdrawal and an answer
  are ready at ONE poll and only the biased order decides. The first splice run
  showed the second was needed: tokio learns a pipe's readiness only when its
  driver runs, so no timing alone lands the two at one poll, and swapping the
  order stayed green. Residuals: past the side buffer's cap the door stops
  reading, so a client that pipelines more than one maximal frame behind a
  pending ask has its EOF seen only when the ask ends on its own bound (an
  `approval_timeout` row, not `approval_withdrawn`) — no new lever, since
  silence already holds a sheet to the timeout; and if proxd itself dies
  mid-sheet, the orphaned helper's sheet stays until answered and its answer
  goes nowhere (a helper-side stdin watch, 6.1's helper, would close it). Pinned
  by `a_withdrawal_in_any_queue_ends_the_ask_unspent` (EOF and shutdown, in the
  line, the backoff and at the permit),
  `a_withdrawal_at_readiness_kills_the_helper_unspent`,
  `a_withdrawal_mid_sheet_dismisses_it_and_keeps_the_spend`,
  `a_withdrawal_during_a_successful_spend_keeps_it_counted_with_no_sheet`,
  `a_withdrawal_during_an_erring_or_exhausted_spend_keeps_the_spends_reason`,
  `a_deadline_during_a_successful_spend_is_a_counted_timeout`,
  `the_answer_line_is_the_point_of_no_return` (six cases, each order staged at
  one poll: through a hook or with the runtime held),
  `a_dropped_caller_withdraws_the_detached_ask_and_its_row_lands`,
  `an_allowance_revoked_or_expired_while_queued_refuses_unspent`,
  `a_standing_record_installed_while_queued_signs_with_no_helper` (even with the
  helper missing; uncounted and counted),
  `an_exhausted_or_erring_standing_record_falls_through_to_the_allowance`,
  `with_no_allowance_left_a_standing_fault_refuses_under_the_permit`,
  `a_standing_allow_after_readiness_dismisses_the_helper`,
  `a_newly_covering_exhausted_standing_record_still_falls_through`,
  `a_lapse_during_the_sheet_refuses_the_approval_marked_approved` (a same-id
  narrowing, a lost seat membership, a revocation and an expiry; finite and
  unlimited), `the_spent_allowance_is_the_one_named_and_never_substituted`,
  `the_eof_watch_keeps_pipelined_bytes_and_withdraws_on_eof`,
  `the_eof_watch_stops_reading_at_the_cap` and
  `the_drain_writes_every_asks_row_before_the_store_closes`; the measurement is
  the ignored `drain_measurement`. DISCRIMINATED: a `select!` around the spend —
  the kickoff's named splice, a lost row (run `20260930-162813Z-6285-000000`); a
  withdrawal unobserved in the queue (run `20260930-162821Z-6476-000000`); a
  withdrawal check after the answer line (run `20260930-162831Z-6664-000000`);
  the answer polled ahead of the withdrawal (run
  `20260930-162841Z-6904-000000`); a withdrawal overriding the spend's own
  refusal (run `20260930-162848Z-7100-000000`); `approved` never set (run
  `20260930-162749Z-5510-000000`); the recheck skipped (run
  `20260930-162753Z-5674-000000`); the challenge naming a stale grant (run
  `20260930-162807Z-6112-000000`); pipelined bytes dropped (run
  `20260930-162855Z-7361-000000`); EOF not withdrawing (run
  `20260930-162901Z-7545-000000`); the helper outliving its ask
  (`kill_on_drop(false)`, run `20260930-162909Z-7723-000000`); the verdict task
  untracked by the drain (run `20260930-162921Z-9578-000000`). *Ruled
  2026-09-30 (the operator): call H's extension to a second hook accepted;
  P6-21 closes at 6.4b; the live SIGTERM leg is owed by 6.5.*
  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-F04):*
  R2-Q04's standing-fallback pins started at streak zero, so a wrong reset
  passed both. They now start at streak three with its backoff elapsed and
  require that streak to survive a standing allow, both under the permit
  before readiness and after readiness, for counted and uncounted standing
  records. The pins remain
  `a_standing_record_installed_while_queued_signs_with_no_helper` and
  `a_standing_allow_after_readiness_dismisses_the_helper`. Production
  behaviour is unchanged. DISCRIMINATED: returning `Reset` for
  `Ending::Standing`, instead of `Keep`, fails both pins (run
  `20261001-044857Z-92734-000000`, two selected, two failed); both original
  pins passed that same splice. Restored byte for byte.

- **P6-23 — posture.** Shipped (`80bdcc54`). `off` signs unevaluated, as before.
  `on` asks when the held axis is `prompt` and a factor is enrolled; axis
  `deny`, no factor, or no helper (every non-Mac seat: the enrollment is never
  read) is `prompt_unavailable` with today's row. `audit` judges the would-be
  ask exactly as `on` would — axis and factor included (Q06) — then skips only
  the sheet: the classification and the advisory spend run in the verdict task,
  with no line, no backoff, no permit and no helper, and the sign proceeds. A
  spent would-be ask is `grant.allowed` advisory with `human_in_loop` and
  `counted` (`true` finite, `false` unlimited) and nothing else (O5: no factor
  fields, wait or `approved`; `approval_timeout_secs` absent — no ask ran); an
  exhausted allowance is an advisory `budget_exhausted` (`counted = false`, the
  grant named), a ledger error `ledger_unavailable` (`counted` absent); `deny`
  or no factor is today's advisory `prompt_unavailable`, nothing spent. Differs
  from the spec: nothing. Pinned by `the_posture_table` (off; audit ×
  prompt/deny × factor/no helper × finite/unlimited/exhausted/erring; on ×
  deny/no helper), which also holds the sandbox's line and closes its backoff so
  a would-be ask that waited, backed off or started a helper would fail.
  DISCRIMINATED: a sheet at `audit` (run `20260930-162929Z-9753-000000`);
  `audit` not spending (run `20260930-162938Z-9952-000000`); the axis ignored
  (run `20260930-162945Z-10193-000000`); no helper still reading a factor (run
  `20260930-162951Z-10386-000000`).

**6.4c — the door goes live** (*split 2026-09-29*: the door's listing,
coverage and axis read, the sheet text, and the door routed to 6.4b's
orchestration)

- **P6-22 — coverage and the axis at the door.**
  - At `off`, preserve today's unevaluated behavior: all plain upstream keys
    retain fingerprint comments through the advisory filter, with no
    human-in-loop coverage lookup. An empty `keys()` result at this posture
    is not an empty identities answer (`agent.rs:282-291`, `:314-320`;
    `identities.rs:193-228`).
  - At `audit`, preserve the advisory listing: all plain upstream keys in
    upstream order, with fingerprint comments, including uncovered keys.
    The evaluated verdict is advisory (P6-23); no approval pointer or
    three-tier filtering is applied (Q06).
  - **Listing at `on` (O6, RULED 2026-09-29: (a), with the per-sandbox
    comment; review F2).** The identities answer lists every key a
    human-in-loop record covers — askable or not — AFTER the
    standing-covered keys, with P6-7's comment for this sandbox (askable or
    "may not be available"). *Amended
    2026-09-29 (Q13, ruled):* in three tiers — keys only standing records
    cover, then keys both cover, then keys only allowances cover — upstream
    order within a tier; the tiers come from the two coverage reads
    (standing only, both, allowance only). Coverage does not read a budget:
    an exhausted standing record still puts its key in a standing tier
    (`verify.rs:753-759`, `:822-875`). The order is a preference, not a
    guarantee of remaining uses or of coverage for the requested operation.
    The verifier's standing-first rule is per request. A stock client then
    tends to try standing coverage first, and an approval-only request for
    a key that cannot be asked (axis `deny`, no factor) is refused
    `prompt_unavailable` with the notice written, instead of silently
    withheld: decision 7's "blocked, and
    it says so" and decision 2's legible refusal both need a refusal to exist.
  - **Two coverage reads**, the tenant's split (`mesh_agent.rs:40-52`): the
    identities answer is one read and the sign pre-check's named keys the
    other. The identities read must retain separate standing and
    human-in-loop membership to distinguish all three tiers; the existing
    union of named keys alone cannot identify mixed coverage. An explicit
    request for approval-only coverage that is unaskable reaches the
    verdict's `prompt_unavailable`, never the pure core's `key_not_covered`
    (`connection.rs:389-402`).
  - The broker's `Coverage` carries the human-in-loop keys and the P6-7
    comment. The axis is read per request (O2), never by probing with
    `prompt`.
  - *Pin:* a coverage table over factor × axis × posture (listing, order,
    comment, and the verdict for an explicit request); a revoked tag 28
    refuses before any sheet; Q13's case — key A standing for `sshsig` and
    an allowance for `userauth`, key B standing for `userauth` — lists B
    before A; exhausting B's counted standing record does not move its
    tier, and its sign verdict still reports exhaustion. At `audit`, an
    uncovered plain key remains listed in upstream order without a pointer.
- **P6-24 — the sheet's text.**
  - Built only from daemon-side records: the sandbox label, the recipe name (a
    recipe-store lookup by content hash — `AgentScope` carries none, and stays
    Copy and byte-unchanged, `sandbox/src/agent.rs:89-92`), the destination by
    host key from the trust store, the user and namespace per O3, a short key
    fingerprint, the allowance id. Length-capped.
  - **One rendering rule for every string** (O3, RULED): each passes a
    conservative ASCII pattern (no space, quote, control or non-ASCII
    character; a length cap — the patterns a hypothesis for 6.4c), whatever
    its source. A guest-chosen user or namespace that passes renders marked
    (`as "git" (any user permitted)`), and one that fails renders as a fixed
    placeholder; any OTHER string that fails renders as its record's short
    unforgeable id — the recipe's content-hash prefix (`recipe #3f9a…`), the
    sandbox id's prefix.
  - **No recipe, or a recipe gone** (Q05, RULED 2026-09-29): a raw-created
    sandbox renders "no recipe" beside its label and sandbox id prefix. A
    recipe-launched sandbox whose descriptor was since removed or replaced
    renders its STORED content-hash prefix — never the name of a different
    recipe now in the store (`recipes/src/store.rs` reads the current
    descriptors only).
  - *Pin:* a sheet table including hostile user names and namespaces, and
    hostile recipe names and labels: a quote, a newline, a non-ASCII hyphen
    imitating a trusted name, text imitating the sheet's own wording, an
    oversize name; a raw-created sandbox ("no recipe"); a recipe replaced
    after launch (the stored hash prefix, never the new name).

*Close texts (2026-09-30, gortyn/6.4c — the door goes live; built unattended
overnight on sub-PR #448 (`gortyn/6.4c-door`), the plan greenlit PROCEED by the
gortyn-arbiter, whose rulings on calls A–J are in the PR and the morning report.
Evidence [`results/M6.4c.jsonl`](results/M6.4c.jsonl) (one object per file),
recorded after #448 merges on a follow-up branch (the #444 precedent). Splice run
ids: panoptest `discriminate` runs on the code head `bd0c01ea`, each `kind: met`,
each run's failing set checked against the tests it names and none a compile
error; after `bd0c01ea` no behaviour changed — the splices' shrunk proptest
seeds (`325270f8`), doc comments only (the close texts; two doc links to
Unix-only items made code spans for the Windows rustdoc, `390908cf`), a merge
of `gortyn/phase-6`'s M6.4b record (`fc1e9250`), and a `mesh` cfg gate on the
two verdict entries only mesh code calls, for the no-mesh lane's clippy
(`bcd9eb53`; the default build compiles them as before). Nothing here is
clause 1: no real sheet was raised; every pin drives a fake helper. The
kickoff's Q1 is answered in P6-22, Q2 in P6-24; 6.4b's owed door-level pins
(its call G) close as a P6-21 addendum.*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone.
`an_unanswered_ask_times_out_and_its_notice_carries_the_timeout` and
`the_coverage_table` stay with every assertion; their shared helper reads the
notice from the slot that the control channel sends to the VM, no longer from
a file on the host (`rr-container-tier-removed-2`). The recorded runs stand.*

- **P6-22 — coverage and the axis at the door.** Shipped (`87e52ee8`, the two
  reads; `54ed6e51`, the tiers; `bd0c01ea`, the door). The two reads come from
  ONE context: `signing_key_coverage` runs the shared walk for the STANDING
  records (exactly `covered_signing_keys`) and for a new `Allowance`
  eligibility — a `human_in_loop` record inside its class window, exactly what
  the approval entry can spend — behind `GrantPlane::signing_key_coverage`, so
  the daemon still builds no `VerifyCtx`. Q1: the three tiers are computed in
  the broker's `filter` — standing only, then mixed, then allowance only,
  upstream order within a tier (a stable sort) — only when the hook is filled
  at an enforcing posture; the tenant and the forwarding door pass `None`, so
  their answers are byte-identical by construction (P6-19). The door: `off`
  reads nothing (today's unevaluated listing); `audit` and `on` read both sets
  and the pre-check admits standing ∪ allowance, so an explicit request for an
  allowance-covered key reaches the verdict — `prompt_unavailable` with the
  notice where the sandbox cannot ask, an ask where it can — never
  `key_not_covered`; the pointer is `ApprovalPointer::for_sandbox(axis ==
  prompt, the seat can ask)`, read per identities request; the axis is the rung
  the ONE presence check judged (`CapabilityCheckPass::agent_approval()`, O2),
  read at the one site, no probe, no `get()`, and `None` reads `deny`. Differs
  from the spec in three decided details. The pre-check set is standing ∪
  allowance, NARROWER than the tenant's naming read: an over-window record's
  key keeps `key_not_covered` at the local door (the arbiter's call B; widening
  is one line, the operator's). At `audit` an allowance-only key's
  `agent.request` row now says `key_covered: true` (it said `false`): what `on`
  does (call B). 6.2's two pins that fixed upstream order under the hook
  (`the_approval_pointer_decorates_human_in_loop_keys_only_where_the_posture_enforces`,
  `the_pointer_rides_exactly_the_human_in_loop_keys_at_enforcement`) moved to
  the tiers (call A). Pinned by
  `the_door_listing_reads_standing_and_allowance_keys_apart` (the grants table),
  `the_two_reads_match_the_oracle_and_the_naming_read` (a 512-case oracle
  proptest: standing is the pre-phase-6 read, and standing ∪ allowance ∪ the
  over-window keys IS the naming read), `the_door_coverage_reads_both_sets_in_the_planes_context`,
  `the_listing_runs_in_three_tiers_only_at_enforcement` (Q13's case: B before
  A), `the_coverage_table` (the door over posture × axis × factor: the listing,
  its order and comments, the row's `key_covered`, the verdict and notice for an
  explicit allowance-only request, a helper only where a sheet can appear, the
  uncovered key still `key_not_covered`),
  `the_standing_only_key_lists_before_the_mixed_key_and_stays_there`
  (exhausting B's counted standing record keeps its tier, its sign then reports
  `budget_exhausted`, and the mixed key's standing `sshsig` signs with no
  helper), `a_revoked_tag_28_refuses_before_any_sheet`, and every P6-19 tenant
  pin unchanged. DISCRIMINATED: the tiers dropped (run
  `20260930-174947Z-98225-000000`); the tiers applied at advisory (run
  `20260930-174954Z-98527-000000`); the order unstable within a tier (run
  `20260930-175000Z-98841-000000`); the door losing `advisory` (run
  `20260930-175005Z-99138-000000`); the pointer blind to the axis (run
  `20260930-175010Z-99426-000000`); the allowance keys dropped from the
  pre-check (run `20260930-175020Z-121-000000`); the axis not read from the
  pass (run `20260930-175027Z-499-000000`: the table decodes a would-be ask's
  `grant.allowed` where the `deny` axis's refusal was pinned); an over-window
  record classed as an allowance (run `20260930-175035Z-1204-000000`). Not
  discriminable by behaviour: `off` doing a coverage read — the advisory
  listing is the same either way — held by construction (`coverage` returns
  before any read at `off`).
- **P6-24 — the sheet's text.** Shipped (`7d57d2fd`; the door's wiring
  `bd0c01ea`). Built only from daemon-side records (`approval/sheet.rs`): the
  sandbox row's label and STORED recipe hash; the recipe named by that hash and
  nothing else — removed or replaced renders the stored hash's 12-hex prefix,
  never the store's current name, and a raw create renders "no recipe" beside
  the label and the id prefix (Q05); the destination by the PROVED host key — the
  pin store's seat (`seat 8c1f…e2`), else the first plain name the operator's own
  `known_hosts` gives the key (`$HOME/.ssh/known_hosts`, `/etc/ssh/ssh_known_hosts`
  — the trust stores the backends derive a guest's `known_hosts` from; hashed,
  negated and wildcard patterns and CA lines name nothing, an `@revoked` line
  wins, each file read up to 4 MiB), else the host key; the user or namespace
  the verdict judged; the short key fingerprint; the SPENT allowance. ONE
  rendering rule (O3): 1 to cap characters from `[A-Za-z0-9._:@+/=_-]` (label and
  recipe 48, host 64, user and namespace 32, the allowance the grant-id grammar's
  own 128); a failing user or namespace renders a fixed placeholder, any other
  failing string its record's short unforgeable id; a user the spent allowance
  does not pin (`any_user`) renders `(any user permitted)`. The facts are read
  UNDER the permit, after the fresh classification and before readiness,
  withdrawal and the deadline above the read (an exit there is unspent, the
  streak advanced), and the text is finished synchronously after the spend with
  the spent id (Q04; the arbiter's call C). Q2: 6.0's G1 measured 512
  characters shown, cut with no marker; every text is at most 511
  (`MAX_SHEET_CHARS`) by the caps, and nothing is truncated — a string over its
  cap renders its fallback; the live check on a real sheet is 6.5's flagship.
  Differs from the spec: the operator has not re-voiced the sheet, so the PRD's
  draft ships, plus four phrasings it lacks, each for the operator to re-voice
  (call D): "sign in to a host with host key SHA256:…" (the draft's "with key",
  disambiguated from the signing key), "sign in to an unidentified host" (a
  proved-unbound login), `sign with namespace "x"` for a namespace other than
  `git`, and "this ask uses one use" kept on an unlimited allowance. Pinned by
  `the_rendering_rule_admits_exactly_the_conservative_set`,
  `the_drafted_sheet_is_the_prds_text`, `the_sheet_table`,
  `hostile_names_render_as_their_fallbacks` (a quote, a newline, a non-ASCII
  look-alike hyphen or dot, text imitating the sheet's own wording, an oversize
  name — as users, namespaces, labels, recipe names and destination names),
  `the_longest_sheet_fits_and_ends_with_the_allowance` and its 512-case twin
  `any_records_render_a_bounded_printable_sheet`, `the_known_hosts_table`,
  `a_recipe_is_named_only_by_its_stored_hash` (current, replaced, removed, a
  refused name; against a real store),
  `the_destination_comes_from_the_operators_stores_by_host_key`,
  `the_sheet_names_the_allowance_the_spend_chose`,
  `an_exit_while_the_sheet_is_read_spends_nothing_and_starts_no_helper`, and the
  door's `an_approved_ask_signs_and_its_sheet_is_the_daemons_text` (the exact
  sheet, and P6-2: the challenge is the digest of the FORWARDED frame).
  DISCRIMINATED: the rule admitting a space (run
  `20260930-175046Z-1701-000000`); the rule uncapped (run
  `20260930-175053Z-2107-000000`); a host cap past the budget (run
  `20260930-175103Z-2609-000000`); the recipe looked up by name (run
  `20260930-175110Z-2923-000000`); a revoked host key still named (run
  `20260930-175117Z-3283-000000`); the any-user mark never shown (run
  `20260930-175125Z-3598-000000`); the sheet naming another allowance (run
  `20260930-175130Z-3967-000000`); the read not withdrawable (run
  `20260930-175138Z-4354-000000`); the challenge over other data (run
  `20260930-175328Z-8336-000000`).
  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-Q05):*
  the operator ruled that the sheet describes the spent allowance version.
  `ApprovalSpend::Pending` now carries its binding's `any_user` value from
  the shared candidate walk, and sheet finishing uses that value. As built,
  finishing reread the live set after spending: a same-id narrowing to the
  requested user during the ledger await hid `(any user permitted)` even
  though the spent binding permitted any user. Widening could add the mark;
  omission took the conservative `true` fallback. The pin
  `the_sheets_any_user_mark_belongs_to_the_spent_binding` holds the spend
  while the installed binding narrows, widens or disappears, then requires
  the spent version's mark and one counted row. The omission still refuses
  after approval: the full live authorization recheck is unchanged.
  DISCRIMINATED: restoring the live-set reread hides the required mark (run
  `20261001-051439Z-33599-000000`, one selected, one failed). Restored byte
  for byte. This is internal display metadata; no wire or reason changes.

  *Amended 2026-09-30 (the code-complete security review's S2, minor,
  confirmed; approved by the operator,
  [`phase-6-code-security-review.md`](phase-6-code-security-review.md)):* the
  operator's trust stores are read as ONE store, the way the guest's derived
  `known_hosts` applies them (the backends concatenate the same files and apply
  revocations store-wide). Every listed file is read before anything is
  decided: an `@revoked` line for the key in ANY file names nothing (the
  host-key form); otherwise the FIRST file in lookup order that names the key
  names it. A file longer than the 4 MiB cap is never cut silently: it is read
  to one byte past the cap and, if longer, names nothing for every key — a
  revocation past the cut would go unseen, and an unprocessed revocation never
  widens trust (the derivation's rule). As built at 6.4c, the lookup returned
  on the first file that named the key, so an `@revoked` line in
  `/etc/ssh/ssh_known_hosts` never beat a stale name in `~/.ssh/known_hosts`
  (the reverse order was caught), and a revocation past a silent 4 MiB cut was
  never seen. Display only: the verifier never reads `known_hosts`. Pinned by
  `the_destination_comes_from_the_operators_stores_by_host_key`, now over two
  real stores: a name and a revocation in each file order, the first store's
  name over a later one, a later store naming a key the first does not, a store
  of exactly the cap (read whole), one byte past it, and a later store past it
  beside the first store's name. DISCRIMINATED: returning on the first file's
  name (run `20260930-203428Z-14851-000000`); a revocation ignored across files
  (run `20260930-203514Z-16574-000000`); a revocation that clears only the names
  read before it, the reverse file order alone (run
  `20260930-203606Z-17199-000000`); a file cut silently at the cap (run
  `20260930-203520Z-16810-000000`). Each ran on the fix's working tree before
  its commit (the committed code is that tree), each selected the one test,
  which failed on its named assertion after a rebuild of the spliced crate.
  *Amended 2026-09-30 (the code-complete security review's S3, minor,
  plausible, and S14, nit, confirmed; approved by the operator):* a SHOWN
  recipe name always carries its stored content-hash prefix (`recipe
  claude-code #3f9a1c2d4e5f…`; the fallback for a name the rule refuses is
  unchanged, `recipe #3f9a1c2d4e5f…`). The rule admits `[A-Za-z0-9]`, so an
  ASCII look-alike (`cIaude-code`), a case variant or a reused recipe name
  passed it and rendered verbatim, with no unforgeable part beside it; and
  `unknown` passes it, so a recipe named `unknown` rendered the `recipe
  unknown` fallback's exact words. The module doc's claim that no name can
  imitate a trusted name with a look-alike glyph is corrected: the rule stops
  non-ASCII glyphs; the hash prefix answers the ASCII ones. The label stays as
  it was (`recipe:<name>` for a launch); the recipe beside it now differs in
  the prefix. S3 stays PLAUSIBLE, not confirmed: whether `I` and `l` read alike
  on the real sheet's font is 6.5's flagship to see. Pinned by
  `the_recipe_hash_is_the_unforgeable_part` (a look-alike, a case variant and a
  reused name, each rule-passing, each differing from the trusted sheet in the
  prefix) and `a_recipe_named_unknown_never_reads_as_the_read_failure`; the
  drafted-sheet, table, real-store and door tests now expect the prefix
  (`the_drafted_sheet_is_the_prds_text` pins the draft as amended above).
  DISCRIMINATED: a shown recipe name alone (run
  `20260930-204130Z-19650-000000`; both pins red), on the fix's working tree
  before its commit.
  *Amended 2026-09-30 (the fix diff's light pass, D5, nit; fixed under the
  operator's standing approval as the completion of S2's approved disposition,
  [`phase-6-code-security-review.md`](phase-6-code-security-review.md)):* a
  fleet seat is named under the same whole-store rule. The pin store's seat is
  looked up only once every listed trust store is read: an `@revoked` line for
  the key in ANY file names nothing, a seat included, and so does a file past
  the cap — a seat keeps operator revocations, never operator trust, as the
  guest's derived `known_hosts` keeps them (that derivation withholds a seat's
  pins too when a revocation could go unprocessed). Unrevoked, the seat still
  outranks any name a store gives its key. As built at S2, the pin-store lookup
  returned before any file was read, so a pinned seat key the operator had
  revoked was still named (`seat 8c1f…e2`), and `destination`'s doc claimed
  every file is read before anything is decided. Display only: the verifier
  never reads `known_hosts`. Pinned by
  `the_destination_comes_from_the_operators_stores_by_host_key`, now with a
  pinned seat: named over both stores' names, named by nothing when revoked in
  either store, and named by nothing beside a store past the cap.
  DISCRIMINATED: the seat looked up before the stores are read, S2's as-built
  order (run `20260930-222741Z-80786-000000`; red on the revocation in the
  operator's store); a store past the cap still naming a seat (run
  `20260930-222808Z-81116-000000`). Each ran on the fix's working tree before
  its commit, selected the one test, and failed on its named assertion after a
  rebuild of the spliced crate.
  *Amended 2026-10-05 (gortyn/6.3's text sub-PR; the operator's wording
  rulings X1 and W2):* call D is settled. The operator kept three of its four
  phrasings as built and re-voiced the fourth (X1): a FINITE allowance keeps
  `… — one signature; this ask uses one use of allowance "<id>"`, and an
  UNLIMITED one now reads `… — one signature; this ask draws on unlimited
  allowance "<id>"`. As built at 6.4c, an unlimited allowance's sheet claimed
  a use its spend never takes (decision 5). The input is the spend's own
  `counted` bit, from the same `ApprovalSpend::Pending` that names the
  allowance and carries its `any_user` (`false` only for an unlimited
  allowance; the enum is unchanged): `SheetDraft::finish` gains it, and
  nothing is re-read. Also re-voiced (W2): `sign a git commit or tag
  (namespace "git")`, since the namespace signs tags too. Everything else
  stands: the nine fixed fallbacks, `(any user permitted)`, `(no recipe)` and
  `(recipe unknown)`. One composition the rulings left open was ruled by the
  gortyn-arbiter (Q1, option (a)): an allowance id the rule refuses keeps its
  one fixed fallback whichever the spend, so an unlimited one reads `… this
  ask draws on an allowance whose id cannot be shown`; option (b), `… draws on
  an unlimited allowance whose id cannot be shown`, would have minted a new
  fallback. The branch is unreachable for a verified record (the grant-id
  grammar, `[a-z0-9-]` up to 128, is a strict subset of the rule at the same
  cap), and the operator may overrule it with a one-line edit. Measured with
  `chars()`: the unlimited clause is 3 characters longer than the finite one,
  and the test's maximal set now peaks at 480 of 511 (finite 477, unchanged).
  Pinned by `the_drafted_sheet_is_the_prds_text` (finite) and its twin
  `the_drafted_sheet_on_an_unlimited_allowance_draws_on_it`; `the_sheet_table`,
  every row on both spends; `the_longest_sheet_fits_and_ends_with_the_allowance`
  and `any_records_render_a_bounded_printable_sheet`, each spend's own clause;
  and through the ask and the door, `the_sheet_names_the_allowance_the_spend_chose`
  (unlimited), `the_sheets_any_user_mark_belongs_to_the_spent_binding` (finite,
  now its whole clause) and `an_approved_ask_signs_and_its_sheet_is_the_daemons_text`
  (unlimited). DISCRIMINATED: the unlimited branch showing the finite text
  (run `20261005-094610Z-85192-000000`, six selected, six failed); the finite
  branch showing the unlimited text (run `20261005-094653Z-86109-000000`, five
  of five); the ask passing a constant for the spend's bit (run
  `20261005-094710Z-86576-000000`: both lifecycle pins red, the unit table,
  which cannot see the thread, green); the git phrase reverted (run
  `20261005-094724Z-87025-000000`). Each ran on the working tree before its
  commit, failed at its named assertion with none a compile error, and was
  restored byte for byte.
- **P6-21 — cancellation, EOF, shutdown: the door-level addendum** (6.4b's call
  G). Shipped (`bd0c01ea`). Every local sign's verdict runs inside
  `watch_client` with a per-sign withdrawal token (a child of shutdown, cancelled
  by the watch on the caller's EOF, drop-guarded so a sandbox stop withdraws the
  detached ask); what the watch reads is replayed into the driver after the
  request's reply and before its next frame; once the caller has left, the socket
  is never read again, every later sign is withdrawn before it can ask (a queued
  `approval_withdrawn`, `counted = false`, no helper), and the connection closes
  `eof` (`io` on a socket error; `framing` for a partial replayed tail). The
  refusal notice carries an ask's effective `timeout_secs` through
  `SigningDecision`, from the same field the grant row records (6.2's slot; call
  H). Differs from the spec in two ruled details. A reply write that fails after
  the watch saw EOF closes `eof`, not `io` (O1: the actor is the caller; call
  F). A sandbox stop mid-ask writes NO `agent.request` row for that request —
  phase-3's documented teardown gap (`agent.rs`'s module doc; invariants.md: the
  close row's `connection_id` join fails when cancellation removed the request
  rows) — so a stop joins its withdrawn ask by SANDBOX (the grant row's actor),
  not by `connection_id`, while the EOF case joins by `connection_id`; pinned as
  an ABSENCE and handed to the security review with its two closing shapes
  (call G); daemon shutdown is the same shape. Residuals: the live SIGTERM with
  a real sheet up stays OWED (6.4b's call F, 6.5's); past the side buffer's cap a
  pipelined client's EOF is seen only at the ask's own bound (6.4b's residual).
  Pinned by `eof_before_the_answer_withdraws_the_ask_and_closes_eof`,
  `eof_just_after_an_ok_is_an_approval_and_closes_eof` (deterministic: the
  approval's row held while the door's watch reads the EOF),
  `a_sandbox_stop_mid_sheet_withdraws_the_ask_and_closes_sandbox_closed`,
  `a_request_pipelined_behind_an_ask_is_served_after_it`,
  `a_sign_pipelined_behind_a_gone_client_is_withdrawn_without_a_sheet`,
  `a_partial_frame_behind_a_gone_client_closes_framing`,
  `an_unanswered_ask_times_out_and_its_notice_carries_the_timeout`,
  `the_decision_carries_the_timeout_its_row_records`, and the broker's
  `an_allowed_sign_forwards_the_clients_frame_byte_identically` (the pending
  sign's request is the forwarded frame, RSA flags 2 and 4). DISCRIMINATED: the
  watch unwired (run `20260930-175148Z-4643-000000`); the pipelined bytes
  dropped (run `20260930-175206Z-5556-000000`); a gone client's sign not
  withdrawn (run `20260930-175223Z-5915-000000`); a failed write after EOF closing
  `io` (run `20260930-175241Z-6305-000000`); the drop guard removed (run
  `20260930-175248Z-6749-000000`); the notice without the timeout (run
  `20260930-175302Z-7238-000000`); the decision's timeout not the row's (run
  `20260930-175311Z-7683-000000`); the request re-deriving its flags (run
  `20260930-175319Z-8024-000000`).
  *Amended 2026-09-30 (the code-complete security review's S6, nit — the
  verifier downgraded it from minor; approved by the operator):* "every later
  sign is withdrawn before it can ask" holds at posture `on`, where an ask
  has waits to withdraw from. At `audit` there is no ask and nothing to
  withdraw: a would-be ask behind a gone caller is judged as at `on` and, like
  a counted standing record at every evaluating posture (`audit`, `on`), spends
  one use of a finite allowance with no sheet (`grant.allowed` advisory,
  counted, human-in-loop), where `on` records a queued `approval_withdrawn`,
  `counted = false` — P6-23's `audit` as built and O5's budget parity (an
  advisory refusal still signs, so an unspent row there would forward a
  signature with no debit). Doc only.

*Ruled 2026-09-30 (the operator): call B — kept as landed (the local door's
pre-check stays standing ∪ allowance; any later widening is pre-check-only,
since `Coverage::covers()` also drives the listing); call G — phase-3's
teardown kept (the stop case writes no `agent.request` row), revisited after
the security review; call D — the four non-draft sheet phrasings are re-voiced
before 6.5's flagship.*

*Ruled FINAL 2026-10-04 (the operator, after the security review, its light
pass and the Codex round raised nothing on it): call G — "Keep it as landed,
then." A withdrawn ask with no `agent.request` row is by construction a
seat-side teardown (a sandbox stop or daemon shutdown), since a caller's EOF
always writes the row. What the chain loses is the target of an UNAPPROVED ask
(the SSH key, the destination, user or namespace, and the connection), which
`GrantDeniedPayload` does not carry. It is the gap phase-3 already accepts for
a cancelled, allowed sign (invariants.md: the close row's `connection_id` join
fails when cancellation removed the request rows), and closing it later is
additive: a row of an existing kind, with no new kind, field, reason or
migration. Shape (b), finishing the row before dropping the socket, is
rejected: it delays revocation at teardown.*

**6.5 — ceremony, evaluate, close**

- **P6-25 — the fleet-ops window.**
  - The rebuilt phone app installed FIRST; `proxenos-approval enroll` on
    mac-dev; a demo recipe with axis `prompt`; the first allowances via
    `allowance new` (one N-use for the flagship; the certs-only re-mint rides
    along if before 2026-10-21).
  - *Record:* `M6-fleet-ops.md` + transcripts (clause 4).
- **P6-26 — the flagship** (decision 10), at `on` on mac-dev (AVF), each arm
  with the notice read in the guest:
  1. a recipe whose sandbox holds an allowance with a finite budget;
  2. an ask, a touch, the push proceeding, and a chain row naming the spent
     grant id with `counted = true` — a recorded spend, no remaining balance;
  3. the budget exhausted → `budget_exhausted`, no sheet;
  4. an ask not answered → `approval_timeout` inside its bound;
  5. an act outside every allowance → no sheet, denied as today;
  6. the tampered prompt: P6-2's splices + the live negative;
  7. `approval_declined`;
  8. an axis-`deny` recipe: the key listed with its "some uses may not be
     available to this sandbox" comment, a sign refused
     `prompt_unavailable`, no sheet (O6);
  9. a realistic harness session under the one-touch-per-push setup
     (Q14), with connection sharing off (R2-Q09): its fetches and background
     clones raise no sheet, and each push raises exactly one. One more case
     with sharing ON records that a second push over the open connection
     raises no sheet — the documented limit, not a defect. 6.5's evaluation
     COUNTS sheets per session with and
     without the setup and records both in `M6.5-real-fleet.md`.
  
  Each notice is read after the refusal returns. *The predicate (Codex
  round 2's R2-Q06; the operator's ruling):* before sending the request,
  the rig records T0, the HOST clock floored to the second (`at=` is
  written by proxd, on the host clock, at one-second resolution). It passes
  when the notice shows this refusal's reason and key with `at ≥ T0`,
  within the delivery limit 6.2 measures and records; past that limit it
  is a finding (review F10, Q07). Arms whose notice lines would repeat run
  with the next T0 strictly later than the prior matching notice's `at`
  (wait for the host's next second after that publication), so an old line
  cannot pass `at ≥ T0` and byte-identical coalescing (P6-8) cannot hide a
  publication. Comparing against the client's receipt time can
  never pass reliably and is not the test.
  - The demo video: separate, non-evidence, its hash in the record.
  - *Record:* `M6.5.jsonl` + `M6.5-real-fleet.md` (clause 1).
- **P6-27 — the normative text and the close.**
  - The invariants delta (below); the `.claude/rules/mesh.md` headline; ADR
    0034 → Accepted; notes in `future/0096`, `0119`, `0131` (recording the
    RENEWED → REISSUED rename: review F18, then the step-back ruling) and
    `0153`; the close texts;
    `0.29.0`; `tools/release/verify-close.sh 0.29.0` exits 0.

*Close texts (2026-10-07, gortyn/6.5 — the ceremony, the flagship and the
close. Collected 2026-10-06 on mac-dev at `106b22ac`, posture `on`, the
operator present; recorded on sub-PR #520 (`gortyn/6.5-close`) in three
sessions: S1 the transcripts and `tools/gortyn-m65`, S2 these texts, the
records, the futures and the launchd item, S3 the bump. Evidence
[`results/M6.5.jsonl`](results/M6.5.jsonl) and
[`results/M6.5-real-fleet.md`](results/M6.5-real-fleet.md) (clause 1, with
clause 2's launchd measurement), [`results/M6-fleet-ops.md`](results/M6-fleet-ops.md)
(clause 4). The record's rev differs from `106b22ac` only on m65's
allowlist, comment lines only for the one proto file (`tools/gortyn-m65`'s
README, "The pin").*

- **P6-25 — the fleet-ops window.** Shipped 2026-10-06 18:09–18:17Z: the
  phone app first (from `106b22ac`), then the ceremony, epoch 28 → 29 and
  grant seq 10 → 11, the certs-only re-mint riding along (every `not_after`
  now 2026-11-05T18:15:22Z). The first allowances were composed by
  `allowance new`: the finite K_F (4 uses) and the unlimited K_U (`userauth`
  and SSHSIG `git`) as planned (E1), plus a third, the 1-use K_X expiring at
  `T_6`, for arm 6 (the 6.5 design's ruling R-A). The demo recipes
  `touch-flagship` (`prompt`) and `touch-flagship-deny` (`deny`) were
  registered the night before. Differs from the item in two recorded ways.
  The factor was carried from 6.1 S2's enrollment, not enrolled in the
  window, and the selfhost update reported it enrolled. mjolnir received
  files only, since it runs no proxd; its read-back waits for its next
  start. What would have refused a wrong set, each observed passing: the
  expected diff written before the import (whose stop condition was an
  old-build card), the phone review (MATCH), the offline verify (the
  manifest against the signed set, field by field: IDENTICAL, 7 records),
  both running seats' read-back (seq 11, `records_verified 7`, no
  revocation), and the positive control `pc-1`, which listed K_F with the
  pointer and served a standing fetch sign. Findings: two card nits
  (`future/0209`) and the raw-seconds window again (`future/0131`'s note).
- **P6-26 — the flagship.** Shipped: the nine arms at `on` on mac-dev (AVF),
  each refused arm's notice read in the guest with `at ≥ T0`. `tools/gortyn-m65`
  re-derives all 35 attempts of the day to the day's own verdict at fence
  F: 30 PASS, and the five FAILs the day classified before F
  (`pf-flagship-1`, `dry-arm9-shared-1`/`-2`, `drain2-A-1`/`-B-1`), none
  of them a planned arm's final attempt. The finite allowance recorded four
  `counted true` rows (allowed, `approval_timeout`, `approval_declined`,
  allowed) and then `budget_exhausted` with no sheet; arms 5a/5b refused
  `no_matching_grant` with no sheet; arm 8 listed K_F as "may not be
  available to this sandbox" and refused `prompt_unavailable`. Sheets per
  scripted session of 8 logins: 8 without the split-key setup, 2 with it; a
  real `claude -p` session under the setup raised 2 for its 2 pushes; with
  sharing on, two pushes raised 1 (R2-Q09's documented limit). The demo
  takes are non-evidence; their sha256 are in the record. Differs from the
  item in four recorded ways.
  1. **Arm 6 is "an approval creates no authority"** (R-A): K_X's sheet was
     up before its window closed, the answer came after it (the row at
     `T_6` + 4.45 s), and the post-answer check refused `grant_expired` with `approved true` and
     `counted true`. That is the LIVE half of ADR 0034's criterion 6; the
     tampered-request half is P6-2's splices (`M6.1.jsonl`).
  2. **`arm9-claude-1` is graded for real.** The day judged it dump-only, by
     its terminal row; m65 grades its rows against its own logins (the
     operator, close S1).
  3. **The run's departures**, each in the day log and the record: no
     Bitwarden restore between drain trials 1 and 2; trial 2's first
     attempt UNSUCCESSFUL (B1 served) and run again as `trial2-2`; the extra
     checkpoint X1; the rehearsal's stale `drain/CURRENT` defect, fixed in
     the rig; a bogus `pi-smoke` index line removed at F.
  4. **The live drain is a limited record** (R-H, the operator, 2026-10-06):
     every ask's withdrawal row and teardown landed before the store closed
     (trial 1 complete in 0.305 s; trial 2 in 30.055 s, at the drain's own
     30 s deadline, with the WARN). B has eight unfinished requests by rows:
     H + unknown = 8, with H ≥ 1 witnessed for B1 (the operator's
     close-review ruling, 2026-10-07, CL-Q01). A durable detached verdict
     does not prove its connection resumed to forward the SIGN, so m65
     records H 1 and unknown 7 and checks the accepted H ≥ 1 separately.
     `live_saturated_occupancy = unproved`: the rows cannot show the
     31 queued asks still queued at the signal. The in-process saturated pin
     stays the occupancy evidence (P6-21); `future/0210` tracks a live read.
  The instrument: m65's `--self-test` runs 116 assertions covering the
  baseline, rejected mutations and outcomes that must remain accepted:
  the escape table in its README (the 6.5 session design's §6), the close S1
  Fable lens's additions, the pin's rows, and the close-review checks of
  index/route completeness, git outcomes, approval fields and the bounded
  H claim. m65 does not check the harvest's
  authenticity (no hash-chain fields); the raw archive's sha256 in the
  record anchors it.
- **P6-27 — the normative text and the close.** Shipped:
  - **The invariants delta, as built** (`invariants.md`): §Factor-signed
    grant plane gains "Runtime approval consumes; it never creates" and its
    amended bullets (the enforcement entries and the S4 scan, the local
    door's O6 listing beside the tenant's two reads, the verdict kinds'
    appended fields and the four factor value sets, the stale window's
    exception); §Capabilities' tag-28 bullet gains the revocation-lag
    residual as SC-Q03 corrected it; §Sandboxing gains tag 18 and the
    refusal-notice bullet; §Control-plane app's launch defaults gain
    `[approval]`; §Audit & identity says the total stays 60. The relay
    gate's exclusion set was already LANDED at 6.4a. The `mesh.md` headline
    and the two `proto/audit_events.proto` comments (`grant_id`'s meaning;
    call D's exception) landed with it. Differs from the drafted delta in
    one placement: the appended-field text sits in the verdict-kinds bullet,
    with a pointer from §Audit & identity. Every test the delta cites
    resolves (`tracker.mjs cite`).
  - **ADR 0034 → Accepted**, with a Ratified line naming this record.
  - **The futures:** notes in `0096`, `0119` (its trigger fired), `0131` (the
    RENEWED → REPLENISHED → REISSUED history) and `0153`, which is RESOLVED
    (the operator, S2: a design-input whose design shipped); a note in
    `0171`, whose own trigger fired; new `0207`–`0210`.
  - **launchd's grace** (step 8's as-built note). `ExitTimeOut` 50 in the
    app's and selfhost's plists; the app's stopping commands off the main
    thread (the Linux twins too). Differs from the close plan's three-part
    item in one way, by measurement: its part (a), a wait after `bootout`,
    was not built. A bootout that names the plist already waits out the
    grace, and the app and selfhost use that form; the race the plan
    recorded is the service-target form, which neither runs before a
    bootstrap (the operator, S2). Pinned by
    `live_bootout_by_plist_path_returns_once_the_old_process_is_gone`
    (opt-in; the pre-push hook runs it once per macOS build), proved to
    discriminate by pointing its path arm at the target form, an async
    launchd (panoptest `discriminate-package` run
    `20261007-065354Z-27368-000000`: red at "returned with the job still
    loaded"); the plists by `plist_sets_exit_timeout_50_as_an_integer` (red
    with a `<string>`, run `20261007-065651Z-36388-000000`) and
    `tools/selfhost/test-selfhost-plist.sh` (red against the pre-fix
    selfhost and a `<string>`). The changelog fragment says an existing
    install keeps 5 s until re-registered. **The prose sweep** (the
    measured correction of a stated fact; `scripts/prose-grep.sh` for
    `ExitTimeOut`, `exit timeout`, `SIGKILL`, `launchd` and `20 s` across
    `crates/ docs/ tools/ app/`, every hit classified): this close's new
    text (the two launchd modules, selfhost and its table, m65, the
    records, `invariants.md`, the probe) states the measured 5 s; step 8's
    "the plist sets no `ExitTimeOut`" is corrected here by its as-built
    note; the PRD's other hits (P6-21's pin, the 6.4b close text's "No
    `ExitTimeOut` is proposed", the review's Q11 and R2-Q07 rulings) are
    dated history, true when written; the day log's 16:03 "launchd's 20 s
    SIGKILL budget" is corrected in place by its own CORRECTION entry,
    committed with it. The other `SIGKILL` hits describe sandbox/VMM
    termination, daemon or CLI crashes, helper/test-harness kills, the
    fleet-lock's orphan handling, or M4.4's `dirhelper` reset and launchd
    memory-pressure kill; none states proxd's exit grace. The loopback
    sshd runbook and script also describe asynchronous **service-target**
    bootout and its unload poll (`launchctl_job_absent`, D2), consistent with
    the measured distinction here. Remaining `launchd` hits name service
    management, socket ownership, inherited resource limits, app lifecycle,
    those historical probes or identifiers such as `ResolvedLaunchDefaults`;
    `future/0201` and `hermes-daily.md`'s "launchd restarted it 5 s
    later" is the respawn after `kickstart -k`, a different interval.
    The `proxd_restart` comment now distinguishes exit grace from total
    call duration: the probe's 10.049 s at grace 4 establishes no upper
    bound. Remaining `20 s` hits are other test/startup/handshake bounds,
    measured durations or historical hold probes, and lexical matches
    such as `120 s`, `420 s`, `e20Seats`, hex bytes and "20 served". None
    adds a current proxd-grace claim. These two prose corrections landed
    at Codex review; no future was filed.
  - **`0.29.0`** and `tools/release/verify-close.sh 0.29.0` at S3.

## Evidence plan

**The order.** Every record is collected on a tree the integration branch's
draft PR has already accepted: push → every lane green → collect → commit the
record → push. `M6.0` included: 6.0's first push opens the draft PR, and its
record waits for that push's lanes (review F8 — the plan-template makes the
rule "not optional", and the wait is minutes).

**The records:**

| Record | What | Clause |
|---|---|---|
| `results/M6.0.jsonl` + transcripts | The spike: G1–G8 on mac-dev — what macOS does from a LaunchAgent, the failure taxonomy, and the numbers (latency, hold tolerance) later decisions derive from | 1 + 2 |
| `results/M6.1.jsonl`–`M6.4.jsonl` | The per-item splices the close texts cite, pinned to the head they ran on; `M6.1` also the real enroll + touch from a `branch-bundles.yml` run (clause 1), `M6.2` the notice on AVF and Firecracker (clause 1), `M6.3` the hand-run iOS and composer tests (clause 3) | 3 (+ 1) |
| `results/M6-fleet-ops.md` + `transcripts/M6-ops-*` | The ceremony: the manifest, the phone's diff (the new copy, REISSUED if any), the install read-backs, the enrollment | 4 |
| `results/M6.5.jsonl` + `M6.5-real-fleet.md` + transcripts | The flagship's nine arms at `on` on mac-dev | 1 |

**Not recorded — the gate expresses them:** the posture table, the axis's
order and default, the reason sets and their scrape tests, the container
tier's notice (the real Linux gate), the tenant pins.

**Tier statement.**
- **Live:** AVF on mac-dev — the one seat with the factor.
- **The notice on the container tier and Firecracker:** gate-proven (the real
  Linux gate on odin; the Firecracker CI lane once its rootdisk carries the
  new entrypoint), with the Firecracker notice also recorded in `M6.2`.
  *Amended 2026-10-05 (approved by the operator): "once its rootdisk carries
  the new entrypoint" is moot since `1f8d9f52` — CI builds the Firecracker
  guest per commit and the live tier boots it; no runner step.*
- **Linux and Windows seats:** no factor; the verifier's
  `prompt_unavailable` is pinned by tests, with no live leg. Linux has a
  local door; Windows has none, and HCS continues to refuse the directive.

**One narrow adversarial lens on each rig at its design time** (the gortyn/3.2
S8 precedent): an escape table — the ways the rig stays green with the
mechanism broken, and the assertion that closes each — and the smallest
compiling splice with its predicted red.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Approval request | Domain label, operation kind, fresh nonce, a digest of the complete sign request (key blob, data, flags), grant id, sandbox id | proxd → `proxenos-approval` (stdin) → the Secure Enclave | RAM only; never persisted, never on a wire | The life of the ask |
| Sheet text | Sandbox label, recipe name, destination, user or namespace (O3), short key fingerprint, allowance id | proxd → the helper → LocalAuthentication → the screen | Not stored; the row keeps its FIELDS, not the text | On screen for the ask's life |
| Factor signature | P-256 ECDSA over the request | The Secure Enclave → the helper → proxd | RAM | Discarded after verification |
| Enrollment file | Format, factor kind, policy, SEC1 public key, the Secure Enclave-wrapped key blob, created_at | `proxenos-approval enroll` → disk → proxd (read) and the helper (read) | `<state_dir>/approval/factors/`, one file per factor, mode 0600 | Until re-enrollment or removal |
| Approval rows | `grant.allowed` / `grant.denied` + decision 3's fields (human-in-loop marker, kind, policy, key fp, registration, wait, effective timeout, grant id, counted; backoff, approved and `factor_failure` on denials only — `factor_failure` names which way the factor failed on an `approval_failed` row, e.g. `not_matched` or `biometry_locked_out`: the record of a person's failed attempt to approve; *added 2026-09-30, the security review's S17*) | proxd → the seat's audit chain | `audit_entries` | Permanent (hash chain) |
| The notice | One line: time, reason, key fingerprint, timeout, gloss | proxd → the control dir (container) or tag 18 → the entrypoint (VM) → the guest's `/run/proxenos/agent-refusal` | The control dir on the host; the guest's tmpfs | Latest only, overwritten *(2026-12-27, `future/0214`: one such line per key and reason, each with its latest time)*; ends with the sandbox |
| Key-comment pointer | One of two fixed strings ("some uses may need human approval" / "some uses may not be available to this sandbox" — O6, Q06), at `on` only, + the key fingerprint | proxd → each identities answer → the guest's ssh client | Not stored | Per answer |
| `[approval]` config | `timeout_secs` | `config.toml` → proxd at startup | `<state_dir>/config.toml` | Until edited |
| Ceremony artifacts | The allowance manifest, grant-set bytes, the phone's diff screenshots | The operator's Mac → the repo's transcripts | `results/transcripts/M6-ops-*` | Permanent in git |
| The demo video (decision 10; review F9) | A screen recording of the flagship build: the sheet's text (sandbox label, destination, user, allowance id, key fingerprint) and the terminal | The operator's Mac → design partners, at the operator's discretion | Outside the repo; its hash in `M6.5-real-fleet.md` | Operator-managed; not evidence |
| Helper stderr (review F9) | Nothing: the helper writes only the protocol, to stdout | — | proxd discards stderr | None |

## Custody table

One new key: the approval factor. The SSH keys are unchanged (the upstream
agent holds them).

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Factor key: generation | This Mac's Secure Enclave, by `proxenos-approval enroll` | Non-extractable P-256; access control `.privateKeyUsage` + `.biometryCurrentSet` | No one; the Enclave signs, the key never leaves |
| Factor key: at rest | The enrollment file's blob — an Enclave-WRAPPED handle, not the key | Opaque blob, 0600 | Readable by the same uid by design; every use still needs an enrolled finger at this Mac, and the blob is useless on another Mac |
| Factor key: use | The Enclave, per ask, after LocalAuthentication | One signature over proxd's request | The finger on this Mac's sensor (CurrentSet: the enrolled set only) |
| Factor key: backup and recovery | None — re-enrollment IS the recovery | — | The operator, locally |
| Factor key: invalidation | A fingerprint added or removed; the Mac replaced or wiped | The key is dead; asks fail `approval_failed` | — |
| Factor public key | The enrollment file; rows reporting factor engagement carry its fingerprint (decision 3) | Public | Anyone |
| Nonce and signature | proxd RAM | Ephemeral | The daemon process |

## Approval surface

Two surfaces, and the plan-template's four questions for each.

| Question | The phone (the allowance, at ceremony time) | The Mac (the ask, at use time) |
|---|---|---|
| What does the approver see? | The existing ADDED/REVOKED cards, now with the human-in-loop row's new copy (decision 8), the budget row, and REISSUED for a reissue (decision 11), fingerprints chunked | The Touch ID sheet: macOS's "`<name>` is trying to" + proxd's reason string (sandbox, recipe, destination, user or namespace, short key fingerprint, allowance id, "this ask uses one use") |
| Can a compromised composer change what is signed without changing what the approver sees? | No: the rendered fields ARE the binding's fields (gortyn/1.1's fix), and the REISSUED pairing is computed on the phone from records equal in everything but id, window and budget, so the composer cannot make an altered binding, or a dropped human-in-loop mark, render as a reissue | Yes — the sheet's text is proxd's, and a compromised proxd can lie. That is ADR 0034's assumed residual, and it is bounded by decision 3: a touch can only spend an allowance the phone already approved on its own screen. A compromised proxd needs no touch at all (it holds the agent socket) |
| Diff or inventory? | A diff: added, revoked, reissued, the rest counted | Neither: context, deliberately not diff-shaped (a sheet that looked reviewed would be the error) |
| Where does naming come from? | Approver-side: the phone's petnames and its own rendering | proxd's own records: the sandbox label, the recipe store, the operator's trust store for the destination; never a raw guest byte, and every string through one rendering rule (O3) |

*Amended 2026-10-05 (the operator's wording ruling X1):* the Mac's "this ask
uses one use" is a FINITE allowance's; an unlimited allowance's sheet reads
"this ask draws on unlimited allowance" and its id (decision 8, P6-24).

**The ruled `GrantDiff.swift` edit** is what keeps the phone honest: its copy
states the claims the verifier enforces (a user-verified human approval,
today Touch ID at this seat; only for sandboxes the owner allowed to ask,
however the capability was issued; each ask spends; unanswered or declined
→ refused; other seats → refused; `audit` → no ask), and the factor tripwire
forces the copy to be revisited when a new factor kind appears.

**Disclosure.** The CHANGELOG, under Unreleased, in the commits that make each
change, and the `0.29.0` release notes:
- Touch ID runtime approval on a Mac for sandboxes the owner lets ask (a
  recipe's `prompt` axis, or the same capability issued at the Mac), each
  ask spending one use of a phone-signed allowance;
- an unanswered ask DENIES after the configured timeout (default 30 s);
- the approval axis defaults to `deny` — nothing prompts without a held
  `prompt` capability, whether recipe-issued or supplied at raw create;
- at posture `audit`, human-in-loop asks are auto-approved and logged, with
  no sheet;
- every brokered sandbox gains `/run/proxenos/agent-refusal` and, at `on`,
  a pointer in a human-in-loop key's comment; `off` and `audit` keep plain
  fingerprint comments;
- the phone's new human-in-loop copy and the REISSUED row;
- `proxenos-approval` ships beside proxd on macOS, and macOS builds need
  `swiftc`.

Also: operator docs (enrollment and re-enrollment, allowance authoring, the
recipe axis, the notice for harness authors), the ADR 0034 and ADR 0029
amendments, and the invariants delta.

**Evidence.**
- 6.0 → clauses 1 + 2 (`M6.0`).
- The 6.1–6.4c splices → clause 3; the real enroll + touch and the VM-tier
  notices → clause 1 (`M6.1`–`M6.4`).
- The ceremony → clause 4 (`M6-fleet-ops`).
- The flagship → clause 1 (`M6.5`).

## The invariants delta (drafted 2026-09-29; lands at 6.5, final at close)

*Landed 2026-10-07 at the gortyn/6.5 close: every item below is in
`docs/architecture/invariants.md` as built, with the `mesh.md` headline and
the two proto comments; P6-27's close text says where each went.*

*Amended 2026-09-30 by the code-complete security review
([`phase-6-code-security-review.md`](phase-6-code-security-review.md): S11,
S5, S7 and S12, approved by the operator).* The new paragraph's home is
named: §Factor-signed grant plane (the draft said "§Mesh / the grant plane",
which is no invariants.md section). Anchors now cite a bullet by its bold
headline, since line numbers drift (the draft's `:4962-4975` and
`:5158-5174` had come to point at unrelated text). What 6.4a already landed
is marked LANDED. And the draft gains what it missed: the entry the local
door calls, the proto's `grant_id` and factor-presence comments, the four
factor value sets, both peer-reason relays, the stale window's exception
(call E), and the tag-28 revocation lag.

- **§Factor-signed grant plane**, a new paragraph:

  > **Runtime approval consumes; it never creates (gortyn/phase-6, ADR
  > 0034).** A `human_in_loop` record is spendable at runtime only at the
  > local agent door of the seat holding an enrolled, user-verified factor,
  > and only after every standing candidate: one sheet daemon-wide, asks
  > FIFO within a sandbox and round-robin across sandboxes (one place per
  > sandbox in the daemon-wide line, and a per-sandbox backoff after asks
  > that held the permit and ended without an approval, including failures
  > before readiness — Q10; a fresh standing allow neither advances nor
  > resets it — R2-Q04), the timeout from enqueue, and the use spent
  > after the factor reports it can ask and BEFORE the sheet. Every
  > ask that reaches the sheet spends from a finite allowance, answered or
  > not; an unlimited allowance consumes no counted budget. A queued timeout,
  > a withdrawal before the spend, a deadline expired before the spend and a
  > fault before readiness spend nothing (review G5, O1). A successful finite
  > spend remains counted if the deadline or withdrawal prevents the sheet.
  > A spend that errs or finds exhaustion keeps its own reason ahead of a
  > retained withdrawal or deadline (R2-Q03). Classification runs afresh
  > under the permit before starting the helper — the entry's standing-first
  > pass, spending counted standing records as today and never the
  > allowance (R3-Q01) — and the spend-last call
  > re-reads the live set after readiness (R2-Q01). A valid helper answer is
  > followed synchronously by the full non-spending check against the spent
  > record in the live context; a failing check denies with the verifier's
  > reason and `approved = true`, without selecting another record (R2-Q02,
  > R2-Q05). A later withdrawal affects delivery only (Q03).
  > An unanswered, declined, failed or withdrawn ask denies with its own
  > reason; those four reasons are local-only: both registry-gated relays of
  > a peer's refusal reason refuse them (the dialing seat's agent relay gate
  > and the fleet-SSH dial door, tag 102), and the two peer-refusal paths
  > that consult no registry, the a2a peer-audit refusal and the fleet
  > inference dial, print a peer's words attributed to the peer and never
  > write them to this seat's chain (S12). The `proxenos/agent/1` tenant never
  > prompts. The sheet is context, never a diff; its text is the daemon's.
  > The tag-28 check is per REQUEST, so a revocation reaches the sandbox's
  > NEXT request, not an ask already past its check: that ask can still spend
  > one use and raise one sheet within one approval timeout (at most 90 s),
  > about one per sandbox under the backoff; destroying the sandbox withdraws
  > its asks at once (S7, a recorded residual; O2 forbids a second engine
  > check).

- **§Capabilities**, the tag-28 bullet: LANDED at 6.4a (`02d2a322`): tag 28's
  own `AgentBrokeringGrant` message with the `approval` axis, in place, and
  O2's judged-value accessor (`CapabilityCheckPass::agent_approval`). What
  remains for 6.5: one clause on its "re-checked at every REQUEST" — a
  revocation reaches the NEXT request; an ask already past its check can
  still spend one use and raise one sheet within one approval timeout (S7).

  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-Q03):*
  the S7 time bound in this capability clause and the drafted runtime-approval
  paragraph above starts at enqueue, after initial enrollment and
  classification, not at capability revocation. Those earlier awaits have
  no established finite bound. Backoff delays unanswered asks and is not a
  guarantee of only one post-revocation ask per sandbox. Destroying the
  sandbox signals withdrawal; uncancellable spending still finishes and
  records its result. The operator ruled documentation-only correction:
  the one capability check and the enqueue-based timeout are unchanged.

- **§Factor-signed grant plane**, existing bullets to amend as well as the
  new runtime-approval paragraph:
  - the relay gate (the bullet whose paragraph opens **The relay gate: a
    remote reason is recorded only if this seat registered it AND this door
    does not author it**): LANDED at 6.4a (`4fefc253`, `b75b2da4`) — 45
    registered reasons, the second local-only exclusion set, still 36
    relay-accepted; the tag-102 relay's exclusion likewise (the ssh dial door
    bullet: "The four local-only approval outcomes … are refused like any
    peer-authored string");
  - the context anti-fork (**There are exactly THREE enforcement points, and
    they share ONE verify path**): ssh signing's production entries are
    `signing_verdict_asking` at the local agent door (it asks) and
    `signing_verdict_holding` on the `proxenos/agent/1` tenant;
    `signing_verdict`, which the bullet names as the door's entry, has had
    only test callers since 6.4c (S11). The local approval entry still goes
    through `GrantPlane` (`self_seat_verify`, `self_seat_spend`,
    `self_seat_recheck`); the other enforcement entries keep `verify`. Its
    "a source test forbids wrapping a verdict in a cancelling combinator"
    now covers every async `GrantPlane` entry, phase 6's two included, and a
    call anywhere inside a `select!` or `timeout(` (the security review's
    S4);
  - distinguish the local door's O6 listing — at `on`, three tiers (standing
    only, mixed, allowance only; upstream order within a tier) with the
    fixed pointer on a human-in-loop key — from the tenant's standing-only
    identities read (**The two coverage reads are different lists, from the
    same snapshot.**, in the tenant's bullet); the tenant's two-read rule
    stays unchanged;
  - the stale window (**A `grant_set_stale` denial is audited once per class
    per window; every other reason is unsuppressed.**), a new clause (6.4b's
    call E; the security review's S5): the window never withholds a row that
    records a spend (`counted` true, or absent after a ledger error) or a
    human's approval (`approved`); every other stale row, an ask's included,
    keeps the one window. Pinned by
    `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`.
    *(Dated note, 2026-10-30: since release-readiness/T13h that bullet opens "audited
    once per class, and per requesting sandbox within the class, per window".)*
- **§Sandboxing**:
  - `SandboxControlFrame` tag 18, the refusal notice (VM tiers); the
    container tier's notice rides the read-only control dir;
  - the notice's content rule (registered strings and fixed glosses only;
    latest refusal; per sandbox) *(2026-12-27, `future/0214`: one line per
    key and reason, the newest first, in place of the latest refusal alone)*;
  - the entrypoint's writer never follows a link (`O_EXCL | O_NOFOLLOW`);
  - the guest `/run/proxenos` tmpfs holds tag 17's largest files AND a
    notice rewrite (`MAX_FRAME_BYTES + 4 * 4096`; P6-10 as amended, S8), so
    the frame cap stays the ONE limit an operator meets.
    Superseded by release-readiness refusal legibility (`future/0214`, #812),
    2026-11-04: both notices and a rewrite of each,
    `MAX_FRAME_BYTES + 4 * 4096 + 2 * EGRESS_NOTICE_PAGE_BYTES` (invariants.md
    §Sandboxing). Superseded again 2026-12-27 (`future/0214`):
    `MAX_FRAME_BYTES + 2 * 4096 + 2 * AGENT_NOTICE_PAGE_BYTES + 2 *
    EGRESS_NOTICE_PAGE_BYTES`.
- **§Audit & identity**: the appended `grant.*` fields; kinds stay 60;
  `counted` continues to report a finite-budget spend, and is absent on an
  approval-path `ledger_unavailable` denial: no claim about a spend (Q01).
  `grant.denied` gains `optional bool approved`: true only on an
  approved-then-lapsed denial and absent otherwise (R2-Q05). Factor fields
  record engagement from readiness, not approval — except a fresh standing
  allow found by the spend-last call after readiness, whose `grant.allowed`
  carries none (6.4b's call D: there they would read as a human's approval);
  the chain records spends with Q01's lower-bound qualification, never a
  remaining balance (R2-Q08). Also (S11):
  - the verdict-kinds bullet (**The three verdict kinds are append-only and
    carry ALL-None actors**) lists the four closed factor value sets beside
    `GRANT_DENIAL_REASONS`, `GRANT_ENFORCEMENT_POINTS` and `ceiling_source`:
    `factor_kind`, `factor_policy`, `factor_registration` and
    `factor_failure`, append-only, one mapping each
    (`proxenos_grants::approval`'s `FactorKind`, `FactorPolicy`,
    `FactorRegistration`, `FactorFailure`; pinned by
    `the_factor_vocabularies_are_append_only`);
    *(Dated note, 2026-10-30: since release-readiness/T13h that bullet opens "The
    three verdict kinds are append-only".)*
  - `proto/audit_events.proto`: `GrantDeniedPayload.grant_id`'s comment
    ("The allowance an approval-path refusal spent, or tried to spend")
    becomes "the record an approval-path refusal spent or tried to spend:
    the allowance, or a counted STANDING record whose spend faulted under
    the permit" (P6-15's `SelfSeatDenial`; flagged by 6.4b's call D); and
    the factor fields' "present once proxd has read the helper's `ready`"
    gains call D's exception above.
- **§Control-plane app + distribution**, launch defaults (**The daemon
  launch-defaults config file is the ONE sanctioned daemon-behaviour
  addition**): the inventory gains the third file-only table, `[approval]`,
  with `timeout_secs` (O7 dropped `steal_focus`), parsed on every platform.
  The app's key-scoped write surface stays unchanged.
- **CLAUDE.md / `.claude/rules/mesh.md`**: one headline for the consume-only
  rule in the rules file. The relay headline's new exclusion set is LANDED
  at 6.4a (mesh.md's tag-102 line and "The relay gate records a remote reason
  only if registered here …"). Keep the one capability-check site and the
  no-IDLE-deadline headline; an active ask's deadline does not add an idle
  socket deadline.

## Considered alternatives (recorded to avoid re-litigation)

Each is stated under its decision. In summary:
- **The factor:** `.biometryAny`, a passcode fallback, the Watch (1).
- **Scope:** a forwarded sign (A); a presence signature over the mesh (B)
  (2).
- **Additivity:** a phone-signed registration now; a "biometry required"
  format field (3).
- **Mechanics:** objc2 in-process; the keychain; a Rust LocalAuthentication
  crate (4); the helper names `proxenos-assent` and `proxenos-approve` (4 and
  11, the review session's ruling).
- **Budget:** approvals spend; a time window (5).
- **Timeout and legibility:** a measured constant; an unbounded wait;
  app-writable keys; a notice file alone; stderr; an agent-protocol extension
  (6).
- **Classes and posture:** egress; admission; `audit` showing the sheet; a
  per-grant axis (7).
- **Surface:** a diff-shaped sheet (8).
- **Status:** accepting ADR 0034 at planning (9).
- **Evidence:** the demo video as the record (10).
- **Authoring:** "renew"; hand-edited `grants.json` alone; a touch converting
  to standing (11).
- **The approval line (H1, H2):** one daemon-wide line; extras refused at
  once; refusing during a backoff; a seat-wide backoff; a decline demoting
  the sandbox for life.
- **The withdrawn ask (O1):** the locked three reasons (EOF as a timeout,
  shutdown as a failure); a fifth reason splitting shutdown from EOF.
- **`future/0153`'s zero-code interim** — a FIDO2 `ed25519-sk` GitHub key with
  touch required. Rejected as the design (kept as an operator option): it is
  not grant-aware, the touch carries no context about which sandbox asked, it
  is not recorded as a factor, and the broker has never run `sk-` key types.

## Open for the review (new since the rulings; the defaults stand unless ruled)

Raised by the calibration pass and the overnight Fable round after the
rulings. **O1 and O6 need the operator's ruling before 6.4a lands** (both RULED
2026-09-29); the rest carry defaults the review concurred with.

- **O1 — the reason for a withdrawn or dismissed ask. RULED 2026-09-29: a
  fourth local-only reason, `approval_withdrawn`, plus the
  queued-withdrawal clause.** Client EOF mid-sheet (for example, GitHub drops
  a held sign — G6 says how often) and daemon shutdown.
  - **The ruling.** One reason for both actors, the caller and the seat;
    which one is the connection's close row (`eof` or `sandbox_closed`),
    joined by `connection_id`. It covers withdrawal at every stage after
    classification, `counted` saying whether a use was spent — so a queued
    withdrawal writes a row too (`counted = false`), recording the demand
    as a queued timeout does. Folded into decision 3 (dated), the flow
    (steps 3 and 8), the glosses, §Additivity, G6, P6-1, P6-16, P6-20,
    P6-21, the invariants delta, the Codex focus and the Risks; ADR 0034's
    decision-8 note. Counts: 41 → 45 registered, the relay-accepted set
    still 36, the proto comment's twelve → sixteen. (Later counts: the dated
    note of 2026-12-23 under P6-16.)
  - **Why** (the review, S0 and the review session concurred). Reasons are
    one-way and this is the moment before the first row. The locked
    mapping wrote two false rows: EOF → `approval_timeout` (the timeout never
    elapsed; the `approval_wait_ms` < timeout tell is an inference, not a
    record) and shutdown → `approval_failed` (the factor was healthy; its
    gloss would send the operator to re-enroll). Moving EOF off
    `approval_timeout` later would change that string's meaning across
    versions.
  - **Rejected:** the locked three (above); a fifth reason splitting the
    seat's shutdown (`approval_interrupted`) from the caller's EOF — a rare,
    operator-caused event whose actor the close row already records.
- **O2 — reading the held axis rung. RULED 2026-09-29: the default** (the
  pass reports what it judged; the operator weighed a hostile agent
  spamming — a probe or a check-on-need would add `capability.denied` rows
  per request, the kind an operator alerts on, and a second
  `capability_denied` site the invariant forbids). `check()` returns a bare pass
  (`capabilities/src/engine.rs:84-89`; its fields are `pub(crate)`,
  `pass.rs:47-51`); probing with `prompt` would write a `capability.denied`
  row per request from every `deny` sandbox. Default (the review concurs):
  `CapabilityCheckPass` reports the held grant (or just the axis) — the
  constructor stays private, so the invariant holds; one engine call, no probe
  rows, and the rung is the one the engine judged. Alternative: the existing
  `get()` after the check (`engine.rs:92`), a second read with a gap between.
- **O3 — guest-chosen strings on the sheet. RULED 2026-09-29: (b), one
  rendering rule for EVERY string on the sheet** (P6-24; decision 8, dated),
  after the review session found the recipe name and label checked only for
  being non-empty. Under `any_user` the user name is the guest's. SSHSIG
  namespaces are already binding-pinned (`grants/src/verify.rs:317-320`);
  there is no unpinned-namespace permission in this format. The superseded
  default let binding-pinned values render as-is. The ruling replaces that
  exception: EVERY string passes P6-24's rule, pinned or not. Its patterns
  remain hypotheses for 6.4c; no earlier example fixes them. A guest-chosen
  user is marked as such (`as "git" (any user permitted)`) or replaced with
  the fixed placeholder. Never showing it was rejected because it loses
  the account context a `.mesh` sign needs.
- **O4 — 6.4a in wave 2. RULED 2026-09-29: wave 2** (the recommendation). It
  needs no helper; the review recommends running it beside 6.1–6.3 (the
  only shared site is the reason sets with 6.2). Since planning it also
  carries O1's fourth reason, O2's accessor and H2's field — still no
  helper. Revisit when wave 2 opens only if four concurrent sessions prove
  too many.
- **O5 — the "would have asked" row at `audit`. RULED 2026-09-29: the
  default**, plus one clarification the hostile-agent lens asked for: H1's
  line and H2's backoff apply only where a sheet can appear (P6-23). At
  `audit` a compromised agent can spin through an allowance, but `audit`
  already lets every sign through; the drained budget is the least of what
  that posture gives away. The existing advisory path
  spends counted budgets at `audit` (`signing.rs:283-297` evaluates, then
  `verify_with_spend`). Default (the review concurs): a would-be ask spends
  one use exactly as an ask would — the budget means the same at every
  posture — and, for a finite allowance, records `grant.allowed {
  advisory: true, counted: true, human_in_loop: true }` (an unlimited
  allowance has `counted: false`, as decision 3 specifies), with the factor
  fields and `approval_wait_ms` absent (no wait occurred — review N10)
  (the explicit marker is review F7); an exhausted allowance records the
  advisory `budget_exhausted` and the sign proceeds. A runbook line (P6-14
  writes it): an `audit` soak drains allowances at the harness's unprompted
  rate, so a flagship allowance is minted after the flip to `on` (mac-dev
  already is) or reissued before it.
- **O6 — how "blocked" reaches the agent at all. RULED 2026-09-29: (a),
  with a comment that is true for the sandbox** (review F2).
  At `on`, the local door lists only standing-covered keys today
  (`agent.rs:282-291`), and the broker refuses an uncovered key as
  `key_not_covered` before any verdict. At `off` and `audit`, its advisory
  filter instead lists all plain upstream keys (`identities.rs:193-228`).
  Under enforcement, a withheld human-in-loop key produces NO refusal, no
  row and no notice: the agent sees only `Permission denied (publickey)`,
  and flagship arm 8 could not show what it claims.
  - **Default (a), carried in P6-7, P6-22 and arm 8:** list every key a
    human-in-loop record covers, askable or not, AFTER the standing-covered
    keys and with the pointer comment; split the two coverage reads (the
    tenant's shape) so a sign for an unaskable key is REFUSED
    `prompt_unavailable` with the notice written. Cost: a stock client tries
    one dead key per connection and moves on, and the local door departs from
    the phase-3/4 withhold rule.
  - **(b):** keep withholding, and write the notice at IDENTITIES time when a
    human-in-loop key is withheld — the notice's rule grows from "the latest
    refusal" to "the latest refusal or withholding", the ssh line carries no
    pointer, and arm 8 reads `identities_withheld` plus the notice.
  - Either way, P6-22 states the two-read split.
  - **The ruling.** (a), refined (its wording and order refined again by
    the Codex round's Q06 and Q13 — decision 6, P6-7, P6-22): the comment
    on a listed human-in-loop key at `on` is a KEY-level claim — "some
    uses may need human approval" where it can ask, "some uses may not be
    available
    to this sandbox" where it cannot. At `off` and `audit`, comments stay
    plain. An agent reading `ssh-add -l` sees that hint (P6-7); the specific
    refusal is in the notice. Why (a):
    the pointer rides the key's comment, which OpenSSH prints only for a
    listed key, and a notice file alone was rejected at decision 6 (agents
    do not look); a refusal fires only when the server accepted the key and
    the client asked to sign with it, so it is never noise; and (b)'s
    notice would fire on every connection, including ones a standing key
    served. The costs, stated: a sandbox that cannot ask sees the PUBLIC
    keys of human-in-loop keys (a small inventory disclosure; a recipe for
    a hostile payload declares no agent brokering and sees nothing), and a
    request needing approval where this sandbox cannot ask writes a
    `prompt_unavailable` pair where `key_not_covered` wrote one row (the
    general rate is `future/0169`).
    The mesh tenant keeps withholding (P6-19).

*Raised by 6.0 (2026-09-29, measured) and RULED by the operator the same
day — before 6.1 writes them, since config keys and row fields are
append-only once shipped:*

- **O7 — `steal_focus` has nothing to switch off. RULED 2026-09-29: drop
  the key and its row field; the prompt is as noisy as each platform
  allows.**
  - **The measurement.** The sheet (`coreautha`) took focus on every ask,
    whether or not the helper activated itself first (G1), and the spike
    found no LocalAuthentication option to present it without focus.
  - **The operator's reasoning.** Make the prompt "as noisy as possible" by
    default on each platform: a pop-under prompt is wanted in almost no
    case (perhaps Focus/Do Not Disturb, or a full-screen video), and a
    per-platform quieter mode, if one is ever needed, is an additive key.
    A key that changes nothing would be a false control.
  - **Checked against it.** The sheet is a system prompt, not a
    notification, so Focus modes do not hide it. On a shared screen it
    shows only operator-side names (O3), no secret. Without the key the
    helper needs no AppKit.
  - **The one cost, not documented (the operator's call):** keys typed for
    another app go to the sheet. Return does nothing, so no keystroke can
    approve, but Escape declines and spends the ask's use. An operator who
    presses it sees the sheet close; one not paying attention is the
    agent's to reach some other way.
  - **Rejected:** keeping the key as a documented, reserved no-op.
- **O8 — the 120 s option meets the server's own limit. RULED 2026-09-29:
  the set becomes {15, 30, 60, 90}.**
  - **The measurement.** GitHub and both sshds hold a pending `userauth`
    sign until about 120 s after CONNECT (G6), and the sign is asked for
    about 0.5 s after connect. So at 120 s, a touch in the timeout's last
    half-second could lose the login: the row says `grant.allowed` (a
    human approved), and delivery fails at a closed server, which Q03
    already classes as delivery, not the verdict. `sshsig` has no server.
  - **The ruling's evidence.** A sign held 90 s and then forwarded logged in
    to GitHub and to odin (G6), so the top value is measured to survive a
    `userauth` login.
  - **Rejected:** keeping {15, 30, 60, 120} with a P6-14 caveat; dropping
    to {15, 30, 60}.

## Codex review focus

For the operator's Codex rounds after the Fable review, in priority order:

1. **Count-asks ordering and cancellation.** Classify → the sandbox's line
   → permit → withdrawal/deadline check → fresh classification → readiness
   → deadline check → fresh spend → sheet → answer + full post-answer check
   → row; standing signs never queue;
   one sandbox holds at most one place in the daemon-wide line (H1), and a
   sandbox's streak counts asks that held the permit and ended without an
   approval, including pre-readiness failures (H2, Q10), except that a fresh
   standing allow neither advances nor resets it (R2-Q04), and backs off only
   that sandbox; a queued timeout, a withdrawal before the spend, a
   deadline expired before the spend and a fault before readiness spend
   nothing; deadline expiry or
   withdrawal during a successful finite spend keeps that use counted even
   without a sheet. Unlimited asks consume no counted budget. Before the
   helper's answer, cancellation, EOF or shutdown dismisses the sheet and
   writes `approval_withdrawn` with decision 3's spend accounting (O1),
   unless an erring or exhausted spend keeps its own reason (R2-Q03).
   After the answer, Q03/Q04 decide the row; a later EOF affects delivery
   only. An approval-path `ledger_unavailable` leaves `counted` absent
   (Q01).
2. **The tenant, unchanged** (decision 2; P6-19).
3. **The candidate order** (standing first; a standing grant always wins).
4. **Fail-closed semantics** across a password, a bare touch, the Watch and
   the phone: only a user-verified factor satisfies `human_in_loop`; a weaker
   factor needs a loosening field; a tightening needs a new profile.
5. **The axis default everywhere** — absent = `deny`, old decoders included —
   and the in-place tag-28 message against the tag-6 precedent.
6. **Posture:** `audit` never shows a sheet (O5).
7. **The notice file:** write safety (the container's RO bind; the VM tiers'
   PID-1 writer with `O_EXCL | O_NOFOLLOW`), tag 18 not a tag-17 field, the
   content rule for an LLM reader, per-sandbox isolation.
8. **The helper boundary:** the protocol, its version line, the nonce; the
   forwarded frame is the approved frame (P6-2).
9. **The reissue pairing rule** (equal record payloads except id, window
   and budget, including equal `human_in_loop`; the composer's refusals).
10. **The phone's copy ↔ the verifier** (every claim in the copy is enforced).
11. **The reason appends:** every scrape set; kinds stay 60; local-only at the
    relay gate (the accepted set stays 36); `counted` on `grant.denied`.
12. **The config:** its enumeration, the startup refusal, the rollback line.
13. **No string on the sheet skips the one rendering rule** (O3): no raw
    guest byte, and no recipe name or label that could imitate the sheet.
14. **The held-rung read:** one check, no probe (O2).
15. **The listing** (O6, Q06, Q13): three tiers — standing only, mixed,
    allowance only — with a key-level comment true for the sandbox, at `on`
    only; an unaskable key refused
    `prompt_unavailable` through the two coverage reads, never
    `key_not_covered`; the tenant still withholds.
16. **A hostile sandbox** (H1–H3): one place per sandbox in the daemon-wide
    line; the backoff waits and never delays another sandbox; no path lets
    one sandbox's behaviour spend, block or back off another's asks beyond
    the shared allowance `future/0168` records.

## Risks

- **The sheet cannot be shown from a background LaunchAgent, or the blob binds
  to code identity.** Then the helper design fails. 6.0 finds out before any
  build (G1, G2), and the no-go path (objc2 in-process) goes to the operator
  as an `unsafe`-rule amendment. *Retired 2026-09-29 (6.0 GO):* the sheet
  appears from the LaunchAgent's helper, and the blob binds to the Mac,
  not to code. What replaces it is smaller: the sheet names the helper's
  FILE and the domain-state hash follows its identifier, so a channel that
  renames or re-identifies the helper shows the operator a misleading name
  or fails readiness (P6-6 pins both).
- **OpenSSH does not echo the comment in some guest.** The pointer then falls
  back to the notice file alone (G7 measures). *Measured 2026-09-29 (G7):*
  both guests echo it for `userauth`; NO client echoes it for `ssh-keygen -Y
  sign`, so commit signing always falls back to the notice file.
- **An unlimited allowance has no COUNT bound** (review F4). Since Q02 its
  unanswered asks back off like a finite allowance's (H2: 10 sheets in the
  first hour when each lasts the full 30 s timeout, then about 7 an hour;
  faster exits follow decision 5's separate calculation), until the axis
  goes to `deny`, the record is omitted, or the 90-day class ceiling ends it; the
  phone's copy and the operator docs say so.
- **Hosts drop a held sign before the timeout.** If GitHub drops at 20 s, a
  30 s default turns most unanswered pushes into `approval_withdrawn` rows
  (O1, ruled; G6 measures). *Measured 2026-09-29 (G6):* GitHub and both
  sshds hold until about 120 s after connect, so at every option the
  timeout fires first: O8 set the top value to 90 s, where a 90 s hold then
  logged in to GitHub and odin alike.
- **A compromised `prompt` sandbox drains a shared allowance** (review H2).
  Every `prompt` sandbox on a seat spends the same allowances, and each ask
  spends. For repeated full-timeout sheets at 30 s, the per-sandbox backoff
  slows the drain from ~120 uses an hour to 10 in the first hour and about
  7 an hour after; faster failures may raise no sheet or spend no use.
  It does not isolate one sandbox's allowance from another's
  (`future/0168`). The
  operator's remedies: destroy the sandbox, or revoke its agent-brokering
  capability (tag 28).
  *Residual, recorded 2026-09-30 (the code-complete security review's S7,
  minor, confirmed; the operator's disposition: a documented residual, no
  behaviour change):* the two remedies do not act at the same moment. A
  tag-28 revocation reaches the sandbox's NEXT request (the per-request
  check, phase-3's rule), not an ask already past its check: that ask can
  still take the permit, spend one use and raise one sheet — naming the
  sandbox just cut off — within one approval timeout of the revocation
  (at most 90 s), and a touch on that sheet still signs. The backoff makes
  it about one such ask per sandbox. Destroying the sandbox withdraws its
  asks at once (the drop guard), though a use already spent stays spent.
  O2 forbids a second engine check of the capability; a non-auditing
  validity read before the spend would be a separate operator ruling.
  *Amended 2026-09-30 (the gortyn/6 security Codex review, SC-Q03):*
  as built, initial enrollment and classification precede enqueue and its
  deadline. A stalled enrollment read can resume more than 90 s after
  revocation and only then start the approval timeout. Thus the preceding
  revocation-to-sheet bound does not hold: the deadline is at most 90 s
  after enqueue, with no finite bound established before enqueue. Backoff
  delays unanswered asks, but does not limit already-checked requests to
  one per sandbox; an approval resets it. Destruction signals withdrawal,
  which an in-flight uncancellable spend observes after retaining the
  spend's own result. The operator approved correcting the documentation
  only. Behaviour is unchanged; no splice is required.
- **A sheet held up to 90 s meets shutdown and vanished callers** (*was 120
  s, until O8*). EOF and
  shutdown dismiss it and still write the spent ask's row (P6-21; Codex focus
  1).
- **Guest-image friction.** The AVF prebuilt gate; hosted macOS CI's EMPTY AVF
  image; Firecracker's rootdisk on frigg (an operator step; *moot since
  `1f8d9f52`, 2026-10-05: CI builds the Firecracker guest per commit*). 6.2
  runs in wave 2, with the most slack before the verdict lands.
- **Scope, measured.** About twice phase-5 and ~11 sessions, against the
  kickoff's 4–6: the operator added the notice file with VM delivery, the
  axis, the composer sugar, the phone pairing, the config and the cue. The
  demo path is 6.0 → 6.1 → 6.4a → 6.4b → 6.4c + 6.3's phone copy → 6.5;
  6.3's
  composer and pairing trail first if a partner date forces it.
- **Concurrency.** Three or four worktree sessions in wave 2; the shared sites
  (the reason sets, `agent.rs`'s refusal hook, `AgentConnectionSink::open`)
  merge in the parallel-batch protocol's order.
- **A regression leaks prompt-marked coverage into the tenant.** P6-19's pins
  and Codex focus 2.
- **Rollback refuses to start.** A written `[approval]` key and
  `deny_unknown_fields` (a runbook line).
- **The certs.** The certs lapse 2026-10-28 (owed 2026-10-21) whatever this
  phase does; 6.5's ceremony carries the re-mint only if it lands in time.

## Deferred (named)

- **The forwarded sign to a mac-dev-held key** (decision 2's option A): three
  phase-4 amendments — d1(a), d12, and `retains_key`, whose standing-only
  answer would close the approved connection.
- **The per-recipe `auto` axis value**, with egress elevation.
- **Direction-gated security config** — loosening needs the phone,
  tightening does not ([`future/0167`](../../future/0167-security-config-changes-are-not-direction-gated.md)).
- **The full live channel**: phone approvals and notifications, YubiKey-held
  factor keys, fleet scope (PIN + touch), mint-on-demand (ADR 0029 decision
  6), and the bounded-egress revision
  (`.claude/kickoff-gortyn-live-factor-channel.md`).
- **Weaker factors** (a password opt-in, the Watch): only with decision 3's
  appended loosening field.
- **Allowances scoped finer than the seat** (`future/0168`, review H2): a
  recipe-declared scope on which keys or allowances a sandbox may ask with,
  or ADR 0031's finer principal. A restricting field appended to tag 28's
  message later would be ignored by a rolled-back `0.29.0` daemon (fail-open),
  so it takes a new capability tag, the tag-6 precedent.
- **Per-sandbox backpressure on audit volume** (`future/0169`, review H3):
  every sandbox-facing door (agent, egress, inference) writes rows at the
  rate the sandbox chooses. This phase bounds the SHEETS and the spends
  (H1, H2, Q10), not the rows: an ask that ends while queued writes its row
  at once (Q10 corrected the earlier claim). Closing it touches every door.
- **The spent-count read** (`future/0119`, widened once with amounts).
- **A reviewing ssh door** (`future/0170`, the Codex round's Q14): proxd
  terminates a sandbox's ssh and shows the command before it runs. A
  force-review recipe covers commands using the operator's authority and
  closes direct egress routes to the relevant remote-execution ports
  (R2-Q10); until then, one key with one forced command, whose guarantees
  0170 lists.
- **A recipe that sets up one touch per push** (`future/0171`, Q14).
- **`future/0131`'s membership items** (`not_after`, the relay line, petname
  truncation, raw seconds).
- **The REISSUED pairing rule in the Rust core** (`future/0203`, the 6.3
  Codex round's CX-D1, ruled 2026-10-05): shared pairing vectors first after
  this phase, with the iOS lane; the pairing and partition decision in
  `proxenos-grants` before any second-language client writes pairing code;
  each grant's format version and original payload stored before a format
  other than v1 enters pairing, a trigger the
  `every_grant_profile_is_v1_until_pairing_stores_provenance` tripwire
  enforces.
- **An iOS and spike test lane** (`future/0204`): CI ran neither the phone's
  XCTest suites nor `spikes/iroh-mesh`'s tests, so 6.3's iOS pins ran by
  hand on the simulator. The phone half is resolved since 2026-10-08
  (ci.yml's `ios` lane, PR #545); the spike's tests still do not run in CI.

The honest close line to carry: Touch ID live-proven on AVF (mac-dev); the
container and Firecracker notice gate-proven; Linux and Windows seats have no
factor: Linux's local door answers a legible `prompt_unavailable` at `on`;
Windows has no agent door, so only its no-factor verifier behavior is pinned.

## Size and sessions

**Size** — re-derived from the locked items and calibrated against
phase-5's MEASURED diff (a hypothesis until built).

Phase-5 as merged (`7f86d69b`, first parent `55f09b65`), against its own PRD's
estimate:

| Measure | Actual | Estimate | Ratio |
|---|---|---|---|
| `crates/` production | +1,836 / −243 | ~620–1,080 | 2.2× the midpoint |
| `crates/` test | +5,852 / −187 | ~1,400–2,240 | 3.2× |
| Docs prose | ~1,896 (806 the PRD's own amendments) | ~250–450 | ~4–7× |
| `tools/` | +1,068 | ~150–300 | 3.6–7.1× |

Also: 44 non-merge commits (22 code, 22 docs); review fixes ≈ 13 % of
production; ~26 h on the branch, ~5 days from decision to close.

Phase-6, bottom-up from precedent commits (Rust, before the over-run):

| Milestone | Production | Test | Precedent |
|---|---|---|---|
| 6.0 | — (Swift ~150–300, `spikes/`; *as built 2026-09-29:* Swift 697, node + shell 741 — the instruments are code too) | — | — |
| 6.1 | ~300–520 | ~450–800 | `d91f20b2` (+252 / +348) |
| 6.2 | ~200–350 | ~400–700 | `e087bf15`, `50e91841` |
| 6.3 | ~50–100 | ~100–200 | — |
| 6.4a + 6.4b + 6.4c | ~580–1,000 | ~1,300–2,200 | `f864cf8e`, `90b6833d`, `c1293232`, P4-34, `557d2704` |
| Review fixes | ~200–350 | ~400–700 | #414 (≈ 13 %) |
| **Total** | **~1,330–2,300** | **~2,550–4,400** | |

**The figure this PRD carries:** Rust **~2,300–3,500 production and
~7,000–10,000 test** (phase-5's over-run applied; tests at the measured ~3:1
ratio), plus Swift ~430–810 (spike, helper, phone), scripts and CI ~150–300,
Svelte ~20–50, and tools ~600–1,000 (the M6.5 validator; `tools/gortyn-m54` is
995). **About twice phase-5**, and ~11 build sessions against the kickoff's
4–6.

**Sessions** (the operator's fast-track ruling, 2026-09-29; ‖ = concurrent;
every kickoff drafted at planning with HANDOFF SLOTS; the models are
suggestions):

| Wave | Session | Scope | Model | Why the cut |
|---|---|---|---|---|
| 1 | Review `.claude/kickoff-gortyn-6-review.md` | The Fable design review of this PRD → the operator's rulings → the operator's Codex rounds until CLEAR | Fable; Codex (operator) | Before any build code, beside the spike |
| 1 | 6.0 `.claude/kickoff-gortyn-6.0.md` | The spike, landed by sub-PR into `gortyn/phase-6` (already cut, its DRAFT PR open); rolls into 6.1's helper on a go | Opus, operator present for touches | The platform decides the architecture |
| 2 | 6.1 `.claude/kickoff-gortyn-6.1.md` | The factor, inert (split point: helper + CI / runner + enrollment) | Opus | Needs 6.0's go |
| 2 | 6.2 `.claude/kickoff-gortyn-6.2.md` | Legibility (split point: container + tag 18 / the VM image rebuilds) | Opus | Needs G7; the most calendar slack |
| 2 | 6.3 `.claude/kickoff-gortyn-6.3.md` | Surfaces; the operator re-voices the copy | Opus, operator | Disjoint from the Rust core |
| 2 | 6.4a `.claude/kickoff-gortyn-6.4a.md` | The verdict vocabulary, inert (O4, ruled: wave 2) | Opus | Needs no helper |
| 3 | 6.4b `.claude/kickoff-gortyn-6.4b.md` | The ask's lifecycle, dark (split 2026-09-29) | Opus, high effort | Needs 6.1 + 6.4a |
| 3 | 6.4c `.claude/kickoff-gortyn-6.4c.md` | The door goes live | Opus, high effort | Needs 6.4b + 6.2 |
| 4 | Security review `.claude/kickoff-gortyn-6-security-review.md` | The code-complete review (the ship gate for 6.4b + 6.4c), then fix commits | Fable (review), Opus (fixes) | Before any fleet work |
| 5 | 6.5 `.claude/kickoff-gortyn-6.5.md` | The ceremony → the flagship → the close, in one sitting | Opus, operator + phone | Push → green → collect → record |

~11 sessions in 5 waves ≈ 3–4 days if the waves hold. *(Amended
2026-09-29: the operator split 6.4b into 6.4b, the ask's lifecycle landed
dark against the fake helper, and 6.4c, the door going live; the Codex
rounds had roughly doubled 6.4b's ordering surface. The code estimate is
unchanged; the split buys a checkpoint.)*

## Terminal artifacts

- **6.0:** `M6.0.jsonl` + transcripts; this PRD's measured amendments; the
  go/no-go.
- **6.1:** `proxenos-approval`; the request encoding and verify; the enrollment
  read; the factor-kind set; the `[approval]` keys; the three-channel shipping;
  `M6.1.jsonl`.
- **6.2:** the pointer; the notice and its glosses; tag 18; the hardened
  writer; the rebuilt guest images and their baselines; `M6.2.jsonl`.
- **6.3:** the ruled `GrantDiff.swift` edit and the tripwire; the composer's
  `allowance` subcommands; the app cue; the operator docs; `M6.3.jsonl`.
- **6.4a / 6.4b / 6.4c:** the SelfSeat entry; the reasons and the local-only
  set; the
  audit appends; the axis and the recipe field; the orchestration; the sheet;
  `M6.4.jsonl`; the security review record.
- **6.5:**
  - `M6-fleet-ops.md` + `transcripts/M6-ops-*`;
  - `M6.5.jsonl` + `M6.5-real-fleet.md`;
  - the invariants delta, the rules headline, ADR 0034 → Accepted;
  - the notes in `future/0096`, `0119`, `0131`, `0153`;
  - the close texts; `0.29.0`.

## Review

### Fable design review, round 1 — 2026-09-29 (read-only, against the uncommitted planning text at `7f86d69b`)

**Verdict: FINDINGS** — no blocker; 5 major, 9 minor, 6 nit. The load-bearing
code claims were checked and found TRUE (among them: the 41 registered agent
reasons and the relay gate's 36; `GrantDeniedPayload` without `counted`; tag
17's one-shot plan and its empty-file rule; recipe field 27 free; the tag-6
precedent; the detached verdict task; the unbounded shutdown wait; the phone's
`.userPresence` root; `SIGNING_FILES` = 9). The tracker lint passed on the
amended ADRs. Findings and dispositions:

1. **F1, major** — a use was spent before anyone knew a sheet could be shown
   (a locked session or a missing helper would drain an allowance with no
   sheet). → Decision 5's readiness step; P6-1's two-phase protocol; the flow;
   P6-20. A correction within decision 5's intent — the operator should know.
2. **F2, major** — "listed iff askable" left axis `deny` with no refusal at
   all, so "blocked, and it says so" and arm 8 could not happen. → **O6, for
   the operator's ruling**; default (a) carried in P6-7, P6-22 and arm 8, with
   the two-read split either way.
3. **F3, major** — "a user-verified factor at the enforcing seat" read as
   excluding the phone. → "whose approval scope covers the enforcing seat" in
   decision 3, the phone copy, §Additivity, and both ADRs; ADR 0034's "at
   least PIN + touch" softened.
4. **F4, major** — `--unlimited` removes the nag bound unstated. → Decision
   11, the authoring table, the phone's claim ("asks are not capped"), Risks.
5. **F5, major** — P6-1 and the flow mapped the deadline to different
   reasons. → P6-1: silence past the approval deadline is `approval_timeout`.
6. **F6, minor** — the deadline elapsing during the spend. → Decision 5 and
   the flow: the one spent-without-sheet case, `counted = true`.
7. **F7, minor** — the `audit` row said "would have asked" only by absence. →
   An explicit `optional bool human_in_loop` on both payloads (decision 3,
   P6-17, O5).
8. **F8, minor** — the `M6.0` evidence exception broke the template's
   "not optional" rule. → Dropped.
9. **F9, minor** — the demo video and the helper's stderr were missing from
   the inventory. → Two rows; P6-1 (nothing on stderr).
10. **F10, minor** — a dropped tag-18 frame leaves a stale notice. → P6-10,
    the content rule, arm 8's read.
11. **F11, minor** — the enrollment was singular. → A directory from day one;
    the entry takes the set (P6-3, §Additivity).
12. **F12, minor** — `[approval]` on a non-Mac seat. → P6-5: validated on
    every platform, inert without a factor.
13. **F13, minor** — the pointer missed a key with both kinds of coverage. →
    P6-7.
14. **F14, minor** — "the approval flag" was undefined. → Structural: the
    empty factor set (P6-15, the milestone table).
15. **F15, nit** — `UnitGrant` is shared by eleven live variants and tag 6. →
    Decision 7.
16. **F16, nit** — "18 production match sites" → about 17 `match`
    statements, 35 arms. → Decision 5.
17. **F17, nit** — anchors (`relayed_reason` at `forward.rs:193-233`; full
    paths for `control_channel.rs` and `GrantsPane.svelte`). → Fixed.
18. **F18, nit** — `future/0131` calls the pair RENEWED. → Decision 11 and
    P6-27 record the rename.
19. **F19, nit** — the notice's key fingerprint hashes a guest-named blob. →
    The content rule's wording.
20. **F20, nit** — `approval_steal_focus` is a Mac-sheet setting. → Optional,
    absent without a sheet.

S0's own addition while applying F2: the identities answer orders
standing-covered keys BEFORE human-in-loop ones, so a stock client never
raises a sheet where a standing key would have served (the flow's step 1,
P6-22). And §Additivity now states that a later fleet-scope phase must
re-present peer-requester human-in-loop records (they widen at that upgrade).

The review's recommendations on O1–O5 are recorded under each item.

### Fable design review, round 2 — 2026-09-29 (read-only; the round-1 fixes, the kickoffs, the commit drafts)

**Verdict: FINDINGS** — no blocker; 2 major, 8 minor, 3 nit. Every round-1
fix was verified where it was applied; the leftovers were places the sweep
missed. All corrections, no ruling:

1. **G1, major** — "a CI-built bundle" on the integration branch had no
   lane: `ci.yml`'s bundle job runs on `main` only, and the lane phase-5
   fielded mac-dev from is `.github/workflows/branch-bundles.yml` (dispatched,
   installed with `selfhost update --from run:<id> --accept-unattested`),
   which neither ships the helper nor is named. → P6-6 and the Build + ship
   row name it, and selfhost's bundle install (extract, stamp, sign the
   helper); kickoffs 6.1 and 6.5.
2. **G2, major** — the security-review kickoff's coverage lens asserted the
   opposite of P6-22's default, and its ordering lens predated readiness. →
   Both lenses rewritten.
3. **G3, minor** — P6-3 still said a factor-less door "never lists" a
   human-in-loop key. → Per O6.
4. **G4, minor** — F3's wording was missing in decision 9's ADR 0029 summary
   and §Approval surface. → Fixed.
5. **G5, minor** — the invariants delta and step 4 predated F1/F6. → The
   delta is exact (spent after readiness, before the sheet; three unspent
   cases); step 4 checks the deadline twice.
6. **G6, minor** — kickoff 6.0 lacked the evidence-order rule F8 restored,
   and G3 did not classify faults as detectable before readiness. → Both, in
   the PRD and the kickoff.
7. **G7, minor** — the review kickoff lagged (O1–O6; its owed slots; the
   Counts trap's O1 sweep). → Fixed.
8. **G8, minor** — pre-fix vocabulary in two kickoffs ("eight steps"; "the
   approval flag"). → Fixed.
9. **G9, minor** — three handoff slots had a consumer but no producer. → 6.1
   owes 6.5 (the bundle lane, enrollment) and 6.3 (P6-4's path); 6.2 owes
   6.5 (the AVF image).
10. **G10, minor** — the two runbook lines had no home. → P6-14 writes them
    into `phase-1-grant-arming-runbook.md` beside the posture steps.
11. **G11, nit** — counts and a path that O1 and F11 moved. → Fixed.
12. **G12, nit** — the first commit subject said a bare "phase 6"; the second
    omitted the ADRs' header lines. → Both drafts corrected.
13. **G13, nit** — "mac-dev (= thor)" conflates the dev seat with the stopped
    "mac on thor" seat. → "the dev seat on the thor host".

### Fable design review, round 3 — 2026-09-29 (read-only; the round-2 fixes and a final end-to-end read)

**Verdict: CLEAR.** Every round-2 fix verified, none introducing a
contradiction; read end to end as the 6.4b session would, every obligation is
stated once and every one maps to a numbered item or a kickoff slot
(decision 5 ↔ the flow ↔ P6-15/P6-20/P6-21 ↔ Codex focus 1 ↔ the invariants
delta ↔ ADR 0034 decision 4 agree on readiness, the two deadline checks and
the one spent-without-sheet case). Eleven nits (N1–N11), all folded: the 6.4b
kickoff's slots for the re-voiced sheet string and O6; the enrollment
directory in the data inventory; decision 4's two-phase `sign` and its
bundle lanes; "keys only standing records cover" in decision 6;
`approval_timeout`'s unspent cases in decision 3; the two runbook lines'
sections (§3 and §5); the branch-bundles lane in the evidence table, the 6.5
slot and the recon; `approval_wait_ms` absent on the would-have-asked row.

**What stays open for the operator** (wave 1): O1 (a fourth reason,
`approval_withdrawn` — recommended) and O6 (list or withhold an unaskable
human-in-loop key — default (a), list and refuse); F1's readiness step, a
refinement within decision 5's intent, to note; and the Codex rounds.

### The operator's rulings — 2026-09-29 (wave 1, the review session)

Each put in prose first — pros, cons, one-way doors, regret — then ruled one
at a time. F1's readiness step was put to the operator as a refinement within
decision 5's intent.

1. **O1 — RULED: a fourth local-only reason, `approval_withdrawn`, plus the
   queued-withdrawal clause** (the recommendation). The review session's walk
   found the clause: P6-21 pinned "cancel before the permit" but nothing
   named that row. Where it landed: §Open O1.
2. **The helper's name — RULED: `proxenos-approval`** (raised by the operator:
   "approve is more clear than assent"; the review session recommended the
   noun over the verb). Where it landed: decisions 4 and 11 (dated), and
   every mention.
3. **H1 — RULED: a line per sandbox, round-robin across sandboxes** (the
   recommendation). Found by the review session under a lens the operator
   raised: a hostile or compromised agent — Proxenos may be used to run
   hostile payloads or test more capable models. One compromised `prompt`
   sandbox could hold ~32 places in the one daemon-wide line for free and
   starve every other sandbox. Where it landed: decision 5 (dated), the
   flow's step 3, P6-20, the invariants delta, Codex focus 1.
4. **H2 — RULED: accept and document the shared-allowance drain, plus a
   per-sandbox exponential backoff** (the operator asked whether backoff on
   continual denials was a simple mitigation; the review session shaped it
   to WAIT, not refuse). The defaults — base the timeout, doubling, cap 16 ×
   the timeout — are internal constants; the `approval_backoff_secs` field
   is the one-way part. Where it landed: decision 5 (dated), decision 3's
   field list, the flow's step 3, P6-14, P6-17, P6-20, the invariants delta,
   Codex focus 1, the Risks, the data inventory, §Deferred, `future/0168`.
5. **H3 — RULED: file a hardening future** (`future/0169`, the
   recommendation): a sandbox controls the rate of its own audit rows at
   every door it faces; this phase's approval path is bounded by H1 and H2.
   Not pulled in: a rate limit on one door of three needs a measured rate
   and touches every request. Where it landed: §Deferred, `future/0169`.
6. **O2 — RULED: the default** (the pass reports what the engine judged),
   after the hostile-agent lens: a per-request probe, or a check only when
   an ask needs approval, adds `capability.denied` rows at the rate a
   spamming sandbox chooses and a second `capability_denied` site the
   invariant forbids. Where it landed: §Open O2.
7. **O3 — RULED: (b), one rendering rule for every string on the sheet**,
   whatever its source. The review session found the recipe name (and the
   `recipe:<name>` label) checked only for being non-empty
   (`recipes/src/launch.rs:272`); an agent holding recipe registration
   could make one imitate the sheet or a trusted name. Rejected: the
   guest-chosen strings only; never showing a guest-chosen value (it drops
   the account a `.mesh` sign names). Where it landed: decision 8 (dated),
   the drafted texts, P6-24, the approval surface, Codex focus 13.
8. **O4 — RULED: 6.4a runs in wave 2** (the recommendation), beside
   6.1–6.3; it shortens the path to 6.4b and changes no behaviour (inert).
   Where it landed: §Open O4, the sessions table.
9. **O5 — RULED: the default** — a would-be ask at `audit` spends one use
   exactly as an ask would, matching what counted standing records already
   do there (`signing.rs:281-297`); plus the clarification that H1 and H2
   apply only where a sheet can appear. Rejected: not spending at `audit`
   (human-in-loop records would be the one counted kind that does not, and
   `counted: false` would mean two things). Where it landed: §Open O5,
   P6-23.
10. **O6 — RULED: (a), list every human-in-loop key with a comment true
    for the sandbox** (the recommendation, refined by the review session:
    "not available to this sandbox" where it cannot ask). Rejected: (b),
    withholding with an identities-time notice (no pointer in the ssh line,
    and a notice on every connection). Where it landed: decision 6 (dated),
    P6-3, P6-7, P6-22, the drafted failure line, arm 8, the data inventory,
    §Open O6.

**A correction the hostile-agent lens found** (applied at the operator's
word, not a ruling): P6-8's coalescing now keys on the BYTE-identical line,
so `at=` is never more than a second stale.

### Codex round 1 — 2026-09-29 (GPT-6 Astra, against `1b442bf7`; the operator drove it)

**Verdict: BLOCK**, on thirteen questions. Codex's sandbox refused the git
index write, so its corrections landed as two commits made by the driving
session after checking every claim against the tree:
- approval correctness — the digest binds the flags, the phone's pairing
  (then REPLENISHED, now REISSUED) compares
  the whole record (`human_in_loop` is on the record), `counted` keeps its
  finite-spend meaning, and withdrawal is watched at every wait;
- plan alignment — the tree's actual counts, fields, postures and platforms,
  the invariants paragraphs the close must amend, and future/0167.

The driving session added Q14 (the ergonomics of an allowance for a coding
harness) and answered Q12 (it owns copying corrections and rulings into the
gitignored kickoffs).

**The operator's rulings:**
1. **Q01 — RULED: the recommendation.** The chain promises RECORDED spends,
   a lower bound; the ledger is the authority, and "since its install"
   becomes "for that grant id". A `ledger_unavailable` on the approval path
   carries `grant_id`, leaves `counted` absent ("no claim about a spend"),
   and advances H2's streak. Rejected: widening the ledger seam now, and a
   fail-closed audit append on this path (both new mechanism). Where it
   landed: decisions 3, 5 and 9 (dated), the flow's step 5, the authoring
   note, P6-17, P6-20, ADR 0034 decision 9.
2. **Q02 — RULED: (a), H2 counts every admitted ask that ends without an
   approval, whatever the budget.** An unlimited allowance never spends, so
   a streak keyed on `counted` would never back one off, and unlimited is
   the likely common choice (Q14). "Admitted" means past the spend step;
   the events and the queued-timeout exemption are unchanged, and `counted`
   keeps its meaning. The phone's "Unbounded — asks are not capped" stays
   true (it is about the count). Rejected: (b), finite only (the common
   setup would nag unthrottled). Where it landed: decisions 5 and 11
   (dated), the authoring table, Risks, P6-20, the drafted invariant text,
   Codex focus 1, ADR 0034 decision 4's note.
3. **The step-back — RULED: five changes** (raised by the operator: are the
   budgets over-built if unlimited is the common case, and can a sandbox get
   more asks without a phone ceremony?). The expected setup is unlimited
   for the seat, with lower limits for some sandboxes later.
   - Unlimited is the documented default; `--uses N` is a seat-wide cap.
     Both composer flags stay explicit.
   - The phone's pair card is **REISSUED** (was REPLENISHED): shorter, true
     for a window or a budget change, and general — standing records pair
     too, so periodic renewals render as one card each.
   - `allowance reissue <old-id> --id <new-id>` replaces `replenish`: the
     operator names the id, and the composer never invents one. That
     answers Q08 (no suffix grammar, 128-byte overflow or generated
     collision to specify); reusing an id is documented, since its ledger
     count outlives an omission.
   - `future/0168` records the target: per-sandbox quotas as a NEW
     capability tag that works across doors, attenuating the phone's
     ceiling, raised by the owner at the Mac with a touch and no phone.
   - P6-2's challenge carries an operation kind (`ssh-sign`), so a later
     door (speech, egress, a host action) signs its own kind under the same
     protocol.

   Raising or renewing a cap stays a phone ceremony in this phase (fine for
   the demo). Rejected: deferring the pair card entirely (standing renewals
   would keep their split cards); dropping finite budgets on human-in-loop
   records (the format already carries `use_count`, so the verifier needs
   the per-ask rule regardless). Where it landed: decisions 8 and 11
   (dated), the area and milestone tables, the allowance-authoring table,
   P6-2, P6-12, P6-13, P6-14, the P6-27 note, the data inventory, the
   approval surface, the disclosure list, O5, Codex focus 9;
   `future/0168`; the gortyn README.
4. **Q03 — RULED: (a), the helper's answer line is the point of no
   return.** Before it: withdrawal, then the deadline, then the answer (one
   biased `select!`). After it, the answer alone decides, and a later EOF
   affects only delivery. `grant.allowed` with `human_in_loop` permanently
   means "a human approved", consistent with how `grant.allowed` records a
   decision, not a delivery, today. Rejected: (b), final only on delivery
   (it would record a real approval as withdrawn). Where it landed:
   decision 3 (dated), the flow's step 7, P6-21.
5. **Q04 — RULED: (a), re-check twice, fail-closed.** Nothing from
   classification survives the wait: under the permit the entry runs
   afresh against the live set, spend last (a standing record that now
   covers wins with no sheet; lost coverage denies with the verifier's
   reason, unspent; a different allowance is the one spent). After the
   answer, one lock read (no await) re-checks the spent grant id; a lapse
   denies with the verifier's reason, `counted = true`, factor fields
   present, streak reset. The operator weighed the new row shape — a
   verifier reason carrying factor fields — and accepted it: it is
   unambiguous by construction (only an approval reaches that check), and
   naming it with a fifth local reason would cost a reason append and a
   relay-exclusion change for a rare path. Rejected: (b), re-check at the
   spend only (a sign up to one timeout after expiry). Where it landed:
   decision 5 (dated), the flow's steps 5 and 7, P6-15, P6-21.
6. **Q05 — RULED: (b), the capability is the gate, however issued.** The
   owner's raw create can supply a `prompt`-valued tag 28, so a sandbox
   with no recipe can ask. A recipe is the owner's convenient way to issue
   the capability, not a stronger authority, and the planned per-sandbox
   quotas are issued at the Mac too. The phone's claim becomes "asked only
   for sandboxes the owner allowed to ask"; the sheet shows "no recipe" for
   a raw sandbox and the STORED hash prefix for a recipe since removed or
   replaced. Rejected: (a), recipe-only prompting (the quota future would
   falsify the phone's claim; it can still be added later as daemon
   behaviour, with no wire change). Where it landed: decisions 7 and 8
   (dated), P6-24, the disclosure line.
7. **Q06 + Q13 — RULED: the recommendation, both.** The key comment is a
   claim about the KEY ("some uses need human approval" / "some uses are
   not available to this sandbox"), true for mixed coverage and for an
   operation nothing covers, and it is decorated only at `on`. An `audit`
   would-be ask is judged exactly as at `on`, axis and factor included,
   with only the sheet skipped. The standing-first GUARANTEE is per request
   (the verifier); the listing order is a preference, strengthened to three
   tiers (standing only, mixed, allowance only). Rejected: operation-
   specific comments (a comment cannot know the operation). Where it
   landed: decision 6 (dated), the drafted failure line, G7, P6-3, P6-7,
   P6-22, P6-23, the flow's step 1, arm 8, the data inventory, §Open O6,
   Codex focus 15.
8. **Q07 — RULED: (b), a latest-value slot.** The tag-18 `try_send` on the
   sandbox's shared 64-frame FIFO dropped the NEWEST notice when full and
   let queued notices hold exec and PTY slots, so "latest wins" and "never
   blocks exec" were not true. The notice now rides a per-sandbox
   `tokio::sync::watch` beside the FIFO, drained by one new arm in the
   owner task's existing `select!`: latest wins by construction, repeats
   collapse, no exec slot is taken, and F10's dropped-frame residual is
   gone. The door writes the notice BEFORE answering the refusal, and the
   flagship polls for an `at=` at or after the refusal, for a limit 6.2
   measures, since the agent socket and the control channel are unordered.
   Internal to the daemon; tag 18 unchanged. Rejected: (a), documenting
   best-effort delivery (the claims would stay untrue, and the flagship
   would tolerate false stale readings). Where it landed: the area table,
   the normative notice text (dated), the flow's step 9, P6-8's note,
   P6-10, the flagship's read rule.
9. **Q09 — RULED: (a), unique pairs only.** Records that differ only in
   id, window and budget can match more than one partner (two allowances
   for the same key and host, reissued together), and a cross pairing
   could render a changed budget as "unchanged". The phone pairs only
   unique one-to-one matches; every record in an ambiguous group renders
   unpaired, in full. It computes pairs from the signed records alone,
   never from the composer's mapping. Rejected: (b), deterministic pairing
   by id or window (compact, but it can show a comparison nobody intended).
   Where it landed: decision 11 (dated), P6-12.
10. **Q10 — RULED: (a), correct the premise, and "held the permit, no
    approval".** H3's deferral rested on H1/H2 bounding approval ROWS to
    about one per connection per timeout; they bound sheets and spends.
    Rows from asks that end while queued stay `future/0169`'s gap (the
    future and §Deferred corrected). H2's streak now counts every ask that
    held the permit and ended without an approval — a fault before
    readiness, an exhausted allowance, a ledger error, every admitted
    non-approval — which bounds the one loop this phase creates that
    starts a helper per ask. Queued timeouts and withdrawals still do not
    count. Rejected: (b), the premise only. Where it landed: decision 5
    (dated), P6-20, §Deferred, `future/0169`.
11. **Q11 — RULED: (a), qualify and measure.** "Well inside launchd's
    default ExitTimeOut" was unmeasured; the default is system-defined. The
    contract is now the drain (every ask's row before the store closes;
    worst case one spend plus one append), 6.4b measures it with an
    in-flight ask, and an explicit `ExitTimeOut` lands only if the number
    comes near the default. A SIGKILL first loses a row, never the ledger's
    fail-closed spend. Rejected: (b), setting `ExitTimeOut` now (an
    unmeasured number in install artifacts). Where it landed: the flow's
    step 8 (dated), P6-21.
12. **Q14 — RULED: (a), narrow the claim, document the setup, prove it,
    file the rest** (raised by the driving session from the operator's
    question whether the flow is ergonomic end to end). An allowance
    approves a signature at ssh login, before git says fetch or push, so an
    allowance for `git@github.com` raises a sheet on every fetch. The thesis
    and decision 7 now say so; P6-14 documents the two one-touch-per-push
    setups and the key-order trap; the flagship's arm 9 runs a harness
    session under one; 6.5 counts sheets per session with and without it.
    Filed: `future/0170` (a reviewing ssh door that proxd terminates:
    commands shown before they run, a force-review mode, classifier
    guidance, and the forced-command stopgap's guarantees) and
    `future/0171` (a recipe that writes the setup). Rejected: (b), claim
    and docs only (the demo would show a sheet per fetch); (c), building
    the recipe option now. Where it landed: the thesis and decision 7
    (dated), P6-14, P6-26, §Deferred, the related futures.

### Codex round 2 — 2026-09-29 (GPT-6 Astra, against `7858ea04`)

**Verdict: BLOCK**, on eleven questions (R2-Q01 to R2-Q11). Codex's twelve
confident corrections — every ruling carried to each place it touches, the
backoff arithmetic, the scoped claims in `future/0170` — landed as one
commit (`7c74c9be`) after the driving session checked each tree citation.

**The operator's rulings** (all as recommended):
1. **R2-Q01 to R2-Q04, how an ask runs under the permit.** Re-classify
   without spending BEFORE the helper starts; the post-answer check is the
   verifier's full non-spending check of the operation against the spent
   record; a spend's own result (an error, exhaustion) is recorded before a
   withdrawal or deadline noticed during it, so absent `counted` goes only
   with `ledger_unavailable`; Q10's streak rule covers coverage lost under
   the permit, and a fresh standing allow neither advances nor resets it.
   Where it landed: decision 5 (dated), the flow's steps 4, 5, 7 and 8,
   P6-15, P6-20, P6-21.
2. **R2-Q05 and R2-Q08, what the rows say.** `grant.denied` gains `optional
   bool approved`, true only on an approved-then-lapsed denial; factor
   fields mean only that the factor was engaged, since an exhausted or
   erring spend after readiness carries them with no approval. It replaces
   Q04's inference. The chain states recorded spends and makes no
   remaining-balance claim, and grant ids are never reused (a pruned
   counter restarts). Where it landed: decision 3 (dated), the allowance-
   authoring note, P6-17, P6-21, the data inventory, ADR 0034 decision 9.
3. **R2-Q06 and R2-Q07, the evidence.** The flagship's freshness predicate
   is `at ≥ T0`, T0 being the rig's host clock floored to the second before
   it sends the request, within 6.2's measured limit, with repeated lines a
   second apart. The shutdown claim is that all outstanding durable work
   drains before the store closes, and 6.4b measures a saturated workload
   (one active sheet, 31 queued asks, standing signs in flight); any
   explicit `ExitTimeOut` still waits on that number. Where it landed: the
   flow's step 8 (dated), the normative notice text, P6-21, P6-26.
4. **R2-Q09 to R2-Q11, the claims.** An approval covers one ssh LOGIN:
   everything over that connection and any session multiplexed onto it
   rides it, so the one-touch-per-push setup turns connection sharing off
   and names exactly one identity, and arm 9 records the sharing-on case as
   the documented limit. `future/0170`'s force-review claim is scoped to
   the operator's brokered keys: a force-review recipe must also declare no
   egress route to those hosts' ssh or other remote-execution ports. The
   key comment states a possibility ("some uses may need human approval"),
   true even for a fully shadowed allowance. Where it landed: decision 5
   and decision 6 (dated), the thesis, P6-7, P6-14, P6-26, the drafted
   failure line, G7, P6-3, arm 8, the data inventory, §Open O6,
   `future/0170`, `future/0171`.

### Codex round 3 — 2026-09-29 (GPT-6 Astra, against `d58bf6c3`)

**Verdict: BLOCK**, on one question. Codex's corrections — the round-2
answers carried to their remaining live sites, the exact post-answer
reasons, factor-field presence from readiness, `audit` classification
without a permit — landed as one commit (`7a70cb0c`) after the driving
session checked the new citations.

**The operator's ruling:**
1. **R3-Q01 — the classification under the permit is the entry's own
   standing-first pass.** A non-spending read cannot admit a counted
   standing record, whose authority is its spend. So the pass spends
   counted standing records exactly as today and never the allowance; an
   exhausted or erring standing record falls through, as `verify` does, to
   a covering allowance (readiness, then its own spend) or to the
   verifier's worst reason; the permit is held throughout. Where it
   landed: decision 5 (dated), the flow's step 4, P6-15, P6-20, P6-21, the
   drafted invariant text.

### Codex round 4 — 2026-09-29 (GPT-6 Astra, against `07d48eea`)

**Verdict: CLEAR.** No question remained. Two confirmation fixes carried
R3-Q01's standing exit into the flow's step 5 and P6-21's pins (the
driving session committed them unchanged).

The Codex series, for the record: round 1 BLOCK (thirteen questions, plus
Q14 from the driving session), round 2 BLOCK (eleven), round 3 BLOCK
(one), round 4 CLEAR. Every question was ruled by the operator; every
confident correction was checked against the tree before it landed.

### Code-complete security review (6.4b + 6.4c's ship gate), 2026-09-30 (against `11850a09`)

The heavy, once-per-phase review, recorded in full in
[`phase-6-code-security-review.md`](phase-6-code-security-review.md): workflow
`wf_2fe90f80-b75`, 16 read-only agents (8 lens finders, lenses 1, 3 and 4 on
Fable 5.1; 8 adversarial Opus verifiers) over `993236b4..11850a09`. **18
unique findings: no critical, no major; 8 minor, 10 nit** (13 confirmed, 3
downgraded, 1 plausible, 1 refuted). The operator approved every disposition
("Looks good, continue."). The fixes are on `gortyn/6-security-fixes`, each
behaviour fix's pin proved red under a splice of its fix, recorded above as
dated amendments:
- **S2** (P6-24): the sheet reads the trust stores as one store — a
  revocation in either file names nothing, a file past the cap names nothing;
- **S3 and S14** (P6-24, the drafted sheet): a shown recipe name carries its
  stored content-hash prefix;
- **S8** (P6-10): the VM guest's `/run/proxenos` holds a notice rewrite beside
  tag 17's largest files (proved on odin's real Linux gate).

S4 and S5 gained their pins (the combinator tripwire now sees every spending
entry; call E's stale-window exception is pinned and its citation corrected
in P6-20); the invariants delta gained the six S11 gaps; S7 (the tag-28
revocation lag, §Risks) and S9 (P6-9) are recorded residuals; S18 is
refuted. The fix diff's light pass and the Codex round follow in the record.

## References

- The track's phases: [gortyn/phase-1](phase-1-capability-grant-model.md)
  (with its [ceremony runbook](phase-1-grant-ceremony-runbook.md)),
  [gortyn/phase-3](phase-3-ssh-agent-brokering.md),
  [gortyn/phase-4](phase-4-mesh-agent-forwarding.md),
  [gortyn/phase-5](phase-5-sandbox-mesh-ssh.md).
- ADRs 0029, 0034, 0037.
- `future/0063`, `0096`, `0119`, `0131`, `0153`, `0166`, `0167`, `0168`, `0169`,
  `0170`, `0171`, `0203`, `0204`.
- Apple: the DTS forum thread 786171 (Secure Enclave access and the keychain);
  `age-plugin-se` (prior art: a CryptoKit blob in a file).
- The planning session of 2026-09-28/29: `.claude/recon-gortyn-6.md`; the
  kickoffs above.
