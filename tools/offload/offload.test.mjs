// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Black-box tests for offload's model config and candidate fallback. The CLI runs as a
// child process against a stub Proxenos endpoint, so what is pinned is the observable
// contract: which requests went out, in what order, with what body, and what the caller
// saw. Run with `node --test tools/offload/` (or `bun test tools/offload/`).
// OFFLOAD_BIN=<path to an offload.mjs> points the suite at another build — the check
// that these tests fail against the code before this change.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { spawn } from 'node:child_process';
import { cp, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const BIN = process.env.OFFLOAD_BIN ?? path.join(HERE, 'offload.mjs');

const ok = (text) => (body) => ({
  status: 200,
  json: { type: 'message', role: 'assistant', model: body.model, content: [{ type: 'text', text }], stop_reason: 'end_turn', usage: { input_tokens: 3, output_tokens: 5 } },
});
const refuse = (status, type, message) => () => ({ status, json: { type: 'error', error: { type, message } } });
const noPool = refuse(404, 'not_found_error', 'no eligible pool for this model (1 matching pool(s) filtered out)');

// A stub endpoint: `routes` maps a wire model id to a handler returning the response;
// every POSTed body is recorded in `seen`, each request's Authorization in `auth`, and GET /v1/models lists `listed`.
async function stub(routes, listed = []) {
  const seen = [];
  const auth = [];
  const server = http.createServer((req, res) => {
    auth.push(req.headers.authorization);
    let data = '';
    req.on('data', (c) => (data += c));
    req.on('end', () => {
      if (req.method === 'GET' && req.url === '/v1/models') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ object: 'list', data: listed.map((id) => ({ id, object: 'model' })) }));
        return;
      }
      const body = JSON.parse(data);
      seen.push(body);
      const out = (routes[body.model] ?? noPool)(body);
      if (out.sse) {
        res.writeHead(200, { 'content-type': 'text/event-stream' });
        for (const evt of out.sse) res.write(`data: ${JSON.stringify(evt)}\n\n`);
        if (out.die) res.socket.destroy();
        else res.end();
        return;
      }
      res.writeHead(out.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(out.json));
    });
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return { url: `http://127.0.0.1:${server.address().port}`, seen, auth, close: () => new Promise((r) => server.close(r)) };
}

async function scratch() {
  const dir = await mkdtemp(path.join(tmpdir(), 'offload-test-'));
  return { dir, cleanup: () => rm(dir, { recursive: true, force: true }) };
}

async function configFile(dir, text) {
  const file = path.join(dir, 'offload.models');
  await writeFile(file, text);
  return file;
}

// HOME and XDG_CONFIG_HOME point into the scratch dir so a developer's own per-machine
// layer never leaks into a result.
function runCli(args, { dir, endpoint, env = {}, input = 'a change to describe', bin = BIN, preload }) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [...(preload ? [process.versions.bun ? '--preload' : '--import', preload] : []), bin, ...args], {
      env: { PATH: process.env.PATH, HOME: dir, XDG_CONFIG_HOME: path.join(dir, 'xdg'), PROXENOS_ENDPOINT: endpoint, ...env },
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (c) => (stdout += c));
    child.stderr.on('data', (c) => (stderr += c));
    child.on('close', (code) => resolve({ code, stdout, stderr }));
    child.stdin.end(input);
  });
}

async function withRig(routes, listed, config, fn) {
  const s = await stub(routes, listed);
  const t = await scratch();
  try {
    const file = config == null ? undefined : await configFile(t.dir, config);
    await fn({ s, dir: t.dir, run: (args, opts = {}) => runCli(args, { dir: t.dir, endpoint: s.url, ...opts, env: { ...(file ? { OFFLOAD_MODELS_FILE: file } : {}), ...opts.env } }) });
  } finally {
    await s.close();
    await t.cleanup();
  }
}

const models = (s) => s.seen.map((b) => b.model);

