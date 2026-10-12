# shellcheck shell=bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Shared by the re-root kit scripts (kit-capture.sh, seat-switch.sh,
# seat-restore.sh, references.sh). Sourced, never run. Portable across the
# macOS and Linux seats: no GNU-only flags, `shasum` or `sha256sum`, and
# python3 only for the one flock probe bash cannot do on macOS.

die() {
  printf '%s: %s\n' "${0##*/}" "$*" >&2
  exit 1
}

say() {
  printf '%s\n' "$*"
}

# Run a mutating step, or only print it under --dry-run. Every write the kits
# make goes through here, so a dry run prints exactly what a real run does.
DRY_RUN=0
act() {
  if [ "$DRY_RUN" = 1 ]; then
    printf 'dry-run:'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

sha256_of() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    sha256sum "$1" | awk '{print $1}'
  fi
}

# One digest over a directory tree (relative names + contents), so a kit
# can tell whether a directory changed since capture.
tree_sha256() {
  (
    cd "$1" || exit 1
    find . -type f | LC_ALL=C sort | while IFS= read -r f; do
      printf '%s %s\n' "$(sha256_of "$f")" "$f"
    done
  ) | if command -v shasum >/dev/null 2>&1; then shasum -a 256; else sha256sum; fi | awk '{print $1}'
}

# The phone's 16-hex root fingerprint (B4 runbook §2).
root_fp() {
  sha256_of "$1" | cut -c1-16
}

# Read one basic-string value `key = "…"` (or a literal `'…'`) from a TOML
# table. Prints nothing when the key is absent. A key present in any other
# shape refuses (UNPARSEABLE): the kits resolve paths and the enforce posture
# from config, and a guess would put the new root's files where proxd does
# not read them, or read an enforcing seat as off. That includes every valid
# TOML spelling this reader does not parse — a dotted key (`grants.enforce`),
# an inline table, a quoted key or header — caught as "the key is named
# somewhere outside a recognised line".
toml_string() { # $1 file, $2 table, $3 key
  [ -f "$1" ] || return 0
  awk -v want="[$2]" -v key="$3" -v q="'" '
    {
      bare = $0
      sub(/#.*/, "", bare)
      if (bare ~ ("(^|[^A-Za-z0-9_-])[\"" q "]?" key "[\"" q "]?[[:space:]]*=")) mentioned = 1
    }
    /^[[:space:]]*\[/ { t = $0; sub(/[[:space:]]*#.*/, "", t); gsub(/[[:space:]]/, "", t); table = t; next }
    table == want {
      line = $0
      if (line ~ "^[[:space:]]*" key "[[:space:]]*=") {
        found = 1
        sub("^[[:space:]]*" key "[[:space:]]*=[[:space:]]*", "", line)
        sub(/[[:space:]]*(#.*)?$/, "", line)
        if (line ~ /^"[^"\\]*"$/ || line ~ ("^" q "[^" q "]*" q "$")) {
          print substr(line, 2, length(line) - 2); exit
        }
        print "UNPARSEABLE"; exit
      }
    }
    END { if (!found && mentioned) print "UNPARSEABLE" }
  ' "$1"
}

# Resolve the files a root switch touches, exactly as proxd does: the
# `[mesh]` root_pub_path / snapshot_path and `[grants]` set_path overrides,
# else their `<state_dir>/mesh/` defaults. The voucher cache has no override.
resolve_seat_paths() { # $1 state dir
  STATE_DIR=$1
  CONFIG="$STATE_DIR/config.toml"
  MESH_DIR="$STATE_DIR/mesh"
  local v
  v=$(toml_string "$CONFIG" mesh root_pub_path)
  ROOT_PUB=${v:-$MESH_DIR/root-pub.sec1}
  v=$(toml_string "$CONFIG" mesh snapshot_path)
  SNAPSHOT=${v:-$MESH_DIR/snapshot.bin}
  v=$(toml_string "$CONFIG" grants set_path)
  GRANT_SET=${v:-$MESH_DIR/grant-set.bin}
  # The globals below are read by the sourcing script.
  # shellcheck disable=SC2034
  VOUCHER="$MESH_DIR/voucher.b64"
  # shellcheck disable=SC2034
  HOST_PINS="$STATE_DIR/ssh/host-pins"
  # shellcheck disable=SC2034
  FACTORS="$STATE_DIR/approval/factors"
  for p in "$ROOT_PUB" "$SNAPSHOT" "$GRANT_SET"; do
    case "$p" in
      UNPARSEABLE) die "$CONFIG: a path key is not a plain quoted string; resolve it by hand" ;;
      /*) ;;
      *) die "$CONFIG: path $p is relative; the kits need absolute paths" ;;
    esac
  done
}

# Refuse unless no proxd holds the state dir. proxd takes an exclusive
# flock on <state_dir>/daemon.lock for its whole life (proxenos-store
# StateLock), so a free lock is the evidence the daemon is stopped: no
# process lookup by name, which could match another seat's daemon.
require_stopped() { # $1 state dir
  local lock="$1/daemon.lock"
  [ -e "$lock" ] || return 0
  python3 -I - "$lock" <<'PY' || die "$1 is held by a running proxd (daemon.lock is locked): stop it with the service manager's verb first"
import fcntl, sys
with open(sys.argv[1], "rb") as f:
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(1)
PY
}

# Copy beside, then rename into place: proxd never reads a half-written file.
# The source's mode is kept unless a mode is given (new-root artifacts
# arrive by AirDrop or scp with whatever mode the transfer left).
install_atomic() { # $1 src, $2 dst, [$3 mode]
  act mkdir -p "$(dirname "$2")"
  act cp -p "$1" "$2.reroot-new"
  if [ -n "${3:-}" ]; then
    act chmod "$3" "$2.reroot-new"
  fi
  act mv -f "$2.reroot-new" "$2"
}

# Move a live file aside into a displaced dir (never delete: a later restore
# or a forensic look may need it).
displace() { # $1 live path, $2 displaced dir, $3 name
  [ -e "$1" ] || return 0
  act mkdir -p "$2"
  act mv "$1" "$2/$3"
}

# A file's absolute path in ONE spelling (`//` and `./` collapsed through the
# directory's `pwd`): the kit manifest and the staged targets are matched by
# string, so every script must spell a path the same way.
abs_path() { # $1 an existing file or directory
  if [ -d "$1" ]; then
    (cd "$1" && pwd)
  else
    printf '%s/%s\n' "$(cd "$(dirname "$1")" && pwd)" "${1##*/}"
  fi
}

timestamp() {
  date -u +%Y%m%dT%H%M%SZ
}
