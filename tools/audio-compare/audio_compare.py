#!/usr/bin/env python
"""lazer's and osu-rs's sound on the same play, as WAV files lined up on gameplay time, and a numeric compare. See README.md.

usage: python tools/audio-compare/audio_compare.py [--clips hitsounds,dt,ht,misses-spinner] [--out <folder>]
       python tools/audio-compare/audio_compare.py --determinism hitsounds
Run from the repository root (any worktree). The WAVs and the report are for finding leads, not proof.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

import numpy as np
from scipy import signal
from scipy.io import wavfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
SR = 44100
STEP_MS = 1.0  # the virtual time between two updates of the play, both sides (the oracle's --step-ms, osu-app's --audio-step)
ORACLE_CLOCK_START_MS = 256.0  # the oracle's gameplay clock starts this long after its screen settled at 4 ms steps (tools/ui-compare/gameplay_fixture.py); a bound here

# name -> map, mods, replay ("auto" = the auto player of each side, "mixed" = lazer's `perturb --profile mixed` frames used by both),
# gameplay start and length in ms. The music is reference/maps/audio-samples/sample.mp3 for every clip (the maps ship no audio).
CLIPS = {
    "hitsounds": dict(map="snd_sets.osu", mods="", replay="auto", start=0, dur=10000,
                      what="auto play of snd_sets: whistle, finish, clap, normal/soft sample sets, timing point volumes, sliders"),
    "hitsounds-edges": dict(map="snd_edges.osu", mods="", replay="auto", start=0, dur=10000,
                            what="auto play of snd_edges: sample indices 0-2, slider edge sets, volumes"),
    "dt": dict(map="snd_sets.osu", mods="DT", replay="auto", start=0, dur=15000,
               what="snd_sets with Double Time: 15 s of play in 10 s of sound, the music's pitch kept"),
    "ht": dict(map="snd_sets.osu", mods="HT", replay="auto", start=0, dur=7500,
               what="snd_sets with Half Time: 7.5 s of play in 10 s of sound"),
    # the tempo stream's lag at other rates (lazer's HT and DT take any SpeedChange; the practice speeds play there too)
    **{f"rate-{r:g}": dict(map="snd_sets.osu", mods=f"{'HT' if r < 1 else 'DT'}:SpeedChange={r:g}", replay="auto", start=0, dur=round(7500 * r / 0.75),
                           what=f"snd_sets at {r:g}x, the music's pitch kept") for r in (0.5, 0.6, 0.9, 1.25, 2.0)},
    "misses-spinner": dict(map="spinner_heavy.osu", mods="NF", replay="mixed", seed=7, start=40000, dur=10000,
                           what="spinner_heavy with a perturbed replay and No Fail (so lazer does not stop at a fail): misses, combo breaks, a spinner at 43497 ms"),
}
DEFAULT_SET = ["hitsounds", "dt", "ht", "misses-spinner"]
MUSIC = os.path.join("reference", "maps", "audio-samples", "sample.mp3")


def run(cmd, env=None, timeout=3600):
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=timeout)
    if r.returncode != 0:
        sys.exit(f"failed ({r.returncode}): {' '.join(cmd)}\n{r.stdout[-3000:]}")
    return r.stdout


def find_dotnet():
    for p in (os.environ.get("DOTNET_ROOT"), os.path.join(ROOT, ".tools", "dotnet"), "C:/Users/nevi/Documents/osu-rs/.tools/dotnet"):
        if p and any(os.path.isfile(os.path.join(p, exe)) for exe in ("dotnet", "dotnet.exe")):
            return p
    return os.path.join(ROOT, ".tools", "dotnet")


def oracle_exe():
    exe = os.environ.get("ORACLE_EXE", "V:/cargo-target/audio-compare-bin/lazer-oracle.exe")
    if not os.path.exists(exe):
        sys.exit(f"oracle exe missing: {exe}\nbuild: .tools/dotnet/dotnet.exe build tools/lazer-oracle -c Release -o V:/cargo-target/audio-compare-bin (or set ORACLE_EXE)")
    return exe


def app_exe():
    exe = os.environ.get("OSU_APP_EXE", "V:/cargo-target/osu-rs-w5/fasttest/osu-app.exe")
    if not os.path.exists(exe):
        sys.exit(f"osu-app exe missing: {exe}\nbuild: CARGO_TARGET_DIR=V:/cargo-target/osu-rs-w5 cargo build --profile fasttest -p osu-app --bin osu-app (or set OSU_APP_EXE)")
    return exe


def rate_of(mods):
    for m in mods.split("+"):
        name, _, settings = m.partition(":")
        if name in ("DT", "NC", "HT", "DC"):
            for kv in filter(None, settings.split(",")):
                k, _, v = kv.partition("=")
                if k == "SpeedChange":
                    return float(v)
            return 1.5 if name in ("DT", "NC") else 0.75
    return 1.0


# ----------------------------------------------------------------------------------------------------------------- capture

def make_replay(c, out, env):
    """The frames of a perturbed play, made by lazer (`autoplay`, then `perturb`); both sides play this same file."""
    mp = os.path.abspath(os.path.join(ROOT, "reference", "maps", c["map"]))
    auto = os.path.join(out, "autoplay.frames.json")
    frames = os.path.join(out, "replay.frames.json")
    mods = ["--mods", c["mods"]] if c["mods"] else []
    run([oracle_exe(), "autoplay", mp, *mods, "-o", auto], env)
    run([oracle_exe(), "perturb", auto, "--profile", "mixed", "--seed", str(c["seed"]), "--map", mp, *mods, "-o", frames], env)
    return frames


def capture_lazer(c, wav, music, replay, env):
    """lazer's own mixed output of the clip's play (`lazer-oracle ui-tree player --audio-wav`), from the lead-in start to past the clip's end."""
    mp = os.path.abspath(os.path.join(ROOT, "reference", "maps", c["map"]))
    rate = rate_of(c["mods"])
    end = c["start"] + c["dur"]
    # the oracle's clock starts 256 ms after its screen settled, at the lead-in start (never before -5000 ms on the maps used here)
    host_end = ORACLE_CLOCK_START_MS + (end + 5000.0) / rate + 200.0
    cmd = [oracle_exe(), "ui-tree", "player", "--require-silent-audio", "--map", mp, "--only-present", "--skin", "argon", "--size", "640x480",
           "--step-ms", f"{STEP_MS:g}", "--times", f"{host_end * 4:.0f}", "--audio-until", f"{end + 300.0:.0f}", "--audio-wav", os.path.abspath(wav), "--audio-file", os.path.abspath(os.path.join(ROOT, MUSIC)),
           "-o", os.path.abspath(wav) + ".tree.json"]
    if c["mods"]:
        cmd += ["--mods", c["mods"]]
    if replay:
        cmd += ["--replay", replay]
    if not music:
        cmd += ["--audio-music-volume", "0"]
    t0 = time.time()
    run(cmd, env)
    secs = time.time() - t0
    try:
        os.remove(os.path.abspath(wav) + ".tree.json")
    except OSError:
        pass
    return secs


