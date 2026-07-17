#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# ADR-0023 spike driver: runs the six GO/no-go arms on the Linux box (Odin)
# and writes machine-readable results to results.jsonl plus raw console logs.
#
#   S1 -- unprivileged KVM: this (non-root) user opens /dev/kvm RW and runs
#         the firecracker binary.
#   S2 -- tuned-guest boot: the built vmlinux + RO rootdisk boots to our
#         static /init; boot-to-init <= 2.0 s (read from guest /proc/uptime).
#   S3 -- hybrid-vsock control round-trip: guest dials AF_VSOCK CID=2 port
#         52000; the host accepts on `<uds>_52000` and echoes a 64-byte
#         payload back; the guest verifies the echo.
#   S4 -- RO rootdisk enforced (EROFS on a / write) + tmpfs write OK.
#   S5 -- orphan survival: the firecracker child outlives its spawner's
#         SIGKILL; a process-group-scoped kill then reaps it.
#   S6 -- (informative, not gating) jailer under the unprivileged user.
#
# Usage: python3 run-spike.py [--work DIR]
#   expects: DIR/bin/firecracker (get-firecracker.sh)
#            DIR/out/{vmlinux,rootdisk.ext4} (build-guest.sh)
#   writes:  DIR/logs/{results.jsonl,console-s2.log,...}

import argparse
import hashlib
import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time

CONTROL_PORT = 52000
GUEST_CID = 3
BOOT_BUDGET_S = 2.0
BOOT_ARGS = "console=ttyS0 reboot=k panic=1 pci=off root=/dev/vda ro init=/init"

RESULTS = []


