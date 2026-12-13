"""The muted 1080p pair. Publish only the chart inputs, never local paths or process records."""
from html import escape
from math import isfinite
from statistics import median

CLIENTS = ("osu-rs", "lazer")
SCENARIOS = ("exclusive-1000", "borderless-1000")
COLUMNS = ["round", "client", "avg_fps", "frame_ms_p99", "working_set_mb_avg", "cpu_percent_of_one_core_avg"]
PANELS = [
    ("Frames per second", "Average submission rate · higher is better", ".1f", " FPS"),
    ("Frame pacing", "99% of gaps between submissions fit within", ".2f", " ms"),
    ("Memory use", "Average process working set", ".1f", " MiB"),
    ("CPU use", "Average load · 100% equals one core", ".1f", "%"),
]


def extract(play, date, digest):
    """Validate a run_bench scenario before reducing it to public data."""
    if (play["id"] != f'{play["window_mode"]}-1000' or str(play["cap"]) != "1000"
            or play["id"] not in SCENARIOS or not play["complete"] or play.get("failures")
            or play.get("incomplete_reasons") or set(play["clients"]) != set(CLIENTS)):
        raise ValueError("need a complete 1000 FPS pair")
    rows, modes, rates = [], {}, set()
    for r in play["runs"]:
        client = r["client"]
        resolution = r["resolution"]
        if (not r["foreground_at_end"] or resolution["window"] != [1920, 1080]
                or resolution["desktop"] != [1920, 1080] or r["pid"] != r["measured_pid"]
                or r["frames_in_window"] <= 0 or r.get("start_crashes")):
            raise ValueError("invalid gameplay window or process")
        mode = modes.setdefault(client, r["present_mode"])
        if not mode or mode != r["present_mode"] or r["present_modes_in_window"] != {mode: r["frames_in_window"]}:
            raise ValueError("presentation mode changed or is unknown")
        rates.add(r["setup"]["refresh_hz"])
        mem = r["memory_cpu"]
        rows.append([r["round"], client, r["avg_fps"], r["present_interval_ms"]["p99"],
                     mem["working_set_mb_avg"], mem["cpu_percent_of_one_core_avg"]])
    if len(rates) != 1:
        raise ValueError("refresh rate changed")
    return dict(source_sha256=digest, scenario=play["id"], date=date, map_search=play["map_search"],
                seconds=play["seconds"], rounds=play["rounds_requested"], refresh_hz=rates.pop(),
                modes=modes, columns=COLUMNS, runs=rows)


def medians(data):
    rows, n = data["runs"], data["rounds"]
    if (data.get("sample") or data["scenario"] not in SCENARIOS or data["columns"] != COLUMNS
            or n < 8 or n % 2 or len(rows) != 2 * n or data["refresh_hz"] <= 1 or data["seconds"] <= 0):
        raise ValueError("need at least eight complete, balanced rounds")
    if data["scenario"] == "borderless-1000" and data["modes"]["osu-rs"] != data["modes"]["lazer"]:
        raise ValueError("borderless presentation paths differ")
    first = CLIENTS.index(rows[0][1])
    for i, row in enumerate(rows):
        expected = CLIENTS[(first + i // 2 + i) % 2]
        if len(row) != len(COLUMNS) or row[:2] != [i // 2 + 1, expected]:
            raise ValueError("missing, duplicated or out-of-order run")
        if any(not isinstance(v, (int, float)) or not isfinite(v) or v <= 0 for v in row[2:]) or row[2] > 1010:
            raise ValueError("invalid gameplay metric")
    return [[median(row[k] for row in rows if row[1] == c) for c in CLIENTS] for k in range(2, 6)]


def render(data, theme, wide):
    values = medians(data)
    width, height = (880, 456) if wide else (440, 762)
    fg, muted = theme["text"], theme["muted"]
    colors = [theme["osu_rs"], theme["lazer"]]
    title = "osu-rs vs osu!lazer"
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
             f'viewBox="0 0 {width} {height}" font-family="Segoe UI, Helvetica, Arial, sans-serif" role="img">',
             f'<title>{title} at 1920 × 1080 with a 1,000 FPS cap</title>',
             f'<rect width="{width}" height="{height}" rx="12" fill="{theme["bg"]}"/>']

    def text(x, y, value, size=14, fill=fg, weight=400, anchor="start"):
        parts.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" font-weight="{weight}" '
                     f'text-anchor="{anchor}">{escape(value)}</text>')

    text(22, 35, title, 23, weight=700)
    text(width - 22, 34, data["date"], 13, muted, anchor="end")
    text(22, 62, f'1920 × 1080  ·  {data["refresh_hz"]} Hz  ·  1,000 FPS cap  ·  Windows', 15)
    info = f'Muted autoplay  ·  Median of {data["rounds"]} runs × {data["seconds"]:g} s'
    text(width - 22 if wide else 22, 62 if wide else 86, info, 14, muted, anchor="end" if wide else "start")
    for i, (label, sub, fmt, unit) in enumerate(PANELS):
        col, line = (i % 2, i // 2) if wide else (0, i)
        x, y = 22 + col * 440, (84 if wide else 106) + line * 140
        parts.append(f'<path d="M{x} {y}h396" stroke="{muted}" opacity=".28"/>')
        text(x, y + 26, label, 17, weight=600)
        text(x, y + 47, sub, 14, muted)
        for j, v in enumerate(values[i]):
            baseline = y + 78 + 30 * j
            text(x, baseline, ["osu-rs", "osu!lazer"][j], 14)
            w = 218 * v / max(values[i])
            parts.append(f'<rect x="{x + 74}" y="{baseline - 13}" width="{w:.2f}" height="16" rx="4" fill="{colors[j]}"/>')
            text(x + 396, baseline, format(v, fmt) + unit, 15, weight=600, anchor="end")
    y = height - 84
    parts.append(f'<path d="M22 {y}H{width-22}" stroke="{muted}" opacity=".28"/>')
    mode_label = "Fullscreen" if data["scenario"] == "exclusive-1000" else "Borderless"
    text(22, y + 24, f"{mode_label} requested in both clients", 14, weight=600)
    descriptions = {"Hardware: Legacy Flip": "Exclusive fullscreen", "Composed: Flip": "Composited by Windows"}
    for j, name in enumerate(["osu-rs", "osu!lazer"]):
        mode = data["modes"][CLIENTS[j]]
        text(22, y + 45 + 20 * j, f'{name} · {descriptions.get(mode, mode)}', 14, muted)
    parts.append("</svg>")
    return "\n".join(parts) + "\n"
