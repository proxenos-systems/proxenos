# Future 0002 — `Secret::new` double-copy at dispatch boundary

> **Status:** Open, minor.
> **Severity:** Trivial. Not blocking anything. 2× exposure window relative to perfect, but both copies are zeroized.
> **First flagged:** May 2026 code review.
> **Owner:** founder
> **Tracking:** optionally addressed by `prds/v1-prelim-housekeeping.md`; if not addressed there, persists as a tracked future tightening.

## Summary

In `solenoid-kernel/src/dispatch.rs`, the credential-enrollment handler does:

```rust
// secret_bytes is Zeroizing<Vec<u8>> at this point (good)
let secret = Secret::new(secret_bytes.to_vec());  // creates a second Zeroizing<Vec<u8>>
// broker call uses `secret`
// both `secret_bytes` and `secret` are zeroized on drop
```

The `.to_vec()` copies the bytes from the inbound zeroizing buffer into a *new* zeroizing buffer that `Secret::new` wraps. Both copies are correctly zeroized on drop, but two live copies exist during the broker call window.

## Why this is trivial

- **Both copies are Zeroizing.** No unzeroized heap memory ever holds the bytes.
- **The window is the broker call duration.** Bounded; not held across long async waits.
- **2× exposure is structurally identical to 1× exposure in any realistic attack scenario.** An attacker who can dump process memory at the right moment can see both copies just as easily as one.

## Why this is worth fixing eventually

- **Code-review hygiene.** A reviewer noticing this asks "why two copies?" and the answer is "for no good reason." Easier to fix than to explain.
- **The fix is ~10 lines.** `Secret::new` could take `Zeroizing<Vec<u8>>` directly via `From` impl, or take a closure that produces the bytes, or the dispatch handler could call `Secret::from_zeroizing(secret_bytes)` directly without `.to_vec()`.

## Proposed fix

Add a `From<Zeroizing<Vec<u8>>> for Secret` impl, and change the dispatch handler to use it:

```rust
// In solenoid-credentials/src/secret.rs:
impl From<Zeroizing<Vec<u8>>> for Secret {
    fn from(bytes: Zeroizing<Vec<u8>>) -> Self {
        // Take ownership; no copy.
        Self(bytes)
    }
}

// In dispatch.rs:
let secret = Secret::from(secret_bytes);
// secret_bytes is moved; no copy.
```

Caveat: requires `Secret(pub Zeroizing<Vec<u8>>)` field visibility or an alternative constructor. Currently `Secret`'s inner field visibility is `pub(crate)` to support the compile-fail doctests against `Display`/`Serialize`/`PartialEq`. The `From` impl preserves that invariant.

## What "fixed" looks like

- `dispatch.rs` calls `Secret::from(secret_bytes)` instead of `Secret::new(secret_bytes.to_vec())`.
- Same for `RotateCredentialRequest.new_secret` handling.
- A unit test confirms the new path doesn't introduce additional copies (e.g., by counting heap allocations under a tracking allocator, or by inspecting generated assembly).

## Cross-references

- `crates/solenoid-kernel/src/dispatch.rs` — enroll/rotate handlers
- `crates/solenoid-credentials/src/secret.rs` — `Secret` type
- `prds/v1-prelim-housekeeping.md` (forthcoming) — may bundle this fix
