// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! A hermetic, Apple-SHAPED certificate chain, minted in-process
//! (byzantion/10.4).
//!
//! **Nothing here is committed** — no certificates and, the point, no private
//! key. These are not golden vectors: the H6 matrix needs *a chain that behaves
//! like Apple's*, not specific bytes, so building it at runtime costs nothing
//! and leaves no key material in the tree for a scanner (or a future reader) to
//! have to reason about. "There is nothing there" is a stronger property than
//! "it is documented as harmless".
//!
//! The shape mirrors Apple's real PKI, which IS load-bearing:
//!
//! ```text
//! leaf   (P-256 key, ecdsa-with-SHA384 signature, App-Store-server OID)
//!   └── intermediate (P-384 CA)
//!         └── root   (P-384 self-signed CA)
//! ```
//!
//! Apple's CAs are `secp384r1` signing `ecdsa-with-SHA384`, while the leaf key
//! is P-256 because it signs ES256 JWS bodies. A single-curve test chain would
//! pass a verifier that is wrong about Apple, so the fixture reproduces the
//! split rather than simplifying it.
//!
//! Real Apple-signed **sandbox** artifacts, recorded during the operator's
//! rehearsal, are a different thing: those ARE a conformance contract, they
//! carry no private key (Apple holds it), and they get committed. Until they
//! exist, this module proves the predicate is internally correct — not that it
//! matches Apple's actual output.

use std::str::FromStr as _;
use std::sync::OnceLock;

use x509_cert::Certificate;
use x509_cert::builder::{Builder as _, CertificateBuilder, Profile};
use x509_cert::der::asn1::{Null, UtcTime};
use x509_cert::der::oid::AssociatedOid;
use x509_cert::der::{self, Encode as _};
use x509_cert::ext::{AsExtension, Extension};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{ObjectIdentifier, SubjectPublicKeyInfoOwned};
use x509_cert::time::{Time, Validity};

/// The App Store server signing marker the H6 predicate requires on the leaf.
const APP_STORE_SERVER_OID: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113635.100.6.11.1");

/// Certificate validity, wide enough that the suite's fixed `signedDate` sits
/// inside it — the "not valid at signedDate" negative moves the DATE rather
/// than minting an expired certificate.
const NOT_BEFORE_UNIX: u64 = 1_600_000_000; // 2020-09
const NOT_AFTER_UNIX: u64 = 2_400_000_000; // 2046-01

/// A minted chain plus the leaf key used to sign fixture JWS bodies. The key
/// exists only for the lifetime of the test process.
pub struct TestChain {
    /// Self-signed P-384 root.
    pub root_der: Vec<u8>,
    /// P-384 intermediate, issued by the root.
    pub intermediate_der: Vec<u8>,
    /// P-256 leaf carrying the App-Store-server OID.
    pub leaf_der: Vec<u8>,
    /// Same issuer, same key, OID ABSENT — the negative proving the OID check
    /// bites rather than decorates.
    pub leaf_no_oid_der: Vec<u8>,
    /// The leaf's signing key, for building fixture artifacts.
    pub leaf_key: p256::ecdsa::SigningKey,
}

/// The process-wide chain. Minting costs a handful of ECDSA operations; doing
/// it once keeps the suite fast without making the chain global state that
/// tests can mutate.
pub fn chain() -> &'static TestChain {
    static CHAIN: OnceLock<TestChain> = OnceLock::new();
    CHAIN.get_or_init(TestChain::mint)
}

impl TestChain {
    fn mint() -> Self {
        let root_key = p384_key(0x11);
        let inter_key = p384_key(0x22);
        let leaf_key =
            p256::ecdsa::SigningKey::from_slice(&[0x33; 32]).expect("valid P-256 scalar");

        let root_name = name("Proxenos Test Root CA");
        let inter_name = name("Proxenos Test Intermediate CA");
        let leaf_name = name("Proxenos Test App Store Signing");

        let root = CertificateBuilder::new(
            Profile::Root,
            SerialNumber::from(1u32),
            validity(),
            root_name.clone(),
            spki_p384(&root_key),
            &root_key,
        )
        .expect("root builder")
        .build::<p384::ecdsa::DerSignature>()
        .expect("root signs");

        let intermediate = CertificateBuilder::new(
            Profile::SubCA {
                issuer: root_name,
                path_len_constraint: Some(0),
            },
            SerialNumber::from(2u32),
            validity(),
            inter_name.clone(),
            spki_p384(&inter_key),
            &root_key,
        )
        .expect("intermediate builder")
        .build::<p384::ecdsa::DerSignature>()
        .expect("intermediate signs");

        // Both leaves: P-256 subject keys signed by the P-384 intermediate —
        // exactly Apple's arrangement, and the reason the verifier needs both
        // curves.
        let leaf = leaf_cert(&leaf_key, &inter_key, &inter_name, &leaf_name, 3, true);
        let leaf_no_oid = leaf_cert(&leaf_key, &inter_key, &inter_name, &leaf_name, 4, false);

        Self {
            root_der: root.to_der().expect("root DER"),
            intermediate_der: intermediate.to_der().expect("intermediate DER"),
            leaf_der: leaf.to_der().expect("leaf DER"),
            leaf_no_oid_der: leaf_no_oid.to_der().expect("leaf DER"),
            leaf_key,
        }
    }

