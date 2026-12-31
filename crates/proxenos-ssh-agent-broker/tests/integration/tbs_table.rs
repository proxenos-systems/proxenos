// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The to-be-signed grammars' deterministic twin (P3-3): the well-formed
//! shapes for every host-key algorithm a test can generate, then one row per
//! rule — each rule broken alone, each refusal named. Rows are built raw
//! (no sanitizing encoder) so a row says exactly what byte broke.

use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};
use proxenos_ssh_agent_broker::hostkey::{HostKey, HostKeyAlgorithm, HostKeyError};
use proxenos_ssh_agent_broker::tbs::{
    FLAG_RSA_SHA2_256, FLAG_RSA_SHA2_512, MAX_SESSION_ID_LEN, SignRequest, SshsigHash, Tbs,
    TbsError, UserauthMethod, parse_sign_request, parse_tbs,
};
use proxenos_ssh_agent_broker::wire::{Reader, WireError, Writer};

fn string(bytes: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(bytes);
    w.into_bytes()
}

/// A user key blob whose leading name is `name`; the body is never parsed.
fn key_blob(name: &[u8]) -> Vec<u8> {
    let mut b = string(name);
    b.extend_from_slice(&string(&[7u8; 32]));
    b
}

struct Userauth<'a> {
    session_id: &'a [u8],
    msg: u8,
    user: &'a [u8],
    service: &'a [u8],
    method: &'a [u8],
    sig_follows: u8,
    algorithm: &'a [u8],
    public_key: &'a [u8],
    host_key: Option<&'a [u8]>,
    trailing: &'a [u8],
}

impl Userauth<'_> {
    fn classic<'a>(key: &'a [u8]) -> Userauth<'a> {
        Userauth {
            session_id: b"session-identifier-bytes",
            msg: 50,
            user: b"git",
            service: b"ssh-connection",
            method: b"publickey",
            sig_follows: 1,
            algorithm: b"ssh-ed25519",
            public_key: key,
            host_key: None,
            trailing: b"",
        }
    }

    fn hostbound<'a>(key: &'a [u8], host: &'a [u8]) -> Userauth<'a> {
        Userauth {
            method: b"publickey-hostbound-v00@openssh.com",
            host_key: Some(host),
            ..Userauth::classic(key)
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.put_string(self.session_id);
        w.put_u8(self.msg);
        w.put_string(self.user);
        w.put_string(self.service);
        w.put_string(self.method);
        w.put_u8(self.sig_follows);
        w.put_string(self.algorithm);
        w.put_string(self.public_key);
        if let Some(h) = self.host_key {
            w.put_string(h);
        }
        w.put_raw(self.trailing);
        w.into_bytes()
    }
}

fn sshsig(
    namespace: &[u8],
    reserved: &[u8],
    hash: &[u8],
    digest: &[u8],
    trailing: &[u8],
) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_raw(b"SSHSIG");
    w.put_string(namespace);
    w.put_string(reserved);
    w.put_string(hash);
    w.put_string(digest);
    w.put_raw(trailing);
    w.into_bytes()
}

fn judge<'a>(key: &'a [u8], data: &'a [u8], flags: u32) -> Result<Tbs<'a>, TbsError> {
    parse_tbs(&SignRequest {
        key_blob: key,
        data,
        flags,
    })
}

#[test]
fn sign_request_splits_into_its_three_fields_and_nothing_more() {
    let key = key_blob(b"ssh-ed25519");
    let mut payload = string(&key);
    payload.extend_from_slice(&string(b"DATA"));
    payload.extend_from_slice(&4u32.to_be_bytes());
    assert_eq!(
        parse_sign_request(&payload),
        Ok(SignRequest {
            key_blob: &key,
            data: b"DATA",
            flags: 4
        })
    );
    let mut trailing = payload.clone();
    trailing.push(0);
    assert_eq!(
        parse_sign_request(&trailing),
        Err(TbsError::Wire(WireError::TrailingBytes(1)))
    );
    assert_eq!(
        parse_sign_request(&payload[..payload.len() - 4]),
        Err(TbsError::Wire(WireError::Truncated {
            needed: 4,
            remaining: 0
        }))
    );
}

#[test]
fn classic_userauth_parses_with_no_destination() {
    let key = key_blob(b"ssh-ed25519");
    let data = Userauth::classic(&key).encode();
    assert_eq!(
        judge(&key, &data, 0),
        Ok(Tbs::Userauth {
            session_id: b"session-identifier-bytes",
            user: "git",
            method: UserauthMethod::Publickey,
            algorithm: "ssh-ed25519",
            host_key: None,
        })
    );
}

