// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the local model port (`future/0179`) through a real `proxd`, on
//! every platform: made at the first start, asked for, shown, renewed, turned
//! off; and a port that stays shut when its file cannot be used.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

use crate::isolated::{ReapOnDrop, isolated_daemon, isolated_proxd, new_state_dir};

const REQUIRE: &str = "PROXENOS_HTTP_LISTEN_REQUIRE_KEY";
const BOUND: &str = "inference endpoint host listener bound";

/// A state directory in custody, and a folder for what the daemon writes.
pub struct Rig {
    state_dir: PathBuf,
    root: tempfile::TempDir,
}

/// A running daemon with the port on.
pub struct Daemon {
    process: ReapOnDrop,
    log: PathBuf,
    port: u16,
}

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

impl Rig {
    pub fn new() -> Result<Self> {
        let root = tempfile::TempDir::new()?;
        fs::create_dir(root.path().join("scratch"))?;
        Ok(Self {
            state_dir: new_state_dir(root.path()),
            root,
        })
    }

    fn proxd(&self) -> std::process::Command {
        isolated_proxd(&self.state_dir, &self.root.path().join("scratch"))
    }

    /// `proxd` as a daemon.
    fn daemon(&self) -> Result<std::process::Command> {
        isolated_daemon(&self.state_dir, &self.root.path().join("scratch"))
    }

    fn key_file(&self) -> PathBuf {
        self.state_dir.join("http-listen.key")
    }

    fn http_key(&self, args: &[&str]) -> Result<Output> {
        Ok(self.proxd().arg("http-key").args(args).output()?)
    }

    /// What `proxd http-key` shows, without its line end.
    fn shown(&self, args: &[&str]) -> Result<String> {
        let output = self.http_key(args)?;
        ensure!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout)?;
        Ok(text.trim_end().to_string())
    }

    /// Start the daemon with the port on, and wait for its "ready" line.
    pub async fn start(&self, set: impl FnOnce(&mut std::process::Command)) -> Result<Daemon> {
        let log = self.root.path().join("log");
        let port = free_port()?;
        let mut command = self.daemon()?;
        command
            .args(["--backend", "memory", "--http-listen"])
            .arg(format!("127.0.0.1:{port}"))
            .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
            .stdin(Stdio::null())
            .stdout(fs::File::create(&log)?)
            .stderr(fs::File::create(self.root.path().join("stderr"))?);
        set(&mut command);
        let process = ReapOnDrop(tokio::process::Command::from(command).spawn()?);
        let mut daemon = Daemon { process, log, port };
        daemon.wait_for(" ready ").await?;
        Ok(daemon)
    }
}

