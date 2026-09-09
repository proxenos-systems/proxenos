# future/0113 — a wildcard-heavy known_hosts exhausts the derivation's matching budget

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. The derived known_hosts
> (`crates/proxenos-sandbox/src/ssh_plumbing.rs`) decides whether a
> WILDCARD source line vouches for a wildcard destination by intersecting
> the two pattern languages minus the line's negatives with a bounded
> automaton search, charged against one `MAX_PATTERN_MATCH_WORK` budget
> per create (64,000,000 units, ~12–18 ns each). A concrete-name line
> takes a cheap shortcut; a wildcard line takes the automaton and costs
> ~70,000–150,000 units PER TARGET even for the simplest shapes
> (`*.team01.corp.example` against `*.corp.example`), with two to four
> targets per declared port after the bare-fallback tokens. So an
> ordinary store of `@cert-authority *.teamN.corp.example CA` lines
> against a `*.corp.example` destination empties the WHOLE derivation
> (fail-closed, one WARN naming the pattern) somewhere between 100 and
> 500 lines per declared port — measured by the gortyn/3.2 door review's
> follow-up (2026-09-08) with the unchanged production matcher: 100
> lines derive on one or two ports, 500 do not; 100 lines on eight ports
> do not. Concrete `host,ip` stores clear 25,000 lines on two ports.
> Remedy: a closed-form decision for the single-star shape
> (`prefix*suffix` both sides, negatives of the same shape or concrete —
> two such languages intersect iff the prefixes and the suffixes are
> each compatible, and a negative empties the remainder only when it
> covers it), the automaton kept for `?` and multi-star patterns; or a
> per-target memo. Trigger: an operator hitting the
> `PatternMatchBudgetExceeded` WARN with an honest store. Raising the
> constant is the wrong lever: 64M already holds a hostile store near
> one second at one create.

The budget's fail-closed semantics are deliberate and stay: an
unfinished match may hide a revocation, so nothing is provisioned from a
derivation that could not finish. Only the capacity is at issue.

Two availability refinements noted by the door review's fourth look
(2026-09-08), both later patches: the fallback hazard
(`GlobFallbackTrustWithheld`) is judged over every DECLARATION — a
wildcard declared with `Http` on port 80 under `allow_http = false`
still counts, because `derive_known_hosts` sees destinations, not the
policy's `allow_http`; filtering inactive declarations would avoid that
refusal. And the bracket-anchor predicate is stricter than the maximal
safe language (`*]:2222` and `[*]:222?` are withheld although neither can
match an admitted bare name); widening it must re-argue reach against
every hazardous family, never "whichever target retained it first".

