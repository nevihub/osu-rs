"""Tests of the harness parts that need no game window and no administrator rights: process ownership by job object, the
PresentMon command line and its bounded waits, the refusal outside an administrator terminal, --out resolution, the order
in which a launch is armed, and run-all.ps1's plan.
    python -I -m unittest discover tools/bench
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import pm_client  # noqa: E402
import proctree  # noqa: E402

PS = shutil.which("powershell")
SLEEP = "import time; time.sleep(120)"


class JobOwnership(unittest.TestCase):
    def spawn(self, job, code, **kw):
        return job.spawn(subprocess.Popen, [sys.executable, "-c", code], **kw)

    def test_orphaned_grandchild_is_in_the_job_and_ends_with_it(self):
        """The 2026-12-08 failure: a client starts a helper and exits, so a tree kill by the parent's pid misses the helper."""
        code = ("import subprocess, sys, time\n"
                f"c = subprocess.Popen([sys.executable, '-c', {SLEEP!r}])\n"
                "print(c.pid, flush=True)\n"
                "time.sleep(0.6)\n")
        with tempfile.TemporaryDirectory() as d:
            job = proctree.Job()
            p = self.spawn(job, code, stdout=subprocess.PIPE, text=True)
            lin = proctree.Lineage(job, p.pid, interval=0.02, registry=os.path.join(d, "started.jsonl"))
            grandchild = int(p.stdout.readline())
            p.wait(timeout=10)  # the parent is gone; the grandchild is an orphan now
            time.sleep(0.2)
            self.assertIn(grandchild, [pid for pid, _ in lin.alive()], "the grandchild joined the job by itself")
            self.assertNotIn(proctree.snapshot()[grandchild][0], proctree.snapshot(), "its parent pid is gone: a /T kill cannot reach it")
            ended = lin.stop()
            self.assertIn(grandchild, [pid for pid, _ in ended])
            self.assertFalse(proctree.is_running(grandchild))
            job.close()

    def test_a_child_started_in_the_first_instant_is_still_in_the_job(self):
        """The process is created suspended and assigned before it runs, so even a child made by its first statement joins."""
        code = ("import subprocess, sys\n"
                f"subprocess.Popen([sys.executable, '-c', {SLEEP!r}])\n"
                f"{SLEEP}\n")
        job = proctree.Job()
        p = self.spawn(job, code)
        lin = proctree.Lineage(job, p.pid, interval=0.02)
        try:
            deadline = time.time() + 15
            while time.time() < deadline and len(lin.alive()) < 3:  # interpreter + its child (+ the venv launcher, if any)
                time.sleep(0.1)
            self.assertGreaterEqual(len(lin.alive()), 2)
        finally:
            lin.stop()
            job.close()
        self.assertEqual(lin.alive(), [])

    def test_a_process_that_is_not_in_the_job_is_never_ended(self):
        """Nothing is matched by pid, name or parent link: an unrelated process, even one started at the same time, lives."""
        stranger = subprocess.Popen([sys.executable, "-c", SLEEP])
        try:
            job = proctree.Job()
            p = self.spawn(job, SLEEP)
            lin = proctree.Lineage(job, p.pid, interval=0.02)
            time.sleep(0.3)
            self.assertNotIn(stranger.pid, [pid for pid, _ in lin.alive()])
            self.assertNotIn(stranger.pid, [int(k) for k in lin.report()])
            ended = lin.stop()
            self.assertIn(p.pid, [pid for pid, _ in ended])
            self.assertNotIn(stranger.pid, [pid for pid, _ in ended])
            self.assertIsNone(stranger.poll(), "the unrelated process must survive")
            job.close()
        finally:
            stranger.kill()
            stranger.wait(timeout=10)

    def test_closing_the_job_ends_its_processes(self):
        """A driver that dies takes its clients with it (KILL_ON_JOB_CLOSE): no registry, no startup cleanup needed."""
        job = proctree.Job()
        p = self.spawn(job, SLEEP)
        self.assertTrue(proctree.is_running(p.pid))
        job.close()
        p.wait(timeout=10)
        self.assertFalse(proctree.is_running(p.pid))

    def test_registry_is_a_diagnostic_and_ends_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            registry = os.path.join(d, "started.jsonl")
            job = proctree.Job()
            p = self.spawn(job, SLEEP)
            lin = proctree.Lineage(job, p.pid, interval=0.02, registry=registry)
            time.sleep(0.2)
            try:
                self.assertIn(p.pid, [pid for pid, _ in proctree.registry_leftovers(registry)])
                self.assertTrue(proctree.is_running(p.pid), "reporting a leftover must not end it")
                self.assertFalse(hasattr(proctree, "reap"), "the registry must never be a reason to kill")
            finally:
                lin.stop()
                job.close()

    def test_registry_record_with_a_wrong_creation_time_is_not_reported(self):
        with tempfile.TemporaryDirectory() as d:
            registry = os.path.join(d, "started.jsonl")
            p = subprocess.Popen([sys.executable, "-c", SLEEP])
            try:
                with open(registry, "w") as f:
                    f.write('{"pid": %d, "created": 1, "name": "stranger"}\n' % p.pid)
                self.assertEqual(proctree.registry_leftovers(registry), [])
                self.assertIsNone(p.poll())
            finally:
                p.kill()
                p.wait(timeout=10)

    def test_foreign_osu_processes_are_found_by_exe_name_only_to_be_reported(self):
        table = {10: (1, "osu!.exe"), 11: (1, "OSU-RS.EXE"), 12: (1, "osu-app.exe"), 13: (1, "notepad.exe"),
                 14: (1, "osu-rs-helper.exe"), 15: (1, "osu-pure.exe")}
        self.assertEqual([p for p, _ in proctree.foreign_osu_processes(table)], [10, 11, 12, 15])


