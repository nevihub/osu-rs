"""Prunes an oracle `ui-tree` dump to what `playfield_check` writes for ours: the subtrees of its present DrawableHitCircle /
DrawableSlider / DrawableSpinner nodes (a nested hit object stays inside its slider's subtree) and the playfield's follow point and
judgement layers and the cursor (the FollowPointRenderer, JudgementContainer and OsuCursorContainer subtrees of the OsuPlayfield; the
cursor's paths start with `cursor`, since its index among the playfield's children is not ours).

Run isolated:  python -I crates/osu-lazer/check/subset_objects.py <oracle dump.json> <out.json>

Keeps every field of the dump and of each snapshot; replaces `nodes` with the kept nodes (in the dump's order) and `node_count` with
their number, and notes the source in `root`. A hit object that is not present is left out with its subtree, as the oracle's
`--only-present` leaves out every node that is not present. The paths of the layer nodes are rewritten relative to the
OsuPlayfield node (`pf.3.2`), the same as `osu_lazer::playfield::capture::object_lines` does for ours, since the comparison keys
such nodes by path and the playfield sits deeper in lazer's player tree than in ours. Hit object nodes keep their paths (the
comparison keys them by class, type and start time).
"""
import json
import os
import sys

HIT_OBJECT_TYPES = ("DrawableHitCircle", "DrawableSlider", "DrawableSpinner")
LAYER_TYPES = ("FollowPointRenderer", "JudgementContainer", "OsuCursorContainer")


def in_tree(path, root):
    return path == root or path.startswith(root + ".")


ONLY = os.environ.get("OSU_LAZER_PF_ONLY")
ONLY = ONLY.split(",") if ONLY else None


def allowed(ty):
    return ONLY is None or ty in ONLY


def kept_nodes(nodes):
    out = []
    root = None
    playfield = None
    layer = None
    cursor = False
    for n in nodes:
        path = n["path"]
        if playfield is None and n["type"] == "OsuPlayfield":
            playfield = path
        if layer is not None and not in_tree(path, layer):
            layer = None
        if layer is None and root is None and n["type"] in LAYER_TYPES and allowed(n["type"]) and playfield is not None and path.startswith(playfield + "."):
            layer = path
            cursor = n["type"] == "OsuCursorContainer"
        if layer is not None:
            n = dict(n)
            n["path"] = ("cursor" + path[len(layer):]) if cursor else ("pf" + path[len(playfield):])
            out.append(n)
            continue
        if n["type"] in HIT_OBJECT_TYPES and allowed(n["type"]) and n.get("hit_object") is not None and (root is None or not path.startswith(root + ".")):
            root = path if n.get("present") else None
        elif root is not None and not path.startswith(root + "."):
            root = None
        if root is not None and in_tree(path, root):
            out.append(n)
    return out


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = kept_nodes(s["nodes"])
        s["node_count"] = len(s["nodes"])
    d["root"] = "hit object subtrees and playfield layers of: " + str(d.get("root", ""))
    os.makedirs(os.path.dirname(os.path.abspath(argv[2])), exist_ok=True)
    with open(argv[2], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (argv[2], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
