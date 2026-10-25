#!/usr/bin/env python3
# rr-emudhra S2 helper (scratch, not committed). Reads test-client JSON.
#   s2json.py id-by-name <file> <name>   -> the recipe id of the object named <name>
#   s2json.py any-id <file>              -> the first "id" in the document
#   s2json.py report <file> <leg>        -> the launch + steps, decoded; exit 0 iff all ok
import base64
import json
import sys


def walk(v):
    if isinstance(v, dict):
        yield v
        for x in v.values():
            yield from walk(x)
    elif isinstance(v, list):
        for x in v:
            yield from walk(x)


def dec(b):
    return base64.b64decode(b or "").decode(errors="replace").strip()


cmd, path = sys.argv[1], sys.argv[2]
doc = json.load(open(path))
if cmd == "id-by-name":
    print(next(o["id"] for o in walk(doc) if o.get("name") == sys.argv[3] and "id" in o))
elif cmd == "any-id":
    print(next(o["id"] for o in walk(doc) if "id" in o))
elif cmd == "report":
    leg = sys.argv[3]
    la = doc["launch"]
    su = la.get("setup_report") or {}
    print(f"[{leg}] kind={la['kind']} sandbox={la['sandbox_id']} all_steps_ok={doc['all_steps_ok']} destroyed={doc['destroyed']}")
    print(f"[{leg}] setup exit={su.get('exit_code')} stderr_tail={dec(su.get('stderr_base64'))[-300:]!r}")
    for i, s in enumerate(doc["steps"]):
        print(f"[{leg}] step{i} exit={s['exit_code']} error={s['error']}")
        print(f"[{leg}] step{i} stdout={dec(s.get('stdout_base64'))!r}")
        print(f"[{leg}] step{i} stderr={dec(s.get('stderr_base64'))[-600:]!r}")
    sys.exit(0 if doc["all_steps_ok"] else 1)
else:
    sys.exit(f"unknown command {cmd}")
