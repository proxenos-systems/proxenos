#!/usr/bin/env bun
// agent-tap.ts — a logging ssh-agent passthrough for the gortyn session-bind
// survey (gortyn/phase-3 evidence: how often do real clients bind a signature
// to a destination?).
//
// The tap is a PURE observer: every byte is forwarded verbatim in both
// directions and no frame is ever rewritten, dropped, or reordered. It parses
// a copy of the stream to emit one JSONL record per ssh-agent message.
//
// Hygiene contract (scripts/check_evidence.sh enforces): no private key
// material, no signature bytes, no to-be-signed payloads, and no raw session
// identifiers are ever written to results/ — only message types, public-key
// fingerprints, parsed metadata fields, byte counts, and short digests.
//
//   SURVEY_UPSTREAM_SOCK   the real agent to forward to (required)
//   SURVEY_TAP_SOCK        the unix socket to listen on (this or _TAP_PORT)
//   SURVEY_TAP_PORT        loopback TCP port to listen on instead — the
//                          containerized old-client leg reaches the tap this
//                          way, because a unix socket does not survive a
//                          Docker Desktop bind mount. Loopback only.
//   SURVEY_CLIENT          leg label recorded on every record (default "unknown")
//   SURVEY_OUT             JSONL output path (default results/session-bind.jsonl)

const UPSTREAM = process.env.SURVEY_UPSTREAM_SOCK;
const LISTEN = process.env.SURVEY_TAP_SOCK;
const PORT = process.env.SURVEY_TAP_PORT ? Number(process.env.SURVEY_TAP_PORT) : null;
const CLIENT = process.env.SURVEY_CLIENT ?? "unknown";
const OUT = process.env.SURVEY_OUT ?? "results/session-bind.jsonl";

if (!UPSTREAM || (!LISTEN && PORT === null)) {
  console.error("agent-tap: SURVEY_UPSTREAM_SOCK and one of SURVEY_TAP_SOCK / SURVEY_TAP_PORT are required");
  process.exit(2);
}

// draft-miller-ssh-agent message numbers. The client->agent set is the one the
// gortyn/phase-3 allow-list decision (locked decision 2) enumerates.
const C2A: Record<number, string> = {
  11: "REQUEST_IDENTITIES",
  13: "SIGN_REQUEST",
  17: "ADD_IDENTITY",
  18: "REMOVE_IDENTITY",
  19: "REMOVE_ALL_IDENTITIES",
  20: "ADD_SMARTCARD_KEY",
  21: "REMOVE_SMARTCARD_KEY",
  22: "LOCK",
  23: "UNLOCK",
  25: "ADD_ID_CONSTRAINED",
  26: "ADD_SMARTCARD_KEY_CONSTRAINED",
  27: "EXTENSION",
};
const A2C: Record<number, string> = {
  5: "FAILURE",
  6: "SUCCESS",
  12: "IDENTITIES_ANSWER",
  14: "SIGN_RESPONSE",
  28: "EXTENSION_FAILURE",
  29: "EXTENSION_RESPONSE",
};

const SSH_MSG_USERAUTH_REQUEST = 50;
const SSHSIG_MAGIC = "SSHSIG";

// Append, never truncate: every leg runs its own tap process against one
// evidence file, and `Bun.file().writer()` would truncate on open — which
// silently leaves a NUL-padded file holding only the last leg.
import { appendFileSync } from "node:fs";

const dec = new TextDecoder();

function emit(rec: Record<string, unknown>): void {
  appendFileSync(OUT, JSON.stringify({ ts: new Date().toISOString(), client: CLIENT, ...rec }) + "\n");
}

/** SHA256:<base64-no-pad> — the fingerprint form ssh-add -l prints. */
function fingerprint(blob: Uint8Array): string {
  const h = new Bun.CryptoHasher("sha256").update(blob).digest("base64");
  return "SHA256:" + h.replace(/=+$/, "");
}

/** A short digest, for correlating two opaque blobs without recording either. */
function shortDigest(blob: Uint8Array): string {
  return new Bun.CryptoHasher("sha256").update(blob).digest("hex").slice(0, 16);
}