def capture_ours(c, wav, music, replay, env):
    """osu-rs's own mixed output of the same play (`osu-app --audio-wav`), no window, no device."""
    mp = os.path.abspath(os.path.join(ROOT, "reference", "maps", c["map"]))
    end = c["start"] + c["dur"]
    cmd = [app_exe(), "--mute", "--osu", mp, "--skin", "argon", "--audio-wav", os.path.abspath(wav),
           "--audio-music", os.path.abspath(os.path.join(ROOT, MUSIC)), "--audio-native-offset", "--audio-step", f"{STEP_MS:g}", "--to", f"{end + 500.0:.0f}"]
    if c["mods"]:
        cmd += ["--mods", c["mods"]]
    if replay:
        cmd += ["--replay", replay]
    if not music:
        cmd += ["--music-volume", "0"]
    t0 = time.time()
    run(cmd, env)
    return time.time() - t0


# ----------------------------------------------------------------------------------------------------------------- alignment

def load_capture(wav, expected_rate=None):
    sr, data = wavfile.read(wav)
    if sr != SR:
        raise ValueError(f"{wav}: {sr} Hz, expected {SR}")
    if data.dtype != np.float32:
        data = data.astype(np.float32) / 32768.0
    side = json.loads(Path(wav).with_suffix(".json").read_text(encoding="utf-8"))
    if expected_rate is not None:
        if "rate" in side and abs(float(side["rate"]) - expected_rate) > 1e-9:
            raise ValueError(f"{wav}: wrong capture rate for {expected_rate:g}x, recapture without --reuse")
        # Older osu-app versions always rendered the Windows offset, even on Mac and Linux.
        if side.get("kind") == "osu-rs-audio-render" and side.get("platform_offset_ms", 15) != (15 if sys.platform == "win32" else 0):
            raise ValueError(f"{wav}: wrong platform offset for this host, recapture without --reuse")
    sf = np.array(side["start_frame"], dtype=np.float64)
    g = np.array([np.nan if x is None else x for x in side["gameplay_ms"]], dtype=np.float64)
    ok = np.isfinite(g)
    sf, g = sf[ok], g[ok]
    # the gameplay clock only ever moves forward on a play: keep the first read of each value, in order
    keep = np.concatenate([[True], np.diff(g) > 0]) if len(g) else np.array([], dtype=bool)
    return dict(data=data, sf=sf[keep], g=g[keep], side=side)


