# future/0158 — Egress has no resolved-IP deny floor

> **Status:** Resolved
> **Kind:** hardening
> **Resolved:** release-readiness/T13g (2026-10-29) — PR #787: the egress
> proxy resolves an admitted name once, before `allowed`, refuses an
> always-deny answer and an un-opted private one, and dials only the judged
> addresses; the close text is in docs/prds/release-readiness/README.md
> (T13g).
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The egress proxy
> connects to an allow-listed `host:port` by name, through the daemon's system
> resolver, and never checks the address the name resolved to. If an
> allow-listed name resolves to loopback, link-local (including the
> `169.254.169.254` cloud-metadata address), unspecified, or an IPv4-mapped form
> of any of these, the proxy connects anyway. The allow-list bounds the
> exposure: an attacker needs a listed name to resolve there, whether through
> DNS rebinding, a compromised zone, or an operator-written `*.` glob. Even so,
> this is the standard server-side request forgery (SSRF) floor, and the proxy
> should enforce it unconditionally.
> **Note:** Recorded 2026-09-28 from a security review of the sandbox and
> egress surfaces, run alongside that month's landscape review
> (`docs/architecture/landscape.md`).
> **Trigger:** Before the first public release, or earlier if a recipe ships
> a `*.` glob destination.

## What is there

- `crates/proxenos-sandbox/src/egress/proxy.rs:236` connects with
  `TcpStream::connect((target.host.as_str(), target.port))`, and
  `copy_bidirectional` follows (`:286`). The only check is the policy match
  on the *name* and port, which runs before the dial.
- `crates/proxenos-sandbox/src/egress/` has no loopback, private, link-local,
  metadata or unspecified-address check anywhere (grep).
- `DnsHostPattern::parse` (`crates/proxenos-capabilities/src/policy.rs:68`)
  accepts a dotted-digit body. An operator can therefore allow-list a literal
  IP as though it were a host name, and nothing at write time says so.

## Why this is the floor

Sole brokered egress is only as strong as its narrowest case. An allow-list
entry for `api.example.com` means "that service". It does not mean "whatever
that name resolves to today, including this host's own loopback services or
the cloud provider's instance-metadata endpoint". Cloud metadata SSRF is a
well-documented class; see the OWASP *Server-Side Request Forgery Prevention
Cheat Sheet*. The usual mitigation is to resolve, filter the resulting
addresses, and connect only to an address that passed the filter.

## Shape of the fix

1. **Resolve in the proxy, not inside `connect`.** Call `lookup_host`, filter
   the candidate `SocketAddr`s, then connect to an address that survived.
   Checking and then connecting by name would reopen a time-of-check to
   time-of-use window through a second resolution.
2. **An always-deny set, with no override:**
   - loopback: `127.0.0.0/8` and `::1`;
   - link-local: `169.254.0.0/16` and `fe80::/10`;
   - unspecified: `0.0.0.0` and `::`;
   - the IPv4-mapped (`::ffff:a.b.c.d`) and IPv4-compatible forms of all of
     the above.
3. **Private ranges need a design decision.** The ranges are `10/8`,
   `172.16/12`, `192.168/16`, `fc00::/7` and `100.64/10`. The homelab case
   legitimately wants LAN hosts, so they should be refused unless the
   destination opts in. The opt-in could be an append-only field on
   `AllowedDestination` or a policy-level flag. Record the choice in
   `docs/architecture/network-policy.md`.
4. **Refusals are audited.** A refusal appends a `network.*` reason string
   (append-only, per invariants §Sandboxing) and is audited like any other
   policy deny.
5. **Catch mistakes at write time.** `DnsHostPattern::parse` should reject a
   bare IP literal in the always-deny set, so the error shows up when the
   grant is written rather than when the proxy dials.

## Tests

- A table-driven twin over the deny set, including IPv4-mapped forms.
- A resolver-injected test in which an allow-listed name resolves to
  `169.254.169.254`. It must be refused and audited with the new reason.
- A discrimination proof: splice out the filter and the test fails.

## References

- `future/0013`: MITM is refused.
- `future/0096`: the refusal reaches the workload as a bodiless 403.
- `future/0083`: egress sizing.
