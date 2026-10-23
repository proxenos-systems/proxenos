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
// caller, the sandbox agent door's driving half (`agent`'s `serve`/`drive`
// are `cfg(unix)`, gortyn/8.1 P8-6; Windows's agent transport — the upstream
// pipe, the host door, the key-holding seat — never asks, so no ask can exist
// there). A helper resolves on macOS and, since gortyn/7.2a, on Linux
// (`proxenos-factor`); the allow outside tests dates from phase-6, when no
// helper resolved off macOS (the reason corrected by the gortyn/phase-7 code
// security review's S23, F8-5).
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

// The words of proxd's hard-core-limit-0 warning (`HARD_CORE_LIMIT_0`,
// below) after its `approval: ` prefix, once: a macro because `concat!` takes
// literals, not constants.
macro_rules! hard_core_limit_0_body {
    () => {
        "the hard core-file limit is 0, so a crash in the PIN prompt can leave PIN digits in a \
         crash report (e.g. Apport). Set the hard core limit to 1 for the user proxd runs as \
         (still no core files); the YubiKey approval runbook says how to apply it."
    };
}

/// proxd's warning when its own hard core-file limit is 0 and the PIN prompt
/// can run ([`core_limit_warning`]; gortyn/7 Astra A1, operator ruling
/// 2026-10-16), logged once per process, at startup or at the first ask that
/// finds it due (`warn_core_limit_once`): the Linux YubiKey helper inherits
/// proxd's limits, and under a hard 0 it sets its core limit to 0, not 1, so a
/// crash handler that ignores the limit (Apport) still receives a crashed PIN
/// prompt's dump — none of its memory (the helper's dump filter is 0), but its
/// registers. The operator-approved text, byte for byte, pinned by this
/// crate's own test. It speaks for proxd's limit only: `proxenos-factor
/// enroll` prints its own line, about its own limit (operator ruling
/// 2026-10-16), so the two crates' texts differ by design.
///
/// Test-only: proxd logs the body ([`HARD_CORE_LIMIT_0_BODY`]) under the
/// `approval` target, which its subscriber renders as `approval: `. This is
/// that prefix and the body joined by `concat!`, so the rendered line is the
/// approved text with no runtime strip (the narrowed review's F5).
#[cfg(test)]
pub(crate) const HARD_CORE_LIMIT_0: &str = concat!("approval: ", hard_core_limit_0_body!());

/// What proxd logs at WARN under the `approval` target: the approved text
/// without the `approval: ` the target renders as.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const HARD_CORE_LIMIT_0_BODY: &str = hard_core_limit_0_body!();

/// The warning, due only where the PIN prompt can run this boot (operator
/// ruling 2026-10-16): posture `on`, the YubiKey helper resolved, a
/// usable YubiKey enrollment, and a hard core-file limit of 0. The prompt runs
/// only in an ask at `on` — `audit`'s would-be ask runs no helper
/// (`grants::signing::ask::would_ask`) and at `off` nothing asks; the posture
/// is fixed for the boot — and only for an enrolled YubiKey whose helper is in
/// the map. Anywhere else the line would warn of a prompt that cannot run: the
/// map holds the YubiKey helper's path on every Linux proxd whose executable
/// resolves (existence unchecked, `runner::helpers_beside`), so the helper
/// alone put it on every hard-0 Linux host, enrolled or not, at any posture. A
/// YubiKey enrolled after startup is covered by the ask: the first ask that
/// finds it warns of proxd's limit (`warn_core_limit_once`). `enroll` speaks
/// only for its own limit, which can differ from proxd's.
///
/// The caller passes the facts, so the decision is one table: whether the
/// helper map has `yubikey_piv`, whether the enrollment read found a usable
/// `yubikey_piv` entry, and the hard limit — `None` is no limit (rustix reads
/// `RLIM_INFINITY` as `None`); an unknown limit would be read the same way,
/// silent. The text it returns is the body proxd logs. Every lane, like the
/// hex helpers below: only its caller is Linux-only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn core_limit_warning(
    posture: proxenos_kernel::EnforcePosture,
    yubikey_helper: bool,
    yubikey_enrolled: bool,
    hard: Option<u64>,
) -> Option<&'static str> {
    (posture == proxenos_kernel::EnforcePosture::On
        && yubikey_helper
        && yubikey_enrolled
        && hard == Some(0))
    .then_some(HARD_CORE_LIMIT_0_BODY)
}

