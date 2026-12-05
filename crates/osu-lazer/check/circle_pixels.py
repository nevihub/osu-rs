"""Pixel check of the hit circles against the oracle frames, per circle, with everything else the oracle draws masked out.

Run isolated:  python -I crates/osu-lazer/check/circle_pixels.py <golden dir> <our dir> <set>-<height>
    e.g.       python -I crates/osu-lazer/check/circle_pixels.py reference/golden/ui/circle out player-argon-hit-1080

The oracle frame holds the whole game screen (HUD, cursor, judgements, follow points, background); ours holds the circles over the
oracle's own circle-free frame (`player-argon-<h>.t3000.png`, drawn by circle_check as four textures). Per snapshot and per present
DrawableHitCircle of the oracle dump the script compares the region of that circle:

- region: the bounding box of the quads of the circle's present drawables that have a visible colour, grown by the radius of their
  edge effects (the glow of the flash);
- mask: every pixel inside the bounding box of a quad of any other present drawable of the oracle dump that draws something (a leaf
  with a visible colour, or a drawable with a border or edge effect; not the large layers), of that snapshot and of the circle-free
  frame, grown by 2 px. Masked pixels count in neither image. The report gives the masked share of the region;
- numbers (as `tools/ui-compare/ui_compare.py png`): mean abs difference over the unmasked pixels of the three channels (0..255),
  the largest difference after allowing a 1 px shift, the plain largest difference, and the pixels over the tolerance after the shift.
  Tolerance: mean 2/255, edge-tolerant maximum 8/255.

Exit code 0 when every checked region is within tolerance, 1 otherwise.
"""
import importlib.util
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
UI_COMPARE = os.path.join(HERE, "..", "..", "..", "tools", "ui-compare", "ui_compare.py")

MIN_ALPHA = 0.004     # a drawable with less alpha draws nothing visible
BIG_LAYER = 0.55      # a quad larger than this share of the frame is a layer, not a thing drawn at the circle
GROW = 2              # px added around every masked quad
MIN_UNMASKED = 0.10   # a region with less unmasked area than this is reported as not checked


def load_ui_compare():
    spec = importlib.util.spec_from_file_location("ui_compare", UI_COMPARE)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def alpha_of(n):
    dc = n.get("draw_colour")
    if isinstance(dc, list):
        return dc[3]
    if isinstance(dc, dict):
        return max(dc[k][3] for k in ("tl", "tr", "bl", "br"))
    return 1.0


def bbox(n):
    q = n["quad"]
    xs, ys = q[0::2], q[1::2]
    return min(xs), min(ys), max(xs), max(ys)


def circle_roots(nodes):
    return [n["path"] for n in nodes if n["type"] == "DrawableHitCircle" and n.get("hit_object") is not None and n.get("present")]


def in_roots(path, roots):
    return any(path == r or path.startswith(r + ".") for r in roots)