test('a candidate with no eligible pool hands over to the next', async () => {
  await withRig({ 'local/floor': ok('drafted locally') }, [], 'task draft-commit gpu-a-vllm local/floor\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit', '--input', '-']);
    assert.equal(r.code, 0, r.stderr);
    assert.equal(r.stdout.trim(), 'drafted locally');
    assert.deepEqual(models(s), ['gpu-a-vllm', 'local/floor']);
    assert.match(r.stderr, /\[gpu-a-vllm: HTTP 404: no eligible pool.*trying the next candidate\]/);
    assert.match(r.stderr, /\[local\/floor · \d+ ms · in\/out 3\/5\]/);
  });
});

test('backends unreachable (502), a grant denial (403), saturation (429) and an engine 5xx hand over too', async () => {
  const routes = {
    'gpu-a-vllm': refuse(502, 'api_error', 'all candidate backends were unreachable: peer refused: not_routable'),
    'gpu-b-vllm': refuse(403, 'permission_error', 'grant denied'),
    'gpu-c-vllm': refuse(429, 'rate_limit_error', 'peer refused: saturated'),
    'gpu-d-vllm': refuse(500, 'api_error', 'chat template error'),
    'local/floor': ok('ok'),
  };
  await withRig(routes, [], 'task draft-commit gpu-a-vllm gpu-b-vllm gpu-c-vllm gpu-d-vllm local/floor\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit']);
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(models(s), ['gpu-a-vllm', 'gpu-b-vllm', 'gpu-c-vllm', 'gpu-d-vllm', 'local/floor']);
  });
});

test('a malformed request (400) is fatal: the next candidate is never tried', async () => {
  const routes = { 'gpu-a-vllm': refuse(400, 'invalid_request_error', 'unknown field frobnicate'), 'local/floor': ok('ok') };
  await withRig(routes, [], 'task draft-commit gpu-a-vllm local/floor\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit']);
    assert.notEqual(r.code, 0);
    assert.deepEqual(models(s), ['gpu-a-vllm']);
    assert.match(r.stderr, /HTTP 400/);
  });
});

test('a context-window refusal hands over, since the next model may fit', async () => {
  // vLLM's /v1/messages relays the refusal as a 500 internal_error (the shape measured
  // live through proxd); another engine answers 400. llama.cpp's llama-server words it
  // its own way, as a 400 exceed_context_size_error (measured live through proxd,
  // 2026-10-08). All three are the same refusal.
  const tooLong = "This model's maximum context length is 32768 tokens. However, you requested 64 output tokens and your prompt contains at least 32705 input tokens";
  const llamaTooLong = 'request (109038 tokens) exceeds the available context size (65536 tokens), try increasing it';
  const routes = {
    'gpu-vllm-shape': refuse(500, 'internal_error', tooLong),
    'gpu-400-shape': refuse(400, 'invalid_request_error', tooLong),
    'gpu-llamacpp-shape': refuse(400, 'exceed_context_size_error', llamaTooLong),
    'local/floor': ok('summary'),
  };
  await withRig(routes, [], 'task summarize gpu-vllm-shape gpu-400-shape gpu-llamacpp-shape local/floor\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'summarize']);
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(models(s), ['gpu-vllm-shape', 'gpu-400-shape', 'gpu-llamacpp-shape', 'local/floor']);
    assert.match(r.stderr, /\[gpu-vllm-shape: context too long for this model \(HTTP 500\)/);
    assert.match(r.stderr, /\[gpu-400-shape: context too long for this model \(HTTP 400\)/);
    assert.match(r.stderr, /\[gpu-llamacpp-shape: context too long for this model \(HTTP 400\)/);
  });
});

test('proxd itself unreachable is fatal', async () => {
  const t = await scratch();
  try {
    const file = await configFile(t.dir, 'task draft-commit gpu-a-vllm local/floor\n');
    const r = await runCli(['run', '--task', 'draft-commit'], { dir: t.dir, endpoint: 'http://127.0.0.1:9', env: { OFFLOAD_MODELS_FILE: file } });
    assert.notEqual(r.code, 0);
    assert.match(r.stderr, /cannot reach Proxenos/);
    assert.doesNotMatch(r.stderr, /trying the next candidate/);
  } finally {
    await t.cleanup();
  }
});

test('a glob expands over the live model list in list order, deduped, and skips aliases', async () => {
  const listed = ['local/critic-vllm', 'gpu-a-vllm', 'Local-Model', 'gpu-b-vllm'];
  await withRig({ 'local/floor': ok('ok') }, listed, 'task draft-commit gpu-b-vllm *-vllm local/floor\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit']);
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(models(s), ['gpu-b-vllm', 'gpu-a-vllm', 'local/floor']);
  });
});

