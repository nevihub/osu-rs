"""Builds the release package: a folder with the binary (osu-rs.exe on Windows, osu-rs on Linux), README.txt and the
licences, and nothing of ppy's. On macOS the folder holds an app bundle instead: `osu-rs.app/Contents/MacOS/osu-rs`
with `Info.plist` in `Contents` and the licences and README in `Contents/Resources`.

    python tools/make-pack.py <out-dir> --version 2026.1206.1-beta [--cpu x86-64-v2] [--target-dir DIR] [--exe PATH]
                              [--zip <portable zip path>] [--installer DIR]

The exe is built with a portable processor target (default x86-64-v2: SSE4.2, any x86-64 PC from 2009 on; on macOS
Rust's target default for Apple Silicon) instead
of the `target-cpu=native` that `.cargo/config.toml` sets for everyday builds. RUSTFLAGS overrides that setting, so
the dev builds are untouched. Use a build folder of its own (`--target-dir`): the flags change every compiled crate.
`--exe` skips the build and packs a finished exe.

`--version` is the release's tag (`YYYY.MMDD.N[-beta]`, the same text as the GitHub release's tag). It is stamped into the exe at build
time through the `OSU_RS_VERSION` environment variable, which the game reads with `option_env!` (crates/osu-update/src/version.rs). An exe
built without it is a "dev" build: it never checks for updates. With `--exe` the stamp is whatever that exe was built with, so build
it with `OSU_RS_VERSION` set. Without `--version` this script makes an unstamped package and says so.

`--zip` also writes the portable zip (the release's `osu-rs-portable.zip` on Windows, `osu-rs-linux.zip` on Linux,
`osu-rs-macos.zip` on macOS, with `osu-rs.app` at the top level; the binary is chmodded 0755 first, so the zip
records that mode). On macOS the bundle is ad-hoc signed (`codesign -s -`, no Developer ID, no notarization) and
verified (`codesign --verify --deep --strict`) before zipping. `--installer` runs Inno Setup (`ISCC.exe`) on
tools/installer/osu-rs.iss and writes `osu-rs-setup.exe` into that folder. Upload all to the release: the game downloads
`osu-rs-setup.exe` (installed copy on Windows) or the portable zip (portable copy on any platform), and checks the file against
the SHA-256 `digest` that GitHub shows for each asset. `--installer` is Windows-only and the script refuses it elsewhere.

Not in the package, on purpose: `.assets`, `reference/` and any ppy font, texture or sound. The game extracts
lazer's resources from the player's install or the public NuGet packages. The player's library stays read-only.
"""

from __future__ import annotations

import argparse
import os
import plistlib
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

IS_WINDOWS = sys.platform == "win32"
IS_MACOS = sys.platform == "darwin"
BINARY_NAME = "osu-rs.exe" if IS_WINDOWS else "osu-rs"
MACOS_APP_NAME = "osu-rs.app"
MACOS_BUNDLE_ID = "org.nevihub.osu-rs"

README = """osu-rs

An offline practice client for osu!standard. Your lazer maps and skins stay read-only.
On the first launch, osu-rs reads resources from lazer or downloads the public resource
packages from NuGet if it cannot find an installation. No lazer files are bundled.
Set OSU_RS_LAZER_DIR to the folder containing osu.Game.Resources.dll to use a custom install.

This release checks GitHub for updates at startup. You can disable automatic checks
in Settings > General > Updates. The LICENSE file and LICENSES folder accompany this file.
"""

README_LINUX = README + """
Extract the zip, then run ./osu-rs. Your data lives in ~/.local/share/osu-rs
(or $XDG_DATA_HOME/osu-rs when configured).

On Debian or Ubuntu, install the packages for your display and sound system:
- Vulkan: libvulkan1 and mesa-vulkan-drivers or your GPU vendor's Vulkan driver
- Sound: libasound2t64 (ALSA), plus pipewire-alsa for PipeWire
- X11: libxkbcommon-x11-0 and libxcb-xkb1. Wayland also requires libxkbcommon0.
"""

README_MACOS = README + """
Extract osu-rs.app on an Apple Silicon Mac and move it to a writable folder such as
~/Applications before opening it. The updater replaces the whole bundle in this folder.
The app is ad-hoc signed, without an Apple Developer ID or notarization. If macOS blocks
the first launch, review the application in System Settings > Privacy & Security.
Your settings live in ~/Library/Application Support/osu-rs.
"""

