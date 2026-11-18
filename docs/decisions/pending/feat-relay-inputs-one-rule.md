| Id | Date | Decision |
|---|---|---|
| rr-862-spike-pins-1 | 2026-11-17 | Arbiter, provisional pending the review round: the gap found in the PR's fix round, that neither the gate nor CI builds the ceremony spike's binary test modules, is fixed in this PR rather than left owed, because every pin of the spike composer's relay door lives in one of them. The spike's pinned test step gains that binary in the gate and in CI, proved to fail on a test module that does not compile and on a failing test. |
| rr-relay-set-rule-1 | 2026-11-17 | Operator: one shared set rule for relay entries at every door, the phone included through the shim: names unique and addresses unique after parse, a duplicate refused by its own position and the position it repeats, never by its text. The phone's own address parser and uniqueness key go. Covers the edits to the two guarded phone files, their allow-list entries, and the reworded phone-mirror sentence. |
| rr-relay-suggestion-1 | 2026-11-17 | Operator: an address refusal keeps its suggested spelling, shown exactly as the parser spells it. The normative wording becomes: no refusal shows an invisible or non-ASCII character from the entry. This supersedes the wording "never repeats the entry's text" in rr-relayinputs2-string-1's paraphrase. |
| rr-relay-host-profile-1 | 2026-11-17 | Operator: a relay address's host is lowercase letters, digits and hyphens in dot-separated labels (punycode labels included) or a dotted-quad IPv4 address; an IPv6 literal is refused for now. That refusal suggests nothing and repeats nothing from the entry. |
| rr-862-triage-1 | 2026-11-17 | Arbiter, provisional pending the delta rounds: ruled on the triage of the PR's first review round. Accepted as defects, with their fixes: two evidence tools that aborted on a snapshot signed before the rule, a property for already-signed entries, positional parse errors in the spike composer, stale doc comments, missing counts in the close text, and two missing origin trailers. Filed the guard script's symlink check and the URL stack's single pin edge as owed items. Ruled three findings not defects. One delta review and one cross-model round cover the whole fix set. |
| rr-relayinputs2-batch-1 | 2026-11-17 | Arbiter, provisional pending the PR's review round: accepted the frozen predictions of the relay input rule's final proof batch, ruled which arms the verifier re-runs itself (the local, deterministic test-runner arms) and which it reads from the builder's run folders (the phone simulator arms), and ordered the one declared survivor, a phone splice that names the last relay entry instead of the refused one, closed by a test-only commit: a row with the refused entry first at every door, each proved by its own splice. |
| rr-relayinputs2-c6-approve-1 | 2026-11-17 | Operator: approved the phone's behaviour change: the request decode refuses a signing request whose relay entry mint would refuse, by calling mint's own input rule through the certificate shim, which changes the two guarded phone files and the guard script's list of approved changes. |
| rr-relayinputs2-string-1 | 2026-11-17 | Operator: approved the sentence a person sees when the phone refuses a relay entry: the entry's position, then mint's own reason, which never repeats the entry's text. |
| rr-relayinputs2-c6-lines-1 | 2026-11-17 | Arbiter: checked that the phone commit's exact lines, with their comments shortened, do the behaviour the operator approved and nothing else. |
| rr-relayinputs2-prefill-1 | 2026-11-17 | Operator: in the desktop app's ceremony composer, a new relay row's address field starts with `https://`, the only scheme a relay may use, and when a full address is pasted after that prefix the doubled prefix is dropped. |
| rr-relay-inputs-norm-1 | 2026-11-16 | Operator: approved by name the two normative texts for the relay input rule: an amendment note after the byzantion/phase-5 relay-URL rider, and the phone-mirror sentence in `invariants.md`. Both land word for word in this PR's last commit, after every door is built. [§](#rr-relay-inputs-norm-1--the-relay-input-rules-normative-text-approved-by-name) |
| rr-relay-inputs-stepr-1 | 2026-11-16 | Spent. Operator: allowed one local copy and a throwaway, verification-free decode of the two installed snapshots readable without ssh (the fleet's and the test mesh's), hash-checked against the keyless census, to learn their relay entries. Nothing from it is committed without the arbiter, and the beta ring's snapshot stays unread, with the runbook's compose line standing in for it. Each carried one relay; both pass the new rule. |
| rr-relay-inputs-names-1 | 2026-11-16 | Operator: a relay's name and its region (when present) must be in the grant-id grammar (lowercase ASCII letters and digits in hyphen-separated groups, at most 128 bytes), not merely pass the frozen scalar rule, which leaves look-alike letters open. It can be loosened later without touching a signed snapshot. [§](#rr-relay-inputs-names-1--relay-names-and-regions-take-the-grant-id-grammar) |
| rr-relay-inputs-plan-1 | 2026-11-16 | Arbiter, provisional pending the PR's review round: accepted the plan for one relay input rule across the four doors. The address rule is reserialization-equality under the same URL parser `canonical_endpoint_host` uses, with a parity pin, because `proxenos-grants` depends on `proxenos-mesh-cert` and so the mint check cannot call it. A refusal names only the field and the canonical spelling, never the input. The phone calls the crate through one FFI export. The base is `release-readiness/beta-2`, the phone commit after the approval-screen PR. Commit 1 carries `Introduced-in: #64`. |
| rr-relay-inputs-1 | 2026-11-15 | Operator: a relay's address, name and region are put through the repo's existing host and character rules in a separate, small security PR that does NOT gate an outside tester's build (the arbiter had recommended gating). [§](#rr-relay-inputs-1--relay-input-rules-in-a-separate-non-gating-pr) |