impl Daemon {
    pub fn text(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    async fn wait_for(&mut self, words: &str) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !self.text().contains(words) {
            if let Some(status) = self.process.try_wait()? {
                bail!("the daemon exited ({status}): {}", self.text());
            }
            ensure!(Instant::now() < deadline, "no {words:?}: {}", self.text());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    /// The status of `GET <path>` on the port, with `key` if there is one.
    async fn ask(&mut self, path: &str, key: Option<&str>) -> Result<u16> {
        self.wait_for(BOUND).await?;
        let url = format!("http://127.0.0.1:{}{path}", self.port);
        let mut request = reqwest::Client::new().get(url);
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        Ok(request.send().await?.status().as_u16())
    }
}

/// The first start makes the key, asks for it and does not write it to the
/// log; the next start keeps it; a renewed one applies at the start after.
#[tokio::test]
async fn the_port_asks_for_the_key_that_the_command_shows() -> Result<()> {
    let rig = Rig::new()?;
    let none = rig.http_key(&[])?;
    assert!(!none.status.success(), "a key before the first start");
    assert!(!rig.key_file().exists(), "showing it made one");

    let mut daemon = rig.start(|_| {}).await?;
    let key = rig.shown(&[])?;
    ensure!(key.starts_with("pxk_"), "{key}");
    assert_eq!(
        rig.shown(&["--header"])?,
        format!("Authorization: Bearer {key}")
    );
    assert_eq!(daemon.ask("/v1/models", None).await?, 401);
    assert_eq!(daemon.ask("/v1/models", Some(&key)).await?, 200);
    assert_eq!(daemon.ask("/healthz", None).await?, 200);
    assert!(daemon.text().contains("made the key"), "{}", daemon.text());
    assert!(!daemon.text().contains("pxk_"), "the log has the key");

    // While it runs, the old one goes on.
    let said = rig.shown(&["renew"])?;
    assert!(
        !said.contains("pxk_") && said.contains("starts again"),
        "{said}"
    );
    let new = rig.shown(&[])?;
    assert_ne!(new, key);
    assert_eq!(daemon.ask("/v1/models", Some(&key)).await?, 200);
    assert_eq!(daemon.ask("/v1/models", Some(&new)).await?, 401);
    drop(daemon);

    let mut daemon = rig.start(|_| {}).await?;
    assert_eq!(rig.shown(&[])?, new, "a second start keeps the key");
    assert_eq!(daemon.ask("/v1/models", Some(&key)).await?, 401);
    assert_eq!(daemon.ask("/v1/models", Some(&new)).await?, 200);
    assert!(!daemon.text().contains("made the key"), "{}", daemon.text());
    assert!(!daemon.text().contains("pxk_"), "the log has the key");
    Ok(())
}

/// Put `content` at the key's name, readable by its owner only.
fn owner_only(path: &Path, content: &str) {
    fs::write(path, content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

/// The same whole key, readable by every account on this machine.
fn readable_by_others(path: &Path) {
    owner_only(path, &format!("pxk_{}", "0a".repeat(32)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    #[cfg(windows)]
    {
        let granted = std::process::Command::new("icacls")
            .arg(path)
            .args(["/grant", "*S-1-5-32-545:(R)"])
            .output()
            .unwrap();
        assert!(granted.status.success(), "INSTRUMENT: {granted:?}");
    }
}

/// A file that gives no key keeps the port shut: the daemon runs, says what to
/// do and leaves the file. The renewal it names is the way out.
#[tokio::test]
async fn a_key_file_that_cannot_be_used_keeps_the_port_shut() -> Result<()> {
    type Put = fn(&Path);
    let cases: [(&str, &str, Put); 4] = [
        ("cut short", "http-listen.key", |p| {
            owner_only(p, "pxk_0a0a")
        }),
        ("empty", "http-listen.key", |p| owner_only(p, "")),
        (
            "a first start that was cut off",
            "http-listen.key.tmp",
            |p| owner_only(p, "pxk_0a0a"),
        ),
        ("readable by others", "http-listen.key", readable_by_others),
    ];
    // Side by side: each has a state directory of its own.
    let mut runs = tokio::task::JoinSet::new();
    for (case, name, put) in cases {
        runs.spawn(async move { stays_shut(name, put).await.context(case) });
    }
    while let Some(run) = runs.join_next().await {
        run??;
    }
    Ok(())
}

async fn stays_shut(name: &str, put: fn(&Path)) -> Result<()> {
    let rig = Rig::new()?;
    let file = rig.state_dir.join(name);
    put(&file);
    let before = fs::read(&file)?;

    let daemon = rig.start(|_| {}).await?;
    // The listener binds in a task of its own: time for one that should not.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let log = daemon.text();
    ensure!(!log.contains(BOUND), "{log}");
    ensure!(log.contains("the local model port stays shut"), "{log}");
    ensure!(log.contains("`proxd http-key renew`"), "{log}");
    ensure!(log.contains(name), "the file is not named: {log}");
    ensure!(!log.contains("pxk_"), "{log}");
    ensure!(fs::read(&file)? == before, "the file was changed");
    drop(daemon);

    let shown = rig.http_key(&[])?;
    ensure!(!shown.status.success(), "{shown:?}");
    ensure!(!format!("{shown:?}").contains("pxk_"), "{shown:?}");

    rig.shown(&["renew"])?;
    let key = rig.shown(&[])?;
    let mut daemon = rig.start(|_| {}).await?;
    ensure!(daemon.ask("/v1/models", Some(&key)).await? == 200);
    ensure!(daemon.ask("/v1/models", None).await? == 401);
    Ok(())
}

/// Turned off in the file, by the flag or by the variable: no key is asked for
/// and none is made, and the log says so.
#[tokio::test]
async fn the_key_can_be_turned_off() -> Result<()> {
    type Set = fn(&mut std::process::Command);
    let ways: [(&str, Set); 3] = [
        ("http_listen_require_key = false\n", |_| {}),
        ("", |c| {
            c.args(["--http-listen-require-key", "false"]);
        }),
        ("http_listen_require_key = true\n", |c| {
            c.env(REQUIRE, "false");
        }),
    ];
    let mut runs = tokio::task::JoinSet::new();
    for (file, set) in ways {
        runs.spawn(async move {
            let rig = Rig::new()?;
            fs::write(rig.state_dir.join("config.toml"), file)?;
            let mut daemon = rig.start(set).await?;
            ensure!(daemon.ask("/v1/models", None).await? == 200, "{file:?}");
            ensure!(!rig.key_file().exists(), "{file:?}");
            ensure!(daemon.text().contains("asks for no key"), "{file:?}");
            anyhow::Ok(())
        });
    }
    while let Some(run) = runs.join_next().await {
        run??;
    }
    Ok(())
}

/// Anything but true and false stops the start, whichever way it comes, and is
/// not repeated: it can be a key, pasted into the wrong place.
#[test]
fn a_wrong_value_stops_the_start_and_is_not_repeated() -> Result<()> {
    const KEY: &str = "pxk_0123456789abcdef";
    type Set = fn(&mut std::process::Command);
    let ways: [(&str, Set); 15] = [
        (
            "http_listen_require_key = \"pxk_0123456789abcdef\"\n",
            |_| {},
        ),
        ("http_listen_require_key = pxk_0123456789abcdef\n", |_| {}),
        ("", |c| {
            c.args(["--http-listen-require-key", KEY]);
        }),
        ("", |c| {
            c.env(REQUIRE, KEY);
        }),
        // Pasted into a neighbour.
        ("", |c| {
            c.args(["--http-listen", KEY]);
        }),
        ("backend = \"pxk_0123456789abcdef\"\n", |_| {}),
        // Where clap answers itself, the help among it.
        ("", |c| {
            c.args(["--pool-probe-interval-secs", KEY]);
        }),
        ("", |c| {
            c.env("PROXENOS_POOL_PROBE_INTERVAL", KEY);
        }),
        ("", |c| {
            c.arg(KEY);
        }),
        ("", |c| {
            c.arg("--help").env("PROXENOS_HTTP_LISTEN", KEY);
        }),
        // Into a setting that is judged after the file has parsed.
        ("route_policy = \"pxk_0123456789abcdef\"\n", |_| {}),
        ("", |c| {
            c.env("PROXENOS_ROUTE_POLICY", KEY);
        }),
        ("[grants]\nenforce = \"pxk_0123456789abcdef\"\n", |_| {}),
        (
            "[mesh]\nverifier_policy = \"pxk_0123456789abcdef\"\n",
            |_| {},
        ),
        (
            "ssh_agent_forward_seat = \"pxk_0123456789abcdef\"\n",
            |_| {},
        ),
    ];
    for (row, (file, set)) in ways.into_iter().enumerate() {
        let rig = Rig::new()?;
        fs::write(rig.state_dir.join("config.toml"), file)?;
        let log = rig.root.path().join("logs").join("proxd.log");
        let mut command = rig.daemon()?;
        command
            .args(["--backend", "memory"])
            .env("PROXENOS_HTTP_LISTEN", "127.0.0.1:0")
            .env("PROXENOS_LOG_FILE", &log);
        set(&mut command);
        let output = command.output()?;
        assert!(!output.status.success(), "row {row}: it started");
        let mut said = String::from_utf8_lossy(&output.stderr).into_owned();
        said.push_str(&String::from_utf8_lossy(&output.stdout));
        for kept in [log.clone(), log.with_extension("last-error.log")] {
            said.push_str(&fs::read_to_string(kept).unwrap_or_default());
        }
        assert!(!said.contains("pxk_"), "row {row}: {said}");
        let names_it = ["true or false", "line 1: ", "it would show a key"]
            .iter()
            .any(|words| said.contains(words));
        assert!(names_it, "row {row}: {said}");
        // The mesh is judged after the port's key was made.
        let late = file.starts_with("[mesh]");
        assert_eq!(rig.key_file().exists(), late, "row {row}");
    }
    Ok(())
}

/// What does not end the start: a log file that can't be opened, and on Linux
/// a `firecracker` that does not run, whose path the daemon logs as the reason
/// that it has no micro-VMs.
#[tokio::test]
async fn a_key_in_a_path_that_does_not_work_is_not_logged() -> Result<()> {
    let rig = Rig::new()?;
    let folder = rig.root.path().join("logs");
    let log = folder.join("pxk_0a0a.log");
    fs::create_dir_all(&log)?;
    let daemon = rig
        .start(|c| {
            c.env("PROXENOS_LOG_FILE", &log)
                .env("PROXENOS_FIRECRACKER_BINARY", "pxk_0a0a");
        })
        .await?;
    let said = daemon.text();
    let kept = fs::read_to_string(folder.join("pxk_0a0a.last-error.log"))?;
    for text in [&said, &kept] {
        ensure!(text.contains("the log file can't be opened"), "{text}");
        ensure!(!text.contains("pxk_"), "{text}");
    }
    if cfg!(target_os = "linux") {
        ensure!(said.contains("holds what looks like a key"), "{said}");
    }
    Ok(())
}

/// The help shows the variables, and not what this one holds.
#[test]
fn the_help_does_not_show_what_the_variable_holds() -> Result<()> {
    let rig = Rig::new()?;
    let output = rig
        .proxd()
        .arg("--help")
        .env(REQUIRE, "pxk_0123456789abcdef")
        .output()?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains(REQUIRE), "{said}");
    assert!(!said.contains("pxk_"), "{said}");
    Ok(())
}
