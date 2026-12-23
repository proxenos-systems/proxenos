# Identity architecture

> Status: Phase 1 complete. This document tracks the v1 identity model
> as implemented; future phases will extend the schema, the
> `AuthMethod` enum, and the session lifecycle without breaking the
> Phase 1 invariants below.

## Goals

Phase 1's identity model has three jobs and no others:

1. **Authenticate the connecting client process** as the daemon's own
   OS user, and refuse anything else at the IPC boundary before
   application logic sees the connection.
2. **Persist users, sessions, and role bindings** in a schema that
   already supports v2's multi-user runtime — without a migration.
3. **Attribute every consequential action** in the audit log to a
   `(user, session)` pair (and, in later phases, `task` and
   `sandbox` too). The audit log is the system of record for "who
   did what".

What identity explicitly **does not** do in v1:

- No capability checks. `role_bindings` rows exist but no enforcement
  hangs off them yet — that's Phase 2.
- No remote authentication. No tokens, no SSO, no API keys. The
  trust root is the OS peer-credential check.
- No user management UI / CLI. The single user is auto-created by
  the first connection from the daemon's own account (see "Initial-user
  creation"); subsequent users would be added via
  direct SQL, but Phase 1 has no use case for that.

## Trust root: peer-credential verification

The first decision a daemon makes about a new connection is whether
the peer is the daemon's own OS user. This happens inside
`proxenos-ipc::Listener::accept` *before* the connection is yielded
to higher layers:

```
                      Linux                             macOS
                      ─────                             ─────
   accept ──► getsockopt(SO_PEERCRED)        ──► getpeereid()
              ↓                                  ↓
              uid == self_uid?                   uid == self_uid?
              ↓ yes                              ↓ yes
              return (PeerInfo, Connection)      return (PeerInfo, Connection)
              ↓ no                               ↓ no
              close + log + counter              close + log + counter
```

`PeerInfo { uid, pid }` is exposed on the `Connection` so later
phases can layer additional attribution on top (Phase 4 will use
the PID to recognise sandbox-originating connections). The
verification itself is in `proxenos-ipc/src/peer.rs`; it's one of
the three crates allowed to use `unsafe` per the README.

## Schema (migration 0001)

Five tables, all UUIDs as TEXT primary keys:

```text
users            (id, handle UNIQUE, display_name, status, created_at, updated_at)
auth_methods     (id, user_id FK, kind, parameters, created_at, last_used_at,
                  UNIQUE(kind, parameters))
sessions         (id, user_id FK, auth_method_id FK, client_name/_version/_host,
                  sandbox_id, opened_at, expires_at, closed_at, close_reason)
roles            (id, name, description)               -- seeded with owner/operator/observer/agent_admin
role_bindings    (id, user_id FK, role_id FK, scope, granted_by, granted_at,
                  expires_at, UNIQUE(user_id, role_id, scope))
```

The `sessions.sandbox_id` column is forward-declared for Phase 4 with
no FK constraint; Phase 4's migration will add the FK in lockstep
with the `sandboxes` table. The `audit_entries.actor_sandbox` column
is forward-declared the same way (migration 0002 later added its FK). **No Phase 1
table will ever require an `ALTER` for v2 multi-user runtime.**

### Canonical-JSON `parameters`

`auth_methods.parameters` is a JSON string. To make
`UNIQUE(kind, parameters)` byte-stable across processes and Rust
versions, the producer is locked to:

```rust
let mut map: BTreeMap<&str, &str> = BTreeMap::new();
map.insert("uid_or_sid", uid_or_sid);
serde_json::to_string(&map)?
```

`BTreeMap` guarantees lexicographic key order; `&str` values avoid
floating-point or non-canonical encodings. This is a normative
invariant — see CLAUDE.md §"Normative invariants".

## Session lifecycle

```
   ┌──────────────────────┐
   │   PeerInfo verified  │
   └──────────┬───────────┘
              ▼
   client sends OpenSession   ─►  the daemon's own account?
                                    yes: IdentityStore::get_or_create_local_user
                                    no:  IdentityStore::local_user (never creates)
                                  IdentityStore::open_session  ─►  audit: session.opened
              ▼
   ┌──────────────────────┐
   │   request loop       │
   │    Ping              │
   │    GetIdentity       │
   │    QueryAudit        │
   │    (second OpenSession → bad_request)
   │    (missing body     → bad_request)
   │    (shutdown signal  → unavailable, request_id 0)
   └──────────┬───────────┘
              ▼
   any exit path  ─►  IdentityStore::close_session  ─►  audit: session.closed
```