### rr-relay-inputs-norm-1 — the relay input rule's normative text, approved by name

- **Date:** 2026-11-16
- **Decided by:** operator (by name); arbiter (the conditions)
- **Status:** in force
- **Question:** The mint check's canonical-form rules for a relay URL are a pinned rider of byzantion/phase-5, and the phone's mirror of them is an invariant. Tightening them changes both texts: approve the exact proposed wording?
- **Decision:** Both texts approved as proposed. The rider gets an amendment note: mint and every door before it also require the address in the parser's canonical spelling (so no invisible or non-ASCII character rides in it, and the refusal names the fix without echoing the input) and the name and region in the grant-id grammar, through one implementation, with verification unchanged. The invariant says the phone pre-validates through the shim with the mint's own input check. Conditions: the texts land word for word, the em dash of today's line kept; the date and PR placeholders are filled at the docs commit and named in its message; any later change to either text, or to the rule they describe, returns to the operator first; the source comment's look-alike overclaim is corrected in this PR.
- **Why:** The normative text must say only what the rule gives. A first draft claimed look-alikes were stopped; ASCII look-alikes (`l` and `1`, `rn` and `m`) pass, and no character rule closes them.
- **Supersedes:** none

### rr-relay-inputs-names-1 — relay names and regions take the grant-id grammar

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan put a relay's name and region under the frozen grant-v1 scalar rule, which refuses invisible characters but, by its own documentation, not look-alike letters (a name such as `fsn1` spelled with a Cyrillic letter passes it, and the name heads each relay row on the approval screen). Keep the scalar rule, or apply the stricter grant-id grammar?
- **Decision:** The grant-id grammar, for the name and for a non-empty region, at every door.
- **Why:** The recommended option: it closes non-ASCII look-alikes and invisible characters on the rows a person approves from, every installed name and region already fits it, and it can be loosened later without touching a signed snapshot.
- **Supersedes:** none

### rr-relay-inputs-1 — relay input rules in a separate, non-gating PR

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone composer's spike found that a relay's address could carry a look-alike host and invisible characters, and that its name and region had no character rule, and all of them reach the approval screen and are signed. Fix it in the approval-screen PR and gate outside testers on it, or in a separate PR?
- **Decision:** A separate small security PR applying the repo's existing host and character rules, which does not gate an outside tester's build.
- **Why:** An outside tester's own composing machine is the only source of their ceremony requests, so the practical exposure is a compromised machine of their own. The arbiter had recommended gating; the operator chose otherwise.
- **Supersedes:** none
