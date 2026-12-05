# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
import importlib.util
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from datetime import datetime, timezone
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('measure', os.environ.get('MEASURE_SOURCE', str(Path(__file__).with_name('measure.py'))))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
UNTIL = datetime(2026, 9, 16, tzinfo=timezone.utc)


def response(ident, model='claude-opus-5', stamp='2026-09-15T00:00:00Z', **usage):
    return dict(type='assistant', timestamp=stamp, message=dict(id=ident, model=model, usage=dict(
        input_tokens=usage.pop('input_tokens', 1000), output_tokens=usage.pop('output_tokens', 1), **usage)))


class Measurement(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        m.unknown_models.clear()

    def write(self, name, *rows):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(''.join(json.dumps(r) + '\n' for r in rows))
        return str(path)

    def test_streaming_last_usage(self):
        p = self.write('a.jsonl', response('a', output_tokens=2), response('a', output_tokens=9))
        r = m.measure_file(p, False)
        self.assertEqual((r['turns'], r['raw'], r['out']), (1, 1000, 9))

    def test_no_id_independent(self):
        p = self.write('a.jsonl', response(None), response(None))
        self.assertEqual(m.measure_file(p, False)['turns'], 2)

    def test_synthetic_not_first_turn(self):
        p = self.write('a.jsonl', response('s', model='<synthetic>', input_tokens=0, output_tokens=0), response('a'))
        r = m.measure_file(p, False)
        self.assertEqual((r['model'], r['first'], r['turns']), ('claude-opus-5', 1000, 1))

    def test_five_minute_price(self):
        p = self.write('a.jsonl', response('a', input_tokens=0, output_tokens=0,
            cache_creation_input_tokens=1_000_000, cache_creation={'ephemeral_5m_input_tokens': 1_000_000}))
        self.assertAlmostEqual(m.measure_file(p, False)['api'], 6.25)

    def test_mixed_durations(self):
        p = self.write('a.jsonl', response('a', input_tokens=0, output_tokens=0,
            cache_creation_input_tokens=2_000_000, cache_creation={'ephemeral_5m_input_tokens': 1_000_000, 'ephemeral_1h_input_tokens': 1_000_000}))
        self.assertAlmostEqual(m.measure_file(p, False)['api'], 16.25)

    def test_fable_versions(self):
        self.assertEqual(m.price('claude-fable-5')[2], 1)
        self.assertEqual(m.price('claude-fable-5-1')[2], .25)
        self.assertEqual(m.price('claude-fable-5-2'), (8, 16, .2, 40))
        self.assertEqual(m.price('claude-fable-5-2-20261201'), (8, 16, .2, 40))
        self.assertEqual(m.price('claude-opus-4-8')[0], 5)
        self.assertEqual(m.price('claude-fable-5-unknown'), m.ZERO)

    def test_five_five_rows(self):
        self.assertEqual(m.price('claude-opus-5-5'), (4, 8, .2, 20))
        self.assertEqual(m.price('claude-sonnet-5-5'), (2, 4, .1, 10))
        self.assertEqual(m.price('claude-haiku-5-5'), (.1, .2, .01, .5))
        self.assertEqual(m.price('claude-opus-5')[0], 5)  # not shadowed by opus-5-5

    def test_haiku_five_five_long_prompt_card(self):
        # Exactly 100,000 prompt tokens bills the short card; one more, the long
        # card for every category, cache reads included.
        def api(i, w, r, o):
            p = self.write('h.jsonl', response('h', model='claude-haiku-5-5', input_tokens=i, output_tokens=o,
                cache_creation_input_tokens=w, cache_creation={'ephemeral_5m_input_tokens': w},
                cache_read_input_tokens=r))
            return m.measure_file(p, False)['api']
        self.assertAlmostEqual(api(10_000, 40_000, 50_000, 1_000_000),
                               (10_000 * .1 + 40_000 * .125 + 50_000 * .01 + 1_000_000 * .5) / 1e6)
        self.assertAlmostEqual(api(10_000, 40_000, 50_001, 1_000_000),
                               (10_000 * .5 + 40_000 * .625 + 50_001 * .05 + 1_000_000 * 2.5) / 1e6)
        self.assertEqual(m.unknown_models, set())

    def test_cross_file_copy(self):
        self.write('a.jsonl', response('same', output_tokens=2))
        self.write('b.jsonl', response('same', stamp='2026-09-15T00:01:00Z', output_tokens=9))
        rs = m.collect(str(self.root), 30, False, until=UNTIL)['main']
        self.assertEqual(sum(r['turns'] for r in rs), 1)
        self.assertEqual(sum(r['out'] for r in rs), 9)

    def test_timestamp_window_and_original_start(self):
        self.write('a.jsonl', response('old', stamp='2026-08-01T00:00:00Z', input_tokens=123),
                   response('in'), response('end', stamp=UNTIL.isoformat()))
        rs = m.collect(str(self.root), 30, False, until=UNTIL)['main']
        self.assertEqual((rs[0]['turns'], rs[0]['first']), (1, 123))
        self.assertAlmostEqual(m.per_1k({'main': rs})['main'], .0005)

    def test_missing_metadata_retains_usage(self):
        self.write('session/subagents/agent.jsonl', response('a'))
        self.assertEqual(m.collect(str(self.root), 30, False, until=UNTIL)['unknown'][0]['turns'], 1)

    def test_model_switch_and_unique_session_count(self):
        self.write('a.jsonl', response('a'), response('b', model='claude-sonnet-5', stamp='2026-09-15T00:01:00Z'))
        rs = m.collect(str(self.root), 30, False, until=UNTIL)['main']
        self.assertEqual({r['model'] for r in rs}, {'claude-opus-5', 'claude-sonnet-5'})
        self.assertEqual(m.summarize(rs)['n'], 1)
        self.assertAlmostEqual(m.per_1k({'main': rs})['main'], .0102)

    def test_uniform_prefix_rate_not_size_weighted(self):
        a = m.measure_file(self.write('a.jsonl', response('a')), False)
        b = m.measure_file(self.write('b.jsonl', *[response(str(n), stamp=f'2026-09-15T01:{n//60:02}:{n%60:02}Z', input_tokens=100000) for n in range(101)]), False)
        self.assertAlmostEqual(m.per_1k({'main': [a, b]})['main'], .07)

    def test_missing_information_is_explicit(self):
        self.write('a.jsonl', response('no-time', stamp=None), response('unknown', model='future-model',
            cache_creation_input_tokens=7))
        diag = Counter()
        m.collect(str(self.root), 30, False, until=UNTIL, diagnostics=diag)
        self.assertEqual(diag['missing_timestamp_records'], 1)
        self.assertEqual(diag['unknown_cache_duration_records'], 1)
        self.assertIn('future-model', m.unknown_models)

    def test_worktree_default_uses_common_git_directory(self):
        with patch.object(m, 'git_path', return_value='/example/repo/.git'):
            self.assertTrue(m.default_project().endswith('/-example-repo'))

    def test_cli_incomplete_and_no_content(self):
        self.write('a.jsonl', response('a', model='future-model') | {'content': 'PRIVATE_FIXTURE_DO_NOT_PRINT'})
        for extra in ([], ['--json'], ['--claude-md'], ['--claude-md', '--json']):
            r = subprocess.run([sys.executable, spec.origin, '--project', str(self.root), '--until', UNTIL.isoformat(), *extra], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertNotIn('PRIVATE_FIXTURE_DO_NOT_PRINT', r.stdout + r.stderr)
            self.assertIn('future-model', r.stdout)
            if '--json' in extra:
                self.assertTrue(json.loads(r.stdout)['incomplete'])
            else:
                self.assertIn('INCOMPLETE', r.stdout)

    def test_cli_since_refuses_non_utf8_at_ref_and_now(self):
        self.write('a.jsonl', response('a'))
        env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
        env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull)
        git = ['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid',
               '-c', 'commit.gpgsign=false', '-c', f'core.hooksPath={os.devnull}']
        for committed, now in ((b'## A\n\xff\n', b'## A\nok\n'), (b'## A\nok\n', b'## A\n\xff\n')):
            with tempfile.TemporaryDirectory() as repo:
                claude_md = Path(repo, 'CLAUDE.md')
                claude_md.write_bytes(committed)
                for step in (['init', '-q'], ['add', 'CLAUDE.md'], ['commit', '-q', '-m', 'x']):
                    subprocess.run([*git, *step], cwd=repo, env=env, check=True, capture_output=True)
                claude_md.write_bytes(now)
                r = subprocess.run([sys.executable, spec.origin, '--project', str(self.root), '--until', UNTIL.isoformat(),
                                    '--claude-md', '--since', 'HEAD'], cwd=repo, env=env, capture_output=True, text=True)
                self.assertNotEqual(r.returncode, 0)
                self.assertIn('CLAUDE.md is not UTF-8', r.stderr)

    def test_cli_since_error_prefers_git_fatal_line(self):
        self.write('a.jsonl', response('a'))
        env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
        env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull, LC_ALL='C')
        git = ['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'commit.gpgsign=false',
               '-c', 'tag.gpgsign=false', '-c', f'core.hooksPath={os.devnull}']
        with tempfile.TemporaryDirectory() as repo:
            Path(repo, 'a.txt').write_text('x\n')
            for step in (['init', '-q'], ['add', 'a.txt'], ['commit', '-q', '-m', 'x'], ['tag', 'amb'], ['branch', 'amb']):
                subprocess.run([*git, *step], cwd=repo, env=env, check=True, capture_output=True)
            Path(repo, 'CLAUDE.md').write_text('## A\n')
            r = subprocess.run([sys.executable, spec.origin, '--project', str(self.root), '--until', UNTIL.isoformat(),
                                '--claude-md', '--since', 'amb'], cwd=repo, env=env, capture_output=True, text=True)
            self.assertNotEqual(r.returncode, 0)
            self.assertIn('ambiguous', subprocess.run([*git, 'show', 'amb:CLAUDE.md'], cwd=repo, env=env,
                                                      capture_output=True, text=True).stderr)
            self.assertIn('git show amb:CLAUDE.md failed: fatal:', r.stderr)

    def test_cli_since_reports_sections(self):
        self.write('a.jsonl', response('a'))
        base = [sys.executable, spec.origin, '--project', str(self.root), '--until', UNTIL.isoformat(), '--claude-md']
        r = subprocess.run([*base, '--since', 'HEAD', '--json'], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        since = json.loads(r.stdout)['since']
        self.assertEqual(since['ref'], 'HEAD')
        self.assertTrue(since['sections'])
        r = subprocess.run([*base, '--since', 'no-such-ref-xyz'], capture_output=True, text=True,
                           env=dict(os.environ, LC_ALL='C'))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn('git show no-such-ref-xyz:CLAUDE.md failed: fatal:', r.stderr)
        r = subprocess.run([*base, '--since', 'HEAD'], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        out = r.stdout.splitlines()
        header, total = out[1], out[-1]
        self.assertTrue(header.startswith('since HEAD:') and header.endswith('  section'), header)
        self.assertTrue(total.endswith('  TOTAL'), total)
        labels, numbers = list(re.finditer(r'\S+', header))[-4:], list(re.finditer(r'\S+', total))
        self.assertEqual([x.end() for x in labels[:3]], [x.end() for x in numbers[:3]])
        self.assertEqual(labels[3].start(), numbers[3].start())

    def test_cli_since_refuses_empty_and_dash_refs(self):
        self.write('a.jsonl', response('a'))
        base = [sys.executable, spec.origin, '--project', str(self.root), '--until', UNTIL.isoformat(), '--claude-md']
        with tempfile.TemporaryDirectory() as out:
            for ref in ('', f'--output={out}/x', '-p'):
                r = subprocess.run([*base, f'--since={ref}'], capture_output=True, text=True)
                self.assertNotEqual(r.returncode, 0, ref)
                self.assertIn("--since needs a ref that is not empty and does not start with '-'", r.stderr)
            self.assertEqual(os.listdir(out), [])

    def test_invalid_window(self):
        for extra in (['--days', '0'], ['--days', '-1'], ['--until', '2026-09-16']):
            r = subprocess.run([sys.executable, spec.origin, *extra], capture_output=True, text=True)
            self.assertNotEqual(r.returncode, 0)



THEN = "# T\nintro\n## A\naa\n### A1\nx\n## Gone\ng\n"
NOW = "# T\nintro\n## A\naaaa\n### A1\nx\n## New é\nn\n## A\nz\n"


class ClaudeMdGrowth(unittest.TestCase):
    def test_sections_split_at_h2_h3_and_sum_to_file(self):
        rows = m.sections(NOW)
        self.assertEqual([n for n, _ in rows],
                         ['(before the first heading)', '## A', '### A1', '## New é', '## A [2]'])
        self.assertEqual(dict(rows)['## A'], len('## A\naaaa\n'))
        self.assertEqual(dict(rows)['## New é'], len('## New é\nn\n'.encode()))
        self.assertEqual(sum(b for _, b in rows), len(NOW.encode()))

    def test_sections_skip_fences_and_split_at_lf_only(self):
        text = "## A\n```sh\n## x\n```\n## B\nu\u2028## y\x0c## z\n"
        rows = m.sections(text)
        self.assertEqual([n for n, _ in rows], ['## A', '## B'])
        self.assertEqual(sum(b for _, b in rows), len(text.encode()))
        self.assertEqual([n for n, _ in m.sections("## A\n## B")], ['## A', '## B'])

    def test_sections_fences_follow_their_opener(self):
        cases = {
            "## A\n````\n```\n## x\n````\n## B\n": ['## A', '## B'],
            "## A\n~~~\n## x\n~~~\n## B\n": ['## A', '## B'],
            "## A\n```x``` y\n## B\n": ['## A', '## B'],
            "## A\n```\n```sh\n## x\n```\n## B\n": ['## A', '## B'],
            "## A\n~~~\n```\n## x\n~~~\n## B\n": ['## A', '## B'],
        }
        for text, names in cases.items():
            rows = m.sections(text)
            self.assertEqual([n for n, _ in rows], names, text)
            self.assertEqual(sum(b for _, b in rows), len(text.encode()), text)

    def test_growth_counts_lf_on_both_sides(self):
        lf, crlf = "## A\nx\n", "## A\r\nx\r\n"
        self.assertEqual(m.growth(lf, crlf), [('## A', 7, 7)])
        self.assertEqual(m.growth(crlf, lf), [('## A', 7, 7)])
        self.assertEqual(m.growth(crlf, crlf + "yy\r\n"), [('## A', 7, 10)])

    def test_growth_pairs_by_heading_and_keeps_gone_sections(self):
        rows = m.growth(THEN, NOW)
        self.assertEqual(rows[1], ('## A', 8, 10))
        self.assertEqual(rows[2], ('### A1', 9, 9))
        self.assertIn(('## New é', 0, len('## New é\nn\n'.encode())), rows)
        self.assertEqual(rows[-1], ('## Gone', 10, 0))
        self.assertEqual(sum(r[1] for r in rows), len(THEN.encode()))
        self.assertEqual(sum(r[2] for r in rows), len(NOW.encode()))

    def test_since_requires_claude_md(self):
        r = subprocess.run([sys.executable, spec.origin, '--since', 'HEAD'], capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn('--since requires --claude-md', r.stderr)


if __name__ == '__main__':
    unittest.main()
