"""Makes the sound lookup test skin in `.assets/test-skins/sound-lookup` (not in git): a few made-up
non-silent wav files (each with its own sample byte) and a skin.ini, imported by the oracle as a user
skin (`ui-tree sound-skin --skin-folder`) and rebuilt in a temp folder by `tests/it/sound_oracle_skin.rs`
on our side. The file list is the contract both sides share:

- `normal-hitnormal.wav`: the user's own banked hitnormal.
- `hitnormal.wav`: the bank-less "universal" name (answers soft/drum hitnormal lookups in the user skin).
- `soft-hitwhistle.wav`, `soft-hitwhistle2.wav`: a user skin cannot use custom banks, so the suffix-2
  query must take the plain file, never the `2` one.
- `normal-hitclap.mp3`: only an mp3 in the user skin (wav bytes under an mp3 name).
- `Gameplay/normal-hitfinish.wav`: the first lookup name, with its `Gameplay/` prefix, in a subfolder.
- `combobreak.wav`, `fountain-shoot.wav`: plain (`SampleInfo`) lookups.

Everything else a query may ask for is missing from the user skin on purpose, so the answers show the
fall-back to lazer's classic skin and to its resources.

Run from the repo root:  python -I crates/osu-app/check/make_sound_test_skin.py
"""
import os
import shutil
import struct
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
OUT = os.path.join(ROOT, ".assets", "test-skins", "sound-lookup")
INI = "[General]\nName: osu-rs sound lookup test\nVersion: 2.7\nLayeredHitSounds: 1\n"

FILES = [
    "normal-hitnormal.wav",
    "hitnormal.wav",
    "soft-hitwhistle.wav",
    "soft-hitwhistle2.wav",
    "normal-hitclap.mp3",
    "Gameplay/normal-hitfinish.wav",
    "combobreak.wav",
    "fountain-shoot.wav",
]


def wav(byte):
    data = bytes([byte, 0, byte, 0])
    return (
        b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVE"
        + b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16)
        + b"data" + struct.pack("<I", len(data)) + data
    )


shutil.rmtree(OUT, ignore_errors=True)
os.makedirs(os.path.join(OUT, "Gameplay"), exist_ok=True)
for i, name in enumerate(FILES):
    path = os.path.join(OUT, name.replace("/", os.sep))
    with open(path, "wb") as fh:
        fh.write(wav(40 + i * 17))
with open(os.path.join(OUT, "skin.ini"), "w", newline="\n") as fh:
    fh.write(INI)
print("sound-lookup", len(FILES) + 1, "files ->", OUT)
