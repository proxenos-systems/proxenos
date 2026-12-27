// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Offload CLI — delegate summaries and drafts to local oMLX models through the
// Proxenos inference endpoint. Dogfoods the v1.0 path (host listener / broker →
// routing → aliases → oMLX adapter) from inside a Claude Code session.
//
// Portable on purpose: plain ESM using only Web `fetch` + `node:` builtins, so the
// same file runs verbatim under `bun` (host, fast) and `node` (the sandbox guest).
// No npm deps. The endpoint is env-driven (PROXENOS_ENDPOINT), never hardcoded, so a
// brokered sandbox can point it at :52002 with no code change.

import { readFile } from 'node:fs/promises';
import { parseArgs } from 'node:util';
import { spawn } from 'node:child_process';
import { homedir } from 'node:os';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const DEFAULT_ENDPOINT = 'http://127.0.0.1:8645';
const ANTHROPIC_VERSION = '2023-06-01';
const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));

const USAGE = `offload — delegate summaries/drafts to local models via Proxenos

USAGE
  offload models
  offload which   --task <name> [--variant NAME] [--model LIST]
  offload run     --task <name> [--variant NAME] [--model LIST] [--input FILE|-] [--text STR] [opts]
  offload stage   --task <name> [--models a,b,c] [--input FILE|-] [--reference <mode>] [--critic] [opts]

COMMANDS
  models    List the routable aliases + model ids the endpoint exposes (GET /v1/models).
  which     Show the candidates a run would try, in order, with the request knobs each
            one gets (from offload.models). Sends nothing to a model.
  run       Send one task to the first candidate that serves; print the result to stdout
            (stats and any fallback notes to stderr).
  stage     Run one task across several models side-by-side for calibration. Drafts get
            a deterministic style-lint, and (by default) a Claude reference via your
            subscription (claude -p).

TASKS (templates/<name>.md is the system prompt)
  summarize · draft-commit · draft-pr

OPTIONS
  --task NAME            Selects templates/NAME.md as the system prompt, and the task's
                         candidate line in offload.models.
  --variant NAME         Use the config line <task>.<NAME> instead (e.g. summarize.long).
  --model LIST           Candidates to try in order, comma-separated: aliases (local/draft),
                         exact model ids, or globs over the live model list (*-vllm).
                         Overrides the config line. (run, which)
  --models A,B,C         Comma-separated route targets to compare (stage). Omit to use
                         OFFLOAD_STAGE_MODELS or the editable stage.models file.
  --input FILE|-         Read the user message from a file, or '-' / omitted for stdin.
  --text STR             Inline user message (instead of --input).
  --reference MODE       stage reference: 'claude-cli' (default, your subscription via
                         claude -p), a Proxenos alias/id, or 'none'.
  --reference-model M    Subscription model(s) for the claude-cli reference. Accepts a
                         comma-list to compare several Claude tiers in one run
                         (e.g. opus,sonnet,haiku). Default: your configured Claude Code model.
  --critic               After the run, have the frontier model (claude -p) rate + rank
                         every candidate (locals AND references) on faithfulness,
                         completeness, and format.
  --critic-model M       Single model for the critic call (e.g. opus). Default: your
                         configured Claude Code model. (Not the --reference-model list.)
  --critic-via MODE      Where the critic runs: 'claude-cli' (default, subscription) or
                         'proxenos' (a local/endpoint model — strictly-local critique).
  --max-tokens N         Output cap. Default 2048 (8192 for summarize), raised to a matching
                         profile's max_tokens floor; an explicit value always wins.
  --temperature F        Sampling temperature (optional).
  --stream               Stream tokens as they arrive (run only).
  --json                 stage: emit one machine-readable JSON object to stdout instead
                         of the markdown report (progress still goes to stderr).
  --endpoint URL         Override PROXENOS_ENDPOINT (default ${DEFAULT_ENDPOINT}).
  -h, --help             This help.

MODEL CONFIG (offload.models)
  The repo default beside this script, with \${XDG_CONFIG_HOME:-~/.config}/proxenos/offload.models
  layered on top per machine (its task lines replace, its profiles add).
    profile <glob> key=value …   request-body knobs for model ids matching <glob>
    task <name> <candidate> …    candidates in preference order; the first that serves wins
  A candidate hands over to the next when it can't serve right now (no eligible pool,
  backends unreachable, an engine 5xx, context too long) — never on a malformed request,
  and not when proxd itself is unreachable.

ENV
  PROXENOS_ENDPOINT      Base URL of the Proxenos endpoint (host listener or sandbox broker).
  OFFLOAD_MODEL          Candidate list for run/which (comma-separated); overrides the config.
  OFFLOAD_MODELS_FILE    Use only this config file (instead of the repo default + per-machine).
  OFFLOAD_CLAUDE_CMD     Override the 'claude' binary used for the stage reference.
  OFFLOAD_STAGE_MODELS   Default stage set (comma-separated); overrides stage.models.
  PROXENOS_HTTP_KEY_FILE The file with the host listener's key (proxd's http-listen.key).
                         Default: the one in tools/selfhost's state folder, else in proxd's
                         own. It is sent to a loopback endpoint only.
  ANTHROPIC_API_KEY      Sent as x-api-key if set; Proxenos strips it (harmless).`;

const options = {
  endpoint: { type: 'string' },
  task: { type: 'string' },
  model: { type: 'string' },
  models: { type: 'string' },
  variant: { type: 'string' },
  input: { type: 'string' },
  text: { type: 'string' },
  'max-tokens': { type: 'string' },
  temperature: { type: 'string' },
  reference: { type: 'string' },
  'reference-model': { type: 'string' },
  'critic-model': { type: 'string' },
  'critic-via': { type: 'string' },
  critic: { type: 'boolean' },
  stream: { type: 'boolean' },
  json: { type: 'boolean' },
  help: { type: 'boolean', short: 'h' },
};

// `status`/`body` carry an HTTP refusal so a run can tell "this candidate can't serve"
// from "this request is wrong"; `unreachable` marks proxd itself being down;
// `streamError` an error event inside a streamed response.
class OffloadError extends Error {
  constructor(message, { status, body, unreachable, streamError } = {}) {
    super(message);
    this.status = status;
    this.body = body;
    this.unreachable = unreachable === true;
    this.streamError = streamError === true;
  }
}

function fail(msg) {
  process.stderr.write(`offload: ${msg}\n`);
  process.exit(1);
}

function truncate(s, n) {
  return s && s.length > n ? `${s.slice(0, n)}…` : s;
}

function resolveEndpoint(opts) {
  return (opts.endpoint || process.env.PROXENOS_ENDPOINT || DEFAULT_ENDPOINT).replace(/\/+$/, '');
}

