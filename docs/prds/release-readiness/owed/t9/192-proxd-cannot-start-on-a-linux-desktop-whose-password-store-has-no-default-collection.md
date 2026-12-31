# owed/release-readiness/t9/192 — proxd cannot start on a Linux desktop whose password store has no default collection

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-31): a known limit in the notes of the first Linux release.
> **Filed:** 2026-12-31 — the fix of `t9/178`, by reading the libraries' source, then a run

## The gap

A Linux password store (the Secret Service) keeps its entries in collections, and one of them can be named as the
default. A desktop account can have a running store and no default collection yet. Then `proxd` does not start: its
check at startup ends at once with "permission denied", each time, and the login service starts it again every 2 seconds.

**Seen on 2026-12-31** with a real store, gnome-keyring 40.0, in an Ubuntu 22.04 container: started without a password in
a new home folder, it names no default collection and has only the one for the session. `proxd` ended after 0.1 seconds.

By the source: `keyring` 3.6.3 searches for the entry first. With no hit it asks `dbus-secret-service` 4.1.0 for the
default collection, which answers `NoResult` when there is none, and `keyring` turns that into `NoStorageAccess`, our
"permission denied". It would not make the collection later either: for the name `default` its `create_collection` only
looks the collection up again.

## Bounds

- Not seen: a real desktop login. An account that logs in without a password from its first day is a likely case, since
  nobody gives the store a password then. Another program on the desktop may make the collection first.
- Older than the fix of `t9/178`, by reading: before it the write, now the read, meets the same answer.
- `docs/user/credentials-wsl.md` has the steps that make a collection by hand on WSL, and since the fix of `t9/178` it
  says that "backend doctor put failed" with "permission denied" means this case. No text for a Linux desktop does.
- An account with a default collection is not affected by this, also when the collection is locked.

## Candidate fix

**In the notes of the first Linux release,** as a known limit: "If your desktop's password store has no default keyring,
Proxenos does not start. Create a default keyring in your desktop's password program, then start Proxenos again."

**Words, once a user reports it** (operator, 2026-12-31). Drafted, and nobody has tried the desktop's steps:
- the error, on Linux, when the store refuses the test entry: "the password store refused the test entry. It may have no
  default keyring. How to create one:" and the address of "Troubleshooting" in `docs/user/credentials-wsl.md`;
- there: "On a Linux desktop with GNOME, open Passwords and Keys, create a password keyring, and set it as the default.
  Then start Proxenos again."

Not chosen: `proxd` asks the store to make a default collection. The desktop then asks the person for a new password, so
`proxd` opens a prompt that it does not open today.