#[test]
fn hostbound_userauth_parses_with_every_generated_host_key_algorithm() {
    let key = key_blob(b"ssh-ed25519");
    for (alg, expect) in [
        (KeyAlgorithm::Ed25519, HostKeyAlgorithm::Ed25519),
        (KeyAlgorithm::EcdsaP256, HostKeyAlgorithm::EcdsaP256),
        (KeyAlgorithm::EcdsaP384, HostKeyAlgorithm::EcdsaP384),
        (KeyAlgorithm::EcdsaP521, HostKeyAlgorithm::EcdsaP521),
    ] {
        let host = TestKey::generate(alg).public_blob();
        let data = Userauth::hostbound(&key, &host).encode();
        let Ok(Tbs::Userauth {
            method,
            host_key: Some(hk),
            ..
        }) = judge(&key, &data, 0)
        else {
            panic!("{alg:?}: hostbound blob refused");
        };
        assert_eq!(method, UserauthMethod::PublickeyHostbound);
        assert_eq!(hk.algorithm(), expect);
        assert_eq!(*hk.fingerprint(), Fingerprint::of_blob(&host));
        assert_eq!(hk.to_blob(), host);
    }
}

#[test]
fn sshsig_parses_for_both_digests() {
    let key = key_blob(b"ssh-ed25519");
    let d32 = [1u8; 32];
    let d64 = [2u8; 64];
    assert_eq!(
        judge(&key, &sshsig(b"git", b"", b"sha256", &d32, b""), 0),
        Ok(Tbs::Sshsig {
            namespace: "git",
            hash: SshsigHash::Sha256,
            digest: &d32
        })
    );
    assert_eq!(
        judge(&key, &sshsig(b"file", b"", b"sha512", &d64, b""), 0),
        Ok(Tbs::Sshsig {
            namespace: "file",
            hash: SshsigHash::Sha512,
            digest: &d64
        })
    );
}

#[test]
fn the_flags_rule_binds_the_hash_to_the_key_type() {
    let ed = key_blob(b"ssh-ed25519");
    let rsa = key_blob(b"ssh-rsa");
    let ed_data = Userauth::classic(&ed).encode();
    let rsa_data = Userauth {
        algorithm: b"rsa-sha2-512",
        ..Userauth::classic(&rsa)
    }
    .encode();
    assert!(judge(&ed, &ed_data, 0).is_ok());
    assert_eq!(
        judge(&ed, &ed_data, 2),
        Err(TbsError::UnsupportedFlags { flags: 2 })
    );
    assert_eq!(
        judge(&ed, &ed_data, 1),
        Err(TbsError::UnsupportedFlags { flags: 1 })
    );
    assert!(judge(&rsa, &rsa_data, FLAG_RSA_SHA2_256).is_ok());
    assert!(judge(&rsa, &rsa_data, FLAG_RSA_SHA2_512).is_ok());
    // 0 would let OpenSSH's agent answer with SHA-1; 6 is not a hash.
    assert_eq!(
        judge(&rsa, &rsa_data, 0),
        Err(TbsError::UnsupportedFlags { flags: 0 })
    );
    assert_eq!(
        judge(&rsa, &rsa_data, 6),
        Err(TbsError::UnsupportedFlags { flags: 6 })
    );
    // The flags rule is judged before the grammar: a malformed blob with bad
    // flags names the flags.
    assert_eq!(
        judge(&ed, b"junk", 2),
        Err(TbsError::UnsupportedFlags { flags: 2 })
    );
}

