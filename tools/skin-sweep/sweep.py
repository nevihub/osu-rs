#!/usr/bin/env python3
"""Skin sweep: find user skins that look different in osu-rs's Lazer (Legacy/classic)
presentation than in real osu!lazer.

For each skin folder and each reference case (the maps/times of
`tools/lazer-oracle/capture_classic_pixels.py`: linear circles+sliders, repeat
sliders, catmull ticks, spinner_heavy):

1. Capture lazer's own Player frames with the oracle (`ui-tree player --skin
   classic --skin-folder <skin> --pixels --playfield-only`, autoplay, 4 ms
   steps, hidden window, `ORACLE_REQUIRE_CAUGHT_UP=1`,
   `ORACLE_HIDE_REPLAY_OVERLAY=1`). Playfield-only because the Rust side
   renders the playfield tree (`Capture`, `SkinKind::Legacy`); HUD pieces
   (scorebar, combo counter...) are out of scope for this sweep.
2. Render osu-rs at the same snapshot times with the same skin in front of
   the classic skin, via the ignored `skin_sweep` test harness
   (`crates/osu-lazer/tests/it/skin_sweep.rs`, env vars `SKIN_SWEEP_*`),
   `--profile fasttest`, `CARGO_TARGET_DIR=$HOME/cargo-target-skinsweep`.
   The harness resolves the user skin's `skin.ini` the way the app does
   (the plain `FolderSkinStack`/`Capture` path ignores it: its
   `field_config` is the trait default, always the classic settings;
   `SKIN_SWEEP_PLAIN=1` selects that path for A/B evidence).
3. Per frame write ours / lazer's / amplified diff / side-by-side PNGs under
   `<out>/<skin>/...` and one CSV+stdout line: skin, case, map, time, mean
   abs error (0-255, over RGB), % pixels with any channel off by >48, and the
   bounding box of the largest connected differing area.
4. End with a ranked table (worst first: %over48 desc, then mean desc) in
   stdout and `<out>/summary.txt` (+ `summary.csv`).

Existing oracle dumps / rendered frames are reused unless `--force` is given,
so a failed case can be retried without redoing the rest. A skin/case whose
oracle or Rust step fails is recorded in the error list and the sweep
continues; the exit code is 1 if any case failed, else 0 (found differences
are the sweep's product, not a failure).

Examples (from the repo root):
  python3 tools/skin-sweep/sweep.py                      # .assets/test-skins + .assets/stable-skins
  python3 tools/skin-sweep/sweep.py --skin .assets/stable-skins/Cinia --only-case linear
  python3 tools/skin-sweep/sweep.py --out /tmp/skin-sweep --force
"""
import argparse
import csv
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]

# case name -> (reference map, snapshot times ms, extra oracle args); maps/times
# are capture_classic_pixels.py's CASES minus kiai (star fountains off there is
# a setting the Rust harness does not take) and nopieces/oldspin skins.
CASES = {
    "linear": ("linear", [5856, 6156, 6272, 6356, 6556, 6676, 6816, 6956], []),
    "repeat": ("repeat_sliders", [2252, 2256, 2260, 2324, 2632, 2784, 3008, 3124, 3384, 3624, 3924], []),
    "ticks": ("catmull", [6156, 6556, 6756, 6856, 6956, 7156], []),
    "spinner": ("spinner_heavy", [5100, 43900, 44156, 44256, 44800, 45556], []),
}
PIXEL_TOL = 48  # a pixel "differs" when any channel is off by more than this


def slug(name: str) -> str:
    s = re.sub(r"[^A-Za-z0-9._-]+", "_", name).strip("_")
    return s or "skin"


def discover_skins(roots):
    out = []
    for r in roots:
        r = ROOT / r if not Path(r).is_absolute() else Path(r)
        if (r / "skin.ini").is_file():
            out.append(r)
            continue
        if r.is_dir():
            out += sorted(p for p in r.iterdir() if p.is_dir() and (p / "skin.ini").is_file())
        else:
            print(f"warning: skin path missing: {r}", file=sys.stderr)
    return out


def oracle_dll(explicit):
    if explicit:
        return Path(explicit)
    for cand in [
        ROOT / "tools/lazer-oracle/bin/Release/net10.0/lazer-oracle.dll",
        ROOT / "tools/lazer-oracle/bin/Debug/net10.0/lazer-oracle.dll",
    ]:
        if cand.is_file():
            return cand
    return ROOT / "tools/lazer-oracle/bin/Release/net10.0/lazer-oracle.dll"