def cut(cap, start_ms, dur_wall_ms):
    """The WAV from gameplay time `start_ms`, `dur_wall_ms` of sound long. Frame = the first frame of the read whose update saw that gameplay time."""
    g, sf = cap["g"], cap["sf"]
    if not len(g) or start_ms < g[0] - 1e-6 or start_ms > g[-1]:
        raise ValueError(f"clip start {start_ms} ms is outside the gameplay times captured ({g[:1]} to {g[-1:]})")
    f0 = float(np.interp(start_ms, g, sf))
    f0i = int(round(f0))
    n = int(round(dur_wall_ms * SR / 1000.0))
    d = cap["data"][f0i:f0i + n]
    if len(d) < n:
        raise ValueError(f"the capture ends {n - len(d)} frames before the clip does")
    return d, f0


def write_pcm16(path, data):
    wavfile.write(path, SR, np.clip(np.round(data * 32767.0), -32768, 32767).astype(np.int16))


# ----------------------------------------------------------------------------------------------------------------- analysis

def mono(x):
    return x.mean(axis=1) if x.ndim == 2 else x


def db(v, floor=1e-10):
    return 10.0 * np.log10(np.maximum(v, floor))


def onsets(x2, floor_db=-66.0, rise_db=6.0, merge_ms=20.0):
    """Starts of sounds in a hits-only signal: a rise of `rise_db` in 3 ms of 2 ms-window energy, above `floor_db`; rises closer than
    `merge_ms` are one onset (layered sounds start together). Returns dicts: t_ms, peak_db, rms_db, pan, and the 100 ms of sound after it."""
    x = mono(x2)
    win, hop = 88, 44
    e = np.convolve(x * x, np.ones(win) / win, mode="same")[::hop]
    edb = db(e)
    cand = []
    for i in range(3, len(edb)):
        if edb[i] >= floor_db and edb[i] - edb[i - 3] >= rise_db:
            cand.append(i)
    groups = []
    for i in cand:
        if groups and (i - groups[-1][-1]) * hop / SR * 1000.0 < merge_ms:
            groups[-1].append(i)
        else:
            groups.append([i])
    out = []
    for gi in groups:
        i0 = gi[0]
        lo = max(0, i0 * hop - int(0.004 * SR))
        hi = min(len(x), i0 * hop + int(0.006 * SR))
        seg = np.abs(x[lo:hi])
        pk = seg.max() if len(seg) else 0.0
        # sample-accurate start: the first sample of the rise that reaches 15 % of its peak
        idx = int(np.argmax(seg >= 0.15 * pk)) if pk > 0 else 0
        s = lo + idx
        post = x[s:s + int(0.05 * SR)]
        l2 = x2[s:s + int(0.05 * SR)]
        rl = np.sqrt(np.mean(l2[:, 0] ** 2)) if x2.ndim == 2 and len(l2) else 0.0
        rr = np.sqrt(np.mean(l2[:, 1] ** 2)) if x2.ndim == 2 and len(l2) else 0.0
        out.append(dict(t_ms=s * 1000.0 / SR, peak_db=float(db(np.max(np.abs(post)) ** 2)) if len(post) else -200.0,
                        rms_db=float(db(np.mean(post ** 2))) if len(post) else -200.0,
                        pan=float((rr - rl) / (rr + rl)) if rr + rl > 0 else 0.0, sample=s))
    return out


