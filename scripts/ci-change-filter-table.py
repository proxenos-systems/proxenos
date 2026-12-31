#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Execute scripts/ci-change-filter.sh, and each ci.yml lane's actual filter
step, with a deterministic git fixture.

The fake implements the git operations used by the filter, including quiet
diff's 0/1/error statuses and pathspec selection. It never contacts origin.
Each filtered lane's step is run as written in ci.yml (its env bindings are
pinned separately, since the fixture supplies them), so a path dropped from a
lane's list fails that path's row.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap

FILTER_ENV = (
    "        env:\n"
    "          EVENT: ${{ github.event_name }}\n"
    "          BEFORE: ${{ github.event.before }}\n"
    "          BASE_SHA: ${{ github.event.merge_group.base_sha }}\n"
)

# Every path each lane's filter must watch: one row per path.
LANES = {
    "fuzz": ["crates/proxenos-ssh-agent-broker/src/tbs.rs", "crates/proxenos-grants/src/lib.rs",
             "crates/proxenos-mesh-cert/src/lib.rs", "Cargo.toml", "Cargo.lock",
             "rust-toolchain.toml", ".cargo/config.toml", "scripts/fuzz.sh",
             "scripts/fuzz-sh-table.sh", "scripts/fuzz-seed-archive.py", "scripts/ci-change-filter.sh", "panoptest.toml",
             ".github/workflows/ci.yml", ".github/workflows/fuzz-explore.yml"],
    "review-probe": [".github/workflows/claude-code-review.yml", "tools/review/probe-permissions.py",
                     ".claude/settings.json", ".claude/skills/testing/SKILL.md", ".mcp.json"],
    "ios": ["ios/mesh-cert-ffi/src/lib.rs", "ios/ProxenosRoot/ProxenosRootTests/IdentityTests.swift",
            "ios/tools/simulator-tests.sh", "crates/proxenos-grants/src/lib.rs",
            "crates/proxenos-mesh-cert/tests/vectors/root-pub.sec1",
            "crates/proxenos-grants/tests/vectors/grant-approval-render-v1.json",
            "crates/proxenos-daemon/tests/vectors/join-phone-v1.json",
            "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml",
            "scripts/runner-bootstrap-assert-macos.sh", "scripts/ci-sweep-simulators.sh",
            "scripts/ci-change-filter.sh",
            ".github/workflows/ci.yml"],
}

FAKE_GIT = '''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
case = json.loads(Path(os.environ["FILTER_CASE"]).read_text())
args = sys.argv[1:]
with open(os.environ["FILTER_LOG"], "a") as log:
    log.write(" ".join(args) + "\\n")
if args[0] == case.get("fail"):
    sys.exit(128)
if args == ["rev-list", "--parents", "-n1", "HEAD"]:
    print("head base branch" if case.get("merge", True) else "head base")
elif args == ["rev-parse", "HEAD^1"]:
    print("base")
elif args[:3] == ["rev-parse", "-q", "--verify"]:
    sys.exit(0 if case.get("local_base", True) else 1)
elif args[:2] == ["fetch", "-q"]:
    pass
elif args[:2] == ["diff", "--quiet"] and args[3:5] == ["HEAD", "--"]:
    if "want_base" in case and args[2] != case["want_base"]:
        print("diff from " + args[2] + ", not " + case["want_base"], file=sys.stderr)
        sys.exit(99)
    paths = args[5:]
    sys.exit(int(any(name == p or name.startswith(p.rstrip("/") + "/")
                     for name in case["changed"] for p in paths)))
else:
    print("unexpected git call: " + repr(args), file=sys.stderr)
    sys.exit(99)
'''


def lane_step(workflow, job):
    """The lane's `- id: filter` step: (its header up to `run: |`, the dedented script)."""
    step = workflow.split(f"  {job}:\n", 1)[1].split("      - id: filter\n", 1)[1]
    header, body = step.split("        run: |\n", 1)
    return header, textwrap.dedent(body.split("\n      - ", 1)[0])


