"""Draws the README benchmark chart: docs/bench/bench-{light,dark}[-narrow].svg, from a results file.

    python tools/readme/bench_chart.py D:/bench-out/bench-results.json [--scenario exclusive-unlimited] [--out DIR]

The results file is written by tools/bench/run_bench.py (schema: tools/bench/bench_core.py). Nothing is typed in by hand:
the bars are medians over the rounds (with p25 to p75 in brackets), a cell with no measurement says "not measured", an
incomplete scenario says so under the legend, and the footer lists the run date, the PC and every scenario's details.
Install and download sizes are not timed: they come from the `assets` field of the results file (release assets).
Same look as tools/readme/roadmap.py. A SAMPLE results file is drawn with "SAMPLE" in the title and footer and is refused
for docs/bench, so made-up numbers cannot reach the README.
"""
import argparse
import hashlib
import json
import os
import textwrap
from html import escape

if __package__:
    from . import paired_chart
else:
    import sys
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import paired_chart

CLIENTS = [("osu-rs", "osu-rs"), ("stable", "osu! stable"), ("lazer", "osu!lazer")]  # legend order of the old chart
NOT_MEASURED = "not measured"

THEMES = {
    "light": dict(bg="#ffffff", text="#0b0b0b", muted="#6b6b6b", warn="#c2410c",
                  osu_rs="#257de0", stable="#f47230", lazer="#00b894"),
    "dark": dict(bg="#0d1117", text="#efefef", muted="#9c9c9c", warn="#f08a4b",
                 osu_rs="#338ced", stable="#e76624", lazer="#00a888"),
}
FONT = 'font-family="Segoe UI, Helvetica, Arial, sans-serif"'
BAR_MAX = 170
ROW = 28

# (title, subtitle, source, metric, format, unit). Sources: play, launch-cold, launch-warm, assets, external.
PANELS = [
    ("Delay to the screen", "ms from a finished frame to the display, average", "play", "present_to_display_ms_avg", "{:.2f}", "ms"),
    ("Stutter: slowest 1 % of frames", "ms, 99th percentile frame time (lower = steadier)", "play", "frame_ms_p99", "{:.2f}", "ms"),
    ("Stutter: slowest 0.1 % of frames", "ms, 99.9th percentile frame time", "play", "frame_ms_p99_9", "{:.2f}", "ms"),
    ("Frames shown late", "frames on screen for over 1.5 refreshes, in the window", "play", "frames_late", "{:.0f}", ""),
    ("Memory in use", "MB working set during play, average", "play", "working_set_mb_avg", "{:.0f}", "MB"),
    ("CPU", "% of one core during play", "play", "cpu_percent_of_one_core_avg", "{:.0f}", "%"),
    ("Launch, warm", "seconds from start to the usable main menu", "launch-warm", "launch_to_menu_s", "{:.2f}", "s"),
    ("Launch, cold", "seconds from start to the usable main menu", "launch-cold", "launch_to_menu_s", "{:.2f}", "s"),
    ("Audio latency", "ms from key press to hit sound leaving Windows", "external", "audio_latency_ms", "{:.1f}", "ms"),
    ("Click to photon", "ms from a click to the screen (needs a sensor)", "external", "click_to_photon_ms", "{:.1f}", "ms"),
    ("Install size", "MB on disk, without maps, scores or replays", "assets", "install_mb", "{:.0f}", "MB"),
    ("Download size", "MB, the release asset a new player downloads", "assets", "download_mb", "{:.0f}", "MB"),
]


def pick_scenario(results, wanted=None):
    play = [s for s in results.get("scenarios", []) if s.get("kind") == "play"]
    if wanted:
        for s in play:
            if s["id"] == wanted:
                return s
        raise SystemExit(f"no play scenario '{wanted}' in the results (have: {', '.join(s['id'] for s in play) or 'none'})")
    complete = [s for s in play if s.get("complete")]
    for s in complete:
        if not s.get("window_mode_notes"):
            return s
    if complete:
        return complete[0]
    return play[0] if play else None


def _iso_date(value):
    return value[:10] if isinstance(value, str) and len(value) >= 10 and value[4] == "-" and value[7] == "-" \
        and value[:4].isdigit() and value[5:7].isdigit() and value[8:10].isdigit() else None


