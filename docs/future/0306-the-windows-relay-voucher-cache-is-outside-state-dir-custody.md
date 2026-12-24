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
> named in the WARN. Each write makes a new closed temporary file, and a start
> removes one that an earlier write left behind. See "How it was fixed" below.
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
it. A voucher that was copied works until it runs out, at most 7 days, and each
of the three WARNs about a loose file says so. The cache stays in the state
directory.

- **The WARN says "was not closed to other accounts"**, not that somebody read
  the file: the check looks at the entries, whatever right they give. Its field
  `found` names what was there. That includes the case where the owner and the
  entries could not be read at all.
- **A cache that could not be checked** causes a WARN of its own, and the next
  start checks again. One that cannot be opened at all is not used at that
  start either, and since `t9/168`'s pull request a second WARN says so, on macOS
  and Linux too. Since then the first read is also tried again on Windows, for
  just under a second, while another program holds the file. A file that is
  empty or no text counts as no cache, and nothing is logged.
- **When the service declines the mesh,** a cache that the start could not read is
  removed too, since `t9/168`'s pull request. Before, the next start used it again.
- **A temporary file that a stopped write left behind** holds a voucher too. On
  Windows a start removes it, with a cache or without one. That is silent when
  it works, and a WARN when it does not. On macOS and Linux it stays until the
  next write; other accounts cannot enter the state directory there.
- **A write that fails** removes its own temporary file, on every platform, and a
  WARN names one that it cannot remove. This was the one change for macOS and
  Linux until `t9/168`'s pull request.
- **On Windows the new file is synced** before the rename, so that a power cut
  leaves no empty cache. No test can show that.
- **A seat whose config has no `[mesh]` table** does not look at the file. It gets
  no new voucher either, and one that is still there runs out within 7 days.

Ten tests in `crates/proxenos-daemon/src/entitlement.rs`
(`tests::windows_custody`) and one for all platforms (`tests`) ran on a Windows
seat without administrator rights at
`a09c89074e1739f808d1871f42662794ec7e2c8f`. Each passed there without a splice.
Ten of the eleven were then shown to fail with one part of the fix taken out,
one test run each:

| What was taken out | Test that failed | Run |
|---|---|---|
| the check at the start | `a_cache_others_can_read_is_replaced_and_still_used` | `20261224-002705Z-9208-000000` |
| the WARN | the same | `20261224-002719Z-17704-000000` |
| the new file's own entries | `a_cache_written_into_an_open_folder_is_closed` | `20261224-002741Z-18556-000000` |
| a new temporary file at each write | `a_left_over_temp_file_opens_no_cache` | `20261224-002805Z-23692-000000` |
| the delete when the file cannot be replaced | `a_cache_that_cannot_be_replaced_is_deleted_and_still_used` | `20261224-002827Z-26744-000000` |
| the removal at the start | `a_left_over_temp_file_is_gone_after_a_start` | `20261224-002851Z-18056-000000` |
| the removal after a failed write | `a_cache_that_is_held_open_is_still_used_and_named` | `20261224-002913Z-27452-000000` |
| the WARN of `future/0216` | `a_withheld_cache_that_cannot_be_removed_is_named` | `20261224-002935Z-11360-000000` |
| the removal after a failed write | `a_failed_write_leaves_no_temp_file` | `20261224-002957Z-19020-000000` |
| the WARN for a cache that cannot be opened | `a_cache_that_cannot_be_opened_is_named` | `20261224-003019Z-26756-000000` |
| the WARN after a failed write | `a_failed_write_names_a_temp_file_it_cannot_remove` | `20261224-003040Z-16132-000000` |

The eleventh, `a_closed_cache_is_left_alone`, has only passed: no part of the fix
was taken out for it.

What `t9/168`'s pull request changed here was shown in the same way on 2026-12-24,
at `b7a752ad1d65aa329054f239762ffe643877e164`, on a Windows machine without
administrator rights. The runs of the table were made again there too, and each
test failed as before.

| What was taken out | Test that failed | Run |
|---|---|---|
| the second WARN, for a cache that cannot be read | `a_cache_that_cannot_be_read_is_named_at_the_start` | `20261224-090419Z-32976-000000` |
| the WARN for a withheld cache that cannot be read | `an_unreadable_cache_path_is_left_in_place_and_holds_nothing` | `20261224-090442Z-15132-000000` |
| the new try of the first read | `a_cache_that_is_let_go_in_time_is_used` | `20261224-090030Z-16824-000000` |
| the WARN after a failed write, on every platform | `a_failed_write_names_what_it_cannot_remove` | `20261224-090016Z-1752-000000` |
| the new try of a removal after a refusal | `a_refusal_clears_a_cache_that_the_start_did_not_read` | `20261224-090245Z-5052-000000` |
| the look whether there was a cache at the start | the same | `20261224-090320Z-32448-000000` |
| the silence after the first WARN of a removal | the same | `20261224-090347Z-21680-000000` |

Not shown: another account reading the file (the tests read its entries); a
running proxd (they call the daemon's own config path); the WARN for a cache
that opens for the first read and not for the check; that nothing is logged for a
file that is no text; and that the WARN after a failed write stays silent for a
file that is not there on a Linux file system that went read-only. That WARN
itself has a test on every platform since `t9/168`'s pull request
(`a_failed_write_names_what_it_cannot_remove`).
