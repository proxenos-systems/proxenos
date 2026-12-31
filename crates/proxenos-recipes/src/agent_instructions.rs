// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The agent instructions (`future/0214`): their default text, and one command
//! per agent that puts a text where that agent reads standing instructions.
//!
//! A command gets the text in [`AGENT_INSTRUCTIONS_ENV`] and runs in the sandbox as
//! `/bin/sh -e -c <command>`, at every launch, after the setup. It writes a file
//! or a value of our own in the agent's own folder, never over a text of the
//! user's and never in the workspace. If that folder is a link, the write
//! follows it. A recipe holds a copy of its command, which the user can read and
//! change; it holds the text only if the user wrote one.

use crate::types::AgentInstructions;

/// The variable that hands the text to the install command. It is a variable of
/// that one exec, sent over the control channel, so it may hold spaces and line
/// breaks. A variable of the sandbox could not: it rides the kernel command line.
pub const AGENT_INSTRUCTIONS_ENV: &str = "PROXENOS_INSTRUCTIONS";

/// The default text. A recipe never stores it: the launch sends the one of the
/// proxd that runs. The two paths are pinned against the names proxd writes.
pub const DEFAULT_AGENT_INSTRUCTIONS_TEXT: &str = "\
This text is from Proxenos. If the folder /run/proxenos does not exist, ignore this text.
You are working in a Proxenos sandbox. Your user decides which servers, keys and network hosts you may use, so some requests are refused.
When SSH, Git over SSH or an SSH signature fails, read /run/proxenos/agent-refusal before you try anything else.
When another network connection fails, read /run/proxenos/egress-refusal. Its lines name a group of hosts, not the host, and other programs in this sandbox can cause lines too. Use the time to find the line for your connection.
If the file for your case does not exist, Proxenos recorded no refusal.
Each line gives a time, a reason and what the reason means. Use the meaning to decide your next step.
If your user declined a request, do not repeat that request, and do not use that key for the same destination again, in any command, without asking your user.
When you report a refused step, give the reason from that file.";

// Each command removes our own file before it writes it: the folder outlives a
// sandbox, and a write would follow a link that an earlier one left at that name.

/// Claude Code reads every file in its rules folder, so ours is one of its own.
pub(crate) const CLAUDE_CODE: &str = r#"mkdir -p "$HOME/.claude/rules"
rm -f "$HOME/.claude/rules/proxenos-instructions.md"
printf '%s\n' "$PROXENOS_INSTRUCTIONS" > "$HOME/.claude/rules/proxenos-instructions.md""#;

/// OpenCode reads the files that `instructions` names, so ours is a file and an
/// entry there. The setup writes `opencode.json` anew at every launch.
pub(crate) const OPENCODE: &str = r#"cd "$HOME/.config/opencode"
rm -f proxenos-instructions.md
printf '%s\n' "$PROXENOS_INSTRUCTIONS" > proxenos-instructions.md
node -e 'const fs=require("fs"),f="opencode.json",n=process.cwd()+"/proxenos-instructions.md",c=JSON.parse(fs.readFileSync(f));c.instructions=[...new Set([...(c.instructions||[]),n])];fs.writeFileSync(f,JSON.stringify(c,null,2))'"#;

/// Pi reads one file. Ours lies beside it and that file is a link to it, so a
/// file of the user's own is never written: the command says so and fails.
pub(crate) const PI: &str = r#"cd "$HOME/.pi/agent"
rm -f proxenos-instructions.md
printf '%s\n' "$PROXENOS_INSTRUCTIONS" > proxenos-instructions.md
[ APPEND_SYSTEM.md -ef proxenos-instructions.md ] || if [ -e APPEND_SYSTEM.md ] || [ -L APPEND_SYSTEM.md ]; then echo "APPEND_SYSTEM.md is your own file. Proxenos did not change it and did not install the agent instructions." >&2; exit 1; else ln -s proxenos-instructions.md APPEND_SYSTEM.md; fi"#;

