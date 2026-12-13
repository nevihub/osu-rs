"""Host defaults used by the maintainer scripts. No Cargo installation or V: drive needed."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "simulates Git Bash from a Unix host")
class CargoEnvironment(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="cargo env ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.shell = shutil.which("bash")
        shutil.copy(Path(__file__).with_name("cargo-env.sh"), self.root)

    def stub(self, name, output=""):
        stub = self.bin / name
        stub.write_text("#!/bin/sh\necho " + output + "\n")
        stub.chmod(0o755)

    def read(self, kernel="Darwin", **overrides):
        self.stub("uname", kernel)
        script = """
            set -eu
            ROOT="$PWD"
            source ./cargo-env.sh
            printf '%s\\n' "$IS_WINDOWS" "${RUSTC_WRAPPER-unset}"
            osu_rs_build_dir osu-rs-orch
        """
        result = subprocess.run([self.shell, "-c", script], cwd=self.root,
                                env={"PATH": str(self.bin), **overrides},
                                text=True, capture_output=True, check=True)
        return result.stdout.splitlines()

    def test_plain_checkout_without_the_maintainer_drive_or_cache(self):
        for kernel, windows in [("Darwin", "0"), ("Linux", "0"), ("MINGW64_NT-10.0", "1")]:
            with self.subTest(kernel=kernel):
                self.assertEqual(self.read(kernel), [windows, "unset", str(self.root / "target")])

    def test_windows_uses_the_slot_and_cache_only_when_available(self):
        self.stub("sccache")
        (self.root / "V:").mkdir()
        expected = ["1", "sccache", "V:/cargo-target/osu-rs-orch"]
        self.assertEqual(self.read("MSYS_NT-10.0"), expected)
        self.assertEqual(self.read(OS="Windows_NT"), expected)
        self.assertEqual(self.read("Linux"), ["0", "unset", str(self.root / "target")])

    def test_overrides_including_an_explicitly_disabled_wrapper(self):
        self.stub("sccache")
        (self.root / "V:").mkdir()
        for wrapper in ("", "another wrapper"):
            result = self.read("CYGWIN_NT", CARGO_TARGET_DIR="D:/custom target", RUSTC_WRAPPER=wrapper)
            self.assertEqual(result, ["1", wrapper, "D:/custom target"])


if __name__ == "__main__":
    unittest.main()
