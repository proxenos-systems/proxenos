# shellcheck shell=bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Shared by the re-root kit scripts (kit-capture.sh, seat-switch.sh,
# seat-restore.sh, references.sh). Sourced, never run. Portable across the
# macOS and Linux seats: no GNU-only flags, `shasum` or `sha256sum`, and
# python3 for what bash cannot do there: the flock probe and holder (flock(1)
# is absent on macOS) and the authority-claim decode (future/0217 removes it).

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
state_lock_free() { # $1 state dir; true iff no process holds its flock
  local lock="$1/daemon.lock"
  [ -e "$lock" ] || return 0
  python3 -I - "$lock" <<'PY'
import fcntl, sys
with open(sys.argv[1], "rb") as f:
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(1)
PY
}
require_stopped() { # $1 state dir
  state_lock_free "$1" ||
    die "$1 is held by a running proxd (daemon.lock is locked): stop it with the service manager's verb first"
}

# Hold proxd's state lock for the REST of this script, so a service manager
# that relaunches proxd mid-run cannot boot it on half-switched files: the
# script re-execs itself under a python3 parent that takes daemon.lock's
# exclusive flock (creating the file if absent, so a proxd started now
# cannot take it either) and hands the locked descriptor down; the lock
# lives until this process exits. (flock(1) is absent on macOS.) A dry run
# only checks: it writes nothing, not even the lock file.
hold_state_lock() { # $1 state dir, then the script path and its original arguments
  local state=$1
  shift
  if [ "$DRY_RUN" = 1 ]; then
    require_stopped "$state"
    return 0
  fi
  if [ -n "${REROOT_STATE_LOCK:-}" ]; then
    [ "$REROOT_STATE_LOCK" = "$state/daemon.lock" ] ||
      die "this run holds $REROOT_STATE_LOCK, not $state/daemon.lock"
    return 0
  fi
  REROOT_STATE_LOCK="$state/daemon.lock" exec python3 -I -c '
import fcntl, os, sys
lock = os.environ["REROOT_STATE_LOCK"]
fd = os.open(lock, os.O_RDWR | os.O_CREAT, 0o600)
try:
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.stderr.write("%s: %s is held by a running proxd (daemon.lock is locked): "
                     "stop it with the service manager'"'"'s verb first\n"
                     % (os.path.basename(sys.argv[2]), os.path.dirname(lock)))
    sys.exit(1)
os.set_inheritable(fd, True)
os.execv(sys.argv[1], sys.argv[1:])
' "$BASH" "$@"
}

# The root a signed artifact CLAIMS (hex): field 3 (`authority_key_sec1`)
# of the payload carried in field 1 of a `SignedSnapshot` or a signed
# `GrantSet` — the same claim proxd matches byte-equal against its pinned
# root before it checks any signature. A structural ROOT-BINDING read, not a
# verification: the signature is checked offline (the runbook's §6/§7) and
# by proxd at install. Prints `<claim hex> <claim fingerprint>`; fails
# (non-zero) on anything that does not decode.
authority_claim_hex() { # $1 artifact file
  python3 -I - "$1" <<'PY'
import hashlib
import sys

def fields(b):
    out, i = {}, 0
    def varint():
        nonlocal i
        n = shift = 0
        while True:
            c = b[i]
            i += 1
            n |= (c & 0x7F) << shift
            shift += 7
            if c < 0x80:
                return n
    while i < len(b):
        key = varint()
        tag, wire = key >> 3, key & 7
        if wire == 0:
            varint()
        elif wire == 2:
            n = varint()
            if i + n > len(b):
                raise ValueError("truncated")
            out[tag] = b[i:i + n]  # a repeated singular field: the last wins
            i += n
        elif wire == 1:
            i += 8
        elif wire == 5:
            i += 4
        else:
            raise ValueError("bad wire type")
    if i != len(b):
        raise ValueError("truncated")
    return out

try:
    with open(sys.argv[1], "rb") as f:
        claim = fields(fields(f.read())[1])[3]
except Exception:
    sys.exit(1)
print(claim.hex(), hashlib.sha256(claim).hexdigest()[:16])
PY
}

hex_of() { od -An -v -tx1 "$1" | tr -d ' \n'; }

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
  [ -e "$2/$3" ] && die "$2/$3 exists; refusing to overwrite a displaced file"
  act mkdir -p "$2"
  act mv "$1" "$2/$3"
}

# A displaced-* directory name no earlier run used: `<prefix>-<UTC ts>-NNN`,
# the first free NNN. A second run in the same second gets its own directory
# (`mv` onto a used name would overwrite the earlier run's files), and the
# zero-padded suffix keeps `sort` newest-last for restore's voucher pick.
fresh_dir() { # $1 prefix (a path)
  local ts n=1
  ts=$(timestamp)
  while [ -e "$(printf '%s-%s-%03d' "$1" "$ts" "$n")" ]; do
    n=$((n + 1))
  done
  printf '%s-%s-%03d\n' "$1" "$ts" "$n"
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

# Every kit sources this file first, so this preflight runs before its first
# lock check or decode. Those read a failed python3 as their own answer: a
# dead python3 would surface as "held by a running proxd" or "does not
# decode", not as itself.
command -v python3 >/dev/null 2>&1 ||
  die "python3 is not on PATH; the kits need it (the state lock and the root-binding read)"
python3 -I -c 1 >/dev/null 2>&1 ||
  die "python3 does not run — on a Mac an unagreed Xcode licence does this (sudo xcodebuild -license)"
