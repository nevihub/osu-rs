#!/usr/bin/env python
"""Compares lazer ui-tree dumps and the PNG frames saved with them (contract: docs/LAZER-PORT.md, checks 1 and 2).

Run it isolated:  python -I tools/ui-compare/ui_compare.py <command> ...

  tree  A.json B.json                 layout/state check: nodes matched by hit-object identity or path,
                                      geometry / alpha / colour / text / texture / clip / paint order against the tolerances
  png   A.png B.png [--dump A.json --snap N] [--region NAME=SPEC ...] [--auto-depth D]
                                      pixel check by named region (whole frame always) : mean abs diff and edge-tolerant max
  pair  A.json B.json                 both: every snapshot's tree, and every snapshot's PNG (regions taken from A's dump)
  dirs  FOLDER_A FOLDER_B             run-to-run identity of two capture folders (one line per target)

Region SPEC: x0,y0,x1,y1 (pixels)  |  @path:0.3.1  |  @type:ArgonAccuracyCounter  |  @name:Foo   (the quad's bounding box in the dump)
Exit code 0 = PASS, 1 = FAIL, 2 = usage / input error.

Tolerances (docs/LAZER-PORT.md): geometry 0.5 px at 1920x1080 (scaled with the frame width), colour and alpha 1/255,
text and paint order exact; pixels: mean abs difference 2/255 per region, a larger per-pixel difference only within 1 px of an edge.
"""
import argparse
import json
import os
import sys

GEOM_TOL_1080 = 0.5
COLOUR_TOL = 1.0 / 255.0 + 1e-9
MEAN_TOL = 2.0
PIXEL_TOL = 8.0   # a pixel may differ by more than this only if a 1 px shift of the other image explains it


# ---------------------------------------------------------------- tree

def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _anchor_keys(nodes):
    """key per node: hit_object nodes by (class, hit object type, start time); their descendants by that key + relative path;
    everything else by its path. Duplicate keys get '#n'."""
    anchors = {}
    seen = {}
    keys = []
    for n in nodes:
        path = n["path"]
        ho = n.get("hit_object")
        if ho:
            key = "ho:%s/%s@%s" % (n["type"], ho["type"], ho["start_time"])
            anchors[path] = key
        else:
            key = None
            p = path
            while "." in p:
                p = p.rsplit(".", 1)[0]
                if p in anchors:
                    key = anchors[p] + "/" + path[len(p) + 1:]
                    break
            if key is None:
                key = "p:" + path
        c = seen.get(key, 0)
        seen[key] = c + 1
        if c:
            key = "%s#%d" % (key, c)
            if n.get("hit_object"):
                anchors[path] = key
        keys.append(key)
    return keys


def _num(a, b):
    """absolute difference of two JSON values that should be numbers; None when they are not comparable numbers."""
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool):
        return abs(a - b)
    return None


def _flat(v):
    if isinstance(v, list):
        out = []
        for x in v:
            out.extend(_flat(x))
        return out
    if isinstance(v, dict):
        out = []
        for k in sorted(v):
            out.extend(_flat(v[k]))
        return out
    return [v]


def _vec_diff(a, b):
    """max abs difference of two flat numeric structures; (None, reason) when the shapes or non-numbers differ."""
    fa, fb = _flat(a), _flat(b)
    if len(fa) != len(fb):
        return None, "length %d vs %d" % (len(fa), len(fb))
    m = 0.0
    for x, y in zip(fa, fb):
        d = _num(x, y)
        if d is None:
            if x != y:
                return None, "%r vs %r" % (x, y)
            continue
        m = max(m, d)
    return m, None


class Stats:
    def __init__(self):
        self.fails = []        # (category, message)
        self.max = {}          # category -> max difference seen (even when within tolerance)
        self.checked = {}

    def seen(self, cat, d):
        self.checked[cat] = self.checked.get(cat, 0) + 1
        if d is not None and d > self.max.get(cat, 0.0):
            self.max[cat] = d

    def fail(self, cat, msg):
        self.fails.append((cat, msg))


def label(n, key):
    s = n["type"]
    if n.get("name"):
        s += "(%s)" % n["name"]
    return "%s [%s]" % (s, key if len(key) < 60 else key[:57] + "...")