/// Whether the hard-core-limit-0 warning has been logged: the one latch both
/// sites share (`warn_core_limit_once`), process-global, never reset.
#[cfg(target_os = "linux")]
static CORE_LIMIT_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Logs [`HARD_CORE_LIMIT_0_BODY`] at WARN under the `approval` target where
/// [`core_limit_warning`] is due, at most once per process (operator ruling
/// 2026-10-16). Two sites decide it, each from the facts it holds: the startup
/// line ([`log_startup`]), and the ask (`grants::signing::ask::decide`),
/// because enrolling after startup is the primary flow and the startup line
/// cannot see a YubiKey enrolled later. They share this one latch, so a
/// startup warning silences every ask, and after a silent startup the first
/// ask that finds it due warns and no later ask does. A call that is not due
/// leaves the latch unspent. Linux only, like both callers.
#[cfg(target_os = "linux")]
pub(crate) fn warn_core_limit_once(
    posture: proxenos_kernel::EnforcePosture,
    yubikey_helper: bool,
    yubikey_enrolled: bool,
    hard: Option<u64>,
) {
    let Some(warning) = core_limit_warning(posture, yubikey_helper, yubikey_enrolled, hard) else {
        return;
    };
    // `swap`, not a load then a store: two asks at once log it once.
    if CORE_LIMIT_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    tracing::warn!(target: "approval", "{warning}");
}

