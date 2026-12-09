# owed/release-readiness/t9/49 — look-alike and invisible characters in a relay entry reach the approval screen and are signed

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** second-opinion
> **Filed:** 2026-11-17 — rr-relay-inputs, on the arbiter's ruling (T13r keys to this item), from the phone composer's approval-screen spike; number assigned by proxenos-cf
> **Fixed:** #862 (0e2417a3, f0c473f5, 257218d8, 64c0c14c, 16fdae4b, 0dd2eb22, 92b76ea0, 5ee19801; the review round's c45fa904, 1f237c5d, 84cb419e, d8a93fc2, ad57763d; the second cross-model round's c93375a5, a2637c29, 99a309cc; the third's b57e4828, 73ac0788; the fourth's 0e505f42; the certified review's 5179f63b, 44c4669f; the delta review's 461e1606) (2026-11-17) — one relay set rule, `proxenos_mesh_cert::relay_set_input_errors`, now runs at all four doors: mint (both builders), the phone's request decode through the certificate shim, the desktop app's composer and the spike's composer. Each entry passes the input rule (`relay_entry_input_error`): the address must already be in the URL parser's canonical spelling and its host a DNS name (within DNS's length limits, no label starting or ending with a hyphen) or an IPv4 address, and the name and a present region must match the grant-id grammar; across the set, names and parsed addresses are unique. Each door names a refused entry by its own position, and no refusal shows an invisible or non-ASCII character from the entry. Verification of signed snapshots is unchanged. The pins were proved to discriminate in frozen batches (the first proof round at 92b76ea0 and 5ee19801; the review round's batches A to D; the second cross-model round's batches G to I; the third's J1 and the fourth's K1, re-run with the shim's arm and the preview slot's pin through panoptest's `discriminate-vitest` and `discriminate-shim` at 44c4669f, the frontend arms again through the fixed suite at 461e1606), each a panoptest run beside a VIOLATED panoptest control (the earlier vitest and plain cargo checks, superseded, are not counted); the run ids are in the README's T13r close text. ASCII look-alikes still pass (below).

Anchors: `release-readiness/beta-2` `ba9707bd` (the code as it stood); the fix's commits on
`feat/relay-inputs-one-rule`.

## The gap

A relay entry (`RelayEntry { name, url, roles, region }`, ADR 0019) is a row a person reads on the
phone's approval screen before the snapshot is signed, and its raw strings are what is signed.
None of the four doors that admit one checked its characters:

- **Mint** (`proxenos-mesh-cert`'s `validate_and_stamp_relays`, the phone's FFI path included)
  applied only the rider's form rules. Measured with a table test of the mint path: it accepted
  a Cyrillic look-alike host (signed as typed, keyed by a seat as `xn--…`); a zero-width space,
  soft hyphen or TAB inside the host, which the URL parser strips, so the signed text and the
  parsed key differ by an invisible character; invisible or Cyrillic characters in the path; a
  fullwidth letter, `%65` in the host, an uppercase host or scheme, `:443`, `0x7f.0.0.1`, the
  backslash form and a leading space. Names and regions had no character rule at all.
  Introduced in #64 (byzantion/phase-5, `def6a4d1`).
- **The phone's request decode** (`CeremonyRequest.swift`, `normalizedURL`) mirrored the form rules
  through `URLComponents`; the composer spike measured it admitting the same look-alike host,
  invisible characters in the host and path, uppercase and `:443`. Introduced in #64 (`f0214e17`).
- **The spike composer** (`mesh-root compose-request`) checked only that a name and URL were
  non-empty. Introduced in #64 (`f0214e17`).
- **The app composer** (`app/src-tauri/src/ceremony.rs`) carried a textual copy of mint's form
  rules. Introduced in #65 (byzantion/phase-6, `a0018c80`).

So a composer could put a relay on the approval screen that reads as an installed one (a
look-alike name or host) or whose shown text differs from what a seat enforces (an invisible
character), and an honest approver would sign it.

What a relay authorized this way can do (a reading of ADR 0012 §1 and §2 and of `RelayEntry`'s
contract under ADR 0019, not measured here): every seat that selects it routes relayed traffic
through it, so it sees the conceded connection metadata (which endpoints connect to which, when,
and, by inference, how much), and it can withhold, delay or drop what it relays, a denial of service to the
seats that use it. It cannot read the end-to-end encrypted payloads, forge a certificate, or become
a mesh peer: a relay never dials, is never dialed as a peer and never enters admission.

## What was owed

One input rule at every door, refusing before a person sees the entry: the address already in its
canonical spelling, and the name and region in a positive ASCII grammar; verification of
already-signed snapshots unchanged.

## Not closed by the fix

ASCII look-alikes (`fsnl` for `fsn1`, `proxen0s`) pass: no character rule closes them, and the
approval screen's reader remains the control. An allow-list of relay domains would be a separate
decision.

The desktop composer's display limits, left to the certified review (owed t9/69): an idle
dialog's preview is not refreshed, so its installed epoch can lag the daemon's; and three from the
fifth cross-model round, each labelled display-only, with no path sending rows other than the
snapshot the shown preview checked:
- a dialog closed and reopened mid-save can show that earlier save's result;
- a field still being typed in can differ from the shown diff, because fields update on `change`;
- before the first preview reply, the disabled button's title says to fix validation errors while
  the dialog says "Loading the baseline…".
Each is present at `release-readiness/beta-2` (9fafe50d), from #65; the third's title condition
was rewritten by b57e4828 and 0e505f42, which kept the behaviour.

## Related

- Rulings rr-relay-inputs-1, rr-relay-inputs-plan-1, rr-relay-inputs-names-1,
  rr-relay-inputs-stepr-1 and rr-relay-inputs-norm-1 (the branch's ledger fragment); from the
  PR's review round, rr-862-triage-1, rr-relay-set-rule-1, rr-relay-suggestion-1 and
  rr-relay-host-profile-1; from its second cross-model round, rr-862-codex-delta2-triage-1,
  rr-relay-host-length-1 and rr-relay-host-hyphen-1; from its third and fourth, rr-862-codex-delta3-triage-1 and
  rr-862-codex-delta4-triage-1; from its fifth, rr-862-codex-delta5-triage-1; from the certified review,
  rr-862-certified-review-triage-1; from the delta review, rr-862-delta-review-triage-1; and the operator's
  rr-862-stop-rule-1 and rr-862-review-timing-1.
- Filed from that round: t9/56 (the bounded-egress guard follows a symlink), t9/57 (the url/IDNA
  stack held equal only through `proxenos-grants`), and t9/60 (the gate and CI never built the
  ceremony spike's binary test modules; fixed in this PR, f7576a8d). From the second round:
  t9/65 (a phone relay row missing a key is refused without its position). From the fifth: t9/69
  (the desktop composer's display limits).
- The byzantion/phase-5 relay-URL rider and its amendment note; `docs/architecture/invariants.md`'s
  phone-mirror sentence.
