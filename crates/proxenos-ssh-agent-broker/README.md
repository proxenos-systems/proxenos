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
| `wire` | — | RFC 4251 `byte`/`uint32`/`string` reader and writer; trailing bytes refused |
| `framing` | P3-1 | `uint32 length \|\| type \|\| contents`; the 256 KiB ceiling judged from the header alone; zero/over-ceiling fatal, truncation reported at close; frame bodies zeroize on drop |
| `fingerprint` | — | `SHA256:` + 43 unpadded base64 over the raw blob — what `ssh-add -l` prints and a grant names |
| `hostkey` | — | a server host key as both destination channels carry it: five plain algorithms parsed canonically (ECDSA points validated on their curve), certificates / FIDO / DSA refused typed, Ed25519 small-order keys refused; signature verification with two refusal classes (cannot check vs does not verify), Ed25519 strict; the four-way `HostKeyError` audit split |
| `tbs` | P3-3 | the to-be-signed grammars: `SIGN_REQUEST` split, the flags rule, userauth (`publickey` / hostbound) and SSHSIG parsed to the last byte, every OpenSSH check plus the named stricter ones (`docs/future/0105`), the 128-byte user/namespace bound among them |
| `generators` | feature | structured inputs (`Arbitrary`), encoders, test keys, the mutation layer — the proptest twin's and the fuzz targets' one generator set |
| `session_bind` | P3-4 | `session-bind@openssh.com`: the four fields, the pinned refusal order, the forwarding taint, at most one verified bind per connection, the last attempt kept for audit; the sign-time destination rule joining bind and blob (`bound_by`) |
| `verdict` | P3-6 | the verdict adapter: an owned `SignContext` built from the to-be-signed blob (its strings already bounded where `tbs` parsed them), `sign_kind()` filling `proxenos_grants::SignKind` for the daemon's door (never a `ClassOperation`), the resolved destination filled by the connection |
| `connection` | P3-7 | the sans-I/O driver: `push`/`finish`/`next(&Coverage)` yielding a `Step` (a reply, or an identities/sign effect holding `&mut Connection` so one effect is outstanding at a time — request/reply, as an OpenSSH client is), every step carrying an audit `Record`; the two append-only reason/detail vocabularies |
| `message` | P3-2 | the allow-list as a total function over the type byte: 11/13/27 handled, ten defined types (the SSH1-era 9 that `ssh-add -D` still sends included) and every undefined byte refused by name; the `session-bind@openssh.com` / `query` name sub-list; the reply frames incl. the local `query` answer |
| `identities` | P3-5 | the identities filter: the upstream `IDENTITIES_ANSWER` parsed to its last byte (count judged first, OpenSSH's 2048 cap), covered keys kept with EVERY comment rewritten to the fingerprint, certificates withheld and counted, the advisory posture listing what enforcement would withhold; `Coverage` is the daemon-derived covered-key set + posture + (gortyn/phase-6) an optional human-in-loop half the LOCAL door fills: at an enforcing posture the listing then runs in three tiers (standing only, mixed, allowance only; upstream order within a tier) and an allowance-covered key's comment carries the fixed approval pointer after its fingerprint; the tenant and the forwarding door pass none, so their answers keep upstream order and plain fingerprints |

`fingerprint` also carries the string door, `Fingerprint::parse`, for the
grant strings the daemon holds: the grammar is `proxenos-grants`' own
(`SHA256:` + 43 unpadded standard-alphabet characters, final low bits zero),
pinned equal through the grants crate's public `Binding::validate`.

The `generators` module also carries the driver's test fixtures — a fake
upstream agent, the `Rig` that drives a `Connection` against it, the `Op`
grammar and the `assert_invariants` contract the proptest twin and the S2b
fuzz targets share. The daemon door (gortyn/3.2) is the driver's other, and
only production, consumer; the crate performs no I/O and holds no key.

## Deviations from OpenSSH, named

- Framing: none — the ceiling is OpenSSH's `AGENT_MAX_LEN`, and both header
  faults close the connection exactly as `process_message` returning -1 does.
- Allow-list: reply codes follow OpenSSH master (post-10.3); stricter
  grammar refusals are named below. The ordinary `query` answer also
  differs from the 10.3 release's. `query` and code 28 landed in 10.3
  (≤ 10.2 answers 5 to both): an unknown request
  type or an unsupported extension name answers `SSH_AGENT_FAILURE` (5) as
  `process_message` / `process_extension` do; a supported extension that
  fails answers `SSH_AGENT_EXTENSION_FAILURE` (28) as `send_status_generic`
  does. The 10.3 release's own `ssh-agent.c` (tag `V_10_3_P1`) answers
  `query` with TWO frames — `process_extension` calls `send_status_generic`
  unconditionally after `process_ext_query`, so a spurious
  `SSH_AGENT_SUCCESS` follows the answer; master's `replied` flag sends one.
  The broker sends ONE frame, master's, and the oracle is `ssh-agent.c`
  (`V_10_3_P1` everywhere the two agree, master for `query`), never a
  recording of an installed agent. What differs is the set: ten defined
  request types OpenSSH serves are refused here by construction (PRD
  decision 2), and `query` is answered by the broker, never forwarded
  upstream. A `query` carrying bytes after its name is refused with 28 where
  OpenSSH would ignore them. A malformed name still answers 5: the name
  must identify a supported extension before its body can fail with 28.
- To-be-signed: every check OpenSSH's agent makes on a destination-constrained
  key is made on every key, and the stricter ones are named, every one a
  refusal (the whole set with its loosening cost: `docs/future/0105`).
  SSHSIG's `reserved` MUST be empty (`PROTOCOL.sshsig` says ignore it; every
  producer writes empty; free bytes inside a signed payload are what the
  grammar exists to refuse). The `flags` word is constrained — an `ssh-rsa`
  key must ask for `rsa-sha2-256` (2) or `rsa-sha2-512` (4), any other key
  must send 0 — because OpenSSH's agent answers other values on an RSA key
  with a SHA-1 `ssh-rsa` signature. The userauth `user` and the SSHSIG
  `namespace` are bounded at 128 bytes (a grant cannot name a longer one).
  Since gortyn/3.2 both also use the grant format's renderable-scalar rule:
  control characters, bidi format controls and line/paragraph separators
  refuse before entering an audit row, including under `off`.
  The envelope is parsed to its last byte: bytes after a `SIGN_REQUEST`'s
  `flags` word are refused (`process_sign_request2` never looks). The
  userauth `user` must be non-empty UTF-8 with no NUL (`sshbuf_get_cstring`
  tolerates a terminal NUL and any bytes). The blob's `pkalg` must name
  the requested key's own algorithm: an `ssh-rsa` key by `ssh-rsa`,
  `rsa-sha2-256` or `rsa-sha2-512`, every other key by exactly its own
  name — OpenSSH compares key TYPES, so there an ECDSA key signs a blob
  naming another curve. The
  to-be-signed session id is capped at 128 bytes; OpenSSH bounds only the
  BIND ids it records (with the acknowledgement anomaly described below).
  On a bound connection an over-cap id also fails destination resolution;
  on an unbound connection this cap independently
  refuses it, including when a hostbound blob alone proves the destination.
  Certificates are refused typed wherever a key blob appears (the requested
  key, the blob's public key, a host key): OpenSSH fingerprints a certificate
  as the key it certifies, so a raw-blob hash would silently match no grant;
  the certified key is the growth path.
  RSA host keys verify only with `rsa-sha2-256/512` signatures; a SHA-1
  `ssh-rsa` signature is "cannot check", distinct from "does not verify".
  So is any signature by an RSA key outside 2048 to 4096 bits: OpenSSH's own
  lower limit is 1024, and it allows up to 16384.
- Session-bind: `is_forwarding` is any nonzero byte, as OpenSSH reads it, and
  a forwarding bind is refused AND taints the connection — OpenSSH records
  it and serves the forwarded channel; here a sandbox never re-forwards its
  brokered agent (PRD decision 2). Any second bind on a bound connection is
  refused, identical or not, exactly as OpenSSH's "previously bound for
  authentication attempt". Two grammar checks are stricter: bytes after
  `is_forwarding` are refused (`process_ext_session_bind` has no leftover
  check), and an empty session id is refused (OpenSSH checks only the upper
  bound, and `sshkey_verify` would verify a signature over nothing). For an
  over-128-byte id, both inspected OpenSSH sources (`V_10_3_P1` and master)
  leave `r` zero after parsing and return SUCCESS (6) without verifying the
  signature or recording a bind; only the attempted-bind flag changes.
  The broker instead refuses 28 / `bind_session_id_too_long`; a fresh
  connection remains unbound. This reply difference belongs to the existing
  session-ID item 8 in `docs/future/0105`, not an additional check. A bind
  that fails leaves the connection UNBOUND
  rather than poisoned — OpenSSH's `session_bind_attempted` is deliberately
  not mirrored, since the identities answer is filtered by grant coverage and
  `allow_unbound_destination` already governs a never-bound client. A failed
  bind here answers `SSH_AGENT_EXTENSION_FAILURE` (28); a tainted
  connection answers `SSH_AGENT_FAILURE` (5) to everything. An SSHSIG request
  on a bound connection is refused — stricter than OpenSSH, which keys on
  the key's constraints; no real flow reaches it.
- Identities: the upstream answer is parsed to its LAST byte — trailing
  bytes after the final `(blob, comment)` pair are refused where OpenSSH's
  `ssh_fetch_identitylist` reads `nkeys` pairs and ignores the rest
  (`docs/future/0105`); the 2048 cap is OpenSSH's own `MAX_AGENT_IDENTITIES`,
  judged from the count word before any pair is read. What the sandbox is
  shown is filtered by grant coverage, never by bind state, in upstream
  order with every comment replaced by the key's fingerprint — except at
  the LOCAL door at an enforcing posture (gortyn/phase-6), where the listing
  runs in three tiers and an allowance-covered key's comment carries the
  approval pointer after its fingerprint; certificate blobs are withheld
  and counted rather than refusing the answer
  (`docs/future/0110`). An empty answer is also what a locked upstream
  returns — the daemon's health line, not the filter, tells them apart.

## Testing

One integration binary (`tests/integration/main.rs`; `docs/future/0024`)
holds the `*_table` twins (deterministic, the reliable mutant-killers) and the
`*_proptest` twins (1024 cases; `PROPTEST_CASES=N` overrides). Author-side
integrity sweeps, never in `gate.sh`:

```sh
panoptest check integrity-file --param file=crates/proxenos-ssh-agent-broker/src/framing.rs
panoptest check integrity-ssh-agent-broker      # the whole crate
```

## Fuzzing

`fuzz/` is the crate's cargo-fuzz package (workspace-excluded; nightly +
libFuzzer + ASan; its own committed `Cargo.lock`). Three targets, each taking
BOTH a raw and a structured reading of one input so the recorded seeds are
meaningful: `framing` (raw bytes through `FrameDecoder`, chunked and whole;
the same bytes wrapped in valid frames, bracketed by bodyless frames, decoded
whole, chunked and across a partial-frame compaction),
`tbs` (a `SIGN_REQUEST` payload through the splitter and the to-be-signed
grammars; `Unstructured` through the generators and a `Mutation`), and
`session_bind` (a whole client connection through the `Rig` against the fake
upstream with the driver invariants I0–I4 asserted — twice, with every sign
allowed: the recorded key covered so the forward and relay arms run against
a fake that lacks it, then the pool only so the sign refuses
`key_not_covered` and the fake sees no 13; `Unstructured` through the `Op`
grammar). The seed corpus under `fuzz/corpus/<target>/` is extracted
from `tests/vectors/` — every recorded frame, the eleven recorded
`SIGN_REQUEST`s, every client→agent connection stream — and pinned by
`fuzz_seeds_table` (nextest): a re-recording without a re-extraction fails
the gate. The framing target and its table/property twins compile the same
`framing_checks.rs`: even empty or malformed raw input must also decode a
valid stream, and ceiling-sized payloads exercise compaction with exactly
`MAX_FRAME_LEN + 4 - 1` live bytes. Wrapping adds framing overhead only; it
does not pad small inputs to the ceiling. Everything runs through
`scripts/fuzz.sh`, the one home of the two
pins (the nightly date and the cargo-fuzz version, which preflight enforces):

