// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The verdict adapter's deterministic twin (P3-6): `SignContext::from_tbs`
//! then `set_destination`, and the `sign_kind()` fill the daemon's door
//! takes. Every `Destination` INPUT is built through a real `ConnectionState`
//! (`apply_bind` + `resolve_destination`), never hand-assembled, so a row
//! cannot pass by agreeing with a fiction. The 128-byte user/namespace bound
//! and the `Fingerprint::parse` ⇄ `Binding::validate` equality live here too,
//! since this is where `proxenos-grants` enters the crate.

use proxenos_grants::SignKind;
use proxenos_grants::binding::{Binding, SshSigningBindingV1};
use proxenos_ssh_agent_broker::fingerprint::{Fingerprint, FingerprintError};
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, SshsigSpec, TestKey, UserKeyBlob, UserauthSpec, encode_session_bind,
};
use proxenos_ssh_agent_broker::session_bind::{BoundBy, ConnectionState};
use proxenos_ssh_agent_broker::tbs::{SignRequest, TbsError, UserauthMethod, parse_tbs};
use proxenos_ssh_agent_broker::verdict::{SignContext, SignKindTag};

/// The one user key every request names.
fn user_key() -> Vec<u8> {
    UserKeyBlob {
        rsa: false,
        body: vec![7u8; 36],
    }
    .encode()
}

/// A server: a host key and the session it signs.
struct Server {
    key: TestKey,
    session_id: Vec<u8>,
}

impl Server {
    fn new(alg: KeyAlgorithm) -> Self {
        Self {
            key: TestKey::generate(alg),
            session_id: vec![0x5A; 32],
        }
    }
    fn blob(&self) -> Vec<u8> {
        self.key.public_blob()
    }
    fn fp(&self) -> Fingerprint {
        Fingerprint::of_blob(&self.blob())
    }
    /// A verified-bind payload, minus the extension name (what `apply_bind`
    /// takes).
    fn bind_body(&self) -> Vec<u8> {
        let sig = self.key.sign(&self.session_id);
        let payload = encode_session_bind(&self.blob(), &self.session_id, &sig, 0).bytes;
        payload[4 + b"session-bind@openssh.com".len()..].to_vec()
    }
}

/// A userauth blob with the given session id and optional host key.
fn userauth(session_id: &[u8], host: Option<&[u8]>) -> Vec<u8> {
    UserauthSpec {
        session_id: session_id.to_vec(),
        user: "git".to_owned(),
        hostbound: host.is_some(),
    }
    .encode(&user_key(), "ssh-ed25519", host.unwrap_or(&[]))
    .bytes
}

fn sshsig(namespace: &str) -> Vec<u8> {
    SshsigSpec {
        namespace: namespace.to_owned(),
        sha512: true,
        digest: vec![],
    }
    .encode()
    .bytes
}

/// Parse a to-be-signed blob against the shared user key.
fn judge(data: &[u8]) -> Result<proxenos_ssh_agent_broker::tbs::Tbs<'_>, TbsError> {
    let key = user_key();
    // The key must outlive the borrow; leak it — this is a test.
    let key: &'static [u8] = Box::leak(key.into_boxed_slice());
    parse_tbs(&SignRequest {
        key_blob: key,
        data,
        flags: 0,
    })
}

/// Build the context the driver would build: parse the blob, resolve the
/// destination on `state`, fill it.
fn context(state: &ConnectionState, data: &[u8]) -> SignContext {
    let key = user_key();
    let request = SignRequest {
        key_blob: &key,
        data,
        flags: 0,
    };
    let tbs = parse_tbs(&request).expect("well-formed test blob");
    let key_fp = Fingerprint::of_blob(&key);
    let mut ctx = SignContext::from_tbs(&tbs, key_fp, state.tainted(), state.bind_attempt());
    let dest = state
        .resolve_destination(&tbs)
        .expect("untainted, in-bounds");
    ctx.set_destination(&dest);
    ctx
}

