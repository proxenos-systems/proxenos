# future/0309 — Windows trusted reads keep pre-opened handles and follow reparse points

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. On Windows, proxd reads `config.toml`, the
> mesh root, the snapshot, the grant set and `ssh\host-pins` through one
> handle and judges that handle's owner and DACL (the gortyn/phase-8 Astra
> round, A8-01 and A8-02). Three gaps remain. A write handle another account
> opened while a file's DACL was loose keeps its access after the DACL is
> fixed. Through a symbolic link or junction, the target file is judged
> on its handle, but the directory judged is the one the path names. And the
> store's own check of `state.db`, its side files and `config.toml` judges a
> link itself, not the file behind it (measured with a junction only).
> **Trigger:** trusted-read work on Windows, a seat whose state directory
> sits on a deduplicated or cloud-synced volume, or a trusted file found
> loose on a seat.
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass: the local pre-check and its delta); `future/0307` (the keyfiles'
> older check).

## What is there today

`proxenos_ipc::read_trusted_file` and `read_trusted_file_and_dir` open the
file with std's default share mode (read, write and delete shared). They
judge the handle's security, then read from that same handle. The
containing directory, or, when the file is absent, its first existing
ancestor, is judged by name.

## The gaps

- **Pre-opened handles.** Windows checks access when a handle is opened,
  not on each write. An account that held write access while a file's DACL
  was loose, and opened a handle then, keeps writing through it after
  `icacls /reset`. That account already controlled the bytes while the file
  was loose, so the remedy is to replace the file with proxd stopped.
- **Reparse points.** A link or junction in the path means the directory
  judged is not the one holding the opened file. To plant one inside a
  custody directory, an account needs write access there, which the
  directory rule refuses. An ancestor above the judged directory is not
  checked.
  **Update (2026-12-22):** the store's own check, which reads the security of
  `state.db`, its side files and `config.toml` by name, judges a link itself
  and not the file behind it. The reads above judge the target. Measured with
  a junction only, not with a symbolic link.

## What was tried and withdrawn (2026-10-16)

The local pre-check closed the first two gaps, and its one delta pass found that each
closing fix did more harm than the gap it closed:

- **Opening with `FILE_SHARE_READ` only.** This refuses a reader while
  another process holds a writer. But for the length of every read, it also
  blocks every external writer, rename-over and delete. A grant set (a
  revocation included) or a snapshot delivered during a poll then fails to
  land, and a boot read collides with a copy in progress.
- **Refusing any file or directory carrying `FILE_ATTRIBUTE_REPARSE_POINT`.**
  This also refuses reparse points that are not links: Data Deduplication
  stubs, Cloud Files (OneDrive) placeholders, container overlays. It missed
  a junction ancestor in the absent-file walk, did not cover `config.toml`,
  and was itself a name-after-open check.

## What a fix decides

- For handles: whether to detect an existing writer without blocking new
  ones (no share mode does both), or to record the file's identity and
  length between reads.
- For reparse points: refuse only name-surrogate tags
  (`IsReparseTagNameSurrogate`, read from the handle with
  `FileAttributeTagInfo`), or compare `GetFinalPathNameByHandleW` with the
  path that was judged. Either needs measured behaviour on a deduplicated
  volume and under a Cloud Files sync root.
