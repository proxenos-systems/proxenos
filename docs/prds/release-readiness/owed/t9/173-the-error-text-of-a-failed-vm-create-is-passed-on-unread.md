# owed/release-readiness/t9/173 — the error text of a failed VM create is passed on unread

> **Status:** Owed
> **Kind:** hardening
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it).
> **Filed:** 2026-12-23 — the mesh-door lane, with t9/172

## The gap

When a create on a VM tier fails, proxd adds none of its own data to the error, but it passes on the VMM's or HCS's own
error text unshortened: into its log at WARN, the audit row and the caller's error, and on Windows into the helper's log.
The request that failed carried the guest's command line, with the user's literal values and the control nonce. On
Windows it is not known whether an error text can quote a part of it. t9/172's check is on console lines only.

## Bounds

- **Linux: no, by reading.** Firecracker v1.19.0, which we ship since PR #1060, answers a refused command line with one
  of a few fixed sentences (its `vmm_config/boot_source.rs`, and `cmdline/mod.rs` of linux-loader 0.14.0; read on
  2026-12-24). One of them names a key, on a path that does not take our line. v1.16.2 with linux-loader 0.13.2 had the
  same sentences. A new Firecracker version has to be read again. The request itself, which the VMM logs, is t9/172's.
- **Windows (HCS): not known.** Its error can come with a result document, whose text is Windows' own.
- **macOS (AVF): not read.** The framework's error text is Apple's own.
- The two such errors found in the repository's logs, one VMM and one HCS, quote nothing.

## Candidate fix

- First a look: on Windows, make a create fail with a made-up value on the line, and read the error text.
- If it can quote the line: t9/172's check on the text before it is logged, recorded or returned. That drops the whole
  text, so the caller then needs another way to learn what failed.
