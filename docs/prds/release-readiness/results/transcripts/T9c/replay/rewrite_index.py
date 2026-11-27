#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# SYNTHESIZED arm (c2) of owed t9/52's proof. Rewrites, in each logged Read
# of a .review-diffs part, ONLY the `index <a>..<b>` line, from the abbreviated
# hashes the run's writer printed to the full hashes `git diff --full-index`
# gives for that file at that run's range: what a --full-index writer would
# have handed the reader. Every other byte of the messages is kept.
#
# Usage: rewrite_index.py <fixed report.py> <msgs.json> <git dir> <base> <sha> <workspace> <out.json> <flat-before> <flat-after>
# The flat files list every tool_result text line as `<msg>.<block>.<line>: text`,
# so `diff` of the two shows exactly the lines this script changed.
import copy, importlib.util, json, os, re, sys

rp, mfile, gitdir, base, sha, ws, out, flat_before, flat_after = sys.argv[1:10]
spec = importlib.util.spec_from_file_location("report", rp)
R = importlib.util.module_from_spec(spec)
spec.loader.exec_module(R)
full = {f: t for _, ps in R.pinned_parts(gitdir, base, sha) for f, t in ps}
diff_dir = os.path.join(ws, R.DIFF_DIR)
INDEX = re.compile(r"^(\s*\d+\t)index ([0-9a-f]+)\.\.([0-9a-f]+)(.*)$")
FULL_INDEX = re.compile(r"(?m)^index ([0-9a-f]{40})\.\.([0-9a-f]{40})(.*)$")

msgs = json.load(open(mfile))
new = copy.deepcopy(msgs)
uses, changed = {}, []


def rewrite(text, fname):
    m_full = FULL_INDEX.search(full[fname])
    lines = text.split("\n")
    hits = 0
    for i, line in enumerate(lines):
        m = INDEX.match(line)
        if not m:
            continue
        a, b, rest = m.group(2), m.group(3), m.group(4)
        fa, fb, frest = m_full.groups()
        # The abbreviated hashes must be prefixes of the full ones, and the
        # rest of the line identical: otherwise this is not that part's line.
        assert fa.startswith(a) and fb.startswith(b) and rest == frest, (fname, line)
        lines[i] = f"{m.group(1)}index {fa}..{fb}{frest}"
        hits += 1
    assert hits <= 1, (fname, hits)
    return "\n".join(lines), hits


for k, m in enumerate(new):
    blocks = (m.get("message") or {}).get("content") if isinstance(m.get("message"), dict) else None
    for b in blocks if isinstance(blocks, list) else []:
        if not isinstance(b, dict):
            continue
        if b.get("type") == "tool_use":
            uses[b.get("id")] = b
        if b.get("type") != "tool_result":
            continue
        u = uses.get(b.get("tool_use_id")) or {}
        path = (u.get("input") or {}).get("file_path")
        if u.get("name") != "Read" or not isinstance(path, str) or os.path.dirname(os.path.normpath(path)) != diff_dir:
            continue
        fname = os.path.basename(path)
        if fname not in full:
            continue
        c = b.get("content")
        hits = 0
        if isinstance(c, str):
            b["content"], hits = rewrite(c, fname)
        else:
            for x in c:
                if isinstance(x, dict) and isinstance(x.get("text"), str):
                    x["text"], h = rewrite(x["text"], fname)
                    hits += h
        changed.append((k, fname, hits))

json.dump(new, open(out, "w"), indent=1)


def flat(ms, path):
    with open(path, "w") as f:
        for k, m in enumerate(ms):
            blocks = (m.get("message") or {}).get("content") if isinstance(m.get("message"), dict) else None
            for j, b in enumerate(blocks if isinstance(blocks, list) else []):
                if not isinstance(b, dict) or b.get("type") != "tool_result":
                    continue
                c = b.get("content")
                text = c if isinstance(c, str) else "\n".join(x.get("text", "") for x in c if isinstance(x, dict))
                for n, line in enumerate(text.split("\n"), 1):
                    f.write(f"{k}.{j}.{n}: {line}\n")


flat(msgs, flat_before)
flat(new, flat_after)


# Outside the tool_result texts, nothing changed.
def strip(ms):
    ms = copy.deepcopy(ms)
    for m in ms:
        blocks = (m.get("message") or {}).get("content") if isinstance(m.get("message"), dict) else None
        for b in blocks if isinstance(blocks, list) else []:
            if isinstance(b, dict) and b.get("type") == "tool_result":
                b["content"] = None
    return ms


assert strip(msgs) == strip(new)
print(f"Reads of parts seen: {len(changed)}; index lines rewritten: {sum(h for _, _, h in changed)}")
for k, fname, hits in changed:
    print(f"  message {k}: {fname}: {hits} line(s)")
