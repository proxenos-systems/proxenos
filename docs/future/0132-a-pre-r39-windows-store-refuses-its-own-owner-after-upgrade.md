# future/0132 — a pre-R39 Windows store refuses its own owner after upgrade

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** **Track windows-parity (T6, gortyn/phase-8)** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). R39 (`0abb56ee`, 2026-08-19) gave Windows named-pipe peers their
> real SID. Before it, every Windows peer was the placeholder `uid_or_sid` `"0"`
> (R39's commit message; the store's rows were not read), so a store created
> earlier holds ONE owner whose `local_os` auth method is keyed by `"0"`. After
> an upgrade the owner's real SID matches no auth method, and the users table is
> not empty, so `get_or_create_local_user` returns `AutoCreateRefused`. The
> dispatch door logs `auto-create refused; should be unreachable under peer-cred
> verification` and answers every IPC call `internal`, and the daemon otherwise
> starts normally: mesh presence, the grant plane and the audit chain all come
> up. Observed on mjolnir at gortyn/4.5 (2026-09-21) against the seat's August
> store, with `main` (`b21ce132`) and the phase-4 head alike
> (`docs/prds/gortyn/results/transcripts/M4.5-mjolnir.txt`, the control leg).
> **Trigger:** the next Windows seat upgraded from a pre-`0abb56ee` build, or
> any Windows packaging/installer work.

The seat still works as a mesh peer, so the failure reads like a daemon bug
rather than an identity mismatch. The log line says the case is unreachable,
and an operator has no supported way to re-bind the owner. gortyn/4.5 got
around it by starting a COPY of the seat with its `state.db` removed. That
works only because the mesh identity lives in the `mesh\` files, and it costs
the store's history.

Remedies, smallest first:
- Make the refusal say what happened: name the stored `local_os` identity
  and the presented one, and use a code other than `internal`.
- A one-shot migration: when the store holds exactly one owner, whose only
  `local_os` method is the literal `"0"`, and the peer arrives with a SID,
  re-key that method to the SID and audit the re-key. `"0"` is not a SID any
  real Windows principal can present, so the match is unambiguous.
- Refuse the upgrade at startup with a message instead of serving a daemon
  whose every IPC answer is `internal`.

The migration has to respect the append-only migrations rule and
`auth_methods.parameters`' canonical-JSON producer (CLAUDE.md §Audit &
identity). It re-keys a row's value and never changes the producer.
