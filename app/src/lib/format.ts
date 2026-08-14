// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Presentation helpers: the wire carries append-only discriminant
// strings and RFC 3339 timestamps; everything reader-facing maps here.

/** Friendly label for a backend-kind discriminant. */
export function backendKindLabel(kind: string): string {
  switch (kind) {
    case "mlx":
      return "oMLX";
    case "lemonade":
      return "Lemonade";
    case "vllm":
      return "vLLM";
    case "lm_studio":
      return "LM Studio";
    case "openai_compatible":
      return "OpenAI-compatible";
    case "anthropic":
      return "Anthropic";
    case "openai":
      return "OpenAI";
    case "google":
      return "Google";
    default:
      return kind;
  }
}

/** Relative time for an RFC 3339 timestamp ("3m ago"); "never" for
 * null (the probe hasn't written yet). Pass a reactive `now` to make
 * rendered cells tick. */
export function relTime(ts: string | null, now: number = Date.now()): string {
  if (!ts) return "never";
  const then = Date.parse(ts);
  if (Number.isNaN(then)) return ts;
  const secs = Math.max(0, Math.round((now - then) / 1000));
  if (secs < 60) return `${secs}s ago`;
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.round(mins / 60);
  if (hours < 48) return `${hours}h ago`;
  return `${Math.round(hours / 24)}d ago`;
}

/** First `n` chars of an id (device UUID or endpoint-id hex) for
 * table cells; pair with `title={full}` so the whole id stays a hover
 * away. */
export function shortId(id: string, n: number = 8): string {
  return id.length > n ? id.slice(0, n) : id;
}

/** Advisory smoothed RTT -> "12 ms"; null (unmeasured) -> "—". */
export function rttLabel(ms: number | null): string {
  return ms == null ? "—" : `${ms} ms`;
}

/** Canonical relay-URL form for name lookups: WHATWG-normalized when
 * parseable, raw otherwise. The peer row's `relay_url` is the
 * transport's normalized form (trailing slash); the authorized
 * ceiling's `url` is the signed raw string as minted — the two differ
 * by exactly that normalization, so both sides of a name lookup must
 * pass through here (m65-surfaced). */
export function canonRelayUrl(u: string): string {
  try {
    return new URL(u).toString();
  } catch {
    return u;
  }
}

/** Last-sampled path -> "direct" / "relay (fsn1)" / "mixed (fsn1)" /
 * "unknown"; null (never sampled) -> "—". A relay-involved path names
 * its relay: the ceremony name resolved from the authorized ceiling by
 * URL (canonicalized both sides), falling back to the URL's host (a
 * peer can sit on a relay outside this seat's ceiling), then the raw
 * string. */
export function pathLabel(
  kind: string | null,
  relayUrl: string | null,
  nameByUrl: ReadonlyMap<string, string>,
): string {
  if (!kind) return "—";
  if (!relayUrl) return kind;
  let relay = nameByUrl.get(canonRelayUrl(relayUrl));
  if (!relay) {
    try {
      relay = new URL(relayUrl).host;
    } catch {
      relay = relayUrl;
    }
  }
  return `${kind} (${relay})`;
}

/** A `GoneReason` string -> a compact label: the family with
 * underscores spaced ("keepalive_timeout" -> "keepalive timeout");
 * parametrized reasons ("peer_closed(code=…)", "transport_error(…)")
 * collapse to the family — the raw string belongs in `title=`. Unknown
 * future families fall through the same rule (the vocab is
 * append-only). */
export function goneReasonLabel(reason: string): string {
  return reason.split("(")[0].replaceAll("_", " ").trim();
}

/** Context window in tokens -> compact label (131072 -> "128k"). */
export function contextLabel(n: number | null): string {
  if (n == null) return "—";
  if (n >= 1024) return `${Math.round(n / 1024)}k`;
  return String(n);
}

/** `route.decided` requestor_context -> label: the empty/absent
 * context is a dry-run (the 7.2 attribution convention). */
export function requestorLabel(ctx: string | null): string {
  if (!ctx) return "dry-run";
  if (ctx === "host-loopback") return "endpoint";
  if (ctx.startsWith("sandbox:")) {
    return `sandbox ${ctx.slice("sandbox:".length, "sandbox:".length + 8)}`;
  }
  return ctx;
}