VERSION_RE = re.compile(r"^\d{4}\.\d{4}\.\d+(-[A-Za-z0-9]+)?$")


def build(target_dir: Path, cpu: str, version: str | None) -> Path:
    # Cargo runs in ROOT, while a relative --target-dir is relative to the caller.
    target_dir = target_dir.resolve()
    env = dict(os.environ)
    if version:
        env["OSU_RS_VERSION"] = version
    else:
        env.pop("OSU_RS_VERSION", None)
    # Empty overrides the repo's native flag without stripping the crypto features
    # required by ring on aarch64-apple-darwin, as target-cpu=generic does.
    # Encoded flags otherwise take precedence and can leak a local target-cpu=native into the package.
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["RUSTFLAGS"] = "" if cpu == "default" else f"-C target-cpu={cpu}"
    env["CARGO_TARGET_DIR"] = str(target_dir)
    if IS_WINDOWS and "RUSTC_WRAPPER" not in env and shutil.which("sccache"):
        env["RUSTC_WRAPPER"] = "sccache"
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "osu-app", "--bin", "osu-app"], cwd=ROOT, env=env, check=True)
    exe = target_dir / "release" / ("osu-app.exe" if IS_WINDOWS else "osu-app")
    if not exe.is_file():
        sys.exit(f"error: {exe} was not built")
    return exe


def default_cpu(platform: str | None = None) -> str:
    """Use Rust's default target on macOS and x86-64-v2 on Windows and Linux."""
    return "default" if (platform or sys.platform) == "darwin" else "x86-64-v2"


def default_target_dir() -> Path:
    if os.environ.get("CARGO_TARGET_DIR"):
        return Path(os.environ["CARGO_TARGET_DIR"])
    if IS_WINDOWS and Path("V:/").is_dir():
        return Path("V:/cargo-target/osu-rs-w6")
    return ROOT / "target"


def _ignore_stray(_dir: str, names: list[str]) -> list[str]:
    return [n for n in names if n in ("__pycache__", ".DS_Store") or n.endswith(".pyc")]


def macos_versions(version: str | None) -> tuple[str, str]:
    """Use a numeric marketing version and build number even for beta tags."""
    if not version:
        return "0.0.0", "0.0.0"
    numeric = version.partition("-")[0]
    return numeric, numeric


def macos_info_plist(version: str | None) -> dict:
    short, build_number = macos_versions(version)
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleExecutable": "osu-rs",
        "CFBundleIdentifier": MACOS_BUNDLE_ID,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "osu-rs",
        "CFBundleIconFile": "osu-rs.icns",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": short,
        "CFBundleVersion": build_number,
        "NSHighResolutionCapable": True,
    }


def stage_flat(out: Path, exe: Path) -> Path:
    """Windows/Linux layout: binary, LICENSE, LICENSES/ and README.txt side by side in `out`."""
    shutil.copyfile(exe, out / BINARY_NAME)
    if not IS_WINDOWS:
        (out / BINARY_NAME).chmod(0o755)  # copyfile does not keep the mode; the zip (and the run) need it executable
    shutil.copyfile(ROOT / "LICENSE", out / "LICENSE")
    shutil.copytree(ROOT / "LICENSES", out / "LICENSES", dirs_exist_ok=True, ignore=_ignore_stray)
    readme = README.replace("\n", "\r\n") if IS_WINDOWS else README_LINUX
    (out / "README.txt").write_bytes(readme.encode("utf-8"))
    return out