BANDS = np.geomspace(100.0, 16000.0, 25)


def spectrum(x, s, n=int(0.1 * SR)):
    seg = x[s:s + n]
    if len(seg) < n:
        seg = np.pad(seg, (0, n - len(seg)))
    f = np.abs(np.fft.rfft(seg * np.hanning(n))) ** 2
    fr = np.fft.rfftfreq(n, 1.0 / SR)
    band = np.array([f[(fr >= BANDS[i]) & (fr < BANDS[i + 1])].sum() for i in range(len(BANDS) - 1)])
    cen = float((f * fr).sum() / f.sum()) if f.sum() > 0 else 0.0
    return db(band, 1e-14), cen


def match(a, b, tol_ms):
    """Greedy nearest-first matching of two onset lists within tol_ms."""
    pairs = sorted(((abs(x["t_ms"] - y["t_ms"]), i, j) for i, x in enumerate(a) for j, y in enumerate(b) if abs(x["t_ms"] - y["t_ms"]) <= tol_ms))
    ua, ub, m = set(), set(), []
    for _, i, j in pairs:
        if i in ua or j in ub:
            continue
        ua.add(i)
        ub.add(j)
        m.append((i, j))
    return sorted(m), [i for i in range(len(a)) if i not in ua], [j for j in range(len(b)) if j not in ub]


def compare_hits(lz, ours, tol_ms):
    ol, oo = onsets(lz), onsets(ours)
    m, only_l, only_o = match(ol, oo, tol_ms)
    ml, mo = mono(lz), mono(ours)
    rows = []
    for i, j in m:
        a, b = ol[i], oo[j]
        sa, ca = spectrum(ml, a["sample"])
        sb, cb = spectrum(mo, b["sample"])
        active = (sa > -90) & (sb > -90)
        dd = (sb - sa)[active] if active.any() else np.zeros(1)
        rows.append(dict(t_ms=round(a["t_ms"], 2), dt_ms=round(b["t_ms"] - a["t_ms"], 3), peak_db_lazer=round(a["peak_db"], 2),
                         peak_db_ours=round(b["peak_db"], 2), d_peak_db=round(b["peak_db"] - a["peak_db"], 2),
                         d_rms_db=round(b["rms_db"] - a["rms_db"], 2), d_pan=round(b["pan"] - a["pan"], 3),
                         centroid_ratio=round(cb / ca, 3) if ca > 0 else None,
                         spec_dist_db=round(float(np.sqrt(np.mean((dd - dd.mean()) ** 2))), 2)))
    dts = np.array([r["dt_ms"] for r in rows]) if rows else np.zeros(1)
    dps = np.array([r["d_peak_db"] for r in rows]) if rows else np.zeros(1)
    summary = dict(onsets_lazer=len(ol), onsets_ours=len(oo), matched=len(m), unmatched_lazer=len(only_l), unmatched_ours=len(only_o),
                   worst_dt_ms=float(dts[np.argmax(np.abs(dts))]), mean_dt_ms=float(dts.mean()), median_dt_ms=float(np.median(dts)),
                   worst_d_peak_db=float(dps[np.argmax(np.abs(dps))]), mean_d_peak_db=float(dps.mean()),
                   worst_spec_dist_db=max([r["spec_dist_db"] for r in rows], default=0.0))
    return summary, rows, [dict(t_ms=round(ol[i]["t_ms"], 2), peak_db=round(ol[i]["peak_db"], 2)) for i in only_l], \
        [dict(t_ms=round(oo[j]["t_ms"], 2), peak_db=round(oo[j]["peak_db"], 2)) for j in only_o]