def ensure_oracle(dotnet, dll):
    if dll.is_file():
        return
    print(f"oracle DLL missing; building: {dotnet} build tools/lazer-oracle -c Release", flush=True)
    r = subprocess.run([dotnet, "build", "tools/lazer-oracle", "-c", "Release"], cwd=ROOT,
                       capture_output=True, text=True)
    if r.returncode or not dll.is_file():
        raise SystemExit(f"could not build lazer-oracle:\n{(r.stdout + r.stderr)[-4000:]}")


def run_oracle(dotnet, dll, skin_dir, case, dest_json, timeout):
    """Capture one case; retry the known cold-start catch-up cutoff. Returns error str or None."""
    chart, times, extra = CASES[case]
    dest_json.parent.mkdir(parents=True, exist_ok=True)
    cmd = [dotnet, str(dll), "ui-tree", "player", "--require-silent-audio", "--only-present", "--step-ms", "4",
           "--skin", "classic", "--skin-folder", str(skin_dir), "--size", "1920x1080",
           "--pixels", "--playfield-only", "--window", "hidden",
           "--map", str(ROOT / f"reference/maps/{chart}.osu"),
           "--times", ",".join(map(str, times)), *extra, "-o", str(dest_json)]
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("ORACLE_")}
    env.update(ORACLE_REQUIRE_CAUGHT_UP="1", ORACLE_HIDE_REPLAY_OVERLAY="1",
               ORACLE_TIMEOUT_S=str(timeout))
    last = ""
    for attempt in range(1, 4):
        try:
            proc = subprocess.run(cmd, cwd=ROOT, env=env, timeout=timeout + 60,
                                  capture_output=True, text=True)
        except subprocess.TimeoutExpired:
            return f"oracle timeout after {timeout}s (attempt {attempt})"
        detail = (proc.stdout or "") + (proc.stderr or "")
        if proc.returncode == 0 and dest_json.is_file():
            return None
        last = detail.strip().splitlines()[-1] if detail.strip() else f"exit {proc.returncode}"
        if "frame-stability catch-up cut off" in detail:
            print(f"  {case}: catch-up cut off, retrying ({attempt}/3)", flush=True)
            continue
        return f"oracle exit {proc.returncode}: {last}"
    return f"oracle catch-up cut off on all attempts: {last}"


def check_dump(dest_json, case):
    """Validate the dump's snapshot times against the case; return error str or None."""
    chart, times, _ = CASES[case]
    try:
        data = json.loads(dest_json.read_bytes())
    except (OSError, ValueError) as e:
        return f"unreadable oracle dump: {e}"
    got = [int(s["time"]) for s in data.get("snapshots", [])]
    if got != times:
        return f"oracle dump times {got} != case times {times}"
    for s in data["snapshots"]:
        if not (dest_json.parent / s["png"]).is_file():
            return f"oracle dump references missing png {s['png']}"
    return None


def run_rust(skin_dir, chart, dump, out_dir, target_dir):
    """Render osu-rs frames for one (skin, case). Returns error str or None."""
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    env = dict(os.environ)
    env.update({
        "CARGO_TARGET_DIR": str(target_dir),
        "SKIN_SWEEP_SKIN": str(skin_dir),
        "SKIN_SWEEP_DUMP": str(dump),
        "SKIN_SWEEP_MAP": chart,
        "SKIN_SWEEP_OUT": str(out_dir),
    })
    cmd = [cargo, "test", "--profile", "fasttest", "-p", "osu-lazer", "--test", "it",
           "skin_sweep", "--", "--ignored", "--nocapture", "skin_sweep::render"]
    try:
        proc = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=3600)
    except subprocess.TimeoutExpired:
        return "rust render timeout after 3600s"
    if proc.returncode == 0:
        return None
    tail = ((proc.stdout or "") + (proc.stderr or "")).strip().splitlines()
    interesting = [l for l in tail if "panicked" in l or "skin_sweep" in l or "error" in l.lower()]
    return "rust render failed: " + (" | ".join(interesting[-4:]) if interesting else (tail[-1] if tail else "no output"))


