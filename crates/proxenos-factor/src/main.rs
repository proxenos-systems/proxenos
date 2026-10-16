// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-factor`: the Linux YubiKey PIV approval helper (gortyn/phase-7,
//! decision 3). proxd runs `proxenos-factor sign <factor_file>` from beside
//! its own executable (`approval/runner.rs::helper_file_name_on` maps the
//! `yubikey_piv` kind to it on Linux) and speaks `proxenos-approval/1` with it
//! on stdin/stdout ([`protocol`]).
//!
//! Linux only: elsewhere the binary refuses in one line. The logic below the
//! transport compiles and is tested on every target.

// P7-6: no `unsafe` in this crate (the FFI is `pcsc-sys`'s; CLAUDE.md's
// list of the crates allowed it does not name this one).
#![forbid(unsafe_code)]
// Off Linux only the tests reach the modules.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(unix)]
mod banner;
#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod enroll;
mod factor_file;
#[cfg(unix)]
mod parent_watch;
#[cfg(unix)]
mod prompt;
mod protocol;
#[cfg(test)]
mod rig;
#[cfg(unix)]
mod session;
mod sign;

use std::process::ExitCode;

// The PIV commands and the PC/SC transport live in `proxenos-piv-card` (7.2b:
// shared with the Mac helper's FFI); the rest of the crate names them here.
use proxenos_piv_card::{apdu, card};

/// What the command line asked: paths stay `OsString` — a factor file or a
/// directory need not be UTF-8 (#647's review, F3) — and only the words are
/// compared as text.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Sign(std::ffi::OsString),
    Enroll {
        dir: std::ffi::OsString,
        serial: u32,
        replace: bool,
    },
}

fn parse_args(args: Vec<std::ffi::OsString>) -> Option<Command> {
    let mut args = args.into_iter();
    let verb = args.next()?;
    match verb.to_str()? {
        "sign" => {
            let factor_file = args.next()?;
            args.next().is_none().then_some(Command::Sign(factor_file))
        }
        "enroll" => {
            let dir = args.next()?;
            let rest: Vec<String> = args.map(|a| a.into_string().ok()).collect::<Option<_>>()?;
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            let (serial, replace) = match rest.as_slice() {
                ["--serial", n] => (n, false),
                ["--serial", n, "--replace"] | ["--replace", "--serial", n] => (n, true),
                _ => return None,
            };
            Some(Command::Enroll {
                dir,
                serial: serial.parse().ok()?,
                replace,
            })
        }
        _ => None,
    }
}

