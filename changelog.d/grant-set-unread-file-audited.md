section: Changed

- **A grant-set file proxd cannot read while it runs is now recorded.** On a
  poll, a file that is there but was not read keeps the installed set as
  before, and now also logs a warning and appends `grant.set_rejected` with
  the new reason `custody_refused` (Windows: the file, or its directory, is
  owned by, or grants, another account) or `read_failed` (any other failed read, such as
  permissions on macOS or Linux, or on Windows a file another program still
  holds open or locked at a second poll), once per refused file and again
  when the file changes, rather than every poll. A revocation copied in
  unreadable no longer goes unnoticed until the next restart refuses.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
