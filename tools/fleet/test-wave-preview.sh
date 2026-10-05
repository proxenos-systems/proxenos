#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for wave-preview's classes and exit codes. A mktemp fixture
# repo (its own origin, its own git config) carries a stub tracker.mjs whose
# `index` regenerates the README blocks from the docs on disk and whose `lint`
# refuses a stale block or a conflict marker; `gh` is PATH-shimmed to the two
# reads the tool may make (anything else is a loud failure), and the remote
# gate is the WAVE_PREVIEW_REMOTE_GATE seam, which records FLEET_SYNC_ROOT,
# its args and its cwd. Each row is one way the preview could mislead: a
# conflict classed MECHANICAL that is not, an eject that drops the rest of the
# wave, a red that reports green, a busy box that reports a verdict, a PR the
# queue cannot take that the preview accepts. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/wave-preview-test.XXXXXX")"
trap 'find "$tmp" -depth -delete' EXIT
tmp="$(cd "$tmp" && pwd -P)"
mkdir -p "$tmp/bin" "$tmp/gh" "$tmp/rows"

unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
export GIT_CONFIG_GLOBAL="$tmp/gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_ATTR_NOSYSTEM=1
real_git="$(command -v git)"
git config --global core.attributesFile /dev/null
git config --global user.name 'wave-preview test'
git config --global user.email 'test@example.invalid'
git config --global commit.gpgsign false
git config --global init.defaultBranch main
git config --global advice.detachedHead false

# --- fakes -------------------------------------------------------------------

# gh: exactly the two reads; the PR's state file is
# "state<TAB>isDraft<TAB>baseRefName<TAB>headRefOid<TAB>title", and a `.now`
# file is the head the end-of-run read sees (the head moved).
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
echo "$*" >>"$FAKE_GH_LOG"
if [ "$(pwd -P)" != "$FAKE_GH_REPO_ROOT" ]; then
  echo "fake gh: read ran outside the tool's repository" >&2
  exit 98
fi
case "$*" in
  'pr view '[0-9]*' --json state,isDraft,baseRefName,headRefOid,title --jq '*)
    cat "$FAKE_GH_STATE/$3" ;;
  'pr view '[0-9]*' --json headRefOid --jq .headRefOid')
    if [ -e "$FAKE_GH_STATE/$3.now" ]; then cat "$FAKE_GH_STATE/$3.now"
    else cut -f4 "$FAKE_GH_STATE/$3"; fi ;;
  *) echo "fake gh: unexpected call: $*" | tee -a "$FAKE_GH_LOG.unexpected" >&2; exit 99 ;;
esac
EOF
cat >"$tmp/bin/fake-remote-gate" <<'EOF'
#!/usr/bin/env bash
{ echo "FLEET_SYNC_ROOT=${FLEET_SYNC_ROOT:-}"; echo "args=$*"; echo "pwd=$(pwd -P)"; } >"$FAKE_GATE_LOG"
if [ -n "${FAKE_GATE_SIGNAL:-}" ]; then kill -"$FAKE_GATE_SIGNAL" "$(cat "$FAKE_PREVIEW_PID_FILE")"; fi
if [ "${FAKE_GATE_LOCK:-0}" = 1 ]; then git -C "$FLEET_SYNC_ROOT" worktree lock "$FLEET_SYNC_ROOT"; fi
exit "${FAKE_GATE_EXIT:-0}"
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/fake-remote-gate"

# Add per-worktree config immediately after creation, so a guard accidentally
# querying the main checkout would miss this configured driver.
cat >"$tmp/bin/git" <<'EOF'
#!/usr/bin/env bash
for arg in "$@"; do
  if [ "$arg" = check-attr ] && [ "${FAKE_ATTRIBUTE_READ_FAILURE:-0}" = 1 ]; then
    echo 'fake git: attribute read failed' >&2
    exit 9
  fi
done
"$REAL_GIT" "$@"
st=$?
if [ "$st" = 0 ] && [ "${FAKE_NEW_WORKTREE_DRIVER:-0}" = 1 ] &&
  [ "${3:-}" = worktree ] && [ "${4:-}" = add ]; then
  "$REAL_GIT" -C "$7" config --worktree merge.review-worktree.driver true || exit $?
fi
if [ "$st" = 0 ] && [ -n "${FAKE_REMOVE_SIGNAL:-}" ] &&
  [ "${3:-}" = worktree ] && [ "${4:-}" = remove ]; then
  kill -"$FAKE_REMOVE_SIGNAL" "$PPID"
fi
exit "$st"
EOF
chmod +x "$tmp/bin/git"

# --- fixture repo --------------------------------------------------------------

repo="$tmp/repo"
git init -q --bare "$tmp/origin.git"
git init -q "$repo"
git -C "$repo" remote add origin "$tmp/origin.git"
printf '%s\n' tools/fleet/wave-preview .claude/ >>"$repo/.git/info/exclude"
mkdir -p "$repo/tools/fleet" "$repo/tools/tracker" "$repo/tools/evidence" "$repo/scripts" \
  "$repo/docs/future" "$repo/docs/decisions" "$repo/src"
cp "$here/wave-preview" "$repo/tools/fleet/wave-preview"

cat >"$repo/tools/tracker/tracker.mjs" <<'EOF'
// Stub: `index` renders one row per NNNN-*.md between the markers; `lint`
// refuses a stale block, a conflict marker, or a LINT_RED file.
import { readdirSync, readFileSync, writeFileSync, appendFileSync, existsSync } from 'node:fs';
const B = '<!-- tracker:index:begin -->', E = '<!-- tracker:index:end -->';
const cmd = process.argv[2];
if (process.env.TRACKER_STUB_LOG) appendFileSync(process.env.TRACKER_STUB_LOG, `${cmd}\n`);
const render = (d) => [B, '| doc |', '|---|',
  ...readdirSync(d).filter((f) => /^\d{4}-.*\.md$/.test(f)).sort().map((f) => `| ${f} |`), E].join('\n');