/** Reader over the SSH wire encoding (RFC 4251 section 5). */
class Reader {
  private o = 0;
  constructor(private readonly b: Uint8Array) {}
  get remaining(): number {
    return this.b.length - this.o;
  }
  u8(): number {
    if (this.remaining < 1) throw new Error("short read: u8");
    return this.b[this.o++]!;
  }
  u32(): number {
    if (this.remaining < 4) throw new Error("short read: u32");
    const v =
      (this.b[this.o]! << 24) | (this.b[this.o + 1]! << 16) | (this.b[this.o + 2]! << 8) | this.b[this.o + 3]!;
    this.o += 4;
    return v >>> 0;
  }
  str(): Uint8Array {
    const n = this.u32();
    if (this.remaining < n) throw new Error("short read: string");
    const s = this.b.subarray(this.o, this.o + n);
    this.o += n;
    return s;
  }
  text(): string {
    return dec.decode(this.str());
  }
}

/** The algorithm name is the first field of any SSH public-key blob. */
function keyAlgorithm(blob: Uint8Array): string | null {
  try {
    return new Reader(blob).text();
  } catch {
    return null;
  }
}

// OpenSSH 8.9 added `publickey-hostbound-v00@openssh.com`, which appends the
// SERVER HOST KEY to the to-be-signed blob. That is a stronger destination
// binding than the session-bind extension: the host is inside the payload the
// agent is asked to sign, so a broker that parses the TBS learns the
// destination even from a client that never sent an extension.
const METHOD_PUBLICKEY = "publickey";
const METHOD_HOSTBOUND = "publickey-hostbound-v00@openssh.com";

type Tbs =
  | {
      kind: "userauth";
      method: string;
      user: string;
      service: string;
      algorithm: string;
      session_digest: string;
      /** Present only for the hostbound method. */
      server_hostkey_fp: string | null;
    }
  | { kind: "sshsig"; namespace: string; hash_algorithm: string }
  | { kind: "unrecognized"; why: string };

/**
 * Classify a SIGN_REQUEST's to-be-signed payload. This mirrors the structural
 * validation gortyn/phase-3 locked decision 3 will enforce — here it only
 * observes, so an unrecognized shape is recorded with WHY, never refused.
 * Recording the reason keeps a parser bug distinguishable from a client that
 * genuinely asked for an opaque signature.
 */
function classifyTbs(data: Uint8Array): Tbs {
  if (data.length >= 6 && dec.decode(data.subarray(0, 6)) === SSHSIG_MAGIC) {
    try {
      const r = new Reader(data.subarray(6));
      const namespace = r.text();
      r.str(); // reserved
      const hash_algorithm = r.text();
      return { kind: "sshsig", namespace, hash_algorithm };
    } catch (e) {
      return { kind: "unrecognized", why: `sshsig: ${e}` };
    }
  }
  try {
    const r = new Reader(data);
    const session = r.str();
    const msg = r.u8();
    if (msg !== SSH_MSG_USERAUTH_REQUEST) return { kind: "unrecognized", why: `msg=${msg}` };
    const user = r.text();
    const service = r.text();
    const method = r.text();
    if (method !== METHOD_PUBLICKEY && method !== METHOD_HOSTBOUND) {
      return { kind: "unrecognized", why: `method=${method}` };
    }
    const flag = r.u8();
    if (flag !== 1) return { kind: "unrecognized", why: `bool=${flag}` };
    const algorithm = r.text();
    r.str(); // the public key being offered
    const server_hostkey_fp = method === METHOD_HOSTBOUND ? fingerprint(r.str()) : null;
    return {
      kind: "userauth",
      method,
      user,
      service,
      algorithm,
      session_digest: shortDigest(session),
      server_hostkey_fp,
    };
  } catch (e) {
    return { kind: "unrecognized", why: `userauth: ${e}` };
  }
}

/** Per-connection state: what the client told the agent about its destination. */
interface ConnState {
  id: number;
  binds: { hostkey_fp: string; session_digest: string; is_forwarding: boolean }[];
  signs: number;
  signs_with_bind: number;
}

let nextConn = 1;
const totals = { signs: 0, signs_with_bind: 0, binds: 0, conns: 0 };