/// Keep the PIN out of any core file (gortyn/7 secreview S1): from the
/// prompt's answer until its VERIFY is sent the PIN is in this process's
/// heap, and that send can wait on another PC/SC client's transaction — a
/// crash signal there would hand the image, PIN included, to the system's
/// core handler (systemd-coredump keeps it on disk), where the PIN's custody
/// says it never goes. The askpass or pinentry program the helper runs holds
/// the PIN too, and exec makes a same-uid program dumpable again (GPT-6
/// Astra's A1), so what covers it must survive fork and exec. That closes A1
/// for the prompts the helper execs. A prompter it does not start inherits
/// neither setting: pinentry-gnome3 hands the PIN to gcr-prompter, which
/// D-Bus activates (`future/0305`). Run FIRST in every mode, before a prompt,
/// the smart-card service or a file is touched; any step's `Err` refuses,
/// nothing spent.
///
/// Three steps, in this order:
/// 1. The core limit {1,1}, not {0,0}. When `core_pattern` pipes to a
///    handler the kernel does not stop at the limit: it streams the whole
///    core and passes the limit on as `%c`, which systemd-coredump honours
///    and Apport, per its source, ignores. At exactly 1 the kernel aborts the
///    dump before any handler runs, and a file core below one page is never
///    written. The hard limit too: nothing in this process can raise it.
///    Under an inherited hard limit of 0 (a limits.conf `hard core 0`, a
///    unit's `LimitCORE=0`, a launcher's `ulimit -Hc 0`) {1,1} is a raise,
///    which no unprivileged process may make: EPERM. Then, where the hard
///    limit reads 0, the limit is {0,0} and the helper goes on (operator
///    ruling 2026-10-16: min(1, the inherited hard limit)), so such a seat
///    still approves, at a cost: a handler that ignores the limit gets a
///    crashed prompt's dump — none of its heap or stack (step 2), but its
///    registers, which may hold PIN digits. So enroll says so for its own
///    limit ([`ENROLL_HARD_CORE_LIMIT_0`]), and proxd, whose limit sign
///    inherits, logs its own warning once where the prompt can run (posture
///    `on`, this helper, a YubiKey enrolled): at startup, or at the first ask
///    that finds a YubiKey enrolled after it. The EPERM alone does
///    not say the hard limit is 0: a seccomp filter or an LSM can refuse the
///    raise and allow {0,0}, and a policy is not a hard limit, so the
///    fallback reads the limit ([`core_limit_falls_back_to_0`]; #675's
///    narrowed review). A hard limit that reads nonzero or cannot be read,
///    any other errno on {1,1}, or a {0,0} failure refuses with the OS error
///    under the step's name, as steps 2 and 3 do. sign's stderr reaches no
///    one (proxd discards it, and P6-1 keeps it empty), so sign prints no
///    hard-0 line, and a refusal there is `failed helper_unavailable` alone.
/// 2. Linux: `coredump_filter` 0, so a core still made (a handler mode
///    without that abort) holds no anonymous memory — no heap, no stack.
/// 3. Linux: non-dumpable, so this process makes no core at all and the same
///    uid loses its ptrace and `/proc/<pid>/mem` reach. LAST: a non-dumpable
///    task's `/proc` files belong to root, so the filter write after it fails.
///
/// Measured on odin (2026-10-16, kernel 7.2.9, systemd-coredump on a pipe):
/// under {0,0} and non-dumpable, a crashing child's full core reached the
/// pipe; under these three steps the kernel aborted it ("RLIMIT_CORE is set
/// to 1, aborting core"), the child holding 1/1 and filter 0; and the filter
/// write after non-dumpable failed with EACCES.
#[cfg(unix)]
fn harden() -> std::io::Result<CoreLimit> {
    use rustix::process::{Resource, Rlimit, setrlimit};

    // enroll prints a refusal as its one line, so it names the step.
    let refused_at =
        |step: &str, e: std::io::Error| std::io::Error::new(e.kind(), format!("{step}: {e}"));
    let set = |n| {
        setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(n),
                maximum: Some(n),
            },
        )
    };
    // A failed set leaves the hard limit as it was. Linux reads it from
    // /proc: rustix's `getrlimit` cannot fail (a refused read panics in a
    // debug build and reads uninitialized memory in a release one), and it
    // is the set's own syscall, prlimit64, so a filter that refused the set
    // by number refuses the read too. Elsewhere only tests run this.
    #[cfg(target_os = "linux")]
    let read_hard_0 = || hard_core_limit_is_0(std::fs::read_to_string("/proc/self/limits"));
    #[cfg(not(target_os = "linux"))]
    let read_hard_0 = || Some(rustix::process::getrlimit(Resource::Core).maximum == Some(0));
    let limit = match set(1) {
        Ok(()) => Ok(CoreLimit::One),
        Err(e) if core_limit_falls_back_to_0(e, read_hard_0) => set(0).map(|()| CoreLimit::Zero),
        Err(e) => Err(e),
    }
    .map_err(|e| refused_at("setrlimit RLIMIT_CORE", e.into()))?;
    #[cfg(target_os = "linux")]
    {
        use std::io::Write as _;
        std::fs::OpenOptions::new()
            .write(true)
            .open("/proc/self/coredump_filter")
            .and_then(|mut filter| filter.write_all(b"0"))
            .map_err(|e| refused_at("write /proc/self/coredump_filter", e))?;
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)
            .map_err(|e| refused_at("PR_SET_DUMPABLE", e.into()))?;
    }
    Ok(limit)
}

