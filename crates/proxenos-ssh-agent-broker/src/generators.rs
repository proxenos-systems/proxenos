// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Structured inputs, their wire encoders, test keys, and a mutation layer —
//! one generator set for the proptest twin in this crate and the cargo-fuzz
//! targets beside it. Behind the `generators` feature, which no production
//! build enables: the crate's own tests turn it on through a self
//! dev-dependency, the fuzz package through its manifest.
//!
//! Every input type derives [`arbitrary::Arbitrary`], so the fuzz targets take
//! it straight from libFuzzer's bytes and the proptest twin takes it from
//! `any::<Vec<u8>>()` through [`arbitrary::Unstructured`] — the same
//! distribution, two engines. The encoders write the well-formed shape of each
//! grammar; [`Mutation`] then damages one thing about the bytes, because
//! well-formed generators alone never reach a refusal arm.

use arbitrary::Arbitrary;
use ssh_key::{Algorithm, EcdsaCurve, PrivateKey};

use proxenos_grants::binding::BINDING_MAX_STRING_BYTES;

use crate::tbs::{Tbs, UserauthMethod};
use crate::wire::Writer;

/// Clamp a string to `BINDING_MAX_STRING_BYTES` on a char boundary, falling
/// back to `fallback` when nothing is left — what a grant field can equal, so
/// a well-formed generated blob is one the parser admits.
fn clamp_text(mut s: String, fallback: &str) -> String {
    while s.len() > BINDING_MAX_STRING_BYTES {
        s.pop();
    }
    if s.is_empty() { fallback.to_owned() } else { s }
}

/// The host-key algorithms a test can generate. RSA is deliberately absent:
/// generating an RSA key takes seconds in a debug build, so RSA is exercised
/// through the recorded vectors (a real sshd's `rsa-sha2-512` signatures).
#[derive(Arbitrary, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAlgorithm {
    /// `ssh-ed25519`
    Ed25519,
    /// `ecdsa-sha2-nistp256`
    EcdsaP256,
    /// `ecdsa-sha2-nistp384`
    EcdsaP384,
    /// `ecdsa-sha2-nistp521`
    EcdsaP521,
}

impl KeyAlgorithm {
    /// The wire name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ed25519 => "ssh-ed25519",
            Self::EcdsaP256 => "ecdsa-sha2-nistp256",
            Self::EcdsaP384 => "ecdsa-sha2-nistp384",
            Self::EcdsaP521 => "ecdsa-sha2-nistp521",
        }
    }

    fn ssh_key(self) -> Algorithm {
        match self {
            Self::Ed25519 => Algorithm::Ed25519,
            Self::EcdsaP256 => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
            Self::EcdsaP384 => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP384,
            },
            Self::EcdsaP521 => Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP521,
            },
        }
    }
}

/// A freshly generated keypair that can play a server host key (signing
/// session ids) or a user key (whose blob a request names).
#[derive(Debug, Clone)]
pub struct TestKey {
    private: PrivateKey,
    algorithm: KeyAlgorithm,
}

impl TestKey {
    /// Generate a key from the OS RNG.
    pub fn generate(algorithm: KeyAlgorithm) -> Self {
        let private = PrivateKey::random(&mut ssh_key::rand_core::OsRng, algorithm.ssh_key())
            .expect("key generation for a supported algorithm");
        Self { private, algorithm }
    }

    /// The algorithm.
    pub fn algorithm(&self) -> KeyAlgorithm {
        self.algorithm
    }

    /// The public key as a wire blob (`string algorithm || key fields`).
    pub fn public_blob(&self) -> Vec<u8> {
        self.private
            .public_key()
            .to_bytes()
            .expect("a generated key encodes")
    }

    /// Sign `message`, returning the wire signature blob (`string algorithm ||
    /// string data`) — what a server puts in `KEXDH_REPLY` and what a client
    /// relays in `session-bind@openssh.com`.
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        use ed25519_dalek::ed25519::signature::Signer as _;
        let signature = self
            .private
            .try_sign(message)
            .expect("signing with a generated key");
        Vec::try_from(signature).expect("a signature encodes")
    }
}

/// A `Writer` that also remembers where every `uint32` it wrote begins, so
/// [`Mutation::BumpLength`] can find the length words.
#[derive(Debug, Default)]
struct LayoutWriter {
    writer: Writer,
    len: usize,
    words: Vec<usize>,
}

