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
// wherever a helper resolves (macOS today; Linux's YubiKey helper is mapped
// when it can serve an ask, gortyn/7.2a).
#[cfg(unix)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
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
// gortyn/6.1 (clause 1): the live touch, run by hand at the Mac.
#[cfg(all(test, target_os = "macos"))]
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

    /// Every resolved helper, in `FACTOR_KINDS` order. Read by the macOS
    /// startup line only.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn iter(&self) -> impl Iterator<Item = (FactorKind, &Path)> {
        self.by_kind.iter().map(|(k, path)| (*k, path.as_path()))
    }

    /// One kind's helper: the phase-6 rigs' Touch ID puppet, and the
    /// helper-by-kind tables.
    #[cfg(test)]
    pub(crate) fn only(kind: FactorKind, path: PathBuf) -> Self {
        Self {
            by_kind: vec![(kind, path)],
        }
    }
}

/// The `[approval]` table resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    /// How long an ask waits for an answer, from enqueue. The effective value
    /// is on every approval row (`approval_timeout_secs`).
    pub timeout_secs: u32,
}

impl Settings {
    /// Resolve the table, refusing STARTUP on any value outside the set.
    ///
    /// Validated on every platform and never refused for platform: a Linux
    /// seat has no factor, and a config shared with the Mac must still start
    /// there (review F12). The refusal names the key and the set, whatever the
    /// bad value's type.
    pub fn resolve(file: Option<&ApprovalFileConfig>) -> anyhow::Result<Self> {
        let Some(value) = file.and_then(|a| a.timeout_secs.as_ref()) else {
            return Ok(Self {
                timeout_secs: DEFAULT_TIMEOUT_SECS,
            });
        };
        if let toml::Value::Integer(n) = value
            && let Some(secs) = TIMEOUT_SECS_SET
                .iter()
                .copied()
                .find(|s| i64::from(*s) == *n)
        {
            return Ok(Self { timeout_secs: secs });
        }
        anyhow::bail!(
            "[approval] timeout_secs must be one of 15, 30, 60 or 90 (seconds; default 30), \
             got {}",
            shown(value)
        );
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
/// Off macOS the line does not read the factors directory and says "no
/// factor on this platform". Two items move Linux, in order: gortyn/7.2a's
/// second sub-PR maps its YubiKey helper (`runner.rs::helper_file_name_on`),
/// and gortyn/7.3's P7-18 (the phase-7 PRD) widens this block to `unix`.
/// Between the two, on the integration branch only, a Linux seat's line says
/// "no factor" while its door can ask.
pub(crate) fn log_startup(
    settings: &Settings,
    state_dir: &Path,
    helpers: &Helpers,
    posture: proxenos_kernel::EnforcePosture,
) {
    #[cfg(target_os = "macos")]
    {
        let uid = rustix::process::geteuid().as_raw();
        let read = enrollment::read_enrolled(&enrollment::factors_dir(state_dir), uid);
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
        tracing::info!(
            target: "approval",
            posture = posture.as_str(),
            timeout_secs = settings.timeout_secs,
            helpers = ?helpers,
            factors = ?factors,
            "{what}"
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (state_dir, helpers);
        tracing::info!(
            target: "approval",
            posture = posture.as_str(),
            timeout_secs = settings.timeout_secs,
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

    /// P6-5: FILE-only. No flag or env var names the table or its key, so a
    /// launch surface can never override what the file says.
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
                assert!(
                    !name.contains("approval") && !name.contains("timeout_secs"),
                    "{id} / {long} / {env}"
                );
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
