"""Compares the particles of the Triangles skin's `TrianglesPiece` nodes (the oracle writes `triangle_particles` for every `Triangles`
drawable by reflection on its private `parts`: [x, y, scale, shade] of each particle, in draw order) with ours.

Run isolated:  python -I crates/osu-lazer/check/triangle_particles.py <oracle dump.json> <ours.json> [--tol 1e-4] [-v]

Both files are `ui-tree` dumps (`subset_objects.py` output for the oracle's, `playfield_check` for ours). A `TrianglesPiece` is keyed
by its hit object (type and start time of the nearest ancestor that has `hit_object`) and its path under that object. For each piece the
particle lists must have the same length and each number must be within `--tol` (positions are fractions of the piece's size, scale and
shade are the particle's own). Exit code 0 when every piece matches in every snapshot, 1 otherwise.
"""
import argparse
import json
import sys


def pieces(snapshot):
    nodes = snapshot["nodes"]
    roots = [(n["path"], (n["hit_object"]["type"], n["hit_object"]["start_time"])) for n in nodes if n.get("hit_object")]
    out = {}
    for n in nodes:
        if "triangle_particles" not in n:
            continue
        owner = None
        for path, key in roots:
            if n["path"].startswith(path + ".") and (owner is None or len(path) > len(owner[0])):
                owner = (path, key)
        if owner is None:
            continue
        out[(owner[1], n["path"][len(owner[0]):])] = n["triangle_particles"]
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("golden")
    ap.add_argument("ours")
    ap.add_argument("--tol", type=float, default=1e-4)
    ap.add_argument("-v", "--verbose", action="store_true")
    a = ap.parse_args()
    with open(a.golden, encoding="utf-8") as f:
        gold = json.load(f)
    with open(a.ours, encoding="utf-8") as f:
        ours = json.load(f)
    ok = True
    total = 0
    worst = 0.0
    for gs, os_ in zip(gold["snapshots"], ours["snapshots"]):
        gp, op = pieces(gs), pieces(os_)
        for key in sorted(gp, key=str):
            total += 1
            g = gp[key]
            o = op.get(key)
            if o is None:
                print("t=%s %s: missing in ours (%d particles in the oracle)" % (gs["time"], key, len(g)))
                ok = False
                continue
            if len(g) != len(o):
                print("t=%s %s: %d particles in the oracle, %d in ours" % (gs["time"], key, len(g), len(o)))
                ok = False
                continue
            diff = max((abs(x - y) for pg, po in zip(g, o) for x, y in zip(pg, po)), default=0.0)
            worst = max(worst, diff)
            bad = diff > a.tol
            ok = ok and not bad
            if bad or a.verbose:
                print("t=%s %s: %d particles, largest difference %.3g%s" % (gs["time"], key, len(g), diff, "  FAIL" if bad else ""))
        extra = [k for k in op if k not in gp]
        for k in extra:
            print("t=%s %s: only in ours" % (gs["time"], k))
            ok = False
    print("%s: %d pieces compared, largest difference %.3g (tolerance %g)" % ("OK" if ok else "FAIL", total, worst, a.tol))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