impl LayoutWriter {
    fn u8(&mut self, b: u8) {
        self.writer.put_u8(b);
        self.len += 1;
    }
    fn u32(&mut self, w: u32) {
        self.words.push(self.len);
        self.writer.put_u32(w);
        self.len += 4;
    }
    fn string(&mut self, s: &[u8]) {
        self.u32(u32::try_from(s.len()).expect("under 4 GiB"));
        self.writer.put_raw(s);
        self.len += s.len();
    }
    fn raw(&mut self, s: &[u8]) {
        self.writer.put_raw(s);
        self.len += s.len();
    }
    fn finish(self) -> Encoded {
        Encoded {
            bytes: self.writer.into_bytes(),
            length_words: self.words,
        }
    }
}

/// Encoded bytes plus the offsets of their `uint32` words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    /// The wire bytes.
    pub bytes: Vec<u8>,
    /// Offsets of every `uint32` (length prefixes and the flags word).
    pub length_words: Vec<usize>,
}

/// A user key as a request names it: a plausible blob whose leading
/// algorithm string is what the parser reads. The body need not be a valid
/// point — user keys are hashed and forwarded, never parsed.
#[derive(Arbitrary, Debug, Clone, PartialEq, Eq)]
pub struct UserKeyBlob {
    /// `true` for an `ssh-rsa` name (the flags rule then wants 2 or 4).
    pub rsa: bool,
    /// The body after the algorithm string.
    pub body: Vec<u8>,
}

impl UserKeyBlob {
    /// The blob bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = LayoutWriter::default();
        w.string(if self.rsa { b"ssh-rsa" } else { b"ssh-ed25519" });
        w.raw(&self.body);
        w.finish().bytes
    }

    /// The flags a well-formed request for this key sends.
    pub fn well_formed_flags(&self) -> u32 {
        if self.rsa {
            crate::tbs::FLAG_RSA_SHA2_512
        } else {
            0
        }
    }
}

/// A well-formed userauth to-be-signed blob's free fields.
#[derive(Arbitrary, Debug, Clone, PartialEq, Eq)]
pub struct UserauthSpec {
    /// Session id bytes; clamped to `1..=128` by [`Self::encode`].
    pub session_id: Vec<u8>,
    /// The user name; sanitized to non-empty, NUL-free by [`Self::encode`].
    pub user: String,
    /// Whether to write the hostbound method (with `host_key`).
    pub hostbound: bool,
}

impl UserauthSpec {
    /// The session id as encoded: non-empty, at most 128 bytes.
    pub fn session_id(&self) -> Vec<u8> {
        let mut sid = self.session_id.clone();
        sid.truncate(crate::tbs::MAX_SESSION_ID_LEN);
        if sid.is_empty() {
            sid.push(0);
        }
        sid
    }

    /// The user as encoded: NULs dropped, clamped to the grant string bound
    /// (128 bytes, on a char boundary) so a well-formed blob parses, `u` if
    /// that leaves nothing.
    pub fn user(&self) -> String {
        clamp_text(self.user.chars().filter(|c| *c != '\0').collect(), "u")
    }

    /// Encode with `key` as the requested key and `host_key` as the server
    /// host key (used iff `hostbound`).
    pub fn encode(&self, key: &[u8], key_algorithm: &str, host_key: &[u8]) -> Encoded {
        let mut w = LayoutWriter::default();
        w.string(&self.session_id());
        w.u8(50);
        w.string(self.user().as_bytes());
        w.string(b"ssh-connection");
        w.string(if self.hostbound {
            b"publickey-hostbound-v00@openssh.com"
        } else {
            b"publickey"
        });
        w.u8(1);
        w.string(key_algorithm.as_bytes());
        w.string(key);
        if self.hostbound {
            w.string(host_key);
        }
        w.finish()
    }
}

/// A well-formed SSHSIG signed-data blob's free fields.
#[derive(Arbitrary, Debug, Clone, PartialEq, Eq)]
pub struct SshsigSpec {
    /// The namespace; sanitized to non-empty, NUL-free by [`Self::encode`].
    pub namespace: String,
    /// `sha512` when set, else `sha256`.
    pub sha512: bool,
    /// Digest material; sized to the algorithm by [`Self::encode`].
    pub digest: Vec<u8>,
}

impl SshsigSpec {
    /// The namespace as encoded: NULs dropped, clamped to the grant string
    /// bound (128 bytes), `git` if that leaves nothing.
    pub fn namespace(&self) -> String {
        clamp_text(
            self.namespace.chars().filter(|c| *c != '\0').collect(),
            "git",
        )
    }

    /// The digest as encoded: exactly 32 or 64 bytes.
    pub fn digest(&self) -> Vec<u8> {
        let len = if self.sha512 { 64 } else { 32 };
        let mut d = self.digest.clone();
        d.resize(len, 0x5A);
        d
    }