def main():
    workflow = Path(".github/workflows/ci.yml").read_text()
    failures = 0

    def check(name, ok):
        nonlocal failures
        print(f"{'PASS' if ok else 'FAIL'}  {name}")
        failures += int(not ok)

    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        git = root / "git"
        git.write_text(FAKE_GIT)
        git.chmod(0o755)

        def row(name, want, source, changed=(), event="pull_request", base_sha="", logged=None,
                before="base", **options):
            fixture = root / "case.json"
            output = root / "output"
            calls = root / "calls"
            fixture.write_text(json.dumps(dict(changed=changed, **options)))
            output.write_text("")
            calls.write_text("")
            env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
                       FILTER_CASE=str(fixture), FILTER_LOG=str(calls), GITHUB_OUTPUT=str(output),
                       EVENT=event, BEFORE=before, BASE_SHA=base_sha)
            result = subprocess.run(["bash", "-c", source], env=env, capture_output=True, text=True)
            ok = result.returncode == 0 and output.read_text() == f"run={str(want).lower()}\n"
            if logged is not None and logged not in calls.read_text().splitlines():
                ok = False
                print(f"    expected git call {logged!r} in {calls.read_text().splitlines()}")
            check(f"ci-filter-{name}", ok)
            if not ok:
                print(f"    exit={result.returncode}, output={output.read_text()!r}")
                print(result.stderr)

        # The script's own logic, over one pathspec.
        script = 'scripts/ci-change-filter.sh crates/proxenos-ssh-agent-broker'
        hit = ["crates/proxenos-ssh-agent-broker/src/tbs.rs"]
        row("docs-only", False, script, ["docs/example.md"])
        row("hit", True, script, hit)
        row("large-diff-early-match", True, script,
            hit + [f"docs/long-unrelated-path-{i:06d}.md" for i in range(12000)])
        row("quoted-path", True, script, ["crates/proxenos-ssh-agent-broker/tests/λ\nseed"])
        row("diff-error", True, script, fail="diff")
        row("parent-error", True, script, fail="rev-parse")
        row("not-merge", True, script, merge=False)
        row("push-docs", False, script, ["docs/example.md"], event="push")
        row("push-hit", True, script, hit, event="push")
        row("new-ref", True, script, event="push", before="0" * 40)
        row("no-before", True, script, event="push", before="")
        row("fetch-error", True, script, event="push", fail="fetch")
        row("manual", True, script, event="workflow_dispatch")
        row("no-event", True, script, event="")
        # The queue's base is the payload's, never assumed to be HEAD^1 ("base").
        queue = dict(event="merge_group", base_sha="queuebase", want_base="queuebase")
        row("queue-docs", False, script, ["docs/example.md"], **queue)
        row("queue-hit", True, script, hit, **queue)
        row("queue-base-fetched", False, script, ["docs/example.md"], local_base=False,
            logged="fetch -q --no-tags --depth=1 origin queuebase", **queue)
        row("queue-fetch-error", True, script, ["docs/example.md"], local_base=False, fail="fetch", **queue)
        row("queue-empty-base", True, script, ["docs/example.md"], event="merge_group")
        no_paths = subprocess.run(["bash", "scripts/ci-change-filter.sh"], capture_output=True,
                                  env=dict(os.environ, GITHUB_OUTPUT=str(root / "unused")))
        check("ci-filter-no-pathspec-is-usage", no_paths.returncode == 2)

        # Each lane's step exactly as ci.yml runs it.
        for job, paths in LANES.items():
            header, source = lane_step(workflow, job)
            check(f"{job}-filter-env", FILTER_ENV in header)
            check(f"{job}-filter-no-expression-in-shell", "${{" not in source)
            check(f"{job}-filter-calls-the-script", "scripts/ci-change-filter.sh" in source)
            row(f"{job}-docs-only", False, source, ["docs/example.md"])
            for path in paths:
                row(f"{job}-path-{path}", True, source, [path])
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
