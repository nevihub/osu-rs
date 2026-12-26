"""Exercise fixture publication without a .NET install or a user's golden files."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("capture_port", Path(__file__).with_name("capture_port.py"))
port = importlib.util.module_from_spec(spec)
spec.loader.exec_module(port)


class CaptureTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.oracle = self.root / "oracle.dll"
        self.oracle.touch()
        self.output = self.root / "results"

    def write(self, cmd, value=1):
        path = Path(cmd[-1])
        self.assertEqual(cmd[-2], "-o")
        n = int(path.relative_to(next(p for p in path.parents if p.name.startswith("port-oracle-"))).parts[0])
        raw = json.dumps(dict(schema=1, lazer_version="pinned", wall_ms=n,
                              snapshots=[dict(host_time=n * 4, time=4, sample=value)]), indent=2)
        path.write_bytes((raw + "\n").encode())

    def test_old_oracle_refusal_stops_before_publication_or_retry(self):
        def refuse(cmd, **kwargs):
            self.assertIn("--require-silent-audio", cmd)
            raise port.subprocess.CalledProcessError(1, cmd)

        with patch.object(port.subprocess, "run", side_effect=refuse) as run:
            with self.assertRaises(port.subprocess.CalledProcessError):
                port.capture(self.oracle, "dotnet", self.output, ["hud-hddt"], False)
        run.assert_called_once()
        self.assertEqual(list(self.output.rglob("*.json")), [])

    def test_hitsound_repeats_must_match_the_actual_sample_store(self):
        attempts = []
        def run(cmd, **kwargs):
            attempts.append(len(attempts))
            sample = {"name": "normal-hitnormal", "store": "skin" if len(attempts) == 1 else "beatmap"}
            self.write(cmd, sample)

        with patch.object(port.subprocess, "run", side_effect=run):
            out = port.repeat(self.root / "port-oracle-test", "beatmap-hitsounds/on.json", ["dotnet", "oracle", "ui-tree", "player"], {})
        self.assertEqual(len(attempts), 3)
        self.assertEqual(json.loads(out.read_text())["snapshots"][0]["sample"]["store"], "beatmap")

    def test_saved_hitsounds_only_allow_full_health_roundoff_at_the_first_hit(self):
        folder = self.root / "beatmap-hitsounds"
        folder.mkdir()
        path = folder / "on.json"

        def key(hp, *, t=2256, saved=True, store="skin", displayed=None):
            player = dict(health=hp, failing_layer=dict(current=hp if displayed is None else displayed))
            path.write_text(json.dumps(dict(schema=1, lazer_version="pinned", target="player",
                                            snapshots=[dict(time=t, player=player)], trace=[dict(store=store)])))
            return port.fingerprint(path, compare_saved=saved)

        near = 0.9999999993982326
        self.assertEqual(key(1), key(near))
        self.assertNotEqual(key(1, saved=False), key(near, saved=False))
        self.assertNotEqual(key(1), key(0.999999))
        self.assertNotEqual(key(1), key(near, displayed=0.9))
        self.assertNotEqual(key(1, t=2756), key(near, t=2756))
        self.assertNotEqual(key(1), key(near, store="beatmap"))

    def test_only_host_timestamps_are_ignored_and_original_bytes_are_kept(self):
        def run(cmd, **kwargs):
            self.assertNotIn("ORACLE_FL_FOLLOW_DELAY_MS", kwargs["env"])
            self.write(cmd)

        with patch.dict(port.os.environ, ORACLE_FL_FOLLOW_DELAY_MS="999"), patch.object(port.subprocess, "run", run):
            port.capture(self.oracle, "dotnet", self.output, ["flashlight"], False)
            dest = self.output / "ui/flashlight/flashlight.json"
            raw = dest.read_bytes()
            self.assertIn(b'  "wall_ms": 2,', raw)
            self.assertIn(b'      "host_time": 8,', raw)
            port.capture(self.oracle, "dotnet", self.output, ["flashlight"], True)
            self.assertEqual(dest.read_bytes(), raw)
            changed = raw.replace(b'"sample": 1', b'"sample": 3')
            dest.write_bytes(changed)
            with self.assertRaisesRegex(ValueError, "different captures"):
                port.capture(self.oracle, "dotnet", self.output, ["flashlight"], True)
            self.assertEqual(dest.read_bytes(), changed)

    def test_one_inconsistent_capture_prevents_all_replacements(self):
        prior = self.output / "inactive-volume/inactive-volume.json"
        prior.parent.mkdir(parents=True)
        prior.write_bytes(b"preserve")
        calls = iter((1, 1, 2, 3))
        with patch.object(port.subprocess, "run", lambda cmd, **kw: self.write(cmd, next(calls))):
            with self.assertRaisesRegex(ValueError, "Different answers"):
                port.capture(self.oracle, "dotnet", self.output, ["audio"], False)
        self.assertEqual(prior.read_bytes(), b"preserve")
        self.assertEqual(list(self.output.rglob("*.json")), [prior])

    def test_saved_panel_comparison_still_checks_scripted_events_and_sample_levels(self):
        def file(name, focus, pitch, volume=1):
            path = self.root / name
            events = [dict(t=focus, kind="event", event="focus", drawable=dict(type="SettingsSearchTextBox")),
                      dict(t=200, kind="sample", name="UI/cursor-tap", frequency=pitch, volume=volume)]
            path.write_text(json.dumps(dict(schema=1, lazer_version="pinned", target="settings", trace=events)))
            return path

        a, b = file("a", 0, 0.98), file("b", 4, 1.02)
        self.assertNotEqual(port.fingerprint(a), port.fingerprint(b))
        key = port.fingerprint(a, compare_saved=True)
        self.assertEqual(key, port.fingerprint(b, compare_saved=True))
        self.assertNotEqual(key, port.fingerprint(file("c", 100, 0.98), compare_saved=True))
        self.assertNotEqual(key, port.fingerprint(file("d", 4, 1.02, 0), compare_saved=True))

    def test_panel_script_and_retries_preserve_the_matching_whole_trace(self):
        def run(cmd, **kwargs):
            if "--script" in cmd:
                script = json.loads(Path(cmd[cmd.index("--script") + 1]).read_bytes())
                self.assertEqual([e["type"] for e in script["events"]], ["move", "click"])
            is_panel = cmd[2:4] == ["ui-tree", "settings"]
            self.write(cmd, 0 if is_panel and "/1/ui/" in Path(cmd[-1]).as_posix() else 1)

        with patch.object(port.subprocess, "run", run):
            port.capture(self.oracle, "dotnet", self.output, ["settings"], False)
        files = list((self.output / "ui/settings").glob("*.json"))
        self.assertEqual(len(files), 8)
        for path in files:
            data = json.loads(path.read_bytes())
            self.assertEqual(data["wall_ms"], 3)
            self.assertEqual(data["snapshots"][0]["sample"], 1)


if __name__ == "__main__":
    unittest.main()