let bad = 0;
for (const d of ['docs/future', 'docs/decisions']) {
  const p = `${d}/README.md`, cur = readFileSync(p, 'utf8');
  const b = cur.indexOf(B), e = cur.indexOf(E);
  const next = cur.slice(0, b) + render(d) + cur.slice(e + E.length);
  if (cmd === 'index') {
    if (next !== cur) writeFileSync(p, next);
    console.log(`${p}: ${next !== cur ? 'regenerated' : 'unchanged'}`);
  } else if (cmd === 'lint') {
    if (/^(<<<<<<<|>>>>>>>)/m.test(cur)) { console.log(`${p}: conflict markers`); bad = 1; }
    else if (next !== cur) { console.log(`${p}: stale index`); bad = 1; }
  }
}
if (cmd === 'index') process.exit(Number(process.env.TRACKER_STUB_INDEX_EXIT || 0));
if (cmd === 'lint') {
  if (existsSync('LINT_RED')) { console.log('LINT_RED present'); bad = 1; }
  console.log(bad ? 'stub lint: findings' : 'stub lint OK');
  process.exit(bad);
}
EOF
echo "console.log('stub evidence OK'); process.exit(Number(process.env.EVIDENCE_STUB_EXIT || 0));" >"$repo/tools/evidence/evidence.mjs"
cat >"$repo/scripts/gate.sh" <<'EOF'
#!/usr/bin/env bash
echo "pwd=$(pwd -P) args=$*" >"${FAKE_LOCAL_GATE_LOG:-/dev/null}"
exit "${FAKE_LOCAL_GATE_EXIT:-0}"
EOF
chmod +x "$repo/scripts/gate.sh"
printf '# Changelog\n\n## Unreleased\n\n### Added\n\n### Fixed\n\n- old entry\n\n## 0.1.0\n\n- first\n' \
  >"$repo/CHANGELOG.md"
printf 'one\ntwo\nthree\n' >"$repo/src/a.txt"
echo '# 0001 a' >"$repo/docs/future/0001-a.md"
echo '# 0001 x' >"$repo/docs/decisions/0001-x.md"
for d in future decisions; do
  printf '# %s\n\nProse line.\n\n<!-- tracker:index:begin -->\n<!-- tracker:index:end -->\n\nTrailing prose.\n' \
    "$d" >"$repo/docs/$d/README.md"
done
(cd "$repo" && node tools/tracker/tracker.mjs index >/dev/null)
git -C "$repo" add -A
git -C "$repo" commit -q -m base
git -C "$repo" push -q origin main
base="$(git -C "$repo" rev-parse HEAD)"

# mkpr <n> <state> <isDraft> <baseRefName> <edit>: a PR head off main, pushed
# to refs/pull/<n>/head, with its gh state file.
mkpr() {
  git -C "$repo" checkout -q -b "pr$1" "$base"
  (cd "$repo" && eval "$5")
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "pr $1"
  git -C "$repo" push -q origin "HEAD:refs/pull/$1/head"
  printf '%s\t%s\t%s\t%s\t%s\n' "$2" "$3" "$4" "$(git -C "$repo" rev-parse HEAD)" "PR $1" >"$tmp/gh/$1"
  git -C "$repo" checkout -q main
}
sha() { cut -f4 "$tmp/gh/$1"; }
reindex='node tools/tracker/tracker.mjs index >/dev/null'
line2() { printf 'one\n%s\nthree\n' "$1" >src/a.txt; }
added() { sed -i.bak "s/^### Added\$/### Added\\
\\
- $1/" CHANGELOG.md && rm CHANGELOG.md.bak; }
mkpr 11 OPEN false main 'echo b >src/b.txt'
mkpr 12 OPEN false main 'echo c >src/c.txt'
mkpr 21 OPEN false main 'line2 two-21'
mkpr 22 OPEN false main 'line2 two-22'
mkpr 23 OPEN false main 'echo d >src/d.txt'
mkpr 31 OPEN false main "echo '# 0002 b' >docs/future/0002-b.md && $reindex"
mkpr 32 OPEN false main "echo '# 0003 c' >docs/future/0003-c.md && $reindex"
mkpr 41 OPEN false main "sed -i.bak 's/^Prose line.\$/Prose 41./' docs/future/README.md && rm docs/future/README.md.bak"
mkpr 42 OPEN false main "sed -i.bak 's/^Prose line.\$/Prose 42./' docs/future/README.md && rm docs/future/README.md.bak"
mkpr 51 OPEN false main 'added "feature 51"'
mkpr 52 OPEN false main 'added "feature 52"'
mkpr 61 OPEN false main "sed -i.bak 's/^- old entry\$/- old entry (61)/' CHANGELOG.md && rm CHANGELOG.md.bak"
mkpr 62 OPEN false main "sed -i.bak 's/^- old entry\$/- old entry (62)/' CHANGELOG.md && rm CHANGELOG.md.bak"
mkpr 71 OPEN true main 'echo e >src/e.txt'
mkpr 72 CLOSED false main 'echo f >src/f.txt'
mkpr 73 OPEN false release 'echo g >src/g.txt'
mkpr 81 OPEN false main 'echo red >LINT_RED'
mkpr 91 OPEN false main 'echo h >src/h.txt'
echo 0123456789abcdef0123456789abcdef01234567 >"$tmp/gh/91.now"

# Binary and non-default conflict markers used to pass the union parser without
# a single recognized hunk; committing the working copy then lost their side.
mkpr 101 OPEN false main "printf '\\0ours' >>CHANGELOG.md"
mkpr 102 OPEN false main "printf '\\0theirs' >>CHANGELOG.md"
mkpr 111 OPEN false main "echo 'CHANGELOG.md conflict-marker-size=9' >.gitattributes && sed -i.bak 's/^- old entry$/- old entry (111)/' CHANGELOG.md && rm CHANGELOG.md.bak"
mkpr 112 OPEN false main "echo 'CHANGELOG.md conflict-marker-size=9' >.gitattributes && sed -i.bak 's/^- old entry$/- old entry (112)/' CHANGELOG.md && rm CHANGELOG.md.bak"

# Git emits CRLF conflict markers when the conflicted text uses CRLF. Keep the
# base in a separate PR so both branches really have a CRLF merge base.
mkpr 121 OPEN false main "node -e \"const fs=require('fs');fs.writeFileSync('CHANGELOG.md',fs.readFileSync('CHANGELOG.md','utf8').replace(/\\n/g,'\\r\\n'))\""
original_base="$base"
base="$(sha 121)"
added_crlf() {
  FEATURE="$1" node -e "const fs=require('fs');fs.writeFileSync('CHANGELOG.md',fs.readFileSync('CHANGELOG.md','utf8').replace('### Added\\r\\n','### Added\\r\\n\\r\\n- '+process.env.FEATURE+'\\r\\n'))"
}
mkpr 122 OPEN false main 'added_crlf "feature 122"'
mkpr 123 OPEN false main 'added_crlf "feature 123"'
base="$original_base"

# A literal separator in the diff3 base is content, not the real separator.
# Both sides replace it; the old union accepted an apparently empty base.
mkpr 131 OPEN false main "sed -i.bak 's/^- old entry$/=======/' CHANGELOG.md && rm CHANGELOG.md.bak"
base="$(sha 131)"
mkpr 132 OPEN false main "sed -i.bak 's/^=======$/- replacement 132/' CHANGELOG.md && rm CHANGELOG.md.bak"
mkpr 133 OPEN false main "sed -i.bak 's/^=======$/- replacement 133/' CHANGELOG.md && rm CHANGELOG.md.bak"
base="$original_base"

# A marker-looking content line must not close the index hunk early. The real
# hunk spans the end boundary, which occurs only in its diff3 base.
mkpr 141 OPEN false main "sed -i.bak 's/<!-- tracker:index:end -->/>>>>>>> literal 141/' docs/future/README.md && rm docs/future/README.md.bak"
mkpr 142 OPEN false main "sed -i.bak 's/<!-- tracker:index:end -->/>>>>>>> literal 142/' docs/future/README.md && rm docs/future/README.md.bak"

# A symlink conflict carries three stages too. Following the ours-side link
# would inspect another file's valid index conflict and lose the link change.
mkpr 151 OPEN false main 'rm CHANGELOG.md && ln -s src/a.txt CHANGELOG.md'
base="$(sha 151)"
mkpr 152 OPEN false main "rm CHANGELOG.md && ln -s docs/future/README.md CHANGELOG.md && echo '# 0002 b' >docs/future/0002-b.md && $reindex"
mkpr 153 OPEN false main "rm CHANGELOG.md && ln -s docs/decisions/README.md CHANGELOG.md && echo '# 0003 c' >docs/future/0003-c.md && $reindex"
base="$original_base"

mkpr 161 OPEN false main 'rm tools/evidence/evidence.mjs'

# Birthday-search two actual commit objects with the same seven-digit prefix.
# Both objects exist locally, but the currently fetched PR head is only one.
collision_pins="$(cd "$repo" && node --input-type=module <<'EOF'
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();
const trees = [git('rev-parse', 'pr11^{tree}'), git('rev-parse', 'pr12^{tree}')];
const parent = git('rev-parse', 'main'), seen = new Map();
for (let i = 0; i < 200000; i++) {
  const side = i % 2;
  const body = Buffer.from(`tree ${trees[side]}\nparent ${parent}\nauthor Test <test@example.invalid> 1111111111 +0000\ncommitter Test <test@example.invalid> 1111111111 +0000\n\nnonce ${i}\n`);
  const sha = createHash('sha1').update(`commit ${body.length}\0`).update(body).digest('hex');
  const prefix = sha.slice(0, 7), prev = seen.get(prefix);
  if (prev && prev.side !== side) {
    for (const buf of [prev.body, body]) execFileSync('git', ['hash-object', '-w', '-t', 'commit', '--stdin'], { input: buf });
    console.log(`${prev.sha} ${sha} ${prefix}`);
    process.exit(0);
  }
  seen.set(prefix, { sha, side, body });
}
throw new Error('no abbreviation collision found');
EOF
)"
read -r approved_collision current_collision collision_pin <<<"$collision_pins"
git -C "$repo" push -q origin "$current_collision:refs/pull/171/head"
printf 'OPEN\tfalse\tmain\t%s\tPR 171\n' "$current_collision" >"$tmp/gh/171"
hex_ref=abcdef0
git -C "$repo" branch "$hex_ref" "$(sha 11)"

