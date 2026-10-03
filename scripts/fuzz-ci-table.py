#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Execute ci.yml's actual fuzz filter with a deterministic git fixture.

The fake implements the git operations used by the filter, including quiet
diff's 0/1/error statuses and pathspec selection. It never contacts origin.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap


def main():
    workflow = Path(".github/workflows/ci.yml").read_text()
    step = workflow.split("  fuzz:\n", 1)[1].split("      - id: filter\n", 1)[1]
    script = textwrap.dedent(step.split("        run: |\n", 1)[1].split("      - name:", 1)[0])
    failures = 0
    # Fixtures supply BASE_SHA themselves; pin the Actions binding separately.
    header = step.split("        run: |\n", 1)[0]
    env_ok = "        env:\n          BASE_SHA: ${{ github.event.merge_group.base_sha }}\n" in header
    print(f"{'PASS' if env_ok else 'FAIL'}  ci-filter-queue-base-env")
    failures += int(not env_ok)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        git = root / "git"
        git.write_text('''#!/usr/bin/env python3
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
elif args[:2] == ["diff", "--name-only"]:
    for name in case["changed"]:
        # Git quotes paths containing control characters or non-ASCII bytes.
        print(json.dumps(name) if any(ord(c) < 32 or ord(c) > 126 for c in name) else name)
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
''')
        git.chmod(0o755)

        def row(name, want, changed=(), event="pull_request", base_sha="", logged=None, **options):
            nonlocal failures
            fixture = root / "case.json"
            output = root / "output"
            calls = root / "calls"
            fixture.write_text(json.dumps(dict(changed=changed, **options)))
            output.write_text("")
            calls.write_text("")
            source = script.replace("${{ github.event_name }}", event).replace(
                "${{ github.event.before }}", options.get("before", "base"))
            env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
                       FILTER_CASE=str(fixture), FILTER_LOG=str(calls), GITHUB_OUTPUT=str(output),
                       BASE_SHA=base_sha)
            result = subprocess.run(["bash", "-c", source], env=env, capture_output=True, text=True)
            ok = result.returncode == 0 and output.read_text() == f"run={str(want).lower()}\n"
            if logged is not None and logged not in calls.read_text().splitlines():
                ok = False
                print(f"    expected git call {logged!r} in {calls.read_text().splitlines()}")
            print(f"{'PASS' if ok else 'FAIL'}  ci-filter-{name}")
            if not ok:
                failures += 1
                print(f"    exit={result.returncode}, output={output.read_text()!r}")
                print(result.stderr)

        row("docs-only", False, ["docs/example.md"])
        row("broker", True, ["crates/proxenos-ssh-agent-broker/src/tbs.rs"])
        row("large-diff-early-match", True,
            ["crates/proxenos-ssh-agent-broker/src/tbs.rs"] +
            [f"docs/long-unrelated-path-{i:06d}.md" for i in range(12000)])
        row("quoted-path", True, ["crates/proxenos-ssh-agent-broker/tests/λ\nseed"])
        for path in ["crates/proxenos-grants/src/lib.rs", "crates/proxenos-mesh-cert/src/lib.rs",
                     "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml",
                     "scripts/fuzz.sh", "scripts/fuzz-sh-table.sh", "scripts/fuzz-ci-table.py",
                     "panoptest.toml", ".github/workflows/ci.yml", ".github/workflows/fuzz-explore.yml"]:
            row("path-" + path, True, [path])
        row("diff-error", True, fail="diff")
        row("parent-error", True, fail="rev-parse")
        row("not-merge", True, merge=False)
        row("push-docs", False, ["docs/example.md"], event="push")
        row("push-broker", True, ["crates/proxenos-ssh-agent-broker/src/lib.rs"], event="push")
        row("new-ref", True, event="push", before="0" * 40)
        row("fetch-error", True, event="push", fail="fetch")
        row("manual", True, event="workflow_dispatch")
        # The queue's base is the payload's, never assumed to be HEAD^1 ("base").
        queue = dict(event="merge_group", base_sha="queuebase", want_base="queuebase")
        row("queue-docs", False, ["docs/example.md"], **queue)
        row("queue-broker", True, ["crates/proxenos-ssh-agent-broker/src/lib.rs"], **queue)
        row("queue-base-fetched", False, ["docs/example.md"], local_base=False,
            logged="fetch -q --no-tags --depth=1 origin queuebase", **queue)
        row("queue-fetch-error", True, ["docs/example.md"], local_base=False, fail="fetch", **queue)
        row("queue-empty-base", True, ["docs/example.md"], event="merge_group")
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