test('profiles stack by glob; inline beats a profile; a profile max_tokens is a floor; --max-tokens beats all', async () => {
  const config = [
    'profile *-vllm reasoning_effort=high max_tokens=4096',
    'profile *qwen3* chat_template_kwargs.enable_thinking=false',
    'task draft-commit qwen3-x-vllm@reasoning_effort=low',
    'task summarize qwen3-x-vllm',
    '',
  ].join('\n');
  await withRig({ 'qwen3-x-vllm': ok('ok') }, [], config, async ({ s, run }) => {
    assert.equal((await run(['run', '--task', 'draft-commit'])).code, 0);
    assert.equal((await run(['run', '--task', 'draft-commit', '--max-tokens', '100'])).code, 0);
    assert.equal((await run(['run', '--task', 'summarize'])).code, 0);
    const [draft, capped, summary] = s.seen;
    assert.equal(draft.reasoning_effort, 'low');
    assert.deepEqual(draft.chat_template_kwargs, { enable_thinking: false });
    assert.equal(draft.max_tokens, 4096);
    assert.equal(capped.max_tokens, 100);
    assert.equal(summary.reasoning_effort, 'high');
    assert.equal(summary.max_tokens, 8192);
  });
});

// vLLM's /v1/messages reads reasoning effort only from output_config.effort; a top-level
// reasoning_effort is dropped without an error, so a profile that sets it changes nothing.
test('the shipped gpt-oss profile names its effort where /v1/messages reads it', async () => {
  await withRig({ 'gpt-oss-120b-vllm': ok('ok') }, [], null, async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit', '--model', 'gpt-oss-120b-vllm'], { env: { OFFLOAD_MODELS_FILE: path.join(HERE, 'offload.models') } });
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(s.seen[0].output_config, { effort: 'medium' });
    assert.equal('reasoning_effort' in s.seen[0], false);
  });
});

test('profile and inline knobs send numbers as JSON numbers, decimals included', async () => {
  const config = 'profile gpu-a-vllm temperature=0.7 top_k=20 min_p=-0.5 tag=1.2.3\ntask draft-commit gpu-a-vllm@top_p=0.8\n';
  await withRig({ 'gpu-a-vllm': ok('ok') }, [], config, async ({ s, run }) => {
    assert.equal((await run(['run', '--task', 'draft-commit'])).code, 0);
    const [body] = s.seen;
    assert.equal(body.temperature, 0.7);
    assert.equal(body.top_p, 0.8);
    assert.equal(body.top_k, 20);
    assert.equal(body.min_p, -0.5);
    assert.equal(body.tag, '1.2.3');
  });
});

test('--model and OFFLOAD_MODEL override the task line', async () => {
  await withRig({ 'b-model': ok('ok') }, [], 'task draft-commit from-config\n', async ({ s, run }) => {
    assert.equal((await run(['run', '--task', 'draft-commit', '--model', 'a-vllm,b-model'])).code, 0);
    assert.equal((await run(['run', '--task', 'draft-commit'], { env: { OFFLOAD_MODEL: 'b-model' } })).code, 0);
    assert.deepEqual(models(s), ['a-vllm', 'b-model', 'b-model']);
  });
});