mkpr 201 OPEN false main 'rm CHANGELOG.md'
base="$(sha 201)"
mkpr 202 OPEN false main "printf '# Changelog\\n\\n- addition 202\\n' >CHANGELOG.md"
mkpr 203 OPEN false main "printf '# Changelog\\n\\n- addition 203\\n' >CHANGELOG.md"
base="$original_base"
mkpr 211 OPEN false main 'rm CHANGELOG.md'
mkpr 212 OPEN false main "sed -i.bak 's/^- old entry$/- replacement 212/' CHANGELOG.md && rm CHANGELOG.md.bak"
mkpr 221 OPEN false main 'git mv src/a.txt src/ours.txt'
mkpr 222 OPEN false main 'git mv src/a.txt src/theirs.txt'
mkpr 241 OPEN false main "node -e \"const fs=require('fs');fs.writeFileSync('CHANGELOG.md',fs.readFileSync('CHANGELOG.md','utf8').replace('### Fixed',Array.from({length:12},(_,i)=>'context '+i).join('\\n')+'\\n\\n### Fixed'))\""
base="$(sha 241)"
mkpr 242 OPEN false main 'added "feature 242"; sed -i.bak "s/^- old entry$/- replacement 242/" CHANGELOG.md && rm CHANGELOG.md.bak'
mkpr 243 OPEN false main 'added "feature 243"; sed -i.bak "s/^- old entry$/- replacement 243/" CHANGELOG.md && rm CHANGELOG.md.bak'
base="$original_base"
mkpr 251 OPEN false main "echo '# 0002 b' >docs/future/0002-b.md && $reindex && node -e \"const fs=require('fs');const p='docs/future/README.md';fs.writeFileSync(p,'<!-- tracker:index:begin -->\\n<!-- tracker:index:end -->\\n'+fs.readFileSync(p,'utf8'))\""
mkpr 252 OPEN false main "echo '# 0003 c' >docs/future/0003-c.md && $reindex && node -e \"const fs=require('fs');const p='docs/future/README.md';fs.writeFileSync(p,'<!-- tracker:index:begin -->\\n<!-- tracker:index:end -->\\n'+fs.readFileSync(p,'utf8'))\""

# A failing pre-merge-commit leaves no unmerged index entries. This also pins
# that the preview does not add --no-verify to its merge command.
mkdir -p "$tmp/hooks"
cat >"$tmp/hooks/pre-merge-commit" <<'EOF'
#!/usr/bin/env bash
exit "${FAKE_PRE_MERGE_EXIT:-0}"
EOF
chmod +x "$tmp/hooks/pre-merge-commit"
git config --global core.hooksPath "$tmp/hooks"

# A binary conflict may leave an ours-side file containing a literal, valid
# diff3 example. Its markers must not be mistaken for Git's conflict output.
binary_example() {
  printf '\n<<<<<<< example\n- literal ours\n||||||| example\n=======\n- literal theirs\n>>>>>>> example\n' >>CHANGELOG.md
}
mkpr 261 OPEN false main "printf '\\0binary ours' >>CHANGELOG.md; binary_example"
mkpr 263 OPEN false main "added 'feature 263'; binary_example"
mkpr 262 OPEN false main "printf '\\0binary theirs' >>CHANGELOG.md; binary_example"
mkpr 271 OPEN false main "echo 'CHANGELOG.md -merge' >.gitattributes; added 'feature 271'; binary_example"
mkpr 272 OPEN false main "echo 'CHANGELOG.md -merge' >.gitattributes; added 'feature 272'; binary_example"