// Where the host listener's key can be, most likely first: this repo's own seat
// (tools/selfhost), then proxd's default state folder (default_state_dir in
// crates/proxenos-store/src/lib.rs).
function keyFiles() {
  const env = process.env;
  const home = homedir();
  const base =
    process.platform === 'darwin' ? path.join(home, 'Library', 'Application Support')
    : process.platform === 'win32' ? env.LOCALAPPDATA || env.APPDATA || home
    : env.XDG_DATA_HOME || path.join(home, '.local', 'share');
  return [path.join(env.SELFHOST_HOME || path.join(home, '.proxenos', 'selfhost'), 'state'), path.join(base, 'proxenos')]
    .map((dir) => path.join(dir, 'http-listen.key'));
}

// An address that is none gets no key; the request then says what is wrong with it.
function isLoopback(endpoint) {
  if (!URL.canParse(endpoint)) return false;
  const host = new URL(endpoint).hostname;
  return host === 'localhost' || host === '[::1]' || /^127\.\d+\.\d+\.\d+$/.test(host);
}

// What a request to the endpoint carries besides its own headers: the key, when there is a
// file with one, and then no redirect is followed. An older proxd has no file and asks for
// none; a sandbox's broker neither.
async function access(endpoint) {
  if (!isLoopback(endpoint)) return { headers: {} };
  const named = process.env.PROXENOS_HTTP_KEY_FILE;
  for (const file of named ? [named] : keyFiles()) {
    try {
      const key = (await readFile(file, 'utf8')).trim();
      // Checked here: fetch refuses a header with a line break in it, and its error shows the value.
      if (!/^pxk_\w+$/.test(key)) throw new Error(`${file} does not hold a key`);
      return { file, headers: { authorization: `Bearer ${key}` }, redirect: 'error' };
    } catch (e) {
      if (named || e.code !== 'ENOENT') throw new OffloadError(`the key of the local model port: ${e.message}`);
    }
  }
  return { headers: {} };
}

// What to do about a 401.
function keyHint(status, file) {
  if (status !== 401) return '';
  return file
    ? ` The key came from ${file}; if this proxd has another state folder, name its http-listen.key in PROXENOS_HTTP_KEY_FILE.`
    : " No key file was found; name it (http-listen.key in proxd's state folder) in PROXENOS_HTTP_KEY_FILE.";
}

// Output-budget defaults are per task: a commit/PR message is short and bounded, but a
// summary scales with its input — a flat 2048 cap truncates digests of large docs, and
// since the claude-cli references run effectively uncapped, a low local cap also skews the
// stage. Summaries get generous headroom; an explicit --max-tokens always overrides.
function defaultMaxTokens(task) {
  return task === 'summarize' ? 8192 : 2048;
}

