# `proxenos/ssh-agent/1` wire vectors (gortyn/4.1, P4-2)

The ALPN was `proxenos/agent/1` until stoa (owed release-readiness t13/104)
renamed it, and these files moved here from `tests/vectors/agent/` with the
rename; no `.bin` vector changed.

Frozen raw bytes for every message on the mesh agent-forwarding wire. The
ALPN is append-only from birth and a peer on an older binary is a permanent
possibility, so the ENCODING is pinned by committed bytes rather than by
round-trips — the `proxenos-mesh-cert/tests/vectors/` golden-vector
discipline, applied to this wire.

**Why bytes at all.** Every other agent test builds a frame with the same
prost types it then decodes, so a tag renumbering, a field-type change, or a
`oneof` arm moved between tags is invisible to all of them: encoder and
decoder move together. These files are the second implementation.

## The pins

Two tests, and the PAIR is the claim — a byte-compare alone passes against a
decoder that has stopped understanding the bytes, and a decode alone passes
against a renumbered tag. Both live in `proxenos-mesh`'s `ssh_agent` module
(`src/ssh_agent.rs`, `mod tests`) rather than a `tests/` binary: the macOS
test-binary count is this repo's standing build-time pain and these need no
harness of their own.

| Test | What it pins |
|---|---|
| `agent_wire_vectors_are_byte_identical` | every file equals what this tree's encoder produces from the fixed inputs below |
| `agent_wire_vectors_decode_to_their_messages` | every file decodes to the message it names, field by field — and each open vector is additionally run through the live field-rule gate, so the vectors are executable rather than decorative |

Two further pins check the normative surface's own arithmetic against the
encodings rather than against a remembered number:
`the_maximal_defined_open_is_well_under_its_cap` (the maximal DEFINED open is
144 bytes, comfortably under `AGENT_OPEN_MAX_LEN` = 1,024) and
`a_maximal_request_carries_the_computed_prost_overhead` (8 bytes — two tag
bytes and two 3-byte length varints, which is what `AGENT_MAX_FRAME_LEN`'s
64-byte allowance is sized against).

## Fixed inputs

Every committed byte is a pure function of these, so a regeneration with
different inputs is itself a reviewable diff. They live in code, in
`src/ssh_agent.rs`'s test module.

| Input | Value |
|---|---|
| `CORRELATION` | `3f2504e0-4f89-41d3-9a0c-0305e82c3301` |
| `SANDBOX` | `00000000-0000-4000-8000-0000000005b0` |
| `HASH` | `0123456789abcdef` × 4 (64 lowercase hex) |
| `VECTOR_INNER` | `0b 00 00 00 01` — a short, recognizable stand-in, deliberately NOT a real ssh-agent message: this wire carries the inner bytes opaquely, and pinning a real one would imply a parse this layer never performs |

## The files

| File | Bytes | Contents |
|---|---|---|
| `open-full.bin` | 144 | `AgentOpenFrame` with a full attestation slot — a sandbox-attributed request, and the maximal DEFINED open |
| `open-no-principal.bin` | 38 | the slot ABSENT — a host-side or unattributed request (the shape gortyn/4.4's host door sends) |
| `open-empty-hash.bin` | 78 | a slot whose `recipe_content_hash` is EMPTY — a raw create has no recipe. Distinct from an absent slot, and the distinction is on the wire |
| `decision-accepted.bin` | 2 | `AgentDecision{Accepted}` — the empty acceptance (a negotiated progress interval was considered and rejected) |
| `decision-refused.bin` | 21 | `AgentDecision{Refused{no_matching_grant}}` |
| `frame-request.bin` | 9 | `AgentFrame{Request}` carrying `VECTOR_INNER` |
| `frame-reply.bin` | 9 | `AgentFrame{Reply}` carrying `VECTOR_INNER` |
| `frame-refused.bin` | 22 | `AgentFrame{Refused{prompt_unavailable}}` |
| `frame-progress.bin` | 2 | `AgentFrame{Progress}` — the empty heartbeat |

## Regenerating

```
cargo test -p proxenos-mesh --features mesh --lib \
    regenerate_agent_wire_vectors -- --ignored --nocapture
```

The regeneration test is `#[ignore]`d so it never runs in the gate. **A diff
in these files is reviewed as a WIRE change, never accepted as a fixture
refresh**: the only legitimate diff is a purely additive, deliberate one, and
a semantic break is a new `proxenos/ssh-agent/2`.
