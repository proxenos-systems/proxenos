#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Refuse a GitHub Actions `uses:` that is not pinned to a full commit SHA.

A tag (`@v5`) can be moved by its owner under every lane that names it, so
every remote action and reusable workflow under `.github/` is pinned to a
40-hex commit with its tag kept as a `# vN` comment. A local action is
pinned by the commit that contains it, but only under `./.github/`, the tree
this check reads, so its own `uses:` are checked too; a remote ref to this
repository is refused for the same reason. No file is exempt.

Two readings of every *.yml / *.yaml under `.github/`, and both must agree:
- **Structural** (PyYAML's composer): every mapping key whose value is `uses`,
  however YAML spells it (explicit `? key`, anchor, tag, block scalar,
  escape, flow mapping), must map to a pinned ref. This is what the runner
  reads.
- **Line**: every non-comment line where `uses` appears as a key (after `- `,
  `{` or `,`, bare or quoted, any case) must be exactly
  `uses: owner/repo[/path]@<40-hex> # vN` or `uses: ./.github/...`. This is
  the only reading that sees the `# vN` comment.
The two must find `uses` keys on the same lines. A key only the parser sees
(an exotic spelling) or text only the line scan sees (a `uses:` inside a
`run:` script) is refused, so neither reading can be read past. A file that
does not parse, a symlink under `.github/`, a `.YML`-style extension or a
`.GitHub/` directory (which a case-insensitive runner filesystem still finds), a missing PyYAML, and a tree with
no `uses:` at all (the scan looked in the wrong place) all fail.

    python3 scripts/check-action-pins.py          # the tree
    python3 scripts/check-action-pins.py --test   # fixtures, both directions
"""
from pathlib import Path
import re
import sys
import tempfile

try:
    import yaml
except ImportError:
    yaml = None

ROOT = Path(__file__).resolve().parent.parent

KEY = re.compile(r"""(?:^|[\s{,])["']?uses["']?\s*:""", re.IGNORECASE)
REMOTE = r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_./-]+)?@[0-9a-f]{40}"
LOCAL = r"\./\.github/[A-Za-z0-9_./-]+"
REF = re.compile(rf"(?:{REMOTE}|{LOCAL})")
LINE = re.compile(
    rf"""^\s*(?:-\s+)?uses\s*:\s*(?P<q>["']?)"""
    rf"""(?:{REMOTE}(?P=q)\s+#\s*v\d+[0-9A-Za-z.+-]*|{LOCAL}(?P=q)(?:\s+#.*)?)\s*$""")


# This repository's own actions are named `./.github/...`: a remote ref to
# them at a SHA would run a composite the check never reads.
SELF = re.compile(r"proxenos-systems/proxenos(?:/|@)", re.IGNORECASE)


def pinned_ref(value):
    return (isinstance(value, str) and REF.fullmatch(value) is not None
            and ".." not in value.split("/") and not SELF.match(value))


def structural_uses(text):
    """{line: value or None} for every mapping key that composes to `uses`."""
    found, seen = {}, set()
    stack = list(yaml.compose_all(text, Loader=yaml.SafeLoader))
    while stack:
        node = stack.pop()
        if node is None or id(node) in seen:
            continue
        seen.add(id(node))
        if isinstance(node, yaml.MappingNode):
            for k, v in node.value:
                if isinstance(k, yaml.ScalarNode) and k.value.lower() == "uses":
                    found[k.start_mark.line + 1] = (
                        v.value if isinstance(v, yaml.ScalarNode) else None)
                stack += [k, v]
        elif isinstance(node, yaml.SequenceNode):
            stack += node.value
    return found


def check(root):
    """Return (uses_found, refusals) for every *.yml / *.yaml under root/.github."""
    if yaml is None:
        return 0, ["PyYAML is not importable: install python3-yaml (apt) or pyyaml"]
    found, refusals = 0, []
    # A case-insensitive runner (macOS, Windows) merges `.GitHub/` into
    # `.github/` at checkout, so a `./.github/...` ref can reach a file the
    # exact-case scan below never reads.
    for entry in root.iterdir():
        if entry.name.casefold() == ".github" and entry.name != ".github":
            refusals.append(f"{entry.name}/: spell the directory `.github`")
    paths = sorted((root / ".github").rglob("*"))
    for path in paths:
        if path.is_symlink():
            refusals.append(f"{path.relative_to(root)}: symlink under .github/ is not scanned")
        elif path.suffix.lower() in (".yml", ".yaml") and path.suffix not in (".yml", ".yaml"):
            # A case-insensitive filesystem (macOS, Windows runners) finds
            # `action.YML` where the runner asks for `action.yml`.
            refusals.append(f"{path.relative_to(root)}: spell the extension .yml or .yaml")
    for path in (p for p in paths if p.suffix.lower() in (".yml", ".yaml") and p.is_file()):
        rel = path.relative_to(root)
        text = path.read_text(encoding="utf-8")
        try:
            parsed = structural_uses(text)
        except yaml.YAMLError as e:
            refusals.append(f"{rel}: does not parse as YAML: {str(e).splitlines()[0]}")
            continue
        lines = text.splitlines()
        scanned = set()
        for n, line in enumerate(lines, 1):
            if line.lstrip().startswith("#") or not KEY.search(line):
                continue
            scanned.add(n)
            # Key-ness first: a `uses:` in a script or a trailing comment has
            # nothing to pin, so the pin-format message would mislead.
            if n not in parsed:
                refusals.append(f"{rel}:{n}: `uses:` text that is not a `uses` key "
                                f"(inside a script or comment?): {line.strip()}")
            elif not LINE.match(line):
                refusals.append(f"{rel}:{n}: not `owner/repo@<40-hex sha> # vN` "
                                f"or `./.github/...`: {line.strip()}")
        for n, value in sorted(parsed.items()):
            found += 1
            where = f"{rel}:{n}: {lines[n - 1].strip()}"
            if not pinned_ref(value):
                refusals.append(f"{where} — `uses` value {value!r} is not SHA-pinned")
            elif n not in scanned:
                refusals.append(f"{where} — a `uses` key the line scan cannot read; "
                                f"write it as `uses: owner/repo@<sha> # vN`")
    if found == 0:
        refusals.append(f"no `uses:` found under {root / '.github'}: wrong root?")
    return found, refusals


SHA = "fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09"
STEP = f"      - uses: actions/checkout@{SHA} # v5\n"
# (name, steps text, passes?)
CASES = [
    ("pinned step", STEP, True),
    ("pinned, no dash", f"      - name: x\n        uses: taiki-e/install-action@{SHA} # v2\n", True),
    ("pinned, double-quoted", f'      - uses: "actions/checkout@{SHA}" # v5\n', True),
    ("pinned, single-quoted", f"      - uses: 'actions/checkout@{SHA}' # v5.0.1\n", True),
    ("pinned sub-path", f"      - uses: actions/cache/restore@{SHA} # v4\n", True),
    ("local action under .github", "      - uses: ./.github/actions/setup\n", True),
    ("comment-only lines", "  # uses: actions/checkout@v5\n      # - uses: x@v1\n", True),
    ("prose word, not a key", "      - name: Build what the app uses\n", True),
    ("ternary in a script",
     "      - run: |\n          x = a\n            ? b\n            : c\n", True),
    ("tag", "      - uses: actions/checkout@v5\n", False),
    ("tag, double-quoted", '      - uses: "actions/checkout@v5"\n', False),
    ("quoted key", "      - 'uses': actions/checkout@v5\n", False),
    ("quoted key, pinned (comment unseen by the line rule)",
     f"      - 'uses': actions/checkout@{SHA} # v5\n", False),
    ("upper-case key", "      - Uses: actions/checkout@v5\n", False),
    ("branch", "      - uses: actions/checkout@main\n", False),
    ("short sha", "      - uses: actions/checkout@fbc6f39 # v5\n", False),
    ("upper-case sha", f"      - uses: actions/checkout@{SHA.upper()} # v5\n", False),
    ("sha without comment", f"      - uses: actions/checkout@{SHA}\n", False),
    ("sha with a non-version comment", f"      - uses: actions/checkout@{SHA} # latest\n", False),
    ("41-hex ref", f"      - uses: actions/checkout@{SHA}0 # v5\n", False),
    ("local action outside .github", "      - uses: ./tools/setup\n", False),
    ("local action escaping .github", "      - uses: ./.github/../tools/setup\n", False),
    ("local action escaping by backslash",
     "      - uses: ./.github/x\\..\\..\\tools\\setup\n", False),
    ("this repo by remote ref",
     f"      - uses: proxenos-systems/proxenos/tools/setup@{SHA} # v1\n", False),
    ("this repo by remote ref, other case",
     f"      - uses: Proxenos-Systems/Proxenos/.github/actions/x@{SHA} # v1\n", False),
    ("flow mapping", f"      - {{name: co, uses: actions/checkout@{SHA}}} # v5\n", False),
    ("block scalar value", "      - uses: >-\n          actions/checkout@v5\n", False),
    ("empty value, next line", "      - uses:\n          actions/checkout@v5\n", False),
    ("alias value", f"      - uses: *co\n", False),
    ("tagged value", f"      - uses: !!str actions/checkout@{SHA} # v5\n", False),
    ("docker image", "      - uses: docker://alpine:3.20\n", False),
    ("echoed in a run script", '      - run: echo "uses: actions/checkout@v5"\n', False),
    ("pinned text inside a run script",
     f"      - run: |\n          uses: actions/checkout@{SHA} # v5\n", False),
    ("explicit key", "      - ? uses\n        : actions/checkout@v5\n", False),
    ("explicit key, pinned value", f"      - ? uses\n        : actions/checkout@{SHA}\n", False),
    ("explicit key, tagged", "      - ? !!str uses\n        : actions/checkout@v5\n", False),
    ("explicit key, anchored", "      - ? &k uses\n        : actions/checkout@v5\n", False),
    ("explicit key, block scalar", "      - ? |-\n          uses\n        : actions/checkout@v5\n",
     False),
    ("explicit key, escaped", '      - ? "\\x75ses"\n        : actions/checkout@v5\n', False),
    ("explicit key after a comment",
     "      - ? # c\n          uses\n        : actions/checkout@v5\n", False),
    ("escaped quoted key", '      - "\\x75ses": actions/checkout@v5\n', False),
    ("anchored key", "      - &k uses: actions/checkout@v5\n", False),
    ("does not parse", "      - uses: [\n", False),
]


def self_test():
    if yaml is None:
        # Every passing fixture would fail on the same cause; say it once.
        print(f"FAIL {check(ROOT)[1][0]}")
        return False
    failures = rows = 0

    def row(ok, name, detail=""):
        nonlocal failures, rows
        rows += 1
        failures += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {name}{detail}")

    def tree(tmp, name, files):
        root = Path(tmp) / name
        for rel, text in files.items():
            (root / rel).parent.mkdir(parents=True, exist_ok=True)
            (root / rel).write_text(text, encoding="utf-8")
        return root

    head = "on: push\njobs:\n  j:\n    runs-on: x\n    steps:\n"
    with tempfile.TemporaryDirectory() as tmp:
        for i, (name, text, passes) in enumerate(CASES):
            # Every case sits beside a pinned step: one good line never masks a
            # bad one, and the comment/prose cases are not refused as "no uses".
            root = tree(tmp, str(i), {".github/workflows/w.yml": head + STEP + text})
            _, refusals = check(root)
            ok = (not refusals) == passes
            row(ok, f"{name}: {'passes' if passes else 'refused'}",
                "" if ok else f" — got {refusals or 'no refusal'}")

        reusable = tree(tmp, "reusable", {".github/workflows/w.yml":
                        f"on: push\njobs:\n  j:\n    uses: o/r/.github/workflows/b.yml@{SHA} # v1\n"})
        row(not check(reusable)[1], "pinned reusable workflow: passes")
        tagged = tree(tmp, "tagged", {".github/workflows/w.yml":
                      "on: push\njobs:\n  j:\n    uses: o/r/.github/workflows/b.yml@v1\n"})
        row(bool(check(tagged)[1]), "tagged reusable workflow: refused")
        empty = tree(tmp, "empty", {".github/workflows/w.yml": "on: push\n"})
        row(bool(check(empty)[1]), "no uses at all: refused")
        nested = tree(tmp, "nested", {
            ".github/workflows/w.yml": head + STEP,
            ".github/actions/setup/action.yaml":
                "runs:\n  using: composite\n  steps:\n    - uses: actions/checkout@v5\n"})
        row(bool(check(nested)[1]), "unpinned composite action.yaml under .github/actions: refused")
        upper = tree(tmp, "upper", {
            ".github/workflows/w.yml": head + STEP,
            ".github/actions/setup/action.YML":
                f"runs:\n  using: composite\n  steps:\n    - uses: actions/checkout@{SHA} # v5\n"})
        row(bool(check(upper)[1]), "upper-case .YML extension, even pinned: refused")
        # `.GitHub/` is created first, so a case-insensitive host (macOS)
        # files `.github/workflows` under it too; either way the root lists
        # a mis-cased directory.
        cased = tree(tmp, "cased", {".GitHub/actions/x/action.yml":
                     "runs:\n  using: composite\n  steps:\n    - uses: actions/checkout@v5\n"})
        tree(tmp, "cased", {".github/workflows/w.yml":
                            head + STEP + "      - uses: ./.github/actions/x\n"})
        row(any(r.startswith(".GitHub/") for r in check(cased)[1]),
            "mis-cased .GitHub directory: refused")
        linked = tree(tmp, "linked", {".github/workflows/w.yml": head + STEP,
                                      "tools/setup/action.yml": "runs:\n  using: composite\n"})
        (linked / ".github/actions").mkdir()
        (linked / ".github/actions/setup").symlink_to(linked / "tools/setup")
        row(bool(check(linked)[1]), "symlink under .github: refused")

    print(f"{'FAILED' if failures else 'ok'}: {failures} failing row(s) of {rows}")
    return failures == 0


def main():
    if sys.argv[1:] == ["--test"]:
        sys.exit(0 if self_test() else 1)
    if sys.argv[1:]:
        sys.exit("usage: check-action-pins.py [--test]")
    found, refusals = check(ROOT)
    for r in refusals:
        print(r)
    if refusals:
        print(f"FAILED: {len(refusals)} refusal(s) ({found} `uses` found); "
              f"pin as `uses: owner/repo@<40-hex sha> # vN`")
        sys.exit(1)
    print(f"ok: all {found} `uses:` under .github/ are SHA-pinned")


if __name__ == "__main__":
    main()
