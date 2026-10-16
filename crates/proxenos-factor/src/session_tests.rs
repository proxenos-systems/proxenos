// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-13: every arm the PRD lists, against a fake `loginctl`, a fake
//! `systemctl --user` and real (fake) display sockets — the shapes G10 read
//! on odin (`M7.0-g10-session-odin.txt`).

use std::os::unix::net::UnixListener;
use std::path::Path;

use super::*;
use crate::rig::script;

/// This process's uid: the rig's sockets are its, and S4's check compares
/// an X server's `SO_PEERCRED` uid with the probe's.
fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// One logind session as `loginctl show-session -p …` prints it.
struct S {
    id: &'static str,
    uid: u32,
    kind: &'static str,
    remote: &'static str,
    state: &'static str,
    seat: &'static str,
    locked: &'static str,
    display: &'static str,
}

/// odin's desktop: Plasma on Wayland, seat0, the uid's (G10 state 1).
fn desktop() -> S {
    S {
        id: "3",
        uid: uid(),
        kind: "wayland",
        remote: "no",
        state: "active",
        seat: "seat0",
        locked: "no",
        display: "",
    }
}

/// An SSH login of the same uid: seatless, `tty` — never counts.
fn ssh() -> S {
    S {
        id: "7",
        uid: uid(),
        kind: "tty",
        remote: "yes",
        state: "active",
        seat: "",
        locked: "no",
        display: "",
    }
}

struct Rig {
    dir: tempfile::TempDir,
    probe: Probe,
    // Kept alive: a dropped listener leaves a socket that refuses.
    listeners: Vec<UnixListener>,
}

