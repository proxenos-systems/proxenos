// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! No test of this crate: the rig that the Windows programs' own tests share
//! (`#[path]`), for the rule of `windows_link_args.rs` and `src/dll_search.rs`.
//!
//! Each check runs the built program as a user would start it, beside a file that
//! is no DLL at all under a DLL's name, so a program that takes the file cannot
//! start, or cannot use it. That the planted file is taken when nothing prevents it
//! is each check's control, and it is not in the check: it is the splice that takes
//! the setting out.

use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const NOT_A_DLL: &[u8] = b"not a DLL";

/// A built program, and a DLL that it is linked to.
pub struct Program {
    /// `env!("CARGO_BIN_EXE_...")`.
    pub exe: &'static str,
    /// Not one of those that Windows never looks for in a folder (its "known DLLs",
    /// such as `kernel32.dll`).
    pub linked_to: &'static str,
}

impl Program {
    /// Copy the program into a new folder, let `prepare` put files beside it and say
    /// how it is run, and run it there. Returns how it ended (`None`: not within
    /// 30 s) and what it wrote to stderr.
    fn run_beside(
        &self,
        case: &str,
        prepare: impl FnOnce(&Path, &mut Command),
    ) -> (std::io::Result<Option<ExitStatus>>, String) {
        let folder =
            std::env::temp_dir().join(format!("proxenos-t9-168-{case}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let exe = folder.join(Path::new(self.exe).file_name().unwrap());
        std::fs::copy(self.exe, &exe).unwrap();
        let stderr = folder.join("stderr.txt");
        let mut program = Command::new(&exe);
        program
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&stderr).unwrap());
        prepare(&folder, &mut program);

        let started = program.spawn();
        // It holds the handles given to the program, one of them on a file in the folder.
        drop(program);
        // A deadline: when a DLL cannot be loaded, Windows may show an error box and
        // wait for someone to close it.
        let deadline = Instant::now() + Duration::from_secs(30);
        let ended = started.map(|mut program| {
            loop {
                if let Some(status) = program.try_wait().unwrap() {
                    break Some(status);
                }
                if Instant::now() > deadline {
                    program.kill().unwrap();
                    program.wait().unwrap();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let stderr = String::from_utf8_lossy(&std::fs::read(&stderr).unwrap()).into_owned();
        // A failure is let go: something can still hold a file there, a virus scanner
        // say, and that must not hide how the program ended.
        let _ = std::fs::remove_dir_all(&folder);
        (ended, stderr)
    }

    /// Whether the program starts beside the files that `plant` puts there, or how it
    /// ended. `plant` gets the folder and the path of the program in it.
    fn help_beside(&self, case: &str, plant: impl FnOnce(&Path, &Path)) -> Result<(), String> {
        let (ended, stderr) = self.run_beside(case, |folder, program| {
            plant(folder, Path::new(program.get_program()));
            program.arg("--help");
        });
        match ended {
            Ok(Some(status)) if status.success() => Ok(()),
            ended => Err(format!("the program did not start: {ended:?}: {stderr}")),
        }
    }

    #[track_caller]
    fn starts_beside(&self, case: &str, plant: impl FnOnce(&Path, &Path)) {
        if let Err(why) = self.help_beside(case, plant) {
            panic!("{why}");
        }
    }

    /// The checks that plant one DLL say nothing if the program is not linked to it.
    /// Its name then stands nowhere in the program.
    #[track_caller]
    fn assert_linked(&self) {
        let program = std::fs::read(self.exe).unwrap();
        let name = self.linked_to.as_bytes();
        assert!(
            program
                .windows(name.len())
                .any(|part| part.eq_ignore_ascii_case(name)),
            "INSTRUMENT: not linked to {}",
            self.linked_to
        );
    }

    /// Planted under the name of every DLL in the system folder, so the DLLs that
    /// Windows' own DLLs load in turn are covered too, as far as `--help` loads them:
    /// no command runs here.
    #[track_caller]
    pub fn starts_beside_planted_dlls(&self) {
        let names: Vec<OsString> = std::fs::read_dir(proxenos_ipc::system_dir().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
            })
            .collect();
        assert!(names.len() > 1000, "INSTRUMENT: {} DLLs", names.len());
        assert!(
            names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(self.linked_to)),
            "INSTRUMENT: no {}",
            self.linked_to
        );
        self.assert_linked();
        if let Err(why) = self.help_beside_dlls(0, &names) {
            // Now, in case the search below does not come to its end.
            eprintln!("{why}");
            panic!("{why}\n{}", self.name_the_dlls(names));
        }
    }

    fn help_beside_dlls(&self, run: usize, names: &[OsString]) -> Result<(), String> {
        self.help_beside(&format!("dll-{run}"), |folder, _| {
            for name in names {
                std::fs::write(folder.join(name), NOT_A_DLL).unwrap();
            }
        })
    }

    /// For the failure's text: which of the planted files the program takes. It halves
    /// them until one is left, puts that one aside and begins again. It stops well
    /// before the test runner would end the test, and says what it has by then.
    fn name_the_dlls(&self, mut names: Vec<OsString>) -> String {
        let deadline = Instant::now() + Duration::from_secs(200);
        let mut run = 0;
        let mut starts = |names: &[OsString]| {
            run += 1;
            self.help_beside_dlls(run, names).is_ok()
        };
        // Else the search would name files that have no part in it.
        if !starts(&[]) {
            return "it does not start with none of them planted either".into();
        }
        let mut taken = Vec::new();
        loop {
            let mut part = names.clone();
            while part.len() > 1 {
                if Instant::now() > deadline {
                    return format!(
                        "out of time: it takes {taken:?} and one or more of the {} from {:?} to {:?}",
                        part.len(),
                        part[0],
                        part[part.len() - 1]
                    );
                }
                let second = part.split_off(part.len() / 2);
                if starts(&part) {
                    if starts(&second) {
                        return format!(
                            "it takes {taken:?}, and with {} more planted it does not start, but \
                             with either half of them it does",
                            part.len() + second.len()
                        );
                    }
                    part = second;
                }
            }
            names.retain(|name| *name != part[0]);
            taken.append(&mut part);
            if starts(&names) {
                return format!("it takes {taken:?}");
            }
        }
    }

    /// An empty `<exe>.local` file sends every DLL name to the exe's folder first.
    #[track_caller]
    pub fn starts_beside_a_local_file(&self) {
        self.assert_linked();
        self.starts_beside("local-file", |folder, exe| {
            std::fs::write(folder.join(self.linked_to), NOT_A_DLL).unwrap();
            std::fs::write(exe.with_extension("exe.local"), b"").unwrap();
        });
    }

    /// A folder of that name does the same with the DLLs in it.
    #[track_caller]
    pub fn starts_beside_a_local_folder(&self) {
        self.assert_linked();
        self.starts_beside("local-folder", |_, exe| {
            let local = exe.with_extension("exe.local");
            std::fs::create_dir(&local).unwrap();
            std::fs::write(local.join(self.linked_to), NOT_A_DLL).unwrap();
        });
    }

    /// A manifest beside the exe can name a DLL as the program's own file.
    #[track_caller]
    pub fn starts_beside_a_manifest(&self) {
        self.assert_linked();
        self.starts_beside("manifest", |folder, exe| {
            std::fs::write(folder.join(self.linked_to), NOT_A_DLL).unwrap();
            std::fs::write(
                exe.with_extension("exe.manifest"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="planted" version="1.0.0.0" processorArchitecture="amd64"/>
  <file name="{}"/>
</assembly>
"#,
                    self.linked_to
                ),
            )
            .unwrap();
        });
    }

    /// A DLL that is loaded by its name while the program runs: Rust loads
    /// `dbghelp.dll` that way to put names in a backtrace. The planted one is no DLL,
    /// so with it no function has a name. `prepare` makes the program fail with an
    /// error or a panic that holds `failure`.
    #[track_caller]
    // Not every program that shares this file can be made to print a backtrace.
    #[allow(dead_code)]
    pub fn loads_by_name_from_the_system_folder(
        &self,
        prepare: impl FnOnce(&Path, &mut Command),
        failure: &str,
    ) {
        let (ended, stderr) = self.run_beside("by-name", |folder, program| {
            std::fs::write(folder.join("dbghelp.dll"), NOT_A_DLL).unwrap();
            program
                .env("RUST_BACKTRACE", "full")
                .env_remove("RUST_LIB_BACKTRACE");
            prepare(folder, program);
        });
        assert!(
            matches!(&ended, Ok(Some(status)) if !status.success()) && stderr.contains(failure),
            "INSTRUMENT: {ended:?}: {stderr}"
        );
        // Windows' own function that every thread starts in.
        assert!(stderr.contains("BaseThreadInitThunk"), "{stderr}");
    }
}
