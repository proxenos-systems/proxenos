// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the CONNECTED daemon's loopback inference listener
//! (`future/0179`), for the Settings pane: show, copy, renew. The core reads
//! proxd's key file with proxd's own code and its custody rule; the daemon has
//! no call for it.
//!
//! The window gets the key from [`endpoint_key_show`] alone, when the person
//! asks to see it. Copying goes from here to the clipboard.

use crate::daemon::DaemonState;
use crate::mesh_config::connected_state_dir;
use crate::types::AppError;
use proxenos_ipc::{HttpListenKey, read_http_listen_key, renew_http_listen_key};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn read(state_dir: &Path) -> Result<HttpListenKey, AppError> {
    read_http_listen_key(state_dir)
        .map_err(|e| AppError::local("io", format!("{e}. \"Make a new key\" replaces it.")))?
        .ok_or_else(|| {
            AppError::local(
                "unavailable",
                "There is no key yet: the daemon makes it the next time it starts.",
            )
        })
}

fn renew(state_dir: &Path) -> Result<(), AppError> {
    renew_http_listen_key(state_dir)
        .map(drop)
        .map_err(|e| AppError::local("io", e.to_string()))
}

/// Run blocking `work` on the connected daemon's state directory.
async fn on_state_dir<T: Send + 'static>(
    state: tauri::State<'_, DaemonState>,
    work: impl FnOnce(&Path) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let state_dir = connected_state_dir(&state).await?;
    tauri::async_runtime::spawn_blocking(move || work(&state_dir))
        .await
        .map_err(|e| AppError::local("io", format!("the key's task: {e}")))?
}

/// The key itself, for a person who asked to see it.
#[tauri::command]
pub async fn endpoint_key_show(state: tauri::State<'_, DaemonState>) -> Result<String, AppError> {
    on_state_dir(state, |dir| Ok(read(dir)?.expose().to_string())).await
}

/// Put the key on the clipboard; the window learns only whether it worked.
#[tauri::command]
pub async fn endpoint_key_copy(state: tauri::State<'_, DaemonState>) -> Result<(), AppError> {
    on_state_dir(state, |dir| copy(read(dir)?.expose())).await
}

/// Make a new key in place of the old one. The daemon asks for it from its next
/// start.
#[tauri::command]
pub async fn endpoint_key_renew(state: tauri::State<'_, DaemonState>) -> Result<(), AppError> {
    on_state_dir(state, renew).await
}

/// How long the clipboard's program may take: it reads one line.
const COPY_WITHIN: Duration = Duration::from_secs(5);

/// The programs that put their standard input on the clipboard, first choice
/// first. macOS and Windows always have theirs; a Linux desktop has one of these
/// or none.
fn clipboard_programs() -> Vec<(PathBuf, &'static [&'static str])> {
    #[cfg(target_os = "macos")]
    return vec![("/usr/bin/pbcopy".into(), &[])];
    // By its place, never by a search or a variable that an account can set.
    #[cfg(windows)]
    return proxenos_ipc::system_dir()
        .map(|dir| vec![(dir.join("clip.exe"), &[][..])])
        .unwrap_or_default();
    #[cfg(not(any(target_os = "macos", windows)))]
    return vec![
        ("wl-copy".into(), &[]),
        ("xclip".into(), &["-selection", "clipboard"]),
        ("xsel".into(), &["--clipboard", "--input"]),
    ];
}

fn copy(key: &str) -> Result<(), AppError> {
    let mut programs = clipboard_programs().into_iter();
    if programs.any(|(program, args)| pipe_to(&program, args, key, COPY_WITHIN)) {
        return Ok(());
    }
    Err(AppError::local(
        "unavailable",
        "The key could not be copied. Show it, then select and copy it.",
    ))
}

/// Run `program` with `text` as its input, never as an argument or a variable,
/// which other programs can see. Whether it took it `within` the time.
fn pipe_to(program: &Path, args: &[&str], text: &str, within: Duration) -> bool {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    // The key is far shorter than a pipe holds, so this write waits for nobody.
    let written = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
    let deadline = Instant::now() + within;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return written && status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state directory in custody, which the key file's rule judges on
    /// Windows.
    fn state_dir() -> (tempfile::TempDir, std::path::PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("state");
        #[cfg(unix)]
        std::fs::create_dir(&dir).unwrap();
        #[cfg(windows)]
        {
            let account = proxenos_ipc::current_process_user_sid().unwrap();
            proxenos_ipc::create_owner_only_dir(&dir, &account).unwrap();
        }
        (root, dir)
    }

    /// Only [`read`] gives the key. The status that the pane reads on its own
    /// does not carry it, and no error does.
    #[test]
    fn the_key_is_only_where_the_person_asked_for_it() {
        let (_root, dir) = state_dir();
        let none = read(&dir).map(drop).unwrap_err();
        assert_eq!(none.code, "unavailable");

        renew(&dir).unwrap();
        let first = read(&dir).unwrap().expose().to_string();
        renew(&dir).unwrap();
        let second = read(&dir).unwrap().expose().to_string();
        assert_ne!(first, second);
        assert!(second.starts_with("pxk_"));
        let status = serde_json::to_string(&crate::endpoint::status_for(&dir).unwrap()).unwrap();
        assert!(!status.contains("pxk_"), "{status}");

        let file = proxenos_ipc::http_listen_key_path(&dir);
        std::fs::write(&file, &second[..20]).unwrap();
        let refused = read(&dir).map(drop).unwrap_err();
        let shown = serde_json::to_string(&refused).unwrap();
        assert!(!shown.contains("pxk_"), "{shown}");
        assert!(shown.contains("Make a new key"), "{shown}");
        renew(&dir).unwrap();
        assert!(read(&dir).is_ok(), "a new key is the way out");
    }

    /// The clipboard program reads the key on its input. Checked with one that
    /// writes to a file: a test leaves the person's clipboard alone.
    #[cfg(unix)]
    #[test]
    fn a_copy_goes_through_the_programs_input() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("copied");
        let script = "cat > \"$1\"";
        let args = ["-c", script, "sh", file.to_str().unwrap()];
        let sh = Path::new("/bin/sh");
        assert!(pipe_to(sh, &args, "pxk_1", COPY_WITHIN));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "pxk_1");
        let fails = ["-c", "cat > /dev/null; exit 1"];
        assert!(!pipe_to(sh, &fails, "x", COPY_WITHIN));
        assert!(!pipe_to(
            Path::new("/no/such/program"),
            &[],
            "x",
            COPY_WITHIN
        ));
        // One that never ends is stopped.
        let start = Instant::now();
        let hangs = ["-c", "exec sleep 60"];
        assert!(!pipe_to(sh, &hangs, "x", Duration::from_millis(200)));
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    /// macOS and Windows have their program where it is looked for.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_systems_clipboard_program_is_there() {
        for (program, _) in clipboard_programs() {
            assert!(program.is_absolute() && program.is_file(), "{program:?}");
        }
        assert_eq!(clipboard_programs().len(), 1);
    }
}