    /// Encode the signed-data blob.
    pub fn encode(&self) -> Encoded {
        let mut w = LayoutWriter::default();
        w.raw(b"SSHSIG");
        w.string(self.namespace().as_bytes());
        w.string(b"");
        w.string(if self.sha512 { b"sha512" } else { b"sha256" });
        w.string(&self.digest());
        w.finish()
    }
}

/// Encode a `SIGN_REQUEST` payload (after the type byte).
pub fn encode_sign_request(key: &[u8], data: &[u8], flags: u32) -> Encoded {
    let mut w = LayoutWriter::default();
    w.string(key);
    w.string(data);
    w.u32(flags);
    w.finish()
}

/// Encode a `session-bind@openssh.com` extension payload (after the type
/// byte): the name, then the four fields.
pub fn encode_session_bind(
    host_key: &[u8],
    session_id: &[u8],
    signature: &[u8],
    forwarding: u8,
) -> Encoded {
    let mut w = LayoutWriter::default();
    w.string(b"session-bind@openssh.com");
    w.string(host_key);
    w.string(session_id);
    w.string(signature);
    w.u8(forwarding);
    w.finish()
}

/// One damage to a well-formed encoding. Positions are reduced modulo the
/// encoding's size, so every value is meaningful for every input.
#[derive(Arbitrary, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mutation {
    /// Keep only the first `at` bytes.
    Truncate {
        /// Reduced modulo `len + 1`.
        at: u16,
    },
    /// Insert one byte.
    Insert {
        /// Reduced modulo `len + 1`.
        at: u16,
        /// The byte.
        byte: u8,
    },
    /// Flip one bit.
    FlipBit {
        /// Reduced modulo `len`.
        at: u16,
        /// Reduced modulo 8.
        bit: u8,
    },
    /// Add `delta` to one `uint32` word (a length prefix or the flags).
    BumpWord {
        /// Which word, reduced modulo the word count.
        which: u8,
        /// The signed change.
        delta: i8,
    },
}

impl Mutation {
    /// Apply to `encoded`, returning the damaged bytes. An empty encoding is
    /// returned unchanged.
    pub fn apply(self, encoded: &Encoded) -> Vec<u8> {
        let mut out = encoded.bytes.clone();
        let len = out.len();
        match self {
            Self::Truncate { at } => {
                out.truncate(usize::from(at) % (len + 1));
            }
            Self::Insert { at, byte } => {
                out.insert(usize::from(at) % (len + 1), byte);
            }
            Self::FlipBit { at, bit } => {
                if len > 0 {
                    out[usize::from(at) % len] ^= 1 << (bit % 8);
                }
            }
            Self::BumpWord { which, delta } => {
                if let Some(&at) = encoded
                    .length_words
                    .get(usize::from(which) % encoded.length_words.len().max(1))
                    && let Some(word) = out.get_mut(at..at + 4)
                {
                    let v = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
                    let v = v.wrapping_add_signed(i32::from(delta));
                    word.copy_from_slice(&v.to_be_bytes());
                }
            }
        }
        out
    }

    /// Whether this mutation can leave an encoding acceptable: a `FlipBit`
    /// inside free bytes and a zero `BumpWord` do; the others change the
    /// shape.
    pub fn is_shape_preserving(self) -> bool {
        matches!(self, Self::FlipBit { .. } | Self::BumpWord { delta: 0, .. })
    }
}

/// Re-encode a parsed to-be-signed blob with `key_blob` as its public key —
/// the canonical-encoding property's other half: `encode_tbs(parse(b)) == b`
/// for every accepted `b`.
pub fn encode_tbs(tbs: &Tbs<'_>, key_blob: &[u8]) -> Vec<u8> {
    let mut w = LayoutWriter::default();
    match tbs {
        Tbs::Userauth {
            session_id,
            user,
            method,
            algorithm,
            host_key,
        } => {
            w.string(session_id);
            w.u8(50);
            w.string(user.as_bytes());
            w.string(b"ssh-connection");
            w.string(match method {
                UserauthMethod::Publickey => b"publickey",
                UserauthMethod::PublickeyHostbound => b"publickey-hostbound-v00@openssh.com",
            });
            w.u8(1);
            w.string(algorithm.as_bytes());
            w.string(key_blob);
            if let Some(hk) = host_key {
                w.string(&hk.to_blob());
            }
        }
        Tbs::Sshsig {
            namespace,
            hash,
            digest,
        } => {
            w.raw(b"SSHSIG");
            w.string(namespace.as_bytes());
            w.string(b"");
            w.string(match hash {
                crate::tbs::SshsigHash::Sha256 => b"sha256",
                crate::tbs::SshsigHash::Sha512 => b"sha512",
            });
            w.string(digest);
        }
    }
    w.finish().bytes
}
