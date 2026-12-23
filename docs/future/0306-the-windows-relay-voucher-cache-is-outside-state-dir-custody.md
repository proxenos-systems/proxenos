# future/0306 — The Windows relay-voucher cache is outside state-dir custody

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md` until its fix. On Windows, the gortyn/phase-8 Astra round
> brought the mesh trust chain into the state-dir custody check (A8-02), but
> not `<state_dir>/mesh/voucher.b64`, the cached relay entitlement voucher.
> The voucher carries no authority inside the seat. It is a bearer credential,
> though, and nothing checked who could READ the cached copy.
> **Resolved:** release-readiness (2026-12-23) — on the branch
> `fix/windows-voucher-cache`, by a fourth way (rr-0306-way-1): at its start
> proxd replaces a cache that others can open by one that only its own account
> and SYSTEM can open, WARNs, and goes on using the voucher. A cache that
> cannot be replaced is deleted, and one that cannot be deleted either is
> named in the WARN. Each write makes a new closed temporary file. See "How it
> was fixed" below.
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
refresh that writes it, unless a loose `voucher.b64.tmp` was left behind: the
plain write kept that file's entries, and the rename brought them into the
cache (found with the fix). Until then it stays readable. Both migrated seats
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

## How it was fixed

None of the three: proxd keeps the voucher and closes the file (the `Resolved:`
line above). Withholding the voucher takes nothing back from whoever has read
it, and refusing to start would stop a seat over a file that opens nothing in
it. A voucher that was copied works until it runs out, at most 7 days, and the
WARN says so. The cache stays in the state directory. macOS and Linux are
unchanged: there the state directory itself is closed to other accounts.

Six tests in `crates/proxenos-daemon/src/entitlement.rs`
(`tests::windows_custody`) ran on a Windows seat without administrator rights
at `98a098a8a0c1604811fd4dc2bae833002d6e8e21`. Each passed there without a
splice. Four of them were then shown to fail with one part of the fix taken
out, one test run each:

| What was taken out | Test that failed | Run |
|---|---|---|
| the check at the start | `a_cache_others_can_read_is_replaced_and_still_used` | `20261223-215310Z-7636-000000` |
| the WARN | the same | `20261223-215323Z-19548-000000` |
| the new file's own entries | `a_cache_written_into_an_open_folder_is_closed` | `20261223-215345Z-30940-000000` |
| a new temporary file at each write | `a_left_over_temp_file_opens_no_cache` | `20261223-215410Z-23540-000000` |
| the delete when the file cannot be replaced | `a_cache_that_cannot_be_replaced_is_deleted_and_still_used` | `20261223-215431Z-3860-000000` |

The other two, `a_closed_cache_is_left_alone` and
`a_cache_that_is_held_open_is_still_used_and_named`, have only passed: no part
of the fix was taken out for them.

Not shown: another account reading the file (the tests read its entries), and a
running proxd (they call the daemon's own config path).
