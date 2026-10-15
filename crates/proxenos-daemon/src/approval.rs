// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The runtime-approval factor's daemon half (gortyn/phase-6, ADR 0034's
//! screenless tier): the `[approval]` settings, the enrollment read, and the
//! `proxenos-approval` helper runner.
//!
//! **Live since gortyn/6.4c.** The local agent door asks through the ask's
//! lifecycle (`grants::signing::ask`, gortyn/6.4b), which runs this runner;
//! the sheet's text is `sheet`'s. At startup: the settings' validation, on
//! every platform, and one line stating what the posture does with an ask and
//! naming the helper and the enrolled factor.
//!
//! The request the factor signs and its verify are `proxenos_grants::approval`
//! (pure); this module owns only the I/O around them.

use std::path::{Path, PathBuf};

use proxenos_grants::approval::FactorKind;

use crate::config::ApprovalFileConfig;

// Unix-only: uid and mode checks. Read per ask by the door's lifecycle,
// wherever a helper resolves (macOS; Linux since gortyn/7.2a), and by the
// startup line on every `unix` seat (gortyn/7.3).
#[cfg(unix)]
pub(crate) mod enrollment;
// The helper runner the ask's lifecycle drives. Unix-only like its one
// caller, the sandbox agent door (`agent` is `cfg(unix)`; Windows has no
// agent transport, so no ask can exist there). Off macOS parts of it are
// unreachable (no helper resolves), hence the allow outside tests.
#[cfg(unix)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod runner;
// gortyn/6.4c (P6-24): the sheet's text, from the daemon's own records.
// Unix-only like the runner that shows it.
#[cfg(unix)]
pub(crate) mod sheet;
// gortyn/6.1 (clause 1): the live touch, run by hand at the seat — the Mac's
// Touch ID, and (gortyn/7.2a, P7-10) a Linux seat's YubiKey.
#[cfg(all(test, unix))]
mod live_touch_tests;

/// The only values `[approval] timeout_secs` may take (decision 6, O8). An
/// enumerated set, not a range: an operator picks a posture, and a typo cannot
/// become an arbitrary hold. The top value is the longest wait a pending
/// `userauth` login is measured to survive (6.0, G6).
pub(crate) const TIMEOUT_SECS_SET: [u32; 4] = [15, 30, 60, 90];

/// The default when `timeout_secs` is absent.
pub(crate) const DEFAULT_TIMEOUT_SECS: u32 = 30;

/// The approval helpers this proxd resolved at startup, by factor kind
/// (gortyn/phase-7, decision 3): each beside proxd's RESOLVED executable,
/// never from `PATH`, an environment variable or a flag, resolved ONCE
/// (`runner::resolve_helpers`). A kind with no entry has no helper here, so
/// its enrollments are read and dropped and ask nothing. Defined here, not in
/// the unix-only runner, because every platform's startup line names it.
/// Windows resolves none and reads none (no agent door), hence the allow there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Helpers {
    by_kind: Vec<(FactorKind, PathBuf)>,
}

#[cfg_attr(not(unix), allow(dead_code))]
impl Helpers {
    /// The helper that serves `kind`, if one resolved.
    pub(crate) fn for_kind(&self, kind: FactorKind) -> Option<&Path> {
        self.by_kind
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, path)| path.as_path())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.by_kind.is_empty()
    }

    /// Every resolved helper, in `FACTOR_KINDS` order. Read by the `unix`
    /// startup line only.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (FactorKind, &Path)> {
        self.by_kind.iter().map(|(k, path)| (*k, path.as_path()))
    }

    /// One kind's helper: the phase-6 rigs' Touch ID puppet, and the
    /// helper-by-kind tables.
    #[cfg(test)]
    pub(crate) fn only(kind: FactorKind, path: PathBuf) -> Self {
        Self::of([(kind, path)])
    }

    /// These kinds' helpers: the two-kind ask rigs (gortyn/7.3, P7-19).
    #[cfg(test)]
    pub(crate) fn of(by_kind: impl IntoIterator<Item = (FactorKind, PathBuf)>) -> Self {
        Self {
            by_kind: by_kind.into_iter().collect(),
        }
    }
}

