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
    let mut scalar = [0; 4];
    s.retain(|c| {
        proxenos_grants::binding::request_string_is_renderable(c.encode_utf8(&mut scalar))
    });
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
        let private = PrivateKey::random(
            &mut ssh_key::rand_core::UnwrapErr(ssh_key::getrandom::SysRng),
            algorithm.ssh_key(),
        )
        .expect("key generation for a supported algorithm");
        Self { private, algorithm }
    }

    /// Generate a key deterministically from `seed` (ChaCha20): the same seed
    /// is the same key in every process, so a fuzz artifact or a proptest
    /// regression seed that names a fixture key replays. Ed25519 (RFC 8032)
    /// and the RustCrypto ECDSA signers (RFC 6979) are deterministic too, so
    /// a signature over a fixed message replays with the key.
    pub fn from_seed(algorithm: KeyAlgorithm, seed: [u8; 32]) -> Self {
        use ssh_key::rand_core::SeedableRng as _;
        let mut rng = chacha20::ChaCha20Rng::from_seed(seed);
        let private = PrivateKey::random(&mut rng, algorithm.ssh_key())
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
    /// The user name; sanitized to non-empty, renderable text by [`Self::encode`].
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

    /// The user as encoded: forbidden scalars dropped, clamped to the grant string bound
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
    /// The namespace; sanitized to non-empty, renderable text by [`Self::encode`].
    pub namespace: String,
    /// `sha512` when set, else `sha256`.
    pub sha512: bool,
    /// Digest material; sized to the algorithm by [`Self::encode`].
    pub digest: Vec<u8>,
}

impl SshsigSpec {
    /// The namespace as encoded: forbidden scalars dropped, clamped to the grant string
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

// ---- the connection driver's fixtures (P3-7) ----
//
// A fake upstream agent, a Rig that drives a `Connection` against it under a
// scripted verdict sequence, an `Op` grammar for the proptest twin and the
// S2b fuzz targets, and the `assert_invariants` contract both share. No
// trait: the daemon door and this Rig are the two drivers, each concrete.

use std::collections::VecDeque;

/// Re-exported for the fuzz package, whose scripted verdicts name a
/// grant-plane reason without depending on `proxenos-grants` itself.
pub use proxenos_grants::DenyReason;

use crate::connection::{Connection, Outcome, Record, Step, UpstreamFailure};
use crate::fingerprint::Fingerprint;
use crate::framing::{Frame, FrameDecoder, encode_frame};
use crate::identities::{Coverage, parse_identities_answer};
use crate::message::{extension_failure, failure, kind, reply, success};
use crate::session_bind::BoundBy;

/// A fault the fake upstream injects instead of answering normally.
#[derive(Arbitrary, Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Answer normally.
    Healthy,
    /// The daemon cannot reach the agent at all.
    Unavailable,
    /// A locked agent: `12 || 0` to identities, `SSH_AGENT_FAILURE` to a
    /// signature.
    Locked,
    /// Answer every request with a bare frame of this type.
    Reply(u8),
    /// Answer with bytes that may not frame.
    Garbage(Vec<u8>),
}

/// What the fake handed back for one request.
enum UpstreamOutcome {
    /// Reply bytes (which the Rig frames, or fails to).
    Bytes(Vec<u8>),
    /// The agent was unreachable.
    Unavailable,
}

/// A stand-in for the operator's agent: it holds a fixed set of keys, answers
/// `REQUEST_IDENTITIES` and `SIGN_REQUEST`, injects a [`Fault`], and logs every
/// request type it actually saw — so a test can assert the fake saw nothing on
/// a refused request. A scripted mode replays recorded agent→client frames by
/// the request type they answer.
#[derive(Debug)]
pub struct FakeUpstream {
    keys: Vec<TestKey>,
    fault: Fault,
    seen: Vec<u8>,
    /// `(request_type, reply_bytes)` recorded frames, consumed in order per
    /// request type. `Some` puts the fake in replay mode.
    scripted: Option<VecDeque<(u8, Vec<u8>)>>,
}

