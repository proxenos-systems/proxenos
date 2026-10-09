# future/0132 — a pre-R39 Windows store refuses its own owner after upgrade

> **Status:** Resolved
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Nothing. No released store holds the placeholder; until the
> fix, the refusal below answered `internal`. R39 (`0abb56ee`, 2026-08-19) gave Windows
> named-pipe peers their real SID. Before it, every Windows peer was the
> placeholder `uid_or_sid` `"0"` (R39's commit message; the store's rows were
> not read), so a store created earlier holds ONE owner whose `local_os` auth
> method is keyed by `"0"`. After an upgrade the owner's
> real SID matches no auth method, and the users table is not empty, so
> `get_or_create_local_user` returns `AutoCreateRefused`. The dispatch door
> logs `auto-create refused; should be unreachable under peer-cred
> verification` and answers every IPC call `internal`, and the daemon
> otherwise starts normally: mesh presence, the grant plane and the audit
> chain all come up. Observed on mjolnir at gortyn/4.5 (2026-09-21) against the
> seat's August store, with `main` (`b21ce132`) and the phase-4 head alike
> (`docs/prds/gortyn/results/transcripts/M4.5-mjolnir.txt`, the control leg).
> **Trigger:** the next Windows seat upgraded from a pre-`0abb56ee` build, or
> any Windows packaging/installer work.
> **Resolved:** 2026-10-07 — PR #541, remedy 1: the refusal answers
> `unauthenticated` and logs both identities; remedies 2–3 declined, since no
> released Windows build produces the shape. Proven on mjolnir:
> `docs/prds/gortyn/results/windows-store-upgrade.md`.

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

## Resolution (2026-10-07)

Remedy 1 landed. The dispatch door answers `unauthenticated`, not
`internal`, and names neither identity. The identity store logs a WARN with
the stored `local_os` identities and the presented one, so a placeholder
owner reads as `stored=["{\"uid_or_sid\":\"0\"}"]` beside the real SID,
not as a daemon bug. The same commit serializes first-user creation.

Remedies 2 and 3 were declined (the operator, 2026-10-07). Only a Windows
store created before R39 holds the placeholder: `e1f7ab4e` (M12.1, 2026-06-28)
set every pipe peer's `uid` to 0, and R39 (`0abb56ee`, 2026-08-19, in 0.24.1)
ended it. No Windows build was released between them: the Windows bundle
producer landed 2026-08-22 (`1e03902d`), 0.25.0 was the first close to ship
one, and mjolnir's pre-R39 seat ran source builds rolled to a sha pin. The known stores are m74 and its
copy on mjolnir, and mjolnir's seat already runs a fresh store. A one-shot
re-key would add a permanent startup step and an audit kind to repair one
archived pre-release store. A general way to rebind a store's owner to
another OS account (a new account, a uid change, a store moved between
machines) is separate work that would apply on every OS.

On mjolnir (2026-10-08), the pre-R39 m74 store opened under PR #541's bundle,
and its `"0"` owner was refused `unauthenticated`, with the WARN naming
`stored=["{\"uid_or_sid\":\"0\"}"]` beside the presented SID. That is legs
L1, L1b and L2 of `docs/prds/gortyn/results/windows-store-upgrade.md`.