    /// The anchors a verifier should be given for this chain.
    pub fn anchors(&self) -> proxenos_entitlementd::appstore::anchors::TrustAnchors {
        proxenos_entitlementd::appstore::anchors::TrustAnchors {
            root_der: self.root_der.clone(),
            intermediate_der: self.intermediate_der.clone(),
        }
    }
}

fn validity() -> Validity {
    use std::time::Duration;
    Validity {
        not_before: Time::UtcTime(
            UtcTime::from_unix_duration(Duration::from_secs(NOT_BEFORE_UNIX)).expect("notBefore"),
        ),
        not_after: Time::UtcTime(
            UtcTime::from_unix_duration(Duration::from_secs(NOT_AFTER_UNIX)).expect("notAfter"),
        ),
    }
}

fn name(cn: &str) -> Name {
    Name::from_str(&format!("CN={cn},O=Proxenos Test,C=US")).expect("name parses")
}

/// A deterministic P-384 CA key — fixed scalars keep failures reproducible.
/// Not secrets by any stretch: they exist for microseconds inside one test run.
fn p384_key(seed: u8) -> p384::ecdsa::SigningKey {
    p384::ecdsa::SigningKey::from_slice(&[seed; 48]).expect("valid P-384 scalar")
}

fn spki_p384(key: &p384::ecdsa::SigningKey) -> SubjectPublicKeyInfoOwned {
    use p384::pkcs8::EncodePublicKey as _;
    let der = key.verifying_key().to_public_key_der().expect("P-384 SPKI");
    SubjectPublicKeyInfoOwned::try_from(der.as_bytes()).expect("SPKI parses")
}

fn spki_p256(key: &p256::ecdsa::SigningKey) -> SubjectPublicKeyInfoOwned {
    use p256::pkcs8::EncodePublicKey as _;
    let der = key.verifying_key().to_public_key_der().expect("P-256 SPKI");
    SubjectPublicKeyInfoOwned::try_from(der.as_bytes()).expect("SPKI parses")
}

fn leaf_cert(
    leaf_key: &p256::ecdsa::SigningKey,
    issuer_key: &p384::ecdsa::SigningKey,
    issuer_name: &Name,
    subject: &Name,
    serial: u32,
    with_oid: bool,
) -> Certificate {
    let mut builder = CertificateBuilder::new(
        Profile::Leaf {
            issuer: issuer_name.clone(),
            enable_key_agreement: false,
            enable_key_encipherment: false,
        },
        SerialNumber::from(serial),
        validity(),
        subject.clone(),
        spki_p256(leaf_key),
        issuer_key,
    )
    .expect("leaf builder");

    if with_oid {
        builder
            .add_extension(&AppStoreServerMarker)
            .expect("marker encodes");
    }

    builder
        .build::<p384::ecdsa::DerSignature>()
        .expect("leaf signs")
}

/// A zero-content extension carrying the App-Store-server signing OID. The
/// content is irrelevant to the predicate (presence is the check); ASN.1 NULL
/// mirrors Apple's own encoding.
struct AppStoreServerMarker;

impl AssociatedOid for AppStoreServerMarker {
    const OID: ObjectIdentifier = APP_STORE_SERVER_OID;
}

impl der::Encode for AppStoreServerMarker {
    fn encoded_len(&self) -> der::Result<der::Length> {
        Null.encoded_len()
    }
    fn encode(&self, writer: &mut impl der::Writer) -> der::Result<()> {
        Null.encode(writer)
    }
}

impl AsExtension for AppStoreServerMarker {
    fn critical(&self, _subject: &Name, _extensions: &[Extension]) -> bool {
        false
    }
}
