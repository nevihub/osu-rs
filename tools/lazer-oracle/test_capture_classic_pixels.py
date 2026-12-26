"""Exercise same-host pair checks without a GPU, a game install or private captures."""
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("classic", Path(__file__).with_name("capture_classic_pixels.py"))
classic = importlib.util.module_from_spec(spec)
spec.loader.exec_module(classic)


class ClassicCaptureTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.output = Path(tmp.name)
        self.name = "repeat"
        self.renderer = "Veldrid/Metal"

    def run_case(self, runs, verify=False):
        responses = iter(runs)

        def run(cmd, env, **kwargs):
            self.assertEqual(env["ORACLE_REQUIRE_CAUGHT_UP"], "1")
            self.assertEqual(env["ORACLE_HIDE_REPLAY_OVERLAY"], "1")
            self.assertNotIn("ORACLE_RNG_LOG", env)
            response = next(responses)
            if response in ("cutoff", "crash"):
                msg = b"frame-stability catch-up cut off" if response == "cutoff" else b"unrelated failure"
                return subprocess.CompletedProcess(cmd, 1, b"", msg)
            path = Path(cmd[-1])
            frames = []
            for t in classic.CASES[self.name][1]:
                name = f"{self.name}.t{t}.png"
                header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x07\x80\0\0\x04\x38"
                suffix = b"changed" if response == "image" and t == 2324 else b"pixels"
                path.with_name(name).write_bytes(header + suffix)
                frames.append(dict(time=t, host_time=path.parent.name, gameplay_time=t + (response == "clock"), png=name))
            data = dict(schema=1, lazer_version="pinned", target="player", skin="classic",
                        renderer="OpenGL" if response == "driver" else self.renderer, size=[1920, 1080],
                        step_ms=4, window="hidden, client 1920x1080", snapshots=frames)
            path.write_text(json.dumps(data))
            return subprocess.CompletedProcess(cmd, 0, b"", b"")

        with patch.dict(classic.os.environ, ORACLE_RNG_LOG="other"), patch.object(classic.subprocess, "run", run):
            classic.capture(self.name, ["dotnet", "oracle"], self.output, self.renderer, verify, 5)

    def test_retries_cutoffs_and_keeps_the_raw_matching_run(self):
        self.run_case(["cutoff", "ok", "ok"])
        path = self.output / "repeat.json"
        self.assertEqual(json.loads(path.read_bytes())["snapshots"][0]["host_time"], "3")
        self.assertTrue((self.output / "repeat.t2324.png").is_file())
        self.run_case(["ok", "ok"], verify=True)
        self.assertEqual(json.loads(path.read_bytes())["snapshots"][0]["host_time"], "3")

    def test_bad_pair_or_unrelated_failure_preserves_existing_capture(self):
        for runs in (["ok", "clock"], ["ok", "image"], ["driver"], ["crash"], ["cutoff"] * 4):
            with self.subTest(runs=runs):
                original = self.output / "repeat.json"
                original.write_bytes(b"original")
                with self.assertRaises(ValueError):
                    self.run_case(runs)
                self.assertEqual(list(self.output.iterdir()), [original])
                self.assertEqual(original.read_bytes(), b"original")

    def test_verification_rejects_different_saved_pixels(self):
        self.run_case(["ok", "ok"])
        with self.assertRaisesRegex(ValueError, "Saved"):
            self.run_case(["image", "image"], verify=True)
        self.assertTrue((self.output / "repeat.t2324.png").read_bytes().endswith(b"pixels"))

    def test_commands_keep_the_legacy_coverage_and_hidden_window(self):
        for name, (_, times) in classic.CASES.items():
            cmd = classic.command(name, "dotnet", Path("oracle.dll"))
            self.assertEqual(times, sorted(set(times)))
            self.assertTrue(all(t % 4 == 0 for t in times))
            self.assertIn("--require-silent-audio", cmd)
            self.assertIn("--playfield-only", cmd)
            self.assertEqual(cmd[cmd.index("--window") + 1], "hidden")
            self.assertEqual("--skin-folder" in cmd, name in classic.SKINS)
        self.assertTrue({58816, 58916, 59016, 59116, 59216, 59316, 59456, 59556}.issubset(classic.CASES["kiai"][1]))
        self.assertEqual(classic.CASES["repeat"][1][:3], [2252, 2256, 2260])


if __name__ == "__main__":
    unittest.main()
