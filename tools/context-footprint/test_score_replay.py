# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
import importlib.util
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent))
spec = importlib.util.spec_from_file_location('scorer', os.environ.get('SCORER_SOURCE', str(Path(__file__).with_name('score_replay.py'))))
s = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s)


class Scoring(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / 'repo'
        self.root.mkdir()
        (self.root / 'fixture.rs').write_text('Thing\n')
        (self.root / 'empty.rs').write_text('')
        (self.root / 'scratch.rs').write_text('untracked\n')
        (self.root.parent / 'outside.rs').write_text('outside\n')
        self.files = ['fixture.rs', 'empty.rs']

    def score(self, text):
        return s.score_text(text, str(self.root), self.files, {})

    def test_terminal_newline_is_not_an_extra_line(self):
        self.assertEqual(self.score('fixture.rs:1')['resolve'], 1)
        self.assertEqual(self.score('fixture.rs:2')['resolve'], 0)
        self.assertEqual(self.score('empty.rs:1')['resolve'], 0)

    def test_tracked_paths_only(self):
        self.assertEqual(self.score('scratch.rs:1')['resolve'], 0)
        self.assertEqual(self.score('scratch.rs')['cited'], set())

    def test_no_escape(self):
        for path in ('../outside.rs', str(self.root.parent / 'outside.rs')):
            self.assertIsNone(s.resolve(path, str(self.root), self.files))
        (self.root / 'link.rs').symlink_to(self.root.parent / 'outside.rs')
        self.assertIsNone(s.resolve('link.rs', str(self.root), self.files + ['link.rs']))

    def test_supported_absolute_and_relative_paths(self):
        for path in (str(self.root / 'fixture.rs'), './fixture.rs', '/workspace/fixture.rs'):
            self.assertEqual(s.resolve(path, str(self.root), self.files), 'fixture.rs')

    def test_suffix_ambiguity(self):
        for directory in ('one', 'two'):
            (self.root / directory).mkdir()
            (self.root / directory / 'lib.rs').write_text('body\n')
        files = self.files + ['one/lib.rs', 'two/lib.rs']
        self.assertIsNone(s.resolve('lib.rs', str(self.root), files))
        self.assertEqual(s.resolve('lib.rs', str(self.root), files, 'one/lib.rs then two/lib.rs'), 'two/lib.rs')
        self.assertEqual(s.resolve('lib.rs', str(self.root), ['one/lib.rs']), 'one/lib.rs')

    def test_prior_path_anchor_is_not_a_symbol(self):
        result = self.score('`Thing` at `fixture.rs:1`, also fixture.rs:1')
        self.assertEqual((result['named'], result['judged']), (2, 2))
        self.assertEqual(self.score('`WrongSymbol` at fixture.rs:1')['named'], 0)

    def test_handback_skips_a_partial_trailing_line(self):
        # A running subagent's transcript can end mid-line; the scorer reads
        # in-progress replays, so a torn line is skipped, not fatal.
        path = Path(self.tmp.name) / 'running.jsonl'
        path.write_text('{"type": "user", "timestamp": "2026-09-16T00:00:00Z"}\n'
                        '{"type": "user", "timestamp": "2026-09-16T00:00:05Z"}\n'
                        '\n{"type": "assist')
        self.assertEqual(s.handback(str(path)), ('', 5))


if __name__ == '__main__':
    unittest.main()
