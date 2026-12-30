"""Exercise the search protocol without compiling or timing native code."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("slider_search", Path(__file__).with_name("search.py"))
search = importlib.util.module_from_spec(spec)
spec.loader.exec_module(search)


class SearchTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.original = search.MARK + "\n#[cfg(test)]\nmod tests {}\n"
        file = self.root / search.SOURCE
        file.parent.mkdir(parents=True)
        file.write_text(self.original)
        (self.root / "Cargo.toml").write_text("members = []\n")
        (self.root / "Cargo.lock").touch()
        self.wins = 9
        self.holdouts = 0

    def fake_probe(self, command, **kwargs):
        name, mode = command[0].stem, command[1]
        if mode == "check":
            return "bad" if name in ("negative", "agent1") else "good"
        if name == "original":
            return "10"
        if mode == "holdout":
            self.holdouts += 1
            return "9" if self.holdouts <= self.wins else "11"
        return "8" if name == "agent2" else "9"

    def trial(self, training=False, count=3, unchanged=None, target="sliders"):
        paths = []
        for i in range(count):
            path = self.root / f"round{i}.rs"
            path.write_text(self.original if i == unchanged else f"// idea {i}\n" + self.original)
            paths.append(path)
        with patch.object(search, "ROOT", self.root), patch.object(search.subprocess, "run"), \
                patch.object(search.shutil, "copy2"), \
                patch.object(search.subprocess, "check_output", self.fake_probe):
            search.run(paths, training, target)
        work, = (self.root / ".verify-state").iterdir()
        self.assertEqual((self.root / search.SOURCE).read_text(), self.original)
        self.output = work / "candidate.patch"
        return json.loads((work / "results.json").read_text())

    def test_training_no_holdout_or_patch(self):
        report = self.trial(True)
        self.assertEqual(self.holdouts, 0)
        self.assertIsNone(report["winner"])
        self.assertFalse(self.output.exists())
        self.assertNotIn("train", report["candidates"]["agent1"])

    def test_selection_uses_fastest_valid_source(self):
        self.assertEqual(self.trial()["winner"], "agent2")
        self.assertIn("+// idea 1", self.output.read_text())
        self.assertEqual(self.holdouts, 12)

    def test_reject_noisy_winner(self):
        self.wins = 8
        self.assertIsNone(self.trial()["winner"])
        self.assertFalse(self.output.exists())

    def test_changed_tests_rejected(self):
        path = self.root / "wrong.rs"
        path.write_text(self.original.replace("tests", "other"))
        with self.assertRaises(ValueError):
            search.proposal(path, self.original)

    def test_builtin_search(self):
        self.assertEqual(len(self.trial(count=0)["candidates"]), 6)

    def test_decoder_patch_targets_decoder_only(self):
        decoder = search.SOURCE.with_name("legacy.rs")
        (self.root / decoder).write_text(self.original)
        loader = search.SOURCE.with_name("beatmap.rs")
        clean = "let mut map = build(legacy, mods);"
        (self.root / loader).write_text(clean)
        report = self.trial(target="decode")
        self.assertEqual(report["source"], decoder.as_posix())
        self.assertIn("+++ b/crates/osu-core/src/legacy.rs", self.output.read_text())
        self.assertEqual((self.output.parent / loader).read_text(), clean)
        self.assertEqual((self.root / decoder).read_text(), self.original)

    def test_profile_discards_warmup_and_outlier(self):
        lines = ["99999999 0 0 0"] * 2 + ["1 2000000 3 4"] * 59
        report = search.profile_report("\n".join(lines))
        self.assertEqual(report["target"], "decode")
        self.assertEqual(report["median_ms"]["decode"], 2)
        with self.assertRaises(ValueError):
            search.profile_report("\n".join(lines[:-1]))

    def test_no_implicit_slider_search_on_other_targets(self):
        with self.assertRaises(ValueError):
            search.run(target="decode")
        with self.assertRaises(ValueError):
            search.run(["candidate.rs"], profile=True)

    def test_invalid_proposal_does_not_discard_other_results(self):
        report = self.trial(unchanged=1)
        self.assertIn("error", report["candidates"]["agent2"])
        self.assertEqual(report["winner"], "agent3")
