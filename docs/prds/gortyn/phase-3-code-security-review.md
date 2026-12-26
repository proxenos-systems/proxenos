# gortyn/3.1 code security review — 2026-09-06

> **Status:** recorded, **40 adjudicated clusters, 32 addressed** across seven
> commits on `gortyn/3.1-protocol-core` (PR #299). A multi-agent security
> review of the ssh-agent protocol core code-complete — the new crate
> `proxenos-ssh-agent-broker` and its `fuzz/` package, ten commits
> `e67e9ea..d7b5043` against `main` — run **before the merge**, because the
> merge freezes the reason/detail vocabularies and the driver API the
> gortyn/3.2 daemon door is built against. Twelve finder lenses, each
> candidate handed to an adversarial refuter and an exploit-scenario builder:
> 27 confirmed, 11 disputed, 2 refuted. One finding is a secret-exposure
> defect (C01); the largest class is tests that are green but structurally
> unable to see their own property.
>
> **Read with:**
> [`phase-3-ssh-agent-brokering.md`](phase-3-ssh-agent-brokering.md) (the PRD
> the crate implements; its decision-2 forwarding note is one of this round's
> corrections) · [`phase-1-code-security-review.md`](phase-1-code-security-review.md)
> (the precedent this document follows, and the discipline it establishes:
> a fix does not close without a test proved red on the pre-fix code) ·
> [`threat-model-review.md`](threat-model-review.md) (design-level, the grant
> plane) · `crates/proxenos-ssh-agent-broker/README.md` (the module map and
> the named OpenSSH deviations) · `docs/future/0105`–`0110` (the limitations
> filed before this round, excluded from it by the brief).

## What the review covered

The whole of `crates/proxenos-ssh-agent-broker` — twelve source files, ~4,200
lines including the 1,128-line `generators.rs` fixture — plus everything the
crate's correctness rests on rather than only what the diff touches:

| Surface | What was in scope |
|---|---|
| `src/**` | the driver, the three to-be-signed grammars, session-bind, the identities filter, the frame decoder, host-key parse/verify, the allow-list, the verdict types, the RFC 4251 reader/writer, fingerprints |
| `fuzz/**` | three targets, the committed seed corpus, `fuzz/Cargo.toml` and its lock |
| the lane | `scripts/fuzz.sh`, `panoptest.toml`, the CI `fuzz` job, `fuzz-explore.yml` |
| the prose | the crate README, `docs/future/0105`, the phase-3 PRD's locked decisions |

The oracle for every byte-level claim was OpenSSH's `ssh-agent.c` at tag
`V_10_3_P1` and at master, cloned read-only under the session scratchpad and
read rather than recalled — the same rule the crate itself follows.

## Reachability ground truth

**The crate has zero production consumers at this commit**, and the supply
lens established that in both directions: no workspace `Cargo.toml` depends
on it; `cargo tree --edges normal -p proxenos-ssh-agent-broker` contains no
tokio, iroh, `proxenos-kernel`, `proxenos-daemon` or `proxenos-mesh` — only
`proxenos-grants` and, through it, `proxenos-mesh-cert`; and the `generators`
feature that carries the fixtures has no `default` and is reachable only
through the crate's own dev-dependency self-edge.

So nothing found here is runtime-exploitable today, and the review was scoped
by what the merge makes expensive to change instead:

- **The reason/detail vocabularies** become append-only at the merge — the
  audit rows gortyn/3.2 writes carry them. 34 reasons / 42 details after this
  round.
- **The driver API shape** is what the daemon door is written against. A
  defect there costs an edit today and a migration at 3.2.
- **Secret custody**, because the buffer carries a refused `ADD_IDENTITY`'s
  private key whether or not anything is wired: C01 is a defect in the crate
  as it stands, not a prediction about 3.2.

The adjudicators were instructed on that distinction, and it is why several
clusters are graded on what the merge freezes rather than on today's
exploitability.

## Findings

Forty clusters from 52 raw candidates. `Sev` is the **adjudicated** severity;
where a refuter corrected the finder's grade, the finder's is in parentheses.
Adjudicated: **5 medium · 17 low · 18 note** (as first reported: 9 medium ·
20 low · 11 note). By kind: 13 hardening · 13 test-gap · 8 doc-drift ·
3 defect · 3 question.

| Id | Sev | Finding | Disposition | Commit | Pinned by |
|---|---|---|---|---|---|
| C01 | medium | Derived `Debug` on `FrameDecoder`/`Connection`/every pending prints the raw inbound buffer — a pipelined `ADD_IDENTITY`'s private key | fixed: manual redacting `Debug` | `b8ca47a` | `driver_table` Debug row + the decoder's own |
| C02 | low | Deleting the hand-out zeroize survives the whole suite | fixed: in-crate pins | `b8ca47a` | `framing`'s private `tests` module |
| C03 | low | `Vec::drain` compaction leaves a stale image of live bytes in spare capacity | fixed: `copy_within` + zeroize before truncate | `b8ca47a` | `framing` compaction rows |
| C04 | note | `AnswerOverCeiling`'s doc says the overflow cannot happen from a one-frame answer; the fingerprint rewrite makes it | fixed: doc + a row | `d2b77de` | `identities_table` 2048-key row |
| C05 | note | `finish()` is clean when a partial frame sits behind an undrained complete one | refuted (documented decoder contract); precondition restated on `Connection::finish` | `0d9f4f0` | `framing_table::finish_is_clean_…` |
| C06 | medium | `names_key`'s `rsa-sha2-256` / `ssh-rsa` arms untested; a `starts_with` weakening also survives | fixed: rows | `d2b77de` | `tbs_table` RSA-name rows |
| C07 | note (low) | A non-canonical RSA user-key blob is fingerprinted as the sandbox chose | not a finding: raw-blob fingerprinting is the documented fail-closed design | — | — |
| C08 | note (medium) | Key-construction failures audited as `bind_signature_invalid` | not a finding: the RSA half is `docs/future/0106`; the off-curve half is closed by C09 | (`4af4d7c`) | — |
| C09 | low | ECDSA host keys admitted compressed or off-curve; the canonical re-encode guard cannot see it | fixed: point judged at parse | `4af4d7c` | `tbs_table::ecdsa_host_key_points_…` |
| C10 | low (medium) | PRD decision 2 says a forwarding bind answers `SSH_AGENT_FAILURE` (5); the crate answers 28 | fixed: PRD corrected in place, dated | `f179163` | `driver_table` `[0,0,0,1,28]` + vectors |
| C11 | low (medium) | Six stricter-than-OpenSSH refusals named in neither the README's list nor `future/0105`'s set | fixed: 0105 (7)–(12) + README | `f179163` | the tables that already pin each refusal |
| C12 | low | "Coverage read fresh at `answer()`" is a settled decision the suite cannot discriminate | fixed: two coverages, one withheld | `d2b77de` | `driver_table` coverage-at-answer row |
| C13 | medium | The forwarded `SIGN_REQUEST` bytes are never compared to the client's frame | fixed: byte-identity row + a fake that records the type byte written | `d2b77de` | `driver_table` forward-identity row |
| C14 | medium | Record completeness on the three upstream exits is unpinned | fixed: every-exit row | `d2b77de` | `driver_table` upstream-exit rows |
| C15 | low | `Record.advisory` is never asserted and is `false` on every `Reply` step | fixed: the posture stamped on every record | `0d9f4f0` | `driver_table` every-row-kind row |
| C16 | note (medium) | An abandoned in-flight effect is silent — no reply owed to the sandbox, no record to the daemon | refuted at medium (the `grant.allowed` row precedes `allow()`); fixed anyway with a `Drop` poison | `0d9f4f0` | three abandon + three resolve rows |
| C17 | medium | The frozen vocabularies are pinned only as literal lists checked against themselves | fixed: `TbsError::as_str`, the lists pinned as the enums' union | `409d3d8` | `every_as_str_string_is_read_from_its_enum_…` |
| C18 | low | A destination-refused SIGN row records `key_covered = true` for a key no grant covers | fixed: coverage read once, before step 3 | `0d9f4f0` | `driver_table` covered/uncovered pair |
| C19 | note (low) | The API does not structurally prevent the daemon naming a destination the crate did not prove | not a finding: the hostbound blob's host key is a co-equal proof (PRD decision 3, grants' own contract) | — | — |
| C20 | note | `SignContext.tainted` can never be `true` through the driver | fixed: the field's doc says so | `0d9f4f0` | — (doc) |
| C21 | note (low) | `user`/`namespace` bounded by length but not by the grant plane's renderable-scalar rule | 3.2 handoff: no row-writer exists yet; the scenario's two sinks do not | — | — |
| C22 | note | The bound session id and the forwarded `SIGN_REQUEST` live in plain `Vec`s | fixed: both `Zeroizing` | `b8ca47a` | the types; `session_bind_table`/`_proptest` |
| C23 | low | The session-bind fuzz target's I1 is a Rig tautology — `allow`/`relay` execute on no committed seed | fixed: every seed driven twice, the script allowing every sign | `67f81ec` | `fuzz_seeds_table` two rigs |
| C24 | low | `replay` consults the seed-count line before the exit status, so a crash reads as an INSTRUMENT fault | fixed: status first | `67f81ec` | `fuzz-sh-table` crash/build-error rows |
| C25 | low | The script's seed count and libFuzzer's disagree on zero-length files, symlinks and dot-directories | fixed: libFuzzer's own rules | `67f81ec` | `fuzz-sh-table` counting rows |
| C26 | note (low) | The cargo-fuzz pin can go stale behind a warm rust-cache | **refuted** (rust-cache hashes every `CARGO*` env into its key); the residual hygiene taken | `67f81ec` | `fuzz-sh-table` unpinned row |
| C27 | note | The framing target decodes no body over ~4 KiB under explore | **refuted**: no lane doc claims otherwise; the only size-dependent branch is the header compare | — | — |
| C28 | note | `explore` accepts 0 seconds (libFuzzer: unbounded) and values above the suite cap | fixed: bounded 1..1500 | `67f81ec` | `fuzz-sh-table` explore rows |
| C29 | low | Bound-session equality: a prefix comparison survives | fixed: prefix + extended rows | `d2b77de` | `session_bind_table` |
| C30 | low | Blob-public-key equality: a prefix comparison survives | fixed: prefix + extended rows | `d2b77de` | `tbs_table` `PublicKeyMismatch` rows |
| C31 | low | The identities effect's upstream-fault arms are never driven; the type-12 check can be deleted | fixed: the fault rows | `d2b77de` | `driver_table` identities-fault rows |
| C32 | note | `verify_strict` → `verify` survives the suite | **known survivor**, recorded, no fix — see below | — | — |
| C33 | low | The docs call `V_10_3_P1` a byte-for-byte oracle for `query`; 10.3's own source sends the spurious SUCCESS | fixed: the bytes are master's, stated as such | `f179163` | — (doc) |
| C34 | note (low) | Type 9 (`REMOVE_ALL_RSA_IDENTITIES`) is served by OpenSSH as remove-all but classified `Unknown(9)` here | fixed: the tenth `ForbiddenKind` | `409d3d8` | `ssh_add_delete_all_sends_19_then_9_…` |
| C35 | note | The PR body claims 42 detail strings; the tree held 41 | fixed: the tree now says 42 | `409d3d8` | the union pin's cardinalities |
| C36 | note | The README module table files the 128-byte bound and the `HostKeyError` split under `verdict` | fixed: re-homed | `f179163` | — (doc) |
| C37 | low | The `libfuzzer-sys` license expression is misquoted (NCSA is conjunctive) | fixed: the comment quotes what `cargo metadata` declares, and preflight checks it | `67f81ec` | `fuzz-sh-table` license row |
| C38 | note | The fuzz package relies on feature unification for `arbitrary`'s `derive` | refuted as a defect, taken as hygiene: the feature is named | `67f81ec` | preflight `--locked` |
| C39 | note | `SigningVerdict::Refuse { reason: String }` vs the typed `DenyReason`, with no parser between them | 3.2 handoff: widen `SigningVerdict`, never add a `DenyReason::parse` | — | — |
| C40 | low | Three plane postures, two states in `Coverage`/`Record`; `off` — the posture 3.2–3.4 runs under — has no representation | 3.2 handoff | — | — |