def compare_nodes(a, b, key, st, geom_tol, flags):
    lab = label(a, key)
    if flags["types"] and a["type"] != b["type"]:
        st.fail("type", "%s: type %s vs %s" % (lab, a["type"], b["type"]))
    st.seen("type", None)
    if a.get("load_state") != b.get("load_state"):
        st.fail("state", "%s: load_state %s vs %s" % (lab, a.get("load_state"), b.get("load_state")))
    if "present" not in a or "present" not in b:
        return
    if a["present"] != b["present"]:
        st.fail("present", "%s: present %s vs %s" % (lab, a["present"], b["present"]))
        return
    st.seen("present", None)
    if not a["present"]:
        return   # not drawn: nothing else counts

    def geom(field, tol=geom_tol, cat="geometry"):
        if field not in a and field not in b:
            return
        if field not in a or field not in b:
            st.fail(cat, "%s: %s only in %s" % (lab, field, "A" if field in a else "B"))
            return
        d, why = _vec_diff(a[field], b[field])
        if d is None:
            st.fail(cat, "%s: %s differs (%s)" % (lab, field, why))
            return
        st.seen(cat if field == "quad" else cat + ":" + field, d)
        if d > tol:
            st.fail(cat, "%s: %s differs by %.4f px (tolerance %.3f)" % (lab, field, d, tol))

    geom("quad")
    if flags["local"]:
        for f in ("draw_size", "position", "size", "padding", "scale", "rotation", "shear", "texture_rect"):
            geom(f)
    else:
        geom("texture_rect")
    geom("path_vertices")
    geom("path_radius")

    # alpha and colour as drawn
    if "alpha" in a and "alpha" in b:
        d = _num(a["alpha"], b["alpha"])
        st.seen("alpha", d)
        if d is not None and d > COLOUR_TOL:
            st.fail("alpha", "%s: alpha %.5f vs %.5f (diff %.5f, tolerance %.5f)" % (lab, a["alpha"], b["alpha"], d, COLOUR_TOL))
    for f in ("draw_colour", "colour", "border_colour"):
        if f in a or f in b:
            if f not in a or f not in b:
                st.fail("colour", "%s: %s only in %s" % (lab, f, "A" if f in a else "B"))
                continue
            d, why = _vec_diff(a[f], b[f])
            if d is None:
                st.fail("colour", "%s: %s differs (%s)" % (lab, f, why))
                continue
            st.seen("colour", d)
            if d > COLOUR_TOL:
                st.fail("colour", "%s: %s differs by %.5f (tolerance %.5f)" % (lab, f, d, COLOUR_TOL))

    # exact fields
    for f in ("blending", "text", "font", "shadow", "spacing", "multiline", "truncate", "masking", "corner_exponent",
              "masking_smoothness", "edge_effect", "buffered", "fill_mode"):
        if a.get(f) != b.get(f):
            cat = "text" if f in ("text", "font", "shadow", "spacing", "multiline", "truncate") else "clip" if f in ("masking", "corner_exponent", "masking_smoothness") else "state"
            st.fail(cat, "%s: %s %r vs %r" % (lab, f, a.get(f), b.get(f)))
    st.seen("text", None)
    for f in ("corner_radius", "border_thickness"):
        if f in a or f in b:
            d = _num(a.get(f, 0), b.get(f, 0))
            st.seen("clip", d)
            if d is None or d > geom_tol:
                st.fail("clip", "%s: %s %r vs %r" % (lab, f, a.get(f), b.get(f)))
    ta, tb = a.get("texture"), b.get("texture")
    if (ta is None) != (tb is None):
        st.fail("texture", "%s: texture only in %s" % (lab, "A" if ta else "B"))
    elif ta is not None:
        st.seen("texture", None)
        if (ta.get("width"), ta.get("height")) != (tb.get("width"), tb.get("height")):
            st.fail("texture", "%s: texture size %sx%s vs %sx%s" % (lab, ta.get("width"), ta.get("height"), tb.get("width"), tb.get("height")))
        if ta.get("name") and tb.get("name") and ta.get("name") != tb.get("name"):
            st.fail("texture", "%s: texture name %s vs %s" % (lab, ta.get("name"), tb.get("name")))
        if ta.get("store") and tb.get("store") and ta.get("store") != tb.get("store"):
            st.fail("texture", "%s: texture from %s vs %s" % (lab, ta.get("store"), tb.get("store")))
    ha, hb = a.get("hit_object"), b.get("hit_object")
    if ha and hb:
        for f in ("state", "result"):
            if ha.get(f) != hb.get(f):
                st.fail("state", "%s: hit_object.%s %s vs %s" % (lab, f, ha.get(f), hb.get(f)))