mkpr 281 OPEN false main "printf '\\0' >>CHANGELOG.md; binary_example"
base="$(sha 281)"
remove_nul() {
  node -e "const fs=require('fs');fs.writeFileSync('CHANGELOG.md',Buffer.from([...fs.readFileSync('CHANGELOG.md')].filter(b=>b!==0)))"
}
mkpr 282 OPEN false main 'remove_nul; added "feature 282"'
mkpr 283 OPEN false main 'remove_nul; added "feature 283"'
base="$original_base"

# Merge policy snapshots: unsupported attrs in the base, only in a later head,
# via a nested macro, and targeting a path another PR introduces.
mkpr 301 OPEN false main "echo 'src/a.txt merge=review-keepours' >.gitattributes"
mkpr 302 OPEN false main "echo 'src/a.txt merge=union' >.gitattributes; line2 two-302"
mkpr 303 OPEN false main "printf 'src/a.txt merge=text\\nsrc/b.txt -merge\\nsrc/c.txt merge=binary\\n' >.gitattributes"
mkpr 304 OPEN false main "echo '[attr]review merge=review-keepours' >.gitattributes; echo '*.txt review' >src/.gitattributes"
mkpr 305 OPEN false main "echo 'src/new.txt merge=union' >.gitattributes"
mkpr 306 OPEN false main "printf 'base\\n' >src/new.txt"
base="$(sha 306)"
mkpr 307 OPEN false main "printf 'left\\n' >src/new.txt"
mkpr 308 OPEN false main "printf 'right\\n' >src/new.txt"
base="$original_base"

# --- rows --------------------------------------------------------------------

# run <row> <args...>: the tool from the fixture's main checkout, with the
# preview worktree pinned to .claude/worktrees/<row>.
run() {
  local name="$1" d killer status; shift
  d="$tmp/rows/$name"; mkdir -p "$d/tmp"; : >"$d/gh-calls"
  # Keep the preview in the foreground: background jobs inherit ignored INT,
  # which would make an interrupt regression pass without exercising its trap.
  # The launcher records its PID before exec, and the watchdog bounds each row.
  ( sleep 60; kill "$(cat "$d/preview-pid")" 2>/dev/null ) >/dev/null 2>&1 &
  killer=$!
  (cd "${FAKE_CALLER_DIR:-$repo}" && PATH="$tmp/bin:$PATH" REAL_GIT="$real_git" TMPDIR="$d/tmp" FAKE_GH_REPO_ROOT="$repo" FAKE_GH_STATE="$tmp/gh" FAKE_GH_LOG="$d/gh-calls" \
    FAKE_GATE_LOG="$d/gate" FAKE_GATE_EXIT="${FAKE_GATE_EXIT:-0}" \
    FAKE_PREVIEW_PID_FILE="$d/preview-pid" FAKE_LOCAL_GATE_LOG="$d/local-gate" TRACKER_STUB_LOG="$d/tracker" \
    WAVE_PREVIEW_REMOTE_GATE="$tmp/bin/fake-remote-gate" \
    WAVE_PREVIEW_WORKTREE="$repo/.claude/worktrees/$name" \
    exec bash -c 'echo "$$" >"$FAKE_PREVIEW_PID_FILE"; exec "$@"' wave-preview "$repo/tools/fleet/wave-preview" "$@") >"$d/out" 2>&1
  status=$?
  kill "$killer" 2>/dev/null; wait "$killer" 2>/dev/null
  echo "$status" >"$d/status"
}
wt() { echo "$repo/.claude/worktrees/$1"; }

fails=0 cur="" errs=""
start() { cur="$1" errs=""; }
miss() { errs="${errs}    - $1"$'\n'; }
want_exit() { local s; s="$(cat "$tmp/rows/$cur/status")"; [ "$s" = "$1" ] || miss "exit $s, expected $1"; }
want_out() { grep -Fq -- "$1" "$tmp/rows/$cur/out" || miss "output lacks: $1"; }
want_line() { grep -Eq -- "$1" "$tmp/rows/$cur/out" || miss "no output line matches: $1"; }
want_no_out() { ! grep -Fq -- "$1" "$tmp/rows/$cur/out" || miss "output has: $1"; }
want() { local what="$1"; shift; "$@" >/dev/null 2>&1 || miss "$what"; }
done_row() {
  # Every row: the tool made no gh call outside the read allow-list.
  if [ -s "$tmp/rows/$cur/gh-calls.unexpected" ]; then
    miss "gh call outside the allow-list: $(cat "$tmp/rows/$cur/gh-calls.unexpected")"
  fi
  if [ -z "$errs" ]; then printf 'PASS  %s\n' "$cur"; return; fi
  fails=$((fails + 1))
  printf 'FAIL  %s\n%s' "$cur" "$errs"
  sed 's/^/    | /' "$tmp/rows/$cur/out"
}
policy_refused() {
  want_exit 2
  want 'temporary attribute reader was removed' empty_dir "$tmp/rows/$cur/tmp"
  want 'no merge ran before policy refusal' not_grep -Eq '^>> #[0-9]+ [0-9a-f]{12}: merge$' "$tmp/rows/$cur/out"
  want 'the worktree still has its base commit' same "$(git -C "$(wt "$cur")" rev-parse HEAD 2>/dev/null)" "${1:-$base}"
  want 'no gate for a refused merge policy' absent "$tmp/rows/$cur/gate"
}
empty_dir() { [ -d "$1" ] && [ -z "$(ls -A "$1")" ]; }
not_grep() { ! grep "$@"; }
absent() { [ ! -e "$1" ]; }
present() { [ -e "$1" ]; }
same() { [ "$1" = "$2" ]; }
listed() { git -C "$repo" worktree list --porcelain | grep -Fx "worktree $1" >/dev/null; }
not_listed() { ! git -C "$repo" worktree list --porcelain | grep -Fqx "worktree $1"; }
resolves_to_commit() {
  local sha; sha="$(sed -n 's/^resolution: #[0-9]*  git show \([0-9a-f]*\)$/\1/p' "$tmp/rows/$1/out" | head -1)"
  [ -n "$sha" ] && [ "$(git -C "$repo" cat-file -t "$sha")" = commit ]
}
in_tree() { git -C "$(wt "$1")" cat-file -e "HEAD:$2"; }
not_in_tree() { [ -d "$(wt "$1")" ] && ! in_tree "$1" "$2"; }
gh_calls() { [ "$(wc -l <"$tmp/rows/$1/gh-calls" | tr -d ' ')" = "$2" ]; }
gate_saw() { grep -Fqx -- "$2" "$tmp/rows/$1/gate"; }
not_tracker_index() { ! grep -qx index "$tmp/rows/$1/tracker" 2>/dev/null; }
every_eject_not_gated() {
  local ej; ej="$(grep -E '^#[0-9]+  [0-9a-f]{12}  EJECTED' "$tmp/rows/$1/out")"
  [ -n "$ej" ] && ! grep -vFq 'EJECTED — NOT GATED — semantic conflicts unknown until it takes main' <<<"$ej"
}
before() { # before <row> <file> <a> <b>: line a precedes line b, and no markers
  local f; f="$(wt "$1")/$2"
  ! grep -Eq '^(<<<<<<<|=======|>>>>>>>)' "$f" \
    && [ "$(grep -Fnx -- "$3" "$f" | cut -d: -f1)" -lt "$(grep -Fnx -- "$4" "$f" | cut -d: -f1)" ]
}