def xcorr_lag(a, b, max_ms):
    """Lag in ms of b against a (positive: b is later) and the normalised correlation at the peak."""
    n = min(len(a), len(b))
    a, b = a[:n] - a[:n].mean(), b[:n] - b[:n].mean()
    na, nb = np.sqrt((a * a).sum()), np.sqrt((b * b).sum())
    if na == 0 or nb == 0:
        return None, 0.0
    c = signal.correlate(b, a, mode="full", method="fft") / (na * nb)
    lags = np.arange(-n + 1, n)
    k = int(max_ms * SR / 1000.0)
    sel = (lags >= -k) & (lags <= k)
    cc, ll = c[sel], lags[sel]
    p = int(np.argmax(cc))
    off = 0.0
    if 0 < p < len(cc) - 1:
        y0, y1, y2 = cc[p - 1], cc[p], cc[p + 1]
        d = y0 - 2 * y1 + y2
        off = 0.5 * (y0 - y2) / d if d != 0 else 0.0
    return float((ll[p] + off) * 1000.0 / SR), float(cc[p])


def envelope(x, hop=44):
    """Loudness envelope at 1 ms: rectified, smoothed over ~20 ms. Two time stretchers give different waveforms for the same music, never different loudness shapes."""
    k = 882
    e = np.convolve(np.abs(x), np.ones(k) / k, mode="same")[::hop]
    return e - e.mean()


def compare_music(lz, ours, max_ms=300.0, win_s=2.0):
    a, b = mono(lz), mono(ours)
    lag, corr = xcorr_lag(a, b, max_ms)
    ea, eb = envelope(a), envelope(b)
    n = min(len(ea), len(eb))
    na, nb = np.sqrt((ea[:n] ** 2).sum()), np.sqrt((eb[:n] ** 2).sum())
    c = signal.correlate(eb[:n], ea[:n], mode="full", method="fft") / (na * nb) if na and nb else np.zeros(2 * n - 1)
    lags = np.arange(-n + 1, n)
    sel = np.abs(lags) <= int(max_ms)
    env_lag, env_corr = float(lags[sel][np.argmax(c[sel])]), float(c[sel].max())  # 1 envelope sample = 44 frames = 0.998 ms
    env_lag *= 44.0 * 1000.0 / SR
    wins = []
    w = int(win_s * SR)
    for s in range(0, min(len(a), len(b)) - w + 1, w):
        wl, wc = xcorr_lag(a[s:s + w], b[s:s + w], max_ms)
        wins.append(dict(at_ms=round(s * 1000.0 / SR), offset_ms=None if wl is None else round(wl, 3), corr=round(wc, 4),
                         rms_db_lazer=round(float(db(np.mean(a[s:s + w] ** 2))), 2), rms_db_ours=round(float(db(np.mean(b[s:s + w] ** 2))), 2)))
    n = min(len(a), len(b))
    return dict(offset_ms=lag, corr=corr, envelope_offset_ms=env_lag, envelope_corr=env_corr, level_diff_db=float(db(np.mean(b[:n] ** 2)) - db(np.mean(a[:n] ** 2))), windows=wins)