The dispatch loop lives in `proxenos-kernel/src/dispatch/mod.rs`. It is
biased on the cancellation token so a daemon shutdown wins over an
in-flight `recv()`. The eight wire error codes
(`unauthenticated`, `bad_request`, `session_expired`, `not_found`,
`unavailable`, `internal`, `permission_denied`, `revoked`) are
append-only forever; see `docs/architecture/invariants.md`.

## Audit events emitted

Phase 1 registers four payload kinds:

| `event_kind`        | When                                            | Payload                                       |
| ------------------- | ----------------------------------------------- | --------------------------------------------- |
| `session.opened`    | `IdentityStore::open_session` succeeds          | `client_name`, `client_version`, `client_host` |
| `session.closed`    | `IdentityStore::close_session`                  | `close_reason`                                |
| `session.expired`   | (reserved; Phase 1 has no expiry sweep)         | empty                                         |
| `user.created`      | the daemon's own account creates the owner      | `uid_or_sid`, `username`                      |

Each kind has a `// AUDITED: kind = "..."` marker in
`proto/audit_events.proto` and an `AuditPayload` impl in
`proxenos-audit/src/lib.rs`. The test
`proto_audited_markers_match_registered_kinds` enforces that the two
sides stay in lockstep at compile time. Adding a new kind requires
both sides; removing one is forbidden (audit history would lose
typed decoding).

## Initial-user creation

The owner is created by the first CONNECTION from the daemon's own
account, never at startup. The dispatch door compares the connecting
peer's OS identity (its uid on Unix, its SID on Windows) with the
daemon's own and calls `get_or_create_local_user` only when they are
equal; any other peer goes to `local_user`, which never creates. A
daemon that runs as LocalSystem creates no owner. Resolving the
daemon's own identity through the creating path at startup is a trap: on a
root-run daemon it would claim the single-user slot for root (see
`IdentityStore::seat_user`). Against an empty `users` table the store:

1. Inserts a `users` row.
2. Inserts an `auth_methods` row with `kind = 'local_os'` and the
   canonical-JSON `parameters` derived above.
3. Inserts a `role_bindings` row granting the `owner` role at scope
   `/**` with `granted_by = NULL`.
4. Emits `user.created`.

Later connections by the owner's identity find those rows without
taking a lock. Only a miss takes the write lock and repeats the lookup
and the empty-table check under it, so two first connections cannot both
become owner. A different identity gets `AutoCreateRefused` (on every
attempt, on an empty table too): the store logs the stored and
presented identities (WARN), and the door answers `unauthenticated`
naming neither. The transport's admission (the peer-uid check on Unix,
the pipe's DACL on Windows) keeps most such peers out, but not all: a
store whose owner was created under another uid (a restored state dir,
`sudo proxd`), LocalSystem on the Windows pipe, and a Windows store
created before R39 (`0abb56ee`), whose owner is keyed by the placeholder
`"0"` that no current peer presents (future/0132).

## v2 forward-compatibility plan

Concrete extensions that are designed for but not implemented in
Phase 1:

- **Additional `AuthMethod` variants.** `#[non_exhaustive]` on the
  enum reserves the right to add `Sso { provider, subject }`,
  `ApiToken { token_id }`, `WebAuthn { credential_id }`, etc.
  without breaking matches in downstream crates. The
  `auth_methods.kind` column already supports arbitrary strings;
  per-variant parameters JSON gets the same canonical-JSON
  treatment as `LocalOs`.
- **`Session.sandbox_id`** populated by Phase 4 when the connection
  PID maps to a tracked sandbox. The dispatch loop already passes
  it through; the column is in place.
- **`AuditEntry.actor_task` / `actor_sandbox`** populated by Phases
  5 and 4 respectively. The hash-input layout already commits to
  these fields' presence-byte slot, so adding values doesn't
  invalidate any existing chain.
- **Multi-user runtime.** The PRD's "secondary user creation flow"
  is unspecified for Phase 1 but the schema supports it. Likely
  v2 path: an admin syscall (Phase 2 capability-gated) that
  inserts a `users` row + `auth_methods` row directly, or
  delegated SSO via a new `AuthMethod` variant.

## Where to look

- **Code**: `crates/proxenos-identity/`, `crates/proxenos-ipc/src/peer.rs`,
  `crates/proxenos-kernel/src/dispatch.rs`.
- **Schema**: `crates/proxenos-store/migrations/0001_*.sql`,
  `crates/proxenos-store/migrations/0002_*.sql`.
- **Wire**: `proto/ipc.proto`, `proto/audit_events.proto`.
- **PRD**: `docs/foundation/phase-1-identity-and-foundation.md` (normative).
- **Per-crate READMEs**: `crates/proxenos-daemon/README.md`,
  `crates/proxenos-identity/README.md`.
