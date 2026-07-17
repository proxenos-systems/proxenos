// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Minimal PID-1 for the ADR-0023 Firecracker spike guest. From inside the
// micro-VM it exercises:
//   S3 -- guest-initiated AF_VSOCK dial to host CID 2 port 52000 + a full
//         echo round-trip (the exact direction and port the sandbox control
//         channel uses: the guest entrypoint dials, the daemon accepts);
//   S4 -- RO rootdisk enforcement (a write to / must fail EROFS) and a tmpfs
//         mount + write (must succeed);
// and reports boot-to-init via /proc/uptime (the S2 boot-budget number).
// It prints one machine-parseable SPIKE-RESULT line on the serial console,
// then requests reboot -- which Firecracker treats as guest shutdown, so the
// VMM process exits and the host driver observes a clean end-of-VM.

#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/reboot.h>
#include <sys/socket.h>
#include <unistd.h>
#include <linux/vm_sockets.h>

#define VSOCK_HOST_CID 2u
#define CONTROL_PORT 52000u
// 64 bytes -- a control-frame-sized payload, not a single byte.
#define PAYLOAD "PROXENOS-FC-SPIKE-HELLO:0123456789abcdef0123456789abcdef:END\n"

static double boot_to_init(void) {
    char buf[64] = {0};
    int fd = open("/proc/uptime", O_RDONLY);
    if (fd < 0) return -1.0;
    ssize_t n = read(fd, buf, sizeof(buf) - 1);
    close(fd);
    if (n <= 0) return -1.0;
    double up = -1.0;
    sscanf(buf, "%lf", &up);
    return up;
}

static const char *probe_rootfs_ro(void) {
    int fd = open("/probe-write", O_CREAT | O_WRONLY, 0644);
    if (fd >= 0) {
        close(fd);
        unlink("/probe-write");
        return "FAIL-writable";
    }
    return errno == EROFS ? "EROFS" : "FAIL-other-errno";
}

static const char *probe_tmpfs(void) {
    if (mount("tmpfs", "/tmp", "tmpfs", 0, "size=8m") != 0) return "FAIL-mount";
    int fd = open("/tmp/probe", O_CREAT | O_WRONLY, 0644);
    if (fd < 0) return "FAIL-open";
    ssize_t n = write(fd, "ok", 2);
    close(fd);
    return n == 2 ? "OK" : "FAIL-write";
}

static const char *probe_vsock_echo(void) {
    int s = socket(AF_VSOCK, SOCK_STREAM, 0);
    if (s < 0) return "FAIL-socket";
    struct sockaddr_vm sa = {0};
    sa.svm_family = AF_VSOCK;
    sa.svm_port = CONTROL_PORT;
    sa.svm_cid = VSOCK_HOST_CID;
    if (connect(s, (struct sockaddr *)&sa, sizeof(sa)) != 0) {
        close(s);
        return "FAIL-connect";
    }
    size_t len = strlen(PAYLOAD);
    if (write(s, PAYLOAD, len) != (ssize_t)len) {
        close(s);
        return "FAIL-send";
    }
    char back[256] = {0};
    size_t got = 0;
    while (got < len) {
        ssize_t n = read(s, back + got, sizeof(back) - 1 - got);
        if (n <= 0) {
            close(s);
            return "FAIL-recv";
        }
        got += (size_t)n;
    }
    close(s);
    return memcmp(back, PAYLOAD, len) == 0 ? "OK" : "FAIL-mismatch";
}

int main(void) {
    mount("proc", "/proc", "proc", 0, "");
    double up = boot_to_init();
    const char *s4a = probe_rootfs_ro();
    const char *s4b = probe_tmpfs();
    const char *s3 = probe_vsock_echo();
    printf("SPIKE-RESULT: boot_to_init_s=%.2f s3=%s s4a=%s s4b=%s\n",
           up, s3, s4a, s4b);
    fflush(stdout);
    sync();
    reboot(RB_AUTOBOOT); // Firecracker: guest reboot => VMM shutdown/exit
    return 0;
}