def run_date(results):
    """The footer date: the span of the scenarios' own dates when every scenario carries one (a merged file can hold
    scenarios from different days), else the file's top-level date (which run_bench.merge_results keeps correct for new
    files)."""
    scenarios = results.get("scenarios", [])
    dates = [_iso_date(s.get("date")) or _iso_date(s.get("finished")) for s in scenarios]
    if scenarios and all(dates):
        uniq = sorted(set(dates))
        return uniq[0] if len(uniq) == 1 else f"{uniq[0]} to {uniq[-1]}"
    return results.get("date", "unknown")


def launch_scenario(results, kind):
    start = kind.split("-", 1)[1]
    for s in results.get("scenarios", []):
        if s.get("kind") == "launch" and s.get("start") == start:
            return s
    return None


def cell(results, play, source, metric, fmt, unit, client):
    """(value, label) of one client in one panel, or (None, 'not measured')."""
    if source == "play" or source.startswith("launch"):
        sc = play if source == "play" else launch_scenario(results, source)
        st = ((sc or {}).get("summary", {}).get(client) or {}).get(metric)
        if not st:
            return None, NOT_MEASURED
        text = fmt.format(st["median"]) + (f" {unit}" if unit else "")
        if st["n"] > 1 and st["p25"] is not None:
            text += f" ({fmt.format(st['p25'])} to {fmt.format(st['p75'])})"
        return st["median"], text
    if source == "assets":
        v = (results.get("assets", {}).get(metric) or {}).get(client)
    else:
        e = (results.get("external", {}).get(metric) or {}).get(client)
        v = e.get("value") if isinstance(e, dict) else e
    if not isinstance(v, (int, float)):
        return None, NOT_MEASURED
    return v, fmt.format(v) + (f" {unit}" if unit else "")


def panel_svg(results, play, panel, x, y, t, label_w=82):
    """One panel with a title, a subtitle and three bars. Returns (svg, height)."""
    title, sub, source, metric, fmt, unit = panel
    cells = [(c, name) + cell(results, play, source, metric, fmt, unit, c) for c, name in CLIENTS]
    top = max([v for _, _, v, _ in cells if v is not None] or [0])
    out = [f'<text x="{x}" y="{y + 14}" font-size="14" font-weight="600" fill="{t["text"]}">{escape(title)}</text>',
           f'<text x="{x}" y="{y + 31}" font-size="12" fill="{t["muted"]}">{escape(sub)}</text>']
    ry = y + 56
    for c, name, v, text in cells:
        col = t[c.replace("-", "_")]
        out.append(f'<text x="{x}" y="{ry}" font-size="12" fill="{t["muted"]}">{escape(name)}</text>')
        if v is None:
            out.append(f'<text x="{x + label_w}" y="{ry}" font-size="12" font-style="italic" fill="{t["muted"]}">{NOT_MEASURED}</text>')
        else:
            w = max(3.0, BAR_MAX * v / top) if top > 0 else 3.0
            out.append(f'<path d="M{x + label_w},{ry - 12} h{w - 4:.2f} a4,4 0 0 1 4,4 v8 a4,4 0 0 1 -4,4 h{-(w - 4):.2f} z" fill="{col}"/>')
            out.append(f'<text x="{x + label_w + w + 10:.2f}" y="{ry}" font-size="12" fill="{t["text"]}">{escape(text)}</text>')
        ry += ROW
    return "\n".join(out), 56 + 3 * ROW - 6


def mode_seen(sc, client):
    modes = {}
    for r in sc.get("runs", []):
        if r.get("client") == client and r.get("present_mode"):
            modes[r["present_mode"]] = modes.get(r["present_mode"], 0) + 1
    return max(modes, key=modes.get) if modes else None