def compare_snapshot(sa, sb, size, flags, only_present_structure=True):
    st = Stats()
    geom_tol = GEOM_TOL_1080 * (size[0] / 1920.0)
    ka, kb = _anchor_keys(sa["nodes"]), _anchor_keys(sb["nodes"])
    ia = {k: n for k, n in zip(ka, sa["nodes"])}
    ib = {k: n for k, n in zip(kb, sb["nodes"])}
    for k, n in ia.items():
        if k not in ib:
            if n.get("present") or not only_present_structure:
                st.fail("structure", "%s: only in A" % label(n, k))
    for k, n in ib.items():
        if k not in ia:
            if n.get("present") or not only_present_structure:
                st.fail("structure", "%s: only in B" % label(n, k))
    for k, n in ia.items():
        if k in ib:
            compare_nodes(n, ib[k], k, st, geom_tol, flags)
    # paint order: present nodes, in pre-order, restricted to the nodes both have
    oa = [k for k, n in zip(ka, sa["nodes"]) if n.get("present") and k in ib and ib[k].get("present")]
    ob = [k for k, n in zip(kb, sb["nodes"]) if n.get("present") and k in ia and ia[k].get("present")]
    st.seen("order", None)
    if oa != ob:
        i = next((i for i, (x, y) in enumerate(zip(oa, ob)) if x != y), min(len(oa), len(ob)))
        st.fail("order", "paint order differs at present node #%d: A has %s, B has %s" % (i, oa[i] if i < len(oa) else None, ob[i] if i < len(ob) else None))
    st.seen("nodes", None)
    st.checked["nodes_matched"] = sum(1 for k in ia if k in ib)
    return st


def cmd_tree(args):
    A, B = load(args.a), load(args.b)
    return report_tree(A, B, args)


def report_tree(A, B, args, quiet=False):
    flags = {"local": args.local, "types": not args.ignore_type}
    size = A.get("size", [1920, 1080])
    ok = True
    if A.get("size") != B.get("size"):
        print("FAIL: frame size %s vs %s" % (A.get("size"), B.get("size")))
        return False
    if len(A["snapshots"]) != len(B["snapshots"]):
        print("FAIL: %d vs %d snapshots" % (len(A["snapshots"]), len(B["snapshots"])))
        return False
    for i, (sa, sb) in enumerate(zip(A["snapshots"], B["snapshots"])):
        if abs(sa["time"] - sb["time"]) > 1e-6:
            print("FAIL: snapshot %d times %s vs %s" % (i, sa["time"], sb["time"]))
            ok = False
            continue
        st = compare_snapshot(sa, sb, size, flags)
        mx = ", ".join("%s %.4g" % (k, v) for k, v in sorted(st.max.items()) if ":" not in k)
        status = "PASS" if not st.fails else "FAIL"
        print("tree t=%-8s %s  nodes matched %d  (max diffs: %s)" % (sa["time"], status, st.checked.get("nodes_matched", 0), mx or "none"))
        if st.fails:
            ok = False
            cats = {}
            for c, m in st.fails:
                cats[c] = cats.get(c, 0) + 1
            print("   failures by category: " + ", ".join("%s=%d" % (c, n) for c, n in sorted(cats.items())))
            for c, m in st.fails[:args.show]:
                print("   [%s] %s" % (c, m))
            if len(st.fails) > args.show:
                print("   ... %d more" % (len(st.fails) - args.show))
    return ok


# ---------------------------------------------------------------- png

def _np():
    import numpy as np
    return np


def load_png(path):
    from PIL import Image
    import numpy as np
    im = Image.open(path).convert("RGB")
    return np.asarray(im, dtype=np.int16)