// The stage comparison set: --models flag → OFFLOAD_STAGE_MODELS env → the editable
// `stage.models` file (one model id/alias per line; '#' comments and blanks ignored).
// Edit the file as new models land — no need to touch the command or the CLI.
async function resolveStageModels(opts) {
  const fromList = (s) => s.split(',').map((x) => x.trim()).filter(Boolean);
  if (opts.models) return fromList(opts.models);
  if (process.env.OFFLOAD_STAGE_MODELS) return fromList(process.env.OFFLOAD_STAGE_MODELS);
  const p = path.join(SCRIPT_DIR, 'stage.models');
  let text;
  try {
    text = await readFile(p, 'utf8');
  } catch {
    throw new OffloadError(`stage: pass --models a,b,c, set OFFLOAD_STAGE_MODELS, or create ${p}`);
  }
  const models = text.split('\n').map((l) => l.replace(/#.*/, '').trim()).filter(Boolean);
  if (!models.length) throw new OffloadError(`stage: ${p} is empty (one model id or alias per line)`);
  return models;
}

function readStdin() {
  return new Promise((resolve, reject) => {
    let data = '';
    process.stdin.setEncoding('utf8');
    process.stdin.on('data', (c) => (data += c));
    process.stdin.on('end', () => resolve(data));
    process.stdin.on('error', reject);
  });
}

async function readInput(opts) {
  const data = await (async () => {
    if (opts.text != null) return opts.text;
    const src = opts.input;
    if (src && src !== '-') return readFile(src, 'utf8');
    if (process.stdin.isTTY) {
      throw new OffloadError('no input — pass --input FILE, --text STR, or pipe via stdin');
    }
    return readStdin();
  })();
  // A producer dying upstream of the pipe leaves its nonzero exit masked by the
  // pipeline, and the model will cheerfully draft from nothing. Refuse here so
  // "exit 0 the whole way with a hallucinated draft" cannot happen.
  if (!data.trim()) {
    throw new OffloadError('input is empty — refusing to draft from nothing (did the producer fail upstream of the pipe?)');
  }
  return data;
}

async function loadTemplate(task) {
  if (!/^[a-z0-9-]+$/.test(task)) throw new OffloadError(`invalid --task '${task}'`);
  const p = path.join(SCRIPT_DIR, 'templates', `${task}.md`);
  try {
    return (await readFile(p, 'utf8')).trim();
  } catch {
    throw new OffloadError(`no template for task '${task}' (expected ${p})`);
  }
}

// Drop explicit reasoning blocks some models emit before the answer. For summaries
// and drafts the chain-of-thought is never wanted; non-thinking instruct models won't
// emit these at all, so this is just defensive cleanup.
function stripThinking(s) {
  return s.replace(/<think(?:ing)?>[\s\S]*?<\/think(?:ing)?>/gi, '').replace(/^\s+/, '');
}

// Map lookalike / invisible Unicode to ASCII. Polished-prose models (notably the gpt-oss
// family) emit non-breaking hyphens, smart quotes, and non-breaking spaces from a strong
// learned habit that an ASCII instruction only partly suppresses — so we sanitize at the
// boundary rather than trusting the prompt: a committed draft must not carry a U+2011 that
// silently breaks search, copy-paste, or `grep`. Legitimate em/en dashes and ellipses are
// kept (valid in this repo's commit voice); only the deceptive glyphs are normalized.
function normalizePunct(s) {
  return s
    .replace(/[\u2018\u2019\u201A\u201B]/g, "'") // curly single quotes -> '
    .replace(/[\u201C\u201D\u201E\u201F]/g, '"') // curly double quotes -> "
    .replace(/[\u2010\u2011\u2012]/g, '-') // hyphen / non-breaking hyphen / figure dash -> -
    .replace(/[\u00A0\u2007\u2009\u202F]/g, ' ') // nbsp / figure / thin / narrow nbsp -> space
    .replace(/[\u200B\u200C\u200D\u2060\uFEFF\u00AD]/g, ''); // zero-width / soft hyphen -> drop
}

// Heuristic: detect plain-text chain-of-thought that leaked into the answer (a thinking
// model with thinking still ON in the backend). `<think>` tags are stripped above; this
// catches the untagged prose form so a thinking-on regression is loud, not silent.
function looksLikeReasoning(s) {
  const head = (s || '').slice(0, 300).toLowerCase();
  return /thinking process|here'?s (a|my) (thinking|reasoning|thought)|let me (start|analyze|think|break|first)|okay,? (let|so)\b|^\s*1\.\s+\*\*analyze/.test(head);
}

// Commit/PR drafts must not carry trailers — Co-Authored-By, Signed-off-by,
// Draft-Provenance, or a "Generated with [Claude Code]" footer — since those are
// appended at commit/PR time so attribution stays honest. Weaker models inherit
// them from the STYLE EXAMPLES despite the prompt forbidding it, so strip them
// deterministically at the output boundary the same way normalizePunct handles
// Unicode the prompt can't fully suppress. A no-op for summaries and the critic's
// table/JSON (neither ends in a trailer block).
function stripTrailers(s) {
  const keyRe = /^(Co-authored-by|Signed-off-by|Acked-by|Reviewed-by|Tested-by|Reported-by|Draft-Provenance)\s*:/i;
  const footerRe = /^\s*(🤖\s*)?Generated with \[Claude Code\]/i;
  const opensTrailer = (line) => keyRe.test(line) || footerRe.test(line);
  let text = s.replace(/\s+$/, '');
  // Drop trailing trailer "paragraphs" (a block after the final blank line whose
  // first line opens a trailer) — captures a wrapped Draft-Provenance whole.
  for (;;) {
    const sep = text.lastIndexOf('\n\n');
    if (sep === -1) break;
    if (!opensTrailer(text.slice(sep + 2).split('\n', 1)[0])) break;
    text = text.slice(0, sep).replace(/\s+$/, '');
  }
  // Fallback: drop any trailing single trailer lines left without a blank line.
  const lines = text.split('\n');
  while (lines.length && opensTrailer(lines[lines.length - 1])) lines.pop();
  return lines.join('\n').replace(/\s+$/, '');
}

function extractText(data) {
  if (Array.isArray(data?.content)) {
    return stripTrailers(normalizePunct(stripThinking(data.content.filter((b) => b.type === 'text').map((b) => b.text).join(''))));
  }
  if (data?.choices?.[0]?.message?.content) return stripTrailers(normalizePunct(stripThinking(data.choices[0].message.content)));
  return JSON.stringify(data);
}

// Parse Anthropic-flavor SSE, accumulating text deltas (and usage if present).
async function consumeSSE(res, onDelta) {
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buf = '';
  let text = '';
  let usage = null;
  let model = null;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    let idx;
    while ((idx = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, idx).trimEnd();
      buf = buf.slice(idx + 1);
      if (!line.startsWith('data:')) continue;
      const payload = line.slice(5).trim();
      if (!payload || payload === '[DONE]') continue;
      let evt;
      try {
        evt = JSON.parse(payload);
      } catch {
        continue;
      }
      if (evt.type === 'content_block_delta' && evt.delta?.text) {
        text += evt.delta.text;
        onDelta?.(evt.delta.text);
      } else if (evt.type === 'error') {
        // An in-stream error must not pass as a finished answer: whatever arrived before
        // it is partial. Before any token it is a refusal like any other (the run may
        // hand over); after one, the run refuses to hand over (see cmdRun).
        throw new OffloadError(`stream error: ${evt.error?.message ?? JSON.stringify(evt)}`, { streamError: true, body: payload });
      } else if (evt.usage) {
        usage = { ...(usage || {}), ...evt.usage };
      } else if (evt.message) {
        if (evt.message.usage) usage = { ...(usage || {}), ...evt.message.usage };
        if (evt.message.model) model = evt.message.model;
      }
    }
  }
  return { text: stripTrailers(normalizePunct(stripThinking(text))), usage, model };
}

// Set a DOTTED body key to a coerced value (numbers and true/false coerced) — a dotted key
// builds a nested object, because oMLX's only working thinking switch is the nested
// `chat_template_kwargs.enable_thinking` (top-level is silently ignored). Refuses the
// prototype-reaching segments: on a plain object `o.__proto__` IS a non-null object
// (Object.prototype), so the "create it if missing" walk would land the final assignment
// on the global prototype for the whole process. Refused rather than skipped: no request
// body has a key by these names, so one is a mistake or an attack, and a silently-dropped
// knob is the failure mode this file already warns about elsewhere.
function setKnob(target, dottedKey, raw, label) {
  const segs = dottedKey.split('.');
  if (segs.some((seg) => seg === '__proto__' || seg === 'constructor' || seg === 'prototype')) {
    throw new OffloadError(`${label} targets a prototype path — refusing`);
  }
  let o = target;
  for (const seg of segs.slice(0, -1)) {
    if (typeof o[seg] !== 'object' || o[seg] === null) o[seg] = {};
    o = o[seg];
  }
  // Numbers go out as JSON numbers, decimals included: sampling knobs (temperature=0.7) are
  // floats, and an engine is free to reject — or silently mis-handle — a numeric string.
  o[segs[segs.length - 1]] = /^-?\d+(\.\d+)?$/.test(raw) ? Number(raw) : raw === 'true' ? true : raw === 'false' ? false : raw;
}

// Per-candidate body annotations on a model id: `id@k=v[@k=v…]`, e.g.
// `gpt-oss-120b-vllm@output_config.effort=low`. The bare id goes on the wire as `model`;
// each k=v lands in the request body, so a one-off run can carry an engine knob without
// touching offload.models. A part WITHOUT '=' stays part of the id — LM Studio variant
// ids legitimately contain '@' (`…@4bit`). `suffix` is the annotation text, re-attached
// when a glob candidate expands to concrete ids.
function parseModelAnnotations(model) {
  const parts = String(model).split('@');
  const idParts = [parts[0]];
  const kvParts = [];
  const extras = {};
  for (const p of parts.slice(1)) {
    const eq = p.indexOf('=');
    if (eq > 0) {
      setKnob(extras, p.slice(0, eq), p.slice(eq + 1), `model annotation '${p}'`);
      kvParts.push(p);
    } else {
      idParts.push(p);
    }
  }
  return { wireModel: idParts.join('@'), extras, suffix: kvParts.map((p) => `@${p}`).join('') };
}

function mergeKnobs(into, from) {
  for (const [k, v] of Object.entries(from)) {
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      if (typeof into[k] !== 'object' || into[k] === null) into[k] = {};
      mergeKnobs(into[k], v);
    } else {
      into[k] = v;
    }
  }
  return into;
}

