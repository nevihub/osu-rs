"""Prunes an oracle `ui-tree` dump to the subtrees of its present DrawableHitCircle / DrawableSlider / DrawableSpinner nodes (what
`playfield_check` writes for ours; a nested hit object stays inside its slider's subtree).

Run isolated:  python -I crates/osu-lazer/check/subset_objects.py <oracle dump.json> <out.json>

Keeps every field of the dump and of each snapshot; replaces `nodes` with the nodes of the circle subtrees (in the dump's order) and
`node_count` with their number, and notes the source in `root`. A circle that is not present is left out with its subtree, as the
oracle's `--only-present` leaves out every node that is not present.
"""
import json
import sys


def circle_nodes(nodes):
    out = []
    root = None
    for n in nodes:
        path = n["path"]
        if n["type"] in ("DrawableHitCircle", "DrawableSlider", "DrawableSpinner") and n.get("hit_object") is not None and (root is None or not path.startswith(root + ".")):
            root = path if n.get("present") else None
        elif root is not None and not path.startswith(root + "."):
            root = None
        if root is not None and (path == root or path.startswith(root + ".")):
            out.append(n)
    return out


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = circle_nodes(s["nodes"])
        s["node_count"] = len(s["nodes"])
    d["root"] = "hit object subtrees of: " + str(d.get("root", ""))
    import os
    os.makedirs(os.path.dirname(os.path.abspath(argv[2])), exist_ok=True)
    with open(argv[2], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (argv[2], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