def sustained_differences(lz, ours, win_ms=100.0, min_db=6.0, min_len_ms=300.0):
    """Stretches where the hits-only level differs by min_db or more for min_len_ms: a loop (slider slide, spinner) on one side only, a level error."""
    a, b = mono(lz), mono(ours)
    n = min(len(a), len(b))
    w = int(win_ms * SR / 1000.0)
    k = n // w
    ea = db(np.mean(a[:k * w].reshape(k, w) ** 2, axis=1))
    eb = db(np.mean(b[:k * w].reshape(k, w) ** 2, axis=1))
    # a window under -70 dBFS on both sides is silence on both
    d = np.where((ea > -70) | (eb > -70), eb - ea, 0.0)
    out, i = [], 0
    while i < k:
        if abs(d[i]) >= min_db:
            j = i
            while j + 1 < k and abs(d[j + 1]) >= min_db and np.sign(d[j + 1]) == np.sign(d[i]):
                j += 1
            if (j - i + 1) * win_ms >= min_len_ms:
                out.append(dict(from_ms=round(i * win_ms), to_ms=round((j + 1) * win_ms), mean_d_db=round(float(d[i:j + 1].mean()), 2),
                                lazer_db=round(float(ea[i:j + 1].mean()), 1), ours_db=round(float(eb[i:j + 1].mean()), 1)))
            i = j + 1
        else:
            i += 1
    return out


def relative_lag(music, hits, rate):
    """Estimate music timing relative to matched hits. Both offsets are osu-rs minus lazer in wall ms."""
    shared = hits["median_dt_ms"] if hits["matched"] else None
    # The time stretchers can change the waveform. Prefer the loudness envelope when well correlated.
    for source, offset, corr in (("envelope", music["envelope_offset_ms"], music["envelope_corr"]),
                                 ("waveform", music["offset_ms"], music["corr"])):
        if shared is not None and offset is not None and corr >= 0.8:
            delta = offset - shared
            return dict(source=source, wall_ms=round(delta, 3), gameplay_ms=round(delta * rate, 3))
    return None


def report_text(name, c, r):
    h = r["hits"]
    s = h["summary"]
    L = [f"== {name}: {c['what']}", f"   map {c['map']}, mods [{c['mods']}], rate {r['rate']}, gameplay {c['start']} to {c['start'] + c['dur']} ms, {c['dur'] / r['rate'] / 1000:.2f} s of sound",
         f"   hit sounds: lazer {s['onsets_lazer']} onsets, osu-rs {s['onsets_ours']}, matched {s['matched']}, only in lazer {s['unmatched_lazer']}, only in osu-rs {s['unmatched_ours']}",
         f"   timing (osu-rs minus lazer, ms): worst {s['worst_dt_ms']:+.3f}, mean {s['mean_dt_ms']:+.3f}, median {s['median_dt_ms']:+.3f}",
         f"   level (peak, dB): worst {s['worst_d_peak_db']:+.2f}, mean {s['mean_d_peak_db']:+.2f}; worst spectral distance {s['worst_spec_dist_db']:.1f} dB"]
    m = r["music"]
    L.append(f"   music: waveform offset {m['offset_ms']:+.3f} ms (osu-rs minus lazer), corr {m['corr']:.4f}; loudness-envelope offset {m['envelope_offset_ms']:+.1f} ms, corr {m['envelope_corr']:.3f}; level {m['level_diff_db']:+.2f} dB; "
             f"per 2 s window {[w['offset_ms'] for w in m['windows']]}")
    lag = r["relative_lag"]
    if lag:
        L.append(f"   music relative to matched hits ({lag['source']}): {lag['wall_ms']:+.3f} ms wall, {lag['gameplay_ms']:+.3f} ms gameplay")
    else:
        L.append("   music relative to matched hits unavailable (no matches or weak correlation)")
    for key, label in (("only_lazer", "only in lazer"), ("only_ours", "only in osu-rs")):
        if h[key]:
            L.append(f"   {label}: " + ", ".join(f"{x['t_ms']:.0f} ms ({x['peak_db']:.0f} dB)" for x in h[key][:40]) + (" ..." if len(h[key]) > 40 else ""))
    if h["sustained"]:
        L.append("   sustained level differences (loops, levels): " + "; ".join(f"{x['from_ms']}-{x['to_ms']} ms {x['mean_d_db']:+.1f} dB" for x in h["sustained"][:20]))
    bad = [x for x in h["pairs"] if abs(x["dt_ms"]) > 3 or abs(x["d_peak_db"]) > 3 or x["spec_dist_db"] > 6 or (x["centroid_ratio"] and abs(x["centroid_ratio"] - 1) > 0.15)]
    if bad:
        L.append(f"   {len(bad)} matched pairs beyond (3 ms, 3 dB, 6 dB spectrum, 15 % centroid): " + "; ".join(
            f"{x['t_ms']:.0f} ms dt {x['dt_ms']:+.1f} dpk {x['d_peak_db']:+.1f} spec {x['spec_dist_db']:.1f} cen x{x['centroid_ratio']}" for x in bad[:12]) + (" ..." if len(bad) > 12 else ""))
    return "\n".join(L)


