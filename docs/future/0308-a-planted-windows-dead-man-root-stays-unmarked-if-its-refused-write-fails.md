# future/0308 — A planted Windows dead-man root stays unmarked if its `refused` write fails

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. `loopback-sshd-windows.ps1` creates its state
> root, secures it, and refuses when an entry appeared before the ACL
> landed. It records that refusal with a `refused` marker so that every
> later verb refuses the root too. The marker write is best-effort. If it
> fails, the current run still refuses, but the next one sees an existing,
> correctly secured root with no marker and accepts it, planted entry
> included.
> **Trigger:** any work on the Windows dead-man's root lifecycle, or a seat
> whose root is found holding an entry `deadman` did not write.
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass: A8-06 and the verification's N2 made the marker's READ fault-safe;
> this is its WRITE); runbook §4b, "A refused state root".

## What is there today

`Sys-SecureRoot` creates the root (owner Administrators; protected
SYSTEM + Administrators ACL), then calls `Refuse-IfPlanted`. If the root is
not empty, `Refuse-IfPlanted` tries to write `refused` and throws
"remove it by hand, then rerun"; a failed write is swallowed. For a root
that already EXISTS, `Sys-SecureRoot` checks only the ACL (`Get-RootRefusal`)
and never looks for a planted entry again.

## Why it is narrow

The marker write fails only when an elevated process cannot write a file
into a directory that it has just created and secured for SYSTEM and
Administrators. The refusing run still says "remove it by hand". Someone
who plants a `refused` marker themselves only makes the root refuse, which
is the safe direction.

## What a fix decides

- Whether an existing root is checked for entries that `deadman` never
  writes (anything outside the known record set), which would refuse a
  planted root even with no marker.
- Or whether a failed marker write should make the refusal louder, naming
  the root as one that must be removed before any rerun. That still relies
  on the operator.