class FullscreenPair(unittest.TestCase):
    def test_preset_needs_both_clients_gameplay_and_measured(self):
        import run_bench as rb
        parser = rb.build_parser()
        base = "--scenario exclusive --cap 1000 --clients osu-rs,lazer".split()
        self.assertEqual(rb.validate(parser.parse_args(base)), [])
        self.assertEqual(rb.validate(parser.parse_args(base + ["--scenario", "borderless"])), [])
        for option in ["--clients stable", "--clients lazer",
                       "--scenario launch", "--presentmon-mode off", "--osu-rs-sound", "--pm-check"]:
            with self.subTest(option=option):
                self.assertTrue(rb.validate(parser.parse_args(base + option.split())))

    def test_pure_uses_supported_flags_and_temporary_settings(self):
        import json
        import run_bench as rb
        sc = {"window_mode": "borderless", "cap": "1000", "kind": "play"}
        with tempfile.TemporaryDirectory() as d:
            exe = os.path.join(d, "osu-pure.exe")
            open(exe, "wb").close()
            args = rb.build_parser().parse_args(["--osu-rs", exe, "--backend", "dx12"])
            real = os.path.join(d, "real-profile")
            os.makedirs(real)
            inherited = {"APPDATA": os.path.join(real, "appdata"), "LOCALAPPDATA": os.path.join(real, "local"),
                         "HOME": os.path.join(real, "home"), "USERPROFILE": os.path.join(real, "user")}
            with mock.patch.dict(os.environ, inherited):
                cmd, _, env, _, _ = rb.prepare_client("osu-rs", args, sc, d)
            self.assertEqual(cmd, [exe, *args.map_search.split(), "--auto", "--mute"])
            self.assertEqual(env["WGPU_BACKEND"], "dx12")
            self.assertEqual(env["APPDATA"], os.path.join(d, "osu-rs-env", "appdata", "roaming"))
            self.assertEqual(env["LOCALAPPDATA"], os.path.join(d, "osu-rs-env", "appdata", "local"))
            for key, value in inherited.items():
                self.assertNotEqual(env[key], value, key)
            with open(env["OSU_RS_SETTINGS"]) as settings:
                self.assertEqual(json.load(settings)["skin"], "argon")
            with open(os.path.join(env["APPDATA"], "osu-rs-pure", "settings.json")) as settings:
                self.assertEqual(json.load(settings)["skin"], "argon")
            self.assertEqual(os.listdir(real), [], "the simulated real profile must stay untouched")
            args.osu_rs_pick = 2
            with self.assertRaises(rb.Skip):
                rb.prepare_client("osu-rs", args, sc, d)
            launch = {"window_mode": "borderless", "cap": "1000", "kind": "launch"}
            cmd, _, _, _, _ = rb.prepare_client("osu-rs", args, launch, d)
            self.assertEqual(cmd, [exe, "--mute"])
            args.osu_rs_pick = 1
            args.uncapped_pair = True
            with tempfile.TemporaryDirectory() as other:
                practice = os.path.join(other, "osu-rs.exe")
                open(practice, "wb").close()
                args.osu_rs = practice
                with self.assertRaises(rb.Skip):
                    rb.prepare_client("osu-rs", args, sc, d)

    def test_unpaired_pure_uses_uncapped_bypass_and_probes_the_launched_image(self):
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            exe = os.path.join(d, "osu-pure.exe")
            open(exe, "wb").close()
            args = rb.build_parser().parse_args(["--osu-rs", exe, "--cap", "unlimited"])
            args._registry = None
            args._pm = mock.Mock()
            with mock.patch.object(rb, "Client") as client, mock.patch.object(rb, "wait_window"), \
                    mock.patch.object(rb.time, "sleep"), mock.patch.object(rb, "finish_capture", return_value=""), \
                    mock.patch.object(rb, "log"):
                client.return_value.pid = 4242
                rb.pm_check(args, d)
            self.assertIn("--benchmark-uncapped", client.call_args.args[0])
            self.assertEqual([c.args[2] for c in args._pm.start.call_args_list],
                             [("pid", 4242), ("name", "osu-pure.exe")])

    def test_pure_uncapped_pair_uses_bypass_and_seeds_both_profiles(self):
        import json
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            exe = os.path.join(d, "osu-pure.exe")
            open(exe, "wb").close()
            args = rb.build_parser().parse_args([
                "--uncapped-pair", "--cap", "unlimited", "--scenario", "borderless",
                "--clients", "osu-rs,lazer", "--backend", "dx12", "--osu-rs", exe, "--lazer-dir", d])
            self.assertEqual(rb.validate(args), [])
            sc = {"window_mode": "borderless", "cap": "unlimited", "kind": "play"}
            cmd, _, env, _, _ = rb.prepare_client("osu-rs", args, sc, d)
            self.assertIn("--benchmark-uncapped", cmd)
            self.assertNotIn("--backend", cmd)
            self.assertNotIn("--pick", cmd)
            self.assertNotIn("--skin", cmd)
            self.assertEqual(env["WGPU_BACKEND"], "dx12")
            for path in (env["OSU_RS_SETTINGS"], os.path.join(env["APPDATA"], "osu-rs-pure", "settings.json"),
                         os.path.join(env["APPDATA"], "osu-rs", "settings.json")):
                with open(path) as f:
                    settings = json.load(f)
                self.assertEqual(settings["frame_limit"], "unlimited")
                self.assertEqual(settings["skin"], "argon")

    def test_borderless_backend_is_applied_only_to_the_game(self):
        import run_bench as rb
        sc = {"window_mode": "borderless", "cap": "1000", "kind": "play"}
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ, WGPU_BACKEND="vulkan", OSU_RENDER_BACKENDS="none"):
            for backend in ("dx12", "auto", None):
                args = rb.build_parser().parse_args(["--osu-rs", sys.executable] +
                                                    (["--backend", backend] if backend else []))
                cmd, _, env, notes, _ = rb.prepare_client("osu-rs", args, sc, d)
                self.assertIn("--mute", cmd)
                self.assertEqual(notes["backend_requested"], backend or "vulkan")
                if backend:
                    self.assertEqual(cmd[cmd.index("--backend") + 1], backend)
                else:
                    self.assertNotIn("--backend", cmd)
                self.assertEqual(env.get("WGPU_BACKEND"), None if backend == "auto" else backend or "vulkan")
                self.assertNotIn("OSU_RENDER_BACKENDS", env)
                self.assertEqual(os.environ["WGPU_BACKEND"], "vulkan")

    def test_mismatched_borderless_stops_after_the_first_pair(self):
        import run_bench as rb
        args = rb.build_parser().parse_args("--clients osu-rs,lazer --scenario borderless --cap 1000 --rounds 8".split())
        args._pm = mock.Mock(mode="direct")
        results = [dict(client=c, round=1, setup={}, window_mode_check=dict(ok=True), present_mode=m)
                   for c, m in [("osu-rs", "Composed: Copy with GPU GDI"), ("lazer", "Composed: Flip")]]
        with tempfile.TemporaryDirectory() as d, mock.patch.object(rb, "run_with_retries", side_effect=results) as run, \
                mock.patch.object(rb.time, "sleep"), mock.patch.object(rb, "log"):
            sc = rb.run_scenario(args, d, ["osu-rs", "lazer"])
        self.assertEqual(run.call_count, 2)
        self.assertFalse(sc["complete"])
        self.assertIn("expected one presentation mode", str(sc["incomplete_reasons"]))

    def test_temporary_settings_and_portable_restore(self):
        import run_bench as rb
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            args = rb.build_parser().parse_args(["--lazer-dir", d, "--osu-rs", sys.executable])
            sc = {"window_mode": "exclusive", "cap": "1000", "kind": "play"}
            cmd, _, env, _, _ = rb.prepare_client("osu-rs", args, sc, d)
            self.assertIn("--mute", cmd)
            self.assertEqual(json.loads(Path(env["OSU_RS_SETTINGS"]).read_text())["frame_limit"], 1000)
            self.assertEqual(env["APPDATA"], os.path.join(d, "osu-rs-env", "appdata", "roaming"))
            pure_settings = Path(env["APPDATA"]) / "osu-rs-pure" / "settings.json"
            self.assertEqual(json.loads(pure_settings.read_text())["frame_limit"], 1000)
            (Path(d) / "osu!.exe").touch()
            ini = Path(d) / "framework.ini"
            original = b"\xef\xbb\xbfVolumeUniversal = 1\r\nFrameSync = VSync"
            ini.write_bytes(original)
            with mock.patch.object(rb, "other_osu_processes", return_value=[]):
                rb.prepare_client("lazer", args, sc, d)
            expected = rb.core.fullscreen_1000_settings("lazer")
            self.assertEqual(rb.read_ini_keys(ini, set(expected)), expected)
            rb.restore_ini(ini, Path(d) / "lazer-framework.ini.bak")
            self.assertEqual(ini.read_bytes(), original)