def record(arm, verdict, detail):
    entry = {
        "arm": arm,
        "verdict": verdict,
        "detail": detail,
        "recorded_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    RESULTS.append(entry)
    print(f"[{arm}] {verdict}: {json.dumps(detail)}", flush=True)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def curl_api(api_sock, method, path, body):
    cmd = [
        "curl", "-s", "-o", "/dev/null", "-w", "%{http_code}",
        "--unix-socket", api_sock, "-X", method,
        f"http://localhost{path}",
        "-H", "Content-Type: application/json",
        "-d", json.dumps(body),
    ]
    out = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
    return out.stdout.strip()


def wait_for(path, timeout=5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if os.path.exists(path):
            return True
        time.sleep(0.05)
    return False


def echo_listener(uds_path, state):
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    srv.bind(uds_path)
    srv.listen(1)
    srv.settimeout(25)
    try:
        conn, _ = srv.accept()
        state["accepted"] = True
        total = 0
        while True:
            data = conn.recv(4096)
            if not data:
                break
            conn.sendall(data)
            total += len(data)
        state["bytes_echoed"] = total
        conn.close()
    except socket.timeout:
        state["accepted"] = False
    finally:
        srv.close()


def arm_s1(fc):
    detail = {"uid": os.getuid(), "gid": os.getgid()}
    try:
        fd = os.open("/dev/kvm", os.O_RDWR)
        os.close(fd)
        detail["kvm_open_rw"] = "ok"
        st = os.stat("/dev/kvm")
        detail["kvm_mode"] = oct(st.st_mode & 0o777)
    except OSError as e:
        detail["kvm_open_rw"] = f"FAIL: {e}"
        record("S1", "NO-GO", detail)
        return False
    try:
        v = subprocess.run([fc, "--version"], capture_output=True, text=True,
                           timeout=10)
        detail["firecracker_version"] = v.stdout.splitlines()[0].strip()
        detail["firecracker_sha256"] = sha256_file(fc)
    except Exception as e:  # noqa: BLE001 - spike-grade reporting
        detail["firecracker_version"] = f"FAIL: {e}"
        record("S1", "NO-GO", detail)
        return False
    record("S1", "GO", detail)
    return True


def arm_boot(fc, work, logs):
    """Runs the VM once; covers S2 (boot budget), S3 (vsock echo), S4 (RO/tmpfs)."""
    api_sock = os.path.join(work, "fc-api.sock")
    v_sock = os.path.join(work, "fc-vsock.sock")
    for p in (api_sock, v_sock, v_sock + f"_{CONTROL_PORT}"):
        if os.path.exists(p):
            os.unlink(p)

    listener_state = {}
    t = threading.Thread(target=echo_listener,
                         args=(v_sock + f"_{CONTROL_PORT}", listener_state),
                         daemon=True)
    t.start()

    console_path = os.path.join(logs, "console-s2.log")
    console = open(console_path, "wb")
    t_spawn = time.monotonic()
    fc_proc = subprocess.Popen([fc, "--api-sock", api_sock],
                               stdout=console, stderr=subprocess.STDOUT,
                               start_new_session=True)
    try:
        if not wait_for(api_sock):
            raise RuntimeError("API socket never appeared")
        vmlinux = os.path.join(work, "out", "vmlinux")
        rootdisk = os.path.join(work, "out", "rootdisk.ext4")
        steps = [
            ("PUT", "/machine-config", {"vcpu_count": 1, "mem_size_mib": 128}),
            ("PUT", "/boot-source",
             {"kernel_image_path": vmlinux, "boot_args": BOOT_ARGS}),
            ("PUT", "/drives/rootfs",
             {"drive_id": "rootfs", "path_on_host": rootdisk,
              "is_root_device": True, "is_read_only": True}),
            ("PUT", "/vsock", {"guest_cid": GUEST_CID, "uds_path": v_sock}),
        ]
        for method, path, body in steps:
            code = curl_api(api_sock, method, path, body)
            if code not in ("200", "204"):
                raise RuntimeError(f"{method} {path} -> HTTP {code}")
        t_start = time.monotonic()
        code = curl_api(api_sock, "PUT", "/actions",
                        {"action_type": "InstanceStart"})
        if code not in ("200", "204"):
            raise RuntimeError(f"InstanceStart -> HTTP {code}")
        fc_proc.wait(timeout=30)
        t_exit = time.monotonic()
    except Exception as e:  # noqa: BLE001
        fc_proc.kill()
        record("S2", "NO-GO", {"error": str(e)})
        record("S3", "NO-GO", {"error": "vm run failed"})
        record("S4", "NO-GO", {"error": "vm run failed"})
        return False
    finally:
        console.close()
    t.join(timeout=5)

    with open(console_path, "rb") as f:
        console_text = f.read().decode("utf-8", errors="replace")
    result_line = next((ln for ln in console_text.splitlines()
                        if ln.startswith("SPIKE-RESULT:")), None)
    if result_line is None:
        record("S2", "NO-GO", {"error": "no SPIKE-RESULT on console",
                               "console_tail": console_text[-500:]})
        record("S3", "NO-GO", {"error": "no SPIKE-RESULT"})
        record("S4", "NO-GO", {"error": "no SPIKE-RESULT"})
        return False
    fields = dict(kv.split("=", 1)
                  for kv in result_line.removeprefix("SPIKE-RESULT:").split())

    boot_s = float(fields.get("boot_to_init_s", "-1"))
    s2_detail = {
        "boot_to_init_s": boot_s,
        "budget_s": BOOT_BUDGET_S,
        "host_instancestart_to_exit_s": round(t_exit - t_start, 3),
        "host_spawn_to_exit_s": round(t_exit - t_spawn, 3),
    }
    s2_go = 0 < boot_s <= BOOT_BUDGET_S
    record("S2", "GO" if s2_go else "NO-GO", s2_detail)

    s3_detail = {
        "guest": fields.get("s3"),
        "host_accepted": listener_state.get("accepted", False),
        "host_bytes_echoed": listener_state.get("bytes_echoed", 0),
        "mux_socket": os.path.basename(v_sock) + f"_{CONTROL_PORT}",
    }
    s3_go = fields.get("s3") == "OK" and listener_state.get("accepted")
    record("S3", "GO" if s3_go else "NO-GO", s3_detail)

    s4_detail = {"rootfs_write": fields.get("s4a"),
                 "tmpfs_write": fields.get("s4b")}
    s4_go = fields.get("s4a") == "EROFS" and fields.get("s4b") == "OK"
    record("S4", "GO" if s4_go else "NO-GO", s4_detail)
    return s2_go and s3_go and s4_go


def arm_s5(fc, work):
    api_sock = os.path.join(work, "fc-s5-api.sock")
    if os.path.exists(api_sock):
        os.unlink(api_sock)
    # A spawner (its own session/pgid) launches firecracker in the background
    # and idles; firecracker inherits the spawner's process group.
    spawner = subprocess.Popen(
        ["bash", "-c",
         f'"{fc}" --api-sock "{api_sock}" >/dev/null 2>&1 & echo $!; wait'],
        stdout=subprocess.PIPE, text=True, start_new_session=True)
    detail = {}
    try:
        fc_pid = int(spawner.stdout.readline().strip())
        detail["fc_pid"] = fc_pid
        if not wait_for(api_sock):
            raise RuntimeError("S5 firecracker never bound its API socket")
        pgid = os.getpgid(fc_pid)
        detail["pgid"] = pgid
        os.kill(spawner.pid, signal.SIGKILL)
        spawner.wait(timeout=5)
        time.sleep(0.5)
        survived = os.path.exists(f"/proc/{fc_pid}")
        detail["survives_spawner_sigkill"] = survived
        os.killpg(pgid, signal.SIGKILL)
        time.sleep(0.5)
        reaped = not os.path.exists(f"/proc/{fc_pid}")
        detail["pgid_kill_reaps"] = reaped
        go = survived and reaped
        record("S5", "GO" if go else "NO-GO", detail)
        return go
    except Exception as e:  # noqa: BLE001
        detail["error"] = str(e)
        record("S5", "NO-GO", detail)
        try:
            os.killpg(os.getpgid(spawner.pid), signal.SIGKILL)
        except OSError:
            pass
        return False


def arm_s6(work):
    jailer = os.path.join(work, "bin", "jailer")
    fc = os.path.join(work, "bin", "firecracker")
    detail = {}
    if not os.path.exists(jailer):
        detail["note"] = "jailer binary not present"
        record("S6", "INFORMATIVE", detail)
        return
    os.makedirs(os.path.join(work, "jail"), exist_ok=True)
    r = subprocess.run(
        [jailer, "--id", "spike-s6", "--exec-file", fc,
         "--uid", str(os.getuid()), "--gid", str(os.getgid()),
         "--chroot-base-dir", os.path.join(work, "jail"),
         "--", "--version"],
        capture_output=True, text=True, timeout=15)
    detail["exit_code"] = r.returncode
    detail["stderr_head"] = (r.stderr or r.stdout).strip()[:300]
    detail["runs_unprivileged"] = r.returncode == 0
    record("S6", "INFORMATIVE", detail)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", default=os.path.expanduser("~/fc-spike"))
    args = ap.parse_args()
    work = args.work
    logs = os.path.join(work, "logs")
    os.makedirs(logs, exist_ok=True)
    fc = os.path.join(work, "bin", "firecracker")

    uname = os.uname()
    record("ENV", "-", {
        "host": uname.nodename,
        "kernel": uname.release,
        "arch": uname.machine,
        "vmlinux_sha256": sha256_file(os.path.join(work, "out", "vmlinux")),
        "rootdisk_sha256": sha256_file(
            os.path.join(work, "out", "rootdisk.ext4")),
    })

    ok = arm_s1(fc)
    ok = arm_boot(fc, work, logs) and ok
    ok = arm_s5(fc, work) and ok
    arm_s6(work)

    with open(os.path.join(logs, "results.jsonl"), "w") as f:
        for entry in RESULTS:
            f.write(json.dumps(entry) + "\n")

    gating = [r for r in RESULTS if r["arm"] in ("S1", "S2", "S3", "S4", "S5")]
    go = all(r["verdict"] == "GO" for r in gating)
    print(f"\nOVERALL: {'GO' if go else 'NO-GO'} "
          f"({sum(r['verdict'] == 'GO' for r in gating)}/5 gating arms GO)",
          flush=True)
    sys.exit(0 if go else 1)


if __name__ == "__main__":
    main()
