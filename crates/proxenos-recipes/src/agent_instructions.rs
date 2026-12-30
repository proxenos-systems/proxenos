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
pub const AGENT_INSTRUCTIONS_ENV: &str = "PROXENOS_NOTE";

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
rm -f "$HOME/.claude/rules/proxenos-note.md"
printf '%s\n' "$PROXENOS_NOTE" > "$HOME/.claude/rules/proxenos-note.md""#;

/// OpenCode reads the files that `instructions` names, so ours is a file and an
/// entry there. The setup writes `opencode.json` anew at every launch.
pub(crate) const OPENCODE: &str = r#"cd "$HOME/.config/opencode"
rm -f proxenos-note.md
printf '%s\n' "$PROXENOS_NOTE" > proxenos-note.md
node -e 'const fs=require("fs"),f="opencode.json",n=process.cwd()+"/proxenos-note.md",c=JSON.parse(fs.readFileSync(f));c.instructions=[...new Set([...(c.instructions||[]),n])];fs.writeFileSync(f,JSON.stringify(c,null,2))'"#;

/// Pi reads one file. Ours lies beside it and that file is a link to it, so a
/// file of the user's own is never written: the command says so and fails.
pub(crate) const PI: &str = r#"cd "$HOME/.pi/agent"
rm -f proxenos-note.md
printf '%s\n' "$PROXENOS_NOTE" > proxenos-note.md
[ APPEND_SYSTEM.md -ef proxenos-note.md ] || if [ -e APPEND_SYSTEM.md ] || [ -L APPEND_SYSTEM.md ]; then echo "APPEND_SYSTEM.md is a file of your own: it stays, the note is not placed" >&2; exit 1; else ln -s proxenos-note.md APPEND_SYSTEM.md; fi"#;

/// Hermes reads one value of its `config.yaml`. The value is set by Hermes's own
/// writer, which keeps the user's comments (`hermes config set` drops them). The
/// copy beside it says which value is ours, so one of the user's own stays; it is
/// kept with its line ends as they are, to compare equal. An unchanged text
/// writes nothing.
pub(crate) const HERMES: &str = r#"cd /harness/hermes-agent
venv/bin/python -c '
import os, yaml
from utils import atomic_roundtrip_yaml_update as put
home = os.environ["HERMES_HOME"]
cfg, last = home + "/config.yaml", home + "/proxenos-note.md"
new = os.environ["PROXENOS_NOTE"]
old = open(last, newline="").read() if os.path.exists(last) else ""
now = (yaml.safe_load(open(cfg)).get("agent") or {}).get("environment_hint") or ""
if now not in ("", old, new): raise SystemExit("agent.environment_hint holds a text of your own: it stays, the note is not placed")
if now != new: put(cfg, "agent.environment_hint", new)
if os.path.lexists(last): os.unlink(last)
open(last, "w", newline="").write(new)'"#;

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
                assert_eq!(read(&rules.join("proxenos-note.md")), format!("{text}\n"));
            }
            assert_eq!(read(&rules.join("mine.md")), "mine");
            a_link_at_our_name_is_not_followed(&rules.join("proxenos-note.md"), || {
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
            a_link_at_our_name_is_not_followed(&dir.join("proxenos-note.md"), || {
                sh(PI, home.path(), FIRST)
            });
            std::fs::remove_file(&place).unwrap();
            std::fs::write(&place, "mine").unwrap();
            let refused = || {
                let refused = sh(PI, home.path(), FIRST);
                assert!(!refused.status.success(), "the launch is told");
                let why = String::from_utf8_lossy(&refused.stderr);
                assert!(why.contains("a file of your own"), "{why}");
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
                assert_eq!(read(&dir.join("proxenos-note.md")), format!("{text}\n"));
                let settings = read(&settings);
                assert_eq!(
                    settings.matches("proxenos-note.md").count(),
                    1,
                    "{settings}"
                );
                assert!(settings.contains("\"mine.md\"") && settings.contains("\"provider\""));
            }
            a_link_at_our_name_is_not_followed(&dir.join("proxenos-note.md"), || {
                sh(OPENCODE, home.path(), FIRST)
            });
            // A file with comments is not plain JSON: it stays as it is.
            let commented = "{ // mine\n}";
            std::fs::write(&settings, commented).unwrap();
            assert!(!sh(OPENCODE, home.path(), FIRST).status.success());
            assert_eq!(read(&settings), commented);
        }

        /// Hermes's own writer and its YAML reader are stood in for by JSON, which
        /// a YAML reader reads too: this pins which value is replaced, not how.
        #[test]
        fn hermes_replaces_our_value_and_keeps_one_of_the_users() {
            let python = ["python3", "python"].into_iter().find(|p| {
                Command::new(p)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
            });
            let Some(python) = python else {
                deferred("Python");
                return;
            };
            let home = tempfile::TempDir::new().unwrap();
            let app = home.path().join("hermes-agent");
            std::fs::create_dir_all(&app).unwrap();
            std::fs::write(app.join("yaml.py"), "from json import load as safe_load\n").unwrap();
            std::fs::write(
                app.join("utils.py"),
                "import json\n\
                 def atomic_roundtrip_yaml_update(path, key, value):\n\
                 \x20   c = json.load(open(path))\n\
                 \x20   a, b = key.split(\".\")\n\
                 \x20   c.setdefault(a, {})[b] = value\n\
                 \x20   json.dump(c, open(path, \"w\"))\n\
                 \x20   open(path + \".writes\", \"a\").write(\"w\")\n",
            )
            .unwrap();
            let config = home.path().join("config.yaml");
            std::fs::write(&config, r#"{"agent": {"other": 1}}"#).unwrap();
            let command = HERMES
                .replace("/harness/hermes-agent", app.to_str().unwrap())
                .replace("venv/bin/python", python);
            let run = |text: &str| {
                Command::new("/bin/sh")
                    .args(["-e", "-c", &command])
                    .env("HERMES_HOME", home.path())
                    .env(AGENT_INSTRUCTIONS_ENV, text)
                    .output()
                    .unwrap()
            };
            let hint = |want: &str| {
                let now = Command::new(python)
                    .args([
                        "-c",
                        "import json,sys; sys.stdout.write(json.load(open(sys.argv[1]))\
                         [\"agent\"][\"environment_hint\"])",
                    ])
                    .arg(&config)
                    .output()
                    .unwrap();
                assert_eq!(String::from_utf8(now.stdout).unwrap(), want);
            };
            let writes = || read(&home.path().join("config.yaml.writes")).len();
            ok(&run(FIRST));
            hint(FIRST);
            ok(&run(FIRST));
            assert_eq!(writes(), 1, "the same text writes nothing");
            for text in [CR_LF, CR, SECOND, ""] {
                ok(&run(text));
                hint(text);
            }
            a_link_at_our_name_is_not_followed(&home.path().join("proxenos-note.md"), || {
                run(FIRST)
            });
            let mine = r#"{"agent": {"environment_hint": "mine"}}"#;
            std::fs::write(&config, mine).unwrap();
            let refused = run(FIRST);
            assert!(!refused.status.success());
            assert!(String::from_utf8_lossy(&refused.stderr).contains("a text of your own"));
            assert_eq!(read(&config), mine);
        }
    }
}