// Case-insensitive whole-string glob, path-style: `*` stays inside one `/`-segment and `**`
// crosses them, so `*-vllm` names engine model ids without also catching an alias such as
// `local/critic-vllm` (the listing mixes aliases in, and an alias hides its model's knobs).
function globRe(glob) {
  const esc = (s) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`^${glob.split('**').map((part) => part.split('*').map(esc).join('[^/]*')).join('.*')}$`, 'i');
}

// The model config — which candidates serve each task, and the request knobs each model
// family needs — so nothing model-specific lives in this code or in the commands that
// call it: a new unit, seat, or family is a config line, or nothing at all via a glob.
// Layers: the repo default beside this script, then the per-machine file (its task lines
// replace, its profiles add); OFFLOAD_MODELS_FILE names one file used instead of both.
async function loadModelsConfig() {
  const only = process.env.OFFLOAD_MODELS_FILE;
  const xdg = process.env.XDG_CONFIG_HOME || (process.env.HOME ? path.join(process.env.HOME, '.config') : null);
  const files = only ? [only] : [path.join(SCRIPT_DIR, 'offload.models'), ...(xdg ? [path.join(xdg, 'proxenos', 'offload.models')] : [])];
  const config = { files: [], profiles: [], tasks: new Map() };
  for (const file of files) {
    let text;
    try {
      text = await readFile(file, 'utf8');
    } catch (e) {
      // A named file must exist; the layered ones are optional (a sandbox guest has no
      // per-machine layer, and a checkout may predate the repo default).
      if (only) throw new OffloadError(`OFFLOAD_MODELS_FILE: ${e.message}`);
      continue;
    }
    config.files.push(file);
    text.split('\n').forEach((raw, i) => {
      const line = raw.replace(/#.*/, '').trim();
      if (!line) return;
      const [kind, name, ...rest] = line.split(/\s+/);
      const where = `${file}:${i + 1}`;
      if (kind === 'profile' && name && rest.length) {
        const knobs = {};
        for (const kv of rest) {
          const eq = kv.indexOf('=');
          if (eq <= 0) throw new OffloadError(`${where}: profile knob '${kv}' is not key=value`);
          setKnob(knobs, kv.slice(0, eq), kv.slice(eq + 1), `${where}: profile knob '${kv}'`);
        }
        config.profiles.push({ glob: name, re: globRe(name), knobs });
      } else if (kind === 'task' && name && rest.length) {
        config.tasks.set(name, { candidates: rest, where });
      } else {
        throw new OffloadError(`${where}: expected 'profile <glob> key=value …' or 'task <name> <candidate> …'`);
      }
    });
  }
  return config;
}

// The request body for one candidate. Knobs stack: every profile whose glob matches the
// model id (in config order), then the candidate's inline @k=v. A profile's max_tokens is a
// FLOOR over the task budget — a reasoning family needs room to answer, but must never
// shrink a larger budget — while an inline max_tokens is exact and --max-tokens beats all.
function requestBody({ model, system, user, maxTokens, explicitMaxTokens, temperature, stream, config }) {
  const { wireModel, extras } = parseModelAnnotations(model);
  const knobs = {};
  for (const p of config?.profiles ?? []) if (p.re.test(wireModel)) mergeKnobs(knobs, p.knobs);
  const floor = typeof knobs.max_tokens === 'number' ? knobs.max_tokens : 0;
  delete knobs.max_tokens;
  const body = { model: wireModel, max_tokens: Math.max(maxTokens, floor), messages: [{ role: 'user', content: user }], ...mergeKnobs(knobs, extras) };
  if (explicitMaxTokens != null) body.max_tokens = explicitMaxTokens;
  if (system) body.system = system;
  if (temperature != null) body.temperature = temperature;
  if (stream) body.stream = true;
  return body;
}

async function listModelIds(endpoint) {
  const { file, headers, redirect } = await access(endpoint);
  let res;
  try {
    res = await fetch(`${endpoint}/v1/models`, { headers, redirect });
  } catch (e) {
    throw new OffloadError(`cannot reach ${endpoint} (${e.message}). Is proxd running with http_listen set?`, { unreachable: true });
  }
  if (!res.ok) throw new OffloadError(`HTTP ${res.status} from ${endpoint}/v1/models.${keyHint(res.status, file)}`, { status: res.status });
  const data = await res.json();
  return (data.data ?? data.models ?? []).map((m) => m.id ?? m.name).filter(Boolean);
}

// The candidates a run tries, in order: --model, else OFFLOAD_MODEL, else the task's config
// line. A glob (`*-vllm`) expands over the endpoint's live model list in list order — the
// list is a hint (a vanished peer's models linger in it), which is why a candidate that
// can't serve falls through at call time rather than being trusted here. An id reached
// twice is tried once.
async function resolveCandidates(opts, config, endpoint) {
  const key = opts.variant ? `${opts.task}.${opts.variant}` : opts.task;
  let list;
  let source;
  if (opts.model) [list, source] = [opts.model.split(','), '--model'];
  else if (process.env.OFFLOAD_MODEL) [list, source] = [process.env.OFFLOAD_MODEL.split(','), 'OFFLOAD_MODEL'];
  else {
    const entry = key ? config.tasks.get(key) : undefined;
    if (!entry) {
      throw new OffloadError(
        `no candidates for task '${key ?? ''}': add 'task ${key || '<name>'} <candidate> …' to offload.models (loaded: ${config.files.join(', ') || 'none'}) or pass --model`,
      );
    }
    [list, source] = [entry.candidates, entry.where];
  }
  let listed = null;
  const seen = new Set();
  const candidates = [];
  const notes = [];
  for (const cand of list.map((s) => s.trim()).filter(Boolean)) {
    const { wireModel, suffix } = parseModelAnnotations(cand);
    let ids = [wireModel];
    if (wireModel.includes('*')) {
      listed ??= await listModelIds(endpoint);
      const re = globRe(wireModel);
      ids = listed.filter((id) => re.test(id));
      if (!ids.length) notes.push(`${wireModel}: nothing listed matches`);
    }
    for (const id of ids) {
      if (seen.has(id)) continue;
      seen.add(id);
      candidates.push({ label: id, wireModel: id, model: `${id}${suffix}` });
    }
  }
  return { candidates, source, notes };
}

// Whether a failed candidate hands over to the next. Proxenos answers "not servable here"
// with 404 (no eligible pool / not a known model — a stopped unit, in milliseconds), 503
// (served only by a mesh peer that is asleep or offline) or 502 (every candidate backend
// unreachable, a peer refusal); an engine's own 5xx, a 403 grant
// denial, a 429, or a context-window refusal mean THIS model can't take the request. The
// window refusal is matched on its text whatever the status: vLLM's /v1/messages relays it
// as a 500 `internal_error` (measured 2026-09-15), other engines as a 400 — llama.cpp's
// llama-server says "exceeds the available context size" (measured 2026-10-08). 413 is proxd's
// own body cap and binds every candidate alike. A malformed request fails every candidate
// alike too, and proxd itself being down leaves nothing to fall back to, so those stay
// fatal. Returns a short reason, or null when fatal.
const CONTEXT_OVERFLOW = /maximum context length|context (length|window|size)|prompt is too long|too many (input )?tokens/i;
function fallbackReason(e) {
  if (e instanceof OffloadError && e.streamError) return truncate(e.message, 160);
  if (!(e instanceof OffloadError) || e.unreachable || e.status == null) return null;
  if (e.status !== 413 && CONTEXT_OVERFLOW.test(e.body ?? '')) {
    return `context too long for this model (HTTP ${e.status})`;
  }
  if ([400, 401, 405, 413, 415, 422].includes(e.status)) return null;
  let detail = '';
  try {
    const j = JSON.parse(e.body);
    detail = String(j?.error?.message ?? j?.message ?? '');
  } catch {
    detail = (e.body ?? '').trim();
  }
  return `HTTP ${e.status}${detail ? `: ${truncate(detail, 140)}` : ''}`;
}

async function callModel({ endpoint, model, system, user, maxTokens, explicitMaxTokens, temperature, stream, onDelta, config }) {
  const url = `${endpoint}/v1/messages`;
  const body = requestBody({ model, system, user, maxTokens, explicitMaxTokens, temperature, stream, config });
  const { file, headers: key, redirect } = await access(endpoint);
  const headers = { 'content-type': 'application/json', 'anthropic-version': ANTHROPIC_VERSION, ...key };
  const apiKey = process.env.ANTHROPIC_API_KEY;
  if (apiKey) {
    // Tried here: fetch refuses these values too, and its error can show them.
    try {
      new Headers({ 'x-api-key': apiKey });
    } catch {
      throw new OffloadError('ANTHROPIC_API_KEY holds a character that a header cannot carry (its value is not shown)');
    }
    headers['x-api-key'] = apiKey;
  }

  const t0 = performance.now();
  let res;
  try {
    res = await fetch(url, { method: 'POST', headers, redirect, body: JSON.stringify(body) });
  } catch (e) {
    throw new OffloadError(
      `cannot reach Proxenos at ${endpoint} (${e.message}). Is proxd running with http_listen set? Override with PROXENOS_ENDPOINT.`,
      { unreachable: true },
    );
  }
  if (!res.ok) {
    const errText = await res.text().catch(() => '');
    throw new OffloadError(`HTTP ${res.status} from ${url}: ${truncate(errText, 600)}${keyHint(res.status, file)}`, { status: res.status, body: errText });
  }
  if (stream) {
    const { text, usage, model } = await consumeSSE(res, onDelta);
    return { text, usage, model, latencyMs: Math.round(performance.now() - t0), maxTokens: body.max_tokens };
  }
  const data = await res.json();
  let text = extractText(data);
  if (!text && data.usage?.output_tokens) {
    // Reasoning models (e.g. gpt-oss) can spend the whole budget on hidden reasoning;
    // surface that instead of a confusing empty result.
    text = `(no message text — model emitted ${data.usage.output_tokens} tokens of reasoning only; raise --max-tokens)`;
  } else if (looksLikeReasoning(text)) {
    process.stderr.write(`⚠ ${data.model ?? model} output looks like leaked chain-of-thought — is thinking disabled for this model at the backend?\n`);
  }
  // Surface truncation explicitly (Anthropic `stop_reason` / OpenAI `finish_reason`) — a
  // capped summary silently loses content, which is otherwise only caught by the cut-off.
  const truncated = data.stop_reason === 'max_tokens' || data.choices?.[0]?.finish_reason === 'length';
  return { text, usage: data.usage ?? null, model: data.model ?? null, latencyMs: Math.round(performance.now() - t0), truncated, maxTokens: body.max_tokens };
}

// The stage "reference": a fresh Claude draft via the user's subscription (claude -p),
// folding the system instructions into the single headless prompt. No tools.
// `--output-format json` (vs text) is used so we can recover the RESOLVED model version
// (`modelUsage[0]`, e.g. `claude-opus-4-8-…`) even when the caller passed a tier alias
// like `opus` — the stage surfaces it so "Opus 5 vs Opus 4.8" comparisons are explicit.
function callClaudeCli({ system, user, model }) {
  const prompt = system ? `${system}\n\n---\n\n${user}` : user;
  const args = ['-p', prompt, '--output-format', 'json'];
  if (model) args.push('--model', model);
  const cmd = process.env.OFFLOAD_CLAUDE_CMD || 'claude';
  const t0 = performance.now();
  return new Promise((resolve) => {
    let out = '';
    let err = '';
    let child;
    const ms = () => Math.round(performance.now() - t0);
    try {
      child = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) {
      resolve({ text: `(claude reference unavailable: ${e.message})`, latencyMs: 0, error: true });
      return;
    }
    child.stdout.on('data', (d) => (out += d));
    child.stderr.on('data', (d) => (err += d));
    child.on('error', (e) =>
      resolve({ text: `(claude reference failed: ${e.message}; is the 'claude' CLI on PATH?)`, latencyMs: ms(), error: true }),
    );
    child.on('close', (code) => {
      if (code !== 0) {
        resolve({ text: `(claude reference exited ${code}: ${truncate(err.trim(), 300)})`, latencyMs: ms(), error: true });
        return;
      }
      // `--output-format json` emits an array of events; the terminal `result` element
      // carries the final text + the resolved model id(s) in `modelUsage`.
      try {
        const events = JSON.parse(out);
        const result = Array.isArray(events) ? events.find((e) => e.type === 'result') : events;
        if (!result || result.subtype !== 'success' || typeof result.result !== 'string') {
          resolve({ text: `(claude reference: no successful result in output)`, latencyMs: ms(), error: true });
          return;
        }
        // Resolve the model that actually produced the answer from the
        // assistant events' message model — NOT modelUsage's first key, which
        // can be an auxiliary haiku call (e.g. an opus run reports modelUsage
        // ["claude-haiku-4-5-…","claude-opus-4-8"]). Fall back to the LAST
        // modelUsage key (the main model is appended last).
        const asst = (Array.isArray(events) ? events : [])
          .filter((e) => e.type === 'assistant' && e.message?.model)
          .map((e) => e.message.model);
        const usageKeys =
          result.modelUsage && typeof result.modelUsage === 'object' ? Object.keys(result.modelUsage) : [];
        const resolved = asst.at(-1) ?? usageKeys.at(-1) ?? null;
        resolve({ text: stripTrailers(normalizePunct(stripThinking(result.result))), latencyMs: ms(), model: resolved });
      } catch (e) {
        resolve({ text: `(claude reference: unparseable JSON: ${e.message})`, latencyMs: ms(), error: true });
      }
    });
  });
}

// Deterministic, free format checks for commit drafts — an objective layer under the
// human read. Measures instruction-following (did the model honor the asked-for shape?).
function styleLintCommit(text) {
  const lines = text.replace(/\r/g, '').split('\n');
  const subject = lines[0] ?? '';
  const prefixRe = /^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([^)]+\))?!?: .+/;
  const hasBlank = lines.length > 1 && lines[1].trim() === '';
  const hasBody = lines.slice(2).some((l) => l.trim().length > 0);
  // The template forbids trailers — they're appended at commit time so attribution stays
  // honest (a local model can't copy the Opus Co-Authored-By from the few-shot). So a
  // clean draft has NO trailer; flag one as a rule violation, not a missing feature.
  const hasTrailer = /\n[A-Z][A-Za-z-]+: .+\s*$/.test(text) || /Co-Authored-By:/i.test(text);
  return [
    { name: 'conventional prefix', ok: prefixRe.test(subject) },
    { name: `subject ≤ 72 (${subject.length})`, ok: subject.length > 0 && subject.length <= 72 },
    { name: 'blank line + body', ok: hasBlank && hasBody },
    { name: 'no trailer (added at commit)', ok: !hasTrailer },
  ];
}