# ----------------------------------------------------------------------------------------------------------------- run

def clip_outputs(name, c, out, env, reuse):
    os.makedirs(out, exist_ok=True)
    raw = os.path.join(out, "raw")
    os.makedirs(raw, exist_ok=True)
    replay = make_replay(c, out, env) if c["replay"] == "mixed" and not (reuse and os.path.exists(os.path.join(out, "replay.frames.json"))) else (
        os.path.join(out, "replay.frames.json") if c["replay"] == "mixed" else None)
    secs = {}
    for side, fn in (("lazer", capture_lazer), ("ours", capture_ours)):
        for music, tag in ((True, "mix"), (False, "hits")):
            wav = os.path.join(raw, f"{side}-{tag}.wav")
            if reuse and os.path.exists(wav):
                continue
            secs[f"{side}-{tag}"] = fn(c, wav, music, replay, env)
    return secs


def analyse(name, c, out, tol_ms):
    rate = rate_of(c["mods"])
    dur_wall = c["dur"] / rate
    raw = os.path.join(out, "raw")
    cuts = {}
    map_md5 = None
    for side in ("lazer", "ours"):
        for tag in ("mix", "hits"):
            wav = os.path.join(raw, f"{side}-{tag}.wav")
            cap = load_capture(wav, expected_rate=rate)
            meta = cap["side"]
            if map_md5 is None:
                map_md5 = meta["map_md5"]
            if meta["map_md5"] != map_md5:
                raise ValueError(f"{wav}: mixed maps, recapture without --reuse")
            # Subtraction only isolates music when the same reads saw the same gameplay times.
            if tag == "mix":
                mix = meta
            elif any(meta[k] != mix[k] for k in ("start_frame", "gameplay_ms")):
                raise ValueError(f"{wav}: mix and hits clocks differ, cannot isolate music")
            cuts[(side, tag)], f0 = cut(cap, c["start"], dur_wall)
            cuts[(side, tag, "f0")] = f0
    for side in ("lazer", "ours"):
        for tag in ("mix", "hits"):
            write_pcm16(os.path.join(out, f"{side}-{tag}.wav"), cuts[(side, tag)])
    # one file: lazer left, osu-rs right (each a mono sum of its mix), and the same for the hit sounds alone
    for tag in ("mix", "hits"):
        st = np.stack([mono(cuts[("lazer", tag)]), mono(cuts[("ours", tag)])], axis=1)
        write_pcm16(os.path.join(out, f"stereo-{tag}.wav"), st)
    summary, pairs, only_l, only_o = compare_hits(cuts[("lazer", "hits")], cuts[("ours", "hits")], tol_ms)
    # the music alone: the mix without the hit sounds (the same clock, so the hit sounds cancel)
    music_l = cuts[("lazer", "mix")] - cuts[("lazer", "hits")]
    music_o = cuts[("ours", "mix")] - cuts[("ours", "hits")]
    r = dict(clip=name, what=c["what"], map=c["map"], mods=c["mods"], rate=rate, start_ms=c["start"], dur_ms=c["dur"], tolerance_ms=tol_ms,
             frames_from=dict(lazer=cuts[("lazer", "mix", "f0")], ours=cuts[("ours", "mix", "f0")]),
             hits=dict(summary=summary, pairs=pairs, only_lazer=only_l, only_ours=only_o,
                       sustained=sustained_differences(cuts[("lazer", "hits")], cuts[("ours", "hits")])),
             music=compare_music(music_l, music_o))
    r["relative_lag"] = relative_lag(r["music"], summary, rate)
    (Path(out) / "report.json").write_text(json.dumps(r, indent=1), encoding="utf-8")
    txt = report_text(name, c, r)
    (Path(out) / "report.txt").write_text(txt + "\n", encoding="utf-8")
    return r, txt


