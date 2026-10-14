// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The live touch (gortyn/6.1, clause 1): the INSTALLED helper and the REAL
//! enrollment, driven through the daemon's own runner, enrollment read and
//! sheet text, with the signature verified against the enrolled key. A person
//! at the seat answers the sheet, so it is ignored and never runs in a gate.
//! The same test serves either factor kind — the verify is P-256 over the
//! request whatever signed it: the Mac's Touch ID helper (6.1) and, at a
//! Linux seat's desktop, `proxenos-factor` with a YubiKey (gortyn/7.2a, P7-10;
//! there the PIN prompt comes first, then the touch). On the Mac, by hand:
//!
//! ```text
//! PROXENOS_LIVE_TOUCH_HELPER=$HOME/.proxenos/selfhost/bin/builds/<sha>/proxenos-approval \
//! PROXENOS_LIVE_TOUCH_FACTORS=$HOME/.proxenos/selfhost/state/approval/factors \
//! cargo nextest run -p proxenos-daemon --run-ignored only --no-capture \
//!   -E 'test(a_real_touch_signs_one_request_the_enrolled_key_verifies)'
//! ```
//!
//! At a Linux seat, the helper is a `proxenos-factor` build and the factors
//! are the seat's state dir's (`…/state/approval/factors`), run from a
//! terminal in the desktop session (pcscd admits the active session).
//!
//! Pointing `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` at an empty file skips the
//! AVF guest build, as CI does; nothing here boots a guest.
//!
//! `PROXENOS_LIVE_TOUCH_EXPECT` is `signed` (the default: touch the sensor),
//! `declined` (press Cancel) or `any` (record whatever happens: the unattended
//! dry run of the plumbing, where a locked session answers
//! `failed session_locked` before any sheet).

use std::path::PathBuf;
use std::time::Duration;

use proxenos_grants::approval::{APPROVAL_NONCE_LEN, ApprovalRequest, SshSignApproval};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};
use proxenos_types::SandboxId;
use sha2::Digest as _;
use tokio::time::Instant;

use super::encode_lower_hex;
use super::enrollment::read_enrolled;
use super::runner::{Answer, Readiness, start_sign};
use super::sheet::{ActionFacts, Facts, RecipeFacts, RowFacts, SheetDraft};

/// The allowance the sheet names. Nothing is spent: no grant set is read.
const ALLOWANCE: &str = "m6-1-live-touch";
/// Readiness shows nothing and spends nothing; 6.0 measured it in
/// milliseconds.
const READY_WITHIN: Duration = Duration::from_secs(10);
/// Long enough for a person who knows the sheet is coming; the daemon's own
/// default is 30 s.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);

fn env_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name)
        .unwrap_or_else(|| panic!("set {name} to an absolute path (see the module docs)"));
    let path = PathBuf::from(value);
    assert!(
        path.is_absolute(),
        "{name} must be absolute: the runner never searches PATH"
    );
    path
}

fn sign_request(
    nonce: &[u8; APPROVAL_NONCE_LEN],
    key_blob: &[u8],
    sandbox_id: &str,
) -> ApprovalRequest {
    ApprovalRequest::ssh_sign(
        nonce,
        &SshSignApproval {
            key_blob,
            data: b"gortyn/6.1 live touch: one signature, forwarded nowhere",
            flags: 0,
            grant_id: ALLOWANCE,
            sandbox_id,
        },
    )
}

#[tokio::test]
#[ignore = "a person at the seat answers the sheet; run by hand (see the module docs)"]
async fn a_real_touch_signs_one_request_the_enrolled_key_verifies() {
    let helper = env_path("PROXENOS_LIVE_TOUCH_HELPER");
    let factors = env_path("PROXENOS_LIVE_TOUCH_FACTORS");
    let expect = std::env::var("PROXENOS_LIVE_TOUCH_EXPECT").unwrap_or_else(|_| "signed".into());
    assert!(
        matches!(expect.as_str(), "signed" | "declined" | "any"),
        "PROXENOS_LIVE_TOUCH_EXPECT is signed, declined or any, not {expect:?}"
    );

    let helper_bytes = std::fs::read(&helper).expect("the helper must be readable");
    println!(
        "helper: {} sha256:{}",
        helper.display(),
        encode_lower_hex(&sha2::Sha256::digest(&helper_bytes))
    );

    let read = read_enrolled(&factors, rustix::process::geteuid().as_raw());
    for (path, why) in &read.rejected {
        println!("rejected: {} {}", path.display(), why.as_str());
    }
    assert!(
        read.rejected.is_empty(),
        "every enrollment entry must be usable"
    );
    let [enrollment] = read.factors.as_slice() else {
        panic!("exactly one enrolled factor, found {}", read.factors.len());
    };
    let key = &enrollment.factor.public_key;
    println!(
        "factor: {} kind={} policy={} fingerprint={}",
        enrollment.path.display(),
        enrollment.factor.kind.as_str(),
        enrollment.factor.policy.as_str(),
        key.fingerprint()
    );

    let rig_key = TestKey::from_seed(KeyAlgorithm::Ed25519, [0x61; 32]);
    let key_blob = rig_key.public_blob();
    let sandbox = SandboxId(uuid::Uuid::from_bytes([0x61; 16]));
    let sandbox_id = sandbox.0.to_string();
    let mut nonce = [0u8; APPROVAL_NONCE_LEN];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let request = sign_request(&nonce, &key_blob, &sandbox_id);
    let sheet = SheetDraft::from_facts(&Facts {
        sandbox,
        row: Some(RowFacts {
            label: ALLOWANCE.to_owned(),
            recipe: RecipeFacts::NoRecipe,
        }),
        action: ActionFacts::Sign {
            namespace: "git".to_owned(),
        },
        key_fp: Fingerprint::of_blob(&key_blob).to_string(),
    })
    .finish(ALLOWANCE, false, true);
    println!("request: {}", encode_lower_hex(request.as_bytes()));
    println!("sheet: {}", sheet.as_str());

    let started = Instant::now();
    let pending = match start_sign(&helper, &enrollment.path, started + READY_WITHIN).await {
        Readiness::Ready(pending) => pending,
        other => {
            println!("readiness: {other:?} after {:?}", started.elapsed());
            assert_eq!(expect, "any", "the helper must answer ready");
            return;
        }
    };
    println!("readiness: ready after {:?}", started.elapsed());

    let asked = Instant::now();
    let answer = pending.ask(&request, &sheet, asked + ANSWER_WITHIN).await;
    let answered_after = asked.elapsed();
    match answer {
        Answer::Signed(signature) => {
            // The control the same key must refuse: one nonce bit flipped.
            let mut other_nonce = nonce;
            other_nonce[0] ^= 1;
            let verified = key.verify(&request, &signature);
            let control = key.verify(
                &sign_request(&other_nonce, &key_blob, &sandbox_id),
                &signature,
            );
            println!(
                "answer: ok after {answered_after:?}; signature {}; verify={verified}; \
                 verify(nonce bit flipped)={control}",
                encode_lower_hex(&signature)
            );
            assert!(
                verified,
                "the enrolled key must verify the signature over the request"
            );
            assert!(
                !control,
                "the signature must not verify over another request"
            );
            assert_ne!(expect, "declined", "expected Cancel, got a signature");
        }
        other => {
            println!("answer: {other:?} after {answered_after:?}");
            assert!(
                expect == "any" || (expect == "declined" && other == Answer::Declined),
                "expected {expect}, got {other:?}"
            );
        }
    }
}
