"""Focused tests for tools/make-pack.py packaging (flat Windows/Linux layout and the macOS .app bundle).
Run: python3 -I tools/test_make_pack.py
"""
import importlib.machinery
import importlib.util
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
SCRIPT = HERE / "make-pack.py"

_spec = importlib.util.spec_from_file_location("make_pack", SCRIPT, loader=importlib.machinery.SourceFileLoader("make_pack", str(SCRIPT)))
make_pack = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(make_pack)

VERSION = "2026.1213.1-beta"
MAC_OK = sys.platform == "darwin" and shutil.which("codesign") is not None


class PureRelease(unittest.TestCase):
    def test_downloads_are_invisible_to_practice_updater(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
        publish = next(line for line in workflow.splitlines() if "gh release create" in line)
        for asset in ("setup.exe", "portable.zip", "linux.zip", "macos.zip"):
            self.assertIn("/osu-pure-" + asset, publish)
            self.assertNotIn("/osu-rs-" + asset, publish)

    def test_separate_windows_installation(self):
        setup = (HERE / "installer/osu-rs.iss").read_text(encoding="utf-8")
        self.assertNotIn("6C1E3F2A-8B5D-4E7A-9C2F-0D4B7A1E5F93", setup)
        self.assertIn(r"DefaultDirName={localappdata}\Programs\osu-pure", setup)
        self.assertIn(r"{userdesktop}\osu-pure", setup)
        self.assertNotIn("osu-rs.os", setup)


def licences() -> dict[str, bytes]:
    return {p.name: p.read_bytes() for p in sorted((ROOT / "LICENSES").iterdir()) if p.is_file()}


class DefaultCpu(unittest.TestCase):
    def test_darwin_uses_rust_target_baseline(self):
        self.assertEqual(make_pack.default_cpu("darwin"), "default")

    def test_other_platforms_are_x86_64_v2(self):
        self.assertEqual(make_pack.default_cpu("linux"), "x86-64-v2")
        self.assertEqual(make_pack.default_cpu("win32"), "x86-64-v2")


class BuildEnvironment(unittest.TestCase):
    def test_target_override_wins_even_on_the_windows_development_pc(self):
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": "my build"}), mock.patch.object(make_pack, "IS_WINDOWS", True):
            self.assertEqual(make_pack.default_target_dir(), Path("my build"))

    def test_windows_build_slot_only_when_the_drive_exists(self):
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": ""}), mock.patch.object(make_pack, "IS_WINDOWS", True):
            with mock.patch.object(Path, "is_dir", return_value=True):
                self.assertEqual(make_pack.default_target_dir(), Path("V:/cargo-target/osu-rs-w6"))
            with mock.patch.object(Path, "is_dir", return_value=False):
                self.assertEqual(make_pack.default_target_dir(), ROOT / "target")

    def test_build_removes_inherited_cpu_flags_and_stale_version(self):
        flags = {"RUSTFLAGS": "-C target-cpu=native", "CARGO_ENCODED_RUSTFLAGS": "-C\x1ftarget-cpu=native",
                 "RUSTC_WRAPPER": "", "OSU_RS_VERSION": VERSION}
        with mock.patch.dict(os.environ, flags), mock.patch.object(make_pack, "IS_WINDOWS", True), \
             mock.patch.object(shutil, "which", return_value="sccache"), mock.patch.object(Path, "is_file", return_value=True), \
             mock.patch.object(subprocess, "run") as run:
            target = Path("relative dir")
            exe = make_pack.build(target, "x86-64-v2", None)
            args, kw = run.call_args
            self.assertEqual(kw["cwd"], ROOT)
            self.assertIn("--locked", args[0])
            self.assertEqual(args[0][args[0].index("--bin") + 1], "osu-pure")
            env = kw["env"]
            self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", env)
            self.assertNotIn("OSU_RS_VERSION", env)
            self.assertEqual(env["RUSTC_WRAPPER"], "")
            self.assertEqual(env["RUSTFLAGS"], "-C target-cpu=x86-64-v2")
            self.assertEqual(Path(env["CARGO_TARGET_DIR"]), target.resolve())
            self.assertEqual(exe, target.resolve() / "release" / "osu-pure.exe")
            make_pack.build(target, "default", VERSION)
            env = run.call_args.kwargs["env"]
            self.assertEqual(env["RUSTFLAGS"], "")
            self.assertEqual(env["OSU_RS_VERSION"], VERSION)


class MacosPlist(unittest.TestCase):
    def test_bundle_keys_and_versions(self):
        plist = make_pack.macos_info_plist(VERSION)
        self.assertEqual(plist["CFBundleIdentifier"], "org.nevihub.osu-pure")
        self.assertEqual(plist["CFBundleExecutable"], "osu-pure")
        self.assertEqual(plist["CFBundlePackageType"], "APPL")
        self.assertIs(plist["NSHighResolutionCapable"], True)
        self.assertEqual(plist["CFBundleShortVersionString"], "2026.1213.1")
        self.assertEqual(plist["CFBundleVersion"], "2026.1213.1")

    def test_plain_and_missing_versions(self):
        self.assertEqual(make_pack.macos_versions("2026.1213.1"), ("2026.1213.1", "2026.1213.1"))
        self.assertEqual(make_pack.macos_versions(None), ("0.0.0", "0.0.0"))


class FlatLayout(unittest.TestCase):
    @unittest.skipIf(os.name == "nt", "Windows cannot preserve POSIX executable bits")
    def test_linux_layout_and_zip(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            fake = td / "osu-app"
            fake.write_bytes(b"fake binary")
            out = td / "out"
            out.mkdir()
            with mock.patch.object(make_pack, "IS_WINDOWS", False), mock.patch.object(make_pack, "BINARY_NAME", "osu-pure"):
                staged = make_pack.stage_flat(out, fake)
            self.assertEqual(staged, out)
            names = sorted(p.relative_to(out).as_posix() for p in out.rglob("*") if p.is_file())
            expected = ["LICENSE", "README.txt", "osu-pure"] + [f"LICENSES/{n}" for n in licences()]
            self.assertEqual(names, sorted(expected))
            self.assertEqual(os.stat(out / "osu-pure").st_mode & 0o777, 0o755)
            self.assertEqual((out / "LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
            self.assertIn("~/.local/share/osu-rs-pure", (out / "README.txt").read_text(encoding="utf-8"))
            z = td / "flat.zip"
            make_pack.write_zip(z, out, out)
            with zipfile.ZipFile(z) as zf:
                self.assertEqual(sorted(zf.namelist()), sorted(expected))
                mode = zf.getinfo("osu-pure").external_attr >> 16
            self.assertEqual(mode & 0o777, 0o755)

    def test_windows_exe_and_readme(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            exe = root / "osu-app.exe"
            exe.write_bytes(b"test executable")
            out = root / "out"
            out.mkdir()
            with mock.patch.object(make_pack, "IS_WINDOWS", True), mock.patch.object(make_pack, "BINARY_NAME", "osu-pure.exe"):
                make_pack.stage_flat(out, exe)
            with self.assertRaises(SystemExit):
                make_pack.write_zip(out / "portable.zip", out, out)
            make_pack.write_zip(root / "portable.zip", out, out)
            with zipfile.ZipFile(root / "portable.zip") as zf:
                self.assertEqual(zf.read("osu-pure.exe"), exe.read_bytes())
                self.assertEqual(zf.read("README.txt"), make_pack.README.replace("\n", "\r\n").encode())


@unittest.skipUnless(MAC_OK, "needs macOS and codesign")
class MacosApp(unittest.TestCase):
    def fake_exe(self, td: Path, arch="arm64") -> Path:
        fake = td / "osu-app"
        subprocess.run(["cc", "-arch", arch, "-x", "c", "-", "-o", str(fake)],
                       input=b"int main(void) { return 0; }", check=True)
        return fake

    def test_rejects_intel_only_binary_before_staging(self):
        with tempfile.TemporaryDirectory() as td:
            out = Path(td)
            with self.assertRaisesRegex(SystemExit, "arm64"):
                make_pack.build_macos_app(out, self.fake_exe(out, "x86_64"), VERSION)
            self.assertFalse((out / "osu-pure.app").exists())

    def expected_bundle_files(self, app: Path) -> list[str]:
        files = [
            "osu-pure.app/Contents/Info.plist",
            "osu-pure.app/Contents/MacOS/osu-pure",
            "osu-pure.app/Contents/Resources/LICENSE",
            "osu-pure.app/Contents/Resources/osu-pure.icns",
            "osu-pure.app/Contents/Resources/README.txt",
        ] + [f"osu-pure.app/Contents/Resources/LICENSES/{n}" for n in licences()]
        files.append("osu-pure.app/Contents/_CodeSignature/CodeResources")
        return sorted(files)

    def test_build_bundle_signs_and_leaves_other_files_alone(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            out = td / "out"
            out.mkdir(parents=True)
            (out / "keep.txt").write_text("keep me", encoding="utf-8")
            app = make_pack.build_macos_app(out, self.fake_exe(td), VERSION)
            self.assertEqual(app, out / "osu-pure.app")
            self.assertEqual((out / "keep.txt").read_text(encoding="utf-8"), "keep me")
            with self.assertRaises(SystemExit):
                make_pack.build_macos_app(out, self.fake_exe(td), VERSION)
            got = sorted(p.relative_to(out).as_posix() for p in app.rglob("*") if p.is_file())
            self.assertEqual(got, self.expected_bundle_files(app))
            self.assertEqual(os.stat(app / "Contents/MacOS/osu-pure").st_mode & 0o777, 0o755)
            with open(app / "Contents/Info.plist", "rb") as f:
                plist = plistlib.load(f)
            self.assertEqual(plist["CFBundleIdentifier"], "org.nevihub.osu-pure")
            self.assertEqual(plist["CFBundleShortVersionString"], "2026.1213.1")
            self.assertEqual(plist["CFBundleVersion"], "2026.1213.1")
            self.assertIs(plist["NSHighResolutionCapable"], True)
            resources = app / "Contents/Resources"
            self.assertEqual((resources / "LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
            self.assertEqual({p.name: p.read_bytes() for p in (resources / "LICENSES").iterdir() if p.is_file()}, licences())
            readme = (resources / "README.txt").read_text(encoding="utf-8")
            self.assertIn("~/Library/Application Support/osu-rs-pure", readme)
            self.assertIn("Privacy & Security", readme)
            self.assertTrue((resources / plist["CFBundleIconFile"]).read_bytes().startswith(b"icns"))
            verify = subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], capture_output=True, text=True)
            self.assertEqual(verify.returncode, 0, verify.stderr)
            shown = subprocess.run(["codesign", "-d", "--verbose=2", str(app)], capture_output=True, text=True)
            self.assertIn("Signature=adhoc", shown.stderr)
            self.assertIn("Identifier=org.nevihub.osu-pure", shown.stderr)

    def test_cli_zip_top_level_mode_and_extraction(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            out = td / "out"
            out.mkdir()
            (out / "keep.txt").write_text("keep me", encoding="utf-8")
            z = td / "rel" / "osu-pure-macos.zip"
            run = subprocess.run(
                [sys.executable, str(SCRIPT), str(out), "--exe", str(self.fake_exe(td)), "--version", VERSION, "--zip", str(z)],
                cwd=ROOT, capture_output=True, text=True, check=False,
            )
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn("osu-pure.app/Contents/MacOS/osu-pure", run.stdout)
            self.assertEqual((out / "keep.txt").read_text(encoding="utf-8"), "keep me")
            with zipfile.ZipFile(z) as zf:
                names = sorted(zf.namelist())
                self.assertEqual(names, self.expected_bundle_files(out / "osu-pure.app"))
                self.assertTrue(all(n.startswith("osu-pure.app/") for n in names))
                self.assertNotIn("keep.txt", names)
                mode = zf.getinfo("osu-pure.app/Contents/MacOS/osu-pure").external_attr >> 16
            self.assertEqual(mode & 0o777, 0o755)
            unzip = shutil.which("unzip")
            if unzip:
                dest = td / "extracted"
                subprocess.run([unzip, "-q", str(z), "-d", str(dest)], check=True)
                extracted = dest / "osu-pure.app"
                self.assertEqual(os.stat(extracted / "Contents/MacOS/osu-pure").st_mode & 0o777, 0o755)
                verify = subprocess.run(["codesign", "--verify", "--deep", "--strict", str(extracted)], capture_output=True, text=True)
                self.assertEqual(verify.returncode, 0, verify.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
