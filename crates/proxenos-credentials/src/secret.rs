// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`Secret`] — the in-memory wrapper for credential bytes.
//!
//! This is the one place in the codebase where a secret is allowed to
//! live in process memory at all (outside the OS keychain). Every
//! invariant on this type exists to keep secrets out of debug output,
//! out of serialization, and out of comparison side channels.
//!
//! Reviewer warning: do not add `Display`, `Serialize`, `PartialEq`,
//! or any public field access to this type. Doing so breaks the only
//! guarantee the type provides. Four `compile_fail` doctests below
//! enforce these prohibitions; if any of them ever starts compiling,
//! a regression has landed.

use zeroize::Zeroizing;

/// In-memory secret bytes. Zeroized on drop. Implements `Debug` with
/// redaction; deliberately does **not** implement `Display`,
/// `Serialize`, or `PartialEq` — see the four `compile_fail` doctests
/// below for the enforcement.
///
/// The inner `Zeroizing<Vec<u8>>` is private. The only public accessor
/// is [`Secret::as_bytes`] which returns `&[u8]`; callers that need a
/// `&str` can use [`Secret::as_str`].
///
/// Reviewer warning: do not add a public constructor that bypasses
/// `Secret::new`, do not add a `From<String>` impl that consumes the
/// string without zeroizing it, and do not add `Display` /
/// `Serialize` / `PartialEq` impls. The compile_fail doctests catch
/// the most common regressions.
///
/// ```compile_fail
/// // External code must not be able to format a Secret via Display.
/// // If this doctest ever starts compiling, `Secret` has gained a
/// // `Display` impl and the redaction guarantee is broken.
/// use proxenos_credentials::Secret;
/// let s = Secret::new(b"hello".to_vec());
/// let _formatted = format!("{}", s);
/// ```
///
/// ```compile_fail
/// // External code must not be able to serialize a Secret via serde.
/// // If this doctest ever starts compiling, `Secret` has gained a
/// // `Serialize` impl and the secret bytes can leak through any
/// // serializer.
/// use proxenos_credentials::Secret;
/// let s = Secret::new(b"hello".to_vec());
/// let _json = serde_json::to_string(&s).unwrap();
/// ```
///
/// ```compile_fail
/// // External code must not be able to compare two Secrets for
/// // equality. If this doctest ever starts compiling, `Secret` has
/// // gained a `PartialEq` impl and timing side channels become a
/// // concern.
/// use proxenos_credentials::Secret;
/// let a = Secret::new(b"hello".to_vec());
/// let b = Secret::new(b"hello".to_vec());
/// let _ = a == b;
/// ```
///
/// ```compile_fail
/// // External code must not be able to read the inner Zeroizing
/// // field. If this doctest ever starts compiling, the inner field
/// // has been made `pub` and the redaction story is incomplete.
/// use proxenos_credentials::Secret;
/// let s = Secret::new(b"hello".to_vec());
/// let _bytes = s.0;
/// ```
#[derive(Clone)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    /// Construct a [`Secret`] from owned bytes. The input is moved
    /// into a `Zeroizing<Vec<u8>>` so it will be wiped on drop.
    ///
    /// Callers that received the bytes from a non-zeroizing source
    /// (e.g., a `String` from `rpassword`, a prost-decoded `bytes`
    /// field) should ensure the original buffer is also zeroized
    /// — `std::mem::take(&mut original)` followed by
    /// `Secret::new(taken)` is the canonical pattern at the IPC
    /// dispatch boundary.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Borrow the secret bytes. The returned slice is valid only as
    /// long as the [`Secret`] is alive.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Borrow the secret as a UTF-8 string, returning a UTF-8 error
    /// if the bytes are not valid UTF-8.
    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(&self.0)
    }

    /// Length of the secret in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the secret is empty (zero-length).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Construct a [`Secret`] directly from an already-Zeroizing buffer.
///
/// At the IPC dispatch boundary, secret bytes arrive as a
/// prost-decoded `Vec<u8>` and are immediately moved into a
/// `Zeroizing<Vec<u8>>` to keep the prost buffer scrubbed on drop.
/// Without this `From` impl, the dispatch handler had to call
/// `Secret::new(zeroizing.to_vec())` — which clones the inner `Vec`
/// (`Zeroizing<Vec<u8>>` derefs to `Vec<u8>::to_vec()`), allocates
/// a non-Zeroizing copy, and then wraps that copy in a fresh
/// `Zeroizing`. The brief non-Zeroizing copy was the documented
/// `Secret` double-copy gap that v1-prelim-housekeeping H.4 closes.
///
/// `From` consumes the input Zeroizing wrapper, so the SAME backing
/// buffer flows from the dispatch boundary into the broker without
/// reallocation or intermediate non-Zeroizing copies. The
/// compile-fail doctests on `Secret` (no `Display`, no `Serialize`,
/// no `PartialEq`, no public field access) are unaffected — `From`
/// is a different trait and doesn't leak anything.
impl From<zeroize::Zeroizing<Vec<u8>>> for Secret {
    fn from(bytes: zeroize::Zeroizing<Vec<u8>>) -> Self {
        Self(bytes)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret(<redacted, {} bytes>)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_bytes() {
        let s = Secret::new(b"sk-supersecret-token-do-not-leak".to_vec());
        let formatted = format!("{:?}", s);
        assert!(
            !formatted.contains("supersecret"),
            "Debug output leaked secret bytes: {formatted}"
        );
        assert!(
            formatted.contains("redacted"),
            "Debug output should mention redaction: {formatted}"
        );
        assert!(
            formatted.contains("32"),
            "Debug output should include byte length: {formatted}"
        );
    }

    #[test]
    fn as_bytes_round_trips() {
        let s = Secret::new(b"hello".to_vec());
        assert_eq!(s.as_bytes(), b"hello");
        assert_eq!(s.len(), 5);
        assert!(!s.is_empty());
    }

    #[test]
    fn as_str_returns_utf8() {
        let s = Secret::new(b"hello".to_vec());
        assert_eq!(s.as_str().unwrap(), "hello");
    }

    #[test]
    fn as_str_rejects_invalid_utf8() {
        let s = Secret::new(vec![0xff, 0xfe]);
        assert!(s.as_str().is_err());
    }

    #[test]
    fn empty_secret() {
        let s = Secret::new(Vec::new());
        assert!(s.is_empty());
        assert_eq!(s.len(), 0);
    }
}
