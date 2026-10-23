#!/bin/bash
set -euo pipefail
scp -q /Users/dustin/grant-evidence/8-ops/ceremony/snapshot-30.bin odin-dev:.proxenos/selfhost/state/mesh/snapshot.bin.new && scp -q /Users/dustin/grant-evidence/8-ops/ceremony/grant-set-12.bin odin-dev:.proxenos/selfhost/state/mesh/grant-set.bin.new && ssh odin-dev 'cd ~/.proxenos/selfhost/state/mesh && mv -f snapshot.bin.new snapshot.bin && mv -f grant-set.bin.new grant-set.bin && sha256sum snapshot.bin grant-set.bin' | tee -a /Users/dustin/grant-evidence/8-ops/ceremony/install-30-odin-dev.txt