start clean-wave
run clean-wave 11 12
want_exit 0
want_line '^#11  [0-9a-f]{12}  clean  step '
want_line '^#12  [0-9a-f]{12}  clean  step '
want_out 'verdict   exit 0 — green'
want 'FLEET_SYNC_ROOT is the preview worktree' gate_saw clean-wave "FLEET_SYNC_ROOT=$(wt clean-wave)"
want 'the gate ran from the main checkout' gate_saw clean-wave "pwd=$repo"
want 'the gate ran fast' gate_saw clean-wave 'args=fast'
want 'a green run removes the worktree' absent "$(wt clean-wave)"
want 'a green run unregisters the worktree' not_listed "$(wt clean-wave)"
want 'two reads per PR (pin + end check)' gh_calls clean-wave 4
done_row

start caller-directory
FAKE_CALLER_DIR="$tmp" run caller-directory 11
want_exit 0
want 'both PR reads used the tool repository' gh_calls caller-directory 2
done_row

start keep
run keep --keep 11 12
want_exit 0
want '--keep keeps the worktree' present "$(wt keep)"
want_out "worktree  kept at $(wt keep)"
done_row

# #22 rewrites the line #21 rewrote: ejected, and #23 still merges after it.
start textual-conflict
run textual-conflict 21 22 23
want_exit 3
want_line '^#21  [0-9a-f]{12}  clean'
want_line '^#22  [0-9a-f]{12}  EJECTED — NOT GATED — semantic conflicts unknown until it takes main'
want_out 'src/a.txt (not a mechanical class)'
want_line '^#23  [0-9a-f]{12}  clean  step '
want_out 'Enqueue #22 after #21 lands, then take main and re-preview.'
want 'the gate still ran' present "$tmp/rows/textual-conflict/gate"
want 'a conflict removes the worktree' absent "$(wt textual-conflict)"
want 'and unregisters it' not_listed "$(wt textual-conflict)"
want_out 'worktree  removed'
want_no_out 'resolution:'
want_no_out 'git gc prunes'
done_row

start keep-on-conflict
run keep-on-conflict --keep 21 22 23
want_exit 3
want 'the PR after the eject is in the tree' in_tree keep-on-conflict src/d.txt
want '--keep keeps the worktree on a conflict' present "$(wt keep-on-conflict)"
want_out "worktree  kept at $(wt keep-on-conflict)"
done_row

# A MECHANICAL wave: the worktree goes, the step commit stays showable.
start mechanical-removed-prints-resolution
run mechanical-removed-prints-resolution 31 32
want_exit 3
want 'the worktree is removed' absent "$(wt mechanical-removed-prints-resolution)"
want_line '^resolution: #32  git show [0-9a-f]{40}$'
want_out 'git gc prunes them in about two weeks'
want 'the printed sha resolves to a commit' resolves_to_commit mechanical-removed-prints-resolution
done_row

start mechanical-kept-no-resolution
run mechanical-kept-no-resolution --keep 31 32
want_exit 3
want 'the worktree stays with --keep' present "$(wt mechanical-kept-no-resolution)"
want_no_out 'resolution:'
want_no_out 'git gc prunes'
done_row

start mechanical-removal-refused
FAKE_GATE_LOCK=1 run mechanical-removal-refused 31 32
want_exit 3
want 'refused removal keeps the worktree' present "$(wt mechanical-removal-refused)"
want 'refused removal keeps it registered' listed "$(wt mechanical-removal-refused)"
want_out '(git worktree remove refused it)'
want_no_out 'resolution:'
want_no_out 'git gc prunes'
done_row

start stop-on-conflict
run stop-on-conflict --keep --stop-on-conflict 21 22 23
want_exit 3
want_line '^#22  [0-9a-f]{12}  EJECTED'
want_line '^#23  [0-9a-f]{12}  not previewed \(--stop-on-conflict\)'
want 'no PR after the stop is merged' not_in_tree stop-on-conflict src/d.txt
want 'no gate after the stop' absent "$tmp/rows/stop-on-conflict/gate"
done_row

start stop-on-conflict-removes
run stop-on-conflict-removes --stop-on-conflict 21 22 23
want_exit 3
want 'the worktree is removed' absent "$(wt stop-on-conflict-removes)"
want 'and unregistered' not_listed "$(wt stop-on-conflict-removes)"
done_row

# Both add a doc and regenerate: the conflict sits inside the index block.
start stop-on-mechanical
run stop-on-mechanical --keep --stop-on-conflict 31 32 23
want_exit 3
want_line '^#32  [0-9a-f]{12}  MECHANICAL'
want_line '^#23  [0-9a-f]{12}  not previewed'
want 'no later PR after mechanical stop' not_in_tree stop-on-mechanical src/d.txt
want 'no gate after mechanical stop' absent "$tmp/rows/stop-on-mechanical/gate"
want 'no lint after mechanical stop' not_grep -qx lint "$tmp/rows/stop-on-mechanical/tracker"
done_row

start index-conflict
run index-conflict --keep 31 32
want_exit 3
want_line '^#32  [0-9a-f]{12}  MECHANICAL  step '
want_out 'docs/future/README.md (index block only)'
want 'tracker.mjs index was called' grep -qx index "$tmp/rows/index-conflict/tracker"
want 'both rows, in order, no markers' before index-conflict docs/future/README.md '| 0002-b.md |' '| 0003-c.md |'
want_out 'lint      green'
want_out 'Enqueue #32 after #31 lands, then take main and resolve as previewed.'
done_row

start index-markers-outside
run index-markers-outside 41 42
want_exit 3
want_line '^#42  [0-9a-f]{12}  EJECTED — NOT GATED'
want_out 'docs/future/README.md (conflict outside the tracker:index block)'
want 'the index was not regenerated' not_tracker_index index-markers-outside
done_row

start index-literal-close-boundary
run index-literal-close-boundary 141 142
want_exit 1
want_line '^#142  [0-9a-f]{12}  EJECTED — NOT GATED'
want_out 'docs/future/README.md (conflict outside the tracker:index block)'
want 'a boundary conflict must not invoke index' not_tracker_index index-literal-close-boundary
done_row

start index-duplicate-block
run index-duplicate-block 251 252
want_exit 1
want_line '^#252  [0-9a-f]{12}  EJECTED'
want 'two blocks do not invoke regeneration' not_tracker_index index-duplicate-block
done_row

