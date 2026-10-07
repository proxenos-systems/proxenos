#!/bin/bash
# gortyn/6.5 rig probe launch (no SIGN, no login): which guest filesystem accepts link() of a socket.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
prep_launch dry-cmprobe "$RIG/guest/cmprobe.sh"
start_launch "$RID_FLAG" 120000 probe
finish_launch
echo "dry-cmprobe $D $BOOKMARK $SANDBOX" >> "$OPS/launch-index.txt"
echo "exit=$LRC sandbox=$SANDBOX"; grep -E 'link|listen|mkdir| on /' "$D/ws/out/arm.log"
