"""Prunes an oracle `ui-tree main-menu*` dump to what the Rust port has (what `main_menu_check` writes for ours).

Run isolated:  python -I crates/osu-lazer/check/mm_subset.py <oracle dump.json> <out.json> [--keep-all]

Dropped subtrees (not ported, listed in the report):
  - the children of the root (`MainMenu`) of these types: SongTicker, KiaiMenuFountains, FillFlowContainer (the tips and the online banner),
    SupporterDisplay;
  - every `IntroSequence` (the logo's own intro animation).
The paths of the nodes that stay are re-indexed so the siblings are contiguous again (`0.10` becomes `0.6` once `0.6`..`0.9` are gone).
Every other field of the dump and of each snapshot is kept; the node count is updated.
"""
import json
import os
import sys

ROOT_CHILD_TYPES = {"SongTicker", "KiaiMenuFountains", "FillFlowContainer", "SupporterDisplay"}
ANY_TYPES = {"IntroSequence"}


def parent_of(path):
    return path.rsplit(".", 1)[0] if "." in path else None


def prune(nodes):
    """DFS-ordered nodes -> kept nodes with re-indexed paths."""
    if not nodes:
        return nodes
    root_type_is_screen = nodes[0]["type"] == "MainMenu"
    root = nodes[0]["path"]
    dropped = []          # old path prefixes that are gone
    new_of = {}           # old path -> new path
    counters = {}         # new parent path -> next index
    out = []
    for n in nodes:
        path = n["path"]
        if any(path == d or path.startswith(d + ".") for d in dropped):
            continue
        parent = parent_of(path)
        if parent is not None:
            drop = n["type"] in ANY_TYPES or (root_type_is_screen and parent == root and n["type"] in ROOT_CHILD_TYPES)
            if drop:
                dropped.append(path)
                continue
        m = dict(n)
        if parent is None:
            m["path"] = path
        else:
            np = new_of[parent]
            idx = counters.get(np, 0)
            counters[np] = idx + 1
            m["path"] = "%s.%d" % (np, idx)
        new_of[path] = m["path"]
        out.append(m)
    return out


def main(argv):
    args = list(argv[1:])
    if len(args) != 2:
        print(__doc__)
        return 2
    with open(args[0], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = prune(s["nodes"])
        s["node_count"] = len(s["nodes"])
    d["root"] = "pruned to the ported nodes: %s" % d.get("root", "")
    os.makedirs(os.path.dirname(os.path.abspath(args[1])), exist_ok=True)
    with open(args[1], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (args[1], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