function parseClientMessage(st: ConnState, body: Uint8Array): void {
  const type = body[0]!;
  const name = C2A[type] ?? `UNKNOWN_${type}`;
  const r = new Reader(body.subarray(1));

  if (type === 13) {
    let rec: Record<string, unknown> = { event: "sign_request", conn: st.id, type, name };
    try {
      const keyBlob = r.str();
      const data = r.str();
      const flags = r.u32();
      const tbs = classifyTbs(data);
      const bind = st.binds.length > 0 ? st.binds[st.binds.length - 1]! : null;

      // Two independent destination-binding channels, recorded separately
      // because gortyn/phase-3's `ssh-signing` binding can rest on either:
      //   1. the session-bind extension — an out-of-band statement on this
      //      agent connection, correlated to the signature by session id;
      //   2. the hostbound userauth method — the server host key carried
      //      INSIDE the to-be-signed blob, which needs no extension at all.
      const sessionBound =
        bind !== null && (tbs.kind !== "userauth" || tbs.session_digest === bind.session_digest);
      const tbsHostkey = tbs.kind === "userauth" ? tbs.server_hostkey_fp : null;
      const bound = sessionBound || tbsHostkey !== null;
      st.signs += 1;
      totals.signs += 1;
      if (bound) {
        st.signs_with_bind += 1;
        totals.signs_with_bind += 1;
      }
      rec = {
        ...rec,
        key_fp: fingerprint(keyBlob),
        key_algorithm: keyAlgorithm(keyBlob),
        flags,
        tbs_bytes: data.length,
        tbs,
        session_bind_seen: bind !== null,
        session_bind_matches: sessionBound,
        tbs_carries_hostkey: tbsHostkey !== null,
        destination_bound: bound,
        // When both channels are present they must name the same host; a
        // disagreement would be a finding in its own right.
        hostkey_agreement: bind !== null && tbsHostkey !== null ? bind.hostkey_fp === tbsHostkey : null,
        hostkey_fp: bind?.hostkey_fp ?? tbsHostkey,
        is_forwarding: bind?.is_forwarding ?? null,
      };
    } catch (e) {
      rec = { ...rec, parse_error: String(e) };
    }
    emit(rec);
    return;
  }

  if (type === 27) {
    let rec: Record<string, unknown> = { event: "extension", conn: st.id, type, name };
    try {
      const ext = r.text();
      rec = { ...rec, extension: ext };
      if (ext === "session-bind@openssh.com") {
        const hostkey = r.str();
        const session = r.str();
        const signature = r.str();
        const is_forwarding = r.u8() === 1;
        const bind = {
          hostkey_fp: fingerprint(hostkey),
          session_digest: shortDigest(session),
          is_forwarding,
        };
        st.binds.push(bind);
        totals.binds += 1;
        rec = {
          ...rec,
          hostkey_fp: bind.hostkey_fp,
          hostkey_algorithm: keyAlgorithm(hostkey),
          session_digest: bind.session_digest,
          signature_bytes: signature.length,
          is_forwarding,
        };
      }
    } catch (e) {
      rec = { ...rec, parse_error: String(e) };
    }
    emit(rec);
    return;
  }

  emit({ event: "request", conn: st.id, type, name, body_bytes: body.length });
}

function parseAgentMessage(st: ConnState, body: Uint8Array): void {
  const type = body[0]!;
  const name = A2C[type] ?? `UNKNOWN_${type}`;
  const rec: Record<string, unknown> = { event: "response", conn: st.id, type, name };
  if (type === 12) {
    try {
      const r = new Reader(body.subarray(1));
      const n = r.u32();
      const keys: string[] = [];
      for (let i = 0; i < n; i++) {
        keys.push(fingerprint(r.str()));
        r.str(); // comment
      }
      rec.identities = keys;
    } catch {
      /* a truncated answer is still a recorded response */
    }
  } else if (type === 14) {
    try {
      rec.signature_bytes = new Reader(body.subarray(1)).str().length;
    } catch {
      /* ditto */
    }
  }
  emit(rec);
}

/** Accumulates a byte stream and yields complete length-prefixed frames. */
class Framer {
  private buf = new Uint8Array(0);
  push(chunk: Uint8Array, onFrame: (body: Uint8Array) => void): void {
    const merged = new Uint8Array(this.buf.length + chunk.length);
    merged.set(this.buf, 0);
    merged.set(chunk, this.buf.length);
    this.buf = merged;
    for (;;) {
      if (this.buf.length < 4) return;
      const len = ((this.buf[0]! << 24) | (this.buf[1]! << 16) | (this.buf[2]! << 8) | this.buf[3]!) >>> 0;
      if (len === 0 || this.buf.length < 4 + len) return;
      const body = this.buf.slice(4, 4 + len);
      this.buf = this.buf.slice(4 + len);
      onFrame(body);
    }
  }
}

