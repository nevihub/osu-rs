"""Builds the release package: a folder with the binary (osu-rs.exe on Windows, osu-rs on Linux), README.txt and the
licences, and nothing of ppy's.

    python tools/make-pack.py <out-dir> --version 2026.1206.1-beta [--cpu x86-64-v2] [--target-dir DIR] [--exe PATH]
                              [--zip <portable zip path>] [--installer DIR]

The exe is built with a portable processor target (default x86-64-v2: SSE4.2, any x86-64 PC from 2009 on) instead
of the `target-cpu=native` that `.cargo/config.toml` sets for everyday builds. RUSTFLAGS overrides that setting, so
the dev builds are untouched. Use a build folder of its own (`--target-dir`): the flags change every compiled crate.
`--exe` skips the build and packs a finished exe.

`--version` is the release's tag (`YYYY.MMDD.N[-beta]`, the same text as the GitHub release's tag). It is stamped into the exe at build
time through the `OSU_RS_VERSION` environment variable, which the game reads with `option_env!` (crates/osu-update/src/version.rs). An exe
built without it is a "dev" build: it never checks for updates. With `--exe` the stamp is whatever that exe was built with, so build
it with `OSU_RS_VERSION` set. Without `--version` this script makes an unstamped package and says so.

`--zip` also writes the portable zip (the release's `osu-rs-portable.zip` on Windows, `osu-rs-linux.zip` on Linux; the binary is
chmodded 0755 first, so the zip records that mode on Linux). `--installer` runs Inno Setup (`ISCC.exe`) on
tools/installer/osu-rs.iss and writes `osu-rs-setup.exe` into that folder. Upload all to the release: the game downloads
`osu-rs-setup.exe` (installed copy on Windows) or the portable zip (portable copy on either platform), and checks the file against
the SHA-256 `digest` that GitHub shows for each asset. `--installer` is Windows-only and the script refuses it elsewhere.

Not in the package, on purpose: `.assets`, `reference/` and any ppy font, texture or sound. The game extracts
lazer's resources from the player's own lazer install on first launch and reads the player's lazer library
(`client.realm`) in place, so lazer must be installed on the target PC.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

IS_WINDOWS = sys.platform == "win32"
BINARY_NAME = "osu-rs.exe" if IS_WINDOWS else "osu-rs"

README = """osu-rs

A practice client for osu!standard. It needs osu!lazer installed on this PC and started once: osu-rs reads your
lazer maps and skins (read only) and copies lazer's fonts, pictures and sounds from your lazer install into
%LOCALAPPDATA%\\osu-rs on the first launch. None of lazer's files are inside this package.

If lazer is somewhere else, set OSU_RS_LAZER_DIR to the folder that holds osu.Game.Resources.dll.
Licences: LICENSE and the LICENSES folder.

Updates: osu-rs looks on GitHub for a newer release when it starts and downloads it in the background (it sends only "osu-rs/<version>").
Turn it off under Settings > General > Updates > "Check for updates when osu-rs starts"; with it off, osu-rs makes no network request.
"""

README_LINUX = """osu-rs

A practice client for osu!standard. It needs osu!lazer installed on this PC and started once: osu-rs reads your
lazer maps and skins (read only) and copies lazer's fonts, pictures and sounds from your lazer install into
~/.local/share/osu-rs (or $XDG_DATA_HOME/osu-rs) on the first launch. None of lazer's files are inside this package.

If lazer is somewhere else, set OSU_RS_LAZER_DIR to the folder that holds osu.Game.Resources.dll.

System packages this binary needs (Debian/Ubuntu package names; equivalents on other distros):
- a Vulkan driver: libvulkan1 and a driver ICD, e.g. mesa-vulkan-drivers or your GPU vendor's Vulkan driver
- sound: libasound2t64 (ALSA); PipeWire works through its ALSA plugin (pipewire-alsa)
- keyboard/window on X11: libxkbcommon-x11-0 and libxcb-xkb1 (libxkbcommon0 is also used on Wayland)

Licences: LICENSE and the LICENSES folder.

Updates: osu-rs looks on GitHub for a newer release when it starts and downloads it in the background (it sends only "osu-rs/<version>").
Turn it off under Settings > General > Updates > "Check for updates when osu-rs starts"; with it off, osu-rs makes no network request.
"""

VERSION_RE = re.compile(r"^\d{4}\.\d{4}\.\d+(-[A-Za-z0-9]+)?$")


def build(target_dir: Path, cpu: str, version: str | None) -> Path:
    env = dict(os.environ)
    if version:
        env["OSU_RS_VERSION"] = version
    else:
        env.pop("OSU_RS_VERSION", None)
    env["RUSTFLAGS"] = f"-C target-cpu={cpu}"
    env["CARGO_TARGET_DIR"] = str(target_dir)
    subprocess.run(["cargo", "build", "--release", "-p", "osu-app", "--bin", "osu-app"], cwd=ROOT, env=env, check=True)
    exe = target_dir / "release" / ("osu-app.exe" if IS_WINDOWS else "osu-app")
    if not exe.is_file():
        sys.exit(f"error: {exe} was not built")
    return exe


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--cpu", default="x86-64-v2", help="rustc target-cpu for the package (default x86-64-v2)")
    default_target = "V:/cargo-target/osu-rs-w6" if IS_WINDOWS else (os.environ.get("CARGO_TARGET_DIR") or ROOT / "target")
    ap.add_argument("--target-dir", default=str(default_target), help="cargo build folder for the portable build (on Windows w6 is kept for packaging; workers use w1 to w5)")
    ap.add_argument("--exe", help="pack this exe instead of building one")
    ap.add_argument("--version", help="the release tag, YYYY.MMDD.N[-beta]: stamped into the exe (OSU_RS_VERSION) and the installer")
    ap.add_argument("--zip", help="also write the portable zip here (osu-rs-portable.zip on Windows, osu-rs-linux.zip on Linux)")
    ap.add_argument("--installer", help="also build osu-rs-setup.exe with Inno Setup into this folder (Windows only)")
    a = ap.parse_args()
    if a.version and not VERSION_RE.match(a.version):
        sys.exit(f"error: --version {a.version!r} is not YYYY.MMDD.N[-beta]")
    if not a.version:
        print("warning: no --version: the exe is a dev build and will never check for updates", file=sys.stderr)
    if a.installer and not IS_WINDOWS:
        sys.exit("error: --installer builds a Windows installer with Inno Setup; it does not exist on Linux")

    exe = Path(a.exe) if a.exe else build(Path(a.target_dir), a.cpu, a.version)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(exe, out / BINARY_NAME)
    if not IS_WINDOWS:
        (out / BINARY_NAME).chmod(0o755)  # copyfile does not keep the mode; the zip (and the run) need it executable
    shutil.copyfile(ROOT / "LICENSE", out / "LICENSE")
    shutil.copytree(ROOT / "LICENSES", out / "LICENSES", dirs_exist_ok=True)
    (out / "README.txt").write_text(README.replace("\n", "\r\n") if IS_WINDOWS else README_LINUX, encoding="utf-8")
    total = sum(f.stat().st_size for f in out.rglob("*") if f.is_file())
    files = sorted(str(f.relative_to(out)) for f in out.rglob("*") if f.is_file())
    print(f"{len(files)} files, {total / 1e6:.1f} MB (target-cpu={'prebuilt exe' if a.exe else a.cpu})")
    print("\n".join(files))
    if a.zip:
        z = Path(a.zip)
        z.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(z, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            for f in sorted(out.rglob("*")):
                if f.is_file():
                    zf.write(f, f.relative_to(out).as_posix())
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
