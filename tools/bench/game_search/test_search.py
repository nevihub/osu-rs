import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("game_search", Path(__file__).with_name("search.py"))
search = importlib.util.module_from_spec(spec)
spec.loader.exec_module(search)
spec = importlib.util.spec_from_file_location("offscreen", Path(__file__).with_name("offscreen.py"))
offscreen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(offscreen)


class SearchTests(unittest.TestCase):
    def test_offscreen_mutes_and_separates_scenes(self):
        launches = []

        def capture(cmd, env, cwd, **kwargs):
            self.assertIn("--mute", cmd)
            self.assertEqual(Path(env["OSU_RS_SETTINGS"]).parent, cwd)
            self.assertEqual(Path(env["OSU_RS_DIAG_DIR"]).parent, cwd)
            image = cmd[cmd.index("--png") + 1]
            self.assertEqual(image.parent, cwd)
            launches.append(cmd[cmd.index("--osu") + 1].stem)
            image.write_bytes(b"\x89PNG\r\n\x1a\nIEND\xaeB`\x82")

        with tempfile.TemporaryDirectory() as temp:
            data = Path(temp) / "reference"
            (data.parent / ".assets/lazer").mkdir(parents=True)
            for mode, cases in [("train", ["catmull"]), ("holdout", ["repeat_sliders", "stacks"])]:
                launches.clear()
                with patch.object(offscreen.sys, "argv", ["driver", "app", mode, str(data)]), \
                        patch.object(offscreen.subprocess, "run", capture), patch("builtins.print"):
                    offscreen.main()
                self.assertEqual(launches, cases)

    def test_alternate_and_measure(self):
        calls = []
        def run(name, phase):
            calls.append(name)
            return 10 if name == "original" else 8
        result = search.compare(run, "a", "train", 2)
        self.assertEqual(calls, ["original", "a", "a", "original"])
        self.assertEqual(result["wins"], 2)
        self.assertAlmostEqual(result["reduction"], 0.2)

    def test_reject_invalid_times(self):
        for x in [float("inf"), float("nan"), -1, 0]:
            with self.assertRaises(ValueError):
                search.compare(lambda *_: x, "a", "train", 1)

    def test_confirm_best_only(self):
        results = {"a": {"train": {"reduction": 0.1}}, "b": {"train": {"reduction": 0.2}},
                   "c": {"error": "output mismatch"}}
        def run(name, phase):
            self.assertEqual(phase, "holdout")
            self.assertIn(name, ["original", "b"])
            return 1 if name == "b" else 2
        self.assertIsNone(search.select(results, None, True))
        self.assertEqual(search.select(results, run, False), "b")
        self.assertEqual(results["b"]["holdout"]["wins"], 12)

    def test_noisy_or_failed_confirmation(self):
        for wins in (8, 9):
            results = {"a": {"train": {"reduction": 0.1}}}
            samples = iter([1] * wins + [3] * (12 - wins))
            picked = search.select(results, lambda n, _: 2 if n == "original" else next(samples), False)
            self.assertEqual(picked, "a" if wins == 9 else None)
        def fail(*_):
            raise subprocess.TimeoutExpired("probe", 300)
        self.assertIsNone(search.select(results, fail, False))
        self.assertIn("error", results["a"])

    def test_only_selected_production_sources(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            paths = [Path("crates/osu-a/src/lib.rs"), Path("crates/osu-b/src/screen/view.rs")]
            original = {p: "before\n#[cfg(test)]\nmod tests {}\n" for p in paths}
            for p in paths:
                (root / p).parent.mkdir(parents=True)
                (root / p).write_text(original[p].replace("before", "after"))
                self.assertEqual(search.source_path(root, p), p)
            self.assertEqual(set(search.replacements(paths, original, root)), set(paths))
            (root / paths[1]).write_text("after\n")
            with self.assertRaises(ValueError):
                search.replacements(paths, original, root)
            for bad in ["crates/osu-a/src/../src/lib.rs", "crates/osu-a/src/tests.rs",
                        "crates/osu-a/build.rs", "tools/bench/game_search/judge.rs"]:
                with self.assertRaises(ValueError):
                    search.source_path(root, Path(bad))
