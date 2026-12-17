| Id | Date | Decision |
|---|---|---|
| rr-759-tail-2 | 2026-12-08 | Spent. Arbiter: the release-readiness README's format-freeze cites move together to the lines they name at beta-2 `65be1f7d` (`:464` and `:364`), as does T13r's (`:1184`); owed t13/86's class (D) bullet takes the arbiter's wording, with per-id file counts. |
| rr-759-r14-3 | 2026-12-08 | Operator: two personal-name-shaped reverse-DNS ids join owed t13/86's go-public scrub, replaced at HEAD in every file before the repo goes public, history not rewritten; #759's docs tail carries that and three stale cites. [§](#rr-759-r14-3--two-reverse-dns-ids-join-owed-t1386s-go-public-scrub) |
| rr-runbook-pick-a-1 | 2026-12-08 | Operator: the re-root runbook takes one spelling, `serve_ssh_agent`: the stoa cutover reaches every seat before W3. [§](#rr-runbook-pick-a-1--the-re-root-runbook-takes-one-spelling-serve_ssh_agent) |

### rr-759-r14-3 — two reverse-DNS ids join owed t13/86's go-public scrub

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** The entitlement daemon's README holds two distinct reverse-DNS ids whose labels read as a person's name; neither is or was a shipped bundle id. Do they stay, and if not, when and how are they replaced?
- **Decision:** They join owed t13/86's go-public scrub: each is replaced at HEAD in every file before the repo goes public; history is not rewritten, and nothing changes now. The earlier pick stands: a bundle id is public once shipped, and the App Store Connect key id and team id are identifiers, not secrets, and stay. #759's docs tail carries the t13/86 edit with three stale line cites.
- **Why:** The record gives no reason beyond the decision itself.
- **Supersedes:** none

### rr-runbook-pick-a-1 — the re-root runbook takes one spelling, `serve_ssh_agent`

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** main's stoa change renamed `[mesh] serve_agent` to `serve_ssh_agent` with no alias, so the right spelling on a seat at W3 depends on that seat's proxd build. Does the re-root runbook assume the cutover reaches every seat before W3 (one spelling), or let each seat's build decide?
- **Decision:** One spelling: step 5 and §1 name `serve_ssh_agent`, and §1 checks that every seat runs a proxd with the stoa change and that no seat's config still holds the old key. The wording lands in #759's docs tail as its own commit.
- **Why:** The record gives no reason beyond the option picked. The question carried the fact behind it: a proxd with the change refuses to start on the old key.
- **Supersedes:** none
