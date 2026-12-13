"""The muted 1080p pair. Publish only the chart inputs, never local paths or process records."""
from html import escape
from math import isfinite
from statistics import median

CLIENTS = ("osu-rs", "lazer")
SCENARIOS = ("exclusive-1000", "borderless-1000")
COLUMNS = ["round", "client", "avg_fps", "frame_ms_p99", "working_set_mb_avg", "cpu_percent_of_one_core_avg"]
# Displayed rows (index into COLUMNS, title, unit/detail, format). All lower is better;
# raw FPS is omitted because both clients already run near the 1,000 FPS cap.
ROWS = [
    (1, "Frame submission interval", "P99 · ms", ".2f"),
    (3, "CPU consumption", "% of one logical core", ".1f"),
    (2, "Memory consumption", "MiB · working set", ".1f"),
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
    dark = theme["bg"].lower() != "#ffffff"
    bg = "#16161d" if dark else "#ffffff"
    fg = "#f3f4f6" if dark else "#111827"
    muted = "#9ca3af" if dark else "#6b7280"
    pink = "#ec6ca6" if dark else "#d9468f"
    slate = "#8c91a4" if dark else "#94a3b8"
    divider = "#ffffff" if dark else "#000000"
    border = "#262734" if dark else "#e5e7eb"

    pad = 28 if wide else 20
    row_h = 74 if wide else 94
    header_h = 136 if wide else 148
    footer_h = 72 if wide else 84
    width = 880 if wide else 440
    height = header_h + len(ROWS) * row_h + footer_h

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" font-family="Segoe UI, Helvetica, Arial, sans-serif" role="img">',
        f'<title>osu-rs vs osu!lazer gameplay responsiveness at 1920 × 1080</title>',
        f'<rect x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="12" fill="{bg}" stroke="{border}"/>',
    ]

    def text(x, y, value, size=14, fill=fg, weight=400, anchor="start", extra=""):
        parts.append(
            f'<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" font-weight="{weight}" '
            f'text-anchor="{anchor}"{extra}>{escape(value)}</text>'
        )

    text(pad, 34, "osu-rs / PERFORMANCE", 12, pink, weight=700, extra=' letter-spacing="0.04em"')
    text(pad, 66, "Gameplay responsiveness", 28 if wide else 23, fg, weight=700)
    sub = (
        f'1920 × 1080 · {data["refresh_hz"]} Hz · 1,000 FPS cap · median of {data["rounds"]} runs · lower is better'
        if wide else
        f'1920 × 1080 · {data["refresh_hz"]} Hz · median of {data["rounds"]} runs · lower is better'
    )
    text(pad, 90 if wide else 88, sub, 13 if wide else 12, muted)

    # Legend
    ly = 114 if wide else 112
    parts.append(f'<rect x="{pad}" y="{ly - 10}" width="11" height="11" rx="3" fill="{pink}"/>')
    text(pad + 18, ly, "osu-rs", 13, fg, weight=500)
    parts.append(f'<rect x="{pad + 88}" y="{ly - 10}" width="11" height="11" rx="3" fill="{slate}"/>')
    text(pad + 106, ly, "osu!lazer", 13, fg, weight=500)
    text(width - pad, 34, data["date"], 12, muted, anchor="end")

    bar_x = 342 if wide else pad
    bar_max = (width - pad - bar_x - 62) if wide else (width - 2 * pad - 58)

    for idx, (val_i, label, unit, fmt) in enumerate(ROWS):
        y = header_h + idx * row_h
        if idx > 0:
            parts.append(f'<path d="M{pad} {y}H{width - pad}" stroke="{divider}" opacity=".10"/>')
        pair = values[val_i]
        hi = max(pair)
        if wide:
            text(pad, y + 32, label, 15, fg, weight=600)
            text(pad, y + 52, unit, 12.5, muted)
            bar_top = y + 17
        else:
            text(pad, y + 24, label, 14.5, fg, weight=600)
            text(width - pad, y + 24, unit, 12, muted, anchor="end")
            bar_top = y + 36
        for j, v in enumerate(pair):
            by = bar_top + j * 24
            bw = max(6.0, bar_max * v / hi)
            col = pink if j == 0 else slate
            val_col = pink if j == 0 else muted
            parts.append(f'<rect x="{bar_x}" y="{by}" width="{bw:.2f}" height="15" rx="4" fill="{col}"/>')
            text(bar_x + bw + 10, by + 12, format(v, fmt), 13, val_col, weight=600 if j == 0 else 400)

    fy = header_h + len(ROWS) * row_h + 4
    parts.append(f'<path d="M{pad} {fy}H{width - pad}" stroke="{divider}" opacity=".10"/>')
    mode_label = "Fullscreen" if data["scenario"] == "exclusive-1000" else "Borderless"
    descriptions = {"Hardware: Legacy Flip": "Exclusive fullscreen", "Composed: Flip": "Composited by Windows"}
    modes_str = " · ".join(
        f'{name}: {descriptions.get(data["modes"][CLIENTS[j]], data["modes"][CLIENTS[j]])}'
        for j, name in enumerate(["osu-rs", "osu!lazer"])
    )
    text(pad, fy + 26, f"{mode_label} requested in both clients", 12.5, pink, weight=600)
    if wide:
        text(pad, fy + 46, f'Windows muted autoplay ({data["rounds"]} × {data["seconds"]:g} s) · {modes_str}', 12, muted)
    else:
        text(pad, fy + 45, f'Windows muted autoplay ({data["rounds"]} × {data["seconds"]:g} s)', 11.5, muted)
        text(pad, fy + 63, modes_str, 11.5, muted)

    parts.append("</svg>")
    return "\n".join(parts) + "\n"