#[test]
fn every_rsa_signature_name_names_an_rsa_key_and_nothing_names_by_prefix() {
    // OpenSSH: `sshkey_type_from_name(pkalg) == KEY_RSA` for all three names,
    // whatever hash the flags ask for; every other key is named by exactly
    // its own string — a cross-curve ECDSA name (which OpenSSH's KEY_ECDSA
    // collapse would admit) and a certificate name over a plain key are
    // both refused here.
    let rsa = key_blob(b"ssh-rsa");
    for (pkalg, flags) in [
        (&b"rsa-sha2-256"[..], FLAG_RSA_SHA2_256),
        (&b"rsa-sha2-512"[..], FLAG_RSA_SHA2_512),
        (&b"ssh-rsa"[..], FLAG_RSA_SHA2_256),
        (&b"ssh-rsa"[..], FLAG_RSA_SHA2_512),
    ] {
        let data = Userauth {
            algorithm: pkalg,
            ..Userauth::classic(&rsa)
        }
        .encode();
        assert!(
            judge(&rsa, &data, flags).is_ok(),
            "{} / {flags}",
            String::from_utf8_lossy(pkalg)
        );
    }
    let p256 = key_blob(b"ecdsa-sha2-nistp256");
    let ed = key_blob(b"ssh-ed25519");
    for (key, pkalg) in [
        (&p256, &b"ecdsa-sha2-nistp384"[..]),
        (&ed, &b"ssh-ed25519-cert-v01@openssh.com"[..]),
        (&ed, &b"ssh-ed25519x"[..]),
        (&ed, &b"ssh-ed2551"[..]),
        (&ed, &b"rsa-sha2-256"[..]),
    ] {
        let data = Userauth {
            algorithm: pkalg,
            ..Userauth::classic(key)
        }
        .encode();
        assert_eq!(
            judge(key, &data, 0),
            Err(TbsError::AlgorithmKeyMismatch),
            "{}",
            String::from_utf8_lossy(pkalg)
        );
    }
}

#[test]
fn the_blob_public_key_is_the_requested_key_whole_never_a_prefix_or_extension() {
    let key = key_blob(b"ssh-ed25519");
    let prefix = &key[..key.len() - 1];
    let extended = [key.as_slice(), b"x"].concat();
    for (what, public_key) in [
        ("a strict prefix", prefix),
        ("extended by a byte", &extended),
    ] {
        let data = Userauth {
            public_key,
            ..Userauth::classic(&key)
        }
        .encode();
        assert_eq!(
            judge(&key, &data, 0),
            Err(TbsError::PublicKeyMismatch),
            "{what}"
        );
    }
}

#[test]
fn certificates_are_refused_wherever_a_key_blob_appears() {
    let cert = key_blob(b"ssh-ed25519-cert-v01@openssh.com");
    let plain = key_blob(b"ssh-ed25519");
    // As the requested key.
    let data = Userauth::classic(&cert).encode();
    assert_eq!(judge(&cert, &data, 0), Err(TbsError::CertificateKey));
    // As the blob's public key beside a plain requested key — OpenSSH's
    // cert-in-a-file path — typed as a certificate, not as a mismatch.
    let data = Userauth {
        public_key: &cert,
        ..Userauth::classic(&plain)
    }
    .encode();
    assert_eq!(judge(&plain, &data, 0), Err(TbsError::CertificateKey));
    // As the hostbound host key.
    let data = Userauth::hostbound(&plain, &cert).encode();
    assert_eq!(
        judge(&plain, &data, 0),
        Err(TbsError::HostKey(HostKeyError::Certificate))
    );
}

