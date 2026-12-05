#!/usr/bin/env python
"""Plants deliberate errors in a copy of a real ui-tree dump and its PNGs, to prove that ui_compare.py fails on them.

Run isolated:  python -I tools/ui-compare/plant.py <dump.json> <snapshot index> <out dir> [<same dump from a second fresh run>]

Writes into <out dir>:  one folder per planted error, each holding a modified copy of the dump (and of the PNG of that snapshot,
modified the same way where the error is visible in pixels).  tools/ui-compare/prove.sh runs the comparator on every one of them.

Planted errors (the contract's list, docs/LAZER-PORT.md "Checks"):
  move   an element moved 2 px to the right (tree: quad of one text node; png: its region shifted by 2 px)
  glyph  a changed glyph (tree: first letter or digit of a text node replaced; png: one glyph-wide block of the text mirrored)
  alpha  an alpha change of 0.05 (tree: alpha and draw_colour alpha of a node; png: the node's region scaled to 95 %)
  clip   a clip moved slightly (tree: a masking node's quad moved 1 px; png: the last 2 columns inside a clipping container
         replaced by the picture 2 px beyond its edge, as if the clip ended 2 px earlier)
"""
import copy
import json
import os
import shutil
import sys

import numpy as np
from PIL import Image


def quad_bbox(n, w, h):
    q = n["quad"]
    xs, ys = q[0::2], q[1::2]
    return (max(0, int(min(xs))), max(0, int(min(ys))), min(w, int(max(xs)) + 1), min(h, int(max(ys)) + 1))


def present(n):
    return n.get("present") and "quad" in n


def pick_text(snap, w, h):
    """a visible text node with the largest area under 60000 px2 (so it is a label or a counter, not a page)."""
    best = None
    for n in snap["nodes"]:
        if not present(n) or "text" not in n or not n["text"].strip():
            continue
        dc = n.get("draw_colour")
        if isinstance(dc, list) and dc[3] < 0.5:
            continue
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        a = (x1 - x0) * (y1 - y0)
        if 400 < a < 60000 and (best is None or a > best[0]):
            best = (a, n)
    return best[1]


def pick_masking(snap, png, w, h):
    best = None
    for n in snap["nodes"]:
        if not present(n) or not n.get("masking"):
            continue
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        if x1 - x0 < 40 or y1 - y0 < 20 or x1 + 3 >= w or n["depth"] < 2:
            continue
        inside = png[y0:y1, x1 - 2:x1].astype(int)
        outside = png[y0:y1, x1 + 2:x1 + 4].astype(int)
        d = np.abs(inside - outside).mean()
        if best is None or d > best[0]:
            best = (d, n)
    return best[1] if best else None


def write(out, name, dump, snap_index, node_path, tree_edit, png_edit, png_src, png_name):
    d = os.path.join(out, name)
    os.makedirs(d, exist_ok=True)
    dd = copy.deepcopy(dump)
    snap = dd["snapshots"][snap_index]
    node = next(n for n in snap["nodes"] if n["path"] == node_path)
    tree_edit(node)
    # the planted dump keeps only the snapshot under test (index 0), so pair compares it with the same snapshot of the original
    dd["snapshots"] = [snap]
    with open(os.path.join(d, "planted.json"), "w", encoding="utf-8") as f:
        json.dump(dd, f)
    img = np.asarray(Image.open(png_src).convert("RGB")).copy()
    if png_edit:
        png_edit(img, node)
    snap["png"] = png_name
    Image.fromarray(img).save(os.path.join(d, png_name))
    with open(os.path.join(d, "planted.json"), "w", encoding="utf-8") as f:
        json.dump(dd, f)
    with open(os.path.join(d, "node"), "w") as f:
        f.write(node_path + "\n")
    return d