start changelog-union
run changelog-union --keep 51 52
want_exit 3
want_line '^#52  [0-9a-f]{12}  MECHANICAL  step '
want_out 'CHANGELOG.md (both-added: union)'
want 'ours then theirs, no markers' before changelog-union CHANGELOG.md '- feature 51' '- feature 52'
done_row

start changelog-nonempty-base
run changelog-nonempty-base 61 62
want_exit 3
want_line '^#62  [0-9a-f]{12}  EJECTED — NOT GATED'
want_out 'CHANGELOG.md (a hunk with a non-empty diff3 base'
done_row

start changelog-binary
run changelog-binary --keep 101 102
want_exit 3
want_line '^#102  [0-9a-f]{12}  EJECTED — NOT GATED'
want 'their binary change is not merged' same "$(git -C "$(wt changelog-binary)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 101):CHANGELOG.md")"
done_row

start changelog-binary-literal-hunk
run changelog-binary-literal-hunk --keep 261 262
want_exit 3
want_line '^#262  [0-9a-f]{12}  EJECTED'
want 'the binary blob is not rewritten as a union' same "$(git -C "$(wt changelog-binary-literal-hunk)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 261):CHANGELOG.md")"
done_row

start changelog-binary-theirs
run changelog-binary-theirs --keep 263 262
want_exit 3
want_line '^#262  [0-9a-f]{12}  EJECTED'
want 'theirs-only NUL still rejects the literal hunk' same "$(git -C "$(wt changelog-binary-theirs)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 263):CHANGELOG.md")"
done_row

start changelog-binary-base
run changelog-binary-base --keep 281 282 283
want_exit 3
want_line '^#283  [0-9a-f]{12}  EJECTED'
want 'base-only NUL still rejects the literal hunk' same "$(git -C "$(wt changelog-binary-base)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 282):CHANGELOG.md")"
done_row

start changelog-binary-attribute
run changelog-binary-attribute --keep 271 272
want_exit 3
want_line '^#272  [0-9a-f]{12}  EJECTED'
want 'a binary merge attribute does not accept a literal hunk' same "$(git -C "$(wt changelog-binary-attribute)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 271):CHANGELOG.md")"
done_row

start changelog-marker-size
run changelog-marker-size --keep 111 112
want_exit 3
want_line '^#112  [0-9a-f]{12}  EJECTED — NOT GATED'
want 'the nonempty-base conflict is not committed' same "$(git -C "$(wt changelog-marker-size)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 111):CHANGELOG.md")"
done_row

start changelog-symlink
run changelog-symlink 151 152 153
want_exit 3
want_line '^#153  [0-9a-f]{12}  EJECTED — NOT GATED'
want 'non-content conflicts must not invoke index' not_tracker_index changelog-symlink
done_row

start changelog-crlf
run changelog-crlf --keep 121 122 123
want_exit 3
want_line '^#123  [0-9a-f]{12}  MECHANICAL  step '
want 'CRLF entries survive in order' before changelog-crlf CHANGELOG.md $'- feature 122\r' $'- feature 123\r'
done_row

start changelog-literal-separator
run changelog-literal-separator --keep 131 132 133
want_exit 3
want_line '^#133  [0-9a-f]{12}  EJECTED — NOT GATED'
want 'a nonempty literal base is not unioned' same "$(git -C "$(wt changelog-literal-separator)" rev-parse HEAD:CHANGELOG.md)" "$(git -C "$repo" rev-parse "$(sha 132):CHANGELOG.md")"
done_row

start changelog-add-add
run changelog-add-add 201 202 203
want_exit 3
want_line '^#203  [0-9a-f]{12}  EJECTED'
want_out 'CHANGELOG.md (not a both-modified conflict)'
done_row

start changelog-modify-delete
run changelog-modify-delete 211 212
want_exit 3
want_line '^#212  [0-9a-f]{12}  EJECTED'
want_out 'CHANGELOG.md (not a both-modified conflict)'
done_row

start rename-rename
run rename-rename --keep 221 222
want_exit 3
want_line '^#222  [0-9a-f]{12}  EJECTED'
want 'the ejection preserves the kept rename' in_tree rename-rename src/ours.txt
want 'the ejection excludes their rename' not_in_tree rename-rename src/theirs.txt
done_row

start changelog-mixed-hunks
run changelog-mixed-hunks --keep 241 242 243
want_exit 3
want_line '^#243  [0-9a-f]{12}  EJECTED'
want 'the inspected changelog exists' present "$(wt changelog-mixed-hunks)/CHANGELOG.md"
want 'the later nonempty-base hunk ejects the whole PR' not_grep -qx -- "- feature 243" "$(wt changelog-mixed-hunks)/CHANGELOG.md"
done_row

# The line itself carries the warning, wherever an eject is reported.
start ejected-line-says-not-gated
run ejected-line-says-not-gated --gate none 61 62
want_exit 3
want 'every EJECTED line says NOT GATED' every_eject_not_gated ejected-line-says-not-gated
want_out '#62: EJECTED, NOT GATED — semantic conflicts unknown until it takes main.'
done_row

start draft
run draft 11 71
want_exit 2
want_out '#71 is a draft'
want 'no worktree for a refused wave' absent "$(wt draft)"
done_row

start closed
run closed 72
want_exit 2
want_out '#72 is CLOSED, not OPEN'
done_row

start non-main-base
run non-main-base 73
want_exit 2
want_out "#73 is based on 'release', not main"
done_row

start head-moved
run head-moved 91
want_exit 2
want_out 'HEAD MOVED since the pin'
want_out "#91: pinned $(sha 91 | cut -c1-12), now 0123456789ab"
want 'a moved head keeps the worktree' present "$(wt head-moved)"
want 'a moved head keeps it registered' listed "$(wt head-moved)"
done_row

start approved-pin-mismatch
run approved-pin-mismatch 11=0000000
want_exit 2
want_out 'it moved since approval'
done_row

start approved-pin-ambiguous
run approved-pin-ambiguous "171=$collision_pin"
want_exit 2
want_out 'not an unambiguous commit SHA'
want 'the approved object really shares the prefix' same "${approved_collision:0:7}" "$collision_pin"
want 'no worktree for an ambiguous approval' absent "$(wt approved-pin-ambiguous)"
done_row

start approved-pin-abbreviated
run approved-pin-abbreviated "11=$(sha 11 | cut -c1-12)"
want_exit 0
done_row

start replay-hex-ref
run replay-hex-ref --replay --base "$base" "11=$hex_ref"
want_exit 2
want_out 'is a ref, not a commit SHA'
done_row

