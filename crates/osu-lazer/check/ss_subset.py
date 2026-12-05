"""Prunes an oracle `ui-tree song-select` dump to the `BeatmapCarousel` subtree (what `song_select_check` writes for ours).

Run isolated:  python -I crates/osu-lazer/check/ss_subset.py <oracle dump.json> <out.json> [--type BeatmapCarousel]

Keeps every field of the dump and of each snapshot; replaces `nodes` with the subtree of the first node of the given type and re-roots its
paths: the node becomes `0`, its children `0.0`, ... (the dump's depth is re-based the same way).
"""
import json
import os
import sys


def subset(nodes, type_name):
    out = []
    root = None
    for n in nodes:
        path = n["path"]
        if root is None:
            if n["type"] == type_name:
                root = path
            else:
                continue
        if path == root or path.startswith(root + "."):
            m = dict(n)
            m["path"] = "0" + path[len(root):]
            m["depth"] = n["depth"] - root.count(".")
            out.append(m)
        else:
            break
    return out


def main(argv):
    args = list(argv[1:])
    type_name = "BeatmapCarousel"
    if "--type" in args:
        i = args.index("--type")
        type_name = args[i + 1]
        del args[i:i + 2]
    if len(args) != 2:
        print(__doc__)
        return 2
    with open(args[0], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = subset(s["nodes"], type_name)
        s["node_count"] = len(s["nodes"])
    d["root"] = "%s subtree of: %s" % (type_name, d.get("root", ""))
    os.makedirs(os.path.dirname(os.path.abspath(args[1])), exist_ok=True)
    with open(args[1], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (args[1], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
