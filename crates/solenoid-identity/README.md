# `solenoid-identity`

Users, sessions, authentication methods, and role bindings — the
identity primitives every later phase attributes operations to.

This crate exposes one trait, [`IdentityStore`][trait], and one
implementation, `SqliteIdentityStore`. Every mutating call emits a
typed audit event via [`solenoid-audit`][audit].

## Surface

```text
trait IdentityStore (Send + Sync, async)
  ├── get_or_create_local_user(OsUserInfo) -> User
  ├── open_session(User, ClientInfo)       -> Session   [emits session.opened]
  ├── close_session(SessionId, &str)       -> ()        [emits session.closed]
  ├── get_session(SessionId)               -> Option<Session>
  └── list_role_bindings(UserId)           -> Vec<RoleBinding>
```

The auto-creation path runs once (initial daemon startup against an
empty `users` table). Subsequent calls with a different
`OsUserInfo.uid_or_sid` return [`IdentityError::AutoCreateRefused`].
With peer-credential verification in `solenoid-ipc`, this branch is
unreachable in v1's runtime — the daemon will only see its own UID.
The error is preserved as an explicit, machine-readable refusal so
v2's multi-user runtime can wire a richer authentication policy
without a schema change.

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
in `crates/solenoid-store/src/lib.rs::two_users_have_disjoint_role_bindings`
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
[audit]: ../solenoid-audit