#[test]
fn classic_unbound_fills_userauth_with_no_destination() {
    let ctx = context(&ConnectionState::new(), &userauth(b"sid-classic", None));
    assert_eq!(ctx.kind, SignKindTag::Userauth);
    assert_eq!(ctx.method, Some(UserauthMethod::Publickey));
    assert_eq!(ctx.user.as_deref(), Some("git"));
    assert_eq!(ctx.hostbound_fp, None);
    assert_eq!(ctx.dest_hostkey_fp, None);
    assert_eq!(ctx.bound_by, Some(BoundBy::None));
    assert!(!ctx.tainted);
    assert_eq!(
        ctx.sign_kind(),
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: None,
        }
    );
}

#[test]
fn hostbound_unbound_fills_the_blobs_host_key() {
    let server = Server::new(KeyAlgorithm::Ed25519);
    let ctx = context(
        &ConnectionState::new(),
        &userauth(b"sid-hb", Some(&server.blob())),
    );
    assert_eq!(ctx.method, Some(UserauthMethod::PublickeyHostbound));
    assert_eq!(ctx.hostbound_fp, Some(server.fp()));
    assert_eq!(ctx.dest_hostkey_fp, Some(server.fp()));
    assert_eq!(ctx.bound_by, Some(BoundBy::Hostbound));
    assert_eq!(
        ctx.sign_kind(),
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(server.fp().as_str()),
        }
    );
}

#[test]
fn classic_over_a_verified_bind_is_bound_by_the_session() {
    let server = Server::new(KeyAlgorithm::EcdsaP256);
    let mut state = ConnectionState::new();
    state.apply_bind(&server.bind_body()).expect("verifies");
    let ctx = context(&state, &userauth(&server.session_id, None));
    assert_eq!(ctx.hostbound_fp, None);
    assert_eq!(ctx.dest_hostkey_fp, Some(server.fp()));
    assert_eq!(ctx.bound_by, Some(BoundBy::SessionBind));
    assert_eq!(
        ctx.sign_kind(),
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(server.fp().as_str()),
        }
    );
}

#[test]
fn hostbound_agreeing_with_the_bind_is_bound_by_both() {
    let server = Server::new(KeyAlgorithm::Ed25519);
    let mut state = ConnectionState::new();
    state.apply_bind(&server.bind_body()).expect("verifies");
    let ctx = context(&state, &userauth(&server.session_id, Some(&server.blob())));
    assert_eq!(ctx.hostbound_fp, Some(server.fp()));
    assert_eq!(ctx.dest_hostkey_fp, Some(server.fp()));
    assert_eq!(ctx.bound_by, Some(BoundBy::Both));
    assert_eq!(
        ctx.sign_kind(),
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(server.fp().as_str()),
        }
    );
}

#[test]
fn sshsig_fills_the_namespace_and_no_destination() {
    let ctx = context(&ConnectionState::new(), &sshsig("git"));
    assert_eq!(ctx.kind, SignKindTag::Sshsig);
    assert_eq!(ctx.method, None);
    assert_eq!(ctx.user, None);
    assert_eq!(ctx.namespace.as_deref(), Some("git"));
    assert_eq!(ctx.dest_hostkey_fp, None);
    assert_eq!(ctx.bound_by, Some(BoundBy::None));
    assert_eq!(ctx.sign_kind(), SignKind::Sshsig { namespace: "git" });
}

#[test]
fn a_context_from_the_tbs_alone_names_no_destination() {
    // Before set_destination: the blob's own fields are present, the
    // resolved destination is not.
    let server = Server::new(KeyAlgorithm::Ed25519);
    let key = user_key();
    let data = userauth(b"sid-alone", Some(&server.blob()));
    let request = SignRequest {
        key_blob: &key,
        data: &data,
        flags: 0,
    };
    let tbs = parse_tbs(&request).unwrap();
    let ctx = SignContext::from_tbs(&tbs, Fingerprint::of_blob(&key), false, None);
    assert_eq!(ctx.method, Some(UserauthMethod::PublickeyHostbound));
    assert_eq!(ctx.hostbound_fp, Some(server.fp()));
    assert_eq!(ctx.user.as_deref(), Some("git"));
    assert_eq!(ctx.bind_attempt, None);
    assert!(!ctx.tainted);
    // Not yet resolved.
    assert_eq!(ctx.dest_hostkey_fp, None);
    assert_eq!(ctx.bound_by, None);
    // sign_kind() before set_destination names no destination — the blob's
    // hostbound assertion is not proof until the connection weighs it.
    assert_eq!(
        ctx.sign_kind(),
        SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: None,
        }
    );
}

