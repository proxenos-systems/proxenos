#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G10's prompt arm on odin-dev's GUI session, from a `systemd-run --user`
# transient unit (proxd's environment) with the four names g10-check.sh
# resolved: one prompt program at a time, given a 2,048-byte line (the
# protocol's MAX_SHEET_TEXT_BYTES) that ends in a visible END marker, so the
# operator can say whether the whole line shows. Or `notify` for the banner.
#
#   linux/g10-prompts.sh ssh-askpass|ksshaskpass|gnome-ssh-askpass|pinentry-qt|notify
set -u
here=$(cd "$(dirname "$0")" && pwd)
verdict=$("$here/g10-check.sh")
echo "check: $verdict"
case "$verdict" in READY*) ;; *) echo "no prompt in reach; nothing shown"; exit 0 ;; esac
v() { printf '%s\n' "$verdict" | tr ' ' '\n' | sed -n "s/^$1=//p"; }
# ASCII-only base, so `cut -c` counts bytes in any locale (a UTF-8 cut
# counts characters: an em dash here made the line 2,078 bytes).
base='sign in to github.com as "git" for sandbox "g7-0-spike" (recipe claude-code, key SHA256:abcd1234, allowance g7-0-spike-grant) - '
line=$base
# 2,035 + the 13-byte " … END-2048" tail = 2,048 bytes exactly.
while [ "$(printf '%s' "$line" | wc -c)" -lt 2035 ]; do line="$line$base"; done
line=$(printf '%s' "$line" | cut -c1-2035)
line="$line … END-2048"
echo "line bytes: $(printf '%s' "$line" | wc -c)"
run() {
    systemd-run --user --wait --pipe --collect --quiet \
        -E DISPLAY="$(v DISPLAY)" -E WAYLAND_DISPLAY="$(v WAYLAND_DISPLAY)" \
        -E XDG_RUNTIME_DIR="$(v XDG_RUNTIME_DIR)" -E DBUS_SESSION_BUS_ADDRESS="$(v DBUS_SESSION_BUS_ADDRESS)" "$@"
}
t=$(date +%s.%N)
case "${1:?program}" in
ssh-askpass) run /usr/libexec/openssh/ssh-askpass "$line" >/dev/null; rc=$? ;;
gnome-ssh-askpass) run /usr/libexec/openssh/gnome-ssh-askpass "$line" >/dev/null; rc=$? ;;
ksshaskpass) run /usr/bin/ksshaskpass "$line" >/dev/null; rc=$? ;;
# NOTE: an Assuan line is capped near 1,000 bytes, so SETDESC with the full
# 2,048-byte line is expected to come back `ERR … Line too long`; that answer
# is itself the reading. rc is pinentry's (the D line, if any, is dropped).
pinentry-qt) res=$(printf 'SETDESC %s\nSETPROMPT YubiKey PIN:\nGETPIN\nBYE\n' "$line" | run /usr/bin/pinentry-qt); rc=$?
    printf '%s\n' "$res" | grep -v '^D '; res= ;;
notify) run /usr/bin/notify-send -a Proxenos "Proxenos approval" "$line"; rc=$? ;;
*) echo "unknown program" >&2; exit 64 ;;
esac
echo "exit=$rc after $(echo "$(date +%s.%N) - $t" | bc 2>/dev/null || echo '?')s (the typed text is discarded, never printed)"
