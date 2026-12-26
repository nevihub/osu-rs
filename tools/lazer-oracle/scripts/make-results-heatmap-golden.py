"""The accuracy heatmap's golden: what lazer's AccuracyHeatmap shows for the oracle's synthetic hit events over a map.

Runs `lazer-oracle ui-tree results --hit-events` twice, keeps for every `HitPoint` / `MissPoint` that is present (a point somebody hit) its
cell (row, column), alpha and colour, plus the chart's two totals, requires the two runs to agree exactly, and writes
`reference/golden/<map>.results-heatmap.json`.

Usage (from the repo root, the oracle built into tools/lazer-oracle/bin, DOTNET_ROOT set):
    python -I tools/lazer-oracle/scripts/make-results-heatmap-golden.py catmull [more maps]
Do not set OSU_RS_LAZER_DIR.
"""
import json
import os
import subprocess
import sys
import tempfile

ORACLE = os.path.join("tools", "lazer-oracle", "bin", "lazer-oracle.exe")
SCRIPT = {"events": [{"t": 1500, "type": "key", "key": "Enter"}]}
POINTS = 33


def run(map_name, out_dir, tag):
    script = os.path.join(out_dir, "script.json")
    with open(script, "w") as f:
        json.dump(SCRIPT, f)
    out = os.path.join(out_dir, f"{map_name}.{tag}.json")
    subprocess.run([ORACLE, "ui-tree", "results", "--require-silent-audio", "--map", f"reference/maps/{map_name}.osu", "--size", "1920x1080", "--times", "0,5000", "--hit-events", "--script", script, "-o", out], check=True, stdout=subprocess.DEVNULL)
    return json.load(open(out))


def extract(dump):
    nodes = dump["snapshots"][-1]["nodes"]
    by_path = {n["path"]: n for n in nodes}
    heat = [n for n in nodes if n["type"] == "AccuracyHeatmap"]
    assert len(heat) == 1, len(heat)
    prefix = heat[0]["path"] + "."
    points = [n for n in nodes if n["path"].startswith(prefix) and n["type"] in ("HitPoint", "MissPoint")]
    assert len(points) == POINTS * POINTS, len(points)
    shown = []
    for i, n in enumerate(points):
        if n["present"]:
            shown.append({"row": i // POINTS, "column": i % POINTS, "type": n["type"], "alpha": n["alpha"], "colour": n.get("colour", [1, 1, 1, 1])})
    # the `Achieved PP` / `Maximum` texts of the chart
    chart = [n for n in nodes if n["type"] == "PerformanceBreakdownChart"]
    assert len(chart) == 1
    texts = [n["text"] for n in nodes if n["path"].startswith(chart[0]["path"] + ".") and n["type"] == "OsuSpriteText"]
    return {"points": shown, "chart_texts": texts, "map_md5": dump["map_md5"]}


def main():
    maps = sys.argv[1:]
    assert maps, "usage: make-results-heatmap-golden.py <map> [more maps]"
    for m in maps:
        with tempfile.TemporaryDirectory() as d:
            a = extract(run(m, d, "a"))
            b = extract(run(m, d, "b"))
        assert a == b, f"{m}: the two oracle runs differ"
        path = os.path.join("reference", "golden", f"{m}.results-heatmap.json")
        with open(path, "w", newline="\n") as f:
            json.dump({"schema": 1, "synthetic_events": "offset (k*37)%61-30, position stacked end + ((k*13)%41-20, (k*29)%37-18)", **a}, f, separators=(",", ":"))
            f.write("\n")
        print(f"{m}: {len(a['points'])} points shown -> {path}")


if __name__ == "__main__":
    main()