impl FakeUpstream {
    /// A healthy fake holding `keys`.
    pub fn new(keys: Vec<TestKey>) -> Self {
        Self {
            keys,
            fault: Fault::Healthy,
            seen: Vec::new(),
            scripted: None,
        }
    }

    /// A fake that injects `fault`.
    pub fn with_fault(keys: Vec<TestKey>, fault: Fault) -> Self {
        Self {
            keys,
            fault,
            seen: Vec::new(),
            scripted: None,
        }
    }

    /// A fake that replays recorded `(request_type, reply_bytes)` frames.
    pub fn scripted(frames: Vec<(u8, Vec<u8>)>) -> Self {
        Self {
            keys: Vec::new(),
            fault: Fault::Healthy,
            seen: Vec::new(),
            scripted: Some(frames.into()),
        }
    }

    /// Every request type the fake was asked, in order.
    pub fn seen(&self) -> &[u8] {
        &self.seen
    }

    /// The fake's `IDENTITIES_ANSWER` for its held keys, comments the fixture
    /// labels (never a fingerprint).
    pub fn identities_blob(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.put_u32(u32::try_from(self.keys.len()).expect("few fixture keys"));
        for (i, key) in self.keys.iter().enumerate() {
            w.put_string(&key.public_blob());
            w.put_string(format!("fixture-{i}").as_bytes());
        }
        encode_frame(reply::IDENTITIES_ANSWER, &w.into_bytes()).expect("small answer")
    }

    /// The blobs a healthy fake lists, in its order — the reference for the
    /// identities invariant. `None` in scripted mode, where the recorded
    /// answer's order is the recording's, not the fake's.
    fn upstream_blobs(&self) -> Option<Vec<Vec<u8>>> {
        self.scripted
            .is_none()
            .then(|| self.keys.iter().map(TestKey::public_blob).collect())
    }

    fn replay(&mut self, request_type: u8) -> Option<Vec<u8>> {
        let queue = self.scripted.as_mut()?;
        // The first recorded reply matching this request type (recorded 6s —
        // OpenSSH's own bind SUCCESS — are not indexed here).
        let pos = queue.iter().position(|(t, _)| *t == request_type)?;
        queue.remove(pos).map(|(_, bytes)| bytes)
    }

    fn on_request_identities(&mut self) -> UpstreamOutcome {
        self.seen.push(kind::REQUEST_IDENTITIES);
        if let Some(bytes) = self.replay(kind::REQUEST_IDENTITIES) {
            return UpstreamOutcome::Bytes(bytes);
        }
        match &self.fault {
            Fault::Healthy => UpstreamOutcome::Bytes(self.identities_blob()),
            Fault::Unavailable => UpstreamOutcome::Unavailable,
            Fault::Locked => UpstreamOutcome::Bytes(
                encode_frame(reply::IDENTITIES_ANSWER, &0u32.to_be_bytes()).expect("empty answer"),
            ),
            Fault::Reply(b) => UpstreamOutcome::Bytes(encode_frame(*b, &[]).expect("one byte")),
            Fault::Garbage(g) => UpstreamOutcome::Bytes(g.clone()),
        }
    }

