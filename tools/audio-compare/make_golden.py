#!/usr/bin/env python
"""Makes `reference/golden/audio-compare.json`, the golden of `crates/osu-app/tests/it/audio_compare.rs`, from lazer's own sound.

usage: python tools/audio-compare/make_golden.py            (run from the repository root; needs the built oracle, see README.md)

Each lazer capture is made twice and the golden is written only when both runs are bit-identical (golden files come from two identical
oracle runs). Two things are kept, both small:
- `music`: lazer's music (mix minus hit sounds, mono) in a few short windows of the `hitsounds` clip (snd_sets, no mod, 1x), by gameplay time.
  It pins the music's start time (platform offset and decoder delay) and level (the global track volume adjustment) to lazer's.
- `spinner`: the hit sounds of spinner_heavy with the auto players around the end of the spinner at 43497..45438 ms, as the level
  in dB of 20 ms windows (882 frames) of the 150 to 1000 Hz band, `band_db` (the spinning loop's band) from 1000 ms before the spinner ends to 400 ms after. It pins
  that the loop is cut when the spinner is judged.
"""
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import audio_compare as ac  # noqa: E402

MUSIC_PROBES_MS = [1000.0, 4000.0, 7000.0]
MUSIC_PROBE_FRAMES = 1500
SPINNER_END_MS = 45438.0
WIN_MS = 20.0
OUT = os.path.join(ac.ROOT, "reference", "golden", "audio-compare.json")


def band_db(seg):
    """Mean square of the 150 to 1000 Hz part of a 20 ms window in dB: the DFT bins of 50 Hz spacing from 150 to 1000 Hz (the Rust test does the same sum)."""
    n = 882
    x = seg[:n]
    spec = np.fft.rfft(x)
    bins = np.arange(3, 21)  # 150 .. 1000 Hz at 50 Hz a bin (44100 / 882)
    p = 2.0 * float(np.sum(np.abs(spec[bins]) ** 2)) / (n * n)
    return 10.0 * float(np.log10(max(p, 1e-12)))


def capture_twice(c, replay, out, env):
    """{'mix': cap, 'hits': cap} of lazer; the two runs of each must match to the sample."""
    caps = {}
    for music, tag in ((True, "mix"), (False, "hits")):
        runs = []
        for k in (1, 2):
            wav = os.path.join(out, f"lazer-{tag}-{k}.wav")
            ac.capture_lazer(c, wav, music, replay, env)
            runs.append(ac.load_capture(wav))
        a, b = runs
        if len(a["data"]) != len(b["data"]) or not np.array_equal(a["data"], b["data"]):
            raise SystemExit(f"lazer's {tag} capture is not the same in two runs: no golden")
        if not np.array_equal(a["g"], b["g"]):
            raise SystemExit(f"lazer's {tag} clock is not the same in two runs: no golden")
        caps[tag] = a
    return caps


def main():
    env = dict(os.environ)
    env["DOTNET_ROOT"] = ac.find_dotnet()
    env.setdefault("ORACLE_TIMEOUT_S", "1800")
    out = os.path.join(os.environ.get("TEMP", "/tmp"), "osu-rs-audio-golden")
    os.makedirs(out, exist_ok=True)
    golden = {"schema": 1, "oracle": "lazer-oracle ui-tree player --audio-wav (tools/audio-compare/make_golden.py)", "sample_rate": ac.SR}

    # music: snd_sets, no mod, auto play
    c = dict(map="snd_sets.osu", mods="", replay="auto", start=0, dur=8500)
    os.makedirs(os.path.join(out, "music"), exist_ok=True)
    caps = capture_twice(c, None, os.path.join(out, "music"), env)
    music = (caps["mix"]["data"] - caps["hits"]["data"]).mean(axis=1)
    probes = []
    for t in MUSIC_PROBES_MS:
        f0 = int(round(float(np.interp(t, caps["mix"]["g"], caps["mix"]["sf"]))))
        seg = music[f0:f0 + MUSIC_PROBE_FRAMES]
        probes.append({"gameplay_ms": t, "samples": [round(float(x), 5) for x in seg]})
    golden["music"] = {"map": "snd_sets.osu", "mods": "", "music_file": "reference/maps/audio-samples/sample.mp3", "probes": probes}

    # spinner: spinner_heavy, each side's auto player
    c = dict(map="spinner_heavy.osu", mods="", replay="auto", start=44000, dur=2500)
    os.makedirs(os.path.join(out, "spinner"), exist_ok=True)
    caps = capture_twice(c, None, os.path.join(out, "spinner"), env)
    hits = caps["hits"]["data"].mean(axis=1)
    wins = []
    t = SPINNER_END_MS - 1000.0
    while t < SPINNER_END_MS + 400.0:
        f0 = int(round(float(np.interp(t, caps["hits"]["g"], caps["hits"]["sf"]))))
        f1 = int(round(float(np.interp(t + WIN_MS, caps["hits"]["g"], caps["hits"]["sf"]))))
        wins.append(round(band_db(hits[f0:f1]), 2))
        t += WIN_MS
    golden["spinner"] = {"map": "spinner_heavy.osu", "mods": "", "replay": "auto",
                         "spinner_end_ms": SPINNER_END_MS, "window_ms": WIN_MS, "first_window_ms": SPINNER_END_MS - 1000.0,
                         "band_hz": [150, 1000], "db": wins}
    with open(OUT, "w") as f:
        json.dump(golden, f, separators=(",", ":"))
    print("wrote", OUT, os.path.getsize(OUT), "bytes;", "spinner dB:", wins)


if __name__ == "__main__":
    main()