/// Whether step 1 of `harden` falls back to {0,0} after {1,1} failed with
/// `e`: only for EPERM, the one errno a hard limit of 0 gives, and only when
/// `read_hard_0` says the hard limit is 0 (`Some(true)`; `Some(false)` it is
/// not, `None` it could not be read). The ruling is min(1, the inherited
/// hard limit), so a filter's or an LSM's EPERM under a nonzero hard limit
/// refuses, and so does a hard limit that cannot be read: unknown is not 0.
/// Another errno refuses without the read.
#[cfg(unix)]
fn core_limit_falls_back_to_0(
    e: rustix::io::Errno,
    read_hard_0: impl FnOnce() -> Option<bool>,
) -> bool {
    e == rustix::io::Errno::PERM && read_hard_0() == Some(true)
}

/// What a read of `/proc/<pid>/limits` says of the hard core-file limit:
/// `Some(true)` 0, `Some(false)` not 0, and `None` when the read failed or
/// the text does not say (no such line, or the line cut short) — unknown,
/// never "not 0" and never 0.
fn hard_core_limit_is_0(limits: std::io::Result<String>) -> Option<bool> {
    let limits = limits.ok()?;
    let line = limits
        .lines()
        .find_map(|l| l.strip_prefix("Max core file size"))?;
    // The columns after the name: soft, hard, units.
    line.split_whitespace().nth(1).map(|hard| hard == "0")
}

/// The core-file limit `harden()` set, soft and hard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoreLimit {
    /// {1,1}: the kernel aborts any core before a handler sees it.
    One,
    /// {0,0}: the inherited hard limit was 0, so 1 was out of reach.
    Zero,
}

