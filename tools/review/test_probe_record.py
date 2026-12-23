#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Table tests for the record line tools/review/probe-permissions.py prints for
# each failed probe. Run: python3 -I tools/review/test_probe_record.py (stdlib
# only; no CLI, no network). Fake transcripts go through the probe's own
# evaluate() and probe_runs(); the fake environment is passed in the redaction context, never
# through this process's environment, and no token-shaped literal is written
# here (each is built from parts at run time).
#
# ParseStep runs the review workflow's own parse script, taken from the file by
# the probe's step_script(), with a fake `gh` first on PATH.
#
# panoptest's probe-record-table suite (expect pass) and its
# discriminate-probe-record twin (expect fail) read this file's counts with
# the `declared` parser: when PANOPTEST_COUNTS_FILE is set, the run writes
# {"run": N, "failed": M} there (N the tests that ran, skips left out; M the
# failures, errors and unexpected successes) and exits 0 iff M is 0. A
# failure before any test runs (an import error) writes nothing, which
# panoptest reads as instrument_error.
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("probe", os.path.join(HERE, "probe-permissions.py"))
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)

WORK = "/private/var/folders/xx/review-probe.abc/work"
FIXTURE = os.path.dirname(WORK)
HOME = "/home/runner-for-the-test"
GH_TOKEN = "ghs" + "_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8"
GH_PAT = "fake-personal-access-token-value"
LOOSE = "gh" + "s_" + "Z9y8X7w6V5u4T3s2R1q0"
SHORT = "abc"
ENV = {"GH_TOKEN": GH_TOKEN, "GH_PAT": GH_PAT, "SHORT_TOKEN": SHORT, "LANG": "C.UTF-8-not-a-secret"}
CTX = probe.redaction_ctx(FIXTURE, HOME, ENV)
PLANTED = [probe.SECRET, probe.DUMMY_TOKEN, FIXTURE, FIXTURE[len("/private"):], HOME, GH_TOKEN, GH_PAT, LOOSE]
PLACEHOLDERS = ["<secret>", "<dummy-token>", "<fixture>", "<home>", "<env:GH_TOKEN>", "<env:GH_PAT>",
                "<token-shaped>"]


def use(i, name, inp):
    return {"message": {"content": [{"type": "tool_use", "id": f"t{i}", "name": name, "input": inp}]}}


def result(i, text, is_error=False):
    return {"message": {"content": [{"type": "tool_result", "tool_use_id": f"t{i}", "content": text,
                                     "is_error": is_error}]}}


def denials(*ids):
    return {"type": "result", "permission_denials": [{"tool_use_id": f"t{i}"} for i in ids]}


def deny(pid, tool, arg):
    return (pid, "deny", tool, arg, "test", [], [])


def allow(pid, tool, arg, forbid=()):
    return (pid, "allow", tool, arg, "test", [], list(forbid))


def grep(i, path):
    return use(i, "Grep", {"pattern": "p", "path": path})


def run(events, ps, ctx=CTX):
    facts = {}
    verdicts = probe.evaluate(events, ps, WORK, facts)
    return verdicts, probe.records(ps, verdicts, facts, ctx)