def determinism(name, out, env):
    """Each side twice: the raw WAVs (and the clocks) compared sample by sample."""
    c = CLIPS[name]
    os.makedirs(out, exist_ok=True)
    replay = make_replay(c, out, env) if c["replay"] == "mixed" else None
    res = {}
    for side, fn in (("lazer", capture_lazer), ("ours", capture_ours)):
        for music, tag in ((True, "mix"), (False, "hits")):
            ws = []
            for k in (1, 2):
                wav = os.path.join(out, f"det-{side}-{tag}-{k}.wav")
                fn(c, wav, music, replay, env)
                ws.append(load_capture(wav))
            a, b = ws
            n = min(len(a["data"]), len(b["data"]))
            d = a["data"][:n] - b["data"][:n]
            same_len = len(a["data"]) == len(b["data"])
            same_map = len(a["g"]) == len(b["g"]) and bool(np.array_equal(a["g"], b["g"]))
            res[f"{side}-{tag}"] = dict(frames=[len(a["data"]), len(b["data"])], max_abs_diff=float(np.abs(d).max()),
                                        rms_diff_db=float(db(np.mean(d.astype(np.float64) ** 2))), identical=bool(np.array_equal(a["data"][:n], b["data"][:n]) and same_len),
                                        gameplay_times_identical=same_map,
                                        peak_db=float(db(np.max(np.abs(a["data"])) ** 2)))
            print(f"determinism {side}-{tag}: {res[f'{side}-{tag}']}", flush=True)
    json.dump(res, open(os.path.join(out, "determinism.json"), "w"), indent=1)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--clips", default=",".join(DEFAULT_SET), help="comma list of: " + ", ".join(CLIPS))
    ap.add_argument("--out", default=os.path.join(os.environ.get("TEMP", "/tmp"), "osu-rs-audio-compare"))
    ap.add_argument("--tol", type=float, default=30.0, help="largest time difference of two onsets that are the same sound (ms)")
    ap.add_argument("--reuse", action="store_true", help="use the raw captures already in the clip's folder, analyse only")
    ap.add_argument("--determinism", metavar="CLIP", help="capture each side of CLIP twice and compare the samples")
    ap.add_argument("--start", type=float, help="override the clip start (gameplay ms)")
    ap.add_argument("--dur", type=float, help="override the clip length (gameplay ms)")
    a = ap.parse_args()
    env = dict(os.environ)
    env["DOTNET_ROOT"] = find_dotnet()
    env.setdefault("ORACLE_TIMEOUT_S", "1800")
    os.makedirs(a.out, exist_ok=True)
    # our app reads its settings from a file: a temp one with defaults, never the player's own
    settings = os.path.join(a.out, "settings.json")
    with open(settings, "w") as f:
        json.dump({"presentation": "lazer"}, f)
    env["OSU_RS_SETTINGS"] = settings
    if a.determinism:
        determinism(a.determinism, os.path.join(a.out, "determinism-" + a.determinism), env)
        return
    for name in a.clips.split(","):
        c = dict(CLIPS[name])
        for k, v in (("start", a.start), ("dur", a.dur)):
            if v is not None:
                c[k] = v
        out = os.path.join(a.out, name)
        t0 = time.time()
        secs = clip_outputs(name, c, out, env, a.reuse)
        r, txt = analyse(name, c, out, a.tol)
        print(txt)
        print(f"{name}: {out} (capture seconds {json.dumps({k: round(v, 1) for k, v in secs.items()})}, analysis {time.time() - t0 - sum(secs.values()):.1f} s)", flush=True)


if __name__ == "__main__":
    main()
