#!/usr/bin/env bash
# Evidence hygiene for the session-bind survey — run before every commit that
# touches results/.
#
# Two guards:
#   1. Every line parses as JSON, and no file contains NUL bytes. A truncating
#      writer once left a NUL-padded file holding only the last leg, which read
#      as "the survey ran" while being silently wrong; a corrupt evidence file
#      must fail loudly.
#   2. No key material. The tap records fingerprints, parsed metadata, byte
#      counts, and short digests — never private keys, signature bytes, or
#      to-be-signed payloads.
set -euo pipefail

dir="$(cd "$(dirname "$0")/.." && pwd)/results"
if [ ! -d "$dir" ]; then
  echo "evidence hygiene: no results/ dir yet — clean"
  exit 0
fi

status=0

# Structural validity, one pass per file.
for f in "$dir"/*.jsonl; do
  [ -e "$f" ] || continue
  if ! bun -e '
    const path = process.argv[1];
    const bytes = new Uint8Array(await Bun.file(path).arrayBuffer());
    if (bytes.includes(0)) {
      console.error(`${path}: contains NUL bytes (truncating writer?)`);
      process.exit(1);
    }
    const lines = new TextDecoder().decode(bytes).split("\n");
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].trim() === "") continue;
      try { JSON.parse(lines[i]); }
      catch (e) { console.error(`${path}:${i + 1}: not valid JSON — ${e}`); process.exit(1); }
    }
  ' "$f"; then
    echo "EVIDENCE HYGIENE FAIL — $f is structurally invalid"
    status=1
  fi
done

# Private-key PEM markers, and any base64 run long enough to be a key or
# signature body. A SHA256 fingerprint is 43 base64 chars, so 80 is well clear.
pattern='BEGIN [A-Z ]*PRIVATE KEY|[A-Za-z0-9+/]{80,}={0,2}'
if matches=$(grep -rEl "$pattern" "$dir" 2>/dev/null) && [ -n "$matches" ]; then
  echo "EVIDENCE HYGIENE FAIL — possible key/signature material in:"
  echo "$matches"
  status=1
fi

if [ "$status" -eq 0 ]; then echo "evidence hygiene: clean"; fi
exit "$status"
