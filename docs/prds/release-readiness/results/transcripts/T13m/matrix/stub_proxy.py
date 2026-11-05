#!/usr/bin/env python3
# Client-matrix stub (future/0214 Acceptance 3): answers every CONNECT with one
# fixed refusal shape, then closes. Never dials anything. Each CONNECT head is
# logged (one line) so the driver can count a client's retries.
import socket
import sys
import threading

BODY = (
    "proxenos egress refused this connection: destination_not_in_policy. "
    "MARKER_BODY. Details: /run/proxenos/egress-refusal\n"
)
BODY_502 = (
    "proxenos egress could not resolve this name: dns_resolution_failed. "
    "MARKER_BODY. Details: /run/proxenos/egress-refusal\n"
)


def shape(variant: str) -> bytes:
    def with_body(status: str, body: str) -> bytes:
        b = body.encode("ascii")
        return (
            f"{status}\r\nContent-Type: text/plain\r\nContent-Length: {len(b)}\r\n"
            f"Connection: close\r\n\r\n"
        ).encode("ascii") + b

    return {
        # today's bytes
        "v0": b"HTTP/1.1 403 Forbidden\r\n\r\n",
        # the bare registered reason as the phrase, no body
        "v1": b"HTTP/1.1 403 destination_not_in_policy\r\n\r\n",
        # bare reason phrase + body
        "v2": with_body("HTTP/1.1 403 destination_not_in_policy", BODY),
        # prefixed phrase with spaces + body
        "v3": with_body("HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy)", BODY),
        # prefixed phrase carrying the file pointer, no body
        "v5": b"HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy; why: /run/proxenos/egress-refusal)\r\n\r\n",
        # the dns 502 with a reason phrase + body
        "v4": with_body("HTTP/1.1 502 dns_resolution_failed", BODY_502),
    }[variant]


def serve(port: int, variant: str, log_path: str) -> None:
    reply = shape(variant)
    lock = threading.Lock()
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", port))
    srv.listen(64)

    def handle(conn: socket.socket) -> None:
        try:
            conn.settimeout(10)
            buf = b""
            while b"\r\n\r\n" not in buf and len(buf) < 16384:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                buf += chunk
            first = buf.split(b"\r\n", 1)[0].decode("latin-1")
            with lock, open(log_path, "a") as log:
                log.write(first + "\n")
            conn.sendall(reply)
            conn.shutdown(socket.SHUT_WR)
        except OSError:
            pass
        finally:
            conn.close()

    while True:
        conn, _ = srv.accept()
        threading.Thread(target=handle, args=(conn,), daemon=True).start()


if __name__ == "__main__":
    serve(int(sys.argv[1]), sys.argv[2], sys.argv[3])
