# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W5 correctness: lock exclusion inside ONE guest, atomic-replace readers, symlinks, modes.
L="$HOME/.hhlock"; : > "$L"
flock -x "$L" sleep 4 & h=$!; sleep 1
if flock -n -x "$L" true; then r=FAIL_no_exclusion; else r=PASS_excluded; fi
wait $h; hh w=w5_flock result=$r
if flock --help 2>&1 | grep -q -- '--fcntl'; then
  flock --fcntl -x "$L" sleep 4 & h=$!; sleep 1
  if flock --fcntl -n -x "$L" true; then r=FAIL_no_exclusion; else r=PASS_excluded; fi
  wait $h; hh w=w5_fcntl_ofd result=$r
else hh w=w5_fcntl_ofd result=SKIP_no_flock_fcntl; fi
M="$HOME/.hhmkdirlock"
if mkdir "$M" 2>/dev/null && ! mkdir "$M" 2>/dev/null; then r=PASS_excluded; else r=FAIL; fi
rmdir "$M" 2>/dev/null; hh w=w5_mkdirlock result=$r
cat > "$HOME/w5r.js" <<'JS'
const fs = require("fs"); const [f, mode] = process.argv.slice(2);
if (mode === "w") { for (let i = 0; i < 400; i++) { const b = JSON.stringify({ i, pad: "z".repeat(1000 + (i % 7) * 3000) }); fs.writeFileSync(f + ".tmp", b); fs.renameSync(f + ".tmp", f); } }
else { let bad = 0, n = 0; const end = Date.now() + 3000; while (Date.now() < end) { try { JSON.parse(fs.readFileSync(f, "utf8")); } catch (e) { if (e.code !== "ENOENT") bad++; } n++; } console.log(`reads=${n} bad=${bad}`); }
JS
echo '{}' > "$HOME/w5.json"
node "$HOME/w5r.js" "$HOME/w5.json" r > "$HOME/w5r.out" & h=$!
node "$HOME/w5r.js" "$HOME/w5.json" w; wait $h
case "$(cat "$HOME/w5r.out")" in *" bad=0") r=PASS;; *) r=FAIL;; esac
hh w=w5_atomic_reader result=$r $(cat "$HOME/w5r.out")
mkdir -p "$HOME/.hhrel/a" && : > "$HOME/.hhrel/target" && ln -sfn ../target "$HOME/.hhrel/a/link"
[ "$(readlink "$HOME/.hhrel/a/link")" = "../target" ] && [ -e "$HOME/.hhrel/a/link" ] && r=PASS || r=FAIL
hh w=w5_relsymlink result=$r
cat > "$HOME/w5s.js" <<'JS'
const net = require("net"), fs = require("fs"), p = process.argv[2];
try { fs.mkdirSync(require("path").dirname(p), { recursive: true }); } catch {}
const srv = net.createServer((c) => c.end("pong")).on("error", (e) => { console.log(`listen_err=${e.code}`); process.exit(0); });
srv.listen(p, () => { const c = net.connect(p); let d = ""; c.on("data", (b) => (d += b)); c.on("end", () => { console.log(`roundtrip=${d === "pong" ? "ok" : "bad"} type=${fs.lstatSync(p).isSocket() ? "socket" : "other"}`); srv.close(); process.exit(0); }); c.on("error", (e) => { console.log(`connect_err=${e.code}`); process.exit(0); }); });
setTimeout(() => { console.log("timeout"); process.exit(0); }, 5000);
JS
r=$(node "$HOME/w5s.js" "$HOME/cc-socks/hh-$$.sock")
case "$r" in "roundtrip=ok type=socket") v=PASS;; *) v=FAIL;; esac
hh w=w5_unixsock_in_home result=$v $r