def region_diff(a, b):
    """a, b: H x W x 3 int16. Returns (mean abs diff over channels in 0..255, edge-tolerant max, plain max, count over PIXEL_TOL after tolerance)."""
    np = _np()
    d = np.abs(a - b).max(axis=2)
    mean = float(np.abs(a - b).mean())
    # tolerant difference: smallest difference to the other image within a 1 px neighbourhood, taken both ways
    h, w = d.shape
    best_ab = np.full((h, w), 255, dtype=np.int16)
    best_ba = np.full((h, w), 255, dtype=np.int16)
    pa = np.pad(a, ((1, 1), (1, 1), (0, 0)), mode="edge")
    pb = np.pad(b, ((1, 1), (1, 1), (0, 0)), mode="edge")
    for dy in range(3):
        for dx in range(3):
            sb = pb[dy:dy + h, dx:dx + w]
            sa = pa[dy:dy + h, dx:dx + w]
            best_ab = np.minimum(best_ab, np.abs(a - sb).max(axis=2))
            best_ba = np.minimum(best_ba, np.abs(b - sa).max(axis=2))
    tol = np.maximum(best_ab, best_ba)
    return mean, int(tol.max()) if tol.size else 0, int(d.max()) if d.size else 0, int((tol > PIXEL_TOL).sum())


