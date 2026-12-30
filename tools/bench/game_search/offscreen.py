"""Time muted, offscreen osu-app runs and compare exact PNG output."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def main():
    exe, phase, reference = sys.argv[1:]
    data = Path(reference)
    assets = data.parent / ".assets/lazer"
    if not assets.is_dir():
        raise FileNotFoundError(assets)
    elapsed = 0.0
    for name, at in [("catmull", 9000), ("repeat_sliders", 6000), ("stacks", 4000)]:
        if phase != "check" and (phase == "train") != (name == "catmull"):
            continue
        with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
            base = Path(tmp)
            settings = base / "settings.json"
            settings.write_text('{"presentation":"lazer"}')
            image = base / "frame.png"
            env = dict(os.environ, OSU_RS_SETTINGS=str(settings), OSU_RS_ASSETS=str(assets),
                       OSU_RS_SKINS_DIR=str(base / "skins"), OSU_RS_DIAG_DIR=str(base / "logs"))
            cmd = [exe, "--mute", "--auto", "--skin", "Argon", "--osu", data / "maps" / f"{name}.osu",
                   "--png", image, "--at", str(at)]
            start = time.perf_counter()
            subprocess.run(cmd, env=env, cwd=base, stdout=sys.stderr, check=True, timeout=75)
            elapsed += time.perf_counter() - start
            frame = image.read_bytes()
            if not frame.startswith(b"\x89PNG\r\n\x1a\n") or not frame.endswith(b"IEND\xaeB`\x82"):
                raise ValueError("incomplete frame")
            if phase == "check":
                print(name, hashlib.sha256(frame).hexdigest())
    if phase != "check":
        print(elapsed * 1000)


if __name__ == "__main__":
    main()
