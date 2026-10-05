#!/usr/bin/env bash
# Wrap-blind prose search — the sweep instrument for "did I fix that claim
# EVERYWHERE?".
#
# WHY THIS EXISTS. This repo hard-wraps prose, in `docs/` and in source
# comments alike, so a phrase you remember as one string is usually stored with
# a newline and a comment marker in the middle of it:
#
#     # PINNED, deliberately. `stable` floats, and it floated to three different
#     # compilers across the fleet (...)
#
# A plain `grep 'three different compilers'` finds NOTHING there and reads as
# "already fixed everywhere" — the failure is silent and it points the wrong
# way, which is the worst shape a verification tool can have. That is not a
# discipline problem a comment can fix: the tool is structurally blind, so the
# fix has to be a different tool. Measured case: PR #252 corrected a
# three-to-four undercount in docs/ and a flat grep reported the tree clean
# while rust-toolchain.toml still said "three".
#
# WHAT IT DOES. Every run of whitespace in your phrase is allowed to cross a
# line break plus an arbitrary continuation marker (`#`, `//`, `///`, `//!`,
# `*`, `--`, `;`, `>`), so wrapping cannot hide a match. Matching is
# case-insensitive and multiline; output is ripgrep's, so line numbers stay
# real.
#
#   scripts/prose-grep.sh 'three different compilers'
#   scripts/prose-grep.sh 'single declared toolchain input' docs/ rust-toolchain.toml
#
# It is a SEARCH tool, not a gate: it makes the sweep honest, it does not run
# in CI. The stronger fix, where it is available, is to not duplicate the claim
# at all — cite the one place that owns it (see the header of
# rust-toolchain.toml for the shape).
set -euo pipefail

if [ "$#" -lt 1 ] || [ "$1" = "-h" ] || [ "$1" = "--help" ]; then
    sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
fi

phrase="$1"
shift

# Build the wrap-tolerant pattern in python rather than sed: the replacement is
# full of regex metacharacters and backslashes, and getting that wrong would
# fail OPEN (a broken pattern that matches nothing looks exactly like a clean
# tree — the very failure this script exists to remove).
pattern="$(python3 - "$phrase" <<'PY'
import re, sys
words = sys.argv[1].split()
# One line break + at most one continuation marker between any two words.
gap = r"\s*(?:[#*>;]|//[/!]?|--)?\s*"
print(gap.join(re.escape(w) for w in words))
PY
)"

# --multiline: let a match span the newline. -i: prose case varies.
# Default scope is the whole tree; rg already honours .gitignore.
exec rg --multiline --ignore-case --line-number --color=auto \
    "$pattern" "$@"