/// Hermes reads one value of its `config.yaml`. The value is set by Hermes's own
/// writer, which keeps the user's comments (`hermes config set` drops them). The
/// copy beside it says which value is ours, so one of the user's own stays; it is
/// kept with its line ends as they are, to compare equal. A new text is on the
/// disk in a second file before the value is set, and that file then takes the
/// copy's place: stopped at any step, the value is still one that a file of ours
/// holds. An unchanged text sets no value.
pub(crate) const HERMES: &str = r#"cd /harness/hermes-agent
venv/bin/python -c '
import os, yaml
from utils import atomic_roundtrip_yaml_update as put
home = os.environ["HERMES_HOME"]
cfg, last, next = home + "/config.yaml", home + "/proxenos-instructions.md", home + "/proxenos-instructions.next"
new = os.environ["PROXENOS_INSTRUCTIONS"]
def text(path): return open(path, newline="").read() if os.path.exists(path) else ""
now = (yaml.safe_load(open(cfg)).get("agent") or {}).get("environment_hint") or ""
if now not in ("", new, text(last), text(next)): raise SystemExit("agent.environment_hint contains your own text. Proxenos did not change it and did not install the agent instructions.")
if now and now == text(next): os.replace(next, last)
if os.path.lexists(next): os.unlink(next)
with open(next, "w", newline="") as f: f.write(new); f.flush(); os.fsync(f.fileno())
if now != new: put(cfg, "agent.environment_hint", new)
os.replace(next, last)'"#;

/// A command that Proxenos ships, and the agent it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentInstructionsPreset {
    /// The agent's name, as the recipe editor shows it.
    pub agent: &'static str,
    /// The command, word for word as a recipe stores it.
    pub command: &'static str,
}

/// Every command that Proxenos ships, in the order a menu shows them.
pub const AGENT_INSTRUCTIONS_PRESETS: [AgentInstructionsPreset; 4] = [
    AgentInstructionsPreset {
        agent: "Claude Code",
        command: CLAUDE_CODE,
    },
    AgentInstructionsPreset {
        agent: "OpenCode",
        command: OPENCODE,
    },
    AgentInstructionsPreset {
        agent: "Pi",
        command: PI,
    },
    AgentInstructionsPreset {
        agent: "Hermes",
        command: HERMES,
    },
];