    fn on_sign(&mut self, upstream_frame: &[u8]) -> UpstreamOutcome {
        // The type byte the driver actually wrote, not the one it meant to:
        // a forward under the wrong type is what I4 (and the byte-identity
        // row) must see.
        let forwarded_kind = upstream_frame.get(4).copied().unwrap_or(0);
        self.seen.push(forwarded_kind);
        if forwarded_kind != kind::SIGN_REQUEST {
            return UpstreamOutcome::Bytes(encode_frame(reply::FAILURE, &[]).unwrap());
        }
        if let Some(bytes) = self.replay(kind::SIGN_REQUEST) {
            return UpstreamOutcome::Bytes(bytes);
        }
        match &self.fault {
            Fault::Unavailable => return UpstreamOutcome::Unavailable,
            Fault::Locked => {
                return UpstreamOutcome::Bytes(encode_frame(reply::FAILURE, &[]).unwrap());
            }
            Fault::Reply(b) => return UpstreamOutcome::Bytes(encode_frame(*b, &[]).unwrap()),
            Fault::Garbage(g) => return UpstreamOutcome::Bytes(g.clone()),
            Fault::Healthy => {}
        }
        // The daemon forwarded `13 || payload`; sign the `data` with the held
        // key whose blob the request names, else refuse (5) like an agent that
        // lacks the key.
        let payload = &upstream_frame[5.min(upstream_frame.len())..];
        let Ok(request) = crate::tbs::parse_sign_request(payload) else {
            return UpstreamOutcome::Bytes(encode_frame(reply::FAILURE, &[]).unwrap());
        };
        let held = self
            .keys
            .iter()
            .find(|k| k.public_blob() == request.key_blob);
        match held {
            Some(key) => {
                let mut w = Writer::new();
                w.put_string(&key.sign(request.data));
                UpstreamOutcome::Bytes(
                    encode_frame(reply::SIGN_RESPONSE, &w.into_bytes()).expect("small response"),
                )
            }
            None => UpstreamOutcome::Bytes(encode_frame(reply::FAILURE, &[]).unwrap()),
        }
    }
}

/// What the Rig's script says to do with one SIGN effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptedVerdict {
    /// Authorize; the fake then signs (or refuses if it lacks the key).
    Allow,
    /// Refuse with this grant-plane reason.
    Deny(DenyReason),
}

/// Decode one frame from `bytes`, or `None` if they do not frame.
fn decode_one(bytes: &[u8]) -> Option<Frame> {
    let mut dec = FrameDecoder::new();
    dec.push(bytes).ok()?;
    dec.next_frame().ok().flatten()
}

/// A `Connection` driven against a [`FakeUpstream`] under a scripted verdict
/// sequence, with a covered-key set and posture. Named `Rig`, never `Harness`.
#[derive(Debug)]
pub struct Rig {
    conn: Connection,
    fake: FakeUpstream,
    script: VecDeque<ScriptedVerdict>,
    keys: Vec<Fingerprint>,
    advisory: bool,
    /// Every reply frame sent to the sandbox, in order.
    pub sent: Vec<Vec<u8>>,
}

impl Rig {
    /// A rig over `fake`, covering `keys`, enforcing (not advisory), every
    /// SIGN allowed unless a deny is scripted.
    pub fn new(fake: FakeUpstream, keys: Vec<Fingerprint>) -> Self {
        Self {
            conn: Connection::new(),
            fake,
            script: VecDeque::new(),
            keys,
            advisory: false,
            sent: Vec::new(),
        }
    }

    /// Set the verdict script (one entry consumed per SIGN effect; `Allow`
    /// when the script is empty).
    pub fn with_script(mut self, script: impl IntoIterator<Item = ScriptedVerdict>) -> Self {
        self.script = script.into_iter().collect();
        self
    }

    /// Switch the posture to advisory (`audit`).
    pub fn advisory(mut self) -> Self {
        self.advisory = true;
        self
    }

    /// The fake, for `seen`-log assertions.
    pub fn fake(&self) -> &FakeUpstream {
        &self.fake
    }

