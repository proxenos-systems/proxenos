# `proxenos-identity`

Users, sessions, authentication methods, and role bindings — the
identity primitives every later phase attributes operations to.

This crate exposes one trait, [`IdentityStore`][trait], and one
implementation, `SqliteIdentityStore`. Every mutating call emits a
typed audit event via [`proxenos-audit`][audit].

## Surface

```text
trait IdentityStore (Send + Sync, async)
  ├── get_or_create_local_user(OsUserInfo) -> User
  ├── local_user(&OsUserInfo)              -> User      [never creates]
  ├── open_session(User, ClientInfo)       -> Session   [emits session.opened]
  ├── close_session(SessionId, &str)       -> ()        [emits session.closed]
  ├── get_session(SessionId)               -> Option<Session>
  └── list_role_bindings(UserId)           -> Vec<RoleBinding>
```

The auto-creation path runs once: the first connection from the daemon's
own account against an empty `users` table, decided under the write lock so
two first connections cannot both become owner. The dispatch door decides who
that is and sends every other peer to `local_user`. A different
`OsUserInfo.uid_or_sid` gets
[`IdentityError::AutoCreateRefused`], logging the stored and presented
identities; the dispatch door answers `unauthenticated`. Peer
credentials keep most such peers out, but not all: a store whose owner
was created under another uid (a restored state dir, `sudo proxd`),
LocalSystem on the Windows pipe, and a pre-R39 Windows store whose
owner is keyed by the placeholder `"0"` (future/0132). The refusal is explicit and
machine-readable so v2's multi-user runtime can wire a richer
authentication policy without a schema change.

## Auth methods

Phase 1 ships exactly one variant:

```rust
#[non_exhaustive]
pub enum AuthMethod {
    LocalOs { uid_or_sid: String },
}
```

The `auth_methods` row's `parameters` column is canonical-JSON
serialized from a `BTreeMap<&str, &str>` to guarantee byte-stable
matching against the `UNIQUE(kind, parameters)` constraint. See
`docs/architecture/identity.md` for the full forward-compatibility
plan (`Sso`, `ApiToken`, `WebAuthn` etc.).

## Multi-user invariant

Even though v1 runs single-user, **the schema and types are
multi-user from day one**. The PRD's "multi-user schema test" lives
in `crates/proxenos-store/src/lib.rs::two_users_have_disjoint_role_bindings`
and inserts two users directly via SQL to prove that role bindings
are correctly scoped per `user_id`. Phase 1's auto-create runtime path
is the only place that constrains v1 to a single user; the persistence
layer does not.

## Specs

- `docs/foundation/phase-1-identity-and-foundation.md` — normative PRD,
  particularly §"Data model" and §"Session establishment".
- `docs/architecture/identity.md` — end-to-end identity architecture
  including peer-cred verification, session lifecycle, audit events,
  and v2 forward-compatibility notes.

[trait]: ./src/lib.rs
[audit]: ../proxenos-audit
