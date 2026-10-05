#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Compare the hook's paths with files changed by the installed Codex parser."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
import pre_tool_use as adapter


class PatchParserContract(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        binary = os.environ.get("PROXENOS_CODEX_BINARY") or shutil.which("codex")
        if not binary:
            raise unittest.SkipTest("Codex unavailable: installed-parser acceptance check NOT RUN")
        binary = Path(binary).resolve(strict=True)
        # npm can expose a JavaScript launcher. Only alias a native executable:
        # its argv[0] dispatches directly to apply_patch, without a model session.
        with binary.open("rb") as source:
            magic = source.read(4)
        if magic not in (b"\x7fELF", b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe",
                         b"\xfe\xed\xfa\xcf", b"\xfe\xed\xfa\xce", b"\xca\xfe\xba\xbe",
                         b"\xca\xfe\xba\xbf", b"\xbe\xba\xfe\xca", b"\xbf\xba\xfe\xca"):
            raise unittest.SkipTest("Codex is a launcher, not a native binary: set "
                                    "PROXENOS_CODEX_BINARY; installed-parser check NOT RUN")
        version = subprocess.run([str(binary), "--version"], stdin=subprocess.DEVNULL,
                                 capture_output=True, text=True, check=True, timeout=10)
        print("Installed parser: " + version.stdout.strip(), flush=True)
        cls.temp = tempfile.TemporaryDirectory(prefix="codex-patch-contract-")
        cls.addClassCleanup(cls.temp.cleanup)
        cls.base = Path(cls.temp.name).resolve()
        cls.tool = cls.base / "apply_patch"
        cls.tool.symlink_to(binary)

    def test_changed_paths_match_the_installed_parser(self):
        delete = "*** Begin Patch\n*** Delete File: keep.sh\n*** End Patch"
        cases = [
            ("canonical", delete, {}),
            ("padded markers", "*** Begin Patch \n*** Delete File: keep.sh\n  *** End Patch", {}),
            ("indented after add", "*** Begin Patch\n*** Add File: added.md\n+x\n"
             "  *** Delete File: keep.sh\n*** End Patch", {}),
            ("trailing delete path", delete.replace("keep.sh", "keep.sh "), {}),
            ("trailing update path", "*** Begin Patch\n*** Update File: note.md \n"
             "@@\n-old\n+new\n*** End Patch", {}),
            ("delete after update", "*** Begin Patch\n*** Update File: note.md\n"
             "@@\n-old\n+new\n*** Delete File: keep.sh \n*** End Patch", {}),
            ("trailing rename target", "*** Begin Patch\n*** Update File: old.sh\n"
             "*** Move to: moved.sh \n@@\n-old\n+new\n*** End Patch", {}),
            ("context resembling header", "*** Begin Patch\n*** Update File: note.md\n"
             "@@\n *** Delete File: keep.sh\n-old\n+new\n*** End Patch",
             {"note.md": "*** Delete File: keep.sh\nold\n"}),
            ("CRLF", delete.replace("\n", "\r\n"), {}),
            ("embedded tab path", delete.replace("keep.sh", "ke\tep.sh"),
             {"ke\tep.sh": "literal spelling\n"}),
            ("leading tab path", delete.replace("keep.sh", "\tkeep.sh"),
             {"\tkeep.sh": "literal spelling\n"}),
        ]
        for opener in ("<<EOF", "<<'EOF'", '<<"EOF"'):
            cases.append(("heredoc " + opener, opener + "\n" + delete + "\nEOF", {}))
        for separator in ("\f", "\r", "\u2028"):
            cases.append(("content " + repr(separator), "*** Begin Patch\n*** Add File: added.md\n"
                          "+x" + separator + "*** Delete File: keep.sh\n*** End Patch", {}))
            name = "run" + separator + "script.sh"
            # Keep both spellings: compare the actual target, not the tool's
            # success text. Codex removes CR from the path, but preserves FF/U+2028.
            cases.append(("path " + repr(separator), "*** Begin Patch\n*** Delete File: "
                          + name + "\n*** End Patch",
                          {name: "literal spelling\n", "runscript.sh": "plain spelling\n"}))
        for label, patch, overrides in cases:
            with self.subTest(case=label), tempfile.TemporaryDirectory(dir=self.base) as temp:
                cwd = Path(temp)
                initial = {"keep.sh": "#!/bin/sh\necho keep\n", "old.sh": "old\n",
                           "note.md": "old\n"}
                initial.update(overrides)
                for name, content in initial.items():
                    (cwd / name).write_bytes(content.encode())
                before = {p.name: p.read_bytes() for p in cwd.iterdir()}
                result = subprocess.run([str(self.tool), patch], cwd=cwd,
                                        stdin=subprocess.DEVNULL, capture_output=True,
                                        text=True, timeout=10)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                after = {p.name: p.read_bytes() for p in cwd.iterdir()}
                changed = {p for p in before.keys() | after.keys()
                           if before.get(p) != after.get(p)}
                self.assertTrue(changed, "fixture must actually change files")
                self.assertEqual(set(adapter.patch_paths(patch)), changed)
        print("Compared {} patch cases with the installed tool.".format(len(cases)), flush=True)


if __name__ == "__main__":
    unittest.main(verbosity=2)