    /// Push `bytes` and drain every ready step, resolving each effect against
    /// the fake. Bounded to `bytes.len() / 5 + 1` calls to `next` — the
    /// smallest frame is five bytes, so a well-formed stream is fully drained
    /// and a malformed one cannot spin.
    pub fn drive(&mut self, bytes: &[u8]) -> Vec<Record> {
        let mut records = Vec::new();
        if self.conn.push(bytes).is_err() {
            return records;
        }
        let cap = bytes.len() / 5 + 1;
        for _ in 0..cap {
            let keys = self.keys.clone();
            let cov = Coverage {
                keys: &keys,
                advisory: self.advisory,
                approval: None,
            };
            let step = match self.conn.next(&cov) {
                Ok(Some(s)) => s,
                _ => break,
            };
            let (frame, record) = match step {
                Step::Reply { frame, record } => (frame, record),
                Step::Identities(p) => resolve_identities(p, &mut self.fake, &cov),
                Step::Sign(p) => resolve_sign(p, &mut self.fake, &mut self.script),
            };
            self.sent.push(frame);
            records.push(record);
        }
        records
    }
}

fn resolve_identities(
    pending: crate::connection::IdentitiesPending<'_>,
    fake: &mut FakeUpstream,
    cov: &Coverage<'_>,
) -> (Vec<u8>, Record) {
    match fake.on_request_identities() {
        UpstreamOutcome::Unavailable => pending.unavailable(),
        UpstreamOutcome::Bytes(bytes) => match decode_one(&bytes) {
            Some(frame) => pending.answer(&frame, cov),
            None => pending.failed(UpstreamFailure::ReplyNotFramed),
        },
    }
}

fn resolve_sign(
    pending: crate::connection::SignPending<'_>,
    fake: &mut FakeUpstream,
    script: &mut VecDeque<ScriptedVerdict>,
) -> (Vec<u8>, Record) {
    match script.pop_front().unwrap_or(ScriptedVerdict::Allow) {
        ScriptedVerdict::Deny(reason) => pending.deny(reason),
        ScriptedVerdict::Allow => {
            let forward = pending.allow();
            match fake.on_sign(&forward.upstream_frame) {
                UpstreamOutcome::Unavailable => forward.unavailable(),
                UpstreamOutcome::Bytes(bytes) => match decode_one(&bytes) {
                    Some(frame) => forward.relay(&frame),
                    None => forward.failed(UpstreamFailure::ReplyNotFramed),
                },
            }
        }
    }
}

/// A key by index into a fixed pool, so a generated op names a real key
/// deterministically without generating one per case.
#[derive(Arbitrary, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignKey(pub u8);

impl SignKey {
    fn key(self) -> &'static TestKey {
        let pool = key_pool();
        &pool[usize::from(self.0) % pool.len()]
    }
}

/// One request an [`Op`] sequence turns into bytes.
#[derive(Arbitrary, Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// A `session-bind@openssh.com`, verifying iff `forwarding` is false.
    Bind {
        /// The server whose key signs the session id.
        server: SignKey,
        /// A forwarding bind (taints).
        forwarding: bool,
    },
    /// A `REQUEST_IDENTITIES`.
    RequestIdentities,
    /// A `query` extension.
    Query,
    /// A `SIGN_REQUEST`; `host` present makes it hostbound; `allow` scripts
    /// the verdict.
    Sign {
        /// The signing key.
        key: SignKey,
        /// The hostbound server key, if any.
        host: Option<SignKey>,
        /// Allow the signature (else deny with a rotating reason).
        allow: bool,
    },
    /// A forbidden request type (ADD_IDENTITY).
    Forbidden,
    /// An undefined type byte.
    Unknown(u8),
}

/// The fixed key pool the ops and the fake draw from: one seeded key per
/// algorithm, so a fuzz artifact or a proptest regression seed names the
/// same keys in every process.
fn key_pool() -> &'static [TestKey; 4] {
    use std::sync::OnceLock;
    static POOL: OnceLock<[TestKey; 4]> = OnceLock::new();
    POOL.get_or_init(|| {
        [
            (KeyAlgorithm::Ed25519, 0x01),
            (KeyAlgorithm::EcdsaP256, 0x02),
            (KeyAlgorithm::EcdsaP384, 0x03),
            (KeyAlgorithm::EcdsaP521, 0x04),
        ]
        .map(|(alg, salt)| TestKey::from_seed(alg, [salt; 32]))
    })
}

