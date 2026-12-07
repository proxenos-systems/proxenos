#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Behavioral checks through the Codex hook's actual JSON stdin/stdout door."""

import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

sys.dont_write_bytecode = True
import pre_tool_use as adapter

ROOT = Path(__file__).resolve().parents[2]
HOOK = ROOT / ".codex/hooks/pre_tool_use.py"


class CodexHooks(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory(prefix="codex-guard-")
        cls.addClassCleanup(cls.temp.cleanup)
        cls.base = Path(cls.temp.name).resolve()
        for name in ("clean", "dirty repo"):
            repo = cls.base / name
            repo.mkdir()
            cls.git(repo, "init", "-q")
            (repo / "file.txt").write_text("base\n")
            cls.git(repo, "add", "file.txt")
            cls.git(repo, "-c", "user.name=Guard test", "-c", "user.email=test@example.invalid",
                    "-c", "commit.gpgsign=false", "commit", "-qm", "fixture")
        cls.clean = cls.base / "clean"
        cls.dirty = cls.base / "dirty repo"
        (cls.dirty / "file.txt").write_text("keep this edit\n")
        (cls.dirty / "untracked.txt").write_text("keep this too\n")
        cls.script = cls.base / "running-script.sh"
        cls.script.write_text("#!/bin/sh\nsleep 60\n")
        cls.process = subprocess.Popen(["bash", str(cls.script)], start_new_session=True)
        cls.addClassCleanup(cls.stop_script)
        time.sleep(0.1)

    @classmethod
    def stop_script(cls):
        if cls.process.poll() is None:
            os.killpg(cls.process.pid, signal.SIGTERM)
            cls.process.wait(timeout=5)

    @staticmethod
    def git(repo, *args):
        return subprocess.run(["git", "-C", str(repo), *args], check=True,
                              capture_output=True, text=True).stdout

    def invoke(self, tool, command, cwd=None):
        payload = {"hook_event_name": "PreToolUse", "tool_name": tool,
                   "cwd": str(cwd or self.base), "tool_input": {"command": command}}
        result = subprocess.run([sys.executable, str(HOOK)], input=json.dumps(payload),
                                capture_output=True, text=True, check=True, timeout=10)
        self.assertEqual(result.stderr, "", result.stderr)
        return json.loads(result.stdout)["hookSpecificOutput"] if result.stdout else {}

    def test_dirty_git_denied_and_operator_escape_is_codex_specific(self):
        result = self.invoke("Bash", "git reset --hard", self.dirty)
        self.assertEqual(result["permissionDecision"], "deny")
        self.assertIn("separate terminal", result["permissionDecisionReason"])
        self.assertNotIn("Claude Code prompt", result["permissionDecisionReason"])
        self.assertEqual((self.dirty / "file.txt").read_text(), "keep this edit\n")

    def test_clean_git_and_reads_are_silent(self):
        self.assertEqual(self.invoke("Bash", "git reset --hard", self.clean), {})
        self.assertEqual(self.invoke("Bash", "git status --short", self.dirty), {})

    def test_git_target_directory_and_shell_cd(self):
        for command in ("git -C '{}' clean -fd".format(self.dirty),
                        "cd '{}'; git restore -- file.txt".format(self.dirty)):
            with self.subTest(command=command):
                result = self.invoke("Bash", command, self.clean)
                self.assertEqual(result["permissionDecision"], "deny")

    def test_claude_call_outside_the_fixed_forms_denied(self):
        result = self.invoke("Bash", "claude -p hi")
        self.assertEqual(result["permissionDecision"], "deny")
        self.assertIn("refusal (i)", result["permissionDecisionReason"])
        self.assertEqual(self.invoke("Bash", "claude --version"), {})

    def test_tool_side_bang_is_not_an_escape(self):
        result = self.invoke("Bash", "! git reset --hard", self.dirty)
        self.assertEqual(result["permissionDecision"], "deny")

    def test_prose_warns_without_denial(self):
        result = self.invoke("Bash", "rg 'served traffic' docs/")
        self.assertIn("scripts/prose-grep.sh", result["additionalContext"])
        self.assertNotIn("permissionDecision", result)
        self.assertEqual(self.invoke("Bash", "rg -U 'served traffic' docs/"), {})

    def test_running_script_all_patch_operations_and_multiple_files(self):
        for operation in ("Add File", "Update File", "Delete File"):
            with self.subTest(operation=operation):
                patch = ("*** Begin Patch\n*** Add File: ordinary.rs\n+fn main() {{}}\n"
                         "*** {}: {}\n*** End Patch").format(operation, self.script)
                result = self.invoke("apply_patch", patch)
                self.assertEqual(result["permissionDecision"], "deny")
                self.assertIn("RUNNING SCRIPT", result["permissionDecisionReason"])
                self.assertEqual(self.script.read_text(), "#!/bin/sh\nsleep 60\n")

    def test_rename_checks_both_source_and_destination(self):
        for source, dest in ((self.script, self.base / "new.sh"),
                             (self.base / "new.sh", self.script)):
            with self.subTest(source=source):
                patch = ("*** Begin Patch\n*** Update File: {}\n*** Move to: {}\n"
                         "@@\n-old\n+new\n*** End Patch").format(source, dest)
                self.assertEqual(self.invoke("apply_patch", patch)["permissionDecision"], "deny")

    def test_relative_path_and_header_looking_hunk_content(self):
        patch = ("*** Begin Patch\n*** Update File: running-script.sh\n@@\n"
                 "-sleep 60\n+sleep 61\n*** End Patch")
        self.assertEqual(self.invoke("apply_patch", patch)["permissionDecision"], "deny")
        patch = ("*** Begin Patch\n*** Add File: note.md\n+*** Delete File: {}\n"
                 "*** End Patch").format(self.script)
        self.assertEqual(self.invoke("apply_patch", patch), {})

    def test_patch_forms_the_tool_accepts_are_checked(self):
        # Codex's parser trims marker and header lines and unwraps a heredoc;
        # applied through apply_patch 0.160.0, each of these deletes the script.
        for patch in ("<<'EOF'\n*** Begin Patch\n*** Delete File: {}\n*** End Patch\nEOF",
                      "*** Begin Patch \n*** Delete File: {}\n  *** End Patch",
                      "*** Begin Patch\n*** Add File: note.md\n+x\n  *** Delete File: {}\n"
                      "*** End Patch",
                      "*** Begin Patch\n*** Delete File: {} \n*** End Patch",
                      "*** Begin Patch\n*** Update File: note.md\n@@\n-old\n+new\n"
                      "*** Delete File: {} \n*** End Patch",
                      "*** Begin Patch\n*** Update File: note.md\n*** Move to: {} \n"
                      "@@\n-old\n+new\n*** End Patch"):
            with self.subTest(patch=patch):
                result = self.invoke("apply_patch", patch.format(self.script.name))
                self.assertEqual(result.get("permissionDecision"), "deny")
        # Inside an update hunk a leading space marks context, not a header.
        patch = ("*** Begin Patch\n*** Update File: note.md\n@@\n *** Delete File: {}\n"
                 "-old\n+new\n*** End Patch").format(self.script)
        self.assertEqual(self.invoke("apply_patch", patch), {})

    def test_non_newline_separators_stay_inside_patch_lines(self):
        for separator in ("\f", "\r", "\u2028"):
            with self.subTest(separator=repr(separator)):
                patch = ("*** Begin Patch\n*** Add File: note.md\n+x{}"
                         "*** Delete File: {}\n*** End Patch").format(separator, self.script)
                self.assertEqual(self.invoke("apply_patch", patch), {})
                name = "run{}script.sh".format(separator)
                patch = "*** Begin Patch\n*** Delete File: {}\n*** End Patch".format(name)
                expected = "runscript.sh" if separator == "\r" else name
                self.assertEqual(adapter.patch_paths(patch), [expected])

    def test_normalized_patch_paths_check_the_running_script(self):
        for name in ("running-\tscript.sh", "running-\rscript.sh", "\trunning-script.sh"):
            with self.subTest(path=repr(name)):
                patch = "*** Begin Patch\n*** Delete File: {}\n*** End Patch".format(name)
                result = self.invoke("apply_patch", patch)
                self.assertEqual(result.get("permissionDecision"), "deny")
                self.assertIn("RUNNING SCRIPT", result["permissionDecisionReason"])
                self.assertEqual(self.script.read_text(), "#!/bin/sh\nsleep 60\n")

    def test_other_checkout_same_basename_and_inactive_script(self):
        other = self.base / "other"
        other.mkdir(exist_ok=True)
        script = other / self.script.name
        script.write_text("#!/bin/sh\necho inactive\n")
        patch = "*** Begin Patch\n*** Delete File: {}\n*** End Patch".format(script)
        self.assertEqual(self.invoke("apply_patch", patch), {})

    def test_malformed_input_and_unsupported_tools_fail_open(self):
        for payload in ("not json", "null", "[]", '{"tool_input": "bad"}'):
            result = subprocess.run([sys.executable, str(HOOK)], input=payload,
                                    capture_output=True, text=True, check=True)
            self.assertEqual(result.stdout, "")
        self.assertEqual(self.invoke("unknown", "git reset --hard", self.dirty), {})
        self.assertEqual(adapter.patch_paths("*** Delete File: running script.sh"), [])

    def run_configured_command(self, cwd, shell="sh"):
        config = json.loads((ROOT / ".codex/hooks.json").read_text())
        command = config["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
        payload = {"tool_name": "Bash", "cwd": str(self.dirty),
                   "tool_input": {"command": "git reset --hard"}}
        # The base fixture must not discover a containing developer checkout
        # when TMPDIR is inside one. Repositories below this ceiling still work.
        # Git only consults ceilings while climbing, not at its starting cwd.
        ceiling = self.base.parent if cwd == self.base else self.base
        env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(ceiling))
        return subprocess.run([shell, "-lc", command], cwd=cwd, input=json.dumps(payload),
                              env=env, capture_output=True, text=True, timeout=10)

    def test_configured_command_runs_from_nested_directory(self):
        result = self.run_configured_command(ROOT / "crates")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["hookSpecificOutput"]["permissionDecision"],
                         "deny")

    def test_configured_command_is_silent_where_the_adapter_is_absent(self):
        # Codex loads this definition from the primary checkout for every linked
        # worktree, and blocks the tool call on exit status 2 -- python3's status
        # for a script it cannot open. A checkout without the adapter gets no
        # guard; it must not lose Bash and apply_patch.
        for cwd in (self.clean, self.base):  # a repo without the adapter; no repo
            with self.subTest(cwd=cwd):
                result = self.run_configured_command(cwd)
                self.assertEqual((result.returncode, result.stdout), (0, ""), result.stderr)

    def test_configured_command_falls_back_to_the_primary_checkout(self):
        # A linked worktree on a branch that predates the adapter would otherwise
        # run unguarded while `/hooks` lists the hook as trusted. It is guarded by
        # the primary checkout's copy: the checkout Codex takes the definition from.
        primary = self.base / "primary"
        self.git(self.base, "clone", "-q", str(self.clean), str(primary))
        (primary / ".codex/hooks").mkdir(parents=True)
        shutil.copy(HOOK, primary / ".codex/hooks")
        shutil.copytree(ROOT / ".claude/hooks", primary / ".claude/hooks",
                        ignore=shutil.ignore_patterns("__pycache__"))
        linked = self.base / "linked"
        self.git(primary, "worktree", "add", "-q", "--detach", str(linked))
        self.assertFalse((linked / ".codex").exists())
        result = self.run_configured_command(linked)
        decision = json.loads(result.stdout or "{}").get("hookSpecificOutput", {})
        self.assertEqual(decision.get("permissionDecision"), "deny", result.stderr)

    def test_configured_command_skips_an_unreadable_adapter(self):
        with tempfile.TemporaryDirectory(dir=self.base) as temp:
            repo = Path(temp)
            self.git(repo, "init", "-q")
            hook = repo / ".codex/hooks/pre_tool_use.py"
            hook.parent.mkdir(parents=True)
            hook.write_text("raise AssertionError('unreadable adapter executed')\n")
            hook.chmod(0)
            try:
                if os.access(hook, os.R_OK):
                    self.skipTest("current user can read mode-000 files")
                result = self.run_configured_command(repo)
                self.assertEqual((result.returncode, result.stdout), (0, ""), result.stderr)
            finally:
                hook.chmod(0o600)

    @unittest.skipUnless(shutil.which("fish"), "fish unavailable: login-shell check not run")
    def test_configured_command_from_fish(self):
        quiet = self.run_configured_command(self.base, shell="fish")
        self.assertEqual((quiet.returncode, quiet.stdout), (0, ""), quiet.stderr)
        guarded = self.run_configured_command(ROOT / "crates", shell="fish")
        self.assertEqual(guarded.returncode, 0, guarded.stderr)
        decision = json.loads(guarded.stdout or "{}").get("hookSpecificOutput", {})
        self.assertEqual(decision.get("permissionDecision"), "deny", guarded.stderr)


class SkillDiscovery(unittest.TestCase):
    def test_links_share_sources_and_preserve_invocation_policy(self):
        originals = ROOT / ".claude/skills"
        links = ROOT / ".agents/skills"
        self.assertEqual({p.name for p in links.iterdir()}, {p.name for p in originals.iterdir()})
        for source in originals.iterdir():
            with self.subTest(skill=source.name):
                self.assertTrue((links / source.name).is_symlink())
                self.assertEqual((links / source.name).resolve(), source.resolve())
                explicit = "disable-model-invocation: true" in (source / "SKILL.md").read_text()
                policy = source / "agents/openai.yaml"
                self.assertEqual(policy.exists(), explicit)
                if explicit:
                    self.assertIn("allow_implicit_invocation: false", policy.read_text())


if __name__ == "__main__":
    unittest.main(verbosity=2)