def quad_bbox(n, w, h):
    q = n["quad"]
    xs, ys = q[0::2], q[1::2]
    x0, y0, x1, y1 = min(xs), min(ys), max(xs), max(ys)
    return (max(0, int(x0 // 1)), max(0, int(y0 // 1)), min(w, int(-(-x1 // 1))), min(h, int(-(-y1 // 1))))


def find_node(snap, spec):
    kind, _, val = spec.partition(":")
    for n in snap["nodes"]:
        if "quad" not in n or not n.get("present"):
            continue
        if kind == "@path" and n["path"] == val:
            return n
        if kind == "@type" and n["type"] == val:
            return n
        if kind == "@name" and n.get("name") == val:
            return n
    return None


def parse_regions(specs, snap, w, h):
    out = []
    for s in specs or []:
        name, _, spec = s.partition("=")
        if spec.startswith("@"):
            if snap is None:
                raise SystemExit("region %s needs --dump" % s)
            n = find_node(snap, spec)
            if n is None:
                raise SystemExit("region %s: no present node found in the dump" % s)
            out.append((name, quad_bbox(n, w, h)))
        else:
            x0, y0, x1, y1 = [int(float(v)) for v in spec.split(",")]
            out.append((name, (x0, y0, x1, y1)))
    return out


def auto_regions(snap, w, h, depth, min_area=2500, cap=30):
    out, seen = [], set()
    for n in snap["nodes"]:
        if "quad" not in n or not n.get("present") or n["depth"] < 1 or n["depth"] > depth:
            continue
        dc = n.get("draw_colour")
        if isinstance(dc, list) and dc[3] < 0.02:
            continue
        bb = quad_bbox(n, w, h)
        if (bb[2] - bb[0]) * (bb[3] - bb[1]) < min_area or bb in seen:
            continue
        if bb == (0, 0, w, h):
            continue
        seen.add(bb)
        name = n["type"] + ("(%s)" % n["name"] if n.get("name") else "") + "[" + n["path"] + "]"
        out.append((name, bb))
        if len(out) >= cap:
            break
    return out


def report_png(pa, pb, regions, args):
    a, b = load_png(pa), load_png(pb)
    if a.shape != b.shape:
        print("FAIL: image sizes %s vs %s" % (a.shape[:2][::-1], b.shape[:2][::-1]))
        return False
    h, w = a.shape[:2]
    ok = True
    rows = [("<whole frame>", (0, 0, w, h))] + regions
    for name, (x0, y0, x1, y1) in rows:
        if x1 <= x0 or y1 <= y0:
            continue
        mean, tmax, pmax, nbad = region_diff(a[y0:y1, x0:x1], b[y0:y1, x0:x1])
        bad = mean > args.mean_tol or tmax > args.pixel_tol
        ok = ok and not bad
        if bad or args.verbose or name == "<whole frame>":
            print("   %-4s %-52s mean %.3f  edge-tolerant max %3d  plain max %3d  pixels over %g: %d" % (
                "FAIL" if bad else "ok", name[:52], mean, tmax, pmax, args.pixel_tol, nbad))
    return ok


def cmd_png(args):
    snap = None
    if args.dump:
        D = load(args.dump)
        snap = D["snapshots"][args.snap]
    a = load_png(args.a)
    h, w = a.shape[:2]
    regions = parse_regions(args.region, snap, w, h)
    if args.auto_depth and snap is not None:
        regions += auto_regions(snap, w, h, args.auto_depth)
    return report_png(args.a, args.b, regions, args)


def cmd_pair(args):
    A, B = load(args.a), load(args.b)
    ok = report_tree(A, B, args)
    da, db = os.path.dirname(os.path.abspath(args.a)), os.path.dirname(os.path.abspath(args.b))
    for i, (sa, sb) in enumerate(zip(A["snapshots"], B["snapshots"])):
        if "png" not in sa or "png" not in sb:
            continue
        pa, pb = os.path.join(da, sa["png"]), os.path.join(db, sb["png"])
        w, h = A["size"]
        regions = parse_regions(args.region, sa, w, h) + auto_regions(sa, w, h, args.auto_depth)
        print("png  t=%s  %s vs %s" % (sa["time"], sa["png"], sb["png"]))
        ok = report_png(pa, pb, regions, args) and ok
    print("RESULT: " + ("PASS" if ok else "FAIL"))
    return ok


def cmd_dirs(args):
    """run-to-run identity of two capture folders: one line per target (tree verdict, exact PNG identity, largest pixel difference)."""
    import glob
    np = _np()
    ok = True
    flags = {"local": True, "types": True}   # --local: position, size, scale, ... as well
    print("%-24s %5s  %-28s %-34s" % ("target", "snaps", "tree (all fields, local too)", "png (exactly equal / max diff / pixels differing)"))
    for fa in sorted(glob.glob(os.path.join(args.a, "*.json"))):
        fb = os.path.join(args.b, os.path.basename(fa))
        if not os.path.exists(fb):
            print("%-24s missing in B" % os.path.basename(fa))
            ok = False
            continue
        A, B = load(fa), load(fb)
        tfail = 0
        for sa, sb in zip(A["snapshots"], B["snapshots"]):
            tfail += len(compare_snapshot(sa, sb, A["size"], flags).fails)
        same = tot = 0
        pmax = npix = 0
        for sa, sb in zip(A["snapshots"], B["snapshots"]):
            if "png" in sa and "png" in sb:
                a = load_png(os.path.join(args.a, sa["png"]))
                b = load_png(os.path.join(args.b, sb["png"]))
                d = np.abs(a - b).max(axis=2)
                tot += 1
                same += int(d.max() == 0)
                pmax = max(pmax, int(d.max()))
                npix += int((d > 0).sum())
        good = tfail == 0 and same == tot and len(A["snapshots"]) == len(B["snapshots"])
        ok = ok and good
        print("%-24s %5d  %-28s %d/%d equal, max %d, %d px   %s" % (os.path.basename(fa)[:-5], len(A["snapshots"]), "identical" if tfail == 0 else "%d differences" % tfail, same, tot, pmax, npix, "" if good else "<-- DIFFERS"))
    print("RESULT: " + ("PASS" if ok else "FAIL"))
    return ok


def main(argv):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)

    def common(sp):
        sp.add_argument("--show", type=int, default=12, help="failures printed per snapshot")
        sp.add_argument("--local", action="store_true", help="also compare local layout inputs (position, size, scale, anchors' results)")
        sp.add_argument("--ignore-type", action="store_true", help="do not compare C# class names (comparing with another implementation)")

    def pngopts(sp):
        sp.add_argument("--region", action="append", metavar="NAME=SPEC")
        sp.add_argument("--auto-depth", type=int, default=3, help="also compare the bounding box of every present node up to this depth (0 = off)")
        sp.add_argument("--mean-tol", type=float, default=MEAN_TOL)
        sp.add_argument("--pixel-tol", type=float, default=PIXEL_TOL)
        sp.add_argument("-v", "--verbose", action="store_true", help="print every region, not only failures")

    t = sub.add_parser("tree"); t.add_argument("a"); t.add_argument("b"); common(t); t.set_defaults(f=cmd_tree)
    g = sub.add_parser("png"); g.add_argument("a"); g.add_argument("b"); g.add_argument("--dump"); g.add_argument("--snap", type=int, default=0); pngopts(g); g.set_defaults(f=cmd_png)
    r = sub.add_parser("pair"); r.add_argument("a"); r.add_argument("b"); common(r); pngopts(r); r.set_defaults(f=cmd_pair)
    d = sub.add_parser("dirs", help="compare two capture folders (two fresh runs): run-to-run identity")
    d.add_argument("a"); d.add_argument("b"); d.set_defaults(f=cmd_dirs)
    args = p.parse_args(argv)
    ok = args.f(args)
    if args.cmd not in ("pair", "dirs"):
        print("RESULT: " + ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