#[test]
fn each_userauth_rule_refuses_by_name() {
    let key = key_blob(b"ssh-ed25519");
    let host = TestKey::generate(KeyAlgorithm::Ed25519).public_blob();
    let other = key_blob(b"ssh-ed25519");
    let mut other_body = other.clone();
    *other_body.last_mut().unwrap() ^= 1;
    let long_sid = [9u8; MAX_SESSION_ID_LEN + 1];
    let max_sid = [9u8; MAX_SESSION_ID_LEN];
    let sk_host = key_blob(b"sk-ssh-ed25519@openssh.com");
    let dss_host = key_blob(b"ssh-dss");
    let garbage_host = key_blob(b"ssh-ed25519");
    let rows: Vec<(&str, Userauth<'_>, Result<(), TbsError>)> = vec![
        (
            "session id at the cap is fine",
            Userauth {
                session_id: &max_sid,
                ..Userauth::classic(&key)
            },
            Ok(()),
        ),
        (
            "empty session id",
            Userauth {
                session_id: b"",
                ..Userauth::classic(&key)
            },
            Err(TbsError::SessionIdEmpty),
        ),
        (
            "session id over the cap",
            Userauth {
                session_id: &long_sid,
                ..Userauth::classic(&key)
            },
            Err(TbsError::SessionIdTooLong {
                len: MAX_SESSION_ID_LEN + 1,
            }),
        ),
        (
            "not a userauth request",
            Userauth {
                msg: 51,
                ..Userauth::classic(&key)
            },
            Err(TbsError::NotUserauthRequest { msg: 51 }),
        ),
        (
            "empty user",
            Userauth {
                user: b"",
                ..Userauth::classic(&key)
            },
            Err(TbsError::InvalidUser),
        ),
        (
            "user with NUL",
            Userauth {
                user: b"gi\0t",
                ..Userauth::classic(&key)
            },
            Err(TbsError::InvalidUser),
        ),
        (
            "user not UTF-8",
            Userauth {
                user: &[0xFF, 0xFE],
                ..Userauth::classic(&key)
            },
            Err(TbsError::InvalidUser),
        ),
        (
            "service is not ssh-connection",
            Userauth {
                service: b"ssh-userauth",
                ..Userauth::classic(&key)
            },
            Err(TbsError::ServiceNotSshConnection),
        ),
        (
            "unknown method",
            Userauth {
                method: b"password",
                ..Userauth::classic(&key)
            },
            Err(TbsError::UnknownMethod),
        ),
        (
            "signature-follows 0",
            Userauth {
                sig_follows: 0,
                ..Userauth::classic(&key)
            },
            Err(TbsError::SignatureFlagNotOne { byte: 0 }),
        ),
        (
            "signature-follows 2 (RFC 4251 would read TRUE)",
            Userauth {
                sig_follows: 2,
                ..Userauth::classic(&key)
            },
            Err(TbsError::SignatureFlagNotOne { byte: 2 }),
        ),
        (
            "empty algorithm",
            Userauth {
                algorithm: b"",
                ..Userauth::classic(&key)
            },
            Err(TbsError::InvalidAlgorithm),
        ),
        (
            "algorithm names another key type",
            Userauth {
                algorithm: b"ssh-rsa",
                ..Userauth::classic(&key)
            },
            Err(TbsError::AlgorithmKeyMismatch),
        ),
        (
            "public key differs from the requested key by one bit",
            Userauth {
                public_key: &other_body,
                ..Userauth::classic(&key)
            },
            Err(TbsError::PublicKeyMismatch),
        ),
        (
            "hostbound method with the host key dropped",
            Userauth {
                method: b"publickey-hostbound-v00@openssh.com",
                ..Userauth::classic(&key)
            },
            Err(TbsError::Wire(WireError::Truncated {
                needed: 4,
                remaining: 0,
            })),
        ),
        (
            "classic method with a host key appended",
            Userauth {
                host_key: Some(&host),
                ..Userauth::classic(&key)
            },
            Err(TbsError::Wire(WireError::TrailingBytes(4 + host.len()))),
        ),
        (
            "one trailing byte",
            Userauth {
                trailing: b"\0",
                ..Userauth::classic(&key)
            },
            Err(TbsError::Wire(WireError::TrailingBytes(1))),
        ),
        (
            "hostbound with an FIDO host key",
            Userauth::hostbound(&key, &sk_host),
            Err(TbsError::HostKey(HostKeyError::UnsupportedAlgorithm)),
        ),
        (
            "hostbound with a DSA host key",
            Userauth::hostbound(&key, &dss_host),
            Err(TbsError::HostKey(HostKeyError::UnsupportedAlgorithm)),
        ),
        (
            "hostbound with an ed25519 name over garbage",
            Userauth::hostbound(&key, &garbage_host),
            Err(TbsError::HostKey(HostKeyError::InvalidKey)),
        ),
    ];
    for (name, row, expect) in rows {
        let data = row.encode();
        let got = judge(&key, &data, 0).map(|_| ());
        assert_eq!(got, expect, "row: {name}");
    }
}

#[test]
fn a_small_order_ed25519_host_key_is_weak_and_a_truncated_one_invalid() {
    let key = key_blob(b"ssh-ed25519");
    // The neutral element, compressed: y = 1, sign bit clear.
    let mut identity = string(b"ssh-ed25519");
    let mut point = [0u8; 32];
    point[0] = 1;
    identity.extend_from_slice(&string(&point));
    let data = Userauth::hostbound(&key, &identity).encode();
    assert_eq!(
        judge(&key, &data, 0),
        Err(TbsError::HostKey(HostKeyError::WeakKey))
    );

    let mut short = string(b"ssh-ed25519");
    short.extend_from_slice(&string(&[0u8; 31]));
    let data = Userauth::hostbound(&key, &short).encode();
    assert_eq!(
        judge(&key, &data, 0),
        Err(TbsError::HostKey(HostKeyError::InvalidKey))
    );
}

