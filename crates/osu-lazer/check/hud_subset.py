"""Prunes an oracle `ui-tree player` dump to the gameplay overlays our HUD module draws (what `hud_check` writes for ours).

Run isolated:  python -I crates/osu-lazer/check/hud_subset.py <oracle dump.json> <out.json> [--only hud|break|skip]

Keeps every field of the dump and of each snapshot; replaces `nodes` with the subtrees of the first `HUDOverlay`, `BreakOverlay` and
`SkipOverlay` (in that order) and re-roots their paths: the HUD's nodes become `0`, `0.0`, ..., the break overlay's `1...`, the skip
overlay's `2...` (the index of each ancestor in its parent's child list is kept below the overlay). `--only` keeps one of them under
the same number. Nodes that are not present were already left out of the dump (`--only-present`).
"""
import json
import os
import sys

OVERLAYS = [("HUDOverlay", "hud"), ("BreakOverlay", "break"), ("SkipOverlay", "skip")]


def subset(nodes, only):
    out = []
    for k, (type_name, short) in enumerate(OVERLAYS):
        if only and only != short:
            continue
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
                m["path"] = str(k) + path[len(root):]
                m["depth"] = n["depth"] - root.count(".")
                out.append(m)
            else:
                break
    return out


def main(argv):
    only = None
    args = [a for a in argv[1:]]
    if "--only" in args:
        i = args.index("--only")
        only = args[i + 1]
        del args[i:i + 2]
    if len(args) != 2:
        print(__doc__)
        return 2
    with open(args[0], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = subset(s["nodes"], only)
        s["node_count"] = len(s["nodes"])
    d["root"] = "HUD, break and skip overlays of: " + str(d.get("root", ""))
    os.makedirs(os.path.dirname(os.path.abspath(args[1])), exist_ok=True)
    with open(args[1], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (args[1], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
