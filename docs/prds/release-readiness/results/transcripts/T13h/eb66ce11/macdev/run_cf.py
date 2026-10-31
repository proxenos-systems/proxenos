#!/usr/bin/env python3
# Applies each compile probe with `git apply`, runs `cargo check`, records the output and exit code, reverses with `git apply -R`.
import json, subprocess, os
R=".claude/runs/t13h-eb66ce11"
def st(): return subprocess.run(["git","status","--porcelain","--","crates","Cargo.lock"],check=True,capture_output=True).stdout
for c in json.load(open(f"{R}/cf.json")):
    assert st()==b"",c
    subprocess.run(["git","apply",c["patch"]],check=True)
    try:
        for p in ["crates/proxenos-daemon/src/inference.rs","crates/proxenos-endpoint/src/lib.rs"]: os.utime(p)
        r=subprocess.run(["cargo","check","-p",c["pkg"]],capture_output=True,text=True)
    finally:
        subprocess.run(["git","apply","-R",c["patch"]],check=True)
    assert st()==b"" and not any(os.path.exists(p) for p in c["new"]),c
    open(f"{R}/compile-failure-{c['slug']}.txt","w").write(f"patch: {c['patch']}\ncommand: cargo check -p {c['pkg']}\nexit code: {r.returncode}\n\n{r.stdout}{r.stderr}")
    print(c["slug"],"exit",r.returncode)