def main(argv):
    dump_path, si, out = argv[0], int(argv[1]), argv[2]
    with open(dump_path, encoding="utf-8") as f:
        dump = json.load(f)
    snap = dump["snapshots"][si]
    w, h = dump["size"]
    png_src = os.path.join(os.path.dirname(os.path.abspath(dump_path)), snap["png"])
    png = np.asarray(Image.open(png_src).convert("RGB"))
    png_name = snap["png"]

    # the unmodified snapshot, as a one-snapshot dump: the control
    ctl = os.path.join(out, "control")
    os.makedirs(ctl, exist_ok=True)
    d0 = copy.deepcopy(dump)
    d0["snapshots"] = [snap]
    with open(os.path.join(ctl, "planted.json"), "w", encoding="utf-8") as f:
        json.dump(d0, f)
    shutil.copy(png_src, os.path.join(ctl, png_name))

    if len(argv) > 3:
        # the same snapshot from a second fresh run: the untouched pair that must PASS
        with open(argv[3], encoding="utf-8") as f:
            other = json.load(f)
        osnap = other["snapshots"][si]
        fr = os.path.join(out, "fresh-run")
        os.makedirs(fr, exist_ok=True)
        other["snapshots"] = [osnap]
        with open(os.path.join(fr, "planted.json"), "w", encoding="utf-8") as f:
            json.dump(other, f)
        shutil.copy(os.path.join(os.path.dirname(os.path.abspath(argv[3])), osnap["png"]), os.path.join(fr, osnap["png"]))

    text = pick_text(snap, w, h)
    tp = text["path"]

    def move_tree(n):
        q = n["quad"]
        n["quad"] = [v + (2.0 if i % 2 == 0 else 0.0) for i, v in enumerate(q)]

    def move_png(img, n):
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        pad = 4
        x0, x1 = max(0, x0 - pad), min(w - 3, x1 + pad)
        reg = img[y0:y1, x0:x1 + 2].copy()
        img[y0:y1, x0 + 2:x1 + 2] = reg[:, :x1 - x0]

    write(out, "move", dump, si, tp, move_tree, move_png, png_src, png_name)

    def glyph_tree(n):
        t = n["text"]
        i = next(i for i, c in enumerate(t) if c.isalnum())
        n["text"] = t[:i] + ("8" if t[i] != "8" else "9") + t[i + 1:]

    def glyph_png(img, n):
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        gw = max(4, (y1 - y0) * 3 // 5)           # about one glyph wide
        img[y0:y1, x0:x0 + gw] = img[y0:y1, x0:x0 + gw][:, ::-1].copy()
        # a mirrored glyph that happens to be symmetric would not show: flip it upside down as well
        img[y0:y1, x0:x0 + gw] = img[y0:y1, x0:x0 + gw][::-1].copy()

    write(out, "glyph", dump, si, tp, glyph_tree, glyph_png, png_src, png_name)

    def alpha_tree(n):
        n["alpha"] = n["alpha"] - 0.05 if n["alpha"] > 0.5 else n["alpha"] + 0.05
        dc = n["draw_colour"]
        if isinstance(dc, list):
            dc[3] = dc[3] - 0.05 if dc[3] > 0.5 else dc[3] + 0.05

    def alpha_png(img, n):
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        reg = img[y0:y1, x0:x1].astype(float) * 0.95
        img[y0:y1, x0:x1] = np.rint(reg).astype(np.uint8)

    write(out, "alpha", dump, si, tp, alpha_tree, alpha_png, png_src, png_name)

    mk = pick_masking(snap, png, w, h)
    if mk is None:
        print("no clipping container with a visible right edge found", file=sys.stderr)
        return 1

    def clip_tree(n):
        q = n["quad"]
        n["quad"] = [v + (1.0 if i % 2 == 0 else 0.0) for i, v in enumerate(q)]

    def clip_png(img, n):
        x0, y0, x1, y1 = quad_bbox(n, w, h)
        img[y0:y1, x1 - 2:x1] = img[y0:y1, x1 + 2:x1 + 4]

    write(out, "clip", dump, si, mk["path"], clip_tree, clip_png, png_src, png_name)
    print("planted in node %s (%s %r) and clip node %s (%s)" % (tp, text["type"], text["text"], mk["path"], mk["type"]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
