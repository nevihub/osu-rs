"""Run with python3 -BI -m unittest discover tools/bench/macos. No game or display needed."""
import contextlib
import io
import json
import os
from pathlib import Path
import shlex
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import desktop_bench as driver
import desktop_bench_core as core


def request(*args):
    return driver.request_from_args(driver.build_parser("macos").parse_args(args))


def diagnostics():
    return {
        "schema": 1,
        "session": {
            "gfx": {"adapter": "test GPU", "backend": "Metal", "present_mode": "Immediate"},
            "window": {"width": 1920, "height": 1080, "mode": "Borderless"},
            "settings": {"display_mode": "Borderless", "frame_limit": "1000 fps"},
        },
        "plays": [{
            "map": {"md5": driver.DEFAULT_HARD_MD5},
            "frame_interval": {"count": 30000, "avg_ms": 1, "p99_ms": 1.8},
            "wall_ms": 30002, "cpu_ms": 15000,
            "memory_mb": {"working_set_peak": 345.0, "phys_footprint_peak": 214.0},
            "audio": {"underruns": 0},
        }],
    }


MARKERS = """adapter: test GPU (Metal), present mode: Some(Immediate), frame latency: 1
timing: first gameplay frame at 644 ms of the run
clock at exit: 28956.0 ms (rate 1.00x, lead-in start -1044 ms)
exit reason: --exit-after
"""


