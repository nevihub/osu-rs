#!/usr/bin/env python
"""Plants known errors in a copy of an event-trace dump (ui-tree --script ... output), for tools/ui-compare/prove-trace.sh.

usage: python -I plant_trace.py <dump.json> <work dir>

Writes <work dir>/<case>.json: the dump with its "trace" array changed in exactly one way. Cases that must FAIL the `trace` check:
  drop_sample    one sample entry removed
  swap_order     two neighbouring entries (same time, different content) swapped
  shift_5ms      one sample entry 5 ms later
  wrong_volume   one sample played at half its volume
  extra_sample   one sample entry duplicated
  wrong_action   one action press resolved as another action
  wrong_drawable one drawable identity changed (the class that handled an event/action)
  wrong_probe    one probe value changed by 0.1
Cases that must PASS (the tolerance, not an error):
  shift_0.5ms    one sample entry 0.5 ms later (tolerance is 1 ms)
Cases the dump has no entry for are skipped (the case list printed on stdout is the cases written).
"""
import copy
import json
import os
import sys


def pick(trace, pred, nth=1):
    hits = [i for i, e in enumerate(trace) if pred(e)]
    return hits[min(nth, len(hits) - 1)] if hits else None


def main(argv):
    src, work = argv
    os.makedirs(work, exist_ok=True)
    d = json.load(open(src, encoding="utf-8"))
    tr = d["trace"]
    made = []

    def write(case, t):
        dd = copy.copy(d)
        dd["trace"] = t
        json.dump(dd, open(os.path.join(work, case + ".json"), "w", encoding="utf-8"))
        made.append(case)

    write("control", copy.deepcopy(tr))

    i = pick(tr, lambda e: e["kind"] == "sample")
    if i is not None:
        t = copy.deepcopy(tr); del t[i]; write("drop_sample", t)
        t = copy.deepcopy(tr); t[i]["t"] += 5; write("shift_5ms", t)
        t = copy.deepcopy(tr); t[i]["t"] += 0.5; write("shift_0.5ms", t)
        t = copy.deepcopy(tr); t[i]["volume"] = t[i]["volume"] * 0.5 if t[i]["volume"] > 0.5 else 1.0; write("wrong_volume", t)
        t = copy.deepcopy(tr); t.insert(i, copy.deepcopy(t[i])); write("extra_sample", t)

    def swappable(k):
        a, b = tr[k], tr[k + 1]
        return a["t"] == b["t"] and a["kind"] == b["kind"] and a["kind"] in ("sample", "action") and {x: y for x, y in a.items()} != {x: y for x, y in b.items()}

    k = pick([{"kind": "x", "k": n} for n in range(len(tr) - 1)], lambda e: swappable(e["k"]), 0)
    if k is None:
        k = pick([{"kind": "x", "k": n} for n in range(len(tr) - 1)], lambda e: tr[e["k"]]["t"] == tr[e["k"] + 1]["t"] and tr[e["k"]] != tr[e["k"] + 1], 1)
    if k is not None:
        t = copy.deepcopy(tr); t[k], t[k + 1] = t[k + 1], t[k]; write("swap_order", t)

    i = pick(tr, lambda e: e["kind"] == "action" and e.get("phase") == "pressed")
    if i is not None:
        t = copy.deepcopy(tr); t[i]["action"] = "Select" if t[i]["action"] != "Select" else "Back"; write("wrong_action", t)

    i = pick(tr, lambda e: e["kind"] == "action" and "handled_by" in e)
    if i is None:
        i = pick(tr, lambda e: e["kind"] == "event" and e.get("handled"))
    if i is not None:
        t = copy.deepcopy(tr)
        who = t[i]["handled_by"] if "handled_by" in t[i] else t[i]["drawable"]
        who["type"] = who["type"] + "Other"
        write("wrong_drawable", t)

    i = pick(tr, lambda e: e["kind"] == "probe" and isinstance(e.get("value"), (int, float)))
    if i is not None:
        t = copy.deepcopy(tr); t[i]["value"] += 0.1; write("wrong_probe", t)

    print(" ".join(made))


if __name__ == "__main__":
    main(sys.argv[1:])
