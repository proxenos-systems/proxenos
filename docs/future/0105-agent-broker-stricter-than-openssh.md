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
> its name is refused with `SSH_AGENT_EXTENSION_FAILURE` (28) where OpenSSH
> ignores them — the recognized extension's body failed; a malformed name
> still answers `SSH_AGENT_FAILURE` (5); (6) an SSHSIG request on
> a connection that has a verified session-bind is refused
> (`bound_connection_non_userauth`) where OpenSSH keys the decision on the
> KEY's constraints — no real flow reaches it (`ssh-keygen -Y sign` opens a
> fresh connection). The grammars' envelopes add six more, each a refusal
> OpenSSH's `ssh-agent.c` (`V_10_3_P1`) does not make: (7) bytes after a
> `SIGN_REQUEST`'s `flags` word are refused (`process_sign_request2` never
> checks what remains); (8) the to-be-signed session id is capped at 128
> bytes; OpenSSH bounds only the BIND ids it records and incorrectly
> acknowledges an over-limit bind with SUCCESS (the item-8 note below).
> On a bound connection an over-cap id also fails destination resolution,
> but on an unbound
> connection this cap independently refuses it, including when a hostbound
> blob alone proves the destination; (9) the userauth `user` must be
> non-empty UTF-8 with no NUL (`sshbuf_get_cstring` tolerates a terminal
> NUL and any bytes); (10) the blob's `pkalg` must name the requested
> key's own algorithm: an `ssh-rsa` key by `ssh-rsa`, `rsa-sha2-256` or
> `rsa-sha2-512`, every other key by exactly its own name — OpenSSH compares key
> TYPES, so there an ECDSA key signs a blob naming another curve; (11) bytes after a
> session-bind's `is_forwarding` are refused (`process_ext_session_bind`
> has no leftover check); (12) an empty bind session id is refused
> (OpenSSH checks only the upper bound, and `sshkey_verify` would verify a
> signature over nothing). Two more came later: (13) `user` and
> `namespace` hold only characters that the grant format can render
> (gortyn/3.2); (14) a session-bind signature by an RSA host key counts
> only from 2048 to 4096 bits (`future/0106`). Checks (1)–(2) and (5)–(6)
> landed at gortyn/3.1's first session; (3) and (4) at its second;
> (7)–(12) were built with the grammars and named here at its third, the
> review round (`docs/prds/gortyn/phase-3-code-security-review.md`, C11).
> **Trigger:** a client refusal in the 3.4 dogfood whose audit reason is
> one of `reserved_not_empty`, `unsupported_flags`, `user_too_long`,
> `namespace_too_long`, `identities_malformed` (with trailing bytes),
> `extension_malformed` on a `query`, `bound_connection_non_userauth`,
> `malformed`/`wire` on a `SIGN_REQUEST`, `session_id_too_long`,
> `bind_session_id_too_long`,
> `invalid_user`, `invalid_namespace`, `algorithm_key_mismatch`,
> `bind_malformed`,
> `bind_signature_unsupported` (by an RSA key outside 2048 to 4096 bits),
> or `bind_session_id_empty` — read this entry before treating it as a
> bug.

Item 8 also records a bind-limit reply difference, verified in
`process_ext_session_bind` at `V_10_3_P1` and master snapshot `7fe3b24`.
Once its four fields parse, `r` is zero. The over-128-byte branch jumps to
`out` without changing it, and `return r == 0 ? 1 : 0` makes
`process_extension` answer SUCCESS (6). The signature was not verified and
no bind was recorded, although `session_bind_attempted` was set. For example,
a valid Ed25519 host-key blob, 129 bytes of session id, an empty signature
string and forwarding byte 0 receive that acknowledgement on a fresh
unlocked OpenSSH connection. The broker refuses 28 /
`bind_session_id_too_long`, remains unbound and untainted, and can verify a
later in-limit bind. This is part of the existing session-ID item, not a
check of its own. Mirroring the acknowledgement would falsely report a
successful bind without establishing a destination; the refusal is retained.

## What would loosen each, and what it would cost

| # | Check | Loosening | Cost |
|---|---|---|---|
| 1 | SSHSIG `reserved` empty | accept and forward any `reserved` | free bytes inside a payload the operator's key signs; the SSHSIG spec reserves them for FUTURE meaning |
| 2 | `flags` ∈ {2, 4} for RSA, 0 otherwise | accept 0 on RSA (SHA-1) or any bits | SHA-1 signatures over sandbox-authored bytes; OpenSSH's own client refuses `ssh-rsa` since 8.8 |
| 3 | `user`/`namespace` ≤ 128 bytes | raise or drop the bound | audit rows carry unbounded sandbox text; a grant still cannot name it |
| 4 | identities answer parsed whole | ignore trailing bytes | an upstream agent's malformed reply passes silently; nothing legitimate produces one |
| 5 | `query` has no body | ignore trailing bytes | OpenSSH-identical; a client sending them is not OpenSSH |
| 6 | SSHSIG refused on a bound connection | resolve to "no destination" | identical to OpenSSH for unconstrained keys; loses one defense-in-depth arm no flow exercises |
| 7 | `SIGN_REQUEST` parsed to its last byte | ignore bytes after `flags` | a request the operator's key signs carries bytes nothing parsed; nothing legitimate produces them |
| 8 | to-be-signed session id ≤ 128; over-cap binds refuse 28 | userauth: check emptiness only; bind: mirror the success acknowledgement without recording a bind | over-cap userauth requests on unbound connections reach the grant check, with a hostbound destination or no destination; bound connections still refuse a session-id mismatch; acknowledging an over-cap bind would falsely report success without a destination |
| 9 | `user` non-empty UTF-8, no NUL | accept OpenSSH's cstring | an empty or NUL-terminated user reaches the grant match and the audit row; `any_user` admits it blind |
| 10 | `pkalg` names the key's own algorithm; for an RSA key any of its three names | compare key types, as OpenSSH | an ECDSA key signs a blob naming another curve — a signature the server would refuse, over bytes the sandbox chose |
| 11 | session-bind parsed to its last byte | ignore bytes after `is_forwarding` | a bind the broker verified carries bytes it never read; OpenSSH-identical; a client sending them is not OpenSSH |
| 12 | bind session id non-empty | accept an empty id | a "verified" destination whose proof is a signature over nothing; the to-be-signed id can never match it anyway |
| 13 | `user` and `namespace` use the grant format's renderable-scalar rule (gortyn/3.2, review C21 handoff) | accept control, bidi-format and line/paragraph separator scalars | `any_user` can admit text no explicit grant field can carry; parsed audit metadata can alter how its surrounding row renders |
| 14 | a session-bind signature by an RSA host key counts only from 2048 to 4096 bits | take `ssh-key` 0.7's own range, 1024 to 8192 | a key under 2048 bits proves a destination; OpenSSH's own lower limit is 1024, and it allows up to 16384; the range stays by decision, see `future/0106` |

Every one of these is a refusal, never an acceptance: loosening can only
widen what the operator's key signs, so each stays until a real client
proves a need.
