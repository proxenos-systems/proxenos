# future/0056 — ceremony operator UX: the composer's silent-mint default and the missing pre-phone gate

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** None since 2026-11-04: its **Gate RELEASE** part (the
> release-readiness PRD, docs/prds/release-readiness/README.md, hoisted
> 2026-10-06) was items 1 and 5, resolved by T13l (PR #808), and items 2–4 and 6
> stay open, not release-gating. Before T13l it was recorded as not blocking —
> the trust model is sound and every failure mode below is caught eventually —
> with ONE exception (item 5, a skipped boot-file refresh silently re-admitting
> a revoked device at the next agora restart). T13l made that case loud: a
> revoking publish exits 4 and names the durable step. The restart window that
> remains is `owed/release-readiness/t13/48`, an accepted risk for the release.
> What is deferred is moving those catches EARLIER and making the silent-wrong
> cases loud. Fix = add a `--baseline <snapshot.bin>` that prints the added /
> re-keyed / dropped table before the request leaves the workstation; give proxd
> a `mesh identity` read so a seat can emit its own ceremony inputs; and decide
> whether a seat may mint its own capability key.

**Dated note (2026-11-04):** items 1 and 5 resolved by T13l (PR #808); items 2–4 and 6
stay open, not release-gating. The close text is in the release-readiness PRD's
"Close texts"; the restart window item 5 leaves is `owed/release-readiness/t13/48`, an
accepted risk for the release.

## Background

The epoch-17 ceremony (frigg's member-add, 2026-07-26) was the first one driven
end-to-end from a written runbook by someone who had not done one before —
which is the closest thing to a UX test the ceremony flow has had. It
succeeded, and the cryptography and the phone gate behaved exactly as
designed. Everything below is about the **operator surface around** them.

Each item is a real thing that happened or was one command away from
happening, not a hypothetical.

### 1. `compose-request` mints keys for missing members — silently, and stickily

This is the sharpest edge by a wide margin.

`mesh-root compose-request --member <name>` preserves that member's transport
and capability keys if `<artifacts>/<name>.secret` exists, and **generates
fresh ones if it does not**. That is exactly right for provisioning a brand-new
throwaway seat, and exactly wrong for the overwhelmingly common case — adding a
box that already booted proxd and therefore already HAS a transport identity.

The failure is silent and shaped like success: the request composes, the diff
looks plausible, the phone signs it, the snapshot distributes, and the new seat
never comes up because its cert binds a key it does not hold. Diagnosing that
means going back four steps.

It is also **sticky**. `write_0600` uses `create_new`, so the minted
`<name>.secret` and `<name>.capability.key` land in the artifacts dir and stay
there. Every subsequent run then reports `(existing — preserved)` for the WRONG
key — the tool's own reassurance message now actively misleads.

And the artifacts dir is keyed by **name**, with no inventory and no notion of
retirement. `~/m24-artifacts/` currently holds `retired-frigg-laptop/` one
directory away from live members, and the retired laptop was *also* called
`frigg`. Name collision across a retirement boundary is a live hazard today and
gets worse with a second mesh (two roots, two artifact sets, same seat names).

**Direction:** `--member` means "must already exist" and refuses loudly
otherwise; `--new-member` is the explicit opt-in to mint. That single split
converts the entire class from silent-wrong to a one-line error. Worth pairing
with a name-collision refusal against retired/archived entries.

### 2. Nothing compares the request to the CURRENT SIGNED SNAPSHOT

The composer's inputs are the artifacts dir and the flags. Nothing reads the
membership actually in force. So the question that matters most before signing
— *am I about to re-key or drop a live seat?* — is answered nowhere in the
tooling.

At epoch 17 this was checked by hand: decode `snapshot.bin`, extract each
cert's `endpoint_id` + tag-9 `capability_pubkey`, and diff against the request.
That is a ~30-line script written on the spot, which means the next person
either rewrites it or skips it.

The phone does show a diff, and it is a genuine gate — but it is the LAST gate,
after transfer, and it is the wrong place to first discover a mistake made four
commands earlier.

**Direction:** `--baseline <snapshot.bin>` on the composer, printing the
added / unchanged / re-keyed / dropped table and refusing (or demanding an
explicit override) on re-key and drop. Diffing against the previous *request*
JSON — the obvious shortcut — is NOT equivalent: the request is what was asked
for, the snapshot is what is in force.

### 3. A seat cannot emit its own ceremony inputs

To fill in a member row you need the seat's `endpoint_id` and its
`capability_pubkey`. proxd knows both. Neither is available as a read:

- `endpoint_id` appears in `fleet status` (tag 98) and in the `mesh_started`
  log line;
- `capability_pubkey` appears **only** in a `tracing` line at startup
  (`capability key loaded capability_pub=…`, `supervisor.rs`), so obtaining it
  means grepping the journal;
- the pinned anchor's fingerprint — the value you compare against the phone
  before signing — is not surfaced at all; it was computed with `sha256sum`.

**Direction:** a `mesh identity` read that prints the three values in the shape
the ceremony wants, ideally as pasteable JSON, so a seat can hand its own row
to whoever is composing.

### 4. Capability-key custody has no supported path for a self-owned key

`keyfile.rs` is explicit and correct that proxd NEVER mints a capability key —
"a self-minted key no cert attests can sign nothing anyone accepts". The
consequence is that the only supported minting site is the composer's artifacts
dir, i.e. **on the workstation**, which means the seat's capability secret is
born off-box and copied to it.

The alternative — the seat owns its key and only the public half travels — has
no documented path. At epoch 17 it was done with `openssl genpkey -algorithm
ed25519`, extracting the 32-byte seed from the PKCS#8 DER; proxd's startup line
confirmed the derived pubkey matched. That works because the file format is
just a 64-hex Ed25519 seed, but the recipe is written down nowhere and its
correctness rests on a coincidence of encodings.

Note this is a genuine design question, not an oversight: minting on the seat
is better custody, minting in the artifacts dir keeps one escrow. Either is
defensible. What is not defensible is having **no** documented path for the
custody posture an operator chooses, so it gets reinvented with `openssl` under
time pressure.

### 5. The DURABLE leg of distribution has no protocol, and skipping it silently un-revokes

This one is security-relevant, and it is easy to mistake for mere tedium.

Membership distribution **already is** a protocol: `coord-publish publish` over
`proxenos/coord/1` drives the shipped `proxenos_mesh::coord` crate, and agora
verifies on ingest against its own pinned anchor
(`agora/src/boot.rs::verify_snapshot_bytes` → the ONE
`store::AgoraState::install` gate). Three intake channels — boot file, member
publish, reconciliation pulls — all funnel through that same edge. Nothing is
missing there.

What has no protocol is the **durable** leg. Agora's membership state is
RAM-only (ZDR), so a published epoch lives until the process restarts and then
reverts to the boot file. `config.rs:30` is explicit: the boot snapshot is
"read-only, deployment/operator-authored … **the service NEVER writes it**."
So every epoch needs a second, manual, out-of-band write — today an `scp` plus
a `chown proxenos:proxenos` (omit it and the agora crash-loops on
`Permission denied`; that is the epoch-14 bite, rediscovered at epoch 17 by
reading an old note rather than by anything in the tooling).

**The failure mode is asymmetric and that is what makes it sharp.** Forget the
boot-file refresh after an ADDITION and you lose a member on the next restart —
loud, obvious, self-correcting. Forget it after a REVOCATION and the next
restart **silently re-admits the revoked device**. Revocation is not durable
until a human remembers a step no protocol enforces. That is already known as
the de-auth floor; it deserves to be a tracked item rather than folklore.

A smaller sibling: SIGHUP (`ExecReload=/bin/kill -HUP $MAINPID`, `CanReload=yes`)
re-reads the boot file through the same gate with zero downtime, so `systemctl
restart` is never the right verb here — but nothing says so at the point of use,
and a first-time runbook naturally reaches for `restart`.

**The tension, stated rather than resolved:** ZDR says the coordinator holds no
durable state and never writes that file — an architectural line with a CI
`cargo tree` deny-step behind it. Restart-durability wants the verified
snapshot persisted. Note the artifact in question is a *signed, public*
snapshot — the same bytes any member can fetch — so persisting it is arguably
not a zero-knowledge violation at all. But "arguably not" is an ADR-level
decision, not a patch. Options worth weighing:

- (a) agora persists a snapshot it accepted over publish — needs the ZDR line
  re-drawn deliberately, and re-examined against the hosted multi-tenant relay
  (byzantion/10.2), where per-root durable state is a different question again;
- (b) publish stays RAM-only, but the publisher refuses to report success until
  a durable path is confirmed — moves the omission from silent to loud without
  touching the architecture;
- (c) the boot file gets an intake protocol of its own, authenticated the same
  way — replaces `scp`+`chown` with something that cannot be half-done;
- (d) accept the two-step and make it atomic in tooling, with the revocation
  case refusing to complete until durability is confirmed.

(b) and (d) are cheap and preserve every current invariant; (a) and (c) are the
ones that need a decision.

**Post-10.6b note (2026-08-10, the epoch-18 transition):** the bare
`coord-publish` CLI cannot present an entitlement voucher, so the hosted
relay now denies the workstation `pub` identity outright ("entitlement:
missing voucher") — the publisher leg needs voucher presentation before it
works against fsn1 at all (surfaced as the deferred pub-probe criterion in
`../prds/gortyn/results/M1.1-b4.jsonl`; whatever amend-path tooling this
note's redesign produces should carry it). **Note the protocol path is not redundant even if
the boot file stays manual**: an operator with root on the box gets both
properties from one `scp` + `reload`, but an operator *without* shell on the
coordinator — the hosted relay case — has only the protocol. Whatever is
designed here should assume the no-shell operator is the normal one.

### 6. The rest of the fan-out is tedious but honest

After fsn1, the snapshot goes to the joining seat, then to five other boot
files across three operating systems, then the phone baseline gets recorded,
then a memory note gets edited. Every step is `scp` plus a verification the
operator has to remember to run.

**Direction:** out of scope for a first pass. Recorded only to note the
contrast — items 1–5 are where a mistake is expensive and silent, this one is
merely tedious and fails loudly. Fix the silent ones first.

## Why this is worth a session of its own

These are not independent papercuts. There are two threads, and each wants a
decision rather than a patch.

**Items 1–4 share one shape: the tooling is built around provisioning a fleet
from scratch, and the operation actually performed is amending a fleet that
already exists.** `compose-request` mints because provisioning mints; there is
no baseline because provisioning has no baseline; the seat cannot speak because
in provisioning the workstation creates the seat. Designing the amend path
deliberately — rather than continuing to reach the amend case through the
provision tool — is most of the work.

**Item 5 is a different tension: ZDR versus restart-durability.** It is the
only item here whose failure mode is a security regression rather than an
inconvenience, and it is the only one that cannot be fixed inside the composer,
because it is a property of how the coordinator holds state. It may well want
its own ADR; the amend-path redesign should not quietly absorb it.

## Explicitly NOT in scope

- The trust model, the signing algorithm, the domain labels, the v3 request
  schema, or the phone as the gate. All of that behaved correctly and the
  epoch-17 signature verified under `VerifierPolicy::Production` against the
  pinned anchor on the first try.
- Automating the phone. The human diff-and-Face-ID step IS the security
  property; nothing here should erode it.
- The `docs/future/0044` export-before-replay-import discipline — already
  recorded, separately.

## Related

- `docs/decisions/0019-*` (relay ceiling + cert format v2), `0020-*` (embedded
  coordinator) — the constraints any redesign inherits.
- `docs/prds/byzantion/phase-5-*.md` §5.2 — the v3 request contract and the
  "ceiling must be STATED" precedent, which is the one place the composer
  already refuses an omission-accident rather than guessing. Item 1 is asking
  for the same treatment of member keys.
- `docs/future/0044` — the epoch-7 phantom (export before any replay
  re-import), the other operator-surface trap in this flow.
