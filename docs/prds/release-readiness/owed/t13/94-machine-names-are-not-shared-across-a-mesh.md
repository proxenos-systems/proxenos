# owed/release-readiness/t13/94 — Machine names are not shared across a mesh

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** No. Planned AFTER the release work, nothing built before public release (the
> operator's word, rr-signed-names-when-1, 2026-11-14).
> **Filed:** 2026-11-15 — proxenos-cf, on the operator's rulings rr-signed-names-when-1,
> rr-signed-names-rename-1 and rr-signed-names-holder-1 (relayed by rr-arbiter-session), from
> the coordinator-roles design's part 3 survey; number assigned by proxenos-cf

## The limit

A machine's name lives only on the signing phone as a petname (`crates/proxenos-mesh-cert/src/lib.rs`
:17-19: "names live on the signing device as petnames, never on the wire"; ADR 0030). Every other
surface names a machine by its uuid, its eight words, or a per-box label (the desktop app's local
label map, a person's ssh alias file): `future/0065`, Resolved, records the doctrine that the only
form a name may take on the wire is a phone-signed name binding, and left that binding as the
naming doctrine's future, outside its own scope. Its Trigger is "demand for fleet-consistent
names across seats". On 2026-11-14 the operator ASKED, as a question, whether the coordinator can
safely distribute names (or the name assigned when a machine was added), noting the benefit.

## What the survey found (the coordinator-roles design, part 3: options only)

The coordinator-roles design at `e2753591` (`docs/prds/coordinator-roles/README.md`, part 3). Its
branch was retired on 2026-12-16; its commits are kept in the operator's private archive. It covers what is
recorded today; who may assert a name a seat can act on; three places a signed name could live
(the certificate, the snapshot, a separate root-signed record); who would then hold names (a table
by placement, basic-tier relay boxes and the join door included); and how each meets the
phone-compose and join-ceremony designs. No option picked; no format drafted.

## Stances for the later plan (the operator's; NOT approvals of any format)

- **When:** planned after the release work; nothing built before public release
  (rr-signed-names-when-1).
- **Rename:** if built, a name is renameable, and a rename is a signing act: the signed name always
  equals the phone's (rr-signed-names-rename-1). ADR 0030 decision 6 is unchanged.
- **Who may hold names:** nothing Proxenos runs may be able to read machine names
  (rr-signed-names-holder-1). The later plan sizes both ways of keeping that, and the operator
  chooses with the numbers: names only between the person's own machines; or names encrypted to
  the members AND signed, carried by the hosted coordinator. A stance, not a format approval.

## What is owed

A plan with its Warrant, after the release work: where a signed name lives, who holds it, how a
rename is signed and installed, what a seat may act on, and what the survey says every option must
settle: a frozen character rule for names, the uniqueness and reuse rule, and what a seat shows
when it has no signed name for a machine. It sizes both ways of keeping names unreadable to
anything Proxenos runs, including what encryption adds (a member-only key; a cipher and a key
exchange on the phone and the seats, which touches the export-compliance facts under rr-h6-1).
It names the doctrine change it needs (ADR 0030
decision 6 and the mesh-cert module comment) and returns to the operator by name. Close
when that plan is approved and built, or recorded as declined with the reason.

## Related

- `future/0065` (app-local display names; the naming doctrine).
- The coordinator-roles design (part 3's survey); the phone-compose design (the petname set on the
  add screen); the join-ceremony design (the new machine's row).