/// Whether this process has logged the warning. The ask reads it before it
/// gathers the facts, so once the latch is spent no ask pays for a getrlimit
/// and a scan of the enrolled list (the narrowed review's F7). A shortcut
/// only: `warn_core_limit_once`'s `swap` still decides, so a stale `false`
/// costs one wasted gather, never a second line.
#[cfg(target_os = "linux")]
pub(crate) fn core_limit_warned() -> bool {
    CORE_LIMIT_WARNED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Declines the calling test outside nextest (the narrowed review's F8): prints why
/// and returns `true`, and the caller returns at once.
/// The tests that lower this process's hard core-file limit, or rely on the
/// latch above, are correct only in a process of their own: under a runner
/// that runs a binary's tests as threads of one process (`cargo test`, most
/// IDE runners) one test's hard 0 or spent latch leaks into the next, which
/// then fails for the wrong reason or skips. nextest runs each test in its
/// own process and sets `NEXTEST` there (measured with 0.9.137, beside
/// `NEXTEST_EXECUTION_MODE=process-per-test`; `cargo test` sets neither).
/// Called first, before the test touches either: outside nextest the test
/// declines to run, saying why, as proxenos-ipc's `accept_resilience` does
/// (`.config/nextest.toml` lists both).
#[cfg(all(test, unix))]
pub(crate) fn declines_outside_nextest() -> bool {
    let declines = std::env::var_os("NEXTEST").is_none();
    if declines {
        eprintln!(
            "skipping: needs nextest's one process per test (run it with `cargo nextest run`): \
             it lowers this process's hard core-file limit or relies on the once-per-process \
             warning latch, which leak between tests that share a process"
        );
    }
    declines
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
/// platform names `prefer_factor` when one is set (decision 16); an unset
/// preference leaves the field out. Where the line describes
/// asks — posture `on`, at least one helper — it adds the selection
/// (`ask::SELECTION`, decision 10): when dark, that the key is read but not
/// routed and an ask uses the first served file by name; when live, the
/// order. At `audit` and `on`, a `prefer_factor` whose kind has NO helper in
/// `helpers` is said never to lead here (review F12) — the one clause about
/// the preference then: the map is resolved once and fixed for the run, so
/// that is a fact of the seat, unlike a helper file's presence or an
/// enrollment, which (D2, above) the line states beside the text and never
/// branches on.
///
/// On Linux, before that line, one WARN where the PIN prompt can run and
/// this proxd's hard core-file limit is 0 ([`core_limit_warning`]): the
/// helper inherits the limit and runs at a core limit of 0, and its `sign`
/// says nothing (P6-1), so proxd is where the operator hears it. Here because
/// the posture, the helper map (resolved once, before this call) and
/// this line's own enrollment read are all in hand; that one read decides it,
/// never a second. This is the first of two sites sharing one latch
/// (`warn_core_limit_once`): enrolling after startup is the primary flow, so
/// the ask warns too when this line could not — once per process across both.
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
        #[cfg(target_os = "linux")]
        warn_core_limit_once(
            posture,
            helpers.for_kind(FactorKind::YubikeyPiv).is_some(),
            read.factors
                .iter()
                .any(|e| e.factor.kind == FactorKind::YubikeyPiv),
            rustix::process::getrlimit(rustix::process::Resource::Core).maximum,
        );
        // The selection is stated only where the line describes asks: posture
        // `on` with a helper (at `off` nothing asks; `audit`'s would-be ask
        // runs no helper and selects nothing; no helper is no factor).
        let asks = posture == proxenos_kernel::EnforcePosture::On && !helpers.is_empty();
        // A shared config may prefer a kind this seat cannot serve (review
        // F12): accepted, and said so wherever the line describes approval at
        // all (not `off`) — the map is fixed for the run, so it is a fact of
        // the seat. It is the one clause about the preference when it holds.
        let unserved = settings
            .prefer_factor
            .filter(|kind| {
                posture != proxenos_kernel::EnforcePosture::Off && helpers.for_kind(*kind).is_none()
            })
            .map_or("", |_| {
                "; prefer_factor names a kind with no helper on this seat, so it never leads here"
            });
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
            (crate::grants::signing::ask::Selection::Dark, Some(_)) if unserved.is_empty() => {
                "; prefer_factor is read but not routed (the selection is dark): an ask uses \
                 the first enrolled factor by file name whose kind has a helper"
            }
            (crate::grants::signing::ask::Selection::Dark, _) => {
                "; an ask uses the first enrolled factor by file name whose kind has a helper"
            }
            (crate::grants::signing::ask::Selection::Live, Some(_)) if unserved.is_empty() => {
                "; an ask tries the enrolled factors in order (prefer_factor, then native \
                 first), the next only after a failure before ready"
            }
            (crate::grants::signing::ask::Selection::Live, _) => {
                "; an ask tries the enrolled factors native first, the next only after a \
                 failure before ready"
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

    /// P7-18: on a `unix` seat the startup line names `prefer_factor`; where
    /// it describes asks (posture `on`, a helper) it states the selection —
    /// when dark, that the key is read but not routed; when live, the order
    /// with or without the preference leading (no preference set is native
    /// first, the `Settings` default); at `audit` and
    /// `on` a preferred kind with no helper in the map is said never to lead
    /// here (review F12), and then that is the one clause about the
    /// preference; at `off` neither. Each row gets its own state directory;
    /// captured through a thread-local subscriber (never global).
    #[cfg(unix)]
    #[test]
    fn the_startup_line_names_prefer_factor_and_whether_it_can_lead_here() {
        use proxenos_kernel::EnforcePosture::{Audit, Off, On};
        let dark =
            crate::grants::signing::ask::SELECTION == crate::grants::signing::ask::Selection::Dark;
        const NO_HELPER: &str = "no helper on this seat, so it never leads here";
        const ROUTED: &str = "prefer_factor is read but not routed";
        const ORDERED: &str = "in order (prefer_factor, then native first)";
        const NATIVE: &str = "tries the enrolled factors native first";
        #[derive(Clone, Copy)]
        enum Map {
            /// Linux's shape: the preferred Touch ID kind has no helper.
            YubikeyOnly,
            /// macOS's shape: both kinds served.
            Both,
            /// No helper at all.
            Empty,
        }
        let touch_id = Some(FactorKind::MacosSecureEnclave);
        // (the helper map, posture, prefer_factor, "never leads here" expected)
        let rows = [
            (Map::YubikeyOnly, On, touch_id, true),
            (Map::YubikeyOnly, Audit, touch_id, true),
            (Map::YubikeyOnly, Off, touch_id, false),
            (Map::YubikeyOnly, On, None, false),
            (Map::Both, On, touch_id, false),
            (Map::Both, Audit, touch_id, false),
            (Map::Both, On, None, false),
            (Map::Empty, On, touch_id, true),
            (Map::Empty, Off, touch_id, false),
        ];
        for (map, posture, prefer_factor, never_leads) in rows {
            let settings = Settings {
                timeout_secs: 30,
                prefer_factor,
            };
            let preferred = prefer_factor.is_some();
            let state = tempfile::tempdir().unwrap();
            let helper = state.path().join("helper");
            let helpers = match map {
                Map::YubikeyOnly => Helpers::only(FactorKind::YubikeyPiv, helper),
                Map::Both => Helpers::of([
                    (FactorKind::MacosSecureEnclave, helper.clone()),
                    (FactorKind::YubikeyPiv, helper),
                ]),
                Map::Empty => Helpers::default(),
            };
            let log = tempfile::NamedTempFile::new().unwrap();
            {
                let _guard = tracing::subscriber::set_default(
                    tracing_subscriber::fmt()
                        .without_time()
                        .with_ansi(false)
                        .with_writer(log.reopen().unwrap())
                        .finish(),
                );
                log_startup(&settings, state.path(), &helpers, posture);
            }
            let text = std::fs::read_to_string(log.path()).unwrap();
            let line = text
                .lines()
                .find(|l| l.contains("runtime approval: posture"))
                .unwrap_or_else(|| panic!("no startup line in {text:?}"));
            let label = format!("{posture:?}, {} helper(s): {line}", helpers.iter().count());
            assert_eq!(
                line.contains("prefer_factor=\"macos_secure_enclave\""),
                preferred,
                "{label}"
            );
            assert!(line.contains("timeout_secs=30"), "{label}");
            assert_eq!(line.contains(NO_HELPER), never_leads, "{label}");
            let asks = posture == On && !helpers.is_empty();
            assert_eq!(line.contains("an ask"), asks, "{label}");
            assert_eq!(
                line.contains(ROUTED),
                dark && asks && preferred && !never_leads,
                "{label}"
            );
            assert_eq!(
                line.contains(ORDERED),
                !dark && asks && preferred && !never_leads,
                "{label}"
            );
            assert_eq!(
                line.contains(NATIVE),
                !dark && asks && (never_leads || !preferred),
                "{label}"
            );
            // One clause about the preference, whatever SELECTION is: the
            // message names `prefer_factor` at most once (the field
            // `prefer_factor=` aside), and exactly once beside the notice.
            let clauses =
                line.matches("prefer_factor").count() - line.matches("prefer_factor=").count();
            assert!(clauses <= 1, "one clause about the preference: {label}");
            if never_leads {
                assert_eq!(clauses, 1, "{label}");
            }
        }
    }

    /// Operator ruling C (2026-10-16): the startup warning is due only where
    /// the PIN prompt can run — posture `on`, the YubiKey helper resolved, a
    /// YubiKey enrolled — and the hard core limit is 0: of every combination
    /// of the four, exactly that one (silent at 1, at any larger value and
    /// with no limit, `None`). Its text is the operator-approved line byte for
    /// byte, proxd's alone (`proxenos-factor enroll` prints its own line, about
    /// its own limit), joined from the `approval: ` its target renders as and
    /// the body `core_limit_warning` returns, which proxd logs.
    #[test]
    fn the_core_limit_warning_is_due_at_a_hard_limit_of_0_only_where_the_pin_prompt_can_run() {
        use proxenos_kernel::EnforcePosture::{Audit, Off, On};
        const APPROVED: &str = "approval: the hard core-file limit is 0, so a crash in the PIN \
                                prompt can leave PIN digits in a crash report (e.g. Apport). Set \
                                the hard core limit to 1 for the user proxd runs as (still no \
                                core files); the YubiKey approval runbook says how to apply it.";
        assert_eq!(HARD_CORE_LIMIT_0, APPROVED);
        let mut due = Vec::new();
        for posture in [Off, Audit, On] {
            for helper in [false, true] {
                for enrolled in [false, true] {
                    for hard in [Some(0), Some(1), Some(4096), Some(u64::MAX), None] {
                        if let Some(text) = core_limit_warning(posture, helper, enrolled, hard) {
                            assert_eq!(format!("approval: {text}"), APPROVED);
                            due.push((posture, helper, enrolled, hard));
                        }
                    }
                }
            }
        }
        assert_eq!(due, [(On, true, true, Some(0))]);
    }

    /// The warning's call site (operator ruling C, 2026-10-16): `log_startup`
    /// logs it once at WARN, on Linux only, where the PIN prompt can run and
    /// this process's hard core limit is 0 — posture `on`, the YubiKey helper
    /// in the map, and a YubiKey enrollment in the state dir that the line's
    /// own read accepts (gortyn/7.0's recorded 5.8.0 token, the format-2 file
    /// `enroll` writes). Silent at `audit` and at `off`; with nothing enrolled
    /// or only Touch ID; with the YubiKey enrolled but only another kind's
    /// helper or none; and while the hard limit is nonzero. Never off Linux.
    /// The test lowers its own process's limit (nextest runs each test alone,
    /// and outside nextest the test declines to run, `declines_outside_nextest`)
    /// after the row that needs it nonzero; a runner already at 0 skips that
    /// row and says so. Row (1) runs last: its warning spends the process's
    /// one (`warn_core_limit_once`), so a silent row after it would be silent
    /// for the latch, not for its own facts.
    #[cfg(unix)]
    #[test]
    fn the_startup_warns_on_linux_at_a_hard_core_limit_of_0_only_where_the_pin_prompt_can_run() {
        if declines_outside_nextest() {
            return;
        }
        use std::os::unix::fs::PermissionsExt as _;

        use enrollment::tests::{token_580, v2_name, v2_value, valid_json};
        use proxenos_kernel::EnforcePosture::{self, Audit, Off, On};
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

        // A state dir whose factors dir holds `files`, each a usable
        // enrollment to the read `log_startup` makes; the kinds it read.
        let state_with = |files: &[(String, String)]| {
            let state = tempfile::tempdir().unwrap();
            let dir = enrollment::factors_dir(state.path());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
            for (name, text) in files {
                let path = dir.join(name);
                std::fs::write(&path, text).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            let read = enrollment::read_enrolled(&dir, rustix::process::geteuid().as_raw());
            assert!(read.rejected.is_empty(), "{:?}", read.rejected);
            let kinds: Vec<FactorKind> = read.factors.iter().map(|e| e.factor.kind).collect();
            (state, kinds)
        };
        let token = token_580();
        let (yubikey_enrolled, kinds) =
            state_with(&[(v2_name(token.serial, "9c"), v2_value(&token).to_string())]);
        assert_eq!(kinds, [FactorKind::YubikeyPiv], "the token is enrolled");
        let (touch_id_enrolled, kinds) =
            state_with(&[("macos_secure_enclave.json".to_owned(), valid_json())]);
        assert_eq!(kinds, [FactorKind::MacosSecureEnclave]);
        let (nothing_enrolled, kinds) = state_with(&[]);
        assert!(kinds.is_empty());

        let settings = Settings {
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            prefer_factor: None,
        };
        let warned = |state: &tempfile::TempDir, helpers: &Helpers, posture: EnforcePosture| {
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
            let lines: Vec<&str> = text
                .lines()
                .filter(|l| l.contains(HARD_CORE_LIMIT_0))
                .collect();
            assert!(lines.len() <= 1, "logged once at most: {text}");
            if let Some(line) = lines.first() {
                assert_eq!(
                    line.trim(),
                    format!("WARN {HARD_CORE_LIMIT_0}"),
                    "at WARN, the approved text once"
                );
            }
            !lines.is_empty()
        };
        let helper = yubikey_enrolled.path().join("helper");
        let yubikey = Helpers::only(FactorKind::YubikeyPiv, helper.clone());
        let touch_id = Helpers::only(FactorKind::MacosSecureEnclave, helper);

        if getrlimit(Resource::Core).maximum == Some(0) {
            println!("SKIP (row 6, nonzero): this runner's hard core limit is already 0");
        } else {
            assert!(
                !warned(&yubikey_enrolled, &yubikey, On),
                "(6) a nonzero hard core limit is silent"
            );
        }
        setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )
        .expect("lowering the core limit to 0");
        assert!(
            !warned(&yubikey_enrolled, &yubikey, Audit),
            "(2) audit runs no helper: silent"
        );
        assert!(
            !warned(&yubikey_enrolled, &yubikey, Off),
            "(3) off asks nothing: silent"
        );
        assert!(
            !warned(&nothing_enrolled, &yubikey, On),
            "(4) nothing enrolled: silent"
        );
        assert!(
            !warned(&touch_id_enrolled, &yubikey, On),
            "(4) only Touch ID enrolled: silent"
        );
        assert!(
            !warned(&yubikey_enrolled, &touch_id, On),
            "(5) only another kind's helper: silent"
        );
        assert!(
            !warned(&yubikey_enrolled, &Helpers::default(), On),
            "(5) no helper: silent"
        );
        assert_eq!(
            warned(&yubikey_enrolled, &yubikey, On),
            cfg!(target_os = "linux"),
            "(1) on, the YubiKey helper, the YubiKey enrolled: warned on Linux only"
        );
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