start replay-base-hex-ref
run replay-base-hex-ref --replay --base "$hex_ref" "11=$(sha 11)"
want_exit 2
want_out 'is a ref, not a commit SHA'
done_row

start replay-base-symbolic-ref
run replay-base-symbolic-ref --replay --base main "11=$(sha 11)"
want_exit 2
want_out '--base must be 7-40 hex digits'
done_row

start replay-abbreviated
run replay-abbreviated --replay --base "$base" "11=$(sha 11 | cut -c1-12)"
want_exit 0
done_row

start replay-without-base
run replay-without-base --replay "11=$(sha 11)"
want_exit 2
want_out '--replay needs --base SHA'
done_row

start replay-unpinned
run replay-unpinned --replay --base "$base" "11=$(sha 11)" 12
want_exit 2
want_out '#12 is unpinned'
done_row

start replay-sha-absent
run replay-sha-absent --replay --base "$base" 11=0123456789abcdef0123
want_exit 2
want_out 'is not a commit in this clone'
done_row

start base-without-replay
run base-without-replay --base "$base" 11
want_exit 2
want_out '--base needs --replay'
done_row

start replay-green
run replay-green --replay --base "$base" "11=$(sha 11)" "12=$(sha 12)"
want_exit 0
want_out '== wave-preview REPLAY =='
want 'replay makes no gh call' gh_calls replay-green 0
done_row

start gate-red-with-conflict
FAKE_GATE_EXIT=1 run gate-red-with-conflict 21 22
want_exit 1
want_out 'gate      remote fast RED (exit 1)'
done_row

start gate-busy
FAKE_GATE_EXIT=75 run gate-busy 11 12
want_exit 75
want_out 'gate      remote fast BUSY (exit 75)'
want 'a busy box keeps the worktree' present "$(wt gate-busy)"
done_row

start busy-with-conflict
FAKE_GATE_EXIT=75 run busy-with-conflict 21 22
want_exit 75
want_line '^#22  [0-9a-f]{12}  EJECTED'
done_row

start moved-over-red-busy-conflict
FAKE_GATE_EXIT=75 run moved-over-red-busy-conflict 81 21 22 91
want_exit 2
want_out 'lint      RED (exit 1)'
want_out 'remote fast BUSY (exit 75)'
want_line '^#22  [0-9a-f]{12}  EJECTED'
want_out 'HEAD MOVED since the pin'
want 'a moved head still keeps a red/busy/conflicted worktree' present "$(wt moved-over-red-busy-conflict)"
want 'the void worktree stays registered' listed "$(wt moved-over-red-busy-conflict)"
done_row

start both-red-and-busy
FAKE_LOCAL_GATE_EXIT=5 FAKE_GATE_EXIT=75 run both-red-and-busy --gate both 11
want_exit 1
want_out 'local fast RED (exit 5) · remote fast BUSY (exit 75)'
want 'local gate ran in the worktree' grep -Fqx "pwd=$(wt both-red-and-busy) args=fast" "$tmp/rows/both-red-and-busy/local-gate"
want 'remote gate got the worktree' gate_saw both-red-and-busy "FLEET_SYNC_ROOT=$(wt both-red-and-busy)"
done_row

start lint-red
run lint-red 81
want_exit 1
want_out 'lint      RED (exit 1)'
want_out '  | LINT_RED present'
done_row

# A later green lint cannot erase an earlier failed regeneration command.
start index-command-red
TRACKER_STUB_INDEX_EXIT=7 run index-command-red 31 32
want_exit 1
want_out 'tracker.mjs index exited 7'
want_out 'lint      green'
want_out 'index     RED'
want_line '^#32  [0-9a-f]{12}  MECHANICAL  step '
done_row

start index-command-red-with-busy
TRACKER_STUB_INDEX_EXIT=7 FAKE_GATE_EXIT=75 run index-command-red-with-busy 31 32
want_exit 1
want_out 'remote fast BUSY (exit 75)'
done_row

start index-command-red-after-stop
TRACKER_STUB_INDEX_EXIT=7 run index-command-red-after-stop --stop-on-conflict 31 32 23
want_exit 1
want_line '^#23  [0-9a-f]{12}  not previewed'
want 'no gate after the stop' absent "$tmp/rows/index-command-red-after-stop/gate"
done_row

start evidence-missing
run evidence-missing 161
want_exit 1
want_out 'evidence  RED (exit 1)'
want 'validation red keeps the worktree' present "$(wt evidence-missing)"
done_row

start evidence-red
EVIDENCE_STUB_EXIT=5 run evidence-red --gate none 11
want_exit 1
want_out 'evidence  RED (exit 5)'
done_row

start existing-worktree
mkdir -p "$(wt existing-worktree)"; echo keep >"$(wt existing-worktree)/sentinel"
run existing-worktree 11
want_exit 2
want_out 'already exists'
want 'the existing path is untouched' grep -qx keep "$(wt existing-worktree)/sentinel"
want 'nothing registered there' not_listed "$(wt existing-worktree)"
done_row

start existing-dangling-symlink
ln -s "$tmp/no-such-worktree" "$(wt existing-dangling-symlink)"
run existing-dangling-symlink 11
want_exit 2
want_out 'already exists'
want 'the dangling path stays a symlink' test -L "$(wt existing-dangling-symlink)"
want 'nothing registered there' not_listed "$(wt existing-dangling-symlink)"
done_row

start interrupted-gate
FAKE_GATE_SIGNAL=TERM run interrupted-gate 11
want_exit 130
want_out "interrupted; worktree kept at $(wt interrupted-gate)"
want 'interrupt keeps the registered worktree' present "$(wt interrupted-gate)"
want 'interrupt keeps the worktree registered' listed "$(wt interrupted-gate)"
want 'interrupt produces no green verdict' not_grep -q "verdict   exit 0" "$tmp/rows/interrupted-gate/out"
done_row

# Unlike a background launcher, the foreground preview can trap INT too.
for gate_signal in INT HUP; do
  start "interrupted-gate-${gate_signal}"
  FAKE_GATE_SIGNAL="$gate_signal" run "$cur" 11
  want_exit 130
  want_out "interrupted; worktree kept at $(wt "$cur")"
  want 'interrupt keeps the worktree' present "$(wt "$cur")"
  want 'interrupt keeps it registered' listed "$(wt "$cur")"
  want_no_out 'verdict   exit 0'
  done_row
done