def largest_bbox(mask):
    """Bounding box + area of the largest 4-connected component of a boolean mask.

    Row run-length labelling: runs on consecutive rows that overlap (in x) are
    the same component. Returns (x0,y0,x1,y1,area) with x1/y1 exclusive, or None.
    """
    parent = []   # run index -> parent run index
    runs = []     # (y, x0, x1)

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    prev = []  # run indices of the previous row
    for y in range(mask.shape[0]):
        row = mask[y]
        cur = []
        if row.any():
            edges = np.flatnonzero(np.diff(np.concatenate(([0], row.view(np.int8), [0]))))
            for x0, x1 in zip(edges[0::2], edges[1::2]):
                idx = len(runs)
                runs.append((y, int(x0), int(x1)))
                parent.append(idx)
                for p in prev:
                    _, px0, px1 = runs[p]
                    if px0 < x1 and x0 < px1:
                        a, b = find(idx), find(p)
                        if a != b:
                            parent[a] = b
                cur.append(idx)
        prev = cur
    if not runs:
        return None
    comps = {}
    for i, (y, x0, x1) in enumerate(runs):
        c = comps.setdefault(find(i), [x0, y, x1, y + 1, 0])
        c[0], c[1], c[2], c[3] = min(c[0], x0), min(c[1], y), max(c[2], x1), max(c[3], y + 1)
        c[4] += x1 - x0
    x0, y0, x1, y1, area = max(comps.values(), key=lambda c: c[4])
    return x0, y0, x1, y1, area


