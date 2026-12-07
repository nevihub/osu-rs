"""Run-to-run identity of two oracle dumps: prints SAME or the first difference, ignoring wall_ms.
Run isolated:  python -I crates/osu-lazer/check/same_dump.py A.json B.json"""
import json
import sys


def load(p):
    with open(p, encoding="utf-8") as f:
        d = json.load(f)
    d.pop("wall_ms", None)
    return d


a, b = load(sys.argv[1]), load(sys.argv[2])
if a == b:
    print("SAME", sys.argv[1], sys.argv[2])
    sys.exit(0)
for i, (x, y) in enumerate(zip(a["snapshots"], b["snapshots"])):
    if x != y:
        for nx, ny in zip(x["nodes"], y["nodes"]):
            if nx != ny:
                print("DIFFERENT at snapshot", i, nx["path"], "\n", nx, "\n", ny)
                sys.exit(1)
        print("DIFFERENT at snapshot", i, "node counts", len(x["nodes"]), len(y["nodes"]))
        sys.exit(1)
print("DIFFERENT in the header")
sys.exit(1)
