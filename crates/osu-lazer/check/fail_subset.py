"""Cuts the FailOverlay subtree out of the oracle's `fail` ui-tree dump and re-roots it (paths and depths), the shape `fail_check` writes.

Run isolated:  python -I crates/osu-lazer/check/fail_subset.py <oracle fail.json> <out.json>
"""
import json
import os
import sys

ROOT = "0.0.1.1.0.0.1"


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        nodes = []
        for n in s["nodes"]:
            p = n["path"]
            if p == ROOT or p.startswith(ROOT + "."):
                n = dict(n)
                n["path"] = "0" + p[len(ROOT):]
                n["depth"] = n["path"].count(".")
                nodes.append(n)
        s["nodes"] = nodes
        s["node_count"] = len(nodes)
    # the overlay is not there before the player fails (the first snapshots are empty)
    d["snapshots"] = [s for s in d["snapshots"] if s["nodes"]]
    d["root"] = "FailOverlay subtree of: " + str(d.get("root", ""))
    os.makedirs(os.path.dirname(os.path.abspath(argv[2])), exist_ok=True)
    with open(argv[2], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (argv[2], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