def scenario_line(sc):
    done = {c: len({r["round"] for r in sc.get("runs", []) if r.get("client") == c}) for c in sc.get("clients", [])}
    rounds = ", ".join(f"{c} {n}/{sc['rounds_requested']}" for c, n in done.items())
    head = f"[{sc['id']}] {sc.get('window_mode')}, cap {sc.get('cap')}, map search '{sc.get('map_search')}'"
    if sc.get("kind") == "launch":
        head += f", {sc.get('start')} start ({sc.get('start_note', '')})"
    else:
        head += f", {sc.get('seconds')} s window after {sc.get('settle_seconds')} s settle"
    head += f", rounds {rounds}, order rotated each round, " + ("complete" if sc.get("complete") else "INCOMPLETE (" + "; ".join(sc.get("incomplete_reasons") or ["?"]) + ")")
    for note in sc.get("window_mode_notes") or []:
        head += f", {note}"
    bits = []
    for c, setup in (sc.get("setup") or {}).items():
        exe = setup.get("exe", {})
        pm = mode_seen(sc, c)
        bits.append(f"{c} {exe.get('version', '?')} sha {str(exe.get('sha256', '?'))[:10]} skin {setup.get('skin', '?')}"
                    + (f" present {pm}" if pm else ""))
    return head + ("; " + "; ".join(bits) if bits else "") + "."


def footer_lines(results, play):
    pc = results.get("pc", {})
    cpu = (pc.get("cpu") or {}).get("Name", "unknown CPU") if isinstance(pc.get("cpu"), dict) else str(pc.get("cpu", "unknown CPU"))
    desktop = pc.get("desktop") or ["?", "?"]
    lines = []
    if results.get("sample"):
        lines.append("SAMPLE DATA: made-up numbers to test the chart script, not a measurement of any client.")
    lines.append(f"Run date {run_date(results)}. PC: {cpu}, {pc.get('gpu_driver', 'unknown GPU')}, {pc.get('ram_gb', '?')} GB RAM, "
                 f"{pc.get('os', 'unknown OS')}, {desktop[0]}x{desktop[1]} at {pc.get('refresh_hz', '?')} Hz. "
                 f"Frames from {results.get('presentmon', 'PresentMon')}.")
    for sc in results.get("scenarios", []):
        lines.append(scenario_line(sc))
    a = results.get("assets") or {}
    if a:
        lines.append("Install and download sizes are from the release assets" + (f" ({a['source']})" if a.get("source") else "")
                     + ", not from a timing run.")
    lines.append("Bars are medians over the rounds, shorter is better; brackets are the 25th to 75th percentile of the rounds. "
                 "Cells with no measurement say \"not measured\".")
    return lines


def wrap(lines, width):
    out = []
    for ln in lines:
        out.extend(textwrap.wrap(ln, width) or [""])
    return out


