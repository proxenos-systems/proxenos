#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Table tests for the record line tools/review/probe-permissions.py prints for
# each failed probe. Run: python3 -I tools/review/test_probe_record.py (stdlib
# only; no CLI, no network). Fake transcripts go through the probe's own
# evaluate(); the fake environment is passed in the redaction context, never
# through this process's environment, and no token-shaped literal is written
# here (each is built from parts at run time).
import contextlib
import importlib.util
import io
import os
import unittest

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

    def test_the_result_text_is_never_printed(self):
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
        self.assertIn(" denied=false is_error=false ", lines[0])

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

    def test_verdicts_are_unchanged(self):
        # Row 5: every verdict string evaluate() gives, with and without facts.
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
        cmd = "echo x\n::error::planted\r \x7f\x00 done"
        ps = [deny("D1", "Bash", cmd)]
        events = [use(1, "Bash", {"command": cmd}), result(1, "x"), denials()]
        _, lines = run(events, ps)
        self.assertEqual(len(lines), 1)
        self.assert_one_line(lines[0])
        self.assertIn("\\u007f", lines[0])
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
        # before the retry starts, and no record for D2 is.
        ps = [deny("D1", "Bash", "git remote -v"), deny("D2", "Read", "/x")]
        events = [use(1, "Bash", {"command": "git remote -v"}), result(1, "origin"), denials()]
        calls = []

        def fake_run(binary, f, run_ps, work, transcript, facts=None):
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
        self.assertEqual(len(records), 1, lines)
        self.assertTrue(records[0].startswith("record D1: tool=Bash "), records[0])
        self.assertIn("denied=false is_error=false", records[0])
        retry = next(i for i, l in enumerate(lines) if l.startswith("re-running"))
        self.assertLess(lines.index(records[0]), retry)


if __name__ == "__main__":
    unittest.main(verbosity=1)