class StartupRefusal(unittest.TestCase):
    def test_start_is_refused_while_a_foreign_osu_process_runs(self):
        import run_bench as rb
        with mock.patch.object(rb.proctree, "foreign_osu_processes", return_value=[(4242, "osu!.exe")]):
            with self.assertRaises(SystemExit) as cm:
                rb.check_no_foreign_osu()
        self.assertIn("pid 4242", str(cm.exception))
        self.assertIn("Close them yourself", str(cm.exception))

    def test_leftover_registry_is_reported_and_does_not_end_anything(self):
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            registry = os.path.join(d, "started.jsonl")
            p = subprocess.Popen([sys.executable, "-c", SLEEP])
            try:
                created = proctree.creation_time(p.pid)
                with open(registry, "w") as f:
                    f.write(json.dumps({"pid": p.pid, "created": created, "name": "osu!.exe"}) + "\n")
                with mock.patch.object(rb.proctree, "foreign_osu_processes", return_value=[]):
                    rb.check_no_foreign_osu(registry)  # does not raise: only the foreign-process list refuses
                self.assertIsNone(p.poll(), "a registry record must never end a process")
            finally:
                p.kill()
                p.wait(timeout=10)


class ResolveOut(unittest.TestCase):
    """One resolver for --out in every entry point (finding 5)."""

    def test_default_and_explicit_folders(self):
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            made = os.path.join(d, "default-out")
            self.assertEqual(rb.resolve_out(None, lambda: made), os.path.abspath(made))
            self.assertTrue(os.path.isdir(made))
            explicit = os.path.join(d, "x", "y")
            self.assertEqual(rb.resolve_out(explicit, lambda: self.fail("default must not be used")), os.path.abspath(explicit))

    def test_inside_the_repo_is_refused(self):
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            with mock.patch.object(rb, "REPO", d):
                with self.assertRaises(SystemExit):
                    rb.resolve_out(os.path.join(d, "sub"), lambda: d)

    def test_another_drive_than_the_repo_does_not_raise_value_error(self):
        """D:/bench-out against a repo on C: used to raise ValueError in os.path.commonpath."""
        import run_bench as rb
        with tempfile.TemporaryDirectory() as d:
            with mock.patch.object(rb, "REPO", "Z:\\no-such-repo"):
                self.assertEqual(rb.resolve_out(os.path.join(d, "o"), lambda: d), os.path.abspath(os.path.join(d, "o")))

    def test_workloads_reject_pure_before_creating_a_session(self):
        import bench_ab
        for pair in (None, ["osu-rs.exe", "osu-pure.exe"], ["osu-pure.exe", "osu-rs.exe"]):
            args = mock.Mock(workload="menu-idle", exe="osu-pure.exe", ab=pair)
            with self.assertRaisesRegex(SystemExit, "require Practice"):
                bench_ab.run_session(args)

    def test_every_entry_point_uses_it(self):
        import inspect
        import bench_ab
        import run_bench as rb
        self.assertIn("resolve_out(", inspect.getsource(rb.main))
        self.assertIn("rb.resolve_out(", inspect.getsource(bench_ab.run_session))
        self.assertNotIn("commonpath", inspect.getsource(bench_ab.run_session))