impl Rig {
    fn new(sessions: &[S]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("p713")
            .tempdir_in("/tmp")
            .unwrap();
        let root = dir.path();
        for d in ["run", "x11", "sessions"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        let mut list = String::new();
        for s in sessions {
            list.push_str(&format!(
                "{} {} user {} - user tty1 no -\n",
                s.id, s.uid, s.seat
            ));
            std::fs::write(
                root.join("sessions").join(s.id),
                format!(
                    "Type={}\nRemote={}\nState={}\nSeat={}\nLockedHint={}\nDisplay={}\n",
                    s.kind, s.remote, s.state, s.seat, s.locked, s.display
                ),
            )
            .unwrap();
        }
        std::fs::write(root.join("list"), list).unwrap();
        let loginctl = script(
            root,
            "loginctl",
            &format!(
                "case \"$1\" in list-sessions) cat {r}/list ;; \
                 show-session) echo >> {r}/show-calls; shift; first=1; \
                   [ -f {r}/lead ] && echo; \
                   for a in \"$@\"; do [ \"$a\" = -p ] && break; \
                     [ -f {r}/sessions/\"$a\" ] || exit 1; \
                     [ $first = 1 ] || echo; first=0; \
                     echo \"Id=$a\"; cat {r}/sessions/\"$a\"; done; \
                   [ -f {r}/trail ] && echo; exit 0 ;; \
                 *) exit 1 ;; esac",
                r = root.display()
            ),
        );
        let systemctl = script(
            root,
            "systemctl",
            &format!("[ -f {r}/env ] || exit 1; cat {r}/env", r = root.display()),
        );
        let probe = Probe {
            uid: uid(),
            loginctl,
            systemctl,
            runtime_dir: root.join("run"),
            x11_socket_dir: root.join("x11"),
        };
        Self {
            dir,
            probe,
            listeners: Vec::new(),
        }
    }

    /// The user manager's environment (step 1).
    fn env(&self, text: &str) {
        std::fs::write(self.dir.path().join("env"), text).unwrap();
    }

    fn live(&mut self, path: &Path) {
        self.listeners.push(UnixListener::bind(path).unwrap());
    }

    fn dead(&self, path: &Path) {
        drop(UnixListener::bind(path).unwrap());
    }

    fn run_dir(&self, name: &str) -> PathBuf {
        self.probe.runtime_dir.join(name)
    }

    fn x11(&self, n: u32) -> PathBuf {
        self.probe.x11_socket_dir.join(format!("X{n}"))
    }

    fn check(&self) -> Result<Display, Failure> {
        check(&self.probe)
    }
}

fn wayland_env(rig: &Rig, socket: &str) -> String {
    format!(
        "DISPLAY=:0\nWAYLAND_DISPLAY={socket}\nXDG_RUNTIME_DIR={}\nDBUS_SESSION_BUS_ADDRESS=unix:path={}/bus\nHOME=/home/u\n",
        rig.probe.runtime_dir.display(),
        rig.probe.runtime_dir.display()
    )
}

#[test]
fn the_logged_in_desktop_is_ready_at_step_one_with_or_without_an_ssh_session() {
    for sessions in [vec![desktop()], vec![desktop(), ssh()]] {
        let mut rig = Rig::new(&sessions);
        rig.live(&rig.run_dir("wayland-0"));
        rig.live(&rig.x11(0));
        rig.env(&wayland_env(&rig, "wayland-0"));
        let display = rig.check().unwrap();
        assert_eq!(display.step, 1);
        assert_eq!(display.get("WAYLAND_DISPLAY"), Some("wayland-0"));
        // This uid's Xwayland behind `:0` (S4: read through SO_PEERCRED,
        // Linux only — elsewhere no DISPLAY is passed under wayland).
        assert_eq!(
            display.get("DISPLAY"),
            cfg!(target_os = "linux").then_some(":0")
        );
        assert!(
            display
                .get("DBUS_SESSION_BUS_ADDRESS")
                .unwrap()
                .ends_with("/run/bus")
        );
        // Only the prompt's names: the manager's HOME is not passed on.
        assert_eq!(display.get("HOME"), None);
        // Every session read in ONE show-session call (#647's review, F8).
        let calls = std::fs::read_to_string(rig.dir.path().join("show-calls")).unwrap();
        // A blank line before and after the blocks changes nothing: they
        // are keyed by `Id=`, never counted (#647's delta review, D8).
        for flag in ["lead", "trail"] {
            std::fs::write(rig.dir.path().join(flag), "").unwrap();
        }
        assert_eq!(rig.check().unwrap().step, 1);
        assert_eq!(
            calls.lines().count(),
            1,
            "{sessions_len} sessions",
            sessions_len = sessions.len()
        );
    }
}

/// G10 states 3 and 4: logged out (the manager dropped the names), and the
/// lingering service before any login — with and without SSH.
#[test]
fn no_graphical_session_is_pin_required_even_with_an_ssh_session() {
    for sessions in [vec![], vec![ssh()]] {
        let mut rig = Rig::new(&sessions);
        // A live socket left over must not matter: there is no session.
        rig.live(&rig.run_dir("wayland-0"));
        rig.env(&wayland_env(&rig, "wayland-0"));
        assert_eq!(rig.check(), Err(Failure::PinRequired));
    }
}

/// G10 state 2.
#[test]
fn a_locked_session_is_session_locked_even_with_an_ssh_session() {
    for with_ssh in [false, true] {
        let mut locked = desktop();
        locked.locked = "yes";
        let mut sessions = vec![locked];
        if with_ssh {
            sessions.push(ssh());
        }
        let mut rig = Rig::new(&sessions);
        rig.live(&rig.run_dir("wayland-0"));
        rig.env(&wayland_env(&rig, "wayland-0"));
        assert_eq!(rig.check(), Err(Failure::SessionLocked));
    }
}

/// The switch-user case: a second seat-bound graphical session of the uid,
/// `online`, refuses even though the `active` one is fine.
#[test]
fn a_second_online_graphical_session_is_pin_required() {
    let mut other = desktop();
    other.id = "5";
    other.state = "online";
    let mut rig = Rig::new(&[desktop(), other]);
    rig.live(&rig.run_dir("wayland-0"));
    rig.env(&wayland_env(&rig, "wayland-0"));
    assert_eq!(rig.check(), Err(Failure::PinRequired));

    // G10's nearest producible state: the desktop online, a tty active.
    let mut online = desktop();
    online.state = "online";
    let mut tty = desktop();
    tty.id = "9";
    tty.kind = "tty";
    let rig = Rig::new(&[online, tty]);
    assert_eq!(rig.check(), Err(Failure::PinRequired));
}

#[test]
fn closing_remote_seatless_and_other_users_sessions_do_not_count() {
    let mut closing = desktop();
    closing.id = "2";
    closing.state = "closing";
    let mut remote = desktop();
    remote.id = "4";
    remote.remote = "yes";
    let mut seatless = desktop();
    seatless.id = "6";
    seatless.seat = "";
    let mut other_user = desktop();
    other_user.id = "8";
    other_user.uid = uid() + 1;
    let mut rig = Rig::new(&[closing, desktop(), remote, seatless, other_user]);
    rig.live(&rig.run_dir("wayland-0"));
    rig.env(&wayland_env(&rig, "wayland-0"));
    assert_eq!(rig.check().unwrap().step, 1);
}

/// G10 state 5: the manager's names were cleared under a live session —
/// step 2 finds the one live `wayland-*`; and a DEAD step-1 socket falls
/// through to step 2, never refuses.
#[test]
fn step_two_finds_the_one_live_wayland_socket() {
    for step_one in ["", "dead"] {
        let mut rig = Rig::new(&[desktop()]);
        rig.live(&rig.run_dir("wayland-0"));
        std::fs::write(rig.run_dir("wayland-0.lock"), "").unwrap();
        if step_one == "dead" {
            rig.dead(&rig.run_dir("wayland-1"));
            rig.env(&wayland_env(&rig, "wayland-1"));
        }
        let display = rig.check().unwrap();
        assert_eq!(display.step, 2, "{step_one}");
        assert_eq!(display.get("WAYLAND_DISPLAY"), Some("wayland-0"));
        assert_eq!(display.get("DISPLAY"), None);
        assert_eq!(
            display.get("DBUS_SESSION_BUS_ADDRESS"),
            Some(format!("unix:path={}/bus", rig.probe.runtime_dir.display()).as_str())
        );
    }
}

#[test]
fn two_live_wayland_sockets_at_either_step_is_pin_required() {
    let mut rig = Rig::new(&[desktop()]);
    rig.live(&rig.run_dir("wayland-0"));
    rig.live(&rig.run_dir("wayland-1"));
    assert_eq!(rig.check(), Err(Failure::PinRequired));
    // Step 1 naming one of them is the same ambiguity (gortyn/7 secreview
    // S3): a headless compositor that imported its name into the manager
    // beside the seat's own must not get the prompt.
    for named in ["wayland-0", "wayland-1"] {
        rig.env(&wayland_env(&rig, named));
        assert_eq!(rig.check(), Err(Failure::PinRequired), "{named}");
    }
}

/// S3: step 1's `WAYLAND_DISPLAY` is a bare `wayland-N` under the probe's
/// runtime dir — the manager's absolute path and its `XDG_RUNTIME_DIR`
/// redirect nothing.
#[test]
fn step_one_takes_only_a_bare_wayland_name_under_the_runtime_dir() {
    // A live compositor outside the runtime dir, named by absolute path or
    // reached through the manager's own XDG_RUNTIME_DIR: no step takes it.
    let mut rig = Rig::new(&[desktop()]);
    let elsewhere = rig.dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    rig.live(&elsewhere.join("wayland-0"));
    for env in [
        format!(
            "WAYLAND_DISPLAY={}\n",
            elsewhere.join("wayland-0").display()
        ),
        format!(
            "WAYLAND_DISPLAY=wayland-0\nXDG_RUNTIME_DIR={}\n",
            elsewhere.display()
        ),
    ] {
        rig.env(&env);
        assert_eq!(rig.check(), Err(Failure::PinRequired), "{env}");
    }

    // The seat's own live `wayland-0` beside it: step 1 takes it, and the
    // prompt's XDG_RUNTIME_DIR is the dir it was checked in, not the
    // manager's.
    rig.live(&rig.run_dir("wayland-0"));
    let display = rig.check().unwrap();
    assert_eq!(display.step, 1);
    assert_eq!(display.get("WAYLAND_DISPLAY"), Some("wayland-0"));
    assert_eq!(
        display.get("XDG_RUNTIME_DIR"),
        Some(rig.probe.runtime_dir.to_str().unwrap())
    );

    // A path, even to that same socket, or a name not `wayland-N`: step 1
    // passes it over and step 2 resolves the one live socket by its name.
    for named in [
        rig.run_dir("wayland-0").display().to_string(),
        "./wayland-0".to_owned(),
        "wayland-".to_owned(),
    ] {
        rig.env(&format!("WAYLAND_DISPLAY={named}\n"));
        let display = rig.check().unwrap();
        assert_eq!(display.step, 2, "{named}");
        assert_eq!(display.get("WAYLAND_DISPLAY"), Some("wayland-0"), "{named}");
    }
}

/// S4: under a wayland session the manager's `DISPLAY` (and `XAUTHORITY`
/// with it) reaches the prompt only with this uid's X server behind it,
/// asked where libxcb connects — the abstract name first, then the path.
#[test]
fn under_wayland_display_passes_only_to_this_uids_x_server() {
    let env = |rig: &Rig, display: &str| {
        format!(
            "{}XAUTHORITY=/home/u/.Xauthority\n",
            wayland_env(rig, "wayland-0").replace("DISPLAY=:0\n", &format!("DISPLAY={display}\n"))
        )
    };
    let dropped = |display: &Display, why: &str| {
        assert_eq!(display.step, 1, "{why}");
        assert_eq!(display.get("WAYLAND_DISPLAY"), Some("wayland-0"), "{why}");
        assert_eq!(display.get("DISPLAY"), None, "{why}");
        assert_eq!(display.get("XAUTHORITY"), None, "{why}");
    };

    // No X server behind the number (a stale import), or a TCP / host form
    // with no peer to ask: the wayland display still wins, without them.
    let mut rig = Rig::new(&[desktop()]);
    rig.live(&rig.run_dir("wayland-0"));
    for display in [":0", "localhost:0", "otherhost:0.0", "unix:0"] {
        rig.env(&env(&rig, display));
        dropped(&rig.check().unwrap(), display);
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::linux::net::SocketAddrExt as _;
        use std::os::unix::ffi::OsStrExt as _;
        use std::os::unix::net::SocketAddr;

        let bind_abstract = |rig: &mut Rig, n: u32| {
            let name = rig.x11(n);
            let addr = SocketAddr::from_abstract_name(name.as_os_str().as_bytes()).unwrap();
            rig.listeners.push(UnixListener::bind_addr(&addr).unwrap());
        };
        let passed = |display: &Display, why: &str| {
            assert_eq!(display.step, 1, "{why}");
            assert_eq!(display.get("DISPLAY"), Some(":0"), "{why}");
            assert_eq!(
                display.get("XAUTHORITY"),
                Some("/home/u/.Xauthority"),
                "{why}"
            );
        };

        // This uid's server on the path socket only (the abstract name is
        // absent: libxcb falls back), then on the abstract name only.
        let mut rig = Rig::new(&[desktop()]);
        rig.live(&rig.run_dir("wayland-0"));
        rig.live(&rig.x11(0));
        rig.env(&env(&rig, ":0"));
        passed(&rig.check().unwrap(), "path");
        let mut rig = Rig::new(&[desktop()]);
        rig.live(&rig.run_dir("wayland-0"));
        bind_abstract(&mut rig, 0);
        rig.env(&env(&rig, ":0"));
        passed(&rig.check().unwrap(), "abstract");

        // Another uid's server: the probe asks for uid+1's session, and
        // every socket here is this process's — on the path, on the
        // abstract name, on both.
        let mut theirs = desktop();
        theirs.uid = uid() + 1;
        for (path, abstract_name) in [(true, false), (false, true), (true, true)] {
            let mut rig = Rig::new(std::slice::from_ref(&theirs));
            rig.probe.uid = uid() + 1;
            rig.live(&rig.run_dir("wayland-0"));
            if path {
                rig.live(&rig.x11(0));
            }
            if abstract_name {
                bind_abstract(&mut rig, 0);
            }
            rig.env(&env(&rig, ":0"));
            dropped(
                &rig.check().unwrap(),
                &format!("path {path} abstract {abstract_name}"),
            );

            // And with no WAYLAND_DISPLAY in the manager, the X display
            // would win step 1 alone: passed over, step 2 takes wayland-0.
            rig.env("DISPLAY=:0\n");
            let display = rig.check().unwrap();
            assert_eq!((display.step, display.get("DISPLAY")), (2, None));
        }
    }
}

#[test]
fn no_live_display_anywhere_is_pin_required() {
    let rig = Rig::new(&[desktop()]);
    rig.dead(&rig.run_dir("wayland-0"));
    rig.env(&wayland_env(&rig, "wayland-0"));
    assert_eq!(rig.check(), Err(Failure::PinRequired));
}

#[test]
fn an_x11_session_resolves_its_display_at_each_step_and_never_a_wayland_socket() {
    let mut x11 = desktop();
    x11.kind = "x11";
    x11.display = ":1";

    // Step 1: the manager's DISPLAY (":1.0" names socket X1), XAUTHORITY too
    // — but never its XDG_RUNTIME_DIR, for an x11 session as for a wayland
    // one (S3): the prompt's is the probe's runtime dir.
    let mut rig = Rig::new(&[x11]);
    rig.live(&rig.x11(1));
    rig.env(&format!(
        "DISPLAY=:1.0\nXAUTHORITY=/home/u/.Xauthority\nXDG_RUNTIME_DIR={}\n",
        rig.dir.path().join("elsewhere").display()
    ));
    let display = rig.check().unwrap();
    assert_eq!((display.step, display.get("DISPLAY")), (1, Some(":1.0")));
    assert_eq!(display.get("XAUTHORITY"), Some("/home/u/.Xauthority"));
    assert_eq!(
        display.get("XDG_RUNTIME_DIR"),
        Some(rig.probe.runtime_dir.to_str().unwrap())
    );

    // Step 2: the session's own Display.
    let mut x11 = desktop();
    x11.kind = "x11";
    x11.display = ":1";
    let mut rig = Rig::new(&[x11]);
    rig.live(&rig.x11(1));
    let display = rig.check().unwrap();
    assert_eq!((display.step, display.get("DISPLAY")), (2, Some(":1")));

    // Step 1 too (#647's review, F6): the manager still carries a live
    // WAYLAND_DISPLAY (a nested compositor's) — the x11 session takes its X
    // display, and the wayland name is not passed on.
    let mut x11 = desktop();
    x11.kind = "x11";
    x11.display = ":1";
    let mut rig = Rig::new(&[x11]);
    rig.live(&rig.x11(1));
    rig.live(&rig.run_dir("wayland-1"));
    rig.env("DISPLAY=:1\nWAYLAND_DISPLAY=wayland-1\n");
    let display = rig.check().unwrap();
    assert_eq!((display.step, display.get("DISPLAY")), (1, Some(":1")));
    assert_eq!(display.get("WAYLAND_DISPLAY"), None);

    // Step 1's DISPLAY must be the session's own (#647's delta review,
    // D7): the manager imported a live `:0` (a stale import, a nested
    // Xephyr) for a session on `:1` — step 1 is passed over, step 2 takes
    // `:1`.
    let mut x11 = desktop();
    x11.kind = "x11";
    x11.display = ":1";
    let mut rig = Rig::new(&[x11]);
    rig.live(&rig.x11(0));
    rig.live(&rig.x11(1));
    rig.env("DISPLAY=:0\n");
    let display = rig.check().unwrap();
    assert_eq!((display.step, display.get("DISPLAY")), (2, Some(":1")));

    // Its Display dead, a live wayland socket present: refused.
    let mut x11 = desktop();
    x11.kind = "x11";
    x11.display = ":1";
    let mut rig = Rig::new(&[x11]);
    rig.dead(&rig.x11(1));
    rig.live(&rig.run_dir("wayland-0"));
    assert_eq!(rig.check(), Err(Failure::PinRequired));
}

#[test]
fn a_failing_or_wedged_loginctl_is_no_session() {
    let mut rig = Rig::new(&[desktop()]);
    rig.live(&rig.run_dir("wayland-0"));
    rig.env(&wayland_env(&rig, "wayland-0"));
    let root = rig.dir.path().to_owned();
    for body in [
        "exit 1",
        "sleep 5",
        "head -c 70000 /dev/zero | tr '\\0' 'a'",
    ] {
        rig.probe.loginctl = script(&root, "loginctl-bad", body);
        let started = std::time::Instant::now();
        assert_eq!(rig.check(), Err(Failure::PinRequired), "{body}");
        assert!(
            started.elapsed() < CALL_TIMEOUT + Duration::from_secs(2),
            "{body}"
        );
    }
    rig.probe.loginctl = PathBuf::from("/nonexistent/loginctl");
    assert_eq!(rig.check(), Err(Failure::PinRequired));
}

/// The helper's OWN environment is never read: run in a child process whose
/// inherited `DISPLAY` / `WAYLAND_DISPLAY` / `XDG_RUNTIME_DIR` name dead or
/// absent sockets while the resolution finds a live one — it must pass, and
/// with the resolution's names.
#[test]
fn the_inherited_environment_is_never_read() {
    if let Some(root) = std::env::var_os("PROXENOS_FACTOR_P713_CHILD") {
        let root = PathBuf::from(root);
        let probe = Probe {
            uid: uid(),
            loginctl: root.join("loginctl"),
            systemctl: root.join("systemctl"),
            runtime_dir: root.join("run"),
            x11_socket_dir: root.join("x11"),
        };
        let display = check(&probe).expect("ready");
        println!("RESOLVED {:?}", display.get("WAYLAND_DISPLAY"));
        return;
    }
    let mut rig = Rig::new(&[desktop()]);
    rig.live(&rig.run_dir("wayland-0"));
    rig.dead(&rig.run_dir("wayland-9"));
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "session::tests::the_inherited_environment_is_never_read",
            "--nocapture",
        ])
        .env("PROXENOS_FACTOR_P713_CHILD", rig.dir.path())
        .env("WAYLAND_DISPLAY", rig.run_dir("wayland-9"))
        .env("DISPLAY", ":99")
        .env("XDG_RUNTIME_DIR", "/nonexistent")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("RESOLVED Some(\"wayland-0\")"), "{stdout}");
}
