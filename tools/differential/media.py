"""Compare aligned offscreen PNG sequences or gameplay-aligned PCM16 hits from audio-compare."""
import argparse
import json
from pathlib import Path
import wave

import numpy as np


def motion(left, right, stamps):
    from PIL import Image
    if len(left) != len(right) or len(left) != len(stamps) or len(left) < 2:
        raise ValueError("need equal sequences of at least two frames")
    previous = None
    rows = []
    for a, b, t in zip(left, right, stamps):
        pair = []
        for path in (a, b):
            with Image.open(path) as image:
                pair.append(np.asarray(image.convert("RGB"), dtype=np.int16))
        if pair[0].shape != pair[1].shape:
            raise ValueError("frame size differs")
        row = dict(ms=t, pixel_mae=float(np.abs(pair[0] - pair[1]).mean()))
        if previous is not None:
            if t <= rows[-1]["ms"] or pair[0].shape != previous[0].shape:
                raise ValueError("non-monotonic stamps or changing frame size")
            da, db = (p - q for p, q in zip(pair, previous))
            row.update(motion_mae=float(np.abs(da - db).mean()),
                       lazer_change=float(np.abs(da).mean()), ours_change=float(np.abs(db).mean()))
        rows.append(row)
        previous = pair
    return rows


def read_pcm(path):
    with wave.open(str(path), "rb") as f:
        if f.getsampwidth() != 2:
            raise ValueError("expected PCM16")
        samples = np.frombuffer(f.readframes(f.getnframes()), "<i2").reshape(-1, f.getnchannels())
        return f.getframerate(), samples.astype(float) / 32768


def windows(a, b, rate):
    if a.shape != b.shape or len(a) == 0:
        raise ValueError("unaligned or empty audio")
    hop = max(1, round(rate * .01))
    for i in range(0, len(a), hop):
        row = dict(ms=i * 1000 / rate)
        for name, data in (("lazer", a), ("ours", b)):
            chunk = data[i:i + hop]
            row[name + "_db"] = float(10 * np.log10(max(1e-12, np.mean(chunk ** 2))))
            spectrum = np.abs(np.fft.rfft(chunk * np.hanning(len(chunk))[:, None], axis=0)).sum(axis=1)
            row[name + "_peak_hz"] = float(spectrum.argmax() * rate / len(chunk))
        row["delta_db"] = row["ours_db"] - row["lazer_db"]
        yield row


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("clip", type=Path, help="audio-compare clip directory")
    folder = parser.parse_args().clip
    sr, ref = read_pcm(folder / "lazer-hits.wav")
    other_sr, ours = read_pcm(folder / "ours-hits.wav")
    if sr != other_sr:
        parser.error("different sample rates")
    (folder / "windows.json").write_text(json.dumps(list(windows(ref, ours, sr)), indent=1))
