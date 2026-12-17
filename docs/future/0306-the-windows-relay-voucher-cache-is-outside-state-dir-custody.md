# future/0306 — The Windows relay-voucher cache is outside state-dir custody

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md`. On Windows, the gortyn/phase-8 Astra round
> brought the mesh trust chain into the state-dir custody check (A8-02), but
> not `<state_dir>/mesh/voucher.b64`, the cached relay entitlement voucher.
> The voucher carries no authority inside the seat. It is a bearer credential,
> though, and nothing checks who can READ the cached copy.
> **Trigger:** voucher custody work (a pinned issuer key, or moving the cache
> into the credential broker), or a seat whose `mesh\` directory or
> `voucher.b64` is found carrying another account's entry.
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass, A8-02); `docs/future/0215` (the cached voucher's root judgment).

## What is there today

`crates/proxenos-daemon/src/entitlement.rs` `read_cached_voucher` reads the
cache by path. It screens emptiness only and is "deliberately not verified",
because the seat pins no issuer key. The supervisor's
`MeshSupervisor::voucher_judgment` decodes the token without verifying it,
once before the first bind, and withholds a token that names another mesh's
root. A kept token is attached as a bearer credential to the managed relays
only (`[mesh.entitlement] managed_suffixes`), and its tier and expiry feed
the RAM-only relay display (`RelayHealth`).

## Why it was left out of A8-02

A8-02 checks the files whose bytes decide admission, grants or pins: the
mesh root, the snapshot, the grant set and the ssh host pins. The voucher
decides none of these. Another account that could replace it can:

- make the seat present a token the relay refuses, which is a denial;
- or make the seat present that account's OWN valid voucher, which spends
  that account's entitlement and gains it nothing over the seat;
- or skew the displayed tier or expiry.

Mesh traffic over a relay stays end-to-end encrypted, so none of these
reaches content, admission or a signature.

## The gap

The voucher is a bearer credential. A `voucher.b64` that carries another
account's READ entry gives that account the seat's entitlement token, and no
check looks at the file's DACL. After A8-02, `mesh\` itself must grant only
the daemon's account and SYSTEM. A refresh writes a temporary file and
renames it over the cache (`write_cached_voucher`), so the new file takes
the directory's inherited entries. A loose cache therefore heals at the next
refresh that writes it. Until then it stays readable. Both migrated seats
were measured clean on 2026-10-16: mjolnir's `mesh\voucher.b64` carries
inherited SYSTEM + seat-user entries only.

## What a fix decides

A check at the cache READ, like A8-02's, would not close this. The token is
readable to the other account whether or not proxd reads it, and once read,
it stays valid at the relay until it expires. So the fix has to choose what
a loose cache costs:

- **Refuse startup**, as A8-02 does: this strands the whole seat over a
  credential that carries no authority inside it.
- **Withhold and clear**, like a token naming another root
  (`settle_cached_voucher`), then refetch: this strands managed-relay access
  until a fetch succeeds, which is up to the transport retry cadence (an
  hour) when the entitlement service is unreachable.
- **WARN only**: this detects the loose file and cures nothing.

Whichever is chosen, a token that was readable needs revoking at the
entitlement service, which the seat cannot do. A second question is whether
the cache should leave the state dir altogether, for the credential
broker's custody (DPAPI on Windows).