### The medium five

**C01 — the containers print what the frame redacts.** `Frame` has had a
hand-written redacting `Debug` since the crate was written, pinned by a test;
`FrameDecoder` derived `Debug` over its `Zeroizing<Vec<u8>>`, and `Connection`,
`Step` and all four pendings derive `Debug` over the decoder through a `&mut`,
so every one of them transitively printed the buffer. The sandbox authors
every inbound byte, so pipelining a partial `ADD_IDENTITY` behind a legal
request is entirely within its power, and a `tracing::debug!(?step)` in the
3.2 door would have written the private key into the operator's log — the one
place the zeroize discipline exists to keep it out of. Reproduced with a
scratch program before it was fixed: `format!("{step:?}")` contained the
marker's bytes. The fix is a manual `Debug` on the decoder showing
`buffered`, `consumed` and `fatal` and never a byte, which every derived
`Debug` above it inherits.

**C06, C13, C14, C17 — four green tests that could not see their property.**
The pattern is the same in each: the code is correct against the oracle and
the most plausible weakening of it survives the entire suite. `names_key`'s
`rsa-sha2-256` and `ssh-rsa` alternatives were exercised by nothing (every
RSA fixture used `rsa-sha2-512`), so dropping either arm was invisible — and
would have refused a real client that negotiated `rsa-sha2-256`. The
forwarded `SIGN_REQUEST` was never compared byte-for-byte to the client's
frame, and the fake upstream pushed type 13 unconditionally, so a driver that
forwarded under the wrong type passed. Only one of the four upstream exits
asserted the record's fingerprint and coverage bit. And the reason/detail
vocabularies were pinned as literal lists checked against themselves, so a
renamed or swapped `as_str` arm passed green — the vocabulary that becomes
append-only at this merge was the least discriminated thing in the crate. All
four are now pinned as the enums' union, with the cardinalities the close
text cites.

### Proof

Every fix carries a test proved red on the pre-fix code — the repo's standing
rule, and here the round's own subject matter. Where the mutation is
splice-shaped it was run through panoptest's `discriminate` suite; the run ids
are verbatim in the commit bodies and repeated here:

| Commit | Clusters | Discriminating runs |
|---|---|---|
| `b8ca47a` | C01, C02, C03, C22 | `20260906-174945Z-35773-000000` (derived `Debug` spliced back, both pins red) · `20260906-175002Z-36008-000000` (hand-out zeroize deleted) |
| `4af4d7c` | C09 | `20260906-175504Z-37301-000000` (point check spliced out) |
| `0d9f4f0` | C16, C18, C15 (+ C20, C05 docs) | `20260906-180304Z-40212-000000` (coverage read moved back after step 3) · `20260906-180307Z-40419-000000` (posture stamp removed) · `20260906-180310Z-40638-000000` (`Drop` poison removed) |
| `409d3d8` | C34, C17, C35 | `20260906-180846Z-42231-000000` (two `TbsError` strings swapped, `already_bound` renamed) · `20260906-180849Z-42431-000000` (the type-9 `classify` arm removed) |
| `d2b77de` | C06, C12, C13, C14, C29, C30, C31, C04 | `20260906-181713Z-44008-000000` (forward type byte swapped) · `…-181716Z-44228-000000` (`key_fp` dropped on the exits) · `…-181719Z-44476-000000` (type-12 check deleted) · `…-181724Z-44932-000000` (`rsa-sha2-256` alternative dropped) · `…-181727Z-45159-000000` (pkalg by prefix) · `…-181729Z-45382-000000` (bound session id by prefix) · `…-181732Z-45603-000000` (blob public key by prefix) · `…-181825Z-46195-000000` (keys captured at `next()`) · `…-181829Z-46436-000000` (posture captured) |
| `67f81ec` | C23, C24, C25, C28, C26, C37, C38 | `20260906-183613Z-52080-000000` (the C23 crate mutation, 2 of 2 rows red) · gate `20260906-183640Z-52487-000000` (all five `fuzz-replay` members MET after revert) |
| `f179163` | C10, C11, C33, C36 | docs only — `tracker.mjs lint` clean, rustdoc `-D warnings` green |

Two proofs are not panoptest-shaped and were observed by hand. The new
`scripts/fuzz-sh-table.sh` — 23 rows over the script's own logic, driven
against a fake `cargo`/`rustup` — was run against each pre-fix shape spliced
back one at a time: the old `find -type f` count reddens three rows, the
greps-before-status reddens the crash-on-probe and build-error rows, no time
bounds reddens five explore rows, the dropped pin check reddens one, the
dropped license grep reddens one. And C23's mutation (the coverage pre-check
`if !covered && !coverage.advisory` → `if false`) was additionally observed to
crash the **real** fuzz replay: `scripts/fuzz.sh replay session_bind` failed on
the first seed at I1's `key_covered` clause, with an artifact, reported as
"exited 1" under the new ordering rather than as a seed-count instrument
fault — the two fixes discriminating each other.

## What holds

Beside the forty clusters the finders recorded **191 checked-and-holds
statements** — properties verified against the tree and against the oracle
and deliberately not reported. They are the review's coverage record, and
they are what makes the finding list legible: by lens, docs 25 ·
discriminance 22 · session_bind 18 · fuzz 18 · supply 16 · framing 15 ·
tbs 14 · secrets 14 · driver 13 · verdict 13 · consumer 12 · identities 11.
The load-bearing ones:

**The reply bytes are the oracle's.** Unknown request type → 5
(`process_message`'s default arm), unsupported extension *name* → 5, a
supported extension that fails → 28, and `query` answered locally in ONE
frame — checked at both `V_10_3_P1` and master, and the one place they differ
(10.3's own `process_extension` sends a trailing SUCCESS, master's `replied`
flag does not) is C33's doc correction, not a behaviour change.

**The ceiling and the header discipline.** `declared(header) > MAX_FRAME_LEN`
matches `msg_len > AGENT_MAX_LEN` with the same inclusive boundary; nothing is
allocated from the claimed length before the body arrives (a 4 GiB claim
leaves `buffered() == 4`); both header faults are sticky across `push`,
`next_frame` and `finish`, and `push` refuses to append after a fault, so a
driver that ignores the error cannot grow the buffer.

**No I/O, no logging, anywhere.** A grep for `tracing`/`log::`/`println!`/
`eprintln!`/`dbg!`/`std::{io,fs,net,env}` over `src/` and the fuzz targets
returns zero hits, and the crate has no `tracing` or `log` dependency — which
is what bounded C01 to a future-consumer hazard rather than a live leak.

**Taint order is observable.** `tainted` is judged before `classify`, pinned
against a tainted connection carrying type 17, type 200, an unsupported
extension and a malformed SIGN — all four read `tainted`.

**Destination resolution matches the PRD.** Hostbound-alone resolves to
`Hostbound`; a verified bind with a matching session id resolves to the bind;
both present must agree; the session-id mismatch is judged first; SSHSIG is
never a destination and is refused on a bound connection. `sign_kind()` fills
`dest_hostkey_fp` only from the resolved destination, never from
`hostbound_fp` — the discipline C19 asked to make structural.

**One outstanding effect, enforced by the borrow.** The exact loop shape 3.2
will write compiles, and a second `next()` while a pending is alive does not —
pinned by the `compile_fail,E0499` doctest and its positive twin. Forwarding
on a deny is structurally resisted: `deny` returns only `(failure(), Record)`
and the request payload is private, so the daemon has no upstream bytes to
write without re-framing the sandbox's raw input itself.

## Not findings, and what 3.2 inherits

Six clusters were recorded without a code change, each for a stated reason:

- **C07** — a non-canonical RSA user-key blob hashes to a fingerprint no
  grant carries. That is the documented design (`fingerprint.rs` commits to
  hashing the blob exactly as the wire carried it, and names this
  consequence: fail-closed by construction, never by a special case), and the
  reviewer conceded no gain under enforcement.
- **C08** — the RSA half is `docs/future/0106` verbatim, already filed with
  its measurement, its trigger and its fix shape, and excluded from this round
  by the brief; the off-curve ECDSA half is closed by C09's parse-time check.
- **C19** — refuted on the PRD's own text: a
  `publickey-hostbound-v00@openssh.com` blob's host key and a verified
  `session-bind` are **co-equal** cryptographic
  proofs of a destination, so a daemon filling `dest = hostbound_fp` would be
  naming the one host at which that signature could ever verify. The crate's
  stricter ordering discipline stays documentary.
- **C27** — refuted: no lane document claims explore produces ceiling-sized
  bodies, and the decoder has exactly one size-dependent branch, which four
  bytes reach.
- **C26** — refuted on how `Swatinem/rust-cache` builds its key (it hashes
  every environment variable whose name starts with `CARGO`, so the pin was
  never absent from the key). The residual hygiene the refuter named was taken
  anyway: one home for both pins, and preflight refuses a cargo-fuzz that is
  not the pinned version rather than merely a missing binary.
- **C38** — refuted as a defect (feature unification is not a correctness
  hazard here); the feature is named explicitly as hygiene.

Three become gortyn/3.2's, recorded here so they are not rediscovered:

1. **C21 — a renderable-scalar rule for `user`/`namespace`.** `text()` admits
   any non-empty, NUL-free UTF-8 string of at most 128 bytes; a grant's
   `users`/`namespaces` members are additionally refused by
   `grant_v1_string_has_allowed_scalars` (C0/C1 controls, U+2028/9, format
   and default-ignorable characters). So the crate can carry text no grant
   could ever equal. It is a handoff and not a finding because the scenario's
   sinks do not exist: today's `grant.denied` row carries no sandbox text at
   all, the Grants pane is the tag-99 installed-set read and not an audit
   renderer, and the `agent.*` kinds are 3.2's. The rule belongs at the door
   that first writes one of those rows.
2. **C39 — the deny door's type.** `signing_verdict` yields
   `Refuse { reason: String }`; the crate's only deny door takes a typed
   `DenyReason` with no parser between them. The right fix is to widen
   `SigningVerdict` to carry the typed reason (the string stays derivable).
   The failure mode to foreclose is the other one: a `DenyReason::parse` added
   to satisfy the existing door would un-freeze the vocabulary this round just
   pinned.
3. **C40 — the third posture.** `Coverage`/`Record` model enforcing vs
   `audit`; the plane has `off`/`audit`/`on`, and `off` is the posture
   gortyn/3.2's G1 and the 3.4 dogfood actually run under. The only in-API
   fit is `advisory: true`, which records `off` as `audit` in every row that
   3.4's counts will read. Whether that is a three-state on `Coverage`/`Record`
   or an `off` bypass outside both the crate and the door is 3.2's decision,
   but it is cheaper before the API freezes than as a column reinterpretation
   after.

## The known survivor

**C32 — `verify_strict` → `verify` survives the suite, and no test can kill
it.** The Ed25519 bind path uses `verify_strict` (the mesh-cert precedent).
The two equations differ in exactly two refusals: `R` must decompress, and
neither `R` nor `A` may be small-order. A small-order `A` is already refused
at `HostKey::parse` by the identical predicate, pinned by three tables, so the
only reachable difference is a small-order `R` — which cannot be produced
against a full-order key without the private key. The mutation therefore
survives, and no test that could be written without forging an Ed25519
signature would kill it. Recorded as a **named, understood survivor** rather
than left as an assumed pin: the settled decision stands, and a future reader
who runs a mutation sweep over `hostkey.rs` should expect this one row and
find this paragraph.

## Standing caveats

These caveats describe the original 2026-09-06 round. The independent Codex
follow-up below subsequently examined its fix diff and addressed the absent
external-reader coverage. Codex's own corrections remain available for a
second reader; this follow-up is not a repeated multi-agent sweep.

1. **Pass 2 did not run, and the fixed tree has had no finder sweep.** The
   session hit its agent limit after pass 1. In the gortyn/1.1 precedent pass 2
   — a deliberately different lens over the branch's own security-fix commits
   — was where the round's single candidate came from. Here the fixes are
   1,824 insertions and 337 deletions across 32 files (`366830c..f179163`),
   including a rewritten fuzz target and a new 118-line shell table, and
   **no finder has looked at them**. The repo's
   own rule applies with full force: re-review the fix diff, not just the
   finding.
2. **The completeness critic did not run.** Nothing asked what the twelve-lens
   split missed, which seams between lenses went unowned, or whether any
   artifact the review itself produced is now trusted. Coverage of the seams
   is unassessed.
3. **There was no external pass.** A brief for a non-integrated reviewer was
   written (`.claude/codex-brief-299.md`, self-contained down to the oracle
   paths and the "do not re-report" list) and Codex `exec` refused it twice —
   "flagged for possible cybersecurity risk", exit 1. It was not retried; the
   in-house workflow carried the round alone. Every finding here comes from
   agents sharing one model family, one context and one set of priors.
4. **`docs/future/0105`–`0110` were excluded by the brief and remain open** —
   in particular 0106 (RSA host-key verification confined to 2048–4096-bit
   moduli, fail-closed, with a 3.4 dogfood trigger), which C08 rediscovered
   independently and which this round therefore did not re-examine.
5. **Three items are gortyn/3.2's before its first audit row is written** —
   C21, C39, C40 above. C40 in particular is cheapest before the API freeze
   this merge performs.

## Independent Codex follow-up — 2026-09-07

The independent review started from clean `1e9c1c5`, comparing the branch
with `main = 067bc12`, and prioritized the seven review-round corrections
plus the CI commit. Eleven local commits end at `eb646fd`; subsequent
`e197ba9` changes only audit documentation/comments. The protocol core is
still unwired. The separately drafted daemon integration is not part of
this review or its G2 evidence.

| Commit | Correction | Observed discrimination |
|---|---|---|
| `92eb0bc` | Redact remaining raw-byte Debug surfaces, including forwarded signing requests | Seven new Debug rows failed before the fix: `20260906-201019Z-67760-000000` |
| `0fd5ce6` | Require every G2 criterion exactly once | Expanded self-test failed with the old validator; corrected validator refuses all 21 mutations, `20260906-201743Z-73449-000000` |
| `5b6fb9b` | Match libFuzzer corpus counting for directory links, cycles and unusual filenames | Four shell rows failed before the fix; the real libFuzzer counter corroborated the cases |
| `5a9438f` | Make CI change selection conservative and path-safe | Twelve of 24 YAML table cases failed on the original filter |
| `f34cda7` | Couple vocabulary samples to exhaustive enum cases and nested mappings | A HostKey mapping collapse survived the old suite, then failed `20260906-203659Z-87465-000000`; missing equal-string variant failed `20260906-203747Z-87550-000000` |
| `e18ee52` | Record fresh posture on every failed identities answer | New driver row failed before the fix: `20260906-204140Z-91688-000000` |
| `8523a97` | Correct the documented SID-cap effect on unbound and hostbound-only requests | Removing the cap failed `20260906-204626Z-96324-000000` |
| `cda72a2` | Check the actual CLI arguments received by fake cargo | Removing replay's `-runs=0` passed the old table but failed ten strengthened rows |
| `1cd8191` | Answer 28 for malformed supported-query bodies; retain 5 for invalid/unsupported names | New driver row failed on reply 5 before the fix: `20260907-073157Z-22712-000000` |
| `423952f` | Exercise raw and structured framing for every fuzz input | Raw-only behavior and deleting either pass failed `20260907-074651Z-30827-000000`, `20260907-074957Z-31164-000000`, `20260907-075025Z-31334-000000` |
| `eb646fd` | Document OpenSSH's success-without-bind result for oversized bind IDs; retain refusal | Deleting the cap failed `20260907-075354Z-32676-000000` |

The review also checked compaction with exactly `MAX_FRAME_LEN + 4 - 1`
live bytes, all pending resolution/drop paths, ECDSA canonical coordinates
and valid points on all three curves, the two-rig session-bind assertions,
the OpenSSH parser/verification sources, and stricter checks (7)–(12).
No new arithmetic or point-validation defect was found. Existing
future/0105–0110 limitations, the C32 survivor, and C21/C39/C40's 3.2
handoffs remain unchanged by these commits. No dependency, version, signed
format or reason/detail vocabulary change was introduced (34 reasons,
42 details).

The full workspace gate passed for the completed corrections, with 146
broker tests and separate doctests. Fuzz replay, stable fuzz formatting,
pinned-nightly Clippy, broker all-feature Clippy, shell/CI-filter tables and
the evidence validator self-test passed. Fresh closeout replay gate
`20260907-104957Z-1610-000000` passed all five members: 31 shell rows,
24 CI-filter cases, preflight and 34/11/11 seed replays. Fresh explorations
each ran for at least 600 seconds: framing 4446327 runs /
cov 325, tbs 21746670 / cov 1895, session_bind 48053 /
cov 5133; no crash or timeout artifact. Explorations ran concurrently
in a temporary corpus with the default 4096-byte input limit; the committed
corpus is unchanged. The refreshed G2 record names the tested source pin,
transcripts and the identical current source tree. Historical mutation
sweeps remain attributed to their original runs, not represented as rerun.
Evidence gate `20260907-105327Z-3258-000000` and self-test
`20260907-105327Z-3259-000000` passed; all child output was read. A copy
of the refreshed record with framing cov changed from 325 to 326 was
refused against the real transcript (exit 1); the unmodified record passes.

Limits: this was an independent protocol/fix-diff review with broader
fixture and oracle inspection, not a formal cryptographic audit. It did
not recreate every historical recording or integrity sweep, and did not
exercise native Linux/AVF backends, which are outside this pure crate's
milestone. The completeness critic from the original round was not rerun.

## Method

Run 2026-09-06 as an in-house multi-agent workflow, Claude Fable 5.1
orchestrating: **finders per lens → an adversarial refuter and an
exploit-scenario builder per candidate → adjudication into clusters.** A
candidate stood only where the refuter failed to refute it *and* the exploit
builder wrote the concrete chain; where the two split, the cluster is recorded
as disputed carrying both texts, and the disposition column above says which
way it was taken. **98 agents were planned; 85 ran.**

- **Pass 1 — twelve lenses, all completed:** framing · tbs · session_bind ·
  identities · driver · verdict · secrets · fuzz · discriminance · docs ·
  supply · consumer. 52 raw candidates clustered to 40. Adjudication: 27
  confirmed, 11 disputed, 2 refuted.
- **Pass 2 — did not run** (0 raw, 0 clusters), nor the completeness critic:
  the session reached its agent limit. See caveat 1.
- **The discriminance lens** is the one this repo adds to a conventional
  security review, and it earned its place: seven of the round's clusters are
  a correct check whose most plausible weakening survives the whole suite,
  including the vocabulary pin the merge freezes.
- **The oracle** was read, never recalled: `ssh-agent.c` at `V_10_3_P1` and at
  master, cloned read-only, with `authfd.c`, `sshsig.c`, `sshconnect2.c` and
  `PROTOCOL.agent` beside it. Two findings (C10, C33) are places where a
  document and the oracle disagreed and the code was right; a third (C34) is
  where the refusal was right and its name was not.
- **Every fix carries a test proved red on the pre-fix code**, by panoptest
  `discriminate` where the mutation is splice-shaped and by hand where it is
  not — the run ids and the hand-observed table rows are in the Proof section
  and verbatim in the commit bodies.

The cluster ids, severities and dispositions in this document were re-derived
from the adjudication record rather than taken from any single agent's
summary; the commit mapping and the run ids were re-read from the commits
themselves.

## gortyn/3.2 daemon door — the Codex review round (2026-09-08)

The independent review of the whole door, the network path and the S8
evidence (PR #308, `gortyn/3.2-daemon-door` at `2518747` on `main =
6a9bcfc`; the brief at the worktree's `.claude/codex-brief-308.md`,
correctness-framed, run interactively in the Codex TUI with the brief as
its first message) produced eight signed commits `7c0d1cd..70fac7d`, a
report and a questions file (local, gitignored). Severity as the reviewer
classed it: one High — applicable host-key revocations dropped by the
derived known_hosts; four Medium — an established upstream agent stream
silently reopened after a broken reply, a transient accept fault ending a
sandbox's agent door, read-only state-directory binds un-warned, the
evidence validator's false greens; three Low — the CONNECT reply grammar
and head bound, the refused-port label and the admission order's pin,
issuance wording. No Critical, no arbitrary-signing bypass. Four design
questions were asked and answered in the session and recorded verbatim:
Q1 extend the N12 WARN to read-only state-directory binds, with the
normative-doc correction (ratified at the confirmation pass — a read-only
mount does not prevent `connect(2)`: the kernel's read-only check exempts
socket inodes, and the branch's own G1 rig connects to `agent.sock`
through the read-only control-directory bind); Q2 `recipe_launch` is the
only AUTOMATIC issuer of tag 28 and explicit `IssueCapability` stays;
Q3 fail closed on an opaque hashed revocation; Q4, the counted audit
flag, left for the maintainer.

The confirmation pass (S9b, the same day) re-read every production diff,
re-observed every cited discriminate run from the local panoptest store
(each MET with the stated red count; the killed-test names match the
claims), re-ran the validator on the historical record and its
55-mutation self-test, and checked the hard boundaries: `results/`, the
transcripts, the protos, the manifests, the reason sets and the tag map
byte-unchanged; CLAUDE.md 39,645 bytes. Four claims the fixes rest on were
checked independently: OpenSSH 10.3 keeps a trailing dot in the lookup
hostname (`ssh -G example.com.` prints `hostname example.com.`, with and
without a ProxyCommand) while the policy strips one; a read-only bind
permits socket `connect(2)` (above); the proxy answers `HTTP/1.1 200
Connection established`, which the strict parser accepts;
`network-policy.md`'s refusal macro is `22 → ssh, 443 → https, else
tcp`. The full local gate and odin's `remote-gate fast` passed on the
reviewed tree. The three Opus lenses hold on the final tree: one
production `AgentScope` constructor (`native_linux.rs`, listener-side —
amended at gortyn/3.3 to ONE PER BACKEND LISTENER: `native_linux.rs`,
`native_macos_vm.rs`, `firecracker.rs`, none reachable from a guest byte
or a peer credential);
the presence check after `driver.next` and before any effect, per frame,
posture-blind; `capability_denied` at two literal sites, one per payload,
and no wildcard arm in either `Step` match.

| Commit | Correction | Observed discrimination |
|---|---|---|
| `aef66ce` | The derived known_hosts judges negations per lookup token (a `!host` on :22 no longer drops the `[host]:2222` revocation), keeps intersecting wildcard revocations, includes the terminal-dot alias OpenSSH looks up, and fails closed on an opaque hashed revocation (Q3: wildcard provisioning suppressed, exact destinations rendered as exact tokens); a bounded language-intersection matcher replaces textual family equality | 5/5 red on the original: `20260908-192626Z-30716-000000`; the negative-language check + all-trust discard removed `20260908-192801Z-31210-000000` (2/2); the concrete shortcut's charge removed `20260908-193045Z-31761-000000` |
| `70fac7d` | A broken exchange on an ESTABLISHED upstream stream is terminal for the client: the judged refusal is recorded, FAILURE sent, then the connection closes `framing` or `io` before a pipelined request can reopen upstream; an initial configuration/dial failure still recovers | `20260908-185323Z-14972-000000` (the pre-fix daemon served a reconnect); `20260908-185648Z-15776-000000`; Io/Unavailable terminality inverted `20260908-191314Z-21366-000000` (2/2) |
| `162b035` | The agent accept loop rides the IPC descriptor reserve, classification and backoff (`proxenos_ipc::UnixAcceptSupport`, the loop moved to the Unix-testable `agent.rs`); the S9 refusal test now captures the WARN-then-DEBUG events and the sandbox ids | real `RLIMIT_NOFILE` exhaustion red on the original loop: `20260908-194253Z-40864-000000`; the pause and the log branch deleted `20260908-194355Z-41346-000000` (2/2) |
| `52f1390` | The M3.2 validator checks the brokered SSH-only recipe and the clone port, exactly one listed identity with the fingerprint in its key field, audit/mirror agreement, host/pin provenance, and each S7 witness inside its own commit body (22 → 55 self-test mutations) | the new self-test on the original implementation exits 1 (`missing mirror was not refused`), 33 added corruptions had survived it; corrected `20260908-200434Z-57560-000000`; the unchanged historical record `20260908-200434Z-57556-000000` |
| `fdf6bfb` | State-directory binds WARN in either mode, brokered or not (Q1); the WARN event itself pinned, not only the count; CLAUDE.md, invariants.md, sandboxing.md and the PRD corrected | 3/3 red on the writable-only helper: `20260908-191843Z-25686-000000`; the WARN call alone deleted `20260908-191939Z-26020-000000` |
| `0a83bc3` | The ProxyCommand's CONNECT reply requires `HTTP/1.0`/`HTTP/1.1` and a three-digit status; the 8192-byte head bound includes the terminator and is independent of read boundaries (a portable module with a scripted-read rig) | 2/2 red on the exact original parser: `20260908-195129Z-47109-000000` |
| `2bc4aad` | A refused target is labelled by the settled macro — a refused :80 is `tcp`, not `http`; the admission table pins the canonical order beyond Https-first | 2/2 red: `20260908-195724Z-51967-000000` (the label; the Ssh/Http swap all 39 policy tests had survived) |
| `7c0d1cd` | Automatic vs explicit tag-28 issuance (Q2) in the PRD and `sandboxing.md`; `harness-recipes.md`'s "re-checked at every socket accept" → per request | prose; the pinning integration test passed, nextest `9ee1b295-aba1-42e1-ae8d-a532757a6cf2` |

The re-review commits, `(gortyn/3.2 re-review)`:

| Commit | Correction | Observed discrimination |
|---|---|---|
| `60c45ec` | `MAX_PATTERN_MATCH_WORK` 1M → 64M, measured on the tree: 12–18 ns per unit; at 1M an honest `host,ip` store against a two-port wildcard destination emptied the WHOLE derivation at ~500 lines (one-port ~1,000); 64M holds a pathological store near 1 s at one create (+6 MB) and clears ~25,000 two-port lines | the 20,000-line fleet-store pin red at 1M: `20260908-210529Z-75837-000000`; the backtracking-charge test, resized for 64M, red without the charge: `20260908-210625Z-76299-000000` |
| `359ab6e` | The control and inference accept loops on `UnixAcceptSupport` too (the review's static finding, left for the maintainer); invariants.md + CLAUDE.md name the three per-sandbox listeners | odin, uncaptured under the fleet lock: 3 exhaustion tests run / 3 passed, no skip; both loops spliced to a raw `accept` → 2/2 red ("descriptor exhaustion must not end the control listener", "transient accept failure must not close the channel"); restored, green |
| `6ff0ac3` | `future/0111` the counted audit flag follows a newer grant set (Q4 — recorded, an additive fix in its own patch PR); `future/0112` noncanonical admitted host names (pre-existing v1.0/phase-3 matcher behaviour the derivation preserves on purpose) | — |
| `e742d89` | **The follow-up's High.** The derived known_hosts models OpenSSH's bare-name fallback: for a non-default port the bare spellings are lookup tokens beside `[host]:port` (the `HOST_NEW` retry in `sshconnect.c`), and an exact host inherits the ports of every wildcard destination that matches it (a hashed line can only match an exact token); `parse_hosts_field` refuses a subpattern of 1023+ bytes (`match_pattern_list` makes the whole field a non-match, so trimming revived the line); the module doc states the accepted verbatim-line disclosure; three bracket-only table rows flipped | the bare-fallback tokens spliced out → the new pin + the real-client oracle red `20260908-223017Z-91955-000000` (2/2); the wildcard-port inheritance spliced out → `20260908-223044Z-92408-000000` (2/2); the length check spliced out → `20260908-223112Z-92865-000000`; the oracle (`ssh -p 2222` against `sshd -i` over the ProxyCommand's stdio, the source store as the oracle) reaches REVOKED on both stores for both cases and "Permission denied" for the control, on macOS and on odin |
| `fde8d79` | The control-listener exhaustion test starts with a vacant reserve and observes the backoff (the follow-up's test-overclaim finding) | odin: both loops on a raw accept → red at "EMFILE on the first accept must not end the control listener"; the ipc `Backoff` arm returning `Err` → red at the same assertion; restored green; 5/5 targeted tests run uncaptured, the oracle among them |
| `0cd61c8` | `future/0113` a wildcard-heavy store exhausts the matching budget (100–500 wildcard lines per declared port, measured); `future/0114` an egress/ssh-admission audit row lost to a cancelled caller after a durable spend; `future/0111` gains the patch PR's requirements | — |
| `ad9a4f4` | The fourth look's notes: the withholding WARN attributes the condition to the whole policy (it fired for a port-22-only family beside another family's non-default port); a per-ELEMENT membership row (`[helper.corp.example]:2222,*.corp.example B` beside the conflicting pin keeps only the bracketed alias); `future/0113` notes the inactive-declaration and predicate-width refinements | the row red under `glob_positives.contains(i)` → `!glob_positives.is_empty()`: `20260909-000536Z-27872-000000` |
| `b9d46bb` | **The third follow-up's High.** Under the fallback hazard (any hashed line + a wildcard on a non-default port, judged over the WHOLE policy) a wildcard positive crosses as trust only by its own reach — bracket-anchored (`[…]:port`, never a bare name) — whichever target admitted it; exact neighbours are projected to exact tokens; revocations cross; the WARN texts corrected (the condition is store-global) | `bracket_anchored` forced true → the reach pin (D, D′, E, E′, F×3) + the oracle red `20260908-233843Z-16577-000000` (2/2); the oracle's D and E: source CHANGED, derived UNKNOWN; the bracketed family beside the conflicting pin verifies on both |
| `119156d` | **The second follow-up's High.** Bare-spelling wildcard trust on a non-default port is withheld beside any hashed line (an unresolvable hashed pin may be the conflicting entry that blocks the bare-name fallback in the source); the oracle's four-way classifier, the changed-pin case and a hashed positive control; the `ssh-keygen -F` boundary cross-check probes readability first (the hlin-1 runner) | the withholding spliced out → the unit pin + the oracle red `20260908-230340Z-4638-000000` (2/2: the derived store verified where the source said CHANGED); restored, 103/103 on macOS; on odin the oracle and the boundary test run uncaptured |

Checked and holds: one consequence of the derivation rewrite is
deliberate and noted — a wildcard source line whose language intersects
a declared family now crosses verbatim (`*.eu.corp.example KEY` for a
`*.corp.example` destination; S7 copied only `*` and the exact family
form), which adds no trust beyond the operator's own store for any host
the policy admits. An I/O failure on an established upstream stream is
audited as the existing `upstream_unavailable` refusal (no reason
appended) and closes `io`. Each brokered sandbox now holds three spare
descriptors, one per listener. `panoptest check evidence` is met on all
four records. M3.2 was re-collected on odin at the final code commit
`359ab6e` (run `M3.2-2026-09-08-359ab6e`, nextest `4b7a44aa-be4f-49bb-82ce-5b0330b07deb`: G1 all five criteria pass on the container tier, G3 brokered p95 1062 µs / direct 457 µs / delta 605 µs at N = 30, posture off — a PROPOSAL still; evidence gate `20260908-212307Z-79631-000000`), superseding the S8 record collected before
the review's runtime changes; the S8 transcripts remain in history.

**The follow-up (the same day, read-only).** Before the merge the six
design choices above were put back to the reviewer as correctness
questions. Its assessment (`.claude/codex-followup-308.md`, local) opened
with BLOCK MERGE: the derivation modelled only the bracketed lookup of a
non-default port, but OpenSSH retries the BARE host on `HOST_NEW`, so a
bare-name revocation for `api.corp.example:2222` was dropped while
`*.example K` crossed through a port-22 neighbour, and a hashed
`@revoked [api.corp.example]:2222 K` was dropped for an exact
`api.corp.example:22` destination that a `*.corp.example:2222` wildcard
also reaches while the bare trust crossed — both reproduced with an
unmodified OpenSSH 10.3 client against an inetd-mode sshd (source store:
REVOKED HOST KEY; derived store: known and matches). Fixed by `e742d89`
(the table above), pinned by a real-client oracle that now lives in the
crate and runs on macOS and Linux. Its other answers: the key-scoped
narrowing of the hashed-revocation suppression is UNSOUND (a
`@cert-authority` wildcard line plus a hashed revocation of the leaf, or
the CA, defeats a blob comparison — OpenSSH checks revocation against the
presented key AND a certificate's signing key, and forbids the
certificate-to-plain fallback after `HOST_REVOKED`), so the store-global
rule stays; verbatim wildcard lines are a metadata disclosure under the
stated posture (the module doc now says so; an overlong alias that
OpenSSH ignores could be revived by trimming — fixed in the same
commit); the 64M budget's "fleet-sized" claim held for concrete stores
only — a wildcard-CA store empties between 100 and 500 lines per port
(`future/0113`, the constant's doc corrected); the old return-on-error in
the control and inference loops was not load-bearing and the Firecracker
descriptor arithmetic needs no fixed charge (the reserves are proxd's
non-share workload), but the control test could pass without observing
the backoff (`fde8d79`); `upstream_unavailable` for an established-stream
I/O fault is defensible; `future/0111`'s remedy is right with the
snapshot, winner-selection and cancellation requirements now recorded
there, and a separate inherited gap — the egress and ssh-admission audit
row appended after the outer await, lost if the caller is cancelled after
a durable spend — is `future/0114`. M3.2 was re-collected again at
`fde8d79` (run `M3.2-2026-09-08-fde8d79`, nextest `b0a1477f-9354-4f6c-9480-e4413b606339`: G1 all five criteria pass, G3 brokered p95 766 µs / direct 304 µs / delta 461 µs at N = 30, posture off; evidence gate `20260908-224600Z-95408-000000`).

**The second follow-up (the same day, read-only, over `6106169`).** The
fix was put back to the reviewer; it BLOCKED again with a new shape: two
ORDINARY lines, `*.corp.example B` and a hashed pin `HASH([api.corp.example]:2222) A`
(A ≠ B), under a glob-only policy on 2222. In the source the bracketed
lookup finds the conflicting pin — `HOST_CHANGED`, refused, no fallback;
the derivation cannot resolve the hash for a wildcard member, drops it,
the bracketed lookup is `HOST_NEW`, the bare-name fallback finds B and
accepts. A subset of the source's lines is therefore NOT monotone under
OpenSSH's algorithm: a non-matching pin is a condition that BLOCKS a
lookup path, not merely a missed opportunity to trust. `119156d`
withholds bare-spelling wildcard trust on a non-default port whenever ANY
hashed line exists (revocations and bracketed trust still cross; a new
gap `GlobFallbackTrustWithheld` WARNs at create), states the actual
property in the module doc — for every reachable `(host, port)` and
presented key, a verdict the source refuses the derived refuses too — and
hardens the real-client oracle as the reviewer asked: four verdicts
(revoked, changed, unknown, verified) each requiring its banner AND the
matching stage, plus the two-key changed-pin case (source CHANGED,
derived UNKNOWN — fail-closed) and a positive control beside a hashed
line (bracketed family trust verifies on both stores). The reviewer also
confirmed `fde8d79` closes the control-test survivor, the token model's
port union, and the three deferrals' dispositions. M3.2 was re-collected a
third time at `119156d` (run `M3.2-2026-09-08-119156d`, nextest `ff6c0e03-c301-4628-9a94-418acd433dab`: G1 all five criteria pass, G3 brokered p95 913 µs / direct 306 µs / delta 607 µs at N = 30, posture off; evidence gate `20260908-231651Z-7666-000000`).

**The third follow-up (the same day, read-only, over `916d0d4`).** The
per-target withholding was BLOCKED again with three shapes that share one
root: an emitted pattern's reach is not confined to the target that
admitted it. D — an exact neighbour (`helper.corp.example:22`) retained
`*.corp.example B` verbatim, which then served the family member's
bare-name fallback; E — `*,![api.corp.example]:2222 B` was admitted
through the bracketed target (the negative excludes the API on that path)
yet its `*` matched the API's bare fallback; F — the dedup key ignored the
flag, so `*.corp.example:[22]` declared before `:[2222]` retained the bare
trust and the reverse order did not. `b9d46bb` decides by the pattern
itself: under the hazard (any hashed line anywhere + a wildcard on a
non-default port, aggregated over the policy) a wildcard positive crosses
as trust only if bracket-anchored (`[…]:port` — `[`, `]`, `:` and digits
are literal, so its language holds no bare name and it can never serve a
fallback lookup), exact destinations' matches are projected to exact
tokens, revocations cross; the oracle gains D, E and the bracketed family
beside the conflicting pin (verified on both stores). The reviewer also
confirmed the four-way classifier and found no excessive-refusal
regression in the bracketed paths; its P3 on the WARN wording (the
condition is store-global, "unhash the family" is not a remedy) is
folded in. M3.2 was re-collected a fourth time at `b9d46bb`
(run `M3.2-2026-09-08-b9d46bb`, nextest `03c2653a-6c7f-4bb6-bf30-82980fcbda7e`: G1 all five criteria pass, G3 brokered p95 731 µs / direct 345 µs / delta 387 µs at N = 30, posture off; evidence gate `20260908-234516Z-18455-000000`).

**The fourth look (the same day, read-only, over `b9d46bb`): CLEAR.** The
reviewer found no remaining source-refused → derived-verified case on
the reviewed lookup paths: the reach predicate is sufficient and
deliberately not maximal (a bounded enumeration of 2,396,745 patterns of
length ≤ 7 found none accepted that matches a parsed bare or dotted
name; `*]:2222` and `[*]:222?` are withheld although safe — conservative);
its own unchanged-code live matrix ran 268 store/policy comparisons over
180 distinct real-client handshakes, including valid and invalid-principal
host certificates, with zero source-refused → derived-verified outcomes;
exact destinations lose nothing to another family's hazard (projection);
the whole-policy spill (a port-22-only family withheld because another
family is declared on a non-default port, and a disabled-HTTP wildcard
counting as a declaration) is an accepted availability cost with the
exact-host remedy, recorded in `future/0113`. Its two nonblocking notes
landed as `ad9a4f4`: the WARN's attribution, and a per-element
membership row.

Limits: the confirmation pass re-observed the reds from the stored runs
(the budget, listener and known_hosts corrections also by fresh splices,
locally and on odin) and did not re-run the fuzz lane or a mutation
sweep. The known_hosts property is argued from OpenSSH's `check_host_key`
and pinned by the real-client oracle's eight cases (the reviewer's
268-comparison live matrix is scratch corroboration, not committed
evidence); no exhaustive
enumeration of store × policy shapes was attempted, and certificate
(`@cert-authority`) sessions were not run — a CA line is held to the same
reach rule as plain trust. The read-only bind claim rests on the kernel's permission rule and
the branch's own rig, not on a dedicated bind-and-connect demonstration.
The follow-up's certificate counter-cases are primary-source analysis,
not observed certificate sessions. Q4 stays open by decision
(`future/0111`, with `0114` beside it). The `derived` seat name and the
hlin-1 runner fix are inherited (3.4; the infra repo); the
noncanonical-name tightening is a coordinated v1.0/phase-3 parser +
matcher change; the wildcard-store capacity is `future/0113`.

## gortyn/3.3 VM backends — the Codex review round (2026-09-10)

The independent review of the VM-tier SSH-agent door (PR #314,
`gortyn/3.3-vm-backends` at `78ab049` on `main = fc1b76d`; the brief at the
worktree's `.claude/codex-brief-314.md`, correctness-framed, run
interactively in the Codex TUI with the brief as its first message) produced
eleven signed commits `10fb6c8b..a9f4c8be` (ten fixes, one normative
ratification), a report and a questions file (local, gitignored). Severity as
the reviewer classed it: one High — the vendored `arcbox-vz` accept callback
queued guest connections without bound and as bare `i32` descriptors, leaked
when a listener dropped with entries queued (left for the maintainer, then
FIXED in the vendored patch below); three Medium — the AVF supervisor's
termination path dropped the listeners' `JoinHandle`s and so DETACHED the
accept loops instead of cancelling them, a recipe `Bind`/`Tmpfs` at or around
`/run/proxenos` was silently over-mounted by the platform tmpfs (or hid its
mountpoint and killed the boot), and the G1 rig accepted a per-request
revocation proved on a FRESH connection (the refusal row was never joined to
the held connection's positive controls); seven Low — the agent relay's
write-only half-close left both guest workers alive while a refused client
kept its write half open, three validator gaps (a missing or non-numeric
holder percentile compared as `NaN`; the sidecar's sample-count knob
optional; a proof prefix matched inside a wrong-position identifier), the
Firecracker mux test observing bind-before-start after `create()` returned,
the control-host ordering test unable to see an early channel publication
during file delivery, and the teardown snapshot omitting the new pending map.
No Critical; no attribution or presence-check finding; the derivation
byte-unchanged and not re-reported. Two clarification decisions and the
implementation authorization were asked and answered in the session and
recorded verbatim: Q1 how VM creates handle recipe
mounts overlapping `/run/proxenos` — reject all overlaps (equal, ancestor,
descendant; `bad_request` before a VM starts; POSIX components folded with
the shipped `/var/run` alias; neighbours admitted); Q2 the vendored queue
defect under the `third_party/` fence — leave it to the maintainer and
answer BLOCK; Q3 "Implement the plan" / "Continue" — the fixes, tests, gates
and signed local commits, no push, no evidence edits. Its six design-choice
answers (the uniform port valid on both tiers; the PID-1 arm grants no
authority a binary would remove, at a guest-local availability cost;
`unavailable` right for the over-cap refusal; the 32+32 budget bounds broker
admission only; the holder bounds cannot turn a served 14 into a 5; the
tmpfs sizing sufficient at 4 KiB pages on both guests) are in the questions
file.

The confirmation pass (the same session, the maintainer) re-read every
production diff, re-observed the discrimination by FRESH splices rather than
the stored logs where the fix is runtime code — on thor: the AVF run-dir
validator call removed → the plan-refusal table red; the rollback helper's
`pending_client_files` clear removed → both AVF rollback tests red; the
channel published before step 5b → the blocked-handshake `not_found`
assertion red; the supervisor's `abort_accept_tasks` removed → the live
wall-clock test red at the cancellation assertion (12.6 s) and green
restored (7.6 s), run with the test binary SIGNED (below); on odin: the
Unix relay's `Shutdown::Both` back to `Write` → the reap test red at its
worker-completion assertion (5.0 s) — and re-ran both validators'
self-tests (M3.2 65, M3.3 130 mutations refused) and both records'
re-derivations (byte-equal); the stored reds for the three validator gaps,
the mux-at-InstanceStart, the adjacent-publication and the Firecracker
clears were read from the reviewer's logs (`.claude/codex314-runs/`). The
hard boundaries were byte-unchanged: `results/`, the transcripts, the
protos, `Cargo.lock`, `third_party/`, the reason sets, the tag map,
CLAUDE.md. All eleven commits verify as signed by the operator's key with
exactly one `Co-Authored-By: GPT-6 <noreply@openai.com>` trailer. The
`FeatureUnsupported` → `bad_request` mapping the reservation relies on was
checked at the kernel dispatch. The three Opus lenses hold on the final
tree: one production `AgentScope` constructor per backend listener; the
presence check per frame after `driver.next` and before any effect;
`capability_denied` at two literal sites.

> **Note (2026-11-01):** `ActiveVm::abort_accept_tasks` retired by the AVF port (#796, `proxenos-avf`); the four loops are owned by `AcceptTasks` (dropping the entry aborts them), and the claim is now pinned by `dropping_the_accept_tasks_aborts_every_loop` in `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`.

| Commit | Correction | Observed discrimination |
|---|---|---|
| `10fb6c8b` | The AVF supervisor's cleanup aborts the four accept loops explicitly (`ActiveVm::abort_accept_tasks`, shared with `destroy`): a dropped `JoinHandle` detaches, and arcbox-vz's callback queue keeps its sender until the listener itself drops, so a stopped VM's idle agent loop retained the sandbox's `AgentChannelHandle` | the live wall-clock test (`vm_wall_clock_exit_cancels_agent_listener`, a 5 s wall clock, a recording sink whose cancellation token the listener owns) red without the supervisor's abort — the reviewer's run and the maintainer's fresh splice (12.6 s at the cancellation assertion) |
| `c4d263eb` | Both VM creates refuse `Bind` (either mode) and `Tmpfs` destinations equal to, above or below `/run/proxenos` before any VMM call (`validate_guest_run_dir_mounts`: POSIX components, `.`/`..` folded, the shipped `/var/run` → `/run` alias folded as walked, so `/var/run/..` is `/`); `/run/proxenos-data` stays admitted | the validator call removed → the AVF plan table red (thor, twice) and the Firecracker create test red (odin); the alias fold removed → the shared path table red |
| `f076daec` | The G1 rig and the shared G1 validator join the refused sign to the SAME connection's earlier served identities (11) and served git SSHSIG (13) in audit order, same presence capability, posture and key; the fresh-connection refusal and the close reason stay distinct checks | the holder spliced to reconnect after `go` (its original socket destroyed): the original rig PASSED on AVF (`461cfaec-…`), the strengthened rig failed at "no served identities before its refusal"; six new audit-correlation mutations refused by the validator (the original accepted a refusal reassigned to a new connection id) |
| `2b8bcf87` | `RelayClient::finish_upstream`: the agent arm's `UnixStream` shuts BOTH directions when the upstream copy ends (the client reader is woken and both workers reap); the TCP arms keep the write-side half-close | odin: `Both` → `Write` red at the worker-completion assertion (the reviewer's and the maintainer's fresh splice); `Write` → `Both` on `TcpStream` red at the upload-after-reply assertion |
| `3a30b06c` | The M3.3 validator requires finite numeric `p50_us`/`p95_us`/`max_us` before comparing (a missing or text field compared as `NaN` and passed) | the finite guard removed → "holder p50_us missing was not refused" (123 mutations) |
| `c7bc6298` | The sidecar's `PROXENOS_BASELINE_SAMPLES` is required and type-strict, never optional | the `undefined` bypass restored → "sidecar samples knob missing was not refused"; a coercing inequality → the numeric-string mutation accepted (126) |
| `6de7abac` | Proof witnesses match whole identifier tokens (an eight-hex abbreviation, or a full nextest UUID beginning with it), Unicode letters/marks/digits kept inside a token | the `\b` matcher restored → `00000000-0000-0000-0000-<prefix>` accepted; an ASCII tokenizer → the Greek-prefixed UUID accepted (M3.2 65, M3.3 130) |
| `9204c9c0` | The fake VMM probes a live `connect` to `v.sock_52007` while handling `InstanceStart`, before replying, and records the fact; the test asserts it after cleanup | the agent bind moved below `configure.await`: the original test PASSED (`73eba96a-…`), the strengthened test red on the captured `false` |
| `2e742ad0` | The ordering test parks the REAL handshake at step 5b under the pending-files lock (an exec must be `not_found`), then under the publication lock (the files must arrive before the channel can be exposed), then checks Ready/files/exec on the wire | publication before taking the files: the original test PASSED (`bc71d8fd-…`), the strengthened red at the blocked-handshake assertion (the maintainer's fresh splice too); publication after taking but before sending → red at the arrival assertion |
| `a9480971` | `TeardownSnapshot.pending_client_files` on all four backends; the AVF serialized-start rollback reuses `rollback_pre_start_registrations`; the fake VMM can refuse `InstanceStart` and record the sandbox id outside the removed directory; Firecracker create-failure, destroy and supervisor tests seed and observe the map | the AVF helper's clear removed → both rollback tests red (the reviewer's and the maintainer's fresh splice); the snapshot hardcoded `false` → both positive controls red; the Firecracker clears removed → all three tests red with `pending_client_files: true` (`fa9c278f-…`) |
| `a9f4c8be` | Normative ratification: the reservation in invariants.md/sandboxing.md/the PRD; the broker budget scoped to admission; the initial-install ordering and the VM files' guest-root writability stated; ADR 0037 consequence 4 recast per tier | prose; `tracker.mjs lint` clean |

> **Note (2026-11-01):** `ActiveVm::abort_accept_tasks` retired by the AVF port (#796, `proxenos-avf`); the four loops are owned by `AcceptTasks` (dropping the entry aborts them), and the claim is now pinned by `dropping_the_accept_tasks_aborts_every_loop` in `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`.

**The maintainer's follow-on (the same session).** The High was fixed in
the vendored crate rather than deferred: `third_party/arcbox-vz` (ONE patch
file per crate by the drift checker's rule, so the second fix rides in
`arcbox-vz-queue-affinity.patch` under its own header section) bounds the
per-port accept backlog (`LISTENER_BACKLOG = 32` — the agent door's own
per-sandbox queue depth; the callback answers NO beyond it, so the guest's
connect fails instead of queueing) and owns each queued descriptor
(`IncomingConnection.fd: OwnedFd`; a refused entry and every entry still
queued when the listener drops are closed). The defect predates 52007: the
same callback serves 52000/52001/52002 since v1.0/3.5. Pinned hermetically
by `avf_listener_backlog_is_bounded_and_queued_descriptors_close`
(`native_macos_vm.rs`; the registry + bounded channel + `send_connection`
are the production path minus the ObjC glue; socketpair peers read
`WouldBlock` while an entry lives and EOF once it is closed), red under
three splices: the depth `1 << 20` (the refusal assertion), `mem::forget` on
`Full` (the refused descriptor stays open), `ManuallyDrop` on the field (the
same, first). `scripts/check-third-party-drift.sh` passes on the regenerated
patch. The confirmation pass also found an INSTRUMENT gap: `scripts/gate.sh
avf` never signed the proxenos-sandbox integration binary with the
virtualization entitlement, so its two live-VM tests
(`vm_create_destroy_round_trip` and the round's
`vm_wall_clock_exit_cancels_agent_listener`) PARITY-SKIPped in an ordinary
lane invocation since the lane existed, reading green over nothing — the
lane did not itself ensure the signing; the reviewer's own runs signed the
binary by hand (`sign-workspace-avf.py` in its run logs) and were real. The
lane now builds, signs the binary
(`scripts/codesign-proxd-macos.sh`) and keeps passing tests' output so any
`PARITY-SKIP` prints as a WARN on a green lane. Two doc corrections from the
questions file landed: the daemon door's "wedges its OWN door and nothing
else" scoped to broker admission (the transport bound in front, the guest's
threads behind), and the entrypoint's socket-publication comment (0600 at
the canonical name; the temp name briefly at the umask's mode).

> **Note (2026-11-01):** `avf_listener_backlog_is_bounded_and_queued_descriptors_close` retired by the AVF port (#796, `proxenos-avf`); the claim is now pinned by `admit_table` and `admit_matches_a_bounded_queue` in `crates/proxenos-avf/src/pins.rs` (the depth, the refused descriptor's close, the queue's close) with `avf_listener_backlog_per_port_is_the_consumers_admission_depth` (the per-port depth, unchanged).

**P3-30e — CLOSED.** The refusal/admission table's four pins held on CI's
Windows lane: run 34398449032 at `c7c1ae1`, job 102624107829 (4m55s;
`agent_socket_platform_door_refuses_on_windows_only` exercised its refusal
arm on baldur, the codec refusal and the two admissions everywhere), every
other lane green in the same run. The two earlier runs on the draft
(`8f05e86`, `0b5e99c`) were red at clippy and never reached the tests —
the two Windows-only cfg defects `b90b4f3`/`0e8c719` fixed; `scripts/gate.sh
win` (PR #315, merged into this branch at `78ab049`) is the local check.

M3.3 was RE-COLLECTED on both hosts at the final code commit `c652c33`
(run `M3.3-2026-09-10-avf@c652c33+firecracker@c652c33`: thor nextest
`36b67677-2347-48ee-8fd5-3c6edb781b73`, 11.3 s, the in-guest observation
p50 901 µs / p95 946 µs; odin nextest `b30e87e6-76be-47e7-a179-5c6104a30321`
under `fleet-lock.sh` on the clean rsynced tree, 4.9 s, p50 1031 µs / p95
1212 µs; verdict MET on all eleven criteria under the strengthened rig and
validator; evidence gate `20260910-060642Z-54336-000000` met on all five
records), superseding the record at `0e8c719`; its S8b transcripts remain in
history.

Limits: the confirmation pass re-observed the runtime fixes by fresh
splices and the validator/test-shape fixes from the reviewer's stored logs;
it did not re-run the holder-reconnect splice on AVF (the reviewer's log
shows the real audit rows with the refusal on a new connection id). The
backlog bound is pinned at the channel, not by a live guest flood (the
callback's ObjC glue is untestable without a VM; the bound's effect on a
real burst — the guest's connect refused — rests on the framework honouring
`shouldAcceptNewConnection: NO`). The sandbox live-VM arm's history of
PARITY-SKIPs means the S8 `gate.sh avf` greens covered the daemon-side AVF
tests only where nobody signed the binary by hand; the lane ensures it from
this session on. The AVF
supervisor's pending-files clear is observable in the snapshot but not
seeded by a live fixture (the Firecracker supervisor fixture covers the
shape). The vendored fix is not yet upstreamed.

**The follow-up (the same day, read-only).** Seven correctness questions on
the vendored fix and the instruments, then the record's accuracy. The
reviewer answered BLOCK, from source (no live reproduction), with two
defects, a pin gap, an instrument gap, five validator gaps and three record
corrections; the maintainer answered in four commits, each pinned by a
fresh red, and re-collected — two of the instrument gaps it listed (G1's
`skip:` line, the oMLX limitation exit) were NOT fixed in that pass and
went to the second follow-up. (1) The depth: one backlog (32) for every
per-VM port could refuse bursts the daemon would have admitted — egress's
gate admits 256 tunnels at once (`MAX_INFLIGHT_EGRESS`, acquired without
waiting), the inference channel queues 16, the control port takes one
handshake; scheduling-dependent, not a prediction, but the earlier refusal
was not intentional. `listen(port, backlog)` takes the depth from the
consumer, and `NativeMacOsVmBackend::listener_backlog` passes each port's
own admission depth (control `CONTROL_LISTENER_BACKLOG = 1`, egress 256,
inference `INFERENCE_QUEUE_DEPTH = 16`, agent `AGENT_QUEUE_DEPTH = 32`; the
daemon's two literals became those constants) — a finite pending-callback
backlog per port chosen from the downstream constant; the queues admit
independently, so these limits neither guarantee equal admission nor a
daemon-wide descriptor budget (the second follow-up's correction of this
paragraph's first wording; `00357b6`). (2)
The guest sees a refused connect (a virtio RST while connecting maps to
`ECONNRESET` on Linux, if AVF implements NO that way — unobserved); every
relay arm drops the client and exits on a dial error, no retry, no spin;
"both workers reap" holds for the agent arm's `Shutdown::Both` only — the
TCP arms keep write-side half-close by design. (3) The ownership chain
held through the vendored crate and the three data-plane loops, but the
CONTROL loop called `into_raw_fd()` and then awaited the `active_vms` read
lock for the CID — the supervisor aborts the loop while holding that
lock's write side, so a cancellation there dropped an `i32` and leaked the
duplicated descriptor; the spawned handshaker captured a raw descriptor
too (dropped unpolled = leaked). The loop now takes the CID as an argument
(the awaited lookup was redundant: the row is removed and the loop aborted
in one critical section) and spawns `control_handshake` with the accepted
connection itself, no await between — pinned by
`avf_control_handshake_future_owns_its_connection_until_polled` (a
socketpair through the vendored `From<IncomingConnection>`; the unpolled
future dropped → EOF), red with the raw-descriptor shape spliced back
(`a222659`).
*Note (2026-12-25):
`avf_control_handshake_future_owns_its_connection_until_polled` went with the
function it tested. The control loop now takes the accepted connection itself;
`aborting_the_control_loop_closes_the_connection_it_serves`
(`crates/proxenos-sandbox/src/backend/control_host.rs`) pins that it closes
with the loop.*
(4) No lock-order cycle, but the full-backlog WARN ran under the
global registry mutex with a synchronous log sink: `send_connection` is
private and holds the lock for `try_send` only; `admit_connection` logs
outside it, WARN once per listener then debug — pinned by
`avf_listener_refusal_is_logged_once_and_outside_the_registry_lock` (a
layer probes `listener_registry_is_locked()` from inside the event), red
under the diagnostics moved back and under every refusal flagged first.
(5) The pin's blind spot — `mem::forget(conn); NO` in the callback alone —
NARROWED, not closed: the pin now covers `admit_connection` (the helper the
callback forwards to), while the Objective-C callback's own forwarding
(the dup, two port reads, the call) stays untested without a VM — that
mutation still bypasses the pin (the second follow-up's correction). (6) 23 tests in the avf filter have non-PARITY skip paths
(the lib's config smoke test on the entitlement; the eleven sandbox-live,
nine recipe and the PTY tests on architecture/opt-in/create-failure; G1 on
host tools) and the lane surfaced only PARITY-SKIP: it now signs the
sandbox library's test binary as well and prints every `skipping` line as
the WARN (`c8a6f62`; an ordinary invocation still leaves the PTY, internet
and provider opt-ins skipped — listed, not run). (7) Five fields read but
not compared — the denied attempt's host, the fresh refusal's connection
id (deleted or empty), a status-prefixed `4030 Forbidden`, a run id with
trailing garbage, kind counts as strings — and the unread `run.dirty`: all
compared now in the shared validator, each with its mutation (M3.2 65 → 73,
M3.3 130 → 143; both records re-derive byte-equal; `f7bb489`). The record:
the integration binary has TWO live-VM tests and the round added ONE (the
config smoke test is the library's, not a boot); the old lane did not
itself sign the binary — the reviewer's own runs did, by hand, and were
real; two clarification decisions plus the implementation authorization,
not three questions — corrected above. M3.3 was RE-COLLECTED on both hosts
at the final code commit `c8a6f62` (run `M3.3-2026-09-10-avf@c8a6f62+firecracker@c8a6f62`: thor nextest
`3969102e-2af0-43e2-8fe7-386f933688e3`, 11.6 s, p50 903 µs / p95 976 µs; odin
nextest `f7230630-d4b7-4c94-a772-ffe3513034cd`, 4.9 s, p50 988 µs / p95 1268 µs;
MET on all eleven; evidence gate `20260910-074030Z-30918-000000`). Limits: the guest's view of
a callback NO is source-derived on both sides (Apple's contract names no
errno; unobserved live); the per-port depths are derived from the
consumers' bounds, not measured against a burst; the `4030`-class checks
are exact-token, not a grammar of the refusal line.

> **Note (2026-11-01):** `avf_listener_refusal_is_logged_once_and_outside_the_registry_lock` retired by the AVF port (#796, `proxenos-avf`); the once-per-listener budget is now pinned by `a_refusal_warns_once_per_listener` and `refusal_level_table` in `crates/proxenos-avf/src/pins.rs`. The crate's delegate holds no registry lock (the per-listener `Sink` replaced the registry), so the outside-the-lock clause has no object and no pin; its wording is invariants.md's listener-backlog text, as the operator ruled it.

**The second follow-up (the same day; the reviewer fixed what it found).**
Six questions over the re-review's code and its record paragraph. BLOCK:
three findings, which the reviewer landed itself under the round's contract
(signed, one GPT-6 trailer each, gates on both hosts, no push, no evidence
edits), and two overclaims for the maintainer. `7316ada6` — the console:
`build_vm_config` returned the virtio console's output descriptor as a bare
integer that crossed configuration failures, create's awaits and a fallible
drainer-thread spawn, and the unused host input writer had no owner at all
(the vendored serial configuration never closes either); both endpoints are
adopted the moment the serial port exists (`own_console_endpoints`: the
input writer closed, the output reader carried as a `File` into the thread
closure), pinned by `console_endpoints_close_before_failed_setup_returns`
(the real constructor; red with either owner forgotten — the maintainer's
fresh splice on the input owner too) and the signed config test's
unpolled-create drop. `84baf7c7` — two omissions the first follow-up had
listed and the maintainer's lane fix did not surface: G1's `skip:` lines
and the oMLX arm's documented-limitation exit; the matcher covers both,
pinned by `scripts/avf-gate-table.sh` (the real lane over a faked nextest,
eight rows, registered in `panoptest.toml`; the old matcher fails three
rows — the two direct diagnostics and the mixed case carrying them).
`aff49394` — the validator accepted duplicate attempt ids (inflated counts),
denial and attempt ids both absent (joined as `undefined`) and arrays where
strings were read; identities must be non-empty strings, attempt ids
unique, the consumed text fields and sidecar metadata primitive strings
(M3.2 73 → 90, M3.3 143 → 168; both records byte-equal). The maintainer's
corrections (`5c28540`): the per-port backlog is a pending-callback bound
chosen from the downstream constant, not an admission or descriptor-budget
guarantee — the queues admit independently, a fully wired VM can hold 305
pending duplicates and N VMs 256·N on egress; backlog 1 refuses a second
connect only while the first is pending; the pin covers `admit_connection`,
not the callback's forwarding. Confirmed: no lock-order cycle and no wrong
YES in the diagnostics; the accepted-vsock ownership paths hold on all four
ports. M3.3 RE-COLLECTED on both hosts at `5c28540` (run `M3.3-2026-09-10-avf@5c28540+firecracker@5c28540`: thor
nextest `df8b647b-d99e-45df-98d2-d4b22e185c40`, 11.3 s, p50 964 µs / p95 1086 µs;
odin `9cae2f77-30cd-4b25-a46a-390b1fe0a633`, 4.9 s, p50 933 µs / p95 1115 µs;
MET on all eleven; evidence gate `20260910-082024Z-81830-000000`). Limits the reviewer named
and the maintainer keeps: the descriptor headroom on macOS is undemonstrated
(the depths are a policy, not a budget); the vendored serial port's
opposite, guest-facing endpoints are outside the console fix's scope; the
earlier `c8a6f62` Firecracker collection recorded real shutdown-close
errors (the `5c28540` re-collection does not), and the mirror's `closed`
flag stays unasserted metadata, so G1 does not prove complete
network-close auditing; `403\b` is a token boundary, not HTTP grammar; a
synchronous log sink can still stall its own callback, now without the
registry lock.

> **Note (2026-11-01):** `own_console_endpoints` and `console_endpoints_close_before_failed_setup_returns` retired by the AVF port (#796, `proxenos-avf`); the claim is now pinned by `console_ends_close_with_the_configuration` and `a_failed_build_leaves_no_console_descriptor` in `crates/proxenos-avf/src/pins.rs`.
> **Note (2026-11-01):** the input-writer half is pinned by `the_unused_console_input_writer_closes_at_once`, red under the unused writer kept open (T13i `splices/BATCH.md` row 32, run `20261101-081307Z-38099-000000`).

**The third follow-up (the same day; short).** Three questions over the
maintainer's corrections, this paragraph's predecessor and the reviewer's
three commits. BLOCK, for one factual attribution: the shutdown-close
errors above were the `c8a6f62` Firecracker collection's (its transcript's
two `ERROR` lines — `network.connection_closed` lost, the finish row left
in flight, both on a closed pool), not the `5c28540` transcript's, whose
two allowed mirror rows read `closed: true` — corrected above, with the
matcher's red count (three rows, not two; the reviewer's recorded run of
the table under the original matcher). The reviewer landed one comment
correction itself (`9927b46e`): `CONTROL_LISTENER_BACKLOG`'s doc promised
that a second control connect admitted after the first was drained fails
at the nonce — not so: accept A and leave it silent, accept B carrying the
valid unused nonce, and B's handshaker can consume it first; the code
already permits that order (each handshaker is spawned, reads its own
Hello, and `ControlHost` removes the pending nonce), so the doc now says
accept order does not decide which Hello consumes it. Comment-only, no
runtime change and no red claimed; gates fast, win, avf and full on thor,
fleet fast on odin. Nothing further in the three commits; the limits above
stand. M3.3 was NOT re-collected: the only source change since `5c28540`
is that doc comment, so the record's pin still names the shipped code.