# Deliver each trapped signal after Git has actually removed the worktree.
# Cleanup must finish with the verdict, never claim a nonexistent kept tree.
for cleanup_signal in INT TERM HUP; do
  for cleanup_rc in 0 3; do
    start "signal-after-removal-${cleanup_signal}-${cleanup_rc}"
    if [ "$cleanup_rc" = 0 ]; then
      FAKE_REMOVE_SIGNAL="$cleanup_signal" run "$cur" 11
    else
      FAKE_REMOVE_SIGNAL="$cleanup_signal" run "$cur" 31 32
    fi
    want_exit "$cleanup_rc"
    want 'the worktree is removed' absent "$(wt "$cur")"
    want 'the worktree is unregistered' not_listed "$(wt "$cur")"
    want_out 'worktree  removed'
    want_no_out 'interrupted; worktree kept'
    if [ "$cleanup_rc" = 3 ]; then
      want_line '^resolution: #32  git show [0-9a-f]{40}$'
      want 'the resolution still resolves' resolves_to_commit "$cur"
    else
      want_no_out 'resolution:'
      want_no_out 'git gc prunes'
    fi
    done_row
  done
done

start merge-hook-failure
FAKE_PRE_MERGE_EXIT=9 run merge-hook-failure 11
want_exit 2
want_out 'the merge failed without a conflict'
want 'failed merge does not run a gate' absent "$tmp/rows/merge-hook-failure/gate"
want 'failed merge keeps its worktree' present "$(wt merge-hook-failure)"
done_row

start local-gate
run local-gate --gate local 11
want_exit 0
want 'scripts/gate.sh fast ran inside the worktree' grep -Fqx "pwd=$(wt local-gate) args=fast" "$tmp/rows/local-gate/local-gate"
want 'no remote gate' absent "$tmp/rows/local-gate/gate"
done_row

start gate-none
run gate-none --gate none 11
want_exit 0
want_out 'gate      not run (--gate none)'
want 'no remote gate' absent "$tmp/rows/gate-none/gate"
want 'no local gate' absent "$tmp/rows/gate-none/local-gate"
done_row

# The instrument: the fake refuses a write loudly, so the per-row
# allow-list check above can fail.
start fake-gh-refuses-a-write
d="$tmp/rows/fake-gh-refuses-a-write"; mkdir -p "$d"; : >"$d/out"
PATH="$tmp/bin:$PATH" FAKE_GH_REPO_ROOT="$(pwd -P)" FAKE_GH_STATE="$tmp/gh" FAKE_GH_LOG="$d/calls" gh pr merge 11 --merge >"$d/out" 2>&1
echo $? >"$d/status"
want_exit 99
want 'the refusal is recorded' grep -Fq 'unexpected call: pr merge 11 --merge' "$d/calls.unexpected"
done_row

# Config presence is refused even when no path selects the driver.
start configured-driver-global
git config --global merge.review-global.driver true
run configured-driver-global 11
policy_refused
want_out 'merge.review-global.driver'
want_out 'global'
git config --global --unset merge.review-global.driver
done_row

start configured-driver-system
printf '[merge "review-system"]\n    driver = true\n' >"$tmp/system-driver.config"
GIT_CONFIG_NOSYSTEM=0 GIT_CONFIG_SYSTEM="$tmp/system-driver.config" run configured-driver-system 11
policy_refused
want_out 'merge.review-system.driver'
want_out 'system'
done_row

start configured-driver-local
git -C "$repo" config merge.review-local.driver true
run configured-driver-local 11
policy_refused
want_out 'merge.review-local.driver'
want_out 'local'
git -C "$repo" config --unset merge.review-local.driver
done_row

start configured-driver-worktree
git -C "$repo" config extensions.worktreeConfig true
FAKE_NEW_WORKTREE_DRIVER=1 run configured-driver-worktree 11
policy_refused
want_out 'merge.review-worktree.driver'
want_out 'worktree'
git -C "$repo" config --unset extensions.worktreeConfig
done_row

start configured-driver-include
printf '[merge "review-include"]\n    driver = true\n' >"$tmp/included-driver.config"
include_key="includeIf.gitdir:$repo/.git/worktrees/configured-driver-include.path"
git config --global "$include_key" "$tmp/included-driver.config"
run configured-driver-include 11
policy_refused
want_out 'merge.review-include.driver'
want_out "$tmp/included-driver.config"
git config --global --unset "$include_key"
done_row

start configured-driver-env
GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=merge.review-env.driver GIT_CONFIG_VALUE_0=true run configured-driver-env 11
policy_refused
want_out 'merge.review-env.driver'
want_out 'command'
done_row

start configured-driver-command
GIT_CONFIG_PARAMETERS="'merge.review-command.driver=true'" run configured-driver-command 11
policy_refused
want_out 'merge.review-command.driver'
want_out 'command'
done_row

start default-driver-union
git config --global merge.default union
run default-driver-union 21 22
policy_refused
want_out 'merge.default=union'
git config --global --unset merge.default
done_row

start custom-attribute-base
run custom-attribute-base --replay --base "$(sha 301)" "11=$(sha 11)"
policy_refused "$(sha 301)"
want_out 'base '
want_out '"src/a.txt" merge="review-keepours"'
done_row

start custom-attribute-head
run custom-attribute-head 11 301
policy_refused
want_out '#301 '
want_out '"src/a.txt" merge="review-keepours"'
done_row

start union-attribute
run union-attribute 21 302
policy_refused
want_out '"src/a.txt" merge="union"'
done_row

start union-attribute-info-mask
printf '*.txt merge=text\n' >"$repo/.git/info/attributes"
run union-attribute-info-mask 21 302
policy_refused
want_out '"src/a.txt" merge="union"'
rm "$repo/.git/info/attributes"
done_row

start custom-attribute-nested
run custom-attribute-nested 304
policy_refused
want_out '"src/a.txt" merge="review-keepours"'
done_row

start union-attribute-later-path
run union-attribute-later-path 305 307 308
policy_refused
want_out '"src/new.txt" merge="union"'
done_row

start union-attribute-global
printf 'src/a.txt merge=union\n' >"$tmp/global-attributes"
git config --global core.attributesFile "$tmp/global-attributes"
run union-attribute-global 11
policy_refused
want_out '"src/a.txt" merge="union"'
git config --global core.attributesFile /dev/null
done_row

start attribute-read-failure
FAKE_ATTRIBUTE_READ_FAILURE=1 run attribute-read-failure 11
policy_refused
want_out 'attribute read failed'
done_row

start merge-policy-clean
git config --global merge.default text
run merge-policy-clean 303 11 12
want_exit 0
want_out 'merge policy: checked configuration and base + 3 pinned head tree(s)'
want_line '^#12  [0-9a-f]{12}  clean  step '
want 'temporary attribute reader was removed' empty_dir "$tmp/rows/$cur/tmp"
want 'allowed merge attributes still remove a green worktree' absent "$(wt merge-policy-clean)"
git config --global --unset merge.default
done_row

if [ "$fails" -ne 0 ]; then echo "test-wave-preview: $fails row(s) FAILED"; exit 1; fi
echo 'test-wave-preview: every row PASSED'
