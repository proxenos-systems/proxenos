#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7d MEASUREMENT ONLY. Arm (b): inside an unprivileged user + mount namespace
# (run under `unshare --user --map-root-user --mount`), which read-only
# remount of a BIND of SRC succeeds: the bare MS_RDONLY|MS_REMOUNT|MS_BIND
# libcontainer 0.6.0 uses, a remount that re-states the source's locked flags,
# and mount_setattr(MOUNT_ATTR_RDONLY)? Then: does chmod/utime on the RO bind
# get EROFS?
import ctypes, ctypes.util, os, sys
libc = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)
MS_RDONLY, MS_NOSUID, MS_NODEV, MS_NOEXEC = 1, 2, 4, 8
MS_REMOUNT, MS_BIND, MS_REC = 32, 4096, 16384
MS_NOATIME, MS_NODIRATIME, MS_RELATIME, MS_STRICTATIME = 1024, 2048, 1 << 21, 1 << 24
ST = {"nosuid": MS_NOSUID, "nodev": MS_NODEV, "noexec": MS_NOEXEC,
      "noatime": MS_NOATIME, "nodiratime": MS_NODIRATIME, "relatime": MS_RELATIME}
SYS_MOUNT_SETATTR, AT_FDCWD, AT_RECURSIVE, MOUNT_ATTR_RDONLY = 442, -100, 0x8000, 0x1

def mount(src, tgt, flags):
    r = libc.mount(src.encode() if src else None, tgt.encode(), None, ctypes.c_ulong(flags), None)
    return "ok" if r == 0 else os.strerror(ctypes.get_errno())

def opts_of(path):
    best = None
    for line in open("/proc/self/mountinfo"):
        f = line.split()
        mp, opts = f[4], f[5]
        if path == mp or path.startswith(mp.rstrip("/") + "/"):
            if best is None or len(mp) > len(best[0]):
                best = (mp, opts)
    return best

class MountAttr(ctypes.Structure):
    _fields_ = [("attr_set", ctypes.c_uint64), ("attr_clr", ctypes.c_uint64),
                ("propagation", ctypes.c_uint64), ("userns_fd", ctypes.c_uint64)]

def mount_setattr_ro(tgt):
    a = MountAttr(MOUNT_ATTR_RDONLY, 0, 0, 0)
    r = libc.syscall(ctypes.c_long(SYS_MOUNT_SETATTR), ctypes.c_int(AT_FDCWD), tgt.encode(),
                     ctypes.c_uint(0), ctypes.byref(a), ctypes.c_size_t(ctypes.sizeof(a)))
    return "ok" if r == 0 else os.strerror(ctypes.get_errno())

def try_meta(tgt):
    p = os.path.join(tgt, "f")
    out = []
    for name, fn in [("chmod", lambda: os.chmod(p, 0)), ("utime", lambda: os.utime(p, (0, 0))),
                     ("write", lambda: open(p, "a").write("x"))]:
        try:
            fn(); out.append(f"{name}=allowed")
        except OSError as e:
            out.append(f"{name}={os.strerror(e.errno)}")
    return " ".join(out)

src = sys.argv[1]
print(f"uid_map: {open('/proc/self/uid_map').read().split()}  src={src}  src_mount={opts_of(src)}")
for arm in ["bare", "locked-flags-restated", "mount_setattr"]:
    tgt = os.path.join(src, f"..", f"tgt-{arm}")
    tgt = os.path.realpath(tgt); os.makedirs(tgt, exist_ok=True)
    r = mount(src, tgt, MS_BIND)
    if r != "ok":
        print(f"[{arm}] bind: {r}"); continue
    if arm == "bare":
        res = mount(None, tgt, MS_RDONLY | MS_REMOUNT | MS_BIND)
    elif arm == "locked-flags-restated":
        opts = opts_of(tgt)[1].split(",")
        extra = 0
        for o in opts:
            extra |= ST.get(o, 0)
        res = mount(None, tgt, MS_RDONLY | MS_REMOUNT | MS_BIND | extra) + f" (restated {[o for o in opts if o in ST]})"
    else:
        res = mount_setattr_ro(tgt)
    print(f"[{arm}] ro: {res} -> now {opts_of(tgt)[1]} ; {try_meta(tgt)}")