/// A real ECDSA host key's blob split into its SEC1 point and everything
/// before it, so a row can re-encode the point and put the blob back together.
fn ec_blob_parts(alg: KeyAlgorithm) -> (Vec<u8>, Vec<u8>) {
    let blob = TestKey::generate(alg).public_blob();
    let name_len = 4 + u32::from_be_bytes(blob[..4].try_into().unwrap()) as usize;
    let curve_len =
        4 + u32::from_be_bytes(blob[name_len..name_len + 4].try_into().unwrap()) as usize;
    let point_at = name_len + curve_len + 4;
    (blob[..point_at - 4].to_vec(), blob[point_at..].to_vec())
}

#[test]
fn ecdsa_host_key_points_are_validated_at_parse_for_every_curve() {
    let key = key_blob(b"ssh-ed25519");
    for alg in [
        KeyAlgorithm::EcdsaP256,
        KeyAlgorithm::EcdsaP384,
        KeyAlgorithm::EcdsaP521,
    ] {
        let (prefix, point) = ec_blob_parts(alg);
        let coordinate = (point.len() - 1) / 2;
        assert_eq!(point[0], 0x04, "{alg:?}: a generated key is uncompressed");
        let rebuild = |p: &[u8]| {
            let mut b = prefix.clone();
            b.extend_from_slice(&string(p));
            b
        };
        // The same point, compressed: what OpenSSH's `get_ec` refuses, and
        // what would otherwise verify under a fingerprint no grant carries.
        let mut compressed = vec![0x02 | (point[point.len() - 1] & 1)];
        compressed.extend_from_slice(&point[1..=coordinate]);
        // Off the curve: the y coordinate damaged.
        let mut off = point.clone();
        off[point.len() - 1] ^= 1;
        // The right tag and length with no point behind them.
        let zero = vec![0u8; point.len()];
        for (what, bad) in [
            ("compressed", compressed),
            ("off-curve", off),
            ("all-zero", zero),
        ] {
            let blob = rebuild(&bad);
            assert_eq!(
                HostKey::parse(&blob),
                Err(HostKeyError::InvalidKey),
                "{alg:?}: {what}"
            );
            // The same refusal through the hostbound to-be-signed path.
            let data = Userauth::hostbound(&key, &blob).encode();
            assert_eq!(
                judge(&key, &data, 0),
                Err(TbsError::HostKey(HostKeyError::InvalidKey)),
                "{alg:?}: {what} via the hostbound blob"
            );
        }
        // And the real key still parses.
        assert!(HostKey::parse(&rebuild(&point)).is_ok(), "{alg:?}");
    }
}

/// `ssh-key` 0.7 skips redundant leading zeros in an RSA key, so the broker's
/// own re-encoding check is what refuses them: the padded copy of a real key
/// would verify under a fingerprint no grant carries.
#[test]
fn an_rsa_host_key_with_a_padded_integer_is_invalid() {
    let key = key_blob(b"ssh-ed25519");
    let real = crate::hostkey_rsa_size_table::rsa_2048_blob();
    let mut fields = Reader::new(&real);
    let name = fields.read_string().unwrap();
    let e = fields.read_string().unwrap();
    let n = fields.read_string().unwrap();
    let encode = |e: &[u8], n: &[u8]| [string(name), string(e), string(n)].concat();
    let pad = |integer: &[u8]| [&[0u8][..], integer].concat();
    assert_eq!(encode(e, n), real);
    assert!(HostKey::parse(&real).is_ok());
    for (what, blob) in [("e", encode(&pad(e), n)), ("n", encode(e, &pad(n)))] {
        assert_eq!(
            HostKey::parse(&blob),
            Err(HostKeyError::InvalidKey),
            "{what}"
        );
        let data = Userauth::hostbound(&key, &blob).encode();
        assert_eq!(
            judge(&key, &data, 0),
            Err(TbsError::HostKey(HostKeyError::InvalidKey)),
            "{what} via the hostbound blob"
        );
    }
}