function renderStage({ task, lintCommit, results, references, critic }) {
  const out = [`# Stage: ${task}`, ''];
  for (const r of [...results, ...references]) {
    const stats = [
      r.latencyMs != null ? `${r.latencyMs} ms` : null,
      r.usage ? `in/out ${r.usage.input_tokens ?? '?'}/${r.usage.output_tokens ?? '?'}` : null,
      r.truncated ? '⚠ truncated' : null,
    ]
      .filter(Boolean)
      .join(' · ');
    out.push(`## ${r.label}${stats ? `  \`${stats}\`` : ''}`, '', '```', r.text, '```');
    if (lintCommit && !r.error) {
      const summary = styleLintCommit(r.text)
        .map((c) => `${c.ok ? '✓' : '✗'} ${c.name}`)
        .join(' · ');
      out.push('', `_style-lint: ${summary}_`);
    }
    out.push('');
  }
  if (critic) out.push('---', '', `## ⚖️  Critic (claude${critic.criticModel ? ` · ${critic.criticModel}` : ''})`, '', critic.text, '');
  return out.join('\n');
}

// Machine-readable mirror of exactly the data `renderStage` consumes — a second serializer,
// not new computation. Additive: `--json` opts in; the markdown report stays the default.
// Programmatic consumers (the Proxenos app's critic pane) parse this instead of scraping
// markdown. The critic winner stays inside `critic.text` ("Winner: …"), faithful to the
// report; consumers parse that line.
// One response serialized for the JSON consumer. `r.kind` ('local' | 'reference') is set
// on the object by cmdStage; `resolvedModel` is the backend-reported id for locals and the
// resolved Claude version (e.g. `claude-opus-4-8-…`) for references.
function responseJson(r, lintCommit) {
  return {
    label: r.label,
    kind: r.kind ?? 'local',
    resolvedModel: r.model ?? null,
    text: r.text,
    latencyMs: r.latencyMs ?? null,
    inputTokens: r.usage?.input_tokens ?? null,
    outputTokens: r.usage?.output_tokens ?? null,
    truncated: r.truncated ?? false,
    error: r.error ?? false,
    lint: lintCommit && !r.error ? styleLintCommit(r.text) : null,
  };
}

function stageJson({ task, lintCommit, results, references, critic }, { models, refMode, refModels }) {
  return {
    schema: 1,
    task,
    lintCommit,
    models,
    reference: { mode: refMode, models: refModels },
    responses: [...results, ...references].map((r) => responseJson(r, lintCommit)),
    critic: critic
      ? {
          model: critic.criticModel ?? null,
          resolvedModel: critic.model ?? null,
          text: critic.text,
          error: !!critic.error,
        }
      : null,
  };
}

async function cmdModels(opts) {
  const ids = await listModelIds(resolveEndpoint(opts));
  if (!ids.length) {
    process.stderr.write('(no models — register an oMLX backend and wait for the probe)\n');
    return;
  }
  for (const id of ids) console.log(id);
}

function tokenBudget(opts, fallback) {
  const explicitMaxTokens = opts['max-tokens'] != null ? parseInt(opts['max-tokens'], 10) : undefined;
  return { explicitMaxTokens, maxTokens: explicitMaxTokens ?? fallback };
}

// `offload which` — the dry run for offload.models: the candidates a `run` would try, in
// order, and the request knobs each one gets. Sends nothing to a model (a glob still
// reads the live model list, which is what makes its expansion honest).
async function cmdWhich(opts) {
  const endpoint = resolveEndpoint(opts);
  const config = await loadModelsConfig();
  const { candidates, source, notes } = await resolveCandidates(opts, config, endpoint);
  const { explicitMaxTokens, maxTokens } = tokenBudget(opts, defaultMaxTokens(opts.task));
  console.log(`config: ${config.files.join(' < ') || '(none loaded)'}`);
  console.log(`candidates (${source}), tried in order:`);
  for (const c of candidates) {
    const { model: _m, messages: _msgs, ...knobs } = requestBody({ model: c.model, user: '', maxTokens, explicitMaxTokens, config });
    console.log(`  ${c.label}  ${JSON.stringify(knobs)}`);
  }
  for (const n of notes) console.log(`  (${n})`);
}

async function cmdRun(opts) {
  const endpoint = resolveEndpoint(opts);
  const system = opts.task ? await loadTemplate(opts.task) : null;
  const user = await readInput(opts);
  if (!user.trim()) throw new OffloadError('run: empty input');
  const { explicitMaxTokens, maxTokens } = tokenBudget(opts, defaultMaxTokens(opts.task));
  const temperature = opts.temperature != null ? parseFloat(opts.temperature) : undefined;
  const config = await loadModelsConfig();
  const { candidates, notes } = await resolveCandidates(opts, config, endpoint);
  for (const n of notes) process.stderr.write(`[${n} — skipped]\n`);
  if (!candidates.length) throw new OffloadError('run: no candidate to try (see the notes above)');

  for (const [i, c] of candidates.entries()) {
    // A stream that has already written tokens cannot hand over: the partial answer is
    // on stdout, and a second model's answer after it would be a corrupted draft.
    let wrote = false;
    try {
      const r = await callModel({
        endpoint, model: c.model, system, user, maxTokens, explicitMaxTokens, temperature, config,
        stream: opts.stream,
        onDelta: (t) => {
          wrote = true;
          process.stdout.write(t);
        },
      });
      if (opts.stream) {
        process.stdout.write('\n');
      } else {
        if (r.truncated) process.stderr.write(`⚠ output truncated at the ${r.maxTokens}-token cap — raise --max-tokens for full output\n`);
        process.stdout.write(r.text.endsWith('\n') ? r.text : `${r.text}\n`);
      }
      const u = r.usage ? ` · in/out ${r.usage.input_tokens ?? '?'}/${r.usage.output_tokens ?? '?'}` : '';
      const resolved = r.model && r.model !== c.wireModel ? ` → ${r.model}` : '';
      process.stderr.write(`[${c.label}${resolved} · ${r.latencyMs} ms${u}]\n`);
      return;
    } catch (e) {
      const why = wrote ? null : fallbackReason(e);
      if (!why || i === candidates.length - 1) throw e;
      process.stderr.write(`[${c.label}: ${why} — trying the next candidate]\n`);
    }
  }
}

// The critic's format criteria are task-specific: a commit message and a PR description
// have different right shapes, so a single static rubric mis-rates one of them. Build
// the rubric from the task at hand.
function criticArtifactShape(task) {
  const artifact =
    task === 'draft-commit' ? 'a commit message'
      : task === 'draft-pr' ? 'a pull-request description'
        : task === 'summarize' ? 'a summary'
          : `output for the '${task}' task`;
  const shape =
    task === 'draft-commit'
      ? 'a conventional-commit subject (imperative mood), a blank line, then a what/why body (prose, bullets, or a mix all fine) — NOT a PR-style `## Changes`/`## Testing` sectioned layout'
      : task === 'draft-pr'
        ? 'a short summary paragraph followed by structured sections (e.g. `## Changes`, `## Testing`); it must NOT open with a commit-style `type(scope):` subject line'
        : task === 'summarize'
          ? 'concise, well-structured, faithful prose with no preamble and no invented facts'
          : 'whatever shape the task calls for';
  return { artifact, shape };
}

// Markdown-table critic — the CLI `stage --critic` one-shot path.
function criticSystem(task) {
  const { artifact, shape } = criticArtifactShape(task);
  return `You are a terse, decisive reviewer. Several candidates each drafted ${artifact} for the SAME change; the diff is provided. Rate each candidate.

Score each 1-10 on faithfulness (no invented or missing changes vs the diff), completeness (covers the substantive changes), and format. For this task the right format is ${shape}. Judge format on STRUCTURE only (the prefix, the subject's imperative mood, and the body shape above); do NOT deduct for cosmetic or taste details — double spaces, line-wrap width, minor capitalization, punctuation style, subject length (the ~50/72 limit is a soft suggestion, never scored — a long subject is fine), or a body that uses bullets instead of prose (bullets convey changes well). An uninformative body is a COMPLETENESS issue, not a format one.

Output ONLY a compact markdown table ranked best-first: | rank | model | score /10 | one-line rationale |. Then a final line: "Winner: <model> — <why, one clause>." No preamble, no per-criterion breakdown.`;
}

// Structured-JSON critic — the app's two-phase `critic` command. Per-candidate
// scores merge straight into the pane's table (no redundant rendered table).
function criticSystemJson(task) {
  const { artifact, shape } = criticArtifactShape(task);
  return `You are a terse, decisive reviewer. Several candidates each drafted ${artifact} for the SAME change; the diff is provided. Rate each candidate.

Score each 1-10 on faithfulness (no invented or missing changes vs the diff), completeness (covers the substantive changes), and format. For this task the right format is ${shape}. Judge format on STRUCTURE only (prefix, imperative subject mood, body shape); do NOT deduct for cosmetic or taste details — typography, line-wrap, subject length (the ~50/72 limit is a soft suggestion, never scored), or a bullet-list body (bullets convey changes well). An uninformative body is a completeness issue, not a format one.

Output ONLY a JSON object — no prose, no markdown, no code fences:
{"winner":"<exact model label of the best candidate>","rankings":[{"model":"<exact model label>","score":<integer 1-10>,"rationale":"<one clause>"}]}
Use the EXACT model labels shown after "### " in the candidates. Rank best-first.`;
}

// Dispatch the critic call to the subscription (claude -p) or a local/endpoint
// model (`--critic-via proxenos`) so strictly-local users can critique too.
async function callCritic({ via, model, system, user, endpoint, maxTokens, explicitMaxTokens, config }) {
  if (via === 'proxenos') {
    if (!model) return { text: '(critic error: a local critic needs --critic-model)', error: true };
    try {
      const r = await callModel({ endpoint, model, system, user, maxTokens, explicitMaxTokens, config });
      return { text: r.text, latencyMs: r.latencyMs, model: r.model };
    } catch (e) {
      return { text: `(critic error: ${e.message})`, error: true };
    }
  }
  return callClaudeCli({ system, user, model });
}

// Parse the critic's JSON verdict defensively (slice to the outermost object —
// tolerates code fences / stray prose from weaker models). Empty rankings on any
// failure; the caller keeps the raw text for display.
function parseCriticJson(text) {
  const start = (text ?? '').indexOf('{');
  const end = (text ?? '').lastIndexOf('}');
  if (start < 0 || end <= start) return { winner: null, rankings: [] };
  try {
    const obj = JSON.parse(text.slice(start, end + 1));
    const rankings = Array.isArray(obj.rankings)
      ? obj.rankings
          .filter((x) => x && typeof x.model === 'string')
          .map((x) => ({ model: x.model, score: Number(x.score) || 0, rationale: String(x.rationale ?? '') }))
      : [];
    return { winner: typeof obj.winner === 'string' ? obj.winner : null, rankings };
  } catch {
    return { winner: null, rankings: [] };
  }
}

async function cmdStage(opts) {
  const endpoint = resolveEndpoint(opts);
  if (!opts.task) throw new OffloadError('stage: --task <name> is required');
  const models = await resolveStageModels(opts);
  const system = await loadTemplate(opts.task);
  const user = await readInput(opts);
  if (!user.trim()) throw new OffloadError('stage: empty input');
  const { explicitMaxTokens, maxTokens } = tokenBudget(opts, defaultMaxTokens(opts.task));
  // Stage arms stay explicit (no fallback — a comparison wants every arm's own result),
  // but they get the same per-family profile knobs a run does.
  const config = await loadModelsConfig();
  const refMode = opts.reference ?? 'claude-cli';
  const lintCommit = opts.task === 'draft-commit';

  process.stderr.write(`Stage '${opts.task}': ${models.length} model(s)${refMode !== 'none' ? ' + reference' : ''}…\n`);

  // In --json mode, stream each response as a NDJSON line the moment it completes, so a
  // consumer (the app pane) renders result boxes as they land instead of waiting for the
  // whole run; a final `{type:"result"}` line carries the canonical full object (ordered
  // + critic). The markdown path collects everything and renders once at the end.
  const results = [];
  const references = [];
  const emitResponse = (resp) => {
    if (opts.json) {
      process.stdout.write(`${JSON.stringify({ type: 'response', response: responseJson(resp, lintCommit) })}\n`);
    }
  };

  // Kick the claude-cli references off FIRST so they run concurrently with the serial
  // local loop (each is an independent network-bound `claude -p`; the locals contend for
  // the one oMLX backend so they stay serial). Emit each reference the moment it resolves
  // — interleaved with the locals at their await points, in true completion order. A
  // comma-list of `--reference-model`s calibrates against several Claude tiers at once.
  const refPromises = [];
  let refModels = [];
  if (refMode === 'claude-cli') {
    refModels = (opts['reference-model'] ?? '').split(',').map((s) => s.trim()).filter(Boolean);
    const slots = refModels.length ? refModels : [undefined];
    for (const m of slots) {
      const label = `claude (subscription${m ? ` · ${m}` : ''})`;
      process.stderr.write(`  → reference: ${label}\n`);
      refPromises.push(
        callClaudeCli({ system, user, model: m }).then((r) => {
          const resp = { label, kind: 'reference', ...r };
          references.push(resp);
          emitResponse(resp);
        }),
      );
    }
  }

  for (const model of models) {
    process.stderr.write(`  → ${model}\n`);
    let resp;
    try {
      resp = { label: model, kind: 'local', ...(await callModel({ endpoint, model, system, user, maxTokens, explicitMaxTokens, config })) };
    } catch (e) {
      resp = { label: model, kind: 'local', text: `(error: ${e.message})`, error: true };
    }
    results.push(resp);
    emitResponse(resp);
  }

  // A `--reference <alias>` ref routes back through Proxenos and shares the backend, so it
  // runs AFTER the local loop to avoid contending with it.
  if (refMode !== 'claude-cli' && refMode !== 'none') {
    process.stderr.write(`  → reference: ${refMode} (via Proxenos)\n`);
    let resp;
    try {
      resp = { label: `${refMode} (via Proxenos)`, kind: 'reference', ...(await callModel({ endpoint, model: refMode, system, user, maxTokens, explicitMaxTokens, config })) };
    } catch (e) {
      resp = { label: refMode, kind: 'reference', text: `(error: ${e.message})`, error: true };
    }
    references.push(resp);
    emitResponse(resp);
  }

  // Ensure every concurrent reference has resolved (and emitted) before the critic ranks.
  await Promise.all(refPromises);

  // LLM-as-critic: have the frontier model rate + rank every candidate — locals AND the
  // subscription references — so the ranking shows where each local lands against the
  // Claude tiers. The critic itself runs on one model (--critic-model, else the claude
  // default), never the comma-list passed to --reference-model.
  let critic = null;
  if (opts.critic) {
    const ranked = [...results, ...references].filter((r) => !r.error);
    if (ranked.length) {
      const via = opts['critic-via'] === 'proxenos' ? 'proxenos' : 'claude-cli';
      process.stderr.write(`  ⚖️  frontier critic (${opts['critic-model'] || (via === 'proxenos' ? 'local' : 'claude default')}, via ${via})…\n`);
      const candidates = ranked.map((r) => `### ${r.label}\n${r.text}`).join('\n\n');
      critic = {
        ...(await callCritic({
          via,
          model: opts['critic-model'],
          system: criticSystem(opts.task),
          user: `THE CHANGE (the diff the messages describe):\n\n${user}\n\nCANDIDATES:\n\n${candidates}`,
          endpoint,
          maxTokens,
          explicitMaxTokens,
          config,
        })),
        criticModel: opts['critic-model'],
      };
    }
  }

  const payload = { task: opts.task, lintCommit, results, references, critic };
  if (opts.json) {
    process.stdout.write(`${JSON.stringify({ type: 'result', ...stageJson(payload, { models, refMode, refModels }) })}\n`);
  } else {
    console.log(renderStage(payload));
  }
}

// `offload critic` — the app's two-phase critic: rank already-generated
// candidates without regenerating them, so the critic model can be swapped and
// re-run freely. Reads `{input, candidates:[{label,text}]}` JSON on stdin and
// emits one structured `{winner, rankings, …}` JSON object on stdout.
async function cmdCritic(opts) {
  const endpoint = resolveEndpoint(opts);
  if (!opts.task) throw new OffloadError('critic: --task <name> is required');
  let payload;
  try {
    payload = JSON.parse(await readStdin());
  } catch (e) {
    throw new OffloadError(`critic: stdin must be JSON {input, candidates:[{label,text}]} (${e.message})`);
  }
  const candidates = Array.isArray(payload?.candidates) ? payload.candidates : [];
  if (!candidates.length) throw new OffloadError('critic: no candidates provided');
  const via = opts['critic-via'] === 'proxenos' ? 'proxenos' : 'claude-cli';
  const { explicitMaxTokens, maxTokens } = tokenBudget(opts, 2048);
  const config = via === 'proxenos' ? await loadModelsConfig() : null;
  process.stderr.write(`  ⚖️  critic (${opts['critic-model'] || (via === 'proxenos' ? 'local' : 'claude default')}, via ${via})…\n`);
  const candidatesText = candidates.map((c) => `### ${c.label}\n${c.text}`).join('\n\n');
  const r = await callCritic({
    via,
    model: opts['critic-model'],
    system: criticSystemJson(opts.task),
    user: `THE CHANGE (the diff the messages describe):\n\n${payload.input ?? ''}\n\nCANDIDATES:\n\n${candidatesText}`,
    endpoint,
    maxTokens,
    explicitMaxTokens,
    config,
  });
  const parsed = parseCriticJson(r.text);
  process.stdout.write(
    `${JSON.stringify({
      type: 'critic',
      model: opts['critic-model'] ?? null,
      resolvedModel: r.model ?? null,
      winner: parsed.winner,
      rankings: parsed.rankings,
      text: r.text,
      error: !!r.error,
    })}\n`,
  );
}

async function main() {
  let parsed;
  try {
    parsed = parseArgs({ args: process.argv.slice(2), options, allowPositionals: true, strict: true });
  } catch (e) {
    fail(`${e.message}\n\n${USAGE}`);
  }
  const opts = parsed.values;
  const cmd = parsed.positionals[0];
  if (opts.help || !cmd) {
    console.log(USAGE);
    process.exit(opts.help ? 0 : 1);
  }
  try {
    if (cmd === 'models') await cmdModels(opts);
    else if (cmd === 'which') await cmdWhich(opts);
    else if (cmd === 'run') await cmdRun(opts);
    else if (cmd === 'stage') await cmdStage(opts);
    else if (cmd === 'critic') await cmdCritic(opts);
    else fail(`unknown command '${cmd}'\n\n${USAGE}`);
  } catch (e) {
    if (e instanceof OffloadError) fail(e.message);
    throw e;
  }
}

main();
