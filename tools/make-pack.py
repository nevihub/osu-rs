"""Builds the release package: a folder with osu-rs.exe, README.txt and the licences, and nothing of ppy's.

    python tools/make-pack.py <out-dir> [--cpu x86-64-v2] [--target-dir DIR] [--exe PATH]

The exe is built with a portable processor target (default x86-64-v2: SSE4.2, any x86-64 PC from 2009 on) instead
of the `target-cpu=native` that `.cargo/config.toml` sets for everyday builds. RUSTFLAGS overrides that setting, so
the dev builds are untouched. Use a build folder of its own (`--target-dir`): the flags change every compiled crate.
`--exe` skips the build and packs a finished exe.

Not in the package, on purpose: `.assets`, `reference/` and any ppy font, texture or sound. The game extracts
lazer's resources from the player's own lazer install on first launch and reads the player's lazer library
(`client.realm`) in place, so lazer must be installed on the target PC.
"""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

README = """osu-rs

A practice client for osu!standard. It needs osu!lazer installed on this PC and started once: osu-rs reads your
lazer maps and skins (read only) and copies lazer's fonts, pictures and sounds from your lazer install into
%LOCALAPPDATA%\\osu-rs on the first launch. None of lazer's files are inside this package.

If lazer is somewhere else, set OSU_RS_LAZER_DIR to the folder that holds osu.Game.Resources.dll.
Licences: LICENSE and the LICENSES folder.
"""


def build(target_dir: Path, cpu: str) -> Path:
    env = dict(os.environ)
    env["RUSTFLAGS"] = f"-C target-cpu={cpu}"
    env["CARGO_TARGET_DIR"] = str(target_dir)
    subprocess.run(["cargo", "build", "--release", "-p", "osu-app", "--bin", "osu-app"], cwd=ROOT, env=env, check=True)
    exe = target_dir / "release" / "osu-app.exe"
    if not exe.is_file():
        sys.exit(f"error: {exe} was not built")
    return exe


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--cpu", default="x86-64-v2", help="rustc target-cpu for the package (default x86-64-v2)")
    ap.add_argument("--target-dir", default="V:/cargo-target/osu-rs-w6", help="cargo build folder for the portable build (w6 is kept for packaging; workers use w1 to w5)")
    ap.add_argument("--exe", help="pack this exe instead of building one")
    a = ap.parse_args()

    exe = Path(a.exe) if a.exe else build(Path(a.target_dir), a.cpu)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(exe, out / "osu-rs.exe")
    shutil.copyfile(ROOT / "LICENSE", out / "LICENSE")
    shutil.copytree(ROOT / "LICENSES", out / "LICENSES", dirs_exist_ok=True)
    (out / "README.txt").write_text(README.replace("\n", "\r\n"), encoding="utf-8")
    total = sum(f.stat().st_size for f in out.rglob("*") if f.is_file())
    files = sorted(str(f.relative_to(out)) for f in out.rglob("*") if f.is_file())
    print(f"{len(files)} files, {total / 1e6:.1f} MB (target-cpu={'prebuilt exe' if a.exe else a.cpu})")
    print("\n".join(files))


if __name__ == "__main__":
    main()
