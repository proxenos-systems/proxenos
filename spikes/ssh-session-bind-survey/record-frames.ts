#!/usr/bin/env bun
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// record-frames.ts — a verbatim ssh-agent passthrough that RECORDS every frame
// it forwards, as the golden vectors for `proxenos-ssh-agent-broker`
// (gortyn/3.1). The survey's `agent-tap.ts` is the observer whose hygiene
// contract forbids payload bytes in results/; this recorder is chained in
// front of it — client → recorder → tap → the rig's throwaway agent — and
// writes OUTSIDE results/, so the tap's parsed record for the same run is the
// independent expected-value source and the evidence file stays untouched.
//
// Frames are recorded whole (length word, type byte, contents — exactly what
// the crate's FrameDecoder consumes), base64, one JSONL line each. The bodies
// of the request types that can carry a private key, a PIN or a passphrase
// (ADD_IDENTITY 17, ADD_SMARTCARD_KEY 20, LOCK 22, UNLOCK 23, and the
// constrained forms 25/26) are never written: those lines carry only the type
// and the length, marked `redacted`. A vector run against the rig's agent
// holds only throwaway public keys and signatures over them, but a stray
// `ssh-add` through the recorded socket must still be unable to commit a key.
//
//   RECORD_UPSTREAM_SOCK   where to forward (the tap's listening socket)
//   RECORD_LISTEN_SOCK     the unix socket to listen on (this or _LISTEN_PORT)
//   RECORD_LISTEN_PORT     loopback TCP port instead — for the containerised
//                          old-client leg (a unix socket does not survive a
//                          Docker Desktop bind mount)
//   RECORD_OUT             the JSONL to append to (required)
//   RECORD_LEG             the leg label on every line (default "unknown")
//   RECORD_META            optional JSON object merged into the header line
//                          (ssh -V, host-key algorithm, fingerprints …)

import { appendFileSync } from "node:fs";

const UPSTREAM = process.env.RECORD_UPSTREAM_SOCK;
const LISTEN = process.env.RECORD_LISTEN_SOCK;
const PORT = process.env.RECORD_LISTEN_PORT ? Number(process.env.RECORD_LISTEN_PORT) : null;
const OUT = process.env.RECORD_OUT;
const LEG = process.env.RECORD_LEG ?? "unknown";
const META = process.env.RECORD_META ? JSON.parse(process.env.RECORD_META) : {};

if (!UPSTREAM || (!LISTEN && PORT === null) || !OUT) {
  console.error(
    "record-frames: RECORD_UPSTREAM_SOCK, RECORD_OUT and one of RECORD_LISTEN_SOCK / RECORD_LISTEN_PORT are required",
  );
  process.exit(2);
}

/** Client→agent types whose contents may carry secret material. Never written. */
const REDACTED_TYPES = new Set([17, 20, 22, 23, 25, 26]);

function emit(rec: Record<string, unknown>): void {
  appendFileSync(OUT!, JSON.stringify(rec) + "\n");
}

/** Accumulates a byte stream and yields complete frames, header included. */
class Framer {
  private buf = new Uint8Array(0);
  push(chunk: Uint8Array, onFrame: (whole: Uint8Array) => void): void {
    const merged = new Uint8Array(this.buf.length + chunk.length);
    merged.set(this.buf, 0);
    merged.set(chunk, this.buf.length);
    this.buf = merged;
    for (;;) {
      if (this.buf.length < 4) return;
      const len = ((this.buf[0]! << 24) | (this.buf[1]! << 16) | (this.buf[2]! << 8) | this.buf[3]!) >>> 0;
      if (len === 0 || this.buf.length < 4 + len) return;
      const whole = this.buf.slice(0, 4 + len);
      this.buf = this.buf.slice(4 + len);
      onFrame(whole);
    }
  }
}

/** Forwards verbatim: every byte, in order, exactly once (agent-tap.ts's Forwarder). */
class Forwarder {
  private queue: Uint8Array[] = [];
  private sink: import("bun").Socket | null = null;
  private ending = false;

