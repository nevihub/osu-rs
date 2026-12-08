"""Makes the two test skins of `tests/it/legacy_user_skin.rs` in `.assets/test-skins` (not in git): lazer's classic skin's pictures with
some left out or added, imported by the oracle as a user skin (`ui-tree player --skin-folder`) and read by `FolderSkin` on our side.

- `no-slider-pieces`: no `sliderb*`, no `sliderfollowcircle`: lazer's `SkinManager` falls back to the classic skin's, piece by piece.
- `old-spinner`: `spinner-background` and `spinner-metre` added (plain made-up pictures): `OsuLegacySkinTransformer` then builds a
  `LegacyOldStyleSpinner`, whose metre blinks with `RNG.NextBool`.

Run from the repo root:  python -I crates/osu-lazer/check/make_test_skins.py
"""
import os
import shutil
import sys

from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
SRC = os.path.join(ROOT, ".assets", "lazer-classic")
OUT = os.path.join(ROOT, ".assets", "test-skins")
INI = "[General]\nName: osu-rs test skin\nVersion: 2.7\nAllowSliderBallTint: 1\n"


def make(name, skip, add):
    d = os.path.join(OUT, name)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    for f in sorted(os.listdir(SRC)):
        if f.endswith(".png") and not any(f.startswith(s) for s in skip):
            shutil.copy(os.path.join(SRC, f), os.path.join(d, f))
    for f, img in add.items():
        img.save(os.path.join(d, f))
    with open(os.path.join(d, "skin.ini"), "w", newline="\n") as fh:
        fh.write(INI)
    print(name, len(os.listdir(d)), "files")


def gradient(w, h, rgb):
    im = Image.new("RGBA", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = (rgb[0] * x // w, rgb[1] * y // h, rgb[2], 255)
    return im


if not os.path.isdir(SRC):
    sys.exit("missing " + SRC)
make("no-slider-pieces", ["sliderb", "sliderfollowcircle"], {})
make("old-spinner", [], {"spinner-background@2x.png": gradient(1024, 1024, (60, 60, 200)), "spinner-metre@2x.png": gradient(1024, 1024, (250, 120, 30))})
