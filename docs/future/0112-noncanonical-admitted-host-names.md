# future/0112 — noncanonical host names are admitted unnormalized

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** release-readiness/T13g (2026-10-29) — PR #787:
> `DnsHostPattern::matches` applies the policy's own host grammar to the
> connection target, so a malformed name is an audited
> `destination_not_in_policy`; the close text is in
> docs/prds/release-readiness/README.md (T13g).
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06).
> `DnsHostPattern::matches` (`crates/proxenos-capabilities/src/policy.rs`)
> matches a CONNECT host such as `.github.com` or `x..github.com` against
> `*.github.com`, and the egress CONNECT parser
> (`crates/proxenos-sandbox/src/egress/connect_parser.rs`) checks only a
> non-empty authority and a port — neither applies the DNS-label grammar
> `DnsHostPattern::parse` enforces on the POLICY side. No authority bypass: such
> a name still sits lexically inside the declared family and does not resolve.
> Consequence at gortyn/3.2: the derived known_hosts (`ssh_plumbing.rs`)
> deliberately preserves the proxy's actual admitted language, so a source
> pattern like `?github.com` or `*..github.com` can intersect a declared family
> and be retained rather than judged by a stricter grammar the proxy does not
> apply. Found by the gortyn/3.2 independent door review (2026-09-08), left
> unchanged on purpose: tightening the grammar only in trust derivation could
> drop a revocation for a name the proxy admits. Remedy: ONE coordinated change
> to the parser and the matcher (v1.0/phase-3 network policy), with the
> derivation following.

Pre-existing since v1.0/phase-3; the gortyn/3.2 review made it visible by
building the derivation on the matcher's real language.