def build_macos_app(out: Path, exe: Path, version: str | None) -> Path:
    """macOS layout: `out/osu-rs.app` (Info.plist, MacOS/osu-rs, licences + README in Resources), ad-hoc signed.

    Refuse to overwrite an existing app. Sibling files stay outside the zip.
    """
    app = out / MACOS_APP_NAME
    if app.exists() or app.is_symlink():
        sys.exit(f"error: {app} already exists; choose a fresh output directory")
    if subprocess.run(["/usr/bin/lipo", "-verify_arch", "arm64", str(exe)]).returncode:
        sys.exit(f"error: {exe} must contain an arm64 build for Apple Silicon")
    macos_dir = app / "Contents" / "MacOS"
    resources = app / "Contents" / "Resources"
    macos_dir.mkdir(parents=True)
    resources.mkdir(parents=True)
    binary = macos_dir / "osu-rs"
    shutil.copyfile(exe, binary)
    binary.chmod(0o755)  # copyfile does not keep the mode; the zip (and the run) need it executable
    shutil.copyfile(ROOT / "LICENSE", resources / "LICENSE")
    shutil.copytree(ROOT / "LICENSES", resources / "LICENSES", ignore=_ignore_stray)
    (resources / "README.txt").write_text(README_MACOS, encoding="utf-8")
    subprocess.run(["/usr/bin/sips", "-s", "format", "icns", str(ROOT / "docs/brand/logo.png"),
                    "--out", str(resources / "osu-rs.icns")], check=True, stdout=subprocess.DEVNULL)
    with open(app / "Contents" / "Info.plist", "wb") as f:
        plistlib.dump(macos_info_plist(version), f, sort_keys=True)
    # Sign last: signing seals Info.plist and Resources, so nothing in the bundle may change after this.
    subprocess.run(["codesign", "--force", "-s", "-", str(app)], check=True)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True)
    return app


def write_zip(zip_path: Path, staged: Path, base: Path) -> None:
    """Zip everything under `staged`, named relative to `base` (for macOS that puts osu-rs.app at the top level
    and keeps whatever else sits in the out folder out of the zip). File modes ride along in the zip entries."""
    if zip_path.resolve().is_relative_to(staged.resolve()):
        sys.exit("error: put the zip outside the staged package")
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for f in sorted(staged.rglob("*")):
            if f.is_file():
                zf.write(f, f.relative_to(base).as_posix())


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    cpu_default = default_cpu()
    ap.add_argument("--cpu", default=cpu_default, help=f"rustc target-cpu for the package (default {cpu_default})")
    ap.add_argument("--target-dir", default=str(default_target_dir()), help="Cargo build folder (uses CARGO_TARGET_DIR, Windows V: slot w6 when available, or target/)")
    ap.add_argument("--exe", help="pack this exe instead of building one")
    ap.add_argument("--version", help="the release tag, YYYY.MMDD.N[-beta]: stamped into the exe (OSU_RS_VERSION) and the installer")
    zip_name = "osu-rs-macos.zip" if IS_MACOS else ("osu-rs-portable.zip" if IS_WINDOWS else "osu-rs-linux.zip")
    ap.add_argument("--zip", help=f"also write the portable zip here ({zip_name})")
    ap.add_argument("--installer", help="also build osu-rs-setup.exe with Inno Setup into this folder (Windows only)")
    a = ap.parse_args()
    if a.version and not VERSION_RE.match(a.version):
        sys.exit(f"error: --version {a.version!r} is not YYYY.MMDD.N[-beta]")
    if not a.version:
        print("warning: no --version: the exe is a dev build and will never check for updates", file=sys.stderr)
    if a.installer and not IS_WINDOWS:
        sys.exit(f"error: --installer builds a Windows installer with Inno Setup; it does not exist on {sys.platform}")

    exe = Path(a.exe) if a.exe else build(Path(a.target_dir), a.cpu, a.version)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    staged = build_macos_app(out, exe, a.version) if IS_MACOS else stage_flat(out, exe)
    total = sum(f.stat().st_size for f in staged.rglob("*") if f.is_file())
    files = sorted(str(f.relative_to(out)) for f in staged.rglob("*") if f.is_file())
    print(f"{len(files)} files, {total / 1e6:.1f} MB (target-cpu={'prebuilt exe' if a.exe else a.cpu})")
    print("\n".join(files))
    if a.zip:
        z = Path(a.zip)
        write_zip(z, staged, out)
        print(f"{z}: {z.stat().st_size / 1e6:.1f} MB")
    if a.installer:
        iscc = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "Inno Setup 6" / "ISCC.exe"
        if not iscc.is_file():
            iscc = Path(shutil.which("ISCC.exe") or "")
        if not iscc.is_file():
            sys.exit("error: ISCC.exe (Inno Setup 6) was not found")
        Path(a.installer).mkdir(parents=True, exist_ok=True)
        subprocess.run([str(iscc), f"/DSrc={out.resolve()}", f"/DAppVer={a.version or '0.0.0'}", f"/O{Path(a.installer).resolve()}", str(ROOT / "tools" / "installer" / "osu-rs.iss")], check=True)


if __name__ == "__main__":
    main()