```sh
scripts/fuzz.sh preflight                 # nightly, the pinned cargo-fuzz, the lock
scripts/fuzz.sh replay session_bind       # every committed seed once
scripts/fuzz.sh explore tbs 600           # libFuzzer for 600 s (1..1500)
scripts/fuzz-sh-table.sh                  # the script's own table (a fake cargo)
panoptest check fuzz-replay               # table + preflight + the three replays
```

`replay` judges libFuzzer's exit status before it looks for the seed-count
line (a crash on the empty-input probe is a crash, never a count fault) and
counts seeds the way libFuzzer does — symlinks in, zero-length files and
dot-directories out — so a committed 0-byte seed or a `.gitkeep` never turns
a clean replay red.

A finding lands in this crate's `fuzz/artifacts/<target>/` (gitignored):
reproduce it from the repository's root with
`cargo +<nightly> fuzz run --fuzz-dir crates/proxenos-ssh-agent-broker/fuzz
<target> crates/proxenos-ssh-agent-broker/fuzz/artifacts/<target>/<crash-…>`,
minimize it into `corpus/` beside a twin table case.
Explore runs write new inputs into `corpus/` — run them after staging and drop
what they wrote. Under panoptest an instrument fault (the nightly not
installed, a stale lock, an empty corpus, a build error) reads
`instrument_error`, and a finding reads VIOLATED: the fuzz suites' `declared`
parser reads the counts `scripts/fuzz.sh` writes (its header).

CI runs the same script: the `fuzz` job in `.github/workflows/ci.yml` replays
the three seed corpora (plus stable rustfmt and nightly clippy on the fuzz
package) behind a change filter on the lane's paths, and
`.github/workflows/fuzz-explore.yml` explores each target for 600 s weekly
and on dispatch, uploading `fuzz/artifacts/` when a run finds something.