impl AgentInstructions {
    /// The text a launch hands to the command: the user's own, or the default.
    pub fn text_or_default(&self) -> &str {
        self.text
            .as_deref()
            .unwrap_or(DEFAULT_AGENT_INSTRUCTIONS_TEXT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files the text sends an agent to are the ones proxd writes.
    #[test]
    fn the_default_text_names_the_files_proxd_writes() {
        let dir = std::path::Path::new(proxenos_sandbox::agent::AGENT_GUEST_SOCKET)
            .parent()
            .and_then(|p| p.to_str())
            .expect("the guest run folder");
        for path in [
            format!("If the folder {dir} does not exist"),
            format!(
                "read {dir}/{} before",
                proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME
            ),
            format!(
                "read {dir}/{}. ",
                proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME
            ),
        ] {
            assert!(DEFAULT_AGENT_INSTRUCTIONS_TEXT.contains(&path), "{path}");
        }
        assert!(!DEFAULT_AGENT_INSTRUCTIONS_TEXT.ends_with('\n'));
    }

    #[test]
    fn every_shipped_command_passes_the_recipes_own_check() {
        for preset in AGENT_INSTRUCTIONS_PRESETS {
            let recipe = crate::HarnessRecipe {
                agent_instructions: Some(AgentInstructions {
                    command: preset.command.into(),
                    text: None,
                    off: false,
                }),
                ..crate::claude_code_broker_recipe()
            };
            recipe.validate().expect(preset.agent);
            assert!(
                preset.command.contains(AGENT_INSTRUCTIONS_ENV),
                "{}",
                preset.agent
            );
        }
    }

    /// The commands run for real, by `/bin/sh -e -c` as a launch does, in an empty
    /// home. OpenCode's needs `node`, as its setup does, and Hermes's a Python; a
    /// developer's machine without them runs the other two.
    #[cfg(unix)]
    mod run {
        use super::super::*;
        use std::path::Path;
        use std::process::{Command, Output};

        /// Two lines, with everything a shell or a format string could trip on.
        const FIRST: &str = "one \"two\" 'three' $HOME `id` %s \\n &\nline two";
        const SECOND: &str = "a newer text";
        /// Line ends that Python changes in a file unless it is told not to.
        const CR_LF: &str = "one\r\ntwo";
        const CR: &str = "one\rtwo";

        fn sh(command: &str, home: &Path, text: &str) -> Output {
            Command::new("/bin/sh")
                .args(["-e", "-c", command])
                .env("HOME", home)
                .env(AGENT_INSTRUCTIONS_ENV, text)
                .output()
                .expect("/bin/sh runs")
        }

        fn ok(output: &Output) {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        /// `tool` is missing: a failure where CI requires it, else said aloud.
        fn deferred(tool: &str) {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_SCRIPT_TOOLS").is_none_or(|v| v != "1"),
                "PROXENOS_REQUIRE_SCRIPT_TOOLS=1, but {tool} is missing"
            );
            eprintln!("DEFERRED: {tool} is missing on this machine; nothing was checked");
        }

        fn read(path: &Path) -> String {
            std::fs::read_to_string(path).expect("the file is there")
        }

        /// With a link at our own file's name, the file it leads to stays as it
        /// is, and ours is a file again.
        fn a_link_at_our_name_is_not_followed(ours: &Path, run: impl FnOnce() -> Output) {
            let dir = tempfile::TempDir::new().unwrap();
            let elsewhere = dir.path().join("elsewhere.md");
            std::fs::write(&elsewhere, "not ours").unwrap();
            std::fs::remove_file(ours).unwrap();
            std::os::unix::fs::symlink(&elsewhere, ours).unwrap();
            ok(&run());
            assert_eq!(read(&elsewhere), "not ours");
            assert!(ours.symlink_metadata().unwrap().is_file());
        }

        #[test]
        fn claude_code_gets_a_file_of_its_own_beside_the_users() {
            let home = tempfile::TempDir::new().unwrap();
            let rules = home.path().join(".claude/rules");
            std::fs::create_dir_all(&rules).unwrap();
            std::fs::write(rules.join("mine.md"), "mine").unwrap();
            for text in [FIRST, SECOND, ""] {
                ok(&sh(CLAUDE_CODE, home.path(), text));
                assert_eq!(
                    read(&rules.join("proxenos-instructions.md")),
                    format!("{text}\n")
                );
            }
            assert_eq!(read(&rules.join("mine.md")), "mine");
            a_link_at_our_name_is_not_followed(&rules.join("proxenos-instructions.md"), || {
                sh(CLAUDE_CODE, home.path(), FIRST)
            });
        }

        #[test]
        fn pi_reads_ours_through_a_link_and_a_file_of_the_users_stays() {
            let home = tempfile::TempDir::new().unwrap();
            let dir = home.path().join(".pi/agent");
            std::fs::create_dir_all(&dir).unwrap();
            let place = dir.join("APPEND_SYSTEM.md");
            for text in [FIRST, SECOND, ""] {
                ok(&sh(PI, home.path(), text));
                assert_eq!(read(&place), format!("{text}\n"));
            }
            a_link_at_our_name_is_not_followed(&dir.join("proxenos-instructions.md"), || {
                sh(PI, home.path(), FIRST)
            });
            std::fs::remove_file(&place).unwrap();
            std::fs::write(&place, "mine").unwrap();
            let refused = || {
                let refused = sh(PI, home.path(), FIRST);
                assert!(!refused.status.success(), "the launch is told");
                let why = String::from_utf8_lossy(&refused.stderr);
                assert!(why.contains("is your own file"), "{why}");
            };
            refused();
            assert_eq!(read(&place), "mine");
            // `ln` alone would put its link into a folder, and end well.
            std::fs::remove_file(&place).unwrap();
            std::fs::create_dir(&place).unwrap();
            refused();
            assert_eq!(std::fs::read_dir(&place).unwrap().count(), 0);
            // A link of the user's that leads nowhere is theirs too.
            std::fs::remove_dir(&place).unwrap();
            let theirs = home.path().join("not-here.md");
            std::os::unix::fs::symlink(&theirs, &place).unwrap();
            refused();
            assert_eq!(std::fs::read_link(&place).unwrap(), theirs);
        }

        #[test]
        fn opencode_gets_a_file_and_one_entry_that_names_it() {
            if Command::new("node").arg("--version").output().is_err() {
                deferred("node");
                return;
            }
            let home = tempfile::TempDir::new().unwrap();
            let dir = home.path().join(".config/opencode");
            std::fs::create_dir_all(&dir).unwrap();
            let settings = dir.join("opencode.json");
            std::fs::write(
                &settings,
                r#"{"provider":{"p":{}},"instructions":["mine.md"]}"#,
            )
            .unwrap();
            for text in [FIRST, SECOND, ""] {
                ok(&sh(OPENCODE, home.path(), text));
                assert_eq!(
                    read(&dir.join("proxenos-instructions.md")),
                    format!("{text}\n")
                );
                let settings = read(&settings);
                assert_eq!(
                    settings.matches("proxenos-instructions.md").count(),
                    1,
                    "{settings}"
                );
                assert!(settings.contains("\"mine.md\"") && settings.contains("\"provider\""));
            }
            a_link_at_our_name_is_not_followed(&dir.join("proxenos-instructions.md"), || {
                sh(OPENCODE, home.path(), FIRST)
            });
            // A file with comments is not plain JSON: it stays as it is.
            let commented = "{ // mine\n}";
            std::fs::write(&settings, commented).unwrap();
            assert!(!sh(OPENCODE, home.path(), FIRST).status.success());
            assert_eq!(read(&settings), commented);
        }

        /// Hermes's own writer and its YAML reader are stood in for by JSON, which
        /// a YAML reader reads too: this pins which value is replaced, not how. The
        /// stand-in also ends the command after the step that `STOP_AT` counts.
        const YAML_PY: &str = r#"
import builtins, os
from json import load as safe_load
at, done = int(os.environ["STOP_AT"]), 0
def step():
    global done
    done += 1
    if done == at: os._exit(77)
def then_step(real):
    def call(*a, **k):
        result = real(*a, **k)
        step()
        return result
    return call
real_open = builtins.open
def opened(path, mode="r", **k):
    f = real_open(path, mode, **k)
    if mode == "w": step()
    return f
builtins.open = opened
os.fsync, os.replace, os.unlink = map(then_step, (os.fsync, os.replace, os.unlink))
"#;
        const UTILS_PY: &str = r#"
import json, yaml
def atomic_roundtrip_yaml_update(path, key, value):
    c = json.load(yaml.real_open(path))
    a, b = key.split(".")
    c.setdefault(a, {})[b] = value
    with yaml.real_open(path, "w") as f: json.dump(c, f)
    yaml.real_open(path + ".writes", "a").write("w")
    yaml.step()
"#;
        const STOPPED: i32 = 77;

        struct HermesRig {
            home: tempfile::TempDir,
            python: &'static str,
            command: String,
        }

        impl HermesRig {
            /// `None` without a Python.
            fn new() -> Option<Self> {
                let python = ["python3", "python"].into_iter().find(|p| {
                    Command::new(p)
                        .arg("--version")
                        .output()
                        .is_ok_and(|o| o.status.success())
                });
                let Some(python) = python else {
                    deferred("Python");
                    return None;
                };
                let home = tempfile::TempDir::new().unwrap();
                let app = home.path().join("hermes-agent");
                std::fs::create_dir_all(&app).unwrap();
                std::fs::write(app.join("yaml.py"), YAML_PY).unwrap();
                std::fs::write(app.join("utils.py"), UTILS_PY).unwrap();
                std::fs::write(
                    home.path().join("config.yaml"),
                    r#"{"agent": {"other": 1}}"#,
                )
                .unwrap();
                let command = HERMES
                    .replace("/harness/hermes-agent", app.to_str().unwrap())
                    .replace("venv/bin/python", python);
                Some(Self {
                    home,
                    python,
                    command,
                })
            }

            fn path(&self, name: &str) -> std::path::PathBuf {
                self.home.path().join(name)
            }

            /// Run the command, ended after its step `stop` (0 = not).
            fn run_until(&self, text: &str, stop: u32) -> Output {
                Command::new("/bin/sh")
                    .args(["-e", "-c", &self.command])
                    .env("HERMES_HOME", self.home.path())
                    .env("STOP_AT", stop.to_string())
                    .env(AGENT_INSTRUCTIONS_ENV, text)
                    .output()
                    .unwrap()
            }

            fn run(&self, text: &str) -> Output {
                self.run_until(text, 0)
            }

            /// The value is `want`, and no second file of ours is left.
            fn placed(&self, want: &str) {
                self.value_is(want);
                assert!(
                    self.path("proxenos-instructions.next")
                        .symlink_metadata()
                        .is_err()
                );
            }

            fn value_is(&self, want: &str) {
                let now = Command::new(self.python)
                    .args([
                        "-c",
                        "import json,sys; sys.stdout.write(json.load(open(sys.argv[1]))\
                         [\"agent\"][\"environment_hint\"])",
                    ])
                    .arg(self.path("config.yaml"))
                    .output()
                    .unwrap();
                assert_eq!(String::from_utf8(now.stdout).unwrap(), want);
            }
        }

        #[test]
        fn hermes_replaces_our_value_and_keeps_one_of_the_users() {
            let Some(rig) = HermesRig::new() else { return };
            let writes = || read(&rig.path("config.yaml.writes")).len();
            ok(&rig.run(FIRST));
            rig.placed(FIRST);
            ok(&rig.run(FIRST));
            assert_eq!(writes(), 1, "the same text sets no value");
            for text in [CR_LF, CR, SECOND, ""] {
                ok(&rig.run(text));
                rig.placed(text);
            }
            a_link_at_our_name_is_not_followed(&rig.path("proxenos-instructions.md"), || {
                rig.run(FIRST)
            });
            let elsewhere = rig.path("elsewhere.md");
            std::fs::write(&elsewhere, "not ours").unwrap();
            std::os::unix::fs::symlink(&elsewhere, rig.path("proxenos-instructions.next")).unwrap();
            ok(&rig.run(SECOND));
            rig.placed(SECOND);
            assert_eq!(read(&elsewhere), "not ours");
            let mine = r#"{"agent": {"environment_hint": "mine"}}"#;
            std::fs::write(rig.path("config.yaml"), mine).unwrap();
            let refused = rig.run(FIRST);
            assert!(!refused.status.success());
            assert!(String::from_utf8_lossy(&refused.stderr).contains("contains your own text"));
            assert_eq!(read(&rig.path("config.yaml")), mine);
        }

        /// A sandbox can end while the command runs. Whatever the last step was,
        /// a later launch places another text and does not take ours for the
        /// user's. This stops a process, whose writes stay; what the disk keeps of
        /// them when the whole guest is killed is not tried here.
        #[test]
        fn hermes_places_a_later_text_after_a_stop_at_any_step() {
            /// Second file made, written, value set.
            const VALUE_SET: u32 = 3;
            for earlier_stop in [0, VALUE_SET] {
                let mut stop = 1;
                loop {
                    let Some(rig) = HermesRig::new() else { return };
                    ok(&rig.run(FIRST));
                    if earlier_stop > 0 {
                        let ended = rig.run_until(CR_LF, earlier_stop);
                        assert_eq!(ended.status.code(), Some(STOPPED));
                        rig.value_is(CR_LF);
                    }
                    let ended = rig.run_until(SECOND, stop);
                    if ended.status.success() {
                        assert!(stop > VALUE_SET + 1, "every step was a stop once");
                        break;
                    }
                    assert_eq!(ended.status.code(), Some(STOPPED), "step {stop}");
                    ok(&rig.run("the last"));
                    rig.placed("the last");
                    stop += 1;
                }
            }
        }
    }
}