/// The `[approval]` table resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    /// How long an ask waits for an answer, from enqueue. The effective value
    /// is on every approval row (`approval_timeout_secs`).
    pub timeout_secs: u32,
    /// The kind an ask tries first (`[approval] prefer_factor`, decision 16);
    /// `None` is the native-first order.
    pub prefer_factor: Option<FactorKind>,
}

impl Settings {
    /// Resolve the table, refusing STARTUP on any value outside its set.
    ///
    /// Validated on every platform and never refused for platform: a Linux
    /// seat has no Touch ID, and a config shared with the Mac must still start
    /// there (review F12) — so `prefer_factor` is judged against the FULL
    /// `FactorKind` vocabulary, never against the helpers this seat resolved.
    /// The refusal names the key and the set, whatever the bad value's type.
    pub fn resolve(file: Option<&ApprovalFileConfig>) -> anyhow::Result<Self> {
        let timeout_secs = match file.and_then(|a| a.timeout_secs.as_ref()) {
            None => DEFAULT_TIMEOUT_SECS,
            Some(value) => {
                let secs = match value {
                    toml::Value::Integer(n) => TIMEOUT_SECS_SET
                        .iter()
                        .copied()
                        .find(|s| i64::from(*s) == *n),
                    _ => None,
                };
                let Some(secs) = secs else {
                    anyhow::bail!(
                        "[approval] timeout_secs must be one of 15, 30, 60 or 90 (seconds; \
                         default 30), got {}",
                        shown(value)
                    );
                };
                secs
            }
        };
        let prefer_factor = match file.and_then(|a| a.prefer_factor.as_deref()) {
            None => None,
            Some(name) => match FactorKind::from_str_exact(name) {
                Some(kind) => Some(kind),
                None => {
                    let set: Vec<&str> = proxenos_grants::approval::FACTOR_KINDS
                        .iter()
                        .map(|k| k.as_str())
                        .collect();
                    anyhow::bail!(
                        "[approval] prefer_factor must be one of {} (default: native first), \
                         got {}",
                        set.join(", "),
                        shown(&toml::Value::String(name.to_owned()))
                    );
                }
            },
        };
        Ok(Self {
            timeout_secs,
            prefer_factor,
        })
    }
}

/// The refused value, bounded: it reaches a startup line, so a long string is
/// cut rather than echoed whole.
fn shown(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => {
            let cut: String = s.chars().take(32).collect();
            format!("the string {cut:?}")
        }
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Float(f) => f.to_string(),
        other => format!("a {}", other.type_str()),
    }
}

