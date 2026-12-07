"""Prunes an oracle `ui-tree main-menu*` dump to what the Rust port has (what `main_menu_check` writes for ours).

Run isolated:  python -I crates/osu-lazer/check/mm_subset.py <oracle dump.json> <out.json> [--keep-all]

Dropped subtrees (not ported, listed in the report):
  - the children of the root (`MainMenu`) of these types: SupporterDisplay;
  - everything under an `OnlineMenuBanner` (the node stays: it takes layout space, but offline it has no content worth porting);
  - every `IntroSequence` (the logo's own intro animation).
The paths of the nodes that stay are re-indexed so the siblings are contiguous again (`0.10` becomes `0.6` once `0.6`..`0.9` are gone).
Every other field of the dump and of each snapshot is kept; the node count is updated.
"""
import json
import os
import sys

ROOT_CHILD_TYPES = {"SupporterDisplay"}
EMPTY_TYPES = {"OnlineMenuBanner"}
ANY_TYPES = {"IntroSequence"}


def parent_of(path):
    return path.rsplit(".", 1)[0] if "." in path else None


def collapse_banner(nodes):
    """The online banner shows an image (fetched online, so not the same run to run) that makes the bottom flow taller. This port keeps the
    banner as an empty node, so the golden is changed to what the flow is without the image: the banner has no size, the flow is as much
    shorter, and the nodes in it (they hang from the flow's top, which is anchored at the bottom) move down by the banner's height."""
    banner = next((n for n in nodes if n["type"] == "OnlineMenuBanner"), None)
    if banner is None:
        return nodes
    h = banner["size"][1]
    if h == 0:
        return nodes
    scale = (banner["quad"][5] - banner["quad"][1]) / h  # screen pixels per unit
    px = h * scale
    flow_path = parent_of(banner["path"])
    flow = next(n for n in nodes if n["path"] == flow_path)
    for n in nodes:
        path = n["path"]
        if path == banner["path"] or path.startswith(banner["path"] + "."):
            continue
        if path == flow_path:
            n["quad"][1] += px
            n["quad"][3] += px
            n["size"][1] -= h
            n["draw_size"][1] -= h
        elif path.startswith(flow_path + "."):
            for i in (1, 3, 5, 7):
                n["quad"][i] += px
    cx = flow["quad"][0] + (flow["quad"][2] - flow["quad"][0]) / 2
    y = flow["quad"][1] + banner["position"][1] * scale
    banner["quad"] = [cx, y] * 4
    banner["size"] = [0, 0]
    banner["draw_size"] = [0, 0]
    return nodes


def hide_unlaid(nodes):
    """What is under a tip panel that is not shown (alpha 0) is not laid out by lazer (`MenuTipDisplay` is skipped by the update), so its
    text flow is as tall as before the first layout. Nothing of it can be seen; this port has laid it out. The geometry of those nodes is
    set to the same placeholder in both documents (run on the oracle dump by `prune`, and on ours with `--hide-only`)."""
    hidden = []
    for n in nodes:
        path = n["path"]
        if n["type"] == "MenuTipDisplay" and not n.get("present"):
            hidden.append(path)
            continue
        if any(path.startswith(h + ".") for h in hidden):
            n["quad"] = [0.0] * 8
            n["draw_size"] = [0.0, 0.0]
            n["size"] = [0.0, 0.0]
            n.pop("texture_rect", None)
    return nodes


def prune(nodes):
    """DFS-ordered nodes -> kept nodes with re-indexed paths."""
    if not nodes:
        return nodes
    nodes = hide_unlaid(collapse_banner(nodes))
    root_type_is_screen = nodes[0]["type"] == "MainMenu"
    root = nodes[0]["path"]
    dropped = []          # old path prefixes that are gone
    new_of = {}           # old path -> new path
    counters = {}         # new parent path -> next index
    type_of = {}          # old path -> type
    out = []
    for n in nodes:
        path = n["path"]
        if any(path == d or path.startswith(d + ".") for d in dropped):
            continue
        parent = parent_of(path)
        type_of[path] = n["type"]
        if parent is not None and type_of.get(parent) in EMPTY_TYPES:
            dropped.append(path)
            continue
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
    hide_only = "--hide-only" in args
    args = [a for a in args if a != "--hide-only"]
    if len(args) != 2:
        print(__doc__)
        return 2
    with open(args[0], encoding="utf-8") as f:
        d = json.load(f)
    for s in d["snapshots"]:
        s["nodes"] = hide_unlaid(s["nodes"]) if hide_only else prune(s["nodes"])
        s["node_count"] = len(s["nodes"])
    if not hide_only:
        d["root"] = "pruned to the ported nodes: %s" % d.get("root", "")
    os.makedirs(os.path.dirname(os.path.abspath(args[1])), exist_ok=True)
    with open(args[1], "w", encoding="utf-8") as f:
        json.dump(d, f)
    print("%s: %s" % (args[1], ", ".join("t=%s %d nodes" % (s["time"], s["node_count"]) for s in d["snapshots"])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
