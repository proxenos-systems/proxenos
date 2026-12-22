# owed/release-readiness/t13/57 — the live AVF pin does not assert the pointer-bearing refusal status line

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user: the pointer-bearing line is built by one function,
> unit-pinned and scrape-guarded, and asserted live on the container and Firecracker tiers (PR #997).
> A live AVF assertion would only catch a regression between that seam and a real curl
> (None: rr-owed-bulk-1117-1; reason updated 2026-12-21 for PR #997).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), the #812 wording brief's live-coverage review; the operator's ruling ("Owed item"), relayed by proxenos-cf, who assigned the number

## The gap

Where the notice is delivered, a refused CONNECT answers
`HTTP/1.1 403 Forbidden (proxenos: <reason>; why: /run/proxenos/egress-refusal)`: the container tier, AVF and
Firecracker. One function builds the line (`refusal_status_line`, `crates/proxenos-sandbox/src/egress/proxy.rs`),
and `refuse` is the one caller that may point it at the notice. The post-`allowed` answers pass `false`. Unit tests and the source-scrape tripwire
`no_refusal_site_answers_with_a_bare_status_literal` pin the line.

The AVF live pin (`a_refused_connect_writes_the_egress_refusal_file_in_the_avf_guest`) runs `curl -sS` and
only logs its message. It asserts the file, not the status line. The container and Firecracker live pins assert
the exact line since PR #997: `a_refused_connect_writes_the_egress_refusal_file_in_the_container` (run
20261222-041806Z-421601-000000, MET 0/1; control 20261222-041803Z-421403-000000) and
`live_a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest` (run
20261222-045320Z-664962-000000, MET 0/1; control 20261222-045257Z-657681-000000).

## Candidate fix

In the AVF live pin, run `curl -sv` and assert the exact status line, pointer included. The new assertion needs
its own frozen splice proof and an AVF window under the mac-dev lock.