/// The pool's keys, cloned — what a [`FakeUpstream`] holds so that an
/// allowed, covered `Op::Sign` names a key the fake can sign with (a fake
/// holding freshly generated keys refuses every one as "not held").
pub fn pool_keys() -> Vec<TestKey> {
    key_pool().to_vec()
}

/// The eighteen grant-plane deny reasons, rotated by index for a scripted deny.
fn nth_deny(i: usize) -> DenyReason {
    const REASONS: [DenyReason; 18] = [
        DenyReason::SubjectUserUnknown,
        DenyReason::NoGrantSet,
        DenyReason::GrantSetStale,
        DenyReason::NoMatchingGrant,
        DenyReason::GrantExpired,
        DenyReason::PeerNotMember,
        DenyReason::SubjectSeatNotMember,
        DenyReason::ClassWindowExceeded,
        DenyReason::BudgetExhausted,
        DenyReason::LedgerUnavailable,
        DenyReason::PromptUnavailable,
        DenyReason::GrantSetScopeMismatch,
        DenyReason::TargetServiceUnverified,
        DenyReason::NoCapabilityKey,
        DenyReason::ApprovalTimeout,
        DenyReason::ApprovalDeclined,
        DenyReason::ApprovalFailed,
        DenyReason::ApprovalWithdrawn,
    ];
    REASONS[i % REASONS.len()]
}

/// Encode an op sequence into the sandbox byte stream and the verdict script
/// its SIGN ops imply. The covered set for a `Rig` is the pool's fingerprints
/// (every generated key is covered, so coverage is not what these ops probe).
pub fn program(ops: &[Op]) -> (Vec<u8>, VecDeque<ScriptedVerdict>, Vec<Fingerprint>) {
    let mut bytes = Vec::new();
    let mut script = VecDeque::new();
    let mut deny_i = 0;
    for op in ops {
        match op {
            Op::Bind { server, forwarding } => {
                let key = server.key();
                let sid = vec![0x11; 32];
                let sig = key.sign(&sid);
                let payload =
                    encode_session_bind(&key.public_blob(), &sid, &sig, u8::from(*forwarding))
                        .bytes;
                bytes.extend(encode_frame(kind::EXTENSION, &payload).unwrap());
            }
            Op::RequestIdentities => {
                bytes.extend(encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap());
            }
            Op::Query => {
                let mut w = Writer::new();
                w.put_string(b"query");
                bytes.extend(encode_frame(kind::EXTENSION, &w.into_bytes()).unwrap());
            }
            Op::Sign { key, host, allow } => {
                let signing = key.key();
                let sid = vec![0x11; 32];
                let host_blob = host.map(|h| h.key().public_blob());
                let spec = UserauthSpec {
                    session_id: sid,
                    user: "git".to_owned(),
                    hostbound: host_blob.is_some(),
                };
                let data = spec
                    .encode(
                        &signing.public_blob(),
                        signing.algorithm().name(),
                        host_blob.as_deref().unwrap_or(&[]),
                    )
                    .bytes;
                let payload = encode_sign_request(&signing.public_blob(), &data, 0).bytes;
                bytes.extend(encode_frame(kind::SIGN_REQUEST, &payload).unwrap());
                script.push_back(if *allow {
                    ScriptedVerdict::Allow
                } else {
                    let r = ScriptedVerdict::Deny(nth_deny(deny_i));
                    deny_i += 1;
                    r
                });
            }
            Op::Forbidden => {
                bytes.extend(encode_frame(kind::ADD_IDENTITY, &[0u8; 4]).unwrap());
            }
            Op::Unknown(b) => {
                // Keep it off the defined request types so it classifies Unknown.
                let byte = if matches!(
                    crate::message::classify(*b),
                    crate::message::Disposition::Unknown(_)
                ) {
                    *b
                } else {
                    200
                };
                bytes.extend(encode_frame(byte, &[]).unwrap());
            }
        }
    }
    let covered: Vec<Fingerprint> = key_pool()
        .iter()
        .map(|k| Fingerprint::of_blob(&k.public_blob()))
        .collect();
    (bytes, script, covered)
}

