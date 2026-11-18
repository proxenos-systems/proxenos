# owed/release-readiness/t13/57 — no live pin asserts the pointer-bearing refusal status line

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user: the pointer-bearing line is built by one function,
> unit-pinned and scrape-guarded, and was seen live once (the H01 splice). A live assertion would
> only catch a regression between that seam and a real curl; it could ride any window opened for
> t13/56 (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), the #812 wording brief's live-coverage review; the operator's ruling ("Owed item"), relayed by proxenos-cf, who assigned the number

## The gap

Where the notice is delivered, a refused CONNECT answers
`HTTP/1.1 403 Forbidden (proxenos: <reason>; why: /run/proxenos/egress-refusal)`: the container tier, AVF and
Firecracker. One function builds the line (`refusal_status_line`, `crates/proxenos-sandbox/src/egress/proxy.rs`),
and `refuse` is the one caller that may point it at the notice. The post-`allowed` answers pass `false`. Unit tests and the source-scrape tripwire
`no_refusal_site_answers_with_a_bare_status_literal` pin the line.

The container and AVF live pins (`a_refused_connect_writes_the_egress_refusal_file_in_the_container`,
`…_in_the_avf_guest`) run `curl -sS` and only log its message. They assert the file, not the status line. The
only live pin that asserts a status line is HCS's, and that is the no-pointer form. The single live sighting of
the pointer form is a splice: H01 on mjolnir (run `20261105-030325Z-22436-000000`) forced the pointer on HCS,
and curl printed it.

## Candidate fix

In the container and AVF live pins, run `curl -sv` and assert the exact status line, pointer included. Each new
assertion needs its own frozen splice proof, plus an odin window (container) and an AVF window under the mac-dev
lock.
