#!/bin/bash
set -euo pipefail
scp -q /Users/dustin/grant-evidence/8-ops/ceremony/snapshot-30.bin root@178.105.149.60:/root/snapshot-30.bin && ssh root@178.105.149.60 "set -e; sha256sum /root/snapshot-30.bin; install -o proxenos -g proxenos -m 0600 /root/snapshot-30.bin /etc/proxenos-agora/snapshot.bin; systemctl reload proxenos-agora; sleep 2; systemctl is-active proxenos-agora; journalctl -u proxenos-agora --since '-15 min' --no-pager | grep -E 'snapshot_installed|SIGHUP|epoch' | tail -6" | tee -a /Users/dustin/grant-evidence/8-ops/ceremony/install-30-fsn1.txt