/**
 * Forwards verbatim: every byte, in order, exactly once.
 *
 * Both properties need the queue to be authoritative once it is non-empty. A
 * partial `write` leaves a remainder pending until the socket's `drain` event,
 * and the two hops read from independent sockets — so a fresh chunk can arrive
 * while the destination is still backpressured. Writing that chunk directly
 * would put it *ahead* of the queued remainder and reorder the stream; and
 * closing the sink while the queue is non-empty would drop those bytes on
 * teardown. Neither is likely over local unix sockets carrying request/response
 * agent traffic, but an instrument whose whole value is byte-exact forwarding
 * should not have the exception.
 */
class Forwarder {
  private queue: Uint8Array[] = [];
  private sink: import("bun").Socket | null = null;
  private ending = false;

  attach(sock: import("bun").Socket): void {
    this.sink = sock;
    this.flush();
  }

  write(chunk: Uint8Array): void {
    // Queue behind anything already pending — never past it.
    if (this.sink === null || this.queue.length > 0) {
      this.queue.push(chunk);
      return;
    }
    const wrote = this.sink.write(chunk);
    if (wrote < chunk.length) this.queue.push(chunk.subarray(wrote));
  }

  /** Resume after backpressure; also the deferred half-close. */
  flush(): void {
    if (this.sink === null) return;
    while (this.queue.length > 0) {
      const chunk = this.queue[0]!;
      const wrote = this.sink.write(chunk);
      if (wrote < chunk.length) {
        this.queue[0] = chunk.subarray(wrote);
        return; // still backpressured; the next drain resumes here
      }
      this.queue.shift();
    }
    if (this.ending) this.sink.end();
  }

  /** Half-close only once the queue has drained, so teardown drops nothing. */
  end(): void {
    this.ending = true;
    this.flush();
  }
}

interface Side {
  state: ConnState;
  framer: Framer;
  toUpstream: Forwarder;
  toClient: Forwarder;
}

type ClientSocket = import("bun").Socket<Side>;

const handlers = {
  async open(client: ClientSocket) {
    const state: ConnState = { id: nextConn++, binds: [], signs: 0, signs_with_bind: 0 };
    totals.conns += 1;
    const side: Side = {
      state,
      framer: new Framer(),
      toUpstream: new Forwarder(),
      toClient: new Forwarder(),
    };
    side.toClient.attach(client);
    client.data = side;
    emit({ event: "connect", conn: state.id });

    const upstreamFramer = new Framer();
    try {
      const up = await Bun.connect({
        unix: UPSTREAM!,
        socket: {
          data(_sock: import("bun").Socket, chunk: Uint8Array) {
            upstreamFramer.push(chunk, (body) => parseAgentMessage(state, body));
            side.toClient.write(chunk);
          },
          drain() {
            side.toClient.flush();
          },
          close() {
            side.toClient.end();
          },
          error(_sock: import("bun").Socket, err: Error) {
            emit({ event: "upstream_error", conn: state.id, error: String(err) });
          },
        },
      });
      side.toUpstream.attach(up);
    } catch (e) {
      emit({ event: "upstream_connect_failed", conn: state.id, error: String(e) });
      client.end();
    }
  },
  data(client: ClientSocket, chunk: Uint8Array) {
    const side = client.data;
    side.framer.push(chunk, (body) => parseClientMessage(side.state, body));
    side.toUpstream.write(chunk);
  },
  drain(client: ClientSocket) {
    client.data.toUpstream.flush();
  },
  close(client: ClientSocket) {
    const st = client.data.state;
    emit({
      event: "disconnect",
      conn: st.id,
      signs: st.signs,
      signs_with_bind: st.signs_with_bind,
      binds: st.binds.length,
    });
    client.data.toUpstream.end();
  },
  error(client: import("bun").Socket<Side>, err: Error) {
    emit({ event: "client_error", conn: client.data.state.id, error: String(err) });
  },
};

const where = LISTEN ?? `127.0.0.1:${PORT}`;
const server =
  LISTEN !== undefined && LISTEN !== null
    ? Bun.listen<Side>({ unix: LISTEN, socket: handlers })
    : Bun.listen<Side>({ hostname: "127.0.0.1", port: PORT!, socket: handlers });

emit({ event: "tap_start", listen: where, upstream: UPSTREAM, out: OUT });
console.error(`agent-tap: listening on ${where} -> ${UPSTREAM} (client=${CLIENT}, out=${OUT})`);

function shutdown(): void {
  emit({ event: "tap_stop", ...totals });
  server.stop(true);
  process.exit(0);
}
process.on("SIGINT", shutdown);
process.on("SIGTERM", shutdown);