/// The driver invariants (PRD gate G2's four extended clauses), checked over
/// one driven connection: the records [`Rig::drive`] returned, the replies
/// the rig sent (`rig.sent`, index-aligned with the records) and the fake it
/// drove. Written once, shared by the proptest twin and the fuzz targets.
///
/// - I0: exactly one reply per record, and every refusal's reason and detail
///   are non-empty snake_case.
/// - I1: every SIGN_REQUEST the fake saw reached it through an allowed
///   verdict on a covered key — the fake's count of type-13 requests equals
///   the count of sign records whose outcome came back from upstream
///   (served, or an `upstream_*` refusal), and under enforcement each such
///   record's context says `key_covered` (advisory records a `false`).
/// - I2: every resolved destination is proved by its channel — `dest_hostkey_fp`
///   is present iff `bound_by` is hostbound, session_bind or both; hostbound
///   and both equal the blob's own `hostbound_fp`; session_bind and both
///   follow a served bind on this connection and carry a bind attempt.
/// - I3: the taint flips exactly on a `bind_forwarding` refusal (reply 28),
///   after which every record is `tainted` with reply FAILURE (5); no
///   `tainted` record precedes it and the forwarding refusal never recurs.
/// - I4: the fake was only ever asked REQUEST_IDENTITIES or SIGN_REQUEST,
///   and every served identities reply is a type-12 listing only covered
///   plain keys (advisory: every plain key) in the fake's order, each comment
///   the key's fingerprint, its count matching the record.
pub fn assert_invariants(records: &[Record], rig: &Rig) {
    let fake = &rig.fake;
    let sent = &rig.sent;
    // I0: one reply per record.
    assert_eq!(records.len(), sent.len(), "one reply per record");
    // I4 (types).
    for &t in fake.seen() {
        assert!(
            t == kind::REQUEST_IDENTITIES || t == kind::SIGN_REQUEST,
            "fake saw an out-of-band request type {t}"
        );
    }
    // I0 (vocabulary shape).
    for r in records {
        if let Outcome::Refused { reason, detail } = &r.outcome {
            assert!(
                !reason.is_empty() && reason.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "reason not snake_case: {reason:?}"
            );
            if let Some(d) = detail {
                assert!(
                    !d.is_empty() && d.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                    "detail not snake_case: {d:?}"
                );
            }
        }
    }
    // I1: the fake's signs are exactly the records that came back from it.
    let fake_signs = fake
        .seen()
        .iter()
        .filter(|&&t| t == kind::SIGN_REQUEST)
        .count();
    let mut reached = 0;
    for r in records.iter().filter(|r| r.request == kind::SIGN_REQUEST) {
        let via_upstream = match &r.outcome {
            Outcome::Served => true,
            Outcome::Refused { reason, .. } => {
                *reason == "upstream_unavailable" || *reason == "upstream_failed"
            }
        };
        if via_upstream {
            reached += 1;
            let ctx = r
                .context
                .as_ref()
                .expect("a sign that reached upstream carries its context");
            assert!(
                r.advisory || ctx.key_covered,
                "I1: an uncovered key reached the fake under enforcement"
            );
        }
    }
    assert_eq!(
        fake_signs, reached,
        "I1: the fake saw {fake_signs} sign(s) but {reached} record(s) came back from it"
    );
    // I2: destinations are proved by their channel.
    let mut served_bind = false;
    for (r, frame) in records.iter().zip(sent) {
        if r.request == kind::EXTENSION && r.outcome == Outcome::Served && *frame == success() {
            served_bind = true;
        }
        let Some(ctx) = &r.context else {
            continue;
        };
        match ctx.bound_by {
            None | Some(BoundBy::None) => {
                assert!(
                    ctx.dest_hostkey_fp.is_none(),
                    "I2: a destination nothing proved"
                );
            }
            Some(BoundBy::Hostbound) => {
                assert!(
                    ctx.hostbound_fp.is_some(),
                    "I2: hostbound without a host key"
                );
                assert_eq!(
                    ctx.dest_hostkey_fp, ctx.hostbound_fp,
                    "I2: hostbound destination"
                );
            }
            Some(BoundBy::SessionBind) => {
                assert!(
                    ctx.dest_hostkey_fp.is_some(),
                    "I2: session-bound without a key"
                );
                assert!(
                    ctx.hostbound_fp.is_none(),
                    "I2: session_bind with a hostbound key"
                );
                assert!(
                    ctx.bind_attempt.is_some(),
                    "I2: session-bound with no bind attempt"
                );
                assert!(served_bind, "I2: session-bound before any served bind");
            }
            Some(BoundBy::Both) => {
                assert!(ctx.dest_hostkey_fp.is_some(), "I2: both without a key");
                assert_eq!(
                    ctx.dest_hostkey_fp, ctx.hostbound_fp,
                    "I2: both, disagreeing"
                );
                assert!(ctx.bind_attempt.is_some(), "I2: both with no bind attempt");
                assert!(served_bind, "I2: both before any served bind");
            }
        }
    }
    // I3: the taint flips exactly on a forwarding bind, then everything is 5.
    let mut tainted_from = None;
    for (i, (r, frame)) in records.iter().zip(sent).enumerate() {
        match &r.outcome {
            Outcome::Refused {
                reason: "bind_forwarding",
                ..
            } => {
                assert!(
                    tainted_from.is_none(),
                    "I3: a forwarding refusal after the taint"
                );
                assert_eq!(
                    *frame,
                    extension_failure(),
                    "I3: a forwarding bind answers 28"
                );
                tainted_from = Some(i);
            }
            Outcome::Refused {
                reason: "tainted", ..
            } => {
                assert!(
                    tainted_from.is_some(),
                    "I3: `tainted` before any forwarding bind"
                );
                assert_eq!(*frame, failure(), "I3: a tainted connection answers 5");
            }
            other => assert!(
                tainted_from.is_none(),
                "I3: a non-tainted record followed the taint: {other:?}"
            ),
        }
    }
    // I4 (identities replies).
    let upstream = fake.upstream_blobs();
    for (r, frame) in records.iter().zip(sent) {
        if r.request != kind::REQUEST_IDENTITIES || r.outcome != Outcome::Served {
            continue;
        }
        assert_eq!(
            frame.get(4),
            Some(&reply::IDENTITIES_ANSWER),
            "I4: a served 11 answers 12"
        );
        let ids = parse_identities_answer(&frame[5..]).expect("the broker's own answer parses");
        for id in &ids {
            let fp = Fingerprint::of_blob(id.blob);
            assert!(!id.is_certificate(), "I4: a certificate listed");
            assert_eq!(
                id.comment,
                fp.as_str().as_bytes(),
                "I4: a comment that is not the fp"
            );
            assert!(
                r.advisory || rig.keys.contains(&fp),
                "I4: an uncovered key listed under enforcement"
            );
        }
        if let Some(upstream) = &upstream {
            let mut order = upstream.iter();
            for id in &ids {
                assert!(
                    order.any(|b| b.as_slice() == id.blob),
                    "I4: a listed key out of the fake's order (or not the fake's)"
                );
            }
        }
        let counts = r
            .identities
            .as_ref()
            .expect("a served 11 carries its counts");
        assert_eq!(
            usize::try_from(counts.listed).unwrap(),
            ids.len(),
            "I4: `listed` count"
        );
    }
}
