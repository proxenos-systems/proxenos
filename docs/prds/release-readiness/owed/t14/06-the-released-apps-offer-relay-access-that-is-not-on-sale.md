# owed/release-readiness/t14/06 — the released apps offer relay access that is not on sale

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**, before the first public release, unless that release brings customers the offer or they already have it.
> **Filed:** 2026-12-27 — #1129's review; number assigned by the clerk

## The gap

LLM Root's main screen links to a "Relay subscription" page with the products. The desktop app's Fleet pane tells a mesh whose relay access is refused "Proxenos relays serve subscribed meshes. Subscribe on your phone in LLM Root", and labels it "not subscribed".

## Candidate fix

A release without a sale shows none of this, and a test in each app pins it. A mesh that already has a subscription row keeps working. The beta app keeps its page: the sandbox rehearsal and testers' Restore need it.