#[test]
fn each_sshsig_rule_refuses_by_name() {
    let key = key_blob(b"ssh-ed25519");
    let d32 = [1u8; 32];
    let rows: Vec<(&str, Vec<u8>, Result<(), TbsError>)> = vec![
        (
            "empty namespace",
            sshsig(b"", b"", b"sha256", &d32, b""),
            Err(TbsError::InvalidNamespace),
        ),
        (
            "namespace with NUL",
            sshsig(b"g\0t", b"", b"sha256", &d32, b""),
            Err(TbsError::InvalidNamespace),
        ),
        (
            "reserved not empty",
            sshsig(b"git", b"x", b"sha256", &d32, b""),
            Err(TbsError::ReservedNotEmpty { len: 1 }),
        ),
        (
            "sha1",
            sshsig(b"git", b"", b"sha1", &d32, b""),
            Err(TbsError::UnknownHashAlgorithm),
        ),
        (
            "sha256 with a 64-byte digest",
            sshsig(b"git", b"", b"sha256", &[1u8; 64], b""),
            Err(TbsError::DigestLength {
                expected: 32,
                got: 64,
            }),
        ),
        (
            "sha512 with a 32-byte digest",
            sshsig(b"git", b"", b"sha512", &d32, b""),
            Err(TbsError::DigestLength {
                expected: 64,
                got: 32,
            }),
        ),
        (
            "trailing byte",
            sshsig(b"git", b"", b"sha256", &d32, b"\0"),
            Err(TbsError::Wire(WireError::TrailingBytes(1))),
        ),
        (
            "wrong magic falls to the userauth grammar and overruns",
            {
                let mut d = sshsig(b"git", b"", b"sha256", &d32, b"");
                d[5] = b'H';
                d
            },
            Err(TbsError::Wire(WireError::StringOverrun {
                len: u32::from_be_bytes(*b"SSHS"),
                // 6 magic + 7 + 4 + 10 + 36 = 63 bytes; four went to the length word.
                remaining: 59,
            })),
        ),
    ];
    for (name, data, expect) in rows {
        let got = judge(&key, &data, 0).map(|_| ());
        assert_eq!(got, expect, "row: {name}");
    }
}

#[test]
fn debug_of_a_sign_request_redacts_the_unvalidated_key_and_data() {
    let marker = b"PRIVATE-UNVALIDATED-BYTES";
    let mut writer = Writer::new();
    writer.put_string(marker).put_string(marker).put_u32(0);
    let payload = writer.into_bytes();
    let request = parse_sign_request(&payload).unwrap();
    super::assert_debug_redacts(&request, marker);
}

#[test]
fn debug_of_userauth_redacts_the_session_identifier() {
    let marker = b"PRIVATE-SESSION-MARKER";
    let key = key_blob(b"ssh-ed25519");
    let data = Userauth {
        session_id: marker,
        ..Userauth::classic(&key)
    }
    .encode();
    let tbs = judge(&key, &data, 0).unwrap();
    super::assert_debug_redacts(&tbs, marker);
}

#[test]
fn debug_of_sshsig_redacts_the_digest_bytes() {
    let marker = b"PRIVATE-DIGEST-MARKER";
    let key = key_blob(b"ssh-ed25519");
    let mut digest = [0; 32];
    digest[..marker.len()].copy_from_slice(marker);
    let data = sshsig(b"git", b"", b"sha256", &digest, b"");
    let tbs = judge(&key, &data, 0).unwrap();
    super::assert_debug_redacts(&tbs, marker);
}

#[test]
fn users_and_namespaces_require_the_grant_formats_renderable_scalars() {
    let key = key_blob(b"ssh-ed25519");
    for text in [
        "git\nrow",
        "git\t",
        "git\u{1b}[0m",
        "git\u{7f}",
        "git\u{85}",
        "git\u{202e}",
        "git\u{2066}",
        "git\u{2028}",
    ] {
        let mut userauth = Userauth::classic(&key);
        userauth.user = text.as_bytes();
        assert_eq!(
            judge(&key, &userauth.encode(), 0),
            Err(TbsError::InvalidUser),
            "{text:?}"
        );
        assert_eq!(
            judge(
                &key,
                &sshsig(text.as_bytes(), b"", b"sha256", &[1; 32], b""),
                0
            ),
            Err(TbsError::InvalidNamespace),
            "{text:?}"
        );
    }
    for text in ["git", "josé", "πρόξενος", "开发者", "git signing"] {
        let mut userauth = Userauth::classic(&key);
        userauth.user = text.as_bytes();
        assert!(judge(&key, &userauth.encode(), 0).is_ok(), "{text:?}");
        assert!(
            judge(
                &key,
                &sshsig(text.as_bytes(), b"", b"sha256", &[1; 32], b""),
                0
            )
            .is_ok(),
            "{text:?}"
        );
    }
}
