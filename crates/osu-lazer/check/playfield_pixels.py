"""Pixel check of the playfield against lazer's own frames (oracle `ui-tree player ... --pixels --playfield-only`: the HUD and the
background are not drawn, so both frames show the hit objects, follow points, judgements, cursor and its trail over black).

Run isolated:  python -I crates/osu-lazer/check/playfield_pixels.py <oracle dump.json> <our dir> <our png prefix> [--mean-tol 2] [-v]
    e.g.       python -I crates/osu-lazer/check/playfield_pixels.py <dir>/argon-repeat.json out repeat_sliders

The oracle's PNGs are next to its dump. Our PNGs are `<our dir>/<prefix>.t<time>.png` (`examples/playfield_check`). Per snapshot the script
compares, with the numbers of `tools/ui-compare/ui_compare.py png` (mean abs difference over the three channels 0..255, the largest difference
after allowing a 1 px shift, the plain largest difference, the pixels over the tolerance after the shift):

- `<whole frame>`;
- `slider <n>`: the screen quad of every present `*DrawableSliderPath` of the oracle's dump (the slider body with whatever is drawn over it);
- `cursor`: a square of `--cursor-box` px (default 300) around the oracle's `OsuCursor`, where the trail is.

`--skip-overlay` replaces `<whole frame>` by the parts of it that the replay overlay of lazer's `ReplayPlayer` (the "Watching ... play ..." text
and the settings gear, which `--playfield-only` does not hide and which we do not draw) does not touch: `top`, `body`, `right`. That is
how a frame is judged as a whole (the flashlight's edge, what a break leaves of the playfield): `mods_playfield.rs` runs it so.

`--region name:x0,y0,x1,y1` (repeatable, pixels at the frame's own size) adds a region of the frame to judge; with `--only-regions` the
named regions are all that is judged (the parts the caller names, as `--skip-overlay` does, but chosen by the caller: for the spinner, the
disc and its glows without the text above and below it, whose glyph edges are a known difference of the text atlas).

Exit code 0 when every region is within the mean tolerance (2/255) and the edge-tolerant maximum (8/255), 1 otherwise; `-v` prints every region.
"""
import argparse
import importlib.util
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
UI_COMPARE = os.path.join(HERE, "..", "..", "..", "tools", "ui-compare", "ui_compare.py")


def load_ui_compare():
    spec = importlib.util.spec_from_file_location("ui_compare", UI_COMPARE)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dump")
    p.add_argument("ours")
    p.add_argument("prefix")
    p.add_argument("--mean-tol", type=float, default=2.0)
    p.add_argument("--pixel-tol", type=float, default=8.0)
    p.add_argument("--cursor-box", type=int, default=300)
    p.add_argument("--skip-overlay", action="store_true")
    p.add_argument("--region", action="append", default=[], metavar="NAME:X0,Y0,X1,Y1")
    p.add_argument("--only-regions", action="store_true")
    p.add_argument("--mask-type", action="append", default=[], metavar="TYPE",
                   help="blacken, in both pictures, the quad of every present node of this exact type (a drawable that is random in lazer, "
                        "say the judgement's ParticleExplosion, or one that is not ported yet and is judged elsewhere)")
    p.add_argument("--mask-pad", type=int, default=0, help="grow each --mask-type box by this many pixels on every side (a particle flies past its node's quad)")
    p.add_argument("-v", "--verbose", action="store_true")
    args = p.parse_args()
    uc = load_ui_compare()
    masks = []  # the boxes of the snapshot being judged

    real_load = uc.load_png

    def load_masked(path):
        a = real_load(path)
        h, w = a.shape[:2]
        for (x0, y0, x1, y1) in masks:
            a[max(0, y0):min(h, y1), max(0, x0):min(w, x1)] = 0
        return a
    uc.load_png = load_masked
    with open(args.dump, encoding="utf-8") as f:
        dump = json.load(f)
    gold_dir = os.path.dirname(os.path.abspath(args.dump))
    ok = True
    for snap in dump["snapshots"]:
        t = snap["time"]
        pa = os.path.join(gold_dir, snap["png"])
        pb = os.path.join(args.ours, "%s.t%d.png" % (args.prefix, t))
        masks.clear()
        a = real_load(pa)
        h, w = a.shape[:2]
        masks.extend((b[0] - args.mask_pad, b[1] - args.mask_pad, b[2] + args.mask_pad, b[3] + args.mask_pad) for b in (uc.quad_bbox(n, w, h) for n in snap["nodes"] if n.get("present") and "quad" in n and n["type"] in args.mask_type))
        regions = []
        n_slider = 0
        for n in snap["nodes"]:
            if not n.get("present") or "quad" not in n:
                continue
            if n["type"].endswith("DrawableSliderPath") and n.get("draw_colour", [0, 0, 0, 1])[3] > 0.02:
                n_slider += 1
                regions.append(("slider %d" % n_slider, uc.quad_bbox(n, w, h)))
            elif n["type"] == "OsuCursor":
                q = n["quad"]
                cx, cy = (q[0] + q[4]) / 2, (q[1] + q[5]) / 2
                r = args.cursor_box // 2
                regions.append(("cursor", (max(0, int(cx - r)), max(0, int(cy - r)), min(w, int(cx + r)), min(h, int(cy + r)))))
        if args.only_regions:
            regions = []
        for spec in args.region:
            name, box = spec.rsplit(":", 1)
            x0, y0, x1, y1 = (int(v) for v in box.split(","))
            regions.append((name, (x0, y0, min(w, x1), min(h, y1))))
        if args.skip_overlay:
            # the overlay's text runs along y 140-165 (sliding in from the left at the start), the gear is at x 1860-1920, y 230-290 (at 1920x1080)
            regions += [("top", (0, 0, w, 120)), ("body", (0, 175, 1850, h)), ("right", (1850, 290, w, h))]
        print("t=%d (gameplay %.0f ms)" % (t, snap["gameplay_time"]))
        class A:  # the options report_png reads
            mean_tol = args.mean_tol
            pixel_tol = args.pixel_tol
            verbose = args.verbose
        A.skip_whole = args.skip_overlay or args.only_regions
        ok = uc.report_png(pa, pb, regions, A) and ok
    print("OK: every region within tolerance" if ok else "FAIL: some regions differ")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