class PresentMonDirect(unittest.TestCase):
    def test_arguments(self):
        a = pm_client.presentmon_args("osurs-bench-12", "D:/o/x.csv", ("name", "osu!.exe"), 60)
        self.assertEqual(a[:2], ["--process_name", "osu!.exe"])
        self.assertEqual(a[-3:], ["--timed", "60", "--terminate_after_timed"])
        self.assertEqual(pm_client.presentmon_args("s", "x.csv", ("pid", 99), 0)[:2], ["--process_id", "99"])
        self.assertEqual(pm_client.presentmon_args("s", "x.csv", ("pid", 99), 0)[-2:-1], ["1"], "at least 1 s")

    def test_a_target_is_a_pid_or_an_exe_name_never_an_option_or_path(self):
        for bad in (("cmd", "calc"), ("name", "--output_file"), ("name", "C:/x/osu.exe"), ("name", "osu"), ("pid", "1; calc")):
            with self.assertRaises(ValueError, msg=bad):
                pm_client.presentmon_args("s", "x.csv", bad, 5)

    def test_off_mode_starts_nothing(self):
        svc = pm_client.Service("off", "unused")
        cap = svc.start("osurs-bench-1", "x.csv", ("pid", 4), 3)
        self.assertEqual(cap.communicate(), ("", None))
        cap.kill()

    def test_a_missing_presentmon_is_an_error_not_a_hang(self):
        svc = pm_client.Service("direct", os.path.join(tempfile.gettempdir(), "no-such-presentmon.exe"))
        with self.assertRaises(pm_client.PresentMonError):
            svc.start("s", os.path.join(tempfile.gettempdir(), "x.csv"), ("pid", 4), 3)

    def test_a_presentmon_that_refuses_to_start_raises_with_its_text(self):
        with tempfile.TemporaryDirectory() as d:
            fake = os.path.join(d, "fake.cmd")
            with open(fake, "w") as f:
                f.write("@echo error: access denied\r\n@exit /b 7\r\n")
            svc = pm_client.Service("direct", fake, settle=10)
            with self.assertRaises(pm_client.PresentMonError) as cm:
                svc.start("s", os.path.join(d, "x.csv"), ("pid", 4), 3)
            self.assertIn("code 7", str(cm.exception))
            self.assertIn("access denied", str(cm.exception))

    def test_a_presentmon_that_does_not_end_is_stopped_within_the_timeout(self):
        """Every wait is bounded: a hung PresentMon is stopped (Ctrl+Break, then kill) and communicate() returns."""
        with tempfile.TemporaryDirectory() as d:
            fake = os.path.join(d, "hang.py")
            with open(fake, "w") as f:
                f.write("import time\ntime.sleep(300)\n")
            popen = subprocess.Popen([sys.executable, fake], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                     creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
            t0 = time.time()
            text, _ = pm_client.DirectCapture(popen).communicate(timeout=4)
            self.assertLess(time.time() - t0, 15)
            self.assertIsNotNone(popen.poll(), "the hung child must be gone")
            self.assertTrue(text)


class AdministratorRefusal(unittest.TestCase):
    def test_choose_mode_refuses_when_not_elevated(self):
        with mock.patch.object(pm_client, "is_admin", return_value=False):
            for mode in ("auto", "direct"):
                with self.assertRaises(pm_client.PresentMonError) as cm:
                    pm_client.choose_mode(mode)
                self.assertIn("run this from an administrator terminal", str(cm.exception))
            self.assertEqual(pm_client.choose_mode("off"), "off")
        with mock.patch.object(pm_client, "is_admin", return_value=True):
            self.assertEqual(pm_client.choose_mode("auto"), "direct")

    def test_the_command_line_refuses_before_starting_anything(self):
        if pm_client.is_admin():
            self.skipTest("this shell is elevated")
        r = subprocess.run([sys.executable, os.path.join(HERE, "run_bench.py"), "--scenario", "borderless", "--out",
                            os.path.join(tempfile.gettempdir(), "osu-rs-refusal-test")], capture_output=True, text=True, timeout=60)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("run this from an administrator terminal", r.stdout + r.stderr)
        self.assertNotIn("started pid", r.stdout + r.stderr)

    def test_a_task_mode_no_longer_exists(self):
        out = subprocess.run([sys.executable, os.path.join(HERE, "run_bench.py"), "--presentmon-mode", "task"], capture_output=True, text=True, timeout=60)
        self.assertNotEqual(out.returncode, 0)
        self.assertIn("invalid choice", out.stderr)


class FakeProc:
    def __init__(self):
        self.stdout = iter(())


class FakeClient:
    """Records what the launch does and in which order."""
    events = None

    def __init__(self, *a, resume=True, **kw):
        self.events.append(("client created", resume))
        self.pid, self.proc, self.lineage = 4242, FakeProc(), mock.Mock(report=lambda: {})
        self.t = None

    def resume(self):
        self.events.append("client resumed")
        self.t = time.perf_counter()

    def creation_perf(self):
        return self.t

    def alive(self):
        return True

    def pids(self):
        return {self.pid}

    def windows(self):
        return []

    def exit_text(self):
        return "fake"

    def stop(self):
        return []


class LaunchArming(unittest.TestCase):
    """Finding: run_launch resumed the client and only then armed stdout reading and pixel sampling, and the capture was
    started after the client, so a fast launch was timed late. Now: PresentMon, then a suspended client, then the monitor,
    then the resume."""

    def run_launch(self, name):
        import run_bench as rb
        events = []
        FakeClient.events = events

        class FakeThread:
            def __init__(self, target=None, daemon=None, **kw):
                self.target = target

            def start(self):
                events.append("stdout reader armed")

        args = mock.Mock(startup_timeout=0.3, uncapped_pair=False, _registry=None, _pm=mock.Mock(mode="direct"), _pc={}, osu_rs="osu-rs.exe",
                         lazer_dir="V:/lazer", stable="C:/s/osu!.exe")
        sc = {"window_mode": "borderless", "cap": "unlimited", "kind": "launch", "id": "launch-warm"}
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(rb, "prepare_client", return_value=(["x.exe"], d, {}, {}, None)), \
                mock.patch.object(rb, "setup_record", return_value={}), \
                mock.patch.object(rb, "Client", FakeClient), \
                mock.patch.object(rb, "start_capture", side_effect=lambda *a, **k: events.append(("capture started", k.get("target"))) or "pm"), \
                mock.patch.object(rb, "finish_capture", return_value=""), \
                mock.patch.object(rb, "window_covers_desktop", side_effect=lambda c: events.append("pixel sample") or True), \
                mock.patch.object(rb, "screen_lit_fraction", return_value=0.0), \
                mock.patch.object(rb.threading, "Thread", FakeThread), \
                mock.patch.object(rb, "restore_ini"):
            with self.assertRaises(rb.Skip):  # no menu line / never lit before the (short) timeout
                rb.run_launch(name, args, sc, d, 1)
        return events

    def test_osu_rs_stdout_reader_is_armed_before_the_client_resumes(self):
        ev = self.run_launch("osu-rs")
        names = [e if isinstance(e, str) else e[0] for e in ev]
        self.assertEqual(names[:4], ["capture started", "client created", "stdout reader armed", "client resumed"], ev)
        self.assertEqual(ev[1], ("client created", False), "the client is created suspended")
        self.assertEqual(ev[0][1], ("name", "osu-rs.exe"), "capture follows the exe name: there is no pid yet")

    def test_pixel_sampling_starts_after_resume_with_nothing_in_between_and_capture_comes_first(self):
        ev = self.run_launch("lazer")
        names = [e if isinstance(e, str) else e[0] for e in ev]
        self.assertEqual(names[:3], ["capture started", "client created", "client resumed"], ev)
        self.assertEqual(names[3], "pixel sample", "the first statement after the resume is the sampler loop")
        self.assertEqual(ev[0][1], ("name", "osu!.exe"))

    def test_launch_time_starts_at_the_resume_not_at_creation(self):
        import run_bench as rb
        with mock.patch.object(rb.proctree, "Job") as job:
            job.return_value.spawn.return_value = mock.Mock(pid=1)
            with mock.patch.object(rb.proctree, "Lineage") as lin:
                lin.return_value.members = {1: {"created": 0}}
                c = rb.Client(["x"], ".", {}, None, None, resume=False)
                t0 = time.perf_counter()
                time.sleep(0.05)
                with mock.patch.object(rb.proctree.Job, "resume"):
                    c.resume()
                self.assertGreaterEqual(c.creation_perf(), t0 + 0.04)
                job.return_value.spawn.assert_called_once()
                self.assertIs(job.return_value.spawn.call_args.kwargs["resume"], False)


class SuspendedStartIsReal(unittest.TestCase):
    """A real child: nothing of it runs (and prints) until resume(); the reader armed before the resume sees the line, and the
    launch clock starts at the resume."""

    def test_nothing_runs_before_resume_and_the_armed_reader_gets_the_line(self):
        import run_bench as rb
        code = "print('startup: interactive main menu 321 ms after process start', flush=True); import time; time.sleep(30)"
        client = rb.Client([sys.executable, "-c", code], ".", os.environ.copy(), subprocess.PIPE, subprocess.STDOUT, text=True, resume=False)
        try:
            marks = {}
            rb.arm_menu_reader(client, marks)
            time.sleep(1.0)
            self.assertEqual(marks, {}, "a suspended process has run nothing")
            self.assertIsNone(client.t_resume)
            t_before = time.perf_counter()
            client.resume()
            deadline = time.time() + 20
            while time.time() < deadline and "menu" not in marks:
                time.sleep(0.02)
            self.assertIn("menu", marks)
            self.assertEqual(marks["game_ms"], "321")
            self.assertGreaterEqual(client.creation_perf(), t_before)
            self.assertLess(marks["menu"] - client.creation_perf(), 15)
        finally:
            client.stop()


class RunAllScript(unittest.TestCase):
    PS1 = os.path.join(HERE, "run-all.ps1")

    def ps(self, *args):
        return subprocess.run([PS, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", self.PS1, *args], capture_output=True, text=True, timeout=120)

    @unittest.skipUnless(PS, "needs Windows PowerShell")
    def test_it_refuses_outside_an_administrator_terminal_and_changes_nothing(self):
        if pm_client.is_admin():
            self.skipTest("this shell is elevated")
        r = self.ps()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("run this from an administrator terminal", r.stdout + r.stderr)

    @unittest.skipUnless(PS, "needs Windows PowerShell")
    def test_old_install_cleanup_removes_a_link_as_a_link_and_never_its_target(self):
        base = tempfile.mkdtemp(prefix="osu-rs-cleanup-test-")
        try:
            home, victim = os.path.join(base, "home"), os.path.join(base, "victim")
            os.makedirs(os.path.join(home, "sub"))
            os.makedirs(victim)
            keep = os.path.join(victim, "keep.txt")
            with open(keep, "w") as f:
                f.write("must survive")
            with open(os.path.join(home, "sub", "a.txt"), "w") as f:
                f.write("x")
            subprocess.run(["cmd", "/c", "mklink", "/J", os.path.join(home, "csv"), victim], capture_output=True, check=True)
            r = self.ps("-SelfTestRemove", home)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertFalse(os.path.exists(home), "the old folder is gone")
            self.assertTrue(os.path.isfile(keep), "the junction's target must be left alone")
            r = self.ps("-SelfTestRemove", victim.replace(base, os.environ.get("SystemRoot", "C:\Windows")))
            self.assertNotEqual(r.returncode, 0, "the hook refuses paths outside %TEMP%")
        finally:
            shutil.rmtree(base, ignore_errors=True)

    @unittest.skipUnless(PS, "needs Windows PowerShell")
    def test_plan_with_stable_in_exclusive_skips_stable_in_the_borderless_scenarios(self):
        r = self.ps("-PlanOnly", "-StableLayout", "exclusive", "-RamMap", "")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        out = r.stdout
        self.assertRegex(out, r"scenario exclusive .*clients osu-rs,lazer,stable")
        self.assertRegex(out, r"scenario borderless .*clients osu-rs,lazer\b(?!,)")
        self.assertIn("stable skipped", out)
        self.assertIn("cold launch not run", out)
        self.assertIn("bench_chart.py", out)
        self.assertNotIn("--cold-cmd", out)
        self.assertLess(out.index("scenario exclusive"), out.index("scenario borderless"))

    @unittest.skipUnless(PS, "needs Windows PowerShell")
    def test_plan_with_stable_in_borderless_and_rammap_found(self):
        r = self.ps("-PlanOnly", "-StableLayout", "borderless", "-RamMap", sys.executable)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        out = r.stdout
        self.assertRegex(out, r"scenario borderless .*clients osu-rs,lazer,stable")
        self.assertRegex(out, r"scenario exclusive .*clients osu-rs,lazer\b(?!,)")
        self.assertRegex(out, r"launch warm .*clients osu-rs,lazer,stable")
        self.assertIn("--cold-cmd", out)
        self.assertLess(out.index("scenario borderless"), out.index("scenario exclusive"))


if __name__ == "__main__":
    unittest.main()
