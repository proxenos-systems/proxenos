# future/0140 — phase-4 close texts carry sub-obligations without a recorded discrimination

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Not blocking; nothing here is a known behavioural defect. The
> gortyn/4.6 all-sixty audit (2026-09-23) found every P4-1 … P4-60 with a
> close line and every M4.1–M4.5 criterion resolving at its rev, then read the
> single-line items that bundle two or more obligations against their
> normative text — an auditor pass and an adversarial verifier pass, both by
> reading code and tests, no splice run. One obligation has no pin at all,
> five are pinned only in part, and many close texts name a test for an
> obligation without recording the splice that proves it discriminates —
> which CLAUDE.md's close-text rule requires. The phase closed with this
> recorded rather than re-pinned (the P4-60c close text; the audit's output is
> in the body of the close's audit commit).
> **Resolved:** gortyn/4.6 (2026-09-23) — pinned before the close at the
> operator's ruling: 142 sub-obligations each with a reverted production
> splice and a recorded red (107 on existing tests, 35 on new or strengthened
> ones), the three structural defects fixed in the close texts, test code only
> (`docs/prds/gortyn/results/M4.6-pins.md`).
> **Trigger:** the next change to the code any listed obligation governs; or
> the live-factor-channel phase, which builds its prompt surface on this
> tenant — its build pins what it relies on.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (§Numbered normative items and the milestone close-text blocks).

## Unpinned, or pinned only in part

- **P4-48 — the startup WARN naming the seat and the door path.** Emitted
  (`main.rs`, "the host agent door is OPEN: …") and OBSERVED on the fleet at
  4.6 (`results/transcripts/M4.6-x-coordinator-off.txt`), but no test asserts
  it; `host_door_e2e.rs` captures no log.
- **P4-5 — a first-frame timeout ends "that stream only", at the dialer.**
  `a_silent_key_holding_seat_times_the_handshake_out` pins that the dialer's
  deadline fires at `FIRST_FRAME_TIMEOUT` on both legs, but binds the close
  log and never asserts it empty, so a connection close in the timeout arm
  stays green.
- **P4-11 — "no wire field influences" the requester.** The attested slot is
  covered (P4-30's twins); `correlation_id` is the same in every test, so a
  resolution keyed on it would stay green.
- **P4-26 — the turn is released after the reply write.** The normative text
  prescribes the pin ("holding A's reply write and asserting B's `request` has
  not been called"); the test holds A inside `request()` instead, and a
  3-byte reply never parks the duplex, so releasing the permit before the
  write stays green. The queued half (no verdict, no row, no spend) is pinned.
- **P4-28 — `serve_agent` absent means OFF, end to end.** The parse, the
  refusal function's absent arm and the ALPN-iff-handler rule are each pinned
  on their own inputs; the wiring default (`serve_agent.unwrap_or(false)` in
  `main.rs`) is not — flipping it leaves all three green.
- **P4-49 — refused across a restart until re-armed.** No test crosses a
  restart; three pins compose most of it (a per-request store read, the
  fresh-boot unarmed refusal, no daemon code path mints a capability), and
  an in-memory armed latch would pass them.

## Pinned by tests the close text does not name (read, not spliced)

P4-2's absent decision body (`a_violating_decision_is_a_protocol_error_and_resets`);
P4-17 at `off` (`a_peers_identities_are_filtered_at_every_posture_and_a_prompt_only_key_is_withheld`
asserts one listed key at each posture — the prescribed `keys()` splice has
no literal target on the mesh path); P4-19 across sessions
(`one_streams_bind_does_not_prove_another_streams_destination`); P4-25's row
before the reply (`a_held_forward_released_without_cancellation_writes_its_row`,
`a_judged_row_survives_its_requests_cancellation`); P4-29's actor columns
(the rig's `decode` asserts them `None` on every row it reads) and canonical
correlation ids (`the_open_frames_field_rules`); SR-1's share and reserve
(`a_lone_peer_takes_past_its_share_while_the_fleet_is_quiet`,
`past_its_share_a_peer_is_refused_the_reserve_and_a_peer_within_its_share_is_not`);
P4-40's no-rewrite (`a_refusal_is_final_relayed_through_the_gate_and_never_falls_back`).

## Structural findings in the close texts

- **Three numbers the PRD itself names as bundled carry one close line
  each** — P4-1 and P4-8, and P4-49 (as P4-51 does) with italic sub-heads
  inside one bullet instead of `P4-49a`, `P4-49b`, … lines.
- **P4-8's own text records that its (b) leg has no discriminating run.**
- **Run `2e782e78-d56e-4e33-bc92-1530e3588e9b` is cited for two different
  splices** — P4-16's "identities `Coverage` set advisory" and P4-17/P4-18's
  "handing the identities filter the named list".
- **Many close lines name a test without a run id** for a sibling obligation
  — the auditor pass marked these across P4-1 … P4-7, P4-10, P4-12, P4-13,
  P4-15, P4-21 … P4-27, P4-35 … P4-41, P4-43 and P4-50; the verifier pass
  re-read only the "no pin at all" claims, so this list is unverified — and
  several cite one splice for more than one obligation without saying which
  it discriminates (P4-16, P4-28, P4-36, P4-38, P4-51).

## The remedy

Per obligation: the smallest compiling splice, its predicted red assertion,
the run id — added to the item as a dated line, the way the P4-27
correction was (a record resolves at its own rev, so a HEAD edit cannot turn
M4.1–M4.5 red). The unpinned half gets its test first.

## Resolved at the gortyn/4.6 close (2026-09-23)

The operator ruled to fix these before the Codex round rather than carry
them. Four parallel forks, one per code area, gave every listed obligation a
discrimination proof: the smallest production splice that violates it, the
red assertion it produced, the run id, the splice reverted. Nothing listed
above was a behavioural defect: every new or strengthened test passed on
unspliced code, and no obligation needed a production change to be testable.
The unpinned and partial six are now pinned — P4-48's WARN by an e2e that
captures proxd's output, P4-49 across a real restart, P4-28's default by two
real proxds, P4-26 by the prescribed parked-write pin, P4-5 and P4-11 by new
tests. The structural three are fixed in the close texts (P4-1, P4-8 and
P4-49 each gained one line per sub-obligation; `2e782e78` resolved into two
splices with fresh ids). The per-obligation table, the findings the batch
surfaced and the contamination checks are
[`results/M4.6-pins.md`](../prds/gortyn/results/M4.6-pins.md).