test('a prototype-reaching profile key is refused', async () => {
  await withRig({}, [], 'profile * __proto__.polluted=1\ntask draft-commit m\n', async ({ s, run }) => {
    const r = await run(['run', '--task', 'draft-commit']);
    assert.notEqual(r.code, 0);
    assert.match(r.stderr, /prototype path/);
    assert.equal(s.seen.length, 0);
  });
});

test('streaming: a refusal before any token hands over; once a token is out, nothing does', async () => {
  const start = { type: 'message_start', message: { model: 'x', usage: { input_tokens: 1 } } };
  const delta = (text) => ({ type: 'content_block_delta', delta: { type: 'text_delta', text } });
  const overloaded = { type: 'error', error: { type: 'overloaded_error', message: 'Overloaded' } };
  const routes = {
    'local/floor': () => ({ sse: [start, delta('streamed '), delta('draft'), { type: 'message_stop' }] }),
    'gpu-early-error-vllm': () => ({ sse: [start, overloaded] }),
    'gpu-late-error-vllm': () => ({ sse: [start, delta('half an ans'), overloaded] }),
    'gpu-dies-vllm': () => ({ sse: [start, delta('half an ans')], die: true }),
  };
  const config = [
    'task draft-commit gpu-a-vllm gpu-early-error-vllm local/floor',
    'task draft-pr gpu-late-error-vllm local/floor',
    'task summarize gpu-dies-vllm local/floor',
    '',
  ].join('\n');
  await withRig(routes, [], config, async ({ s, run }) => {
    const handed = await run(['run', '--task', 'draft-commit', '--stream']);
    assert.equal(handed.code, 0, handed.stderr);
    assert.equal(handed.stdout.trim(), 'streamed draft');
    assert.deepEqual(models(s), ['gpu-a-vllm', 'gpu-early-error-vllm', 'local/floor']);
    for (const [task, first] of [['draft-pr', 'gpu-late-error-vllm'], ['summarize', 'gpu-dies-vllm']]) {
      s.seen.length = 0;
      const r = await run(['run', '--task', task, '--stream']);
      assert.notEqual(r.code, 0, `${first} must not hand over after a token`);
      assert.deepEqual(models(s), [first]);
    }
  });
});

test('a task without candidates is a clear error', async () => {
  await withRig({}, [], 'task summarize m\n', async ({ run }) => {
    const r = await run(['run', '--task', 'draft-commit']);
    assert.notEqual(r.code, 0);
    assert.match(r.stderr, /no candidates for task 'draft-commit'/);
  });
});

test('the per-machine layer replaces a task line and adds profiles', async () => {
  const s = await stub({ 'machine-choice-vllm': ok('ok') });
  const t = await scratch();
  try {
    // A copy of the tool, so its repo-default layer is this test's file.
    const tool = path.join(t.dir, 'tool');
    await mkdir(tool);
    await cp(BIN, path.join(tool, 'offload.mjs'));
    await cp(path.join(HERE, 'templates'), path.join(tool, 'templates'), { recursive: true });
    await writeFile(path.join(tool, 'offload.models'), 'profile *-vllm reasoning_effort=high\ntask draft-commit repo-choice\n');
    await mkdir(path.join(t.dir, 'xdg', 'proxenos'), { recursive: true });
    await writeFile(path.join(t.dir, 'xdg', 'proxenos', 'offload.models'), 'profile *-vllm max_tokens=3000\ntask draft-commit machine-choice-vllm\n');
    const r = await runCli(['run', '--task', 'draft-commit'], { dir: t.dir, endpoint: s.url, bin: path.join(tool, 'offload.mjs') });
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(models(s), ['machine-choice-vllm']);
    assert.equal(s.seen[0].reasoning_effort, 'high');
    assert.equal(s.seen[0].max_tokens, 3000);
  } finally {
    await s.close();
    await t.cleanup();
  }
});

