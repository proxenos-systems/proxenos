#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Translate Codex hook input; keep guard policy in the existing Claude hooks."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
SHARED = Path(__file__).resolve().parents[2] / ".claude" / "hooks"
sys.path.insert(0, str(SHARED))


def load_guard(name):
    spec = importlib.util.spec_from_file_location(name, SHARED / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


CODEX_ESCAPE = (
    "If the loss is intended, the HUMAN runs the command in a separate terminal "
    "after inspecting these changes. The agent must report the refusal, not "
    "retry with a prefix, another tool, or a disabled hook."
)


def patch_paths(command):
    """Headers carry paths; hunk lines are prefixed and cannot be headers.

    Read as leniently as Codex's own parser (apply-patch, 0.160.0): it trims
    the marker lines, unwraps a `<<EOF` heredoc, and trims header lines, so a
    stricter reading here would wave through patches the tool then applies.
    """
    # Rust str::lines splits at LF (or CRLF), not at form feed, lone CR or
    # Unicode line separators inside content and paths.
    lines = [line[:-1] if line.endswith("\r") else line
             for line in command.strip().split("\n")]
    if (len(lines) >= 4 and lines[0] in ("<<EOF", "<<'EOF'", '<<"EOF"')
            and lines[-1].endswith("EOF")):
        lines = lines[1:-1]
    if (not lines or lines[0].strip() != "*** Begin Patch"
            or lines[-1].strip() != "*** End Patch"):
        return []  # The patch tool rejects these envelopes itself.
    update = ("*** Update File: ", "*** Move to: ")
    prefixes = ("*** Add File: ", "*** Delete File: ") + update
    paths, in_update = [], False
    for line in lines:
        # Inside an update hunk a leading space marks a context line.
        text = line.rstrip() if in_update else line.strip()
        for prefix in prefixes:
            if text.startswith(prefix) and text[len(prefix):]:
                # Match the installed tool's path normalization, not hunk content.
                paths.append(text[len(prefix):].replace("\t", "").replace("\r", ""))
                in_update = prefix in update
    return list(dict.fromkeys(paths))


def check(data):
    tool = data.get("tool_name")
    command = (data.get("tool_input") or {}).get("command")
    if not isinstance(command, str):
        return None
    output = {"hookEventName": "PreToolUse"}
    if tool == "Bash":
        git = load_guard("git-destructive-guard")
        reason = git.check(data)
        if reason:
            output.update(permissionDecision="deny",
                          permissionDecisionReason=reason.replace(git.ESCAPE, CODEX_ESCAPE))
        elif (reason := load_guard("headless-fixer-guard").check(data)):
            output.update(permissionDecision="deny", permissionDecisionReason=reason)
        else:
            warning = load_guard("prose-grep-warn").check(data)
            if warning:
                output["additionalContext"] = warning
    elif tool == "apply_patch":
        running = load_guard("running-script-guard")
        cwd = data.get("cwd") or os.getcwd()
        paths = [os.path.join(cwd, p) for p in patch_paths(command)]
        paths = [p for p in paths if os.path.isfile(p) and running.is_shell_script(p)]
        if not paths:
            return None
        # One process snapshot per patch, rather than spawning ps per file.
        ps = subprocess.run(["ps", "-Awwo", "pid=,args="], capture_output=True,
                            text=True, timeout=running.PS_TIMEOUT)
        if ps.returncode != 0:
            return None
        for path in paths:
            reason = running.check({"tool_name": "Edit", "cwd": cwd,
                                    "tool_input": {"file_path": path}}, ps_output=ps.stdout)
            if reason:
                output.update(permissionDecision="deny", permissionDecisionReason=reason)
                break
    return {"hookSpecificOutput": output} if len(output) > 1 else None


def main():
    try:
        result = check(json.load(sys.stdin))
        if result:
            print(json.dumps(result))
    except Exception:
        # Same fail-open policy as the shared checks; diagnostics aren't a deny.
        print("Codex guard could not inspect this call; protection unavailable.", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
