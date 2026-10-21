# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Loss window (launch B): which markers survived the destroy.
s=""; for t in 40 20 10 5 2 0; do [ -s "$HOME/loss/m$t" ] && s="$s,m$t" ; done
hh w=loss_survived val=${s#,} dir=$([ -d "$HOME/loss" ] && echo present || echo absent)