  attach(sock: import("bun").Socket): void {
    this.sink = sock;
    this.flush();
  }

  write(chunk: Uint8Array): void {
    if (this.sink === null || this.queue.length > 0) {
      this.queue.push(chunk);
      return;
    }
    const wrote = this.sink.write(chunk);
    if (wrote < chunk.length) this.queue.push(chunk.subarray(wrote));
  }

  flush(): void {
    if (this.sink === null) return;
    while (this.queue.length > 0) {
      const chunk = this.queue[0]!;
      const wrote = this.sink.write(chunk);
      if (wrote < chunk.length) {
        this.queue[0] = chunk.subarray(wrote);
        return;
      }
      this.queue.shift();
    }
    if (this.ending) this.sink.end();
  }

  end(): void {
    this.ending = true;
    this.flush();
  }
}

interface Side {
  conn: number;
  seq: number;
  framer: Framer;
  toUpstream: Forwarder;
  toClient: Forwarder;
}

type ClientSocket = import("bun").Socket<Side>;

let nextConn = 1;

function record(side: Side, dir: "c2a" | "a2c", whole: Uint8Array): void {
  const type = whole[4]!;
  const line: Record<string, unknown> = { leg: LEG, conn: side.conn, seq: side.seq++, dir, type, len: whole.length };
  if (dir === "c2a" && REDACTED_TYPES.has(type)) {
    line.redacted = true;
  } else {
    line.b64 = Buffer.from(whole).toString("base64");
  }
  emit(line);
}

const handlers = {
  async open(client: ClientSocket) {
    const side: Side = {
      conn: nextConn++,
      seq: 0,
      framer: new Framer(),
      toUpstream: new Forwarder(),
      toClient: new Forwarder(),
    };
    side.toClient.attach(client);
    client.data = side;
    emit({ leg: LEG, conn: side.conn, event: "connect" });

    const upstreamFramer = new Framer();
    try {
      const up = await Bun.connect({
        unix: UPSTREAM!,
        socket: {
          data(_sock: import("bun").Socket, chunk: Uint8Array) {
            upstreamFramer.push(chunk, (whole) => record(side, "a2c", whole));
            side.toClient.write(chunk);
          },
          drain() {
            side.toClient.flush();
          },
          close() {
            side.toClient.end();
          },
          error(_sock: import("bun").Socket, err: Error) {
            emit({ leg: LEG, conn: side.conn, event: "upstream_error", error: String(err) });
          },
        },
      });
      side.toUpstream.attach(up);
    } catch (e) {
      emit({ leg: LEG, conn: side.conn, event: "upstream_connect_failed", error: String(e) });
      client.end();
    }
  },
  data(client: ClientSocket, chunk: Uint8Array) {
    const side = client.data;
    side.framer.push(chunk, (whole) => record(side, "c2a", whole));
    side.toUpstream.write(chunk);
  },
  drain(client: ClientSocket) {
    client.data.toUpstream.flush();
  },
  close(client: ClientSocket) {
    emit({ leg: LEG, conn: client.data.conn, event: "disconnect", frames: client.data.seq });
    client.data.toUpstream.end();
  },
  error(client: ClientSocket, err: Error) {
    emit({ leg: LEG, conn: client.data.conn, event: "client_error", error: String(err) });
  },
};

const server =
  LISTEN !== undefined && LISTEN !== null
    ? Bun.listen<Side>({ unix: LISTEN, socket: handlers })
    : Bun.listen<Side>({ hostname: "127.0.0.1", port: PORT!, socket: handlers });

emit({ leg: LEG, header: true, recorded: new Date().toISOString(), redacted_types: [...REDACTED_TYPES], ...META });
console.error(`record-frames: listening on ${LISTEN ?? `127.0.0.1:${PORT}`} -> ${UPSTREAM} (leg=${LEG}, out=${OUT})`);

function shutdown(): void {
  emit({ leg: LEG, event: "stop", connections: nextConn - 1 });
  server.stop(true);
  process.exit(0);
}
process.on("SIGINT", shutdown);
process.on("SIGTERM", shutdown);