/// What enroll prints, on stderr before it starts, when `harden()` set
/// [`CoreLimit::Zero`]: the operator-approved text (2026-10-16), byte for
/// byte. It speaks for enroll's own limit, inherited from whatever ran
/// enroll (a shell, a launcher), which can differ from proxd's either way
/// (#675's narrowed review). proxd's warning, for its own limit (the one
/// sign inherits), is a different text in `proxenos-daemon/src/approval.rs`.
const ENROLL_HARD_CORE_LIMIT_0: &str = "approval: the hard core-file limit is 0 for this enroll, \
                                        so a crash in its PIN prompt can leave PIN digits in a \
                                        crash report (e.g. Apport). Set the hard core limit to 1 \
                                        for this user (still no core files); proxd warns \
                                        separately if its own limit is 0.";

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use std::path::Path;
    use std::time::Instant;

    const USAGE: &str =
        "usage: proxenos-factor sign <factor_file> | enroll <dir> --serial <n> [--replace]";
    let hardened = harden();
    match (parse_args(std::env::args_os().skip(1).collect()), hardened) {
        // One line on stderr, for the person who ran it (S1's amendment).
        (Some(Command::Enroll { .. }), Err(refused)) => {
            eprintln!(
                "proxenos-factor enroll: cannot keep the PIN out of a core dump: {refused}; nothing written"
            );
            ExitCode::FAILURE
        }
        (Some(Command::Sign(factor_file)), hardened) => {
            // proxd gone: exit 1, nothing on stdout — hardened or not (#665's
            // round 1).
            if !parent_watch::die_with_proxd() {
                return ExitCode::FAILURE;
            }
            if hardened.is_err() {
                // Before `ready`: proxd reads `helper_unavailable`, nothing
                // spent (operator ruling 2026-10-15: refuse, never sign
                // unhardened).
                let mut out = std::io::stdout().lock();
                protocol::say(&mut out, protocol::VERSION_LINE);
                let failed = protocol::Answer::Failed(protocol::Failure::HelperUnavailable);
                protocol::say(&mut out, &failed.line());
                return ExitCode::FAILURE;
            }
            sign::run(
                Path::new(&factor_file),
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                Instant::now,
            );
            ExitCode::SUCCESS
        }
        (
            Some(Command::Enroll {
                dir,
                serial,
                replace,
            }),
            Ok(limit),
        ) => {
            // Said and gone on: a hard limit of 0 is the operator's to raise
            // (operator ruling 2026-10-16). sign stays silent (P6-1): its
            // limit is proxd's, which proxd's startup or first-ask line covers.
            if limit == CoreLimit::Zero {
                eprintln!("{ENROLL_HARD_CORE_LIMIT_0}");
            }
            let request = enroll::Request {
                dir: Path::new(&dir),
                serial,
                replace,
            };
            match enroll::run(
                &request,
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
                &mut |line| eprintln!("proxenos-factor enroll: {line}"),
                Instant::now,
                time::OffsetDateTime::now_utc(),
            ) {
                Ok(path) => {
                    println!("enrolled {}", path.display());
                    ExitCode::SUCCESS
                }
                Err(refused) => {
                    eprintln!("proxenos-factor enroll: {refused}; nothing written");
                    ExitCode::FAILURE
                }
            }
        }
        // As the Mac helper answers it (`failed usage`, exit 64 —
        // EX_USAGE): one line on stdout for a caller speaking the protocol,
        // the usage on stderr for a person (#644's delta review).
        (None, _) => {
            println!("failed usage");
            eprintln!("{USAGE}");
            ExitCode::from(64)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("proxenos-factor: the YubiKey PIV helper runs on Linux only");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    /// S1, A1: after `harden`, the core limit is 1 soft and hard — the value
    /// at which the kernel aborts a piped core before any handler runs; the
    /// hard limit too, so nothing later in the process can raise it back —
    /// and on Linux the coredump filter is 0. Both survive fork and exec, so
    /// the prompt program the helper runs inherits them. On Linux, for any
    /// user but root, this also pins the order: a filter write after
    /// non-dumpable fails, and `harden` with it. nextest runs each test in its
    /// own process, so the state set here is this test's alone.
    #[cfg(unix)]
    #[test]
    fn harden_sets_a_one_byte_core_limit_and_clears_the_dump_filter() {
        use rustix::process::{Resource, getrlimit};

        assert_eq!(harden().expect("harden"), CoreLimit::One);
        let limit = getrlimit(Resource::Core);
        assert_eq!((limit.current, limit.maximum), (Some(1), Some(1)));
        #[cfg(target_os = "linux")]
        assert_eq!(
            std::fs::read_to_string("/proc/self/coredump_filter").expect("coredump_filter"),
            "00000000\n"
        );
    }

    /// A1: a failed `coredump_filter` write refuses — `harden` returns `Err`,
    /// never `Ok` with the filter unset — and the error names the step and
    /// its file, as enroll's refusal line prints it (#675's round 1). The
    /// second call's write comes after the first call left the process
    /// non-dumpable, when its `/proc` files belong to root, so for any other
    /// user that write fails. Root writes them anyway, so under euid 0 there
    /// is no failure to drive and the test says so.
    #[cfg(target_os = "linux")]
    #[test]
    fn harden_refuses_when_the_coredump_filter_write_fails() {
        if rustix::process::geteuid().is_root() {
            println!("SKIP: euid 0 writes a non-dumpable task's /proc files; no failure to drive");
            return;
        }
        harden().expect("the first harden");
        let refused = harden().expect_err("the filter write after non-dumpable must refuse");
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(
            refused
                .to_string()
                .starts_with("write /proc/self/coredump_filter: "),
            "the refusal names its step: {refused}"
        );
    }

    /// Operator ruling C (2026-10-16): under an inherited hard core limit of
    /// 0 the {1,1} raise fails, the hard limit reads 0 (Linux: from
    /// `/proc/self/limits`, the read `harden` makes), and `harden` sets {0,0}
    /// instead of refusing, says so (enroll prints its line on it), and
    /// still clears the dump filter and makes the process non-dumpable
    /// (Linux) — the fallback skips neither. Lowering a limit always
    /// succeeds, so the test sets 0 itself; root may raise it again, so under
    /// euid 0 {1,1} succeeds, there is no fallback to drive, and the test
    /// says so. nextest runs each test in its own process. CI's
    /// factor-helper job runs the real binary under `prlimit --core=0:0`, and
    /// under a filter that fails every set, which refuses.
    #[cfg(unix)]
    #[test]
    fn harden_under_a_hard_core_limit_of_0_sets_0_and_still_clears_the_dump_filter() {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

        if rustix::process::geteuid().is_root() {
            println!("SKIP: euid 0 may raise its hard core limit; no fallback to drive");
            return;
        }
        setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )
        .expect("lowering the core limit to 0");
        assert_eq!(
            harden().expect("a hard core limit of 0 goes on at 0"),
            CoreLimit::Zero
        );
        let limit = getrlimit(Resource::Core);
        assert_eq!((limit.current, limit.maximum), (Some(0), Some(0)));
        #[cfg(target_os = "linux")]
        {
            assert_eq!(
                std::fs::read_to_string("/proc/self/coredump_filter").expect("coredump_filter"),
                "00000000\n"
            );
            assert_eq!(
                rustix::process::dumpable_behavior().expect("PR_GET_DUMPABLE"),
                rustix::process::DumpableBehavior::NotDumpable
            );
        }
    }

    /// #675's narrowed review: step 1 falls back to {0,0} only for an EPERM
    /// where the hard limit reads 0 (operator ruling 2026-10-16: min(1, the
    /// inherited hard limit)). A hard limit that reads nonzero (a filter's
    /// or an LSM's EPERM) or cannot be read refuses, and another errno
    /// refuses without the limit read.
    #[cfg(unix)]
    #[test]
    fn the_core_limit_falls_back_to_0_only_where_the_hard_limit_reads_0() {
        use rustix::io::Errno;

        for (reads_0, falls_back) in [(Some(true), true), (Some(false), false), (None, false)] {
            assert_eq!(
                core_limit_falls_back_to_0(Errno::PERM, || reads_0),
                falls_back,
                "EPERM, the hard limit reading 0: {reads_0:?}"
            );
        }
        for other in [Errno::INVAL, Errno::FAULT, Errno::SRCH] {
            assert!(
                !core_limit_falls_back_to_0(other, || {
                    panic!("the hard limit read for {other:?}, not EPERM")
                }),
                "{other:?}"
            );
        }
    }

    /// The hard column of `/proc/<pid>/limits` as the kernel prints it
    /// (`proc_pid_limits`: the name padded to 25 columns, soft and hard to
    /// 20): 0 only when the HARD column is "0", so a soft 0 under a nonzero
    /// hard limit is not, and no answer when the read failed or the text
    /// does not say.
    #[test]
    fn the_hard_core_limit_is_read_from_its_own_column() {
        let header =
            "Limit                     Soft Limit           Hard Limit           Units     \n";
        let limits = |soft: &str, hard: &str| {
            format!(
                "{header}Max cpu time              unlimited            unlimited            \
                 seconds   \nMax core file size        {soft:<20} {hard:<20} bytes     \n"
            )
        };
        let read = |text: &str| hard_core_limit_is_0(Ok(text.to_owned()));
        assert_eq!(read(&limits("0", "0")), Some(true));
        assert_eq!(read(&limits("0", "unlimited")), Some(false));
        assert_eq!(read(&limits("0", "1")), Some(false));
        assert_eq!(read(&limits("unlimited", "unlimited")), Some(false));
        assert_eq!(read(header), None);
        assert_eq!(read(""), None);
        assert_eq!(read("Max core file size        0\n"), None);
        for unreadable in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
        ] {
            assert_eq!(hard_core_limit_is_0(Err(unreadable.into())), None);
        }
    }

    /// enroll's hard-0 line is its own operator-approved text, byte for byte
    /// (operator ruling 2026-10-16, after #675's narrowed review): it speaks
    /// for enroll's own limit. proxd's warning is a different text, pinned in
    /// `proxenos-daemon/src/approval.rs`.
    #[test]
    fn the_enroll_hard_core_limit_0_line_is_the_approved_text() {
        assert_eq!(
            ENROLL_HARD_CORE_LIMIT_0,
            "approval: the hard core-file limit is 0 for this enroll, so a crash in its PIN \
             prompt can leave PIN digits in a crash report (e.g. Apport). Set the hard core \
             limit to 1 for this user (still no core files); proxd warns separately if its own \
             limit is 0."
        );
    }

    /// S1, Linux: after `harden`, the process is not dumpable — the kernel
    /// makes no core even for a piped `core_pattern`.
    #[cfg(target_os = "linux")]
    #[test]
    fn harden_makes_the_process_not_dumpable() {
        use rustix::process::{DumpableBehavior, dumpable_behavior};

        harden().expect("harden");
        assert_eq!(
            dumpable_behavior().expect("PR_GET_DUMPABLE"),
            DumpableBehavior::NotDumpable
        );
    }

    /// S1's ORDER: `harden` runs before anything else the Linux entry point
    /// does — before the command line is read, before the parent watch, the
    /// factor file, the smart-card service or a prompt. No runner can observe
    /// a process's dumpable flag or core limit before it exits, and this
    /// `main` runs on Linux only, so the order is pinned on the source, which
    /// every lane reads.
    #[test]
    fn harden_is_the_first_thing_the_linux_entry_point_does() {
        // A Windows checkout may carry `\r\n`; the splits are on `\n`.
        let source = include_str!("main.rs").replace("\r\n", "\n");
        let body = source
            .split_once("#[cfg(target_os = \"linux\")]\nfn main() -> ExitCode {")
            .expect("the Linux entry point")
            .1;
        let body = body.split_once("\n}\n").expect("its end").0;
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("the Linux main calls {needle}"))
        };
        let harden = at("let hardened = harden();");
        for later in [
            "parse_args(",
            "parent_watch::die_with_proxd()",
            "sign::run(",
            "enroll::run(",
        ] {
            assert!(harden < at(later), "harden() must precede {later}");
        }
        // Before it, only `use` lines and the usage text's constant.
        let before: Vec<&str> = body[..harden]
            .lines()
            .map(str::trim)
            .filter(|l| {
                !(l.is_empty()
                    || l.starts_with("use ")
                    || l.starts_with("const USAGE")
                    || l.starts_with("\"usage: "))
            })
            .collect();
        assert!(before.is_empty(), "before harden(): {before:?}");

        // A failed harden is reported only to a live proxd: proxd gone means
        // exit 1 with nothing on stdout, as on the hardened path (#665's
        // round 1). The parent check precedes the sign path's stdout writes.
        let parent_check = at("parent_watch::die_with_proxd()");
        for later in ["protocol::say(", "HelperUnavailable"] {
            assert!(
                parent_check < at(later),
                "the parent check must precede {later}"
            );
        }
    }

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_command_line_parses_and_paths_need_not_be_utf8() {
        assert_eq!(
            parse_args(args(&["sign", "/s/approval/factors/f.json"])),
            Some(Command::Sign("/s/approval/factors/f.json".into()))
        );
        assert_eq!(
            parse_args(args(&["enroll", "/d", "--replace", "--serial", "39070350"])),
            Some(Command::Enroll {
                dir: "/d".into(),
                serial: 39_070_350,
                replace: true
            })
        );
        for bad in [
            &["sign"][..],
            &["sign", "a", "b"],
            &["enroll", "/d", "--serial", "x"],
            &["enroll", "/d"],
            &["verify", "a"],
        ] {
            assert_eq!(parse_args(args(bad)), None, "{bad:?}");
        }

        // A state dir that is not UTF-8 (#647's review, F3).
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let path = OsString::from_vec(b"/s\xff/approval/factors/f.json".to_vec());
            assert_eq!(
                parse_args(vec!["sign".into(), path.clone()]),
                Some(Command::Sign(path.clone()))
            );
            let Some(Command::Enroll { dir, .. }) = parse_args(vec![
                "enroll".into(),
                path.clone(),
                "--serial".into(),
                "1".into(),
            ]) else {
                panic!("enroll with a non-UTF-8 dir");
            };
            assert_eq!(dir, path);
        }
    }
}
