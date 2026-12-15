"""Run the desktop copy and rollback paths against disposable binaries and a fake process list."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "simulates Git Bash from a Unix host")
class LocalInstall(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="local install ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        (self.root / "tools" / "orch").mkdir(parents=True)
        shutil.copy(Path(__file__).with_name("cargo-env.sh"), self.root / "tools" / "orch")
        self.script = Path(__file__).resolve().parents[1] / "install-local.sh"
        self.exe = self.root / "osu-rs.exe"
        self.prev = self.root / "osu-rs.prev.exe"
        self.exe.write_bytes(b"current")
        self.prev.write_bytes(b"previous")
        self.stub("git", 'pwd')
        self.stub("cargo", 'mkdir -p "$CARGO_TARGET_DIR/release"; printf %s "$BUILD" > "$CARGO_TARGET_DIR/release/osu-app.exe"')
        self.stub("tasklist", 'echo "INFO: No tasks are running"')

    def stub(self, name, body):
        path = self.root / name
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)

    def install(self, *args, build="new", success=True):
        result = subprocess.run(["bash", self.script, *args], cwd=self.root, text=True,
                                env={"PATH": f"{self.root}:/bin:/usr/bin", "BUILD": build},
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=10)
        self.assertEqual(result.returncode == 0, success, result.stdout)
        self.assertFalse(list(self.root.glob(".osu-rs.new.*")))
        return self.exe.read_bytes(), self.prev.read_bytes()

    def test_update_reinstall_and_rollback(self):
        self.assertEqual(self.install(), (b"new", b"current"))
        self.assertEqual(self.install(), (b"new", b"current"))
        self.assertEqual(self.install("--rollback"), (b"current", b"current"))
        self.assertEqual(self.install("--rollback"), (b"current", b"current"))
        self.assertEqual((self.root / "osu-rs.bad.exe").read_bytes(), b"new")

    def test_first_install_and_try(self):
        self.exe.unlink()
        self.assertEqual(self.install(), (b"new", b"previous"))
        self.assertEqual(self.install("--try", self.root, build="try"), (b"new", b"previous"))
        self.assertEqual((self.root / "osu-rs-try.exe").read_bytes(), b"try")

    def test_unknown_or_running_game_leaves_both_copies(self):
        for body in ("exit 1", "exit 0", 'echo "ERROR: unavailable"', 'echo "OSU-RS.EXE 123 Console"'):
            self.stub("tasklist", body)
            for args in ((), ("--rollback",)):
                with self.subTest(body=body, args=args):
                    self.assertEqual(self.install(*args, success=False), (b"current", b"previous"))

    def test_game_started_during_copy(self):
        self.stub("tasklist", 'if test -f checked; then echo "osu-rs.exe 123"; else touch checked; echo INFO; fi')
        self.assertEqual(self.install(success=False), (b"current", b"previous"))

    def test_empty_and_corrupt_copies_never_replace_the_game(self):
        self.assertEqual(self.install(build="", success=False), (b"current", b"previous"))
        self.stub("cp", 'printf bad > "$2"')
        self.assertEqual(self.install(success=False), (b"current", b"previous"))

    def test_failed_rename_keeps_both_copies(self):
        self.stub("mv", "exit 1")
        self.assertEqual(self.install(success=False), (b"current", b"previous"))


if __name__ == "__main__":
    unittest.main()
