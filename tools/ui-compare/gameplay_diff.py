#!/usr/bin/env python
"""Compares our gameplay fixture run (`osu-app --fixture`, crates/osu-app/src/fixture.rs) with lazer's `ui-tree player` oracle target.

usage: python tools/ui-compare/gameplay_diff.py ORACLE.json OURS.json [--report out.json] [--quiet]

ORACLE.json is made by `lazer-oracle ui-tree player --map M --skin classic --only-present --trace --pixels --times ...`,
OURS.json by `osu-app --osu M --skin classic --size 1920x1080 --fixture DIR --times ...`. Snapshots are paired by
gameplay time (oracle `gameplay_time`, ours `gameplay_time`). The PNGs are looked up next to each JSON.

What is compared (the oracle side is the truth):
  parts    every picture lazer's playfield draws (a `Sprite` with a skin texture, a `LegacySpriteText` number, a slider
           body path) against the pictures our drawing code noted (`objects`, `bodies`): matched by hit object
           (type, start time) and skin element; the rest by nearest centre. Per pair: centre, size, rotation, alpha,
           tint.
  samples  the oracle trace's `sample` entries against ours: aligned by name, then time, volume, balance, looping.
  pixels   whole frame, the playfield rectangle, and the box around each hit object's pictures (mean absolute
           difference over RGB, 0..255, and the edge-tolerant maximum of ui_compare).

Run with plain `python` (not -I): it loads `ui_compare.py` from this folder for the PNG functions.
"""
import argparse
import importlib.util
import json
import math
import os
import re
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def _ui_compare():
    spec = importlib.util.spec_from_file_location("ui_compare", os.path.join(HERE, "ui_compare.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# ------------------------------------------------------------------ oracle side

def norm_texture(name):
    """lazer's skin texture name -> the layer names the fixture uses. None: not a playfield piece."""
    n = name.lower()
    n = re.sub(r"@\dx$", "", n)
    n = n.split("/")[-1]
    table = [
        (r"^(hitcircle|sliderstartcircle|sliderendcircle)$", "circle"),
        (r"^(hitcircleoverlay|sliderstartcircleoverlay|sliderendcircleoverlay)$", "overlay"),
        (r"^approachcircle$", "approach"),
        (r"^sliderscorepoint$", "tick"),
        (r"^reversearrow$", "arrow"),
        (r"^sliderb-nd$", "ball-nd"),
        (r"^sliderb-spec$", "ball-spec"),
        (r"^sliderb\d*$", "ball"),
        (r"^sliderfollowcircle(-\d+)?$", "follow-circle"),
        (r"^followpoint(-\d+)?$", "follow-point"),
        (r"^hit(0|50|100|300)[gk]?(-\d+)?$", "judgement"),
        # the small marks of a missed slider part (`LegacyJudgementPieceOld` with lazer's `slidertickmiss` / `sliderendmiss`) and the
        # old skins' tick-hit marks (`LegacyJudgementPieceSliderTickHit`)
        (r"^(slidertickmiss|sliderendmiss|sliderpoint(10|30))$", "judgement"),
        (r"^particle(0|50|100|300)$", "judgement-particle"),
        (r"^lighting$", "lighting"),
        (r"^spinner-[a-z0-9]+$", None),  # kept as is below
        (r"^cursor$", "cursor"),
        (r"^cursormiddle$", "cursormiddle"),
        (r"^star2$", "star"),
    ]
    for pat, layer in table:
        if re.match(pat, n):
            return layer if layer else n
    return None


def quad_geom(q):
    """quad (8 numbers, TL TR BR BL) -> centre, (width, height), rotation in degrees."""
    xs, ys = q[0::2], q[1::2]
    c = (sum(xs) / 4, sum(ys) / 4)
    w = math.hypot(q[2] - q[0], q[3] - q[1])
    h = math.hypot(q[4] - q[2], q[5] - q[3])
    ang = math.degrees(math.atan2(q[3] - q[1], q[2] - q[0]))
    return c, (w, h), ang


def draw_alpha(n):
    dc = n.get("draw_colour")
    if isinstance(dc, dict):
        dc = dc.get("tl")
    return dc[3] if dc else n.get("alpha", 1.0), (dc[:3] if dc else [1, 1, 1])


def oracle_parts(snap):
    """The playfield pieces of one oracle snapshot: a list of dicts like ours."""
    parts, bodies = [], []
    stack = []  # (depth, hit_object key)
    types = []  # (depth, class name)
    nodes_up = []  # (depth, node): the chain of ancestors of the node being read
    for n in snap["nodes"]:
        d = n.get("depth", 0)
        while stack and stack[-1][0] >= d:
            stack.pop()
        while types and types[-1][0] >= d:
            types.pop()
        ho = n.get("hit_object")
        if ho:
            stack.append((d, (ho["type"], round(ho["start_time"], 3))))
        types.append((d, n["type"]))
        nodes_up = [(dd, nn) for dd, nn in nodes_up if dd < d] + [(d, n)]
        key = stack[-1][1] if stack else None
        if not n.get("present") or "quad" not in n:
            continue
        # A node under a dead ancestor is not drawn: osu-framework neither updates nor draws a child that is not alive. The oracle's dump still
        # lists it, with the alpha of its last updated frame. FollowPoint overrides `RemoveWhenNotAlive` to false, so every expired follow point stays
        # in its connection that way (PROVEN: the `FollowPoint` node has "alive": false, its Sprite "alive": true, alpha 0.0073 = the frame before expiry).
        if any(nn.get("alive") is False for _, nn in nodes_up):
            continue
        alpha, rgb = draw_alpha(n)
        if alpha <= 0.0:
            continue  # always-present nodes at alpha 0 draw nothing
        layer = None
        tex = n.get("texture")
        if tex and tex.get("name"):
            layer = norm_texture(tex["name"])
        elif n["type"] == "LegacySpriteText" and key is not None:
            layer = "number"
        if n["type"] == "LegacyDrawableSliderPath" and key is not None:
            # lazer's vertices are local to the path drawable (origin top-left, padded by the radius): bring them to screen px
            # the path's own draw colour is reset to white by the framework, so its alpha is the parent's (the body wrapper's)
            if len(nodes_up) >= 2:
                alpha = draw_alpha(nodes_up[-2][1])[0]
            q, rad, v = n["quad"], n.get("path_radius") or 0.0, n.get("path_vertices", [])
            sc = (q[2] - q[0]) / n["draw_size"][0] if n.get("draw_size") and n["draw_size"][0] else 1.0
            # osu-framework Path.PositionInBoundingBox: vertex - (bounds left, top) + radius
            mx, my = (min(v[0::2]), min(v[1::2])) if v else (0.0, 0.0)
            px = [c for i in range(0, len(v), 2) for c in (q[0] + (v[i] - mx + rad) * sc, q[1] + (v[i + 1] - my + rad) * sc)]
            bodies.append({"object": key, "radius": rad, "alpha": alpha, "vertices": px, "quad": n["quad"], "node": n})
            continue
        if layer is None:
            continue
        # a hit object's own non-playfield sprites (HUD textures, avatars) never map to a layer name, so they are dropped above
        names = [t for _, t in types]
        if layer == "judgement" and "LegacyJudgementPieceNew" in names and "LegacyJudgementPieceOld" in names:
            layer = "judgement-old"  # the temporary old piece inside the new one
        c, sz, ang = quad_geom(n["quad"])
        parts.append({"key": key, "layer": layer, "centre": c, "size": sz, "angle": ang, "alpha": alpha, "rgb": rgb, "text": n.get("text"), "type": n["type"], "path": n["path"]})
    return parts, bodies


# ------------------------------------------------------------------ our side

def ours_parts(snap):
    parts = []
    for o in snap["objects"]:
        layer = o["layer"]
        if layer in ("spinner-rpm-text", "spinner-bonus"):
            layer = "number"  # lazer's texts are all LegacySpriteText nodes: the `number` layer
        if o["colour"][3] <= 0.0:
            continue  # the oracle side drops nodes that draw nothing, so do we
        obj = o.get("object")
        key = (obj["type"], round(obj["start_time"], 3)) if obj else None
        if "quad" in o:
            c, sz, ang = quad_geom(o["quad"])
        else:  # text: centre only
            c, sz, ang = tuple(o["centre"]), (0.0, 0.0), 0.0
        parts.append({"key": key, "about": o.get("about"), "layer": layer, "centre": c, "size": sz, "angle": ang, "alpha": o["colour"][3], "rgb": o["colour"][:3], "text": o.get("text"), "additive": o["additive"]})
    return parts, snap.get("bodies", [])


# ------------------------------------------------------------------ matching

def dist(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def group(parts):
    g = {}
    for p in parts:
        g.setdefault((p["key"], p["layer"]), []).append(p)
    return g


def pair_up(ours, theirs, shift=(0.0, 0.0)):
    """Greedy nearest-centre pairing inside one group, ours moved by `shift` first. Returns (pairs, only_ours, only_theirs)."""
    cand = sorted(((dist((a["centre"][0] + shift[0], a["centre"][1] + shift[1]), b["centre"]), i, j) for i, a in enumerate(ours) for j, b in enumerate(theirs)))
    ui, uj, pairs = set(), set(), []
    for dd, i, j in cand:
        if i in ui or j in uj:
            continue
        ui.add(i)
        uj.add(j)
        pairs.append((ours[i], theirs[j]))
    return pairs, [a for i, a in enumerate(ours) if i not in ui], [b for j, b in enumerate(theirs) if j not in uj]


def angle_diff(a, b):
    d = (a - b + 180) % 360 - 180
    return d


def compare_parts(O, U):
    """O: oracle parts, U: our parts of one snapshot -> (pairs, only_ours, only_lazer)."""
    go, gu = group(O), group(U)
    # a first look at the objects that appear once on both sides gives the whole-picture offset (the playfield shift), so
    # that pieces with no object (judgements, lighting) pair with the right neighbour
    dxs, dys = [], []
    for k in set(go) & set(gu):
        if k[0] is not None and len(go[k]) == 1 and len(gu[k]) == 1:
            dxs.append(go[k][0]["centre"][0] - gu[k][0]["centre"][0])
            dys.append(go[k][0]["centre"][1] - gu[k][0]["centre"][1])
    shift = (statistics.median(dxs), statistics.median(dys)) if dxs else (0.0, 0.0)
    pairs, only_u, only_o = [], [], []
    for k in set(go) | set(gu):
        p, ou, oo = pair_up(gu.get(k, []), go.get(k, []), shift)
        pairs += p
        only_u += ou
        only_o += oo
    # leftovers of the same layer but different object key (a global piece on one side only): pair by centre
    left_u, left_o = {}, {}
    for a in only_u:
        left_u.setdefault(a["layer"], []).append(a)
    for b in only_o:
        left_o.setdefault(b["layer"], []).append(b)
    only_u, only_o = [], []
    for layer in set(left_u) | set(left_o):
        p, ou, oo = pair_up(left_u.get(layer, []), left_o.get(layer, []), shift)
        pairs += [(a, b) for a, b in p if a["key"] is None or b["key"] is None]
        for a, b in p:
            if not (a["key"] is None or b["key"] is None):
                ou.append(a)
                oo.append(b)
        only_u += ou
        only_o += oo
    return pairs, only_u, only_o


# ------------------------------------------------------------------ samples

def sample_name(n):
    n = n.split("/")[-1]
    return re.sub(r"\.(wav|ogg|mp3)$", "", n)


def oracle_samples(doc, offset):
    out = []
    for e in doc.get("trace", []):
        if e.get("kind") == "sample":
            out.append({"t": e["t"] - offset, "name": sample_name(e["name"]), "volume": e["volume"], "balance": e.get("balance", 0), "frequency": e.get("frequency", 1), "looping": e.get("looping", False), "store": e.get("store", "")})
    return out


def our_samples(doc):
    return [{"t": e["t"], "name": sample_name(e["name"]), "volume": e["volume"], "balance": e["balance"], "frequency": e["frequency"], "looping": e["looping"], "event_time": e.get("event_time")} for e in doc.get("trace", [])]


def align_samples(O, U, window=60.0):
    """Pairs samples of the same name, in time order, a pair at most `window` ms apart. Returns pairs, only_ours, only_lazer."""
    pairs, used = [], set()
    for i, o in enumerate(O):
        best = None
        for j, u in enumerate(U):
            if j in used or u["name"] != o["name"] or u["looping"] != o["looping"]:
                continue
            dt = abs(u["t"] - o["t"])
            if dt <= window and (best is None or dt < best[0]):
                best = (dt, j)
        if best:
            used.add(best[1])
            pairs.append((o, U[best[1]]))
    po = {id(p[0]) for p in pairs}
    return pairs, [u for j, u in enumerate(U) if j not in used], [o for o in O if id(o) not in po]


# ------------------------------------------------------------------ report

def shift(img, dx, dy):
    """`img` moved so that what was at (x + dx, y + dy) is at (x, y) (zero fill)."""
    import numpy as np
    out = np.zeros_like(img)
    h, w = img.shape[:2]
    ys0, ys1 = max(0, -dy), min(h, h - dy)
    xs0, xs1 = max(0, -dx), min(w, w - dx)
    if ys1 > ys0 and xs1 > xs0:
        out[ys0:ys1, xs0:xs1] = img[ys0 + dy:ys1 + dy, xs0 + dx:xs1 + dx]
    return out


def med(xs):
    return statistics.median(xs) if xs else 0.0


# What `--strict` accepts: the compare of the classic skin against lazer is exact to float rounding, so these only leave room for it.
STRICT = {"pos_px": 0.01, "size_px": 0.01, "alpha": 0.002, "rgb": 0.01, "angle_deg": 0.01, "body_radius_px": 0.01, "sample_ms": 0.5, "sample_gain": 1e-4}


def strict_check(report, lines, args):
    """Lists every difference beyond STRICT. Not compared: pixels (see `pixels` in the report; a different renderer), slider body vertices (the
    two sample the path differently), particles. Exit 0: none; 1: one that `--known` does not list; 3: a `--known` entry that no longer occurs;
    2: only known ones and `--fail-on-known`."""
    S = STRICT
    fails = list(lines)
    for sn in report["snapshots"]:
        t = sn["time"]
        for p in sn["pairs"]:
            what = f"{p['layer']} {p['key']}"
            checks = [("position", math.hypot(p["dx"], p["dy"]), S["pos_px"]), ("alpha", abs(p["dalpha"]), S["alpha"]),
                      ("colour", p["drgb"], S["rgb"]), ("angle", abs(p["dangle"]), S["angle_deg"])]
            if p["layer"] != "number":  # a number is a run of digit sprites: our one box and lazer's text node do not have the same size
                checks += [("width", abs(p["w_ours"] - p["w_lazer"]), S["size_px"]), ("height", abs(p["h_ours"] - p["h_lazer"]), S["size_px"])]
            for name, v, tol in checks:
                if v > tol:
                    fails.append(f"t={t:g}: {what}: {name} differs by {v:.4f} (ours alpha {p['alpha_ours']:.3f}, lazer {p['alpha_lazer']:.3f}, centre diff {p['dx']:.2f},{p['dy']:.2f}; limit {tol})")
        for side, key in (("ours", "only_ours"), ("lazer", "only_lazer")):
            for u in sn[key]:
                fails.append(f"t={t:g}: {u['layer']} {u.get('key') or ('about %s' % u.get('about'))} only in {side} (alpha {u['alpha']:.3f}, centre {[round(c, 1) for c in u['centre']]})")
        for b in sn["bodies"]:
            what = f"slider body {b['key']}"
            if "only" in b:
                fails.append(f"t={t:g}: {what} only in {b['only']}")
            else:
                if abs(b["radius_ours"] - b["radius_lazer"]) > S["body_radius_px"]:
                    fails.append(f"t={t:g}: {what}: radius {b['radius_ours']:.2f} vs {b['radius_lazer']:.2f}")
                if abs(b["alpha_ours"] - b["alpha_lazer"]) > S["alpha"]:
                    fails.append(f"t={t:g}: {what}: alpha {b['alpha_ours']:.3f} vs {b['alpha_lazer']:.3f}")
    sm = report.get("samples")
    if sm:
        for u in sm["only_ours"]:
            fails.append(f"sample {u['name']} at {u['t']:.1f} only in ours")
        for u in sm["only_lazer"]:
            fails.append(f"sample {u['name']} at {u['t']:.1f} only in lazer")
        for p in sm["pairs"]:
            if abs(p["dt"]) > S["sample_ms"]:
                fails.append(f"sample {p['name']} at lazer {p['t_lazer']:.1f}: ours {p['t_ours']:.1f} ({p['dt']:+.1f} ms)")
            if abs(p["v_lazer"] - p["v_ours"]) > S["sample_gain"] or abs(p["b_lazer"] - p["b_ours"]) > S["sample_gain"]:
                fails.append(f"sample {p['name']} at lazer {p['t_lazer']:.1f}: volume {p['v_ours']:.4f} vs {p['v_lazer']:.4f}, balance {p['b_ours']:.4f} vs {p['b_lazer']:.4f}")
    known = json.load(open(args.known)) if args.known else []
    unknown, accepted, used = [], [], set()
    for f in fails:
        hit = next((i for i, k in enumerate(known) if k["match"] in f), None)
        if hit is None:
            unknown.append(f)
        else:
            used.add(hit)
            accepted.append((f, known[hit]["why"]))
    for f in unknown:
        print("STRICT FAIL:", f)
    for f, why in accepted:
        print("STRICT KNOWN:", f, "--", why)
    stale = [k["match"] for i, k in enumerate(known) if i not in used]
    for m in stale:
        print("STRICT STALE: the known difference", repr(m), "no longer occurs; remove it from the list")
    print(f"strict: {len(unknown)} new, {len(accepted)} known, {len(stale)} stale known entries")
    if unknown:
        return 1
    if stale:
        return 3
    if accepted and args.fail_on_known:
        return 2
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("oracle")
    ap.add_argument("ours")
    ap.add_argument("--report")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--no-png", action="store_true")
    ap.add_argument("--bg", help="an oracle frame with no hit objects (same run): the pixel mask is where lazer differs from it or we drew something")
    ap.add_argument("--time-tol", type=float, default=0.5, help="ms between paired gameplay times")
    ap.add_argument("--strict", action="store_true", help="exit 1 on any difference beyond the tolerances (STRICT below) that is not listed in --known")
    ap.add_argument("--known", help="JSON list of {match, why}: differences accepted for now, matched by substring of the printed failure line; --strict then also fails when an entry no longer occurs (exit 3)")
    ap.add_argument("--fail-on-known", action="store_true", help="with --strict: the known differences count as failures too (exit 2 when only they remain)")
    args = ap.parse_args()
    O = json.load(open(args.oracle))
    U = json.load(open(args.ours))
    odir, udir = os.path.dirname(os.path.abspath(args.oracle)), os.path.dirname(os.path.abspath(args.ours))
    W, H = O["size"]
    if [W, H] != U["size"]:
        sys.exit(f"sizes differ: oracle {O['size']}, ours {U['size']}")
    uc = None if args.no_png else _ui_compare()
    bg_img = uc.load_png(args.bg) if (uc is not None and args.bg and os.path.exists(args.bg)) else None
    report = {"oracle": os.path.basename(args.oracle), "ours": os.path.basename(args.ours), "skin_oracle": O.get("skin"), "skin_ours": U.get("skin"), "snapshots": []}
    offsets = [s["time"] - s["gameplay_time"] for s in O["snapshots"] if "gameplay_time" in s]
    offset = med(offsets)
    report["oracle_clock_offset"] = offset
    layout = U["layout"]
    pf_rect = None
    # playfield rectangle: where our layout puts (0,0)-(512,384)
    sc, off = layout["scale"], layout["offset"]
    pf_rect = (int(off[0]), int(off[1]), int(off[0] + 512 * sc), int(off[1] + 384 * sc))
    lines = []
    all_pairs = []
    all_only_u, all_only_o = [], []
    for su in U["snapshots"]:
        g = su["gameplay_time"]
        cands = [s for s in O["snapshots"] if abs(s.get("gameplay_time", 1e18) - g) <= args.time_tol + 2.0]
        if not cands:
            lines.append(f"t={g}: no oracle snapshot at that gameplay time (have {[round(s.get('gameplay_time', 0), 1) for s in O['snapshots']]})")
            continue
        so = min(cands, key=lambda s: abs(s["gameplay_time"] - g))
        op, obodies = oracle_parts(so)
        up, ubodies = ours_parts(su)
        # Not comparable one to one: lazer's particles are one `ParticleExplosion` drawable (its pieces are not nodes),
        # ours are 150 pictures; the cursor trail is not a node in lazer at all (only in the PNG).
        particles_o = [p for p in op if p["layer"] == "judgement-particle"]
        particles_u = [p for p in up if p["layer"] == "judgement-particle"]
        op = [p for p in op if p["layer"] != "judgement-particle"]
        up = [p for p in up if p["layer"] not in ("judgement-particle", "cursortrail")]
        # pixels only (ours from the real offscreen path, which dumps no pieces): nothing to pair, the boxes still come from lazer's pieces
        pairs, only_u, only_o = ([], [], []) if U.get("pixels_only") else compare_parts(op, up)
        snap_rep = {"time": g, "oracle_gameplay_time": so["gameplay_time"], "pairs": [], "only_ours": [], "only_lazer": [], "bodies": [], "pixels": {},
                    "particles": {"lazer_nodes": [{"alpha": p["alpha"], "centre": p["centre"], "size": p["size"]} for p in particles_o], "ours_count": len(particles_u), "ours_max_alpha": max((p["alpha"] for p in particles_u), default=0)}}
        for a, b in pairs:
            d = {
                "layer": b["layer"], "key": b["key"], "dx": a["centre"][0] - b["centre"][0], "dy": a["centre"][1] - b["centre"][1],
                "w_ours": a["size"][0], "w_lazer": b["size"][0], "h_ours": a["size"][1], "h_lazer": b["size"][1],
                "alpha_ours": a["alpha"], "alpha_lazer": b["alpha"], "dalpha": a["alpha"] - b["alpha"],
                "drgb": max(abs(x - y) for x, y in zip(a["rgb"], b["rgb"])), "dangle": angle_diff(a["angle"], b["angle"]),
                "text_ours": a.get("text"), "text_lazer": b.get("text"),
                "additive_ours": a.get("additive"),
            }
            snap_rep["pairs"].append(d)
            all_pairs.append((g, d))
        for a in only_u:
            snap_rep["only_ours"].append({"layer": a["layer"], "key": a["key"], "about": a.get("about"), "alpha": a["alpha"], "centre": a["centre"]})
            all_only_u.append((g, a))
        for b in only_o:
            snap_rep["only_lazer"].append({"layer": b["layer"], "key": b["key"], "alpha": b["alpha"], "centre": b["centre"], "type": b["type"]})
            all_only_o.append((g, b))
        # slider bodies
        ob = {b["object"]: b for b in obodies}
        ub = {(b["object"]["type"], round(b["object"]["start_time"], 3)): b for b in ubodies}
        for k in set(ob) | set(ub):
            if k in ob and k in ub:
                o_, u_ = ob[k], ub[k]
                ov, uv = o_["vertices"], u_["vertices"]
                snap_rep["bodies"].append({"key": k, "radius_lazer": o_["radius"], "radius_ours": u_["radius"], "alpha_lazer": o_["alpha"], "alpha_ours": u_["alpha"], "n_vertices_lazer": len(ov) // 2, "n_vertices_ours": len(uv) // 2,
                                           "first_lazer": ov[:2], "first_ours": uv[:2], "last_lazer": ov[-2:], "last_ours": uv[-2:]})
            else:
                snap_rep["bodies"].append({"key": k, "only": "lazer" if k in ob else "ours"})
        # pixels
        if uc is not None and "png" in su and "png" in so:
            pa = os.path.join(udir, su["png"])
            pb = os.path.join(odir, so["png"])
            if os.path.exists(pa) and os.path.exists(pb):
                A, B = uc.load_png(pa), uc.load_png(pb)
                # the playfield sits at a different place in the two (see the `offset` line of the summary): the
                # regions are also compared with our frame moved onto lazer's playfield
                ks = [(a["centre"][0] - b["centre"][0], a["centre"][1] - b["centre"][1]) for a, b in pairs if a["layer"] in ("circle", "overlay", "approach") and a["key"] == b["key"]]
                ax, ay = (round(med([k[0] for k in ks])), round(med([k[1] for k in ks]))) if ks else (0, 0)
                snap_rep["align"] = [ax, ay]
                As = shift(A, ax, ay)
                over = None
                wpath = os.path.join(udir, su["png"].replace(".png", ".white.png"))
                if bg_img is not None and os.path.exists(wpath):
                    # our frame laid over lazer's own background: per pixel black + background * (white - black) / 255
                    import numpy as np
                    Wh = shift(uc.load_png(wpath), ax, ay)
                    a32 = As.astype(np.int32)
                    # lazer dims its background as play starts (the lead-in frame is brighter): the factor is read from
                    # the pixels where we drew nothing inside the playfield, as the median of lazer's frame over the lead-in frame
                    free = (np.abs(Wh.astype(np.int32) - a32 - 255).max(axis=2) == 0) & (bg_img[:, :, 1] > 30)
                    box = np.zeros(free.shape, dtype=bool)
                    box[pf_rect[1]:pf_rect[3], pf_rect[0]:pf_rect[2]] = True
                    free &= box
                    k = float(np.median(B[:, :, 1][free] / bg_img[:, :, 1][free])) if free.any() else 1.0
                    snap_rep["bg_factor"] = round(k, 4)
                    over = np.clip(a32 + (bg_img.astype(np.float64) * k * (Wh.astype(np.int32) - a32) / 255).round().astype(np.int32), 0, 255).astype(np.int16)
                regs = {"frame": (0, 0, W, H), "playfield": pf_rect, "empty-patch": (W // 2 - 150, int(H * 0.12), W // 2 + 150, int(H * 0.12) + 200)}
                boxes = {}
                for p in op:
                    if p["key"] is None:
                        continue
                    cx, cy = p["centre"]
                    hw, hh = max(p["size"]) / 2, max(p["size"]) / 2
                    b = boxes.setdefault(p["key"], [1e9, 1e9, -1e9, -1e9])
                    b[0], b[1], b[2], b[3] = min(b[0], cx - hw), min(b[1], cy - hh), max(b[2], cx + hw), max(b[3], cy + hh)
                for k, b in boxes.items():
                    regs[f"{k[0]}@{k[1]:g}"] = (max(0, int(b[0])), max(0, int(b[1])), min(W, int(b[2]) + 1), min(H, int(b[3]) + 1))
                for name, (x0, y0, x1, y1) in regs.items():
                    if x1 - x0 < 2 or y1 - y0 < 2:
                        continue
                    mean, tol, mx, bad = uc.region_diff(A[y0:y1, x0:x1], B[y0:y1, x0:x1])
                    amean, atol, amx, abad = uc.region_diff(As[y0:y1, x0:x1], B[y0:y1, x0:x1])
                    over_mean, over_tol, over_bad = None, None, None
                    if over is not None:
                        over_mean, over_tol, _, over_bad = uc.region_diff(over[y0:y1, x0:x1], B[y0:y1, x0:x1])
                        over_mean = round(over_mean, 3)
                    snap_rep["pixels"][name] = {"mean": round(mean, 3), "edge_tolerant_max": tol, "bad_pixels": bad, "box": [x0, y0, x1, y1],
                                                "aligned_mean": round(amean, 3), "aligned_edge_tolerant_max": atol, "aligned_bad_pixels": abad,
                                                "over_bg_mean": over_mean, "over_bg_edge_tolerant_max": over_tol, "over_bg_bad_pixels": over_bad}
        report["snapshots"].append(snap_rep)

    # samples
    if "trace" in O and "trace" in U:
        os_, us_ = oracle_samples(O, offset), our_samples(U)
        last = max((s["gameplay_time"] for s in U["snapshots"]), default=0)
        os_ = [s for s in os_ if s["t"] <= last + 1e-6]
        pairs, only_u, only_o = align_samples(os_, us_)
        report["samples"] = {
            "lazer_count": len(os_), "ours_count": len(us_), "paired": len(pairs),
            "only_ours": only_u, "only_lazer": only_o,
            "pairs": [{"name": o["name"], "t_lazer": o["t"], "t_ours": u["t"], "dt": u["t"] - o["t"], "v_lazer": o["volume"], "v_ours": u["volume"], "b_lazer": o["balance"], "b_ours": u["balance"],
                       "f_lazer": o["frequency"], "f_ours": u["frequency"], "looping": o["looping"]} for o, u in pairs],
        }

    # ---------------- summary
    summ = report["summary"] = {}
    layers = sorted({d["layer"] for _, d in all_pairs})
    for layer in layers:
        ds = [d for _, d in all_pairs if d["layer"] == layer]
        summ[layer] = {
            "n": len(ds),
            "dx_med": med([d["dx"] for d in ds]), "dy_med": med([d["dy"] for d in ds]),
            "dpos_max": max(math.hypot(d["dx"], d["dy"]) for d in ds),
            "size_ratio_med": med([d["w_ours"] / d["w_lazer"] for d in ds if d["w_lazer"] > 0 and d["w_ours"] > 0]),
            "dalpha_max": max(abs(d["dalpha"]) for d in ds), "dalpha_med": med([d["dalpha"] for d in ds]),
            "drgb_max": max(d["drgb"] for d in ds), "dangle_max": max(abs(d["dangle"]) for d in ds),
        }
    cnt = {}
    for g, a in all_only_u:
        cnt.setdefault(a["layer"], [0, 0])[0] += 1
    for g, b in all_only_o:
        cnt.setdefault(b["layer"], [0, 0])[1] += 1
    summ["_unpaired"] = {k: {"only_ours": v[0], "only_lazer": v[1]} for k, v in sorted(cnt.items())}

    if args.report:
        with open(args.report, "w") as f:
            json.dump(report, f, indent=1, default=str)
    if not args.quiet:
        print(f"oracle clock offset {offset} ms; {len(report['snapshots'])} snapshots paired")
        print(f"{'layer':<20}{'n':>4}{'dx':>8}{'dy':>8}{'|dpos|max':>10}{'size x':>8}{'dalpha med':>11}{'dalpha max':>11}{'drgb max':>9}{'dang':>7}")
        for layer, s in summ.items():
            if layer == "_unpaired":
                continue
            print(f"{layer:<20}{s['n']:>4}{s['dx_med']:>8.2f}{s['dy_med']:>8.2f}{s['dpos_max']:>10.2f}{s['size_ratio_med']:>8.3f}{s['dalpha_med']:>11.3f}{s['dalpha_max']:>11.3f}{s['drgb_max']:>9.3f}{s['dangle_max']:>7.1f}")
        print("unpaired (layer: only ours / only lazer):", {k: (v["only_ours"], v["only_lazer"]) for k, v in summ["_unpaired"].items()})
        for sn in report["snapshots"]:
            px = sn["pixels"]
            if px:
                print(f"t={sn['time']} (ours moved by {sn.get('align')}): frame mean {px['frame']['mean']}, playfield mean {px['playfield']['mean']} (aligned {px['playfield']['aligned_mean']}); objects (mean abs RGB difference, ours moved and laid over lazer's background): " + ", ".join(f"{k} {v['over_bg_mean']}" for k, v in px.items() if k not in ("frame", "playfield")))
            for b in sn["bodies"]:
                if "only" in b:
                    print(f"t={sn['time']}: slider body {b['key']} only in {b['only']}")
                else:
                    print(f"t={sn['time']}: body {b['key']} radius {b["radius_ours"]:.2f} vs {b["radius_lazer"]:.2f} alpha {b['alpha_ours']:.3f} vs {b['alpha_lazer']:.3f} vertices {b['n_vertices_ours']} vs {b['n_vertices_lazer']}")
        if "samples" in report:
            s = report["samples"]
            print(f"samples: lazer {s['lazer_count']}, ours {s['ours_count']}, paired {s['paired']}, only ours {len(s['only_ours'])}, only lazer {len(s['only_lazer'])}")
            dts = [p["dt"] for p in s["pairs"]]
            if dts:
                print(f"  time ours - lazer: median {med(dts):.1f} ms, min {min(dts):.1f}, max {max(dts):.1f}")
            bad_v = [p for p in s["pairs"] if abs(p["v_lazer"] - p["v_ours"]) > 1e-3]
            bad_b = [p for p in s["pairs"] if abs(p["b_lazer"] - p["b_ours"]) > 1e-3]
            print(f"  volume differs in {len(bad_v)} pairs, balance in {len(bad_b)}")
    if args.strict:
        return strict_check(report, lines, args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