class MacTests(unittest.TestCase):
    def test_paused_autoplay_cannot_pass_on_wall_time(self):
        metrics, _ = core.play_metrics(diagnostics())
        paused = core.parse_stdout(MARKERS.replace("28956.0", "-1034.9"))
        self.assertIn("clock progress", core.validate_run(metrics, paused, request()))
        missing = core.parse_stdout(MARKERS.replace("clock at exit", "unknown"))
        self.assertIn("missing gameplay clock", core.validate_run(metrics, missing, request()))
        ht = core.parse_stdout(MARKERS.replace("28956.0", "32500.0").replace("1.00x", "0.75x"))
        self.assertIsNone(core.validate_run(metrics, ht, dict(request(), start_at_ms=10000)))
        self.assertIn("clock progress", core.validate_run(metrics, ht, dict(request(), start_at_ms=32000)))

    def test_dry_run_handles_bundle_and_map_spaces_without_launching(self):
        output = io.StringIO()
        with mock.patch.object(driver, "run_one", side_effect=AssertionError), contextlib.redirect_stdout(output):
            self.assertEqual(driver.main(["--dry-run", "--exe", "/tmp/app dir/osu-rs.app/"], "macos"), 0)
        cmd = shlex.split(next(line for line in output.getvalue().splitlines() if " --auto " in line))
        self.assertEqual(cmd[0], "/tmp/app dir/osu-rs.app/Contents/MacOS/osu-rs")
        self.assertEqual(cmd[cmd.index("--osz") + 1], driver.DEFAULT_OSZ)
        self.assertIn("--mute", cmd)
        self.assertNotIn("--backend", cmd)
        self.assertIn("WGPU_BACKEND=metal", output.getvalue())
        self.assertEqual(request()["map_md5"], driver.DEFAULT_HARD_MD5)
        self.assertIsNone(request("--pick", "2")["map_md5"])
        self.assertIsNone(request("--osz", "/tmp/a.osz")["map_md5"])

    def test_pure_bundle_dry_run_uses_only_supported_flags_and_bypass(self):
        output = io.StringIO()
        argv = ["--dry-run", "--exe", "/tmp/osu-pure.app/", "--display-mode", "windowed",
                "--frame-limit", "unlimited"]
        with mock.patch.object(driver, "run_one", side_effect=AssertionError), contextlib.redirect_stdout(output):
            self.assertEqual(driver.main(argv, "macos"), 0)
        cmd = shlex.split(next(line for line in output.getvalue().splitlines() if " --auto " in line))
        self.assertEqual(cmd[0], "/tmp/osu-pure.app/Contents/MacOS/osu-pure")
        self.assertIn("--benchmark-uncapped", cmd)
        for flag in ("--pick", "--skin", "--display", "--backend"):
            self.assertNotIn(flag, cmd)

    def test_environment_isolated_from_user_and_renderer_overrides(self):
        inherited = {"HOME": "/separate", "OSU_RS_SONGS": "/real", "WGPU_BACKEND": "vulkan",
                     "OSU_RS_MEM_LOG": "1", "OSU_RENDER_BACKENDS": "none", "PATH": "/usr/bin"}
        env, errors = core.build_env(request(), inherited, "/tmp/run/diag", "/tmp/run/settings.json")
        self.assertEqual(errors, [])
        self.assertEqual(env["HOME"], "/tmp/run/home")
        self.assertEqual(env["OSU_RS_SONGS"], "/tmp/run/home/songs")
        self.assertEqual(env["OSU_RS_NO_LAZER"], "1")
        self.assertEqual(env["OSU_RS_STABLE_SONGS"], "")
        self.assertEqual(env["WGPU_BACKEND"], "metal")
        self.assertEqual(env["PATH"], inherited["PATH"])
        self.assertNotIn("OSU_RENDER_BACKENDS", env)
        self.assertNotIn("OSU_RS_MEM_LOG", env)
        self.assertEqual(inherited["HOME"], "/separate")

    def test_non_archive_env_isolates_home_and_seeds_pure_profile(self):
        r = dict(request(), osz=None, assets=None, map_words="gaster blaster")
        with tempfile.TemporaryDirectory() as d:
            real = os.path.join(d, "real-user")
            os.makedirs(real)
            inherited = {"HOME": real, "XDG_DATA_HOME": os.path.join(real, "data"),
                         "XDG_CACHE_HOME": os.path.join(real, "cache"), "XDG_CONFIG_HOME": os.path.join(real, "config"),
                         "APPDATA": os.path.join(real, "appdata"), "LOCALAPPDATA": os.path.join(real, "local"),
                         "OSU_RS_SETTINGS": os.path.join(real, "settings.json"),
                         "OSU_RS_SONGS": os.path.join(real, "songs"), "OSU_RS_ASSETS": os.path.join(real, "assets"),
                         "OSU_RS_NO_LAZER": "1", "OSU_RS_MEM_LOG": "1", "OSU_RENDER_BACKENDS": "none"}
            settings = os.path.join(d, "run01", "osu-rs-settings.json")
            env, errors = core.build_env(r, inherited, os.path.join(d, "run01", "diag"), settings)
            self.assertEqual(errors, [])
            root = os.path.join(d, "run01")
            self.assertEqual(env["HOME"], os.path.join(root, "home"))
            for key in ("HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "APPDATA", "LOCALAPPDATA"):
                self.assertNotEqual(env[key], inherited[key], key)
                self.assertEqual(os.path.commonpath([env[key], root]), root, key)
            for key in ("OSU_RS_SONGS", "OSU_RS_ASSETS", "OSU_RS_NO_LAZER", "OSU_RS_MEM_LOG", "OSU_RENDER_BACKENDS"):
                self.assertNotIn(key, env)
            cfg = {"schema": 2, "frame_limit": 1000, "skin": "argon"}
            core.shared.write_benchmark_settings(settings, cfg, env, platform="macos")
            pure = os.path.join(root, "home", "Library", "Application Support", "osu-rs-pure", "settings.json")
            self.assertEqual(json.loads(Path(pure).read_text()), cfg)
            self.assertEqual(json.loads(Path(settings).read_text()), cfg)
            self.assertEqual(os.listdir(real), [], "the simulated real profile must stay untouched")

    def test_non_archive_run_keeps_readonly_lazer_data_reachable(self):
        script = """
import json, os, pathlib, sys
p = pathlib.Path
assert p(os.environ["HOME"], "Library", "Application Support", "osu", "marker.txt").read_text() == "real"
assert "OSU_RS_SONGS" not in os.environ and "OSU_RS_ASSETS" not in os.environ
assert "OSU_RENDER_BACKENDS" not in os.environ
assert json.loads(p(os.environ["HOME"], "Library", "Application Support", "osu-rs-pure", "settings.json").read_text())["frame_limit"] == 1000
(p(os.environ["OSU_RS_DIAG_DIR"]) / "run-20261213-010203.json").write_text(sys.argv[1])
print(sys.argv[2])
"""
        with tempfile.TemporaryDirectory() as tmp:
            real = os.path.join(tmp, "real-user")
            data = os.path.join(real, "Library", "Application Support", "osu")
            os.makedirs(data)
            Path(data, "marker.txt").write_text("real")
            command = [sys.executable, "-I", "-c", script, json.dumps(diagnostics()), MARKERS]
            inherited = {"HOME": real, "XDG_DATA_HOME": os.path.join(real, "data"),
                         "OSU_RS_SONGS": os.path.join(real, "songs"), "OSU_RS_ASSETS": os.path.join(real, "assets"),
                         "OSU_RENDER_BACKENDS": "none"}
            req = dict(request(), osz=None, assets=None, map_words="gaster blaster")
            with mock.patch.dict(os.environ, inherited), \
                    mock.patch.object(core, "build_command", return_value=command), \
                    mock.patch.object(driver, "log"):
                result = driver.run_one(req, sys.executable, os.path.join(tmp, "out"), 1, 15)
            self.assertEqual(result["metrics"]["startup_ms"], 644)
            self.assertEqual(Path(data, "marker.txt").read_text(), "real")
            self.assertFalse(Path(real, "Library", "Application Support", "osu-rs-pure").exists())

    def test_display_duration_backend_and_real_memory_required(self):
        req = request()
        markers = core.parse_stdout(MARKERS)
        metrics, why = core.play_metrics(diagnostics())
        self.assertIsNone(why)
        self.assertIsNone(core.validate_run(metrics, markers, req))
        for field, value, expected in [
            ("wall_ms", 200, "duration"), ("cpu_ms", 0, "CPU time"),
            ("memory_mb", {"working_set_peak": 1, "private_peak": 2}, "physical footprint"),
            ("memory_mb", "unknown", "invalid memory"), ("gfx", {"backend": "Vulkan"}, "backend mismatch"),
            ("window", {"mode": "Windowed"}, "display mode mismatch"),
            ("map", {"md5": "0" * 32}, "map mismatch"),
        ]:
            with self.subTest(field=field, value=value):
                self.assertIn(expected, core.validate_run({**metrics, field: value}, markers, req))
        metrics["settings"]["display_mode"] = "Fullscreen"
        metrics["window"]["mode"] = "Fullscreen"
        req = request("--display-mode", "fullscreen", "--fullscreen-size", "1280x720")
        self.assertIn("size mismatch", core.validate_run(metrics, markers, req))

    def test_wrong_platform_is_refused(self):
        with mock.patch.object(sys, "platform", "linux"):
            self.assertIn("native darwin required", " ".join(driver.preflight(request(), "missing", False)))

    def test_gpu_samples_must_be_explicit_and_measured(self):
        req = request("--gpu-timing")
        env, _ = core.build_env(req, {}, "/tmp/run/diag", "/tmp/run/settings.json")
        self.assertEqual(env["OSU_RS_GPU_TIMING"], "1")
        metrics, _ = core.play_metrics(diagnostics())
        markers = core.parse_stdout(MARKERS)
        self.assertIn("GPU timestamps", core.validate_run(metrics, markers, req))
        metrics["gpu_time"] = {"count": 500, "p99_ms": 1.0}
        self.assertIsNone(core.validate_run(metrics, markers, req))
        regular, _ = core.build_env(request(), env, "/tmp/run/diag", "/tmp/run/settings.json")
        self.assertNotIn("OSU_RS_GPU_TIMING", regular)

    def test_linux_can_repeat_the_same_isolated_archive(self):
        args = driver.build_parser().parse_args(["--osz", driver.DEFAULT_OSZ, "--session", "x11"])
        req = driver.request_from_args(args)
        self.assertEqual(core.check_request(req), [])
        self.assertEqual(req["map_md5"], driver.DEFAULT_HARD_MD5)
        cmd = core.build_command(req, "osu-app")
        self.assertEqual(cmd[cmd.index("--backend") + 1], "vulkan")
        self.assertIn("--mute", cmd)
        env, errors = core.build_env(req, {"DISPLAY": ":5", "WAYLAND_DISPLAY": "wayland-0"}, "/tmp/d", "/tmp/s")
        self.assertEqual(errors, [])
        self.assertEqual(env["DISPLAY"], ":5")
        self.assertNotIn("WAYLAND_DISPLAY", env)
        self.assertEqual(env["OSU_RS_NO_LAZER"], "1")

    def test_subprocess_sees_private_files_and_reports_physical_footprint(self):
        script = """
import json, os, pathlib, sys
p = pathlib.Path
assert p.cwd().resolve() == p(os.environ["HOME"]).resolve()
assert p(os.environ["OSU_RS_SONGS"]).parent == p(os.environ["HOME"])
assert os.environ["WGPU_BACKEND"] == "metal"
assert json.loads(p(os.environ["OSU_RS_SETTINGS"]).read_text())["frame_limit"] == 1000
assert json.loads(p(os.environ["HOME"], "Library", "Application Support", "osu-rs-pure", "settings.json").read_text())["frame_limit"] == 1000
(p(os.environ["OSU_RS_DIAG_DIR"]) / "run-20261213-010203.json").write_text(sys.argv[1])
print(sys.argv[2])
"""
        with tempfile.TemporaryDirectory() as tmp:
            command = [sys.executable, "-I", "-c", script, json.dumps(diagnostics()), MARKERS]
            with mock.patch.object(core, "build_command", return_value=command), mock.patch.object(driver, "log"):
                result = driver.run_one(request(), sys.executable, tmp, 1, 15)
            self.assertNotIn("external", result)
            self.assertEqual(result["metrics"]["startup_ms"], 644)
            summary = core.summarize_runs([result])
            self.assertEqual(summary["phys_footprint_mb_peak"]["median"], 214)
            table = driver.table(summary, mac=True)
            self.assertIn("physical footprint", table)
            self.assertNotIn("private peak", table)


if __name__ == "__main__":
    unittest.main()