/// A raw userauth blob with a `user` field of exactly `n` bytes (ASCII), the
/// rest well-formed — to probe the 128-byte bound without the clamping
/// encoder.
fn userauth_with_user(user: &[u8]) -> Vec<u8> {
    use proxenos_ssh_agent_broker::wire::Writer;
    let mut w = Writer::new();
    w.put_string(b"sid-bound");
    w.put_u8(50);
    w.put_string(user);
    w.put_string(b"ssh-connection");
    w.put_string(b"publickey");
    w.put_u8(1);
    w.put_string(b"ssh-ed25519");
    w.put_string(&user_key());
    w.into_bytes()
}

#[test]
fn the_user_and_namespace_bounds_are_the_grant_string_bound() {
    // 128 bytes of user: accepted.
    assert!(judge(&userauth_with_user(&[b'u'; 128])).is_ok());
    // 129: refused, named.
    assert_eq!(
        judge(&userauth_with_user(&[b'u'; 129])),
        Err(TbsError::UserTooLong { len: 129 })
    );
    // Namespace: 128 accepted, 129 refused.
    let ns128: String = "n".repeat(128);
    let ns129: String = "n".repeat(129);
    assert!(judge(&sshsig(&ns128)).is_ok());
    // sshsig() clamps, so build the 129 raw.
    use proxenos_ssh_agent_broker::wire::Writer;
    let raw_ns = |ns: &str| {
        let mut w = Writer::new();
        w.put_raw(b"SSHSIG");
        w.put_string(ns.as_bytes());
        w.put_string(b"");
        w.put_string(b"sha512");
        w.put_string(&[0x5A; 64]);
        w.into_bytes()
    };
    assert!(judge(&raw_ns(&ns128)).is_ok());
    assert_eq!(
        judge(&raw_ns(&ns129)),
        Err(TbsError::NamespaceTooLong { len: 129 })
    );
}

/// A minimal otherwise-valid `ssh-signing` binding naming exactly `fp`, so
/// `validate()` fails on the fingerprint grammar and nothing else.
fn binding_with_fp(fp: &str) -> Binding {
    Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: vec![fp.to_owned()],
        kinds: vec!["userauth".to_owned()],
        any_user: true,
        users: vec![],
        any_destination: false,
        dest_hostkey_fingerprints: vec![],
        allow_unbound_destination: true,
        sshsig_namespaces: vec![],
    })
}

#[test]
fn fingerprint_parse_agrees_with_the_grants_binding_validator() {
    const EMPTY: &str = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU";
    let stem = &EMPTY[..EMPTY.len() - 1];
    let cases = [
        EMPTY.to_owned(),                     // accepted
        format!("{stem}A"),                   // accepted (low bits 0)
        format!("{stem}V"),                   // padding bits
        format!("{stem}="),                   // length 44 / alphabet
        format!("MD5:{}", &EMPTY[7..]),       // wrong prefix
        format!("{EMPTY}extra"),              // too long
        format!("SHA256:{}", "!".repeat(43)), // alphabet
        "SHA256:".to_owned(),                 // empty digest
    ];
    for s in cases {
        let ours = Fingerprint::parse(&s);
        let theirs = binding_with_fp(&s).validate();
        assert_eq!(
            ours.is_ok(),
            theirs.is_ok(),
            "disagree on {s:?}: ours={ours:?} theirs={theirs:?}"
        );
    }
    // And a well-formed fingerprint's binding validates.
    assert!(Fingerprint::parse(EMPTY).is_ok());
    assert!(binding_with_fp(EMPTY).validate().is_ok());
    // A wrong-prefix one is refused by our door as MissingPrefix.
    assert_eq!(
        Fingerprint::parse("MD5:x"),
        Err(FingerprintError::MissingPrefix)
    );
}
