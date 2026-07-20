# future/0002 — `Secret::new` double-copy at dispatch boundary

> **Status:** Resolved
> **Kind:** defect
> **Severity:** trivial
> **Resolved:** v1.0 prelim-housekeeping H.4 (2026-05-21) — via H.4 of
> `prds/v1-prelim-housekeeping.md`.
> **Blocking:** Not blocking any release; optionally bundled with
> v1.0/prelim-housekeeping
> **Note:** Trivial (when open). 2× exposure window relative to perfect,
> both copies Zeroizing.
> **First flagged:** May 2026 code review.
> **Owner:** founder

## Summary (historical)

In `proxenos-kernel/src/dispatch.rs`, both the enroll and rotate
credential handlers did:

```rust
// secret_bytes: Zeroizing<Vec<u8>>, from std::mem::take of the
// prost-owned buffer (good — the original IPC buffer is wiped on
// drop of secret_bytes).
let secret = Secret::new(secret_bytes.to_vec());
```

The `.to_vec()` call dereferences the `Zeroizing<Vec<u8>>` to `Vec<u8>`,
clones the inner `Vec` into a fresh non-Zeroizing allocation, and
passes that allocation to `Secret::new` which wraps it in a NEW
`Zeroizing<Vec<u8>>`. Two live Zeroizing copies exist during the
broker call window plus one brief non-Zeroizing intermediate
allocation during the clone.

## Resolution

H.4 added `impl From<zeroize::Zeroizing<Vec<u8>>> for Secret` in
`crates/proxenos-credentials/src/secret.rs`. The dispatch handlers
now use:

```rust
let secret = Secret::from(secret_bytes);
```

`From` consumes the input Zeroizing wrapper and moves it into the
Secret's private inner field. The SAME backing buffer flows from
the dispatch boundary into the broker — no clone, no intermediate
non-Zeroizing copy. Only one Zeroizing buffer exists at any given
moment, and it's wiped when the Secret drops.

The four compile-fail doctests on `Secret` (no `Display`, no
`Serialize`, no `PartialEq`, no public field access) are unaffected
by adding `From` — different trait, no information leak.

## What "fixed" looks like (post-resolution checklist)

- ✅ `From<Zeroizing<Vec<u8>>> for Secret` lives in `secret.rs` next
  to the existing `Secret::new` constructor.
- ✅ `handle_enroll_credential` in `dispatch.rs` uses `Secret::from(secret_bytes)`.
- ✅ `handle_rotate_credential` in `dispatch.rs` uses `Secret::from(secret_bytes)`.
- ✅ `Secret`'s compile-fail doctests still compile-fail (the
  acceptance gate's `cargo test --workspace` exercises them on every
  run).
- ✅ No allocation-tracking unit test added (deferred — the compile-
  fail doctests + the `From` impl's direct field-move are sufficient
  proof; a tracking-allocator test would be heavyweight relative to
  the trivial severity of the original gap).

## Cross-references

- `crates/proxenos-credentials/src/secret.rs` — `Secret` type +
  `From<Zeroizing<Vec<u8>>>` impl.
- `crates/proxenos-kernel/src/dispatch.rs` — enroll / rotate handlers.
- `prds/v1-prelim-housekeeping.md` H.4 — work item.
