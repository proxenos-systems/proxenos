# future/0105 — the agent broker's stricter-than-OpenSSH checks, recorded for the dogfood

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. gortyn/3.1's protocol core makes every check
> OpenSSH's agent makes on a destination-constrained key on EVERY key, and
> adds a small, named set of checks OpenSSH does not make. Each exists
> because the parser is the attack surface (phase-3 PRD gate G2) and the
> to-be-signed bytes are what the operator's key ends up signing; each is
> recorded here so that a refusal a real client trips during the gortyn/3.4
> dogfood is recognised as a deliberate strictness, not a defect — and so
> the loosening, if one is ever warranted, is a one-line decision with its
> reasoning already written. The set: (1) SSHSIG `reserved` MUST be empty
> (`PROTOCOL.sshsig` says "ignore"; every producer writes empty; free bytes
> inside a signed payload are what the grammar exists to refuse); (2) the
> `SIGN_REQUEST` `flags` word is constrained — an `ssh-rsa` key must ask for
> `rsa-sha2-256` (2) or `rsa-sha2-512` (4), every other key type must send
> 0 — because OpenSSH's agent answers any other value on an RSA key with a
> SHA-1 `ssh-rsa` signature over sandbox-shaped bytes, and no modern
> client sends one; (3) the userauth `user` and the SSHSIG `namespace`
> are refused above `proxenos_grants::binding::BINDING_MAX_STRING_BYTES`
> (128 bytes) — a grant cannot NAME a longer one, so the bound refuses
> nothing a grant could authorize by name, only what `any_user` would admit
> blind, and every audit row the daemon later writes from the parsed
> context is bounded where it enters (the `gate_reason` rule); (4) the
> `SSH_AGENT_IDENTITIES_ANSWER` an upstream agent returns is parsed to its
> last byte — trailing bytes after the last `(blob, comment)` pair are
> refused where OpenSSH's `ssh_fetch_identitylist` would read `nkeys`
> pairs and ignore the rest; (5) a `query` extension carrying bytes after
> its name is refused where OpenSSH ignores them; (6) an SSHSIG request on
> a connection that has a verified session-bind is refused
> (`bound_connection_non_userauth`) where OpenSSH keys the decision on the
> KEY's constraints — no real flow reaches it (`ssh-keygen -Y sign` opens a
> fresh connection). Checks (1)–(2) and (5)–(6) landed at gortyn/3.1's
> first session; (3) and (4) at its second.
> **Trigger:** a client refusal in the 3.4 dogfood whose audit reason is
> one of `reserved_not_empty`, `unsupported_flags`, `user_too_long`,
> `namespace_too_long`, `identities_malformed` (with trailing bytes),
> `extension_malformed` on a `query`, or `bound_connection_non_userauth` —
> read this entry before treating it as a bug.

## What would loosen each, and what it would cost

| # | Check | Loosening | Cost |
|---|---|---|---|
| 1 | SSHSIG `reserved` empty | accept and forward any `reserved` | free bytes inside a payload the operator's key signs; the SSHSIG spec reserves them for FUTURE meaning |
| 2 | `flags` ∈ {2, 4} for RSA, 0 otherwise | accept 0 on RSA (SHA-1) or any bits | SHA-1 signatures over sandbox-authored bytes; OpenSSH's own client refuses `ssh-rsa` since 8.8 |
| 3 | `user`/`namespace` ≤ 128 bytes | raise or drop the bound | audit rows carry unbounded sandbox text; a grant still cannot name it |
| 4 | identities answer parsed whole | ignore trailing bytes | an upstream agent's malformed reply passes silently; nothing legitimate produces one |
| 5 | `query` has no body | ignore trailing bytes | OpenSSH-identical; a client sending them is not OpenSSH |
| 6 | SSHSIG refused on a bound connection | resolve to "no destination" | identical to OpenSSH for unconstrained keys; loses one defense-in-depth arm no flow exercises |

Every one of these is a refusal, never an acceptance: loosening can only
widen what the operator's key signs, so each stays until a real client
proves a need.
