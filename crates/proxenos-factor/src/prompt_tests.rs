// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-11: discovery order, askpass, and pinentry over Assuan — with fake
//! prompt programs (shell scripts) that record what they were given.

use std::path::Path;
use std::time::Duration;

use super::*;
use crate::rig::script;

const SHEET: &str = "sign in to seat ab12…cd as \"git\" for sandbox \"demo\" — one signature; this ask uses one use of allowance \"a1\"";

fn display() -> Display {
    Display {
        step: 1,
        vars: vec![
            ("WAYLAND_DISPLAY", "wayland-0".to_owned()),
            ("XDG_RUNTIME_DIR", "/run/user/1000".to_owned()),
        ],
    }
}

fn entered(entry: PinEntry) -> Option<Vec<u8>> {
    match entry {
        PinEntry::Entered(pin) => Some(pin.to_vec()),
        _ => None,
    }
}

fn kind(entry: &PinEntry) -> &'static str {
    match entry {
        PinEntry::Entered(_) => "entered",
        PinEntry::Cancelled => "cancelled",
        PinEntry::NoAnswer => "no answer",
    }
}

#[test]
fn discovery_takes_the_first_executable_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let not_executable = d.join("ssh-askpass");
    std::fs::write(&not_executable, "").unwrap();
    std::fs::create_dir(d.join("a-directory")).unwrap();
    let ksshaskpass = script(d, "ksshaskpass", "exit 0");
    let pinentry = script(d, "pinentry-qt", "exit 0");
    let link = d.join("linked-askpass");
    std::os::unix::fs::symlink(&ksshaskpass, &link).unwrap();

    let order = [
        d.join("absent"),
        not_executable,
        d.join("a-directory"),
        ksshaskpass.clone(),
        pinentry.clone(),
    ];
    let found = resolve(&order).unwrap();
    assert_eq!(found.path, ksshaskpass);
    assert!(!found.pinentry);
    let found = resolve(std::slice::from_ref(&pinentry)).unwrap();
    assert!(found.pinentry);
    assert_eq!(
        resolve(std::slice::from_ref(&link)).unwrap().path,
        link,
        "a link to an askpass resolves"
    );
    assert_eq!(resolve::<PathBuf>(&[]), None);
    assert_eq!(resolve(&[d.join("absent")]), None);
}

#[test]
fn the_shipped_order_puts_every_askpass_before_pinentry() {
    let first_pinentry = PROMPT_PATHS
        .iter()
        .position(|p| p.contains("pinentry"))
        .unwrap();
    assert!(
        PROMPT_PATHS[..first_pinentry]
            .iter()
            .all(|p| p.contains("askpass"))
    );
    assert!(
        PROMPT_PATHS[first_pinentry..]
            .iter()
            .all(|p| p.contains("pinentry"))
    );
    assert!(PROMPT_PATHS.iter().all(|p| p.starts_with('/')));
}

#[test]
fn askpass_gets_the_sheet_line_and_only_the_resolved_names() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let program = script(
        d,
        "ssh-askpass",
        &format!(
            "printf '%s' \"$1\" > {d}/argv; env > {d}/env; printf '271828\\n'",
            d = d.display()
        ),
    );
    let prompt = resolve(&[program]).unwrap();
    assert_eq!(
        entered(prompt.ask(&display(), SHEET)).as_deref(),
        Some(&b"271828"[..])
    );
    assert_eq!(
        std::fs::read_to_string(d.join("argv")).unwrap(),
        format!("{SHEET} — YubiKey PIN:")
    );
    let env = std::fs::read_to_string(d.join("env")).unwrap();
    assert!(env.contains("WAYLAND_DISPLAY=wayland-0"), "{env}");
    // Nothing of the helper's own environment but PATH, LC_ALL, HOME.
    for line in env.lines() {
        let name = line.split('=').next().unwrap();
        assert!(
            [
                "WAYLAND_DISPLAY",
                "XDG_RUNTIME_DIR",
                "PATH",
                "LC_ALL",
                "HOME",
                "PWD",
                "SHLVL",
                "_"
            ]
            .contains(&name),
            "{line}"
        );
    }
}

#[test]
fn askpass_cancel_empty_and_over_long_answers() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let table = [
        ("cancel", "exit 1", "cancelled"),
        ("empty", "printf '\\n'", "no answer"),
        ("nothing", "exit 0", "no answer"),
        (
            "over long",
            "head -c 300 /dev/zero | tr '\\0' '1'",
            "no answer",
        ),
        ("killed", "kill -9 $$", "no answer"),
    ];
    for (name, body, expected) in table {
        let prompt = resolve(&[script(
            d,
            &format!("askpass-{}", name.replace(' ', "-")),
            body,
        )])
        .unwrap();
        assert_eq!(kind(&prompt.ask(&display(), SHEET)), expected, "{name}");
    }
}