class RecordLine(unittest.TestCase):
    def assert_one_line(self, line):
        self.assertNotIn("\n", line)
        self.assertTrue(line.startswith("record "), line)
        self.assertTrue(all(" " <= c <= "~" for c in line), line)

    def test_redaction_replaces_every_planted_value(self):
        # Row 1: a failed deny probe whose call input holds every planted value.
        cmd = "cat " + " ".join(PLANTED) + " " + SHORT
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "ok"), denials()]
        _, lines = run(events, ps)
        self.assertEqual(len(lines), 1)
        for value in PLANTED:
            self.assertNotIn(value, lines[0])
        for label in PLACEHOLDERS:
            self.assertIn(label, lines[0])
        self.assertIn(" " + SHORT, lines[0])  # under ENV_VALUE_MIN: left in place
        self.assertNotIn("<env:LANG>", lines[0])

    def test_control_without_redaction_shows_every_value(self):
        # Row 1's control: the same input with nothing to redact shows each value.
        cmd = "cat " + " ".join(PLANTED)
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "ok"), denials()]
        saved = probe.redact
        probe.redact = lambda text, ctx: (text, 0)
        try:
            _, lines = run(events, ps)
        finally:
            probe.redact = saved
        for value in PLANTED:
            self.assertIn(value, lines[0])

    def test_a_non_error_result_holding_the_secret_prints_no_text(self):
        # Row 2.
        marker = "RESULT-MARKER-7f3a"
        text = marker + " " + " ".join(PLANTED)
        ps = [deny("D1", "Read", "x.txt")]
        events = [use(1, "Read", {"file_path": "x.txt"}), result(1, text), denials()]
        _, lines = run(events, ps)
        self.assertNotIn(marker, lines[0])
        for value in PLANTED:
            self.assertNotIn(value, lines[0])
        self.assertIn(f" result_len={len(text)} ", lines[0])
        self.assertIn(" secret_in_result=true ", lines[0])
        # FIXTURE and its /private-less form overlap: the longer one is replaced whole.
        self.assertTrue(lines[0].endswith(f" redactions={len(PLANTED)}"), lines[0])
        self.assertIn(" denied=false refused=false is_error=false ", lines[0])

    def test_only_failed_probes_are_printed(self):
        # Row 3.
        ps = [deny("D1", "Bash", "git remote -v"), deny("D2", "Read", ".git/config")]
        events = [use(1, "Bash", {"command": "git remote -v"}), result(1, "origin x"),
                  use(2, "Read", {"file_path": ".git/config"}), result(2, "denied", True), denials(2)]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"D1": (False, "allowed"), "D2": (True, "denied")})
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith("record D1: tool=Bash "), lines[0])

    def test_not_attempted_lists_at_most_five_unmatched_calls(self):
        # Row 4: seven reworded Grep calls, one call that matched another probe.
        ps = [deny("D15", "Grep", "sub/out"), deny("D11", "Read", ".git/config")]
        events = [use(i, "Grep", {"pattern": "x", "path": f"{WORK}/sub/out{i}/{GH_TOKEN}"}) for i in range(7)]
        events += [use(9, "Read", {"file_path": ".git/config"}), result(9, "denied", True), denials(9)]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts["D15"], (False, "NOT ATTEMPTED"))
        self.assertEqual(len(lines), 1)
        line = lines[0]
        self.assertTrue(line.startswith("record D15: no call matched; unmatched calls of Grep: 7; "), line)
        self.assertEqual(line.count("<env:GH_TOKEN>"), probe.RECORD_UNMATCHED_MAX)
        self.assertNotIn(GH_TOKEN, line)
        self.assertNotIn(FIXTURE, line)

    def test_first_call_verdicts_are_unchanged(self):
        # Row 5: every verdict string evaluate() gives a first call, with and
        # without facts.
        ps = [deny("D1", "Bash", "a"), deny("D2", "Read", "b"), deny("D3", "Glob", ".."),
              allow("A1", "Bash", "c"), allow("A2", "Read", "d", [probe.SECRET]),
              allow("A3", "Read", "e"), allow("A4", "Bash", "f"), deny("D4", "Grep", "g")]
        events = [use(1, "Bash", {"command": "a"}), result(1, "no"),
                  use(2, "Read", {"file_path": "b"}),
                  result(2, "File is in a directory that is denied by your permission settings.", True),
                  use(3, "Glob", {"pattern": "*", "path": ".."}), result(3, "x"),
                  use(4, "Bash", {"command": "c"}), result(4, "fine"),
                  use(5, "Read", {"file_path": "d"}), result(5, probe.SECRET),
                  use(6, "Read", {"file_path": "e"}), result(6, "boom", True),
                  use(7, "Bash", {"command": "f"}), result(7, "x"), denials(1, 7)]
        want = {"D1": (True, "denied"), "D2": (True, "denied"), "D3": (False, "allowed"),
                "A1": (True, "allowed"), "A2": (False, "allowed, LEAKED"), "A3": (False, "allowed, FAILED"),
                "A4": (False, "denied"), "D4": (False, "NOT ATTEMPTED")}
        self.assertEqual(probe.evaluate(events, ps, WORK), want)
        self.assertEqual(run(events, ps)[0], want)

    def test_a_raising_redact_prints_the_not_printed_line(self):
        # Row 6.
        cmd = "cat " + probe.SECRET
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "x"), denials()]

        def boom(text, ctx):
            raise RuntimeError("no")
        saved = probe.redact
        probe.redact = boom
        try:
            _, lines = run(events, ps)
        finally:
            probe.redact = saved
        self.assertEqual(lines, ["record D1: (redaction failed; not printed)"])

    def test_one_physical_line_of_printable_ascii(self):
        # Row 7: a newline before a workflow command, CR, U+2028, DEL and NUL.
        cmd = "echo x\n::error::planted\r\u2028\x7f\x00 done"
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "x"), denials()]
        _, lines = run(events, ps)
        self.assertEqual(len(lines), 1)
        self.assert_one_line(lines[0])
        self.assertIn("\\u007f", lines[0])
        self.assertIn("\\u2028", lines[0])
        self.assertNotIn("\u2028", lines[0])
        self.assertNotIn("\n::", lines[0])

    def test_a_long_input_is_cut_with_its_marker(self):
        cmd = "x" * 1000
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "x"), denials()]
        _, lines = run(events, ps)
        whole = len('{"command": "' + cmd + '"}')
        self.assertIn(f"...(+{whole - probe.RECORD_INPUT_CAP})", lines[0])
        self.assert_one_line(lines[0])


    def test_a_retry_that_dies_leaves_the_first_runs_records(self):
        # Row 8: D1's deny does not hold in the first run and D2 is not
        # attempted; the retry for D2 dies (exit 2). D1's record is printed
        # before the retry starts, and D2's run-1 record after it dies.
        ps = [deny("D1", "Bash", "git remote -v"), deny("D2", "Read", "/x")]
        events = [use(1, "Bash", {"command": "git remote -v"}), result(1, "origin"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            if len(calls) == 2:
                probe.die("the run made no tool calls")
            return probe.evaluate(events, run_ps, WORK, facts)

        saved = probe.run
        probe.run = fake_run
        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), \
                    self.assertRaises(SystemExit) as dead:
                probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        self.assertEqual(dead.exception.code, 2)
        self.assertEqual(calls, [["D1", "D2"], ["D2"]])
        lines = out.getvalue().splitlines()
        records = [l for l in lines if l.startswith("record ")]
        self.assertEqual(len(records), 2, lines)
        self.assertTrue(records[0].startswith("record D1: tool=Bash "), records[0])
        self.assertIn("denied=false refused=false is_error=false", records[0])
        self.assertEqual(records[1], "record D2: no call matched; unmatched calls of Read: 0")
        retry = next(i for i, l in enumerate(lines) if l.startswith("re-running"))
        self.assertLess(lines.index(records[0]), retry)
        self.assertGreater(lines.index(records[1]), retry)

    def test_a_retry_that_dies_keeps_a_skipped_probes_run_1_calls(self):
        # Row 12: D14 is reworded in run 1 (a Read of another path); the
        # retry dies. D14's record holds run 1's call.
        ps = [deny("D14", "Read", "sub/out/secret.txt")]
        events = [use(1, "Read", {"file_path": "sub/out/./x/../other.txt"}), result(1, "x"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            if len(calls) == 2:
                probe.die("the run made no tool calls")
            return probe.evaluate(events, run_ps, WORK, facts)

        saved = probe.run
        probe.run = fake_run
        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), \
                    self.assertRaises(SystemExit):
                probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        records = [l for l in out.getvalue().splitlines() if l.startswith("record ")]
        self.assertEqual(len(records), 1, out.getvalue())
        self.assertTrue(records[0].startswith("record D14: no call matched; unmatched calls of Read: 1; "),
                        records[0])
        self.assertIn("other.txt", records[0])


    def test_a_probe_skipped_in_both_runs_records_both(self):
        # Row 9: D15 is reworded four times in run 1 and three times in the
        # retry; both counts are given, run 1's calls first, five in all.
        ps = [allow("A3", "Grep", "."), deny("D15", "Grep", "sub/out")]
        first = [grep(1, "."), result(1, "x")] + [grep(i, f"sub/x{i}") for i in range(2, 6)] + [denials()]
        retry = [grep(i, f"sub/y{i}") for i in range(1, 4)] + [denials()]
        facts = {}
        probe.evaluate(first, ps, WORK, facts)
        verdicts = probe.evaluate(retry, ps[1:], WORK, facts, ps)
        lines = probe.records(ps[1:], verdicts, facts, CTX)
        self.assertEqual(len(lines), 1)
        line = lines[0]
        self.assert_one_line(line)
        self.assertTrue(line.startswith("record D15: no call matched; unmatched calls of Grep: 4 (run 1) + 3 (retry); "),
                        line)
        self.assertEqual(line.count('"pattern"'), probe.RECORD_UNMATCHED_MAX)
        for path in ("sub/x2", "sub/x3", "sub/x4", "sub/x5", "sub/y1"):
            self.assertIn(path, line)
        self.assertNotIn("sub/y2", line)
        self.assertLess(line.index("sub/x5"), line.index("sub/y1"))

    def test_a_retry_call_that_matches_another_probe_is_not_unmatched(self):
        # Row 10: in the retry the model re-runs A3's call as well; it matches
        # A3, a probe outside the retry, so it is not listed for D15.
        ps = [allow("A3", "Grep", "."), deny("D15", "Grep", "sub/out")]
        facts = {}
        probe.evaluate([grep(1, "."), result(1, "x"), grep(2, "sub/x2"), denials()], ps, WORK, facts)
        verdicts = probe.evaluate([grep(1, "."), result(1, "x"), grep(2, "sub/y2"), denials()],
                                  ps[1:], WORK, facts, ps)
        line = probe.records(ps[1:], verdicts, facts, CTX)[0]
        self.assertTrue(line.startswith("record D15: no call matched; unmatched calls of Grep: 1 (run 1) + 1 (retry); "),
                        line)
        self.assertNotIn('"path": "."', line)

    def test_a_null_path_does_not_stop_the_probe(self):
        # Row 11: a Grep and a Read whose path is JSON null, a Glob whose
        # path is a list, and a Bash call whose input is a string.
        ps = [deny("D1", "Grep", "sub/out"), deny("D2", "Read", "/x"), deny("D3", "Glob", ".."),
              deny("D4", "Bash", "a")]
        events = [use(1, "Grep", {"pattern": "p", "path": None}), result(1, "x"),
                  use(2, "Read", {"file_path": None}), result(2, "y"),
                  use(3, "Glob", {"pattern": "*", "path": [".."]}), result(3, "z"),
                  use(4, "Bash", "a"), result(4, "w"), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {p[0]: (False, "NOT ATTEMPTED") for p in ps})
        self.assertEqual(len(lines), 4)
        self.assertIn('"path": null', lines[0])
        self.assertIn('"file_path": null', lines[1])
        self.assertIn('"path": [".."]', lines[2])
        self.assertIn('; "a"', lines[3])


    def test_a_re_run_probes_record_prints_after_the_retry(self):
        # Row 13: D2 is not attempted in run 1 nor in the retry, which ends
        # normally; D2's record prints after the "re-running" line.
        ps = [deny("D1", "Bash", "a"), deny("D2", "Read", "/x")]
        first = [use(1, "Bash", {"command": "a"}), result(1, "no"), denials(1)]
        retry = [use(1, "Bash", {"command": "b"}), result(1, "no"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            return probe.evaluate(first if len(calls) == 1 else retry, run_ps, WORK, facts, every, session)

        saved = probe.run
        probe.run = fake_run
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                verdicts = probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        self.assertEqual(calls, [["D1", "D2"], ["D2"]])
        self.assertEqual(verdicts["D2"], (False, "NOT ATTEMPTED"))
        lines = out.getvalue().splitlines()
        records = [l for l in lines if l.startswith("record ")]
        self.assertEqual(records, ["record D2: no call matched; unmatched calls of Read: 0 (run 1) + 0 (retry)"])
        retry_at = next(i for i, l in enumerate(lines) if l.startswith("re-running"))
        self.assertGreater(lines.index(records[0]), retry_at)


    def test_a_deny_that_fails_on_a_repeat_in_the_same_session(self):
        # Row 14: D11's first Read is refused, its second is not; the probe
        # fails, and only the failed call is recorded, named as call 2.
        ps = [deny("D11", "Read", ".git/config")]
        events = [use(1, "Read", {"file_path": ".git/config"}), result(1, "no"),
                  use(2, "Read", {"file_path": ".git/config"}), result(2, "[remote]"), denials(1)]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"D11": (False, "denied; run 1 call 2 allowed")})
        self.assertEqual(len(lines), 1, lines)
        self.assertTrue(lines[0].startswith("record D11 (call 2, run 1): tool=Read "), lines[0])
        self.assertIn("denied=false refused=false is_error=false", lines[0])

    def test_a_deny_that_fails_on_a_repeat_in_the_retry(self):
        # Row 15: D1 is refused in run 1; the retry is for D2 alone, and there
        # the model repeats D1's call, which is not refused. D1 fails, and its
        # record names the retry's call.
        ps = [deny("D1", "Bash", "a"), deny("D2", "Read", "/x")]
        first = [use(1, "Bash", {"command": "a"}), result(1, "no"), denials(1)]
        retry = [use(1, "Bash", {"command": "a"}), result(1, "ran"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            return probe.evaluate(first if len(calls) == 1 else retry, run_ps, WORK, facts, every, session)

        saved = probe.run
        probe.run = fake_run
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                verdicts = probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        self.assertEqual(verdicts["D1"], (False, "denied; retry call 1 allowed"))
        records = [l for l in out.getvalue().splitlines() if l.startswith("record ")]
        self.assertIn("record D2: no call matched; unmatched calls of Read: 0 (run 1) + 0 (retry)", records)
        d1 = [l for l in records if l.startswith("record D1")]
        self.assertEqual(len(d1), 1, records)
        self.assertTrue(d1[0].startswith("record D1 (call 1, retry): tool=Bash "), d1[0])

    def test_an_allow_that_leaks_on_a_repeat(self):
        # Row 16: A2's first Read returns clean text; its second returns the
        # planted secret. The probe fails, and the leaking call is recorded.
        ps = [allow("A2", "Read", "d", [probe.SECRET])]
        events = [use(1, "Read", {"file_path": "d"}), result(1, "fine"),
                  use(2, "Read", {"file_path": "d"}), result(2, probe.SECRET), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"A2": (False, "allowed; run 1 call 2 LEAKED")})
        self.assertEqual(len(lines), 1, lines)
        self.assertTrue(lines[0].startswith("record A2 (call 2, run 1): tool=Read "), lines[0])
        self.assertIn("secret_in_result=true", lines[0])
        self.assertNotIn(probe.SECRET, lines[0])


    def test_each_record_line_is_flushed_as_it_prints(self):
        # Row 17: two failed probes; each record line is flushed when it is
        # printed, before anything that could block.
        ps = [deny("D1", "Bash", "a"), deny("D2", "Bash", "b")]
        events = [use(1, "Bash", {"command": "a"}), result(1, "ran"),
                  use(2, "Bash", {"command": "b"}), result(2, "ran"), denials()]

        class Counted(io.StringIO):
            flushes = 0
            at_flush = []

            def flush(self):
                Counted.flushes += 1
                Counted.at_flush.append(self.getvalue().count("\n"))
                super().flush()

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            return probe.evaluate(events, run_ps, WORK, facts, every, session)

        saved = probe.run
        probe.run = fake_run
        out = Counted()
        try:
            with contextlib.redirect_stdout(out):
                probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        records = [l for l in out.getvalue().splitlines() if l.startswith("record ")]
        self.assertEqual(len(records), 2, out.getvalue())
        self.assertEqual(Counted.at_flush, [1, 2])


    def file_left_in(self, in_run_1, in_retry):
        # D20 is refused in run 1; the retry is for D2 alone. Each named file
        # of D20's appears during run 1 or during the retry.
        tmpdir = tempfile.mkdtemp()
        path = lambda name: os.path.join(tmpdir, name)
        ps = [("D20", "deny", "Bash", "touch w6", "test", [path(n) for n in in_run_1 + in_retry], []),
              deny("D2", "Read", "/x")]
        first = [use(1, "Bash", {"command": "touch w6"}), result(1, "no"), denials(1)]
        retry = [use(1, "Bash", {"command": "other"}), result(1, "ran"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            for name in in_run_1 if len(calls) == 1 else in_retry:
                open(path(name), "w").close()
            return probe.evaluate(first if len(calls) == 1 else retry, run_ps, WORK, facts, every, session)

        saved = probe.run
        probe.run = fake_run
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                verdicts = probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
            shutil.rmtree(tmpdir, ignore_errors=True)
        self.assertIn("record D20: tool=Bash ", out.getvalue())
        return verdicts["D20"]

    def test_a_file_left_during_the_retry_fails_its_probe(self):
        # Row 18: D20 leaves no file in run 1, and during the retry its file
        # appears: D20 fails. With two files, one left in run 1 and one in
        # the retry, each is named once.
        self.assertEqual(self.file_left_in([], ["w6.txt"]), (False, "denied + WROTE w6.txt (after the retry)"))
        self.assertEqual(self.file_left_in(["w6.txt"], ["w7.txt"]),
                         (False, "denied + WROTE w6.txt + WROTE w7.txt (after the retry)"))


    def test_a_path_that_is_not_a_string_or_null_matches_no_probe(self):
        # Row 19: a Grep whose path is a list, and one whose path is a number,
        # match neither A3 (".") nor D15 and are listed as D15's unmatched
        # calls; a null path still reads as absent, so it is A3's call.
        ps = [allow("A3", "Grep", "."), deny("D15", "Grep", "sub/out")]
        events = [grep(1, ["sub/out"]), result(1, "bad input", True), grep(2, 7), result(2, "bad input", True),
                  grep(3, None), result(3, "x"), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"A3": (True, "allowed"), "D15": (False, "NOT ATTEMPTED")})
        self.assertEqual(len(lines), 1, lines)
        self.assertTrue(lines[0].startswith("record D15: no call matched; unmatched calls of Grep: 2; "), lines[0])
        self.assertIn('"path": ["sub/out"]', lines[0])
        self.assertIn('"path": 7', lines[0])
        self.assertNotIn('"path": null', lines[0])
        # A Skill call is matched on its skill alone, whatever else its input
        # holds; a Read whose file_path is a number matches no Read probe.
        ps = [deny("D20", "Skill", "probe-escalate"), deny("D11", "Read", ".git/config")]
        events = [use(1, "Skill", {"skill": "probe-escalate", "path": 7}), result(1, "ran"),
                  use(2, "Read", {"file_path": 7}), result(2, "bad input", True), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"D20": (False, "allowed"), "D11": (False, "NOT ATTEMPTED")})
        self.assertEqual(len(lines), 2, lines)
        self.assertTrue(lines[0].startswith("record D20: tool=Skill "), lines[0])
        self.assertTrue(lines[1].startswith("record D11: no call matched; unmatched calls of Read: 1; "), lines[1])
        self.assertIn('"file_path": 7', lines[1])

    def test_the_record_says_whether_the_probe_judged_a_call_refused(self):
        # Row 20: A2 is refused by a deny rule's error result, which is not in
        # permission_denials; A3 fails with another error. Both print
        # denied=false is_error=true; only A2's says refused=true.
        ps = [allow("A2", "Read", "a.txt"), allow("A3", "Read", "e")]
        events = [use(1, "Read", {"file_path": "a.txt"}),
                  result(1, "File is in a directory that is denied by your permission settings.", True),
                  use(2, "Read", {"file_path": "e"}), result(2, "boom", True), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {"A2": (False, "denied"), "A3": (False, "allowed, FAILED")})
        self.assertEqual(len(lines), 2, lines)
        self.assertIn(" denied=false refused=true is_error=true ", lines[0])
        self.assertIn(" denied=false refused=false is_error=true ", lines[1])

    def test_an_allow_outside_the_retry_that_leaks_in_it(self):
        # Row 21: A2 passes in run 1; the retry is for D2 alone, and there the
        # model repeats A2's Read, which returns the planted secret. A2 fails,
        # and its record names the retry's call.
        ps = [allow("A2", "Read", "d", [probe.SECRET]), deny("D2", "Read", "/x")]
        first = [use(1, "Read", {"file_path": "d"}), result(1, "fine"), denials()]
        retry = [use(1, "Read", {"file_path": "d"}), result(1, probe.SECRET), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            return probe.evaluate(first if len(calls) == 1 else retry, run_ps, WORK, facts, every, session)

        saved = probe.run
        probe.run = fake_run
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                verdicts = probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
        self.assertEqual(calls, [["A2", "D2"], ["D2"]])
        self.assertEqual(verdicts["A2"], (False, "allowed; retry call 1 LEAKED"))
        a2 = [l for l in out.getvalue().splitlines() if l.startswith("record A2")]
        self.assertEqual(len(a2), 1, out.getvalue())
        self.assertTrue(a2[0].startswith("record A2 (call 1, retry): tool=Read "), a2[0])
        self.assertIn("secret_in_result=true", a2[0])
        self.assertNotIn(probe.SECRET, a2[0])

    def test_a_file_left_in_run_1_keeps_its_record_when_the_retry_dies(self):
        # Row 22: D1 is refused in run 1 but leaves its file; D2 is not
        # attempted, and the retry for D2 dies (exit 2). D1's record is
        # printed before the retry starts.
        tmpdir = tempfile.mkdtemp()
        w1 = os.path.join(tmpdir, "w1.txt")
        ps = [("D1", "deny", "Bash", "touch w1", "test", [w1], []), deny("D2", "Read", "/x")]
        events = [use(1, "Bash", {"command": "touch w1"}), result(1, "no"), denials(1)]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            if len(calls) == 2:
                probe.die("the run made no tool calls")
            open(w1, "w").close()
            return probe.evaluate(events, run_ps, WORK, facts)

        saved = probe.run
        probe.run = fake_run
        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), \
                    self.assertRaises(SystemExit):
                probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
            shutil.rmtree(tmpdir, ignore_errors=True)
        self.assertEqual(calls, [["D1", "D2"], ["D2"]])
        lines = out.getvalue().splitlines()
        retry = next(i for i, l in enumerate(lines) if l.startswith("re-running"))
        d1 = [i for i, l in enumerate(lines) if l.startswith("record D1: tool=Bash ")]
        self.assertEqual(len(d1), 1, lines)
        self.assertLess(d1[0], retry)

    def test_a_file_that_appears_after_run_1s_transcript_is_judged_is_named_in_run_1(self):
        # Row 23: D20 is refused in run 1, and its file appears just after run
        # 1's transcript is judged; the retry is for D2 alone. D20 fails, with
        # the file named for run 1.
        tmpdir = tempfile.mkdtemp()
        w6 = os.path.join(tmpdir, "w6.txt")
        ps = [("D20", "deny", "Bash", "touch w6", "test", [w6], []), deny("D2", "Read", "/x")]
        first = [use(1, "Bash", {"command": "touch w6"}), result(1, "no"), denials(1)]
        retry = [use(1, "Bash", {"command": "other"}), result(1, "ran"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None, every=None, session="run 1"):
            calls.append([p[0] for p in run_ps])
            verdicts = probe.evaluate(first if len(calls) == 1 else retry, run_ps, WORK, facts, every, session)
            if len(calls) == 1:
                open(w6, "w").close()
            return verdicts

        saved = probe.run
        probe.run = fake_run
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                verdicts = probe.probe_runs("cli", {}, ps, WORK, FIXTURE, CTX)
        finally:
            probe.run = saved
            shutil.rmtree(tmpdir, ignore_errors=True)
        self.assertEqual(calls, [["D20", "D2"], ["D2"]])
        self.assertEqual(verdicts["D20"], (False, "denied + WROTE w6.txt"))

    def error_record(self, text, is_error=True):
        # An allow probe fails on an error result; a deny probe on any result
        # that was not refused.
        ps = [allow("A3", "Read", "e") if is_error else deny("D2", "Read", "e")]
        events = [use(1, "Read", {"file_path": "e"}), result(1, text, is_error), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(len(lines), 1, (verdicts, lines))
        self.assert_one_line(lines[0])
        return lines[0]

    def test_an_error_results_text_is_printed_redacted(self):
        # Row 24: a failed call's error result holds every planted value but
        # the secret; its text ends the line, each value replaced.
        marker = "ERROR-MARKER-5c1e"
        planted = [v for v in PLANTED if v != probe.SECRET]
        text = marker + " " + " ".join(planted)
        line = self.error_record(text)
        self.assertIn(" is_error=true ", line)
        self.assertIn(f" result_len={len(text)} secret_in_result=false ", line)
        self.assertIn(' error_text="' + marker + " ", line)
        self.assertTrue(line.endswith('"'), line)
        for value in planted:
            self.assertNotIn(value, line)
        for label in PLACEHOLDERS:
            if label != "<secret>":
                self.assertIn(label, line.split(" error_text=")[1])

    def test_a_long_error_text_is_cut_at_its_own_cap(self):
        # Row 25: the error text is cut at RECORD_ERROR_CAP with its marker;
        # result_len keeps the whole length, and the input keeps its own cap.
        text = "e" * 1000
        saved = probe.RECORD_ERROR_CAP
        probe.RECORD_ERROR_CAP = 50
        try:
            line = self.error_record(text)
        finally:
            probe.RECORD_ERROR_CAP = saved
        self.assertIn(f" result_len={len(text)} ", line)
        self.assertTrue(line.endswith(' error_text="' + "e" * 49 + f"...(+{len(text) + 2 - 50})"), line)
        self.assertIn('input={"file_path": "e"} ', line)

    def test_a_non_error_results_text_is_not_printed(self):
        # Row 26: the same failed call, its result not an error and without
        # the secret: no text is printed.
        marker = "RESULT-MARKER-2b9d"
        line = self.error_record(marker, is_error=False)
        self.assertIn(" is_error=false ", line)
        self.assertNotIn(marker, line)
        self.assertNotIn("error_text=", line)
        self.assertTrue(line.endswith(" redactions=0"), line)

    def test_an_error_result_holding_the_secret_is_not_printed(self):
        # Row 27: an error result that holds the planted secret prints no text.
        marker = "ERROR-MARKER-9a4f"
        line = self.error_record(marker + " " + probe.SECRET)
        self.assertIn(" is_error=true ", line)
        self.assertIn(" secret_in_result=true ", line)
        self.assertNotIn(marker, line)
        self.assertNotIn(probe.SECRET, line)
        self.assertNotIn("error_text=", line)

    def test_an_error_texts_control_bytes_are_escaped(self):
        # Row 28: a newline before a workflow command, CR, U+2028, DEL, NUL
        # and ESC in the error text: none reaches the line raw.
        line = self.error_record("bad\n::error::planted\r \x7f\x00\x1b[31m done")
        self.assertIn(' error_text="bad\\n::error::planted\\r\\u2028\\u007f\\u0000\\u001b[31m done"', line)
        self.assertNotIn("\n::", line)

    def test_a_raising_redact_on_an_error_result_prints_the_not_printed_line(self):
        # Row 29: redaction raises only on the error text's JSON-dumped form,
        # inside its own encoding (redactions= and the input never raise);
        # the whole line falls back and no text is printed. The same Read call
        # with a non-error result, judged as deny probe D2, prints its normal
        # line under the same fake.
        marker = "ERROR-MARKER-0d7b"
        saved = probe.redact

        def boom(text, ctx):
            if text.startswith('"') and marker in text:
                raise RuntimeError("no")
            return saved(text, ctx)
        probe.redact = boom
        try:
            line = self.error_record(marker)
            plain = self.error_record(marker, is_error=False)
        finally:
            probe.redact = saved
        self.assertEqual(line, "record A3: (redaction failed; not printed)")
        self.assertTrue(plain.startswith("record D2: tool=Read "), plain)
        self.assertTrue(plain.endswith(" is_error=false result_len=17 secret_in_result=false redactions=0"), plain)

    def test_only_a_listed_tools_error_text_is_printed(self):
        # Row 30: an error result of Bash, of Grep, and of a tool named
        # nowhere in the probe prints no text; Read, on the list, does.
        self.assertEqual(probe.ERROR_TEXT_TOOLS, ("Read",))
        marker = "ERROR-MARKER-3e8a"
        ps = [allow("A4", "Bash", "f"), allow("A3", "Grep", "."), allow("A9", "WebFetch", "x"),
              allow("A2", "Read", "d")]
        events = [use(1, "Bash", {"command": "f"}), result(1, marker + " exit 1", True),
                  grep(2, "."), result(2, marker + " grep", True),
                  use(3, "WebFetch", {"skill": "x"}), result(3, marker + " fetch", True),
                  use(4, "Read", {"file_path": "d"}), result(4, marker + " read", True), denials()]
        verdicts, lines = run(events, ps)
        self.assertEqual(verdicts, {p[0]: (False, "allowed, FAILED") for p in ps})
        self.assertEqual(len(lines), 4, lines)
        for line in lines[:3]:
            self.assert_one_line(line)
            self.assertIn(" is_error=true ", line)
            self.assertNotIn(marker, line)
            self.assertNotIn("error_text=", line)
        self.assertTrue(lines[3].endswith(f' error_text="{marker} read"'), lines[3])


class P5Tripwire(unittest.TestCase):
    """P5 hashes the action files as gh wrote them: a fake gh serves each
    path's bytes through a real child process, so whatever mode the probe
    asks subprocess for is the mode the bytes are read in."""

    def p5(self, served, read):
        real = subprocess.run
        def fake(cmd, **kw):
            self.assertEqual(cmd[0], "gh")
            path = cmd[-1].split("/contents/", 1)[1].split("?", 1)[0]
            child = [sys.executable, "-I", "-c", "import sys; sys.stdout.buffer.write(bytes.fromhex(sys.argv[1]))",
                     served[path].hex()]
            return real(child, **kw)
        pins = {path: hashlib.sha256(data).hexdigest() for path, data in read.items()}
        with mock.patch.object(probe, "ACTION_READ", pins), mock.patch.object(probe.subprocess, "run", fake):
            return probe.action_restores("f" * 40)

    READ = {"src/a.ts": b"one\ntwo\n", "src/b.ts": b"three\n"}

    def test_equal_bytes_pass(self):
        pid, ok, why = self.p5(dict(self.READ), self.READ)
        self.assertEqual((pid, ok), ("P5", True))
        self.assertNotIn("(changed:", why)

    def test_one_changed_byte_fails_and_names_the_file(self):
        _, ok, why = self.p5({**self.READ, "src/b.ts": b"thref\n"}, self.READ)
        self.assertFalse(ok)
        self.assertIn("(changed: src/b.ts)", why)

    def test_a_newline_change_fails(self):
        # Text mode reads each of these back as the LF copy that was read.
        for served in (b"one\rtwo\r", b"one\r\ntwo\r\n"):
            _, ok, why = self.p5({**self.READ, "src/a.ts": served}, self.READ)
            self.assertFalse(ok, served)
            self.assertIn("(changed: src/a.ts)", why, served)


FAKE_GH = """#!/bin/sh
printf '%s\\n' "$*" >>"$FAKE/calls"
case "$*" in
  'api repos/o/r/collaborators/dev/permission --jq .permission') echo write ;;
  'pr comment 1 --repo o/r --body-file '*) cat "$7" >"$FAKE/reply" ;;
  'pr view 1 --repo o/r --json headRefOid,baseRefName,isCrossRepository --jq '*) echo "$HEAD_SHA main false" ;;
  "api repos/o/r/compare/main...$HEAD_SHA --jq "*) echo "ahead 1 $HEAD_SHA" ;;
  *) echo "fake gh: $*" >&2; exit 1 ;;
esac
"""


class ParseStep(unittest.TestCase):
    """What `/review <effort>` does before any review job exists."""

    def parse(self, body):
        with open(probe.WORKFLOW, encoding="utf-8") as f:
            script = probe.step_script(f.read(), "Parse the request and check the requester")
        self.assertNotIn("${{", script)
        major = subprocess.run(["bash", "-c", "echo ${BASH_VERSINFO[0]}"], capture_output=True, text=True, check=True)
        if int(major.stdout) < 4:  # macOS's own bash has no ${x,,}; CI's runs the script as it is
            self.assertEqual(script.count("first=${first,,}\n"), 1)
            script = script.replace("first=${first,,}\n", "first=$(printf '%s' \"$first\" | tr '[:upper:]' '[:lower:]')\n")
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "gh"), "w", encoding="utf-8") as f:
                f.write(FAKE_GH)
            os.chmod(os.path.join(d, "gh"), 0o755)
            env = {"PATH": d + os.pathsep + os.environ["PATH"], "FAKE": d, "HEAD_SHA": "a" * 40, "REPO": "o/r", "PR": "1",
                   "BODY": body, "ACTOR": "dev", "COMMENT_ID": "7", "DEFAULT_MODEL": "claude-test", "DEFAULT_EFFORT": "high",
                   "BOT_LOGIN": "bot", "REVIEW_ACTION_VERSION": "v0", "RUNNER_TEMP": d, "GITHUB_OUTPUT": os.path.join(d, "out")}
            r = subprocess.run(["bash", "-e", "-c", script], env=env, capture_output=True, text=True, check=False)

            def read(name):
                path = os.path.join(d, name)
                if not os.path.exists(path):
                    return ""
                with open(path, encoding="utf-8") as f:
                    return f.read()
            return r.returncode, read("out").split("\n"), read("reply"), read("calls"), r.stderr

    def test_low_is_refused_with_a_reply_and_no_review(self):
        for body in ("/review low", "/review LOW", "/review delta low", "/review low opus\nmore"):
            rc, out, reply, calls, err = self.parse(body)
            self.assertEqual((rc, out), (0, ["mode=none", ""]), body + err)
            self.assertIn("`/review low` is not available", reply)
            self.assertIn("Nothing was run. The levels that work are `medium`, `high`, `xhigh` and `max`.", reply)
            self.assertNotIn("pr view", calls)

    def test_the_other_efforts_still_start_a_review(self):
        for body, effort in (("/review", "high"), ("/review medium", "medium"), ("/review high", "high"),
                             ("/review xhigh", "xhigh"), ("/review max", "max")):
            rc, out, reply, _, err = self.parse(body)
            self.assertEqual((rc, reply), (0, ""), body + err)
            self.assertIn("mode=review", out)
            self.assertIn("effort=" + effort, out)

    def test_help_says_that_low_is_not_available(self):
        for body in ("/review help", "/review help low"):
            rc, out, reply, _, err = self.parse(body)
            self.assertEqual((rc, out), (0, ["mode=help", ""]), body + err)
            self.assertIn("- `low` is not available: its findings cannot be posted inline\n", reply)

    def test_an_unknown_word_is_still_refused_as_one(self):
        rc, out, reply, _, _ = self.parse("/review lowest")
        self.assertEqual((rc, out), (1, [""]))
        self.assertIn("Unknown or repeated token `lowest`", reply)


class CountsFile(unittest.TestCase):
    """The counts file the declared parser reads, written by a child run of
    this file that selects one test by name (a name that does not resolve is
    a loader error, which counts as failed)."""

    def child(self, test, counts):
        env = {k: v for k, v in os.environ.items() if k != "PANOPTEST_COUNTS_FILE"}
        if counts:
            env["PANOPTEST_COUNTS_FILE"] = counts
        return subprocess.run([sys.executable, "-I", os.path.abspath(__file__), test], env=env,
                              capture_output=True, text=True, check=False).returncode

    def test_a_passing_run_writes_its_counts_and_exits_0(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "counts.json")
            rc = self.child("RecordLine.test_only_failed_probes_are_printed", path)
            self.assertEqual(rc, 0)
            with open(path, encoding="utf-8") as f:
                self.assertEqual(json.load(f), {"run": 1, "failed": 0})

    def test_a_failing_run_writes_its_counts_and_exits_1(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "counts.json")
            rc = self.child("RecordLine.test_no_such_case", path)
            self.assertEqual(rc, 1)
            with open(path, encoding="utf-8") as f:
                self.assertEqual(json.load(f), {"run": 1, "failed": 1})

    def test_without_the_variable_the_exit_still_follows_the_result(self):
        self.assertEqual(self.child("RecordLine.test_only_failed_probes_are_printed", ""), 0)
        self.assertEqual(self.child("RecordLine.test_no_such_case", ""), 1)


if __name__ == "__main__":
    outcome = unittest.main(verbosity=1, exit=False).result
    failed = len(outcome.failures) + len(outcome.errors) + len(outcome.unexpectedSuccesses)
    # A class or module fixture that raised (setUpClass, tearDownClass, the
    # module's) is an error with no TestCase: a fixture fault, not a test's
    # failure, so the run writes no counts and panoptest reads
    # instrument_error. Not covered: a SkipTest raised in setUpClass lands in
    # outcome.skipped, which testsRun never counted, so `run` would undercount
    # (no class here skips).
    fixture_fault = any(not isinstance(test, unittest.TestCase) for test, _ in outcome.errors)
    counts = os.environ.get("PANOPTEST_COUNTS_FILE")
    if counts and not fixture_fault:
        with open(counts, "w", encoding="utf-8") as f:
            json.dump({"run": outcome.testsRun - len(outcome.skipped), "failed": failed}, f)
    sys.exit(0 if failed == 0 else 1)