def render(results, theme, layout, scenario=None):
    t = THEMES[theme]
    if results.get("scenario") in (*paired_chart.SCENARIOS, "pure-playtest"):
        return paired_chart.render(results, t, layout == "wide")
    play = pick_scenario(results, scenario)
    wide = layout == "wide"
    W = 880 if wide else 460
    cols = 2 if wide else 1
    sample = bool(results.get("sample"))
    title = ("Latency and stability: osu-rs vs osu! stable vs osu!lazer" if wide else "osu-rs vs osu! stable vs osu!lazer")
    if sample:
        title += " (SAMPLE)"
    parts = [f'<text x="20" y="32" font-size="{18 if wide else 16}" font-weight="600" fill="{t["text"]}">{escape(title)}</text>']
    x = 20
    for c, name in CLIENTS:
        parts.append(f'<rect x="{x}" y="45" width="12" height="12" rx="3" fill="{t[c.replace("-", "_")]}"/>'
                     f'<text x="{x + 18}" y="56" font-size="13" fill="{t["text"]}">{escape(name)}</text>')
        x += 18 + len(name) * 7.4 + 20
    y = 78
    if wide:
        parts.append(f'<text x="{x}" y="56" font-size="13" fill="{t["muted"]}">Shorter bar is better</text>')
    else:
        parts.append(f'<text x="20" y="{y}" font-size="13" fill="{t["muted"]}">Shorter bar is better</text>')
        y += 22
    # state of the scenario the gameplay bars come from
    notes = []
    if play is None:
        notes.append("No gameplay scenario in the results: every gameplay cell is not measured.")
    else:
        notes.append(f"Gameplay bars: {play['id']} ({play.get('window_mode')}, cap {play.get('cap')}).")
        if not play.get("complete"):
            notes.append("INCOMPLETE: " + "; ".join(play.get("incomplete_reasons") or ["a client did not finish"]))
        # known limitation kept with its runs (lazer exclusive on Automatic/D3D 11 stays composed): say it plainly
        # instead of an INCOMPLETE line -- the scenario's rounds all ran, this client cannot do the requested mode
        for note in play.get("window_mode_notes") or []:
            notes.append(note)
    for sc in results.get("scenarios", []):
        if sc is not play and not sc.get("complete") and sc.get("kind") == "launch":
            notes.append(f"Launch scenario {sc['id']} INCOMPLETE: " + "; ".join(sc.get("incomplete_reasons") or []))
    for i, ln in enumerate(wrap(notes, 125 if wide else 62)):
        bad = "INCOMPLETE" in ln or "no exclusive mode" in ln or ln.startswith("No gameplay")
        parts.append(f'<text x="20" y="{y + 12}" font-size="12" font-weight="{600 if bad else 400}" fill="{t["warn"] if bad else t["muted"]}">{escape(ln)}</text>')
        y += 16
    y += 14
    for i in range(0, len(PANELS), cols):
        row_h = 0
        for j in range(cols):
            if i + j >= len(PANELS):
                break
            svg, h = panel_svg(results, play, PANELS[i + j], 20 if j == 0 else 460, y, t)
            parts.append(svg)
            row_h = max(row_h, h)
        y += row_h + 24
    y += 4
    for ln in wrap(footer_lines(results, play), 145 if wide else 70):
        parts.append(f'<text x="20" y="{y}" font-size="11.5" fill="{t["muted"]}">{escape(ln)}</text>')
        y += 16
    H = y + 8
    head = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H:g}" viewBox="0 0 {W} {H:g}" {FONT}>',
            f'<rect width="{W}" height="{H:g}" rx="10" fill="{t["bg"]}"/>']
    return "\n".join(head + parts + ["</svg>", ""])


def write_all(results, out, scenario=None):
    os.makedirs(out, exist_ok=True)
    names = []
    prefix = "bench-1000" if results.get("scenario") in paired_chart.CAPPED else "bench"
    if results.get("scenario") == "pure-playtest":
        prefix = "pure"
    for theme in THEMES:
        for layout in ("wide", "narrow"):
            name = f"{prefix}-{theme}{'' if layout == 'wide' else '-narrow'}.svg"
            svg = render(results, theme, layout, scenario)
            with open(os.path.join(out, name), "w", encoding="utf-8", newline="\n") as f:
                f.write(svg)
            names.append(name)
    return names


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("results", help="bench-results.json from tools/bench/run_bench.py")
    ap.add_argument("--scenario", default=None, help="gameplay scenario id for the bars (default: the first complete one)")
    ap.add_argument("--out", default=None, help="output folder (default: docs/bench)")
    ap.add_argument("--assets", default=None, help="JSON {install_mb: {...}, download_mb: {...}, source: '...'} that replaces the results' assets")
    args = ap.parse_args()
    with open(args.results, "rb") as f:
        raw = f.read()
    results = json.loads(raw)
    if args.assets:
        with open(args.assets, encoding="utf-8") as f:
            results["assets"] = json.load(f)
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    docs = os.path.normcase(os.path.abspath(os.path.join(root, "docs", "bench")))
    out = os.path.abspath(args.out) if args.out else docs
    if results.get("sample") and os.path.normcase(out) == docs:
        raise SystemExit("refusing to write SAMPLE results into docs/bench (pass --out somewhere else)")
    play = pick_scenario(results, args.scenario) if "scenarios" in results else None
    if play and play["id"] in paired_chart.CAPPED:
        if results.get("sample"):
            raise SystemExit("refusing to publish a SAMPLE pair")
        results = paired_chart.extract(play, play.get("date") or results["date"], hashlib.sha256(raw).hexdigest())
        paired_chart.medians(results)
        os.makedirs(out, exist_ok=True)
        with open(os.path.join(out, "windows-1000.json"), "w", encoding="utf-8") as f:
            json.dump(results, f, indent=2)
            f.write("\n")
    for name in write_all(results, out, args.scenario):
        print(name)


if __name__ == "__main__":
    main()
