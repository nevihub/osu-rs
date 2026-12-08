"""Cuts the subtree of the first node of a type out of an oracle (or our) ui-tree dump and re-roots it (paths and depths).

Run isolated:  python -I crates/osu-lazer/check/type_subset.py <dump.json> <out.json> <NodeType>
A snapshot without such a node keeps no nodes and is dropped, so both sides of a compare must lose the same snapshots.
The children of a `LoadingSpinner` are cut (its spin and its beat syncer follow the wall clock in the oracle; the spinner itself stays, hidden).
"""
import json
import os
import sys


def main(argv):
    if len(argv) != 4:
        print(__doc__)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        d = json.load(f)
    kind = argv[3]
    for s in d["snapshots"]:
        root = next((n["path"] for n in s["nodes"] if n["type"] == kind), None)
        nodes = []
        spinner = None
        if root is not None:
            for n in s["nodes"]:
                p = n["path"]
                if spinner is not None and p.startswith(spinner + "."):
                    continue
                if n["type"] == "LoadingSpinner":
                    spinner = p
                if p == root or p.startswith(root + "."):
                    n = dict(n)
                    n["path"] = "0" + p[len(root):]
                    n["depth"] = n["path"].count(".")
                    nodes.append(n)
        s["nodes"] = nodes
        s["node_count"] = len(nodes)
    d["snapshots"] = [s for s in d["snapshots"] if s["nodes"]]
    d.pop("wall_ms", None)
    d.pop("trace", None)  # wall-clock moments (a loading spinner hiding) differ between runs
    d["root"] = kind + " subtree of: " + str(d.get("root", ""))
    os.makedirs(os.path.dirname(os.path.abspath(argv[2])), exist_ok=True)
    with open(argv[2], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (argv[2], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
