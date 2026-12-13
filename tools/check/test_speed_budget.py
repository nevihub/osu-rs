"""Tests for the cross-platform parts of speed_budget.py. Run: python3 -I tools/check/test_speed_budget.py

CARGO_TARGET_DIR is pointed at a throwaway folder before the import so importing the module never shells
out to cargo metadata.
"""
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).parent))
with patch.dict(os.environ, CARGO_TARGET_DIR="target"):
    import speed_budget  # noqa: E402


class UnsupportedGroups(unittest.TestCase):
    def test_memory_is_unsupported_off_windows(self):
        why = speed_budget.unsupported_reason("memory", platform="darwin")
        self.assertIsNotNone(why)
        self.assertIn("Windows-only", why)
        self.assertEqual(speed_budget.runnable_groups(["playfield", "memory"], platform="darwin"), ["playfield"])

    def test_memory_runs_on_windows_and_nothing_is_unsupported_there(self):
        self.assertIsNone(speed_budget.unsupported_reason("memory", platform="nt"))
        for g in speed_budget.GROUPS:
            self.assertIsNone(speed_budget.unsupported_reason(g, platform="nt"))

    def test_only_memory_is_platform_bound(self):
        for g in ("playfield", "scroll", "pp", "renderer"):
            self.assertIsNone(speed_budget.unsupported_reason(g, platform="darwin"), g)

    @unittest.skipIf(os.name == "nt", "group_memory's guard only fires off Windows")
    def test_group_memory_refuses_instead_of_running_off_windows(self):
        with self.assertRaises(SystemExit) as cm:
            speed_budget.group_memory()
        self.assertIn("not run", str(cm.exception))


class TargetDir(unittest.TestCase):
    def test_a_windows_drive_path_from_cargo_metadata_falls_back_to_root_target(self):
        got = speed_budget.sane_metadata_target("V:/cargo-target/osu-rs", is_windows=False)
        self.assertEqual(got, speed_budget.ROOT / "target")

    def test_cargo_resolves_a_drive_path_relative_to_the_workspace_on_macos(self):
        got = speed_budget.sane_metadata_target("/Users/x/osu-rs/V:/cargo-target/osu-rs", is_windows=False)
        self.assertEqual(got, speed_budget.ROOT / "target")
        with patch.object(speed_budget, "TARGET", got), patch.object(speed_budget.subprocess, "run") as run:
            speed_budget.cargo("build")
            self.assertEqual(run.call_args.kwargs["env"]["CARGO_TARGET_DIR"], str(got))

    def test_a_unix_path_from_cargo_metadata_is_kept(self):
        got = speed_budget.sane_metadata_target("/Users/x/osu-rs/target", is_windows=False)
        self.assertEqual(str(got), "/Users/x/osu-rs/target")

    def test_windows_keeps_the_v_drive_path_as_before(self):
        got = str(speed_budget.sane_metadata_target("V:/cargo-target/osu-rs", is_windows=True))
        self.assertIn("cargo-target", got)
        self.assertNotEqual(Path(got), speed_budget.ROOT / "target")


class AppInvocation(unittest.TestCase):
    def test_every_game_run_is_muted(self):
        args = speed_budget.app_args("example")
        self.assertIn("--mute", args)

    def test_settings_are_isolated_in_the_given_temp_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = speed_budget.app_env({"screen_scaling": "Off"}, tmp, True)
            settings = Path(env["OSU_RS_SETTINGS"])
            self.assertEqual(settings.parent, Path(tmp))
            self.assertEqual(json.loads(settings.read_text()), {"screen_scaling": "Off"})
            self.assertEqual(env.get("OSU_RS_BENCH"), "1")


if __name__ == "__main__":
    unittest.main()