/** A USD-per-Mtok price -> compact label. Prices arrive as f64 and
 * routinely carry float-representation artifacts — the daemon's
 * per-token→per-Mtok conversion turns a provider's clean $0.8 into
 * 0.7999999999999999 (0.0000008 * 1e6). We round to 4 SIGNIFICANT
 * figures, not a fixed number of decimals: that collapses the artifact
 * (-> "0.8") while still surfacing the first real digits of a genuinely
 * cheap model at any magnitude (0.0004 stays "0.0004", not rounded to
 * $0 the way `toFixed(3)` would). `Number` then strips trailing zeros.
 * So 0.7999999999999999 -> "0.8", 1.5999999999999999 -> "1.6", 0.15 ->
 * "0.15", 0.0004 -> "0.0004", 4 -> "4". `toLocaleString` with
 * significant digits (pinned to en-US so it's locale-independent) does
 * the sig-fig rounding AND the trailing-zero strip, and — unlike
 * `String(number)` — never falls back to scientific notation, so even a
 * 0.000000375 price renders as a real decimal, never "3.75e-7". */
export function usdPerMtok(v: number): string {
  return v.toLocaleString("en-US", {
    maximumSignificantDigits: 4,
    useGrouping: false,
  });
}

/** Throughput sample -> compact cell label; the units live in the
 * column header ("tok/s @concurrency"). */
export function throughputLabel(
  t: { tok_per_s: number; measured_at_concurrency: number } | null,
): string {
  if (!t) return "—";
  return `${t.tok_per_s.toFixed(1)} @${t.measured_at_concurrency}`;
}

// --- Unix seconds (the grant plane) ------------------------------------
//
// The grant surface carries its times as DECIMAL STRINGS, not numbers:
// grant timestamps and staleness values are signer- or operator-supplied
// and unbounded, so a JSON number would round past 2^53 and make two
// distinct records render identically. These helpers therefore parse with
// BigInt and fall back to the raw decimal rather than inventing a date for
// a value JavaScript cannot represent.
//
// `relTime` above is not a substitute: it takes RFC 3339 and only ever
// looks backwards, while a validity window is routinely in the future.

/** Largest whole second `Date` can represent.
 *
 * `Date` spans ±100 000 000 days = ±8.64e15 MILLISECONDS, so the second
 * bound is 8.64e12. (Dividing the millisecond figure again would put the
 * cutoff around the year 2243 and send ordinary far-future expiries down
 * the raw-decimal path.) */
const MAX_DATE_SECS = 8_640_000_000_000n;

/** Parse a decimal-string unix second, or `null` if it isn't one. */
function parseSecs(s: string): bigint | null {
  try {
    return BigInt(s);
  } catch {
    return null;
  }
}

/** Unix seconds (decimal string) -> a local absolute timestamp.
 *
 * Outside `Date`'s range the raw decimal is returned verbatim: a value that
 * large is itself the finding, and rendering a wrong date would hide it. */
export function unixTime(secs: string): string {
  const n = parseSecs(secs);
  if (n === null) return secs;
  if (n > MAX_DATE_SECS || n < -MAX_DATE_SECS) return secs;
  return new Date(Number(n) * 1000).toLocaleString();
}

/** Unix seconds relative to an explicit base, forwards or backwards.
 *
 * The base is a REQUIRED argument, and deliberately: every per-record time
 * on the grant surface is measured against the frame's own
 * `evaluated_at_unix`, never the live clock. Passing `Date.now()` here
 * would let one frame's rows describe two different instants — a row
 * reading "expired" beside a decoded binding the daemon carried because it
 * was in-window when the frame was taken. */
export function relUnix(secs: string, baseSecs: string): string {
  const n = parseSecs(secs);
  const base = parseSecs(baseSecs);
  if (n === null || base === null) return secs;
  const delta = n - base;
  const ahead = delta >= 0n;
  const label = durationLabel((ahead ? delta : -delta).toString());
  return ahead ? `in ${label}` : `${label} earlier`;
}

/** A duration in seconds (decimal string) -> a compact "90d" / "24h" label.
 *
 * Rounds to the largest whole unit that fits; "0s" for zero. */
export function durationLabel(secs: string): string {
  const n = parseSecs(secs);
  if (n === null) return secs;
  const v = n < 0n ? -n : n;
  if (v < 60n) return `${v}s`;
  if (v < 3600n) return `${v / 60n}m`;
  if (v < 86400n) return `${v / 3600n}h`;
  return `${v / 86400n}d`;
}
