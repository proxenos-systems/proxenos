// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Connect-from-guest PID-1 init for the proxenos-hcs binding smoke test.
//
// The PRODUCTION host-listen direction (the spike's guest LISTENED and the host
// connected; production mirrors the macOS AVF model — the host listens, the guest
// dials out). This /init connects to the host on vsock port 52000 (retrying while
// the host's HvSocketListener comes up), sends a marker the host asserts on, drains
// until the host closes, then powers the VM off.
//
// Built fully static and packed as the sole file (/init) of a single-file
// initramfs (no rootfs disk, no kernel modules): the reference kernels build
// hv_sock in (CONFIG_HYPERV_VSOCKETS=y), so AF_VSOCK is live at userspace start.
// THROWAWAY smoke fixture — the production guest image is M12.4.

#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/socket.h>
#include <sys/mount.h>
#include <sys/reboot.h>

#include <linux/vm_sockets.h>

#ifndef AF_VSOCK
#define AF_VSOCK 40
#endif

#define SMOKE_PORT 52000
#define SMOKE_TAG "PROXENOS-HCS-SMOKE"
#define SMOKE_MARKER "PROXENOS-HCS-SMOKE-HELLO\n"

static int g_con = -1;

static void logline(const char *s) {
    if (g_con < 0) return;
    write(g_con, SMOKE_TAG ": ", sizeof(SMOKE_TAG) + 1);
    write(g_con, s, strlen(s));
    write(g_con, "\n", 1);
}

int main(void) {
    // Reach the serial console even on a kernel without DEVTMPFS auto-mount.
    mkdir("/dev", 0755);
    mount("devtmpfs", "/dev", "devtmpfs", 0, NULL); // ignore EBUSY if already mounted
    mkdir("/proc", 0755);
    mount("proc", "/proc", "proc", 0, NULL);

    g_con = open("/dev/console", O_WRONLY);
    if (g_con < 0) g_con = open("/dev/ttyS0", O_WRONLY);

    logline("init up (connect guest)");

    int c = -1;
    for (int attempt = 0; attempt < 600; attempt++) { // ~60s at 100ms
        int s = socket(AF_VSOCK, SOCK_STREAM, 0);
        if (s < 0) { logline("socket(AF_VSOCK) FAILED"); goto off; }

        struct sockaddr_vm addr;
        memset(&addr, 0, sizeof(addr));
        addr.svm_family = AF_VSOCK;
        addr.svm_cid = VMADDR_CID_HOST; // 2 — dial the host
        addr.svm_port = SMOKE_PORT;

        if (connect(s, (struct sockaddr *)&addr, sizeof(addr)) == 0) {
            c = s;
            break;
        }
        close(s);
        usleep(100 * 1000);
    }
    if (c < 0) { logline("connect to host FAILED"); goto off; }
    logline("connected to host");

    // Frame mode (M12.3): when the kernel cmdline carries `proxenos.smoke=frame`,
    // prefix the marker with an empty length-delimited prost frame (4 zero bytes =
    // a 0-length PingRequest) so the host can prove `Connection::recv` drives a real
    // AF_HYPERV socket. Absent the token (the hcs_smoke test passes none), the wire
    // stream is byte-identical to before — marker only.
    int frame_mode = 0;
    {
        int f = open("/proc/cmdline", O_RDONLY);
        if (f >= 0) {
            char cl[1024];
            ssize_t n = read(f, cl, sizeof(cl) - 1);
            close(f);
            if (n > 0) {
                cl[n] = '\0';
                if (strstr(cl, "proxenos.smoke=frame")) frame_mode = 1;
            }
        }
    }
    if (frame_mode) {
        logline("frame mode: sending empty length-delimited frame");
        unsigned char frame[4] = {0, 0, 0, 0};
        write(c, frame, sizeof(frame));
    }

    write(c, SMOKE_MARKER, strlen(SMOKE_MARKER));
    logline("sent marker");

    // Drain until the host closes the connection, then power off.
    char buf[64];
    while (read(c, buf, sizeof(buf)) > 0) { /* discard */ }
    close(c);

off:
    logline("powering off");
    sync();
    reboot(RB_POWER_OFF);
    reboot(RB_AUTOBOOT); // fallback: reset; StopOnReset stops the VM
    for (;;) pause();
    return 0;
}
