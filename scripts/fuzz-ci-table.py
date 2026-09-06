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
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        git = root / "git"
        git.write_text('''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
case = json.loads(Path(os.environ["FILTER_CASE"]).read_text())
args = sys.argv[1:]
if args[0] == case.get("fail"):
    sys.exit(128)
if args == ["rev-list", "--parents", "-n1", "HEAD"]:
    print("head base branch" if case.get("merge", True) else "head base")
elif args == ["rev-parse", "HEAD^1"]:
    print("base")
elif args[:2] == ["fetch", "-q"]:
    pass
elif args[:2] == ["diff", "--name-only"]:
    for name in case["changed"]:
        # Git quotes paths containing control characters or non-ASCII bytes.
        print(json.dumps(name) if any(ord(c) < 32 or ord(c) > 126 for c in name) else name)
elif args[:2] == ["diff", "--quiet"] and args[3:5] == ["HEAD", "--"]:
    paths = args[5:]
    sys.exit(int(any(name == p or name.startswith(p.rstrip("/") + "/")
                     for name in case["changed"] for p in paths)))
else:
    print("unexpected git call: " + repr(args), file=sys.stderr)
    sys.exit(99)
''')
        git.chmod(0o755)

        def row(name, want, changed=(), event="pull_request", **options):
            nonlocal failures
            fixture = root / "case.json"
            output = root / "output"
            fixture.write_text(json.dumps(dict(changed=changed, **options)))
            output.write_text("")
            source = script.replace("${{ github.event_name }}", event).replace(
                "${{ github.event.before }}", options.get("before", "base"))
            env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
                       FILTER_CASE=str(fixture), GITHUB_OUTPUT=str(output))
            result = subprocess.run(["bash", "-c", source], env=env, capture_output=True, text=True)
            ok = result.returncode == 0 and output.read_text() == f"run={str(want).lower()}\n"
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
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