test('which lists the candidates with their knobs and sends nothing', async () => {
  const config = 'profile *-vllm reasoning_effort=high\ntask draft-commit gpu-a-vllm *-vllm local/floor\n';
  await withRig({}, ['gpu-b-vllm'], config, async ({ s, run }) => {
    const r = await run(['which', '--task', 'draft-commit']);
    assert.equal(r.code, 0, r.stderr);
    assert.deepEqual(
      r.stdout.split('\n').filter((l) => l.startsWith('  ')).map((l) => l.trim().split(/\s+/)[0]),
      ['gpu-a-vllm', 'gpu-b-vllm', 'local/floor'],
    );
    assert.match(r.stdout, /gpu-a-vllm\s+\{"max_tokens":2048,"reasoning_effort":"high"\}/);
    assert.equal(s.seen.length, 0);
  });
});

test('the key goes to the port: the named file, else the seat of this repo, else the default place', async () => {
  const home = { darwin: 'Library/Application Support/proxenos', win32: 'proxenos' }[process.platform] ?? '.local/share/proxenos';
  await withRig({ m: ok('done') }, ['m'], 'task t m\n', async ({ s, dir, run }) => {
    const put = async (folder, key) => {
      await mkdir(path.join(dir, folder), { recursive: true });
      await writeFile(path.join(dir, folder, 'http-listen.key'), `${key}\n`);
      return path.join(dir, folder, 'http-listen.key');
    };
    const env = process.platform === 'win32' ? { USERPROFILE: dir, LOCALAPPDATA: dir } : {};
    const sent = async (extra = {}) => {
      s.auth.length = 0;
      for (const args of [['models'], ['run', '--task', 'summarize', '--model', 'm']]) {
        const r = await run(args, { env: { ...env, ...extra } });
        assert.equal(r.code, 0, r.stderr);
        assert.doesNotMatch(r.stdout + r.stderr, /pxk_/);
      }
      assert.ok(s.auth.length >= 2);
      return [...new Set(s.auth)];
    };
    assert.deepEqual(await sent(), [undefined]);
    await put(home, 'pxk_default');
    assert.deepEqual(await sent(), ['Bearer pxk_default']);
    await put('.proxenos/selfhost/state', 'pxk_seat');
    assert.deepEqual(await sent(), ['Bearer pxk_seat']);
    const named = await put('elsewhere', 'pxk_named');
    assert.deepEqual(await sent({ PROXENOS_HTTP_KEY_FILE: named }), ['Bearer pxk_named']);
    const gone = await run(['models'], { env: { ...env, PROXENOS_HTTP_KEY_FILE: path.join(dir, 'gone') } });
    assert.notEqual(gone.code, 0);
    assert.match(gone.stderr, /key of the local model port/);
  });
});

test('the key goes to a loopback address only', async () => {
  const t = await scratch();
  try {
    const file = path.join(t.dir, 'key');
    await writeFile(file, 'pxk_named');
    // A fetch that records and sends nothing: these addresses are not ours.
    const preload = path.join(t.dir, 'fetch.mjs');
    await writeFile(
      preload,
      "globalThis.fetch = async (url, init) => { process.stderr.write(`ASKED ${JSON.stringify(init?.headers ?? {})}\\n`); return new Response('{\"data\":[]}'); };",
    );
    for (const [endpoint, keyed] of [
      ['http://127.0.0.1:1', true],
      ['http://127.9.9.9:1', true],
      ['http://localhost:1', true],
      ['http://[::1]:1', true],
      ['http://example.com:1', false],
      ['http://127.0.0.1.example.com', false],
      ['http://127.0.0.1@example.com', false],
      ['http://localhost.example.com', false],
      ['127.0.0.1:1', false],
      ['localhost:1', false],
    ]) {
      const r = await runCli(['models'], { dir: t.dir, endpoint, env: { PROXENOS_HTTP_KEY_FILE: file }, preload });
      assert.match(r.stderr, /ASKED/, `${endpoint}: ${r.stderr}`);
      assert.equal(r.stderr.includes('pxk_named'), keyed, `${endpoint}: ${r.stderr}`);
    }
  } finally {
    await t.cleanup();
  }
});