def circle_region(nodes, root, w, h):
    boxes = []
    for n in nodes:
        p = n["path"]
        if not (p == root or p.startswith(root + ".")):
            continue
        if not n.get("present") or "quad" not in n or alpha_of(n) < MIN_ALPHA:
            continue
        x0, y0, x1, y1 = bbox(n)
        ee = n.get("edge_effect")
        if isinstance(ee, dict) and ee.get("type") not in (None, "None"):
            r = ee.get("radius", 0)
            x0, y0, x1, y1 = x0 - r, y0 - r, x1 + r, y1 + r
        boxes.append((x0, y0, x1, y1))
    if not boxes:
        return None
    x0 = max(0, int(min(b[0] for b in boxes) // 1))
    y0 = max(0, int(min(b[1] for b in boxes) // 1))
    x1 = min(w, int(-(-max(b[2] for b in boxes) // 1)))
    y1 = min(h, int(-(-max(b[3] for b in boxes) // 1)))
    return (x0, y0, x1, y1)


def foreign_boxes(nodes, roots, w, h):
    """Boxes of what the oracle draws that is not a hit circle."""
    out = []
    for n in nodes:
        p = n["path"]
        if in_roots(p, roots) or not n.get("present") or "quad" not in n or alpha_of(n) < MIN_ALPHA:
            continue
        # what puts pixels on the screen: sprites, text, boxes, slider paths, trails, and composites with a border or an edge effect
        drawer = (
            "texture" in n
            or "text" in n
            or "path_vertices" in n
            or n["type"] in ("Box", "Triangles", "TrianglesV2")
            or "Trail" in n["type"]
            or bool(n.get("border_thickness"))
            or (isinstance(n.get("edge_effect"), dict) and n["edge_effect"].get("type") not in (None, "None"))
        )
        if not drawer:
            continue
        x0, y0, x1, y1 = bbox(n)
        ee = n.get("edge_effect")
        if isinstance(ee, dict) and ee.get("type") not in (None, "None"):
            r = ee.get("radius", 0)
            x0, y0, x1, y1 = x0 - r, y0 - r, x1 + r, y1 + r
        if (x1 - x0) * (y1 - y0) > BIG_LAYER * w * h:
            continue
        out.append((x0, y0, x1, y1))
    return out


def mask_of(boxes, w, h):
    m = np.zeros((h, w), dtype=bool)
    for x0, y0, x1, y1 in boxes:
        a, b = max(0, int(x0 - GROW)), max(0, int(y0 - GROW))
        c, d = min(w, int(x1 + GROW + 1)), min(h, int(y1 + GROW + 1))
        if c > a and d > b:
            m[b:d, a:c] = True
    return m


def grow(b, r):
    """Boolean image grown by r px in every direction (a square structuring element)."""
    out = b.copy()
    for _ in range(r):
        p = np.pad(out, 1)
        out = out | p[:-2, 1:-1] | p[2:, 1:-1] | p[1:-1, :-2] | p[1:-1, 2:] | p[:-2, :-2] | p[:-2, 2:] | p[2:, :-2] | p[2:, 2:]
    return out


def main(argv):
    if len(argv) != 4:
        print(__doc__)
        return 2
    golden, ours, name = argv[1:]
    U = load_ui_compare()
    height = name.rsplit("-", 1)[1]
    with open(os.path.join(golden, name + ".json"), encoding="utf-8") as f:
        A = json.load(f)
    with open(os.path.join(ours, name + ".json"), encoding="utf-8") as f:
        B = json.load(f)
    w, h = A["size"]
    # the circle-free frame the backdrop was taken from
    with open(os.path.join(golden, "player-argon-%s.json" % height), encoding="utf-8") as f:
        bd = json.load(f)["snapshots"][0]
    bd_boxes = foreign_boxes(bd["nodes"], circle_roots(bd["nodes"]), w, h)
    # the backdrop as circle_check draws it: the circle-free frame at BACKDROP_DIM (0.5) of its brightness
    backdrop = np.rint(U.load_png(os.path.join(golden, "player-argon-%s.t3000.png" % height)).astype(np.float32) * 0.5).astype(np.int16)

    ok = True
    for sa, sb in zip(A["snapshots"], B["snapshots"]):
        roots = circle_roots(sa["nodes"])
        print("pixels t=%s (%d circles)" % (sa["time"], len(roots)))
        if not roots:
            continue
        pa = U.load_png(os.path.join(golden, sa["png"]))
        pb = U.load_png(os.path.join(ours, sb["png"]))
        mask = mask_of(foreign_boxes(sa["nodes"], roots, w, h) + bd_boxes, w, h)
        for r in roots:
            reg = circle_region(sa["nodes"], r, w, h)
            node = next(n for n in sa["nodes"] if n["path"] == r)
            label = "circle %s %s" % (node["hit_object"]["start_time"], node["hit_object"]["state"])
            if reg is None:
                continue
            x0, y0, x1, y1 = reg
            m = mask[y0:y1, x0:x1]
            share = float(m.mean())
            if 1.0 - share < MIN_UNMASKED:
                print("   skip %-22s region %4d,%4d..%4d,%4d  masked %3.0f%% (nothing left to compare)" % (label, x0, y0, x1, y1, 100 * share))
                continue
            a = pa[y0:y1, x0:x1].copy()
            b0 = pb[y0:y1, x0:x1]
            b = b0.copy()
            b[m] = a[m]   # a masked pixel is equal in both
            d = np.abs(a - b)
            mean = float(d[~m].mean())
            _, tmax, pmax, nbad = U.region_diff(a, b)
            # what we draw: where our frame differs from the backdrop (the oracle's circle-free frame at the same brightness),
            # grown by 2 px. The strict check is on these pixels: a thing the oracle draws that we do not know about (a cursor
            # trail that sticks out of its quad) is not a circle error; the number of such pixels is reported.
            bd = backdrop[y0:y1, x0:x1]
            ours_support = grow(np.abs(b0 - bd).max(axis=2) > 2, 2) & ~m
            na = np.where(ours_support[..., None], a, 0)
            nb = np.where(ours_support[..., None], b, 0)
            smean = float(np.abs(a - b)[ours_support].mean()) if ours_support.any() else 0.0
            _, stmax, spmax, snbad = U.region_diff(na, nb)
            unexplained = int((((np.abs(a - bd).max(axis=2) > U.PIXEL_TOL) & ~ours_support) & ~m).sum())
            bad = mean > U.MEAN_TOL or stmax > U.PIXEL_TOL or smean > U.MEAN_TOL
            ok = ok and not bad
            print("   %-4s %-22s region %4d,%4d..%4d,%4d  masked %3.0f%%  region mean %.3f | our pixels %6d: mean %.3f  edge-tolerant max %3d  plain max %3d  over %g: %d | oracle-only pixels %d" % (
                "FAIL" if bad else "ok", label, x0, y0, x1, y1, 100 * share, mean, int(ours_support.sum()), smean, stmax, spmax, U.PIXEL_TOL, snbad, unexplained))
    print("RESULT: " + ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
