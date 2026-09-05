# proxenos-ssh-agent-broker

The ssh-agent protocol core of gortyn/phase-3 — the sandbox door
([PRD](../../docs/prds/gortyn/phase-3-ssh-agent-brokering.md)), minus every
socket.

proxd materializes an `SSH_AUTH_SOCK` inside each sandbox and brokers its
traffic to the operator's real agent (ssh-agent, Secretive, 1Password —
anything speaking the protocol), refusing what the PRD's allow-list forbids
and checking every signature request against the seat's `ssh-signing` grants
through the one shared verify path in `proxenos-grants`. This crate is the
broker's protocol and policy core. It performs no I/O, holds no key, and
depends on no other workspace crate's daemon types; the daemon door
(gortyn/3.2) drives it over bytes, and the same bytes drive its proptest twin
and its cargo-fuzz targets.

The parser is the attack surface (PRD gate G2). That is why the framing and
every grammar are written here rather than taken from a dependency — a codec
that can only represent the three permitted request types cannot be talked
into representing an ADD_IDENTITY — and why `ssh-key` is used for exactly the
cryptography (parsing a host key, verifying a signature over a session id)
and nothing else.

## What lives here

| Module | Item | Job |
|---|---|---|
| `wire` | — | RFC 4251 `byte`/`uint32`/`string` reader; trailing bytes refused |
| `framing` | P3-1 | `uint32 length \|\| type \|\| contents`; the 256 KiB ceiling judged from the header alone; zero/over-ceiling fatal, truncation reported at close; frame bodies zeroize on drop |

Later gortyn/3.1 commits add the message allow-list, the to-be-signed
grammars, the session-bind verifier and its taint, the identities filter, the
verdict adapter, the fake upstream, and the generators shared by the proptest
twin and the fuzz targets.

## Deviations from OpenSSH, named

- None yet in the framing: the ceiling is OpenSSH's `AGENT_MAX_LEN`, and
  both header faults close the connection exactly as `process_message`
  returning -1 does.

## Testing

One integration binary (`tests/integration/main.rs`; `docs/future/0024`)
holds the `*_table` twins (deterministic, the reliable mutant-killers) and the
`*_proptest` twins (1024 cases; `PROPTEST_CASES=N` overrides). Author-side
integrity sweeps, never in `gate.sh`:

```sh
panoptest check integrity-file --param file=crates/proxenos-ssh-agent-broker/src/framing.rs
panoptest check integrity-ssh-agent-broker      # the whole crate
```