test('an endpoint without http:// is an error in words, not a stack trace', async () => {
  const t = await scratch();
  try {
    const file = path.join(t.dir, 'key');
    await writeFile(file, 'pxk_named');
    for (const args of [['models'], ['run', '--task', 'summarize', '--model', 'm']]) {
      const r = await runCli(args, { dir: t.dir, endpoint: '127.0.0.1:1', env: { PROXENOS_HTTP_KEY_FILE: file } });
      assert.notEqual(r.code, 0);
      assert.match(r.stderr, /^offload: cannot reach /m);
      assert.doesNotMatch(r.stderr, /pxk_|^\s+at /m);
    }
  } finally {
    await t.cleanup();
  }
});

test('a file that holds no key is named, not shown, and nothing is sent', async () => {
  await withRig({ m: ok('done') }, ['m'], 'task t m\n', async ({ s, dir, run }) => {
    const file = path.join(dir, 'key');
    for (const held of ['pxk_one\npxk_two\n', 'SECRET', '']) {
      await writeFile(file, held);
      for (const args of [['models'], ['run', '--task', 'summarize', '--model', 'm']]) {
        const r = await run(args, { env: { PROXENOS_HTTP_KEY_FILE: file } });
        assert.notEqual(r.code, 0);
        assert.match(r.stderr, /key does not hold a key/);
        assert.doesNotMatch(r.stdout + r.stderr, /pxk_|SECRET/);
      }
    }
    assert.equal(s.auth.length, 0);
  });
});

test('an ANTHROPIC_API_KEY that no header can carry is named, not shown, and nothing is sent', async () => {
  await withRig({ m: ok('done') }, [], 'task t m\n', async ({ s, run }) => {
    const args = ['run', '--task', 'summarize', '--model', 'm'];
    for (const held of ['SECRET\nSECRET', 'SECRET\rSECRET', 'SECRET\u201c']) {
      const r = await run(args, { env: { ANTHROPIC_API_KEY: held } });
      assert.notEqual(r.code, 0);
      assert.match(r.stderr, /ANTHROPIC_API_KEY holds a character that a header cannot carry/);
      assert.doesNotMatch(r.stdout + r.stderr, /SECRET|ByteString/);
    }
    assert.deepEqual(models(s), []);
    const whole = await run(args, { env: { ANTHROPIC_API_KEY: 'SECRET\n' } });
    assert.equal(whole.code, 0, whole.stderr);
    assert.deepEqual(models(s), ['m']);
  });
});

test('a 401 says where the key came from and how to name another', async () => {
  const no = refuse(401, 'authentication_error', 'This endpoint needs its key.');
  await withRig({ m: no }, [], 'task t m\n', async ({ dir, run }) => {
    const args = ['run', '--task', 'summarize', '--model', 'm'];
    const none = await run(args);
    assert.notEqual(none.code, 0);
    assert.match(none.stderr, /No key file was found.*PROXENOS_HTTP_KEY_FILE/s);
    const file = path.join(dir, 'key');
    await writeFile(file, 'pxk_wrong');
    const wrong = await run(args, { env: { PROXENOS_HTTP_KEY_FILE: file } });
    assert.match(wrong.stderr, /The key came from .*key; .*PROXENOS_HTTP_KEY_FILE/s);
    assert.doesNotMatch(wrong.stderr, /pxk_/);
  });
});