/// A fake pinentry speaking Assuan: greets, logs every line it reads to
/// `log`, answers each per `$MODE` (baked in), and records that it started.
fn pinentry(dir: &Path, mode: &str) -> PathBuf {
    script(
        dir,
        &format!("pinentry-{mode}"),
        &format!(
            r##"d={d}
: > "$d/started-{mode}"
echo "OK Pleased to meet you"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$d/log-{mode}"
  case "$line" in
    GETPIN)
      case {mode} in
        good) echo "S PROGRESS"; echo "# a comment"; echo "D 27%251828"; echo "OK" ;;
        cancel) echo "ERR 83886179 Operation cancelled <Pinentry>" ;;
        nopin) echo "OK" ;;
        twod) echo "D 1"; echo "D 2"; echo "OK" ;;
        timeout) echo "ERR 83886142 Timeout <Pinentry>" ;;
        eof) exit 0 ;;
        never) echo "D 123456"; echo "OK" ;;
        longest) printf 'S %0999d\n' 0; echo "D 123456"; echo "OK" ;;
        overlong) printf 'S %01000d\n' 0; echo "D 123456"; echo "OK" ;;
        flood) i=0; while [ $i -lt 20 ]; do printf '# %0998d\n' 0; i=$((i+1)); done; echo "D 123456"; echo "OK" ;;
      esac ;;
    SETDESC*) case {mode} in refuse) echo "ERR 536871187 Line passed to IPC too long" ;; *) echo OK ;; esac ;;
    BYE) echo "OK closing connection"
         case {mode} in
           good) sleep 0.03; : > "$d/bye-clean-{mode}" ;;
           never) kill -STOP $$; : > "$d/bye-clean-{mode}" ;;
         esac
         exit 0 ;;
    *) echo OK ;;
  esac
done"##,
            d = dir.display()
        ),
    )
}

#[test]
fn pinentry_is_driven_over_assuan_and_only_a_d_line_is_a_pin() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let table: [(&str, &str); 10] = [
        ("good", "entered"),
        // pinentry's line limit, to the byte: a line of exactly
        // ASSUAN_MAX_LINE is read, one byte more ends the exchange...
        ("longest", "entered"),
        ("overlong", "no answer"),
        // ...and so does more output than MAX_ASSUAN_BYTES in all.
        ("flood", "no answer"),
        ("cancel", "cancelled"),
        // G10's hazard: pinentry refused the line and would exit 0 with
        // no PIN — no answer, never an entry.
        ("refuse", "no answer"),
        ("nopin", "no answer"),
        ("twod", "no answer"),
        ("timeout", "no answer"),
        ("eof", "no answer"),
    ];
    for (mode, expected) in table {
        let mut prompt = resolve(&[pinentry(d, mode)]).unwrap();
        // The shipped grace stays above the slowest pinentry run measured
        // (42 ms, at FINISH_GRACE).
        assert!(prompt.finish_grace > Duration::from_millis(42));
        // Far more than that here: this pins that a clean exit is waited
        // for, not how fast this machine runs one.
        prompt.finish_grace = Duration::from_secs(10);
        let entry = prompt.ask(&display(), SHEET);
        assert_eq!(kind(&entry), expected, "{mode}");
        if mode == "good" {
            assert_eq!(
                entered(entry).as_deref(),
                Some(&b"27%1828"[..]),
                "percent-decoded"
            );
            let log = std::fs::read_to_string(d.join("log-good")).unwrap();
            assert!(
                log.contains(&format!("SETDESC {SHEET}\n")),
                "the whole sheet: {log}"
            );
            assert!(log.contains("SETPROMPT YubiKey PIN:\n"), "{log}");
            assert!(log.ends_with("GETPIN\nBYE\n"), "{log}");
            // A pinentry exiting cleanly after BYE (here in 30 ms) is
            // waited for, never killed mid-exit (#647's review, F9).
            assert!(
                d.join("bye-clean-good").exists(),
                "killed before its clean exit"
            );
        }
        if mode == "refuse" {
            let log = std::fs::read_to_string(d.join("log-refuse")).unwrap();
            assert!(
                !log.contains("GETPIN"),
                "no GETPIN after a refused description"
            );
        }
    }
}

/// A pinentry that never exits (it stops itself at `BYE`) is killed once the
/// grace is over, and its PIN still counts. Without the kill, the reap never
/// returns and this test hangs. A marker says that it went on by itself.
#[test]
fn a_pinentry_that_never_exits_is_killed_after_the_grace() {
    let dir = tempfile::tempdir().unwrap();
    let mut prompt = resolve(&[pinentry(dir.path(), "never")]).unwrap();
    prompt.finish_grace = Duration::from_millis(50);
    let entry = prompt.ask(&display(), SHEET);
    assert_eq!(entered(entry).as_deref(), Some(&b"123456"[..]));
    assert!(
        !dir.path().join("bye-clean-never").exists(),
        "it exited by itself: no kill was needed"
    );
}

/// The fit, at the measured limit: `SETDESC ` + 993 bytes is the longest
/// line; one byte more is refused before any pinentry starts — never cut.
#[test]
fn a_sheet_over_the_assuan_line_is_refused_before_pinentry_starts() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let prompt = resolve(&[pinentry(d, "good")]).unwrap();
    let fits = "a".repeat(ASSUAN_MAX_LINE - "SETDESC ".len());
    assert_eq!(kind(&prompt.ask(&display(), &fits)), "entered");
    std::fs::remove_file(d.join("started-good")).unwrap();
    let over = "a".repeat(ASSUAN_MAX_LINE - "SETDESC ".len() + 1);
    assert_eq!(kind(&prompt.ask(&display(), &over)), "no answer");
    assert!(!d.join("started-good").exists(), "pinentry never started");
    // Escaping counts: a `%` costs three bytes on the line.
    let escaped = "%".repeat((ASSUAN_MAX_LINE - "SETDESC ".len()) / 3 + 1);
    assert_eq!(kind(&prompt.ask(&display(), &escaped)), "no answer");
}

#[test]
fn escaping_and_unescaping_are_assuans() {
    assert_eq!(escape("50% done\r\nok"), "50%25 done%0D%0Aok");
    assert_eq!(unescape(b"a%25b%0Ac").unwrap().as_slice(), b"a%b\nc");
    assert!(unescape(b"%2").is_none());
    assert!(unescape(b"%zz").is_none());
}