/// Decode strict lowercase hex: an even number of `[0-9a-f]` characters.
/// One spelling per value, so the helper's lines and the enrollment file
/// parse exactly or not at all.
///
/// `cfg_attr(windows, allow(dead_code))`, not `cfg(unix)`: its users are the
/// Unix-only reader and runner, but the logic is platform-neutral, so it stays
/// compiled and table-tested on every lane (the `AgentSocketSource` pattern).
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn decode_lower_hex(s: &str) -> Option<Vec<u8>> {
    fn nibble(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs
        .iter()
        .map(|[hi, lo]| Some(nibble(*hi)? << 4 | nibble(*lo)?))
        .collect()
}

/// Encode lowercase hex (the helper's request line). Every lane, like
/// [`decode_lower_hex`].
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

/// One startup line: what the grant posture does with an ask, the effective
/// timeout, where each kind's helper was resolved, and what is enrolled. The
/// operator's check that the factor is in place before the first ask
/// (gortyn/6.5's enrollment step reads it). `helpers` are the paths the door
/// will use, by kind, resolved ONCE by the caller; `posture` is the seat's,
/// fixed for this boot.
///
/// The line states the posture's facts (P6-23), never more: at `off` signing
/// is not evaluated and nothing asks; at `audit` a would-be ask is recorded,
/// and spends a use when the sandbox's approval axis is `prompt` and a factor
/// is enrolled, with no sheet (Q06: judged as `on` would judge it); at `on`
/// the door asks for a sandbox whose approval axis is `prompt` when a factor
/// is enrolled and its kind's helper is present (the security review's S13: it said
/// the door asks at every posture). The factor and the helper are stated as
/// the condition, never branched on here: the enrollment is read per ask, so
/// a factor enrolled after startup asks without a restart, and the fields
/// beside the text show whether the condition holds at boot (the fix diff's
/// light pass, D2: the line said the door asks with `factors=[]` beside it).
///
/// Each helper is named by the kind it serves, and each factor says whether
/// a helper serves its kind: a factor without one is read and never asks
/// (gortyn/7.1 staged `yubikey_piv` with no helper; 7.2b's macOS
/// `proxenos-approval` serves it).
///
/// On every `unix` seat the line reads the factors directory (gortyn/7.3,
/// P7-18: Linux maps its YubiKey helper since gortyn/7.2a); Windows has no
/// agent door, reads nothing and says "no factor on this platform". Every
/// platform names `prefer_factor` (decision 16), and while the selection is
/// dark (`ask::SELECTION`, decision 10) the line says the key is read but
/// not yet routed.
pub(crate) fn log_startup(
    settings: &Settings,
    state_dir: &Path,
    helpers: &Helpers,
    posture: proxenos_kernel::EnforcePosture,
) {
    let prefer_factor = settings.prefer_factor.map(FactorKind::as_str);
    #[cfg(unix)]
    {
        let uid = rustix::process::geteuid().as_raw();
        let read = enrollment::read_enrolled(&enrollment::factors_dir(state_dir), uid);
        // The selection is stated only where the line describes asks: posture
        // `on` with a helper (at `off` nothing asks; `audit`'s would-be ask
        // runs no helper and selects nothing; no helper is no factor).
        let asks = posture == proxenos_kernel::EnforcePosture::On && !helpers.is_empty();
        // A shared config may prefer a kind this seat cannot serve (review
        // F12): accepted, and said so, with the reason as of startup. The two
        // remediable reasons promise the kind can lead once fixed, true only
        // while the selection routes the preference (`Live`); while dark,
        // "not yet routed" already says it never leads.
        let live = !matches!(
            crate::grants::signing::ask::SELECTION,
            crate::grants::signing::ask::Selection::Dark
        );
        let unserved = match settings.prefer_factor.filter(|_| asks) {
            None => "",
            Some(kind) => match helpers.for_kind(kind) {
                None => {
                    "; prefer_factor names a kind with no helper on this seat, so it never \
                     leads here"
                }
                Some(_) if !live => "",
                Some(path) if !path.is_file() => {
                    "; prefer_factor's helper is absent, so its kind cannot lead until it is \
                     installed"
                }
                Some(_) if !read.factors.iter().any(|e| e.factor.kind == kind) => {
                    "; no factor of prefer_factor's kind is enrolled yet, so it leads only \
                     once one is"
                }
                Some(_) => "",
            },
        };
        for (path, why) in &read.rejected {
            tracing::warn!(
                target: "approval",
                path = %path.display(),
                reason = why.as_str(),
                "ignoring an approval enrollment entry that is not usable"
            );
        }
        let factors: Vec<String> = read
            .factors
            .iter()
            .map(|e| {
                let served = if helpers.for_kind(e.factor.kind).is_some() {
                    ""
                } else {
                    " (no helper for this kind: never asks)"
                };
                format!(
                    "{} {}{served}",
                    e.factor.kind.as_str(),
                    e.factor.public_key.fingerprint()
                )
            })
            .collect();
        let helpers: Vec<String> = helpers
            .iter()
            .map(|(kind, path)| {
                let presence = if path.is_file() { "present" } else { "absent" };
                format!("{} {} ({presence})", kind.as_str(), path.display())
            })
            .collect();
        let what = match posture {
            proxenos_kernel::EnforcePosture::Off => {
                "runtime approval: posture off, signing is not evaluated and nothing asks"
            }
            proxenos_kernel::EnforcePosture::Audit => {
                "runtime approval: posture audit, a would-be ask is recorded, and spends a use \
                 when the sandbox's approval axis is prompt and a factor is enrolled; no sheet \
                 is shown"
            }
            proxenos_kernel::EnforcePosture::On => {
                "runtime approval: posture on, the local agent door asks for a sandbox whose \
                 approval axis is prompt when a factor is enrolled and its kind's helper is \
                 present"
            }
        };
        let order = match (crate::grants::signing::ask::SELECTION, prefer_factor) {
            _ if !asks => "",
            (crate::grants::signing::ask::Selection::Dark, Some(_)) => {
                "; prefer_factor is read but not yet routed (the selection lands dark until \
                 the security review): an ask uses the first enrolled factor by file name \
                 whose kind has a helper"
            }
            (crate::grants::signing::ask::Selection::Dark, None) => {
                "; an ask uses the first enrolled factor by file name whose kind has a helper"
            }
            (crate::grants::signing::ask::Selection::Live, _) => {
                "; an ask tries the enrolled factors in order (prefer_factor, then native \
                 first), the next only after a failure before ready"
            }
        };
        tracing::info!(
            target: "approval",
            posture = posture.as_str(),
            timeout_secs = settings.timeout_secs,
            prefer_factor,
            helpers = ?helpers,
            factors = ?factors,
            "{what}{order}{unserved}"
        );
    }
    #[cfg(not(unix))]
    {
        let _ = (state_dir, helpers);
        tracing::info!(
            target: "approval",
            posture = posture.as_str(),
            timeout_secs = settings.timeout_secs,
            prefer_factor,
            "runtime approval: no factor on this platform"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn table(text: &str) -> anyhow::Result<Settings> {
        let file: crate::config::FileConfig = toml::from_str(text)?;
        Settings::resolve(file.approval.as_ref())
    }

    /// P6-5: absent → the default; each legal value; every out-of-set value
    /// refuses, naming the key and the set; `steal_focus` (dropped by O7) is
    /// an unknown key.
    #[test]
    fn the_approval_table_accepts_exactly_the_set() {
        assert_eq!(table("").unwrap().timeout_secs, 30);
        assert_eq!(table("[approval]\n").unwrap().timeout_secs, 30);
        for secs in TIMEOUT_SECS_SET {
            let got = table(&format!("[approval]\ntimeout_secs = {secs}\n")).unwrap();
            assert_eq!(got.timeout_secs, secs);
        }
        for bad in [
            "0",
            "45",
            "120",
            "-30",
            "30.0",
            "\"30\"",
            "true",
            "[30]",
            "9223372036854775807",
        ] {
            let err = table(&format!("[approval]\ntimeout_secs = {bad}\n"))
                .expect_err(bad)
                .to_string();
            assert!(
                err.contains("[approval] timeout_secs") && err.contains("15, 30, 60 or 90"),
                "{bad}: {err}"
            );
        }
        let err = table("[approval]\nsteal_focus = true\n")
            .expect_err("steal_focus is not a key")
            .to_string();
        assert!(err.contains("steal_focus"), "{err}");
    }

    #[test]
    fn a_refused_string_is_echoed_bounded() {
        let long = "x".repeat(500);
        let err = table(&format!("[approval]\ntimeout_secs = \"{long}\"\n"))
            .unwrap_err()
            .to_string();
        assert!(err.len() < 200, "{err}");
    }

    /// gortyn/7.3 (P7-16, decision 16): absent → native first; every kind of
    /// the FULL vocabulary parses on every platform (review F12: a config
    /// shared across seats must not brick the seat where that kind has no
    /// helper); anything else refuses, naming the key and the set, beside
    /// `timeout_secs`'s refusal.
    #[test]
    fn prefer_factor_accepts_exactly_the_vocabulary() {
        assert_eq!(table("").unwrap().prefer_factor, None);
        assert_eq!(table("[approval]\n").unwrap().prefer_factor, None);
        for kind in proxenos_grants::approval::FACTOR_KINDS {
            let got = table(&format!(
                "[approval]\nprefer_factor = \"{}\"\n",
                kind.as_str()
            ))
            .unwrap();
            assert_eq!(got.prefer_factor, Some(*kind));
            assert_eq!(got.timeout_secs, DEFAULT_TIMEOUT_SECS);
        }
        let both =
            table("[approval]\ntimeout_secs = 60\nprefer_factor = \"yubikey_piv\"\n").unwrap();
        assert_eq!(
            both,
            Settings {
                timeout_secs: 60,
                prefer_factor: Some(FactorKind::YubikeyPiv),
            }
        );
        for bad in [
            "",
            "YubiKey_PIV",
            "yubikey_piv ",
            " yubikey_piv",
            "yubikey",
            "yubikey_fido2",
            "phone_secure_enclave",
            "touch_id",
        ] {
            let err = table(&format!("[approval]\nprefer_factor = {bad:?}\n"))
                .expect_err(bad)
                .to_string();
            assert!(
                err.contains("[approval] prefer_factor")
                    && err.contains("macos_secure_enclave, yubikey_piv"),
                "{bad:?}: {err}"
            );
        }
        // Not a string: serde's type error, which names the key.
        for bad in ["1", "true", "[\"yubikey_piv\"]"] {
            let err = table(&format!("[approval]\nprefer_factor = {bad}\n"))
                .expect_err(bad)
                .to_string();
            assert!(err.contains("prefer_factor"), "{bad}: {err}");
        }
        // A bad prefer_factor refuses even beside a good timeout, and a bad
        // timeout beside a good prefer_factor.
        assert!(table("[approval]\ntimeout_secs = 30\nprefer_factor = \"x\"\n").is_err());
        assert!(table("[approval]\ntimeout_secs = 31\nprefer_factor = \"yubikey_piv\"\n").is_err());
    }

    #[test]
    fn a_refused_prefer_factor_is_echoed_bounded() {
        let long = "y".repeat(500);
        let err = table(&format!("[approval]\nprefer_factor = \"{long}\"\n"))
            .unwrap_err()
            .to_string();
        assert!(err.len() < 200, "{err}");
    }

    /// P6-5, P7-16: FILE-only. No flag or env var names the table or its keys,
    /// so a launch surface can never override what the file says — nor
    /// reorder the factors. Names are compared with `-` read as `_`, so a
    /// `--prefer-factor` flag is caught as surely as a `PREFER_FACTOR` env var.
    #[test]
    fn no_flag_or_env_var_sets_the_approval_keys() {
        for arg in crate::cli::Args::command().get_arguments() {
            let id = arg.get_id().as_str().to_ascii_lowercase();
            let long = arg.get_long().unwrap_or_default().to_ascii_lowercase();
            let env = arg
                .get_env()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            for name in [&id, &long, &env] {
                let name = name.replace('-', "_");
                assert!(
                    !name.contains("approval")
                        && !name.contains("timeout_secs")
                        && !name.contains("prefer_factor"),
                    "{id} / {long} / {env}"
                );
            }
        }
    }

    /// P7-18: on a `unix` seat the startup line reads the factors and names
    /// `prefer_factor`. Where it describes asks (posture `on`, a helper) it
    /// states the selection — while dark, that the key is read but not yet
    /// routed — and why the preferred kind cannot lead, as of startup: no
    /// helper here (review F12's accepted-but-inert case), the helper absent,
    /// or no factor of it enrolled. At `off` it states neither. Captured
    /// through a thread-local subscriber (never global).
    #[cfg(unix)]
    #[test]
    fn the_startup_line_names_prefer_factor_and_whether_it_can_lead_here() {
        use proxenos_kernel::EnforcePosture::{Off, On};
        use std::os::unix::fs::PermissionsExt as _;
        let state = tempfile::tempdir().unwrap();
        let factors = enrollment::factors_dir(state.path());
        std::fs::create_dir_all(&factors).unwrap();
        std::fs::set_permissions(&factors, std::fs::Permissions::from_mode(0o700)).unwrap();
        let present = state.path().join("helper");
        std::fs::write(&present, "").unwrap();
        let absent = state.path().join("no-such-helper");
        let both = |path: &Path| {
            Helpers::of([
                (FactorKind::MacosSecureEnclave, path.to_owned()),
                (FactorKind::YubikeyPiv, path.to_owned()),
            ])
        };
        let enroll_touch_id = || {
            let mut scalar = [0u8; 32];
            scalar[0] = 0x21;
            scalar[31] = 0x07;
            let key = p256::ecdsa::SigningKey::from_slice(&scalar).unwrap();
            let file = factors.join("macos_secure_enclave.json");
            std::fs::write(
                &file,
                serde_json::json!({
                    "format": 1,
                    "factor_kind": "macos_secure_enclave",
                    "policy": "biometry_current_set",
                    "public_key_sec1_hex": encode_lower_hex(
                        key.verifying_key().to_encoded_point(false).as_bytes()
                    ),
                    "blob_hex": "ab".repeat(569),
                    "domain_state_hash_hex": "59".repeat(32),
                    "created_at": "2026-09-30T01:02:03Z",
                })
                .to_string(),
            )
            .unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        };
        let settings = Settings {
            timeout_secs: 30,
            prefer_factor: Some(FactorKind::MacosSecureEnclave),
        };
        let line = |helpers: &Helpers, posture| {
            let log = tempfile::NamedTempFile::new().unwrap();
            {
                let _guard = tracing::subscriber::set_default(
                    tracing_subscriber::fmt()
                        .without_time()
                        .with_ansi(false)
                        .with_writer(log.reopen().unwrap())
                        .finish(),
                );
                log_startup(&settings, state.path(), helpers, posture);
            }
            let text = std::fs::read_to_string(log.path()).unwrap();
            let line = text
                .lines()
                .find(|l| l.contains("runtime approval: posture"))
                .unwrap_or_else(|| panic!("no startup line in {text:?}"))
                .to_owned();
            assert!(line.contains("macos_secure_enclave"), "{line}");
            assert!(line.contains("timeout_secs=30"), "{line}");
            line
        };
        let dark =
            crate::grants::signing::ask::SELECTION == crate::grants::signing::ask::Selection::Dark;
        const NO_HELPER: &str = "no helper on this seat, so it never leads here";
        const ABSENT: &str = "helper is absent, so its kind cannot lead";
        const NOT_ENROLLED: &str = "no factor of prefer_factor's kind is enrolled yet";
        const ROUTED: &str = "prefer_factor is read but not yet routed";
        // (helpers, posture, enrolled first, the one reason expected or none)
        let rows: [(Helpers, _, bool, Option<&str>); 5] = [
            (
                Helpers::only(FactorKind::YubikeyPiv, present.clone()),
                On,
                false,
                Some(NO_HELPER),
            ),
            (both(&absent), On, false, Some(ABSENT)),
            (both(&present), On, false, Some(NOT_ENROLLED)),
            (both(&present), On, true, None),
            (
                Helpers::only(FactorKind::YubikeyPiv, present.clone()),
                Off,
                true,
                None,
            ),
        ];
        for (helpers, posture, enroll, want) in rows {
            if enroll {
                enroll_touch_id();
            }
            // While dark only "never leads here" is stated: the remediable
            // reasons would promise a lead nothing routes.
            let want = want.filter(|reason| !dark || *reason == NO_HELPER);
            let line = line(&helpers, posture);
            for reason in [NO_HELPER, ABSENT, NOT_ENROLLED] {
                assert_eq!(
                    line.contains(reason),
                    want == Some(reason),
                    "{reason}: {line}"
                );
            }
            assert_eq!(line.contains(ROUTED), dark && posture == On, "{line}");
            if posture == Off {
                assert!(!line.contains("an ask"), "nothing asks at off: {line}");
            }
        }
    }

    #[test]
    fn hex_is_strict_lowercase_and_round_trips() {
        assert_eq!(decode_lower_hex(""), Some(Vec::new()));
        assert_eq!(decode_lower_hex("00ff7a"), Some(vec![0, 255, 0x7a]));
        for bad in ["0", "0F", "zz", "0 ", " 00", "0x00"] {
            assert_eq!(decode_lower_hex(bad), None, "{bad:?}");
        }
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(decode_lower_hex(&encode_lower_hex(&bytes)), Some(bytes));
    }
}