def diff_frame(laz_path, ours_path, diff_path, side_path, label, write_images=True):
    """Compare one frame pair; write diff + side-by-side; return stats dict."""
    a = np.asarray(Image.open(laz_path).convert("RGB")).astype(np.int16)
    b = np.asarray(Image.open(ours_path).convert("RGB")).astype(np.int16)
    if a.shape != b.shape:
        raise ValueError(f"frame size mismatch: lazer {a.shape} vs ours {b.shape}")
    d = np.abs(a - b)
    mean = float(d.mean())
    mx = d.max(axis=2)
    over = mx > PIXEL_TOL
    pct = float(over.mean() * 100.0)
    bb = largest_bbox(over)
    bbox_s = f"{bb[0]},{bb[1]}-{bb[2]},{bb[3]}({bb[4]}px)" if bb else "-"

    if not write_images:
        return {"mean": mean, "pct": pct, "bbox": bbox_s}
    amp = np.clip(d.astype(np.int32) * 3, 0, 255).astype(np.uint8)
    amp[over] = (255, 0, 0)
    if bb:
        x0, y0, x1, y1, _ = bb
        amp[max(0, y0 - 3):y0 + 1, x0:x1] = (255, 255, 0)
        amp[y1 - 1:min(amp.shape[0], y1 + 3), x0:x1] = (255, 255, 0)
    diff_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(amp).save(diff_path)

    # side-by-side at half size: lazer left, ours right, red box on the largest diff (both, scaled)
    la = np.array(Image.open(laz_path).convert("RGB").resize((960, 540)))
    ob = np.array(Image.open(ours_path).convert("RGB").resize((960, 540)))
    if bb:
        x0, y0, x1, y1, _ = bb
        for img, ox in ((la, 0), (ob, 960)):
            img[max(0, y0 // 2):y0 // 2 + 2, ox + x0 // 2:ox + x1 // 2] = (255, 0, 0)
            img[min(539, y1 // 2 - 1):y1 // 2 + 1, ox + x0 // 2:ox + x1 // 2] = (255, 0, 0)
            img[y0 // 2:y1 // 2, ox + x0 // 2:ox + x0 // 2 + 2] = (255, 0, 0)
            img[y0 // 2:y1 // 2, ox + x1 // 2 - 2:ox + x1 // 2] = (255, 0, 0)
    side = Image.new("RGB", (1920, 540 + 28), (24, 24, 24))
    side.paste(Image.fromarray(la), (0, 28))
    side.paste(Image.fromarray(ob), (960, 28))
    dr = ImageDraw.Draw(side)
    dr.text((8, 8), f"{label}   mean={mean:.2f}  over{PIXEL_TOL}={pct:.3f}%  largest={bbox_s}      [lazer | ours]", fill=(255, 255, 255))
    side_path.parent.mkdir(parents=True, exist_ok=True)
    side.save(side_path)
    return {"mean": mean, "pct": pct, "bbox": bbox_s}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--skin", action="append", help="skin folder (repeatable); default: .assets/test-skins/* and .assets/stable-skins/*")
    ap.add_argument("--out", type=Path, default=Path("/tmp/skin-sweep"))
    ap.add_argument("--only-case", choices=list(CASES), action="append")
    ap.add_argument("--oracle", type=Path, help="lazer-oracle.dll (default: tools/lazer-oracle/bin/Release/...)")
    ap.add_argument("--dotnet", default=shutil.which("dotnet") or "/opt/homebrew/bin/dotnet")
    ap.add_argument("--cargo-target-dir", type=Path, default=Path.home() / "cargo-target-skinsweep")
    ap.add_argument("--timeout", type=int, default=600, help="seconds per oracle run")
    ap.add_argument("--force", action="store_true", help="recapture/re-render even when outputs exist")
    ap.add_argument("--no-images", action="store_true", help="only stats (no diff/side-by-side PNGs)")
    args = ap.parse_args()

    try:
        import numpy  # noqa: F401
        from PIL import Image  # noqa: F401
    except ImportError as e:
        print(f"sweep needs numpy and Pillow: {e}", file=sys.stderr)
        return 2

    skins = discover_skins(args.skin or [".assets/test-skins", ".assets/stable-skins"])
    cases = args.only_case or list(CASES)
    if not skins:
        print("no skins found (looked in .assets/test-skins, .assets/stable-skins; pass --skin)", file=sys.stderr)
        return 2
    dll = oracle_dll(args.oracle)
    ensure_oracle(args.dotnet, dll)
    out_root = args.out if args.out.is_absolute() else ROOT / args.out
    out_root.mkdir(parents=True, exist_ok=True)

    rows, errors = [], []
    for skin_dir in skins:
        sname = skin_dir.name
        sdir = out_root / slug(sname)
        print(f"== skin {sname} ({skin_dir})", flush=True)
        for case in cases:
            chart, times, _ = CASES[case]
            odir = sdir / "oracle" / case
            dump = odir / f"{case}.json"
            udir = sdir / "ours" / case
            err = None
            if args.force or not dump.is_file() or (err := check_dump(dump, case)) is not None:
                e = run_oracle(args.dotnet, dll, skin_dir, case, dump, args.timeout)
                err = e or check_dump(dump, case)
                if err:
                    print(f"  {case}: SKIP oracle: {err}", flush=True)
                    errors.append((sname, case, f"oracle: {err}"))
                    continue
            expected_ours = [udir / f"{chart}.t{t}.png" for t in times]
            if args.force or not all(p.is_file() for p in expected_ours):
                e = run_rust(skin_dir, chart, dump, udir, args.cargo_target_dir)
                missing = [str(p) for p in expected_ours if not p.is_file()]
                if e or missing:
                    msg = e or f"missing frames: {missing}"
                    print(f"  {case}: SKIP rust: {msg}", flush=True)
                    errors.append((sname, case, f"rust: {msg}"))
                    continue
            data = json.loads(dump.read_bytes())
            for snap in data["snapshots"]:
                t = int(snap["time"])
                laz_png = odir / snap["png"]
                ours_png = udir / f"{chart}.t{t}.png"
                label = f"{sname} {case} ({chart}) t={t}"
                try:
                    st = diff_frame(laz_png, ours_png,
                                    sdir / "diff" / case / f"{chart}.t{t}.diff.png",
                                    sdir / "side" / f"{case}-t{t}.png", label,
                                    write_images=not args.no_images)
                except Exception as e:  # noqa: BLE001 - record and continue the sweep
                    errors.append((sname, case, f"t={t}: {e}"))
                    print(f"  {case} t={t}: SKIP diff: {e}", flush=True)
                    continue
                row = {"skin": sname, "case": case, "map": chart, "time": t, **st,
                       "side": str(sdir / "side" / f"{case}-t{t}.png")}
                rows.append(row)
                print(f"{sname}\t{case}\t{chart}\tt={t}\tmean={st['mean']:.3f}\tover{PIXEL_TOL}={st['pct']:.4f}%\tlargest={st['bbox']}", flush=True)

    rows.sort(key=lambda r: (-r["pct"], -r["mean"]))
    lines = [f"skin sweep: {len(skins)} skins x {len(cases)} cases, {len(rows)} frames compared, {len(errors)} errors",
             "ranked worst-first (pct of pixels with a channel off by >48, then mean abs error):",
             f"{'mean':>9} {'over48%':>9}  skin  case(map) t  largest-bbox(x0,y0-x1,y1 px)  side-by-side"]
    for r in rows:
        lines.append(f"{r['mean']:9.3f} {r['pct']:9.4f}  {r['skin']}  {r['case']}({r['map']}) t={r['time']}  {r['bbox']}  {r['side']}")
    if errors:
        lines.append("\nerrors:")
        lines += [f"  {s} {c}: {e}" for s, c, e in errors]
    summary = "\n".join(lines) + "\n"
    (out_root / "summary.txt").write_text(summary)
    with open(out_root / "summary.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["skin", "case", "map", "time", "mean", f"pct_over{PIXEL_TOL}", "largest_bbox", "side_by_side"])
        for r in rows:
            w.writerow([r["skin"], r["case"], r["map"], r["time"], f"{r['mean']:.4f}", f"{r['pct']:.4f}", r["bbox"], r["side"]])
        for s, c, e in errors:
            w.writerow([s, c, "", "", "", "", f"ERROR: {e}", ""])
    print(summary)
    print(f"wrote {out_root / 'summary.txt'} and {out_root / 'summary.csv'}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
